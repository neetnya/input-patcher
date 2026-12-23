use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, SetForegroundWindow, SetWindowLongW, SetWindowPos,
    ShowWindow, WindowFromPoint, GA_ROOT, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_MINIMIZE, SW_SHOWNORMAL, WM_HOTKEY, WM_MOUSEACTIVATE, WS_EX_NOACTIVATE,
};

const HOTKEY_TOGGLE_ID: i32 = 0x1001;
const SUBCLASS_ID: usize = 0x4950;

static ALLOW_ACTIVATE: AtomicBool = AtomicBool::new(false);
static HOTKEY_SENDER: OnceLock<crossbeam_channel::Sender<crate::engine::EngineCommand>> =
    OnceLock::new();
static INSTANCE_MUTEX: Mutex<isize> = Mutex::new(0);
static IS_ELEVATED_CACHE: OnceLock<bool> = OnceLock::new();

pub struct SingleInstanceGuard;

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        release_single_instance();
    }
}

pub fn release_single_instance() {
    if let Ok(mut guard) = INSTANCE_MUTEX.lock() {
        let raw = std::mem::replace(&mut *guard, 0);
        if raw != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(raw as *mut _));
            }
        }
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    OsString::from(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn try_acquire_instance_mutex(attempts: usize) -> bool {
    let name = to_wide("Local\\InputPatcher.SingleInstance");
    for attempt in 0..attempts {
        unsafe {
            if let Ok(handle) = CreateMutexW(None, true, PCWSTR(name.as_ptr())) {
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    if let Ok(mut guard) = INSTANCE_MUTEX.lock() {
                        *guard = handle.0 as isize;
                    }
                    return true;
                }
                let _ = CloseHandle(handle);
            }
        }
        if attempt + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    false
}

pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let is_relaunch = std::env::args().any(|a| a == "--relaunch");
    let attempts = if is_relaunch { 25 } else { 1 };
    if try_acquire_instance_mutex(attempts) {
        Some(SingleInstanceGuard)
    } else {
        None
    }
}

/// 切换悬浮窗是否允许获取输入焦点：
/// 仅在“置顶悬浮”且非工作台编辑态时启用 `WS_EX_NOACTIVATE`（避免抢目标窗口焦点）；
/// 非置顶或工作台编辑态保持普通窗口行为（可正常激活、在任务栏显示）。
pub fn set_allow_activate(hwnd_raw: isize, allow: bool) {
    ALLOW_ACTIVATE.store(allow, Ordering::Relaxed);
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let next = if allow {
            ex & !(WS_EX_NOACTIVATE.0 as i32)
        } else {
            ex | (WS_EX_NOACTIVATE.0 as i32)
        };
        if next != ex {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        if allow {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// 动态切换窗口置顶状态（`HWND_TOPMOST` / `HWND_NOTOPMOST`）
pub fn set_always_on_top(hwnd_raw: isize, topmost: bool) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// 最小化窗口到任务栏
pub fn minimize_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// 检查窗口当前是否处于最小化状态（避免把 `-32000, -32000` 写入配置）
pub fn is_window_minimized(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe { IsIconic(hwnd).as_bool() }
}

/// 启动时将窗口钳制在最近显示器工作区内，防止断开副屏或修改 DPI 后窗口出屏。
pub fn clamp_window_to_monitor(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let mut cur = RECT::default();
        if GetWindowRect(hwnd, &mut cur).is_err() {
            return;
        }
        let w = (cur.right - cur.left).max(1);
        let h = (cur.bottom - cur.top).max(1);
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return;
        }
        let work = mi.rcWork;
        let max_x = (work.right - w).max(work.left);
        let max_y = (work.bottom - h).max(work.top);
        let clamped_x = cur.left.clamp(work.left, max_x);
        let clamped_y = cur.top.clamp(work.top, max_y);
        if clamped_x != cur.left || clamped_y != cur.top {
            let _ = SetWindowPos(
                hwnd,
                None,
                clamped_x,
                clamped_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// 获取窗口左上角物理屏幕坐标（用于纯 Win32 无焦点拖拽）
pub fn get_window_screen_pos(hwnd_raw: isize) -> Option<(i32, i32)> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some((r.left, r.top))
        } else {
            None
        }
    }
}

/// 直接移动窗口到指定物理屏幕坐标（不抢焦点、不依赖易在非激活态失效的 `StartDrag` / `HTCAPTION`）
pub fn set_window_screen_pos(hwnd_raw: isize, x: i32, y: i32) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 查询物理鼠标左键是否处于按下状态（供无焦点窗口拖拽实时跟踪释放）
pub fn is_left_mouse_down() -> bool {
    unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
}

/// 切换尺寸前/后将悬浮窗智能钳制在当前显示器工作区内（避开任务栏与屏幕边缘）。
/// 当窗口停靠在屏幕右半边时保持右边缘锚定，收缩/展开不再向左漂移或出屏。
pub fn reposition_for_new_size(
    hwnd_raw: isize,
    new_w_px: i32,
    new_h_px: i32,
) -> Option<(i32, i32)> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let mut cur = RECT::default();
        if GetWindowRect(hwnd, &mut cur).is_err() {
            return None;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return None;
        }
        let work = mi.rcWork;
        let cur_cx = (cur.left + cur.right) / 2;
        let work_cx = (work.left + work.right) / 2;

        // 停靠右半屏时右对齐锚定，停靠左半屏时左对齐锚定
        let desired_x = if cur_cx > work_cx {
            cur.right - new_w_px
        } else {
            cur.left
        };
        let desired_y = cur.top;

        let max_x = (work.right - new_w_px).max(work.left);
        let max_y = (work.bottom - new_h_px).max(work.top);
        let clamped_x = desired_x.clamp(work.left, max_x);
        let clamped_y = desired_y.clamp(work.top, max_y);

        if clamped_x != cur.left || clamped_y != cur.top {
            let _ = SetWindowPos(
                hwnd,
                None,
                clamped_x,
                clamped_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Some((clamped_x, clamped_y))
    }
}

/// 为 eframe 窗口安装 Win32 子类钩子：按需拦截 `WM_MOUSEACTIVATE` 并接收全局热键 `WM_HOTKEY`。
pub fn install_hud_subclass(
    hwnd_raw: isize,
    hotkey_vk: u32,
    initial_allow_activate: bool,
    engine_tx: crossbeam_channel::Sender<crate::engine::EngineCommand>,
) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let _ = HOTKEY_SENDER.set(engine_tx);
    ALLOW_ACTIVATE.store(initial_allow_activate, Ordering::Relaxed);
    set_allow_activate(hwnd_raw, initial_allow_activate);

    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(hud_subclass_proc), SUBCLASS_ID, 0);
        RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            hotkey_vk,
        )
        .is_ok()
    }
}

