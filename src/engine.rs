use crate::config::{
    apply_jitter_ms, compute_scroll_interval_ms, parse_gamepad_action, parse_vk_code,
    GamepadButton, GeneralConfig, ProfileConfig, ProfileMode, ScrollDirection, TriggerMode,
};
use crossbeam_channel::{Receiver, Sender};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type UiWakeupFn = Box<dyn Fn() + Send + Sync>;
static UI_WAKEUP: OnceLock<UiWakeupFn> = OnceLock::new();

pub fn register_ui_wakeup(wakeup: impl Fn() + Send + Sync + 'static) {
    let _ = UI_WAKEUP.set(Box::new(wakeup));
}

/// 发送给引擎的控制命令（来自悬浮窗 UI 或低级钩子/手柄监听线程）。
#[derive(Debug, Clone)]
pub enum EngineCommand {
    /// 设置自身 HUD 句柄（用于悬停面板自停）
    SetHudHwnd(isize),
    /// 启停当前托管循环（Scroll / Toggle Repeat / Macro）
    ToggleRunning,
    /// 显式停止一切（包括所有长按锁定）
    StopAll { reason: Option<String> },
    /// 切换当前活跃预设（手动或进程自动切换）
    ProfileUpdated,
    /// 运行时更新全局设置（如悬停自停）
    UpdateGeneral(GeneralConfig),
    /// 按住连发（Hold-to-Turbo）状态变化
    SetHoldTurbo(bool),
    /// 切换某个键盘目标键的长按锁定（Toggle Hold）
    ToggleKeyHold { vk: u16 },
    /// 切换某个虚拟手柄目标键的长按锁定（Toggle Hold）
    ToggleGamepadHold { button: GamepadButton },
    /// 释放所有长按锁定键（按 Esc/Tab 或切窗时调用）
    ReleaseAllHolds,
    /// 立即执行一次单发动作（用于 Quick Remap，如 Enter -> 鼠标左键 / 手柄 RB -> 鼠标左键）
    FireOnce {
        action: String,
        fixed_x: Option<i32>,
        fixed_y: Option<i32>,
    },
    /// 退出后台线程
    Shutdown,
}

/// 引擎推给悬浮窗 UI 的状态更新。
#[derive(Debug, Clone, Default)]
pub struct UiStatus {
    pub running: bool,
    pub hold_turbo_active: bool,
    pub held_key_count: usize,
    pub advisory: Option<String>,
    pub is_error: bool,
    pub needs_elevation: bool,
}

pub fn spawn_engine(
    rx: Receiver<EngineCommand>,
    ui_tx: Sender<UiStatus>,
    shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
    general: GeneralConfig,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("InputPatcher.Engine".to_string())
        .spawn(move || {
            let mut engine = EngineState::new(ui_tx, shared_profile, general);
            engine.run_loop(rx);
        })
        .expect("failed to spawn engine thread")
}

struct EngineState {
    ui_tx: Sender<UiStatus>,
    shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
    general: GeneralConfig,
    hud_hwnd: isize,
    running: bool,
    hold_turbo_active: bool,
    held_vks: HashSet<u16>,
    held_gamepad_buttons: HashSet<GamepadButton>,
    fail_streak: u32,
    hover_paused: bool,
    hi_res_timer: bool,
    exec_count: u64,
    macro_index: usize,
    started_at: Option<Instant>,
    jitter_seed: u64,
    last_advisory: Option<(String, bool, bool)>,
}

impl EngineState {
    fn new(
        ui_tx: Sender<UiStatus>,
        shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
        general: GeneralConfig,
    ) -> Self {
        Self {
            ui_tx,
            shared_profile,
            general,
            hud_hwnd: 0,
            running: false,
            hold_turbo_active: false,
            held_vks: HashSet::new(),
            held_gamepad_buttons: HashSet::new(),
            fail_streak: 0,
            hover_paused: false,
            hi_res_timer: false,
            exec_count: 0,
            macro_index: 0,
            started_at: None,
            jitter_seed: 0x1234_5678_9ABC_DEF0,
            last_advisory: None,
        }
    }

    fn is_loop_active(&self) -> bool {
        self.running || self.hold_turbo_active
    }

