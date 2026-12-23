use crate::config::{parse_vk_code, vk_to_key_name, ProfileConfig, ProfileMode, TriggerMode};
use crate::engine::EngineCommand;
use crate::win32::input::INJECTED_MAGIC;
use crate::win32::window::{get_foreground_process_name, is_cursor_over_window};
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, EVENT_SYSTEM_FOREGROUND, HHOOK, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

#[derive(Default)]
struct CompiledToggleHold {
    trigger_vk: u16,
    target_vk: u16,
    cancel_vks: Vec<u16>,
}

struct CompiledRemap {
    from_vk: u16,
    action: String,
    fixed_x: Option<i32>,
    fixed_y: Option<i32>,
}

/// 预编译后的钩子规则表：全部采用纯整数 VK 码，避免低级钩子回调热路径上进行任何字符串解析或堆分配。
#[derive(Default)]
struct CompiledHookRules {
    hold_turbo_vk: Option<u16>,
    toggle_holds: Vec<CompiledToggleHold>,
    remaps: Vec<CompiledRemap>,
}

impl CompiledHookRules {
    fn from_profile(profile: Option<&ProfileConfig>) -> Self {
        let Some(p) = profile else {
            return Self::default();
        };
        let mut out = Self::default();
        if p.mode == ProfileMode::Repeat && p.repeat.trigger == TriggerMode::Hold {
            out.hold_turbo_vk = p.repeat.hold_trigger_key.as_deref().and_then(parse_vk_code);
        }
        if p.mode == ProfileMode::KeyPatch {
            for rule in &p.toggle_holds {
                if let (Some(trigger_vk), Some(target_vk)) =
                    (parse_vk_code(&rule.trigger), parse_vk_code(&rule.target))
                {
                    let cancel_vks = rule
                        .cancel_keys
                        .iter()
                        .filter_map(|k| parse_vk_code(k))
                        .collect();
                    out.toggle_holds.push(CompiledToggleHold {
                        trigger_vk,
                        target_vk,
                        cancel_vks,
                    });
                }
            }
            for rule in &p.remaps {
                if let Some(from_vk) = parse_vk_code(&rule.from) {
                    out.remaps.push(CompiledRemap {
                        from_vk,
                        action: rule.to.clone(),
                        fixed_x: rule.fixed_x,
                        fixed_y: rule.fixed_y,
                    });
                }
            }
        }
        out
    }
}

type UiWakeupFn = Box<dyn Fn() + Send + Sync>;

struct ForegroundListener {
    tx: Sender<String>,
    wakeup: UiWakeupFn,
}

struct HookContext {
    engine_tx: Sender<EngineCommand>,
    compiled: RwLock<CompiledHookRules>,
    double_esc_panic: AtomicBool,
    /// 用户主动开关：是否启用被动补丁规则（转译 / 长按锁 / 按住连发）
    hooks_armed: AtomicBool,
    /// 编辑态保护：打开规则工作台输入文字时自动暂停拦截，避免自家钩子吞键
    hooks_suspended: AtomicBool,
    boot_time: Instant,
    last_esc_ms: AtomicU64,
    hold_turbo_down: AtomicBool,
    /// 物理按键按下状态位图，用于过滤 Windows 自动重复（Auto-Repeat）的 WM_KEYDOWN
    key_down: [AtomicBool; 256],
    hook_tid: AtomicU32,
}

static HOOK_CTX: OnceLock<HookContext> = OnceLock::new();
static FG_LISTENER: OnceLock<ForegroundListener> = OnceLock::new();

pub fn register_foreground_listener(tx: Sender<String>, wakeup: impl Fn() + Send + Sync + 'static) {
    let _ = FG_LISTENER.set(ForegroundListener {
        tx,
        wakeup: Box::new(wakeup),
    });
}

pub fn refresh_compiled_rules(profile: Option<&ProfileConfig>) {
    if let Some(ctx) = HOOK_CTX.get() {
        let next = CompiledHookRules::from_profile(profile);
        if let Ok(mut guard) = ctx.compiled.write() {
            *guard = next;
        }
    }
}