pub fn unregister_hud_hotkey(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
    }
}

pub fn reregister_hud_hotkey(hwnd_raw: isize, hotkey_vk: u32) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
        RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            hotkey_vk,
        )
        .is_ok()
    }
}

/// 获取当前鼠标的屏幕坐标，用于坐标拾取辅助。
pub fn get_cursor_screen_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

unsafe extern "system" fn hud_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    _dw_ref_data: usize,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE && !ALLOW_ACTIVATE.load(Ordering::Relaxed) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if msg == WM_HOTKEY && wparam.0 as i32 == HOTKEY_TOGGLE_ID {
        if let Some(tx) = HOTKEY_SENDER.get() {
            let _ = tx.send(crate::engine::EngineCommand::ToggleRunning);
        }
        return LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

pub fn begin_high_res_timer() {
    unsafe {
        timeBeginPeriod(1);
    }
}

pub fn end_high_res_timer() {
    unsafe {
        timeEndPeriod(1);
    }
}

pub fn is_cursor_over_window(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
        let hit = WindowFromPoint(pt);
        if hit.0.is_null() {
            return false;
        }
        if hit == hwnd {
            return true;
        }
        GetAncestor(hit, GA_ROOT) == hwnd
    }
}

/// 获取当前前台窗口对应的进程文件名（例如 `"Telegram.exe"`）。
pub fn get_foreground_process_name() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc_handle);
        if !ok || len == 0 {
            return None;
        }
        let full = OsString::from_wide(&buf[..len as usize])
            .to_string_lossy()
            .into_owned();
        full.rsplit('\\').next().map(|s| s.to_string())
    }
}

pub fn is_elevated() -> bool {
    *IS_ELEVATED_CACHE.get_or_init(|| unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    })
}

/// 遇到管理员权限窗口触发 UIPI 拦截时，先释放单实例互斥锁再以管理员权限重启自身。
/// 若用户取消 UAC，则重新获取单实例锁保持当前实例正常。
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let raw_path = exe.to_string_lossy();
    let clean_path = raw_path.strip_prefix(r"\\?\").unwrap_or(&raw_path);
    let work_dir = exe
        .parent()
        .map(|p| {
            let s = p.to_string_lossy();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        })
        .unwrap_or_default();

    // 关键：在拉起提权进程前先释放单实例互斥锁，否则新进程会立刻检测到已有实例而退出
    release_single_instance();

    let verb = to_wide("runas");
    let path = to_wide(clean_path);
    let params = to_wide("--relaunch");
    let dir = to_wide(&work_dir);
    let ok = unsafe {
        let res = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR(params.as_ptr()),
            if work_dir.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(dir.as_ptr())
            },
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    };

    if !ok {
        // 用户取消 UAC 时重新拿回单实例锁（直接写回全局句柄，避免临时 Guard 立即 Drop 释放）
        let _ = try_acquire_instance_mutex(1);
    }
    ok
}