    fn emit_ui(&self) {
        let (advisory, is_error, needs_elevation) = match &self.last_advisory {
            Some((msg, err, elev)) => (Some(msg.clone()), *err, *elev),
            None => (None, false, false),
        };
        let _ = self.ui_tx.send(UiStatus {
            running: self.running,
            hold_turbo_active: self.hold_turbo_active,
            held_key_count: self.held_vks.len() + self.held_gamepad_buttons.len(),
            advisory,
            is_error,
            needs_elevation,
        });
        if let Some(wakeup) = UI_WAKEUP.get() {
            wakeup();
        }
    }

    fn set_advisory(&mut self, msg: Option<String>, is_error: bool, needs_elevation: bool) {
        let next = msg.map(|m| (m, is_error, needs_elevation));
        if self.last_advisory != next {
            self.last_advisory = next;
            self.emit_ui();
        }
    }

    fn report_gamepad_inject_error(&mut self) {
        let msg = if !crate::gamepad::is_supported() {
            "未启用虚拟手柄特性（需 --features gamepad 编译）"
        } else {
            "未检测到 ViGEmBus 驱动，无法注入手柄"
        };
        self.set_advisory(Some(msg.to_string()), true, false);
    }

    fn set_hi_res(&mut self, want: bool) {
        if want == self.hi_res_timer {
            return;
        }
        #[cfg(windows)]
        {
            if want {
                crate::win32::window::begin_high_res_timer();
            } else {
                crate::win32::window::end_high_res_timer();
            }
        }
        self.hi_res_timer = want;
    }

    fn release_all_holds(&mut self) {
        let had_any = !self.held_vks.is_empty() || !self.held_gamepad_buttons.is_empty();
        if !had_any {
            return;
        }
        let vks: Vec<u16> = self.held_vks.drain().collect();
        for vk in vks {
            send_key_up(vk);
        }
        if !self.held_gamepad_buttons.is_empty() {
            self.held_gamepad_buttons.clear();
            crate::gamepad::release_all_buttons();
        }
        self.emit_ui();
    }

    fn stop_loop(&mut self, reason: Option<String>) {
        self.running = false;
        self.hold_turbo_active = false;
        self.fail_streak = 0;
        self.hover_paused = false;
        self.exec_count = 0;
        self.macro_index = 0;
        self.started_at = None;
        self.set_hi_res(false);
        self.last_advisory = reason.map(|m| (m, false, false));
        self.emit_ui();
    }