pub fn reset_hold_turbo_down() {
    if let Some(ctx) = HOOK_CTX.get() {
        ctx.hold_turbo_down.store(false, Ordering::Relaxed);
    }
}

pub fn shutdown_hook_thread() {
    if let Some(ctx) = HOOK_CTX.get() {
        let tid = ctx.hook_tid.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn set_double_esc_panic(enabled: bool) {
    if let Some(ctx) = HOOK_CTX.get() {
        ctx.double_esc_panic.store(enabled, Ordering::Relaxed);
    }
}

pub fn is_hooks_armed() -> bool {
    HOOK_CTX
        .get()
        .map(|ctx| ctx.hooks_armed.load(Ordering::Relaxed))
        .unwrap_or(true)
}

pub fn set_hooks_armed(armed: bool) {
    if let Some(ctx) = HOOK_CTX.get() {
        ctx.hooks_armed.store(armed, Ordering::Relaxed);
        if !armed && ctx.hold_turbo_down.swap(false, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(false));
        }
    }
}

pub fn toggle_hooks_armed() -> bool {
    let next = !is_hooks_armed();
    set_hooks_armed(next);
    next
}

pub fn set_hooks_suspended(suspended: bool) {
    if let Some(ctx) = HOOK_CTX.get() {
        ctx.hooks_suspended.store(suspended, Ordering::Relaxed);
        if suspended && ctx.hold_turbo_down.swap(false, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(false));
        }
    }
}