    fn handle_command(&mut self, cmd: EngineCommand, next_tick: &mut Instant) -> bool {
        match cmd {
            EngineCommand::SetHudHwnd(hwnd) => {
                self.hud_hwnd = hwnd;
            }
            EngineCommand::ToggleRunning => {
                let active_profile = self.shared_profile.read().ok().and_then(|g| g.clone());
                let Some(profile) = active_profile else {
                    self.stop_loop(Some("请先新建预设".to_string()));
                    return true;
                };
                let is_hook_only = profile.mode == ProfileMode::KeyPatch
                    || (profile.mode == ProfileMode::Repeat
                        && profile.repeat.trigger == TriggerMode::Hold);
                if is_hook_only {
                    if self.running {
                        self.stop_loop(None);
                    }
                    #[cfg(windows)]
                    {
                        let armed = crate::win32::hooks::toggle_hooks_armed();
                        if !armed {
                            self.release_all_holds();
                        }
                    }
                    self.emit_ui();
                } else if self.running {
                    self.stop_loop(None);
                } else {
                    self.running = true;
                    self.fail_streak = 0;
                    self.exec_count = 0;
                    self.macro_index = 0;
                    self.started_at = Some(Instant::now());
                    self.last_advisory = None;
                    *next_tick = Instant::now();
                    self.emit_ui();
                }
            }
            EngineCommand::StopAll { reason } => {
                #[cfg(windows)]
                crate::win32::hooks::reset_hold_turbo_down();
                self.release_all_holds();
                self.stop_loop(reason);
            }
            EngineCommand::ProfileUpdated => {
                // 参数变更或切预设时立即刷新预编译钩子表与节拍；安全清理跨预设残留状态
                self.macro_index = 0;
                let profile = self.shared_profile.read().ok().and_then(|g| g.clone());
                #[cfg(windows)]
                {
                    crate::win32::hooks::refresh_compiled_rules(profile.as_ref());
                    crate::win32::hooks::reset_hold_turbo_down();
                }
                self.release_all_holds();
                if self.hold_turbo_active {
                    self.hold_turbo_active = false;
                    if !self.running {
                        self.set_hi_res(false);
                    }
                }
                match profile {
                    None => {
                        self.stop_loop(None);
                    }
                    Some(p) => {
                        let is_hook_only = p.mode == ProfileMode::KeyPatch
                            || (p.mode == ProfileMode::Repeat
                                && p.repeat.trigger == TriggerMode::Hold);
                        if is_hook_only && self.running {
                            self.stop_loop(None);
                        } else {
                            *next_tick = Instant::now();
                            self.emit_ui();
                        }
                    }
                }
            }
            EngineCommand::UpdateGeneral(general) => {
                self.general = general;
                if !self.general.pause_on_hover_hud && self.hover_paused {
                    self.hover_paused = false;
                    self.set_advisory(None, false, false);
                    *next_tick = Instant::now();
                }
            }
            EngineCommand::SetHoldTurbo(active) => {
                if self.hold_turbo_active != active {
                    self.hold_turbo_active = active;
                    if active {
                        self.exec_count = 0;
                        self.started_at = Some(Instant::now());
                        *next_tick = Instant::now();
                    } else if !self.running {
                        self.set_hi_res(false);
                    }
                    self.emit_ui();
                }
            }
            EngineCommand::ToggleKeyHold { vk } => {
                if self.held_vks.remove(&vk) {
                    send_key_up(vk);
                } else if send_key_down(vk) {
                    self.held_vks.insert(vk);
                }
                self.emit_ui();
            }
            EngineCommand::ToggleGamepadHold { button } => {
                if self.held_gamepad_buttons.remove(&button) {
                    let _ = crate::gamepad::set_button_held(button, false);
                    self.emit_ui();
                } else if crate::gamepad::set_button_held(button, true) {
                    self.held_gamepad_buttons.insert(button);
                    self.emit_ui();
                } else {
                    self.report_gamepad_inject_error();
                }
            }
            EngineCommand::ReleaseAllHolds => {
                self.release_all_holds();
            }
            EngineCommand::FireOnce {
                action,
                fixed_x,
                fixed_y,
            } => {
                let ok = execute_action(&action, fixed_x, fixed_y);
                if !ok && parse_gamepad_action(&action).is_some() {
                    self.report_gamepad_inject_error();
                }
            }
            EngineCommand::Shutdown => {
                self.release_all_holds();
                self.set_hi_res(false);
                return false;
            }
        }
        true
    }