/// 基于 `GetAsyncKeyState` 的高可靠键鼠录制器：
/// 不受 `WH_KEYBOARD_LL` 被杀软/反作弊/UIPI/输入法拦截的影响，全局 100% 捕获所有键盘与鼠标按键。
pub struct InputRecorder {
    prev_down: [bool; 256],
    started_at: Instant,
    allow_mouse_click: bool,
    ignore_mouse_over_hwnd: isize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedInput {
    Cancelled,
    Key { name: String, ts_ms: u64 },
    Mouse { action: &'static str, ts_ms: u64 },
}

/// 所有参与录制的键盘虚拟键码（刻意排除泛化修饰键 0x10/0x11/0x12，避免与 LShift/LCtrl/LAlt 重复触发）
const RECORDABLE_KEYBOARD_VKS: &[u16] = &[
    0x08, 0x09, 0x0D, 0x14, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E,
    0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D,
    0x4E, 0x4F, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A,
    0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B, 0x6D, 0x6E, 0x6F,
    0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B, 0x7E,
    0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5,
    0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE,
];

fn is_vk_physically_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

impl InputRecorder {
    pub fn start(allow_mouse_click: bool, ignore_mouse_over_hwnd: isize) -> Self {
        let mut prev_down = [false; 256];
        // 先拍下当前物理按键快照，防止点录制按钮或按住未松的键误触发
        for vk in 1u16..=254 {
            prev_down[vk as usize] = is_vk_physically_down(vk);
        }
        Self {
            prev_down,
            started_at: Instant::now(),
            allow_mouse_click,
            ignore_mouse_over_hwnd,
        }
    }

    pub fn poll(&mut self) -> Vec<RecordedInput> {
        let mut out = Vec::new();
        let ts_ms = self.started_at.elapsed().as_millis() as u64;

        // 1. Esc 随时取消/结束录制
        let esc_down = is_vk_physically_down(0x1B);
        if esc_down && !self.prev_down[0x1B] {
            self.prev_down[0x1B] = true;
            out.push(RecordedInput::Cancelled);
            return out;
        }
        self.prev_down[0x1B] = esc_down;

        // 2. 所有键盘键上升沿检测
        for &vk in RECORDABLE_KEYBOARD_VKS {
            let down = is_vk_physically_down(vk);
            let idx = vk as usize;
            if down && !self.prev_down[idx] {
                if let Some(name) = vk_to_key_name(vk) {
                    out.push(RecordedInput::Key { name, ts_ms });
                }
            }
            self.prev_down[idx] = down;
        }

        // 3. 鼠标侧键（XButton1 / XButton2）
        for vk in [0x05u16, 0x06u16] {
            let down = is_vk_physically_down(vk);
            let idx = vk as usize;
            if down && !self.prev_down[idx] {
                if let Some(name) = vk_to_key_name(vk) {
                    out.push(RecordedInput::Key { name, ts_ms });
                }
            }
            self.prev_down[idx] = down;
        }

        // 4. 鼠标左/右/中键（保留 220ms 防抖避免误捕点按录制按钮）
        let past_debounce = ts_ms >= 220;
        let over_ignored_hud = self.ignore_mouse_over_hwnd != 0
            && is_cursor_over_window(self.ignore_mouse_over_hwnd);

        for (vk, action) in [
            (0x01u16, "mouse_left"),
            (0x02u16, "mouse_right"),
            (0x04u16, "mouse_middle"),
        ] {
            let down = is_vk_physically_down(vk);
            let idx = vk as usize;
            if self.allow_mouse_click && past_debounce && !over_ignored_hud && down && !self.prev_down[idx] {
                out.push(RecordedInput::Mouse { action, ts_ms });
            }
            self.prev_down[idx] = down;
        }

        out
    }
}

pub fn spawn_hook_thread(
    engine_tx: Sender<EngineCommand>,
    profile: Arc<RwLock<Option<ProfileConfig>>>,
    double_esc_panic: bool,
) -> JoinHandle<()> {
    let initial_rules = profile
        .read()
        .ok()
        .map(|g| CompiledHookRules::from_profile(g.as_ref()))
        .unwrap_or_default();

    let _ = HOOK_CTX.set(HookContext {
        engine_tx,
        compiled: RwLock::new(initial_rules),
        double_esc_panic: AtomicBool::new(double_esc_panic),
        hooks_armed: AtomicBool::new(true),
        hooks_suspended: AtomicBool::new(false),
        boot_time: Instant::now(),
        last_esc_ms: AtomicU64::new(0),
        hold_turbo_down: AtomicBool::new(false),
        key_down: std::array::from_fn(|_| AtomicBool::new(false)),
        hook_tid: AtomicU32::new(0),
    });

    thread::Builder::new()
        .name("InputPatcher.Hooks".to_string())
        .spawn(move || unsafe {
            if let Some(ctx) = HOOK_CTX.get() {
                ctx.hook_tid.store(GetCurrentThreadId(), Ordering::Release);
            }

            let hmod = GetModuleHandleW(None)
                .map(HINSTANCE::from)
                .unwrap_or_default();
            let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hmod, 0)
                .unwrap_or(HHOOK::default());
            let ms_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0)
                .unwrap_or(HHOOK::default());
            let fg_hook: HWINEVENTHOOK = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if !fg_hook.is_invalid() {
                let _ = UnhookWinEvent(fg_hook);
            }
            if !kb_hook.0.is_null() {
                let _ = UnhookWindowsHookEx(kb_hook);
            }
            if !ms_hook.0.is_null() {
                let _ = UnhookWindowsHookEx(ms_hook);
            }
        })
        .expect("failed to spawn hook thread")
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if let Some(listener) = FG_LISTENER.get() {
        if let Some(proc_name) = get_foreground_process_name() {
            let _ = listener.tx.send(proc_name);
            (listener.wakeup)();
        }
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let Some(ctx) = HOOK_CTX.get() else {
        return CallNextHookEx(None, code, wparam, lparam);
    };

    let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if info.dwExtraInfo == INJECTED_MAGIC {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let vk = info.vkCode as u16;
    let is_down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let is_up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);

    let is_fresh_down = if (vk as usize) < 256 {
        if is_down {
            !ctx.key_down[vk as usize].swap(true, Ordering::Relaxed)
        } else if is_up {
            ctx.key_down[vk as usize].store(false, Ordering::Relaxed);
            false
        } else {
            false
        }
    } else {
        is_down
    };

    // 1. 双击 Esc 紧急全停（仅上升沿计数，避免按住 Esc 触发系统自动连发而误急停）
    if ctx.double_esc_panic.load(Ordering::Relaxed) && is_fresh_down && vk == 0x1B {
        let now_ms = ctx.boot_time.elapsed().as_millis() as u64;
        let prev = ctx.last_esc_ms.swap(now_ms, Ordering::Relaxed);
        if prev > 0 && now_ms.saturating_sub(prev) <= 400 {
            ctx.hold_turbo_down.store(false, Ordering::Relaxed);
            let _ = ctx.engine_tx.send(EngineCommand::StopAll {
                reason: Some("双击 Esc 已急停".to_string()),
            });
        }
    }

    if !ctx.hooks_armed.load(Ordering::Relaxed) || ctx.hooks_suspended.load(Ordering::Relaxed) {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let Ok(rules) = ctx.compiled.try_read() else {
        return CallNextHookEx(None, code, wparam, lparam);
    };

    // 2. Hold-to-Turbo（仅在「通用连发 + 按住触发」模式下生效）
    if rules.hold_turbo_vk == Some(vk) {
        if is_down && !ctx.hold_turbo_down.swap(true, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(true));
        } else if is_up && ctx.hold_turbo_down.swap(false, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(false));
        }
        return LRESULT(1);
    }

    // 3. Toggle Hold & Quick Remap（仅在「键位补丁」模式下生效，屏蔽 Auto-Repeat 误触发）
    for rule in &rules.toggle_holds {
        if is_fresh_down && rule.cancel_vks.contains(&vk) {
            let _ = ctx.engine_tx.send(EngineCommand::ReleaseAllHolds);
        }
        if rule.trigger_vk == vk {
            if is_fresh_down {
                let _ = ctx
                    .engine_tx
                    .send(EngineCommand::ToggleKeyHold { vk: rule.target_vk });
            }
            return LRESULT(1);
        }
    }

    for rule in &rules.remaps {
        if rule.from_vk == vk {
            if is_fresh_down {
                let _ = ctx.engine_tx.send(EngineCommand::FireOnce {
                    action: rule.action.clone(),
                    fixed_x: rule.fixed_x,
                    fixed_y: rule.fixed_y,
                });
            }
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let Some(ctx) = HOOK_CTX.get() else {
        return CallNextHookEx(None, code, wparam, lparam);
    };

    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    if info.dwExtraInfo == INJECTED_MAGIC {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let msg = wparam.0 as u32;
    if msg != WM_XBUTTONDOWN && msg != WM_XBUTTONUP {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    if !ctx.hooks_armed.load(Ordering::Relaxed) || ctx.hooks_suspended.load(Ordering::Relaxed) {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let xbtn = ((info.mouseData >> 16) & 0xFFFF) as u16;
    let vk = match xbtn {
        1 => 0x05,
        2 => 0x06,
        _ => return CallNextHookEx(None, code, wparam, lparam),
    };
    let is_down = msg == WM_XBUTTONDOWN;

    let Ok(rules) = ctx.compiled.try_read() else {
        return CallNextHookEx(None, code, wparam, lparam);
    };

    if rules.hold_turbo_vk == Some(vk) {
        if is_down && !ctx.hold_turbo_down.swap(true, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(true));
        } else if !is_down && ctx.hold_turbo_down.swap(false, Ordering::Relaxed) {
            let _ = ctx.engine_tx.send(EngineCommand::SetHoldTurbo(false));
        }
        return LRESULT(1);
    }

    for rule in &rules.toggle_holds {
        if is_down && rule.cancel_vks.contains(&vk) {
            let _ = ctx.engine_tx.send(EngineCommand::ReleaseAllHolds);
        }
        if rule.trigger_vk == vk {
            if is_down {
                let _ = ctx
                    .engine_tx
                    .send(EngineCommand::ToggleKeyHold { vk: rule.target_vk });
            }
            return LRESULT(1);
        }
    }

    for rule in &rules.remaps {
        if rule.from_vk == vk {
            if is_down {
                let _ = ctx.engine_tx.send(EngineCommand::FireOnce {
                    action: rule.action.clone(),
                    fixed_x: rule.fixed_x,
                    fixed_y: rule.fixed_y,
                });
            }
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
}