    fn run_loop(&mut self, rx: Receiver<EngineCommand>) {
        let mut next_tick = Instant::now();

        loop {
            if !self.is_loop_active() {
                match rx.recv() {
                    Ok(cmd) => {
                        if !self.handle_command(cmd, &mut next_tick) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                continue;
            }

            let now = Instant::now();
            if now < next_tick {
                let wait = next_tick.saturating_duration_since(now);
                match rx.recv_timeout(wait) {
                    Ok(cmd) => {
                        if !self.handle_command(cmd, &mut next_tick) {
                            break;
                        }
                        continue;
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                // 先非阻塞清空待处理命令
                while let Ok(cmd) = rx.try_recv() {
                    if !self.handle_command(cmd, &mut next_tick) {
                        return;
                    }
                }
                if !self.is_loop_active() {
                    continue;
                }
            }

            // 鼠标悬停在自身悬浮面板上时自动暂停（仅托管模式生效，避免误滚或误点自己）
            if self.general.pause_on_hover_hud && is_cursor_over_hud(self.hud_hwnd) {
                if !self.hover_paused {
                    self.hover_paused = true;
                    self.fail_streak = 0;
                    self.set_advisory(Some("悬停暂停".to_string()), false, false);
                }
                next_tick = Instant::now() + Duration::from_millis(80);
                continue;
            } else if self.hover_paused {
                self.hover_paused = false;
                self.set_advisory(None, false, false);
                next_tick = Instant::now();
            }

            let Some(profile) = self.shared_profile.read().ok().and_then(|g| g.clone()) else {
                self.stop_loop(None);
                continue;
            };

            let step_start = Instant::now();
            let (ok, interval_ms, is_gamepad) = self.execute_profile_step(&profile);
            self.report_send_result(ok, is_gamepad);

            if !self.is_loop_active() {
                continue;
            }

            self.set_hi_res(interval_ms <= 100);
            let target_next = step_start + Duration::from_millis(interval_ms as u64);
            next_tick = target_next.max(Instant::now());
        }
    }

    fn check_repeat_limits(&mut self, max_count: u64, max_duration_secs: u64) -> bool {
        if max_count > 0 && self.exec_count >= max_count {
            #[cfg(windows)]
            crate::win32::hooks::reset_hold_turbo_down();
            self.stop_loop(Some("已达计次上限".to_string()));
            return true;
        }
        if max_duration_secs > 0
            && self
                .started_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(max_duration_secs))
        {
            #[cfg(windows)]
            crate::win32::hooks::reset_hold_turbo_down();
            self.stop_loop(Some("已达时长上限".to_string()));
            return true;
        }
        false
    }

    fn execute_profile_step(&mut self, profile: &ProfileConfig) -> (bool, u32, bool) {
        // Hold-to-Turbo 优先于当前显示模式，方便在任何时候按住连发
        if self.hold_turbo_active {
            let r = &profile.repeat;
            if r.target.trim().is_empty() {
                #[cfg(windows)]
                crate::win32::hooks::reset_hold_turbo_down();
                self.stop_loop(Some("请先设置连发目标".to_string()));
                return (true, 200, false);
            }
            if self.check_repeat_limits(r.max_count, r.max_duration_secs) {
                return (true, 100, false);
            }
            let hold_ms = (r.interval_ms / 2).clamp(6, 28) as u64;
            let is_gp = parse_gamepad_action(&r.target).is_some();
            let ok = execute_action_held(&r.target, r.fixed_x, r.fixed_y, hold_ms);
            self.exec_count += 1;
            self.jitter_seed = self.jitter_seed.wrapping_add(1);
            let wait = apply_jitter_ms(r.interval_ms, r.jitter_percent, self.jitter_seed);
            return (ok, wait, is_gp);
        }

        match profile.mode {
            ProfileMode::Scroll => {
                let s = &profile.scroll;
                let ok = send_scroll(s.direction, s.amplitude);
                let wait = compute_scroll_interval_ms(s.speed);
                (ok, wait, false)
            }
            ProfileMode::Repeat => {
                let r = &profile.repeat;
                if r.target.trim().is_empty() {
                    self.stop_loop(Some("请先设置连发目标".to_string()));
                    return (true, 200, false);
                }
                if r.trigger == TriggerMode::Hold {
                    // Hold 模式下由按住触发键驱动，不应在后台空转
                    self.stop_loop(None);
                    return (true, 100, false);
                }
                if self.check_repeat_limits(r.max_count, r.max_duration_secs) {
                    return (true, 100, false);
                }
                let hold_ms = (r.interval_ms / 2).clamp(6, 28) as u64;
                let is_gp = parse_gamepad_action(&r.target).is_some();
                let ok = execute_action_held(&r.target, r.fixed_x, r.fixed_y, hold_ms);
                self.exec_count += 1;
                self.jitter_seed = self.jitter_seed.wrapping_add(1);
                let wait = apply_jitter_ms(r.interval_ms, r.jitter_percent, self.jitter_seed);
                (ok, wait, is_gp)
            }
            ProfileMode::Macro => {
                if profile.macro_steps.is_empty() {
                    self.stop_loop(Some("未配置动作步骤".to_string()));
                    return (true, 200, false);
                }
                let idx = self.macro_index % profile.macro_steps.len();
                let step = &profile.macro_steps[idx];
                let hold_ms = (step.delay_ms / 2).clamp(8, 30) as u64;
                let is_gp = parse_gamepad_action(&step.action).is_some();
                let ok = execute_action_held(&step.action, step.fixed_x, step.fixed_y, hold_ms);
                self.macro_index = (idx + 1) % profile.macro_steps.len();
                self.jitter_seed = self.jitter_seed.wrapping_add(1);
                let wait = apply_jitter_ms(step.delay_ms.max(20), 5, self.jitter_seed);
                (ok, wait, is_gp)
            }
            ProfileMode::KeyPatch => {
                // 键位补丁模式由低级钩子/手柄监听驱动，不运行定时循环
                self.stop_loop(None);
                (true, 100, false)
            }
        }
    }

    fn report_send_result(&mut self, ok: bool, is_gamepad: bool) {
        if !ok {
            self.fail_streak += 1;
            if is_gamepad {
                self.report_gamepad_inject_error();
            } else if self.fail_streak == 2 {
                #[cfg(windows)]
                let need_elev = !crate::win32::window::is_elevated();
                #[cfg(not(windows))]
                let need_elev = false;

                let msg = if need_elev {
                    "目标为管理员窗口 · 点击提权"
                } else {
                    "无法向该窗口注入输入"
                };
                self.set_advisory(Some(msg.to_string()), true, need_elev);
            }
            return;
        }
        if self.fail_streak > 0 {
            self.fail_streak = 0;
            self.set_advisory(None, false, false);
        }
    }
}

fn is_cursor_over_hud(_hwnd: isize) -> bool {
    #[cfg(windows)]
    {
        crate::win32::window::is_cursor_over_window(_hwnd)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn send_scroll(_dir: ScrollDirection, _amplitude: u32) -> bool {
    #[cfg(windows)]
    {
        crate::win32::input::send_wheel(_dir, _amplitude)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn send_key_down(_vk: u16) -> bool {
    #[cfg(windows)]
    {
        crate::win32::input::send_key_scancode(_vk, false)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn send_key_up(_vk: u16) -> bool {
    #[cfg(windows)]
    {
        crate::win32::input::send_key_scancode(_vk, true)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// 统一动作分发：支持 `mouse_left` / `mouse_right` / `mouse_middle` / `key:<Name>` / `gamepad:<Button>`。
pub fn execute_action(action: &str, fixed_x: Option<i32>, fixed_y: Option<i32>) -> bool {
    execute_action_held(action, fixed_x, fixed_y, 25)
}

pub fn execute_action_held(
    action: &str,
    fixed_x: Option<i32>,
    fixed_y: Option<i32>,
    hold_ms: u64,
) -> bool {
    let trimmed = action.trim();
    if trimmed.eq_ignore_ascii_case("mouse_left") {
        #[cfg(windows)]
        return crate::win32::input::send_mouse_click_held(
            crate::win32::input::MouseBtn::Left,
            fixed_x,
            fixed_y,
            hold_ms,
        );
        #[cfg(not(windows))]
        {
            let _ = (fixed_x, fixed_y, hold_ms);
            return true;
        }
    }
    if trimmed.eq_ignore_ascii_case("mouse_right") {
        #[cfg(windows)]
        return crate::win32::input::send_mouse_click_held(
            crate::win32::input::MouseBtn::Right,
            fixed_x,
            fixed_y,
            hold_ms,
        );
        #[cfg(not(windows))]
        return true;
    }
    if trimmed.eq_ignore_ascii_case("mouse_middle") {
        #[cfg(windows)]
        return crate::win32::input::send_mouse_click_held(
            crate::win32::input::MouseBtn::Middle,
            fixed_x,
            fixed_y,
            hold_ms,
        );
        #[cfg(not(windows))]
        return true;
    }
    if let Some(key_name) = trimmed
        .strip_prefix("key:")
        .or_else(|| trimmed.strip_prefix("KEY:"))
    {
        if let Some(vk) = parse_vk_code(key_name) {
            #[cfg(windows)]
            return crate::win32::input::send_key_tap(vk, hold_ms);
            #[cfg(not(windows))]
            {
                let _ = (vk, hold_ms);
                return true;
            }
        }
        return false;
    }
    if let Some(btn) = parse_gamepad_action(trimmed) {
        return crate::gamepad::tap_button(btn, hold_ms.max(25));
    }
    false
}
