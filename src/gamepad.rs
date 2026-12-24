//! 虚拟 Xbox 360 手柄支持（基于 ViGEmBus）。
//!
//! 按需懒连接 ViGEmBus 驱动；未安装驱动时不影响键鼠与 XInput 手柄监听功能，
//! 安装驱动后无需重启软件即可输出虚拟 Xbox 360 手柄按键、LT/RT 扳机与长按锁定。

#[cfg(not(windows))]
use crate::config::GamepadButton;

#[cfg(windows)]
mod imp {
    use crate::config::GamepadButton;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::{Duration, Instant};
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    const NO_VIRTUAL_SLOT: u8 = u8::MAX;

    /// 当前由本程序通过 ViGEmBus 创建的虚拟 Xbox 360 手柄所占用的 XInput 槽位（0..3），未连接时为 `NO_VIRTUAL_SLOT`。
    /// 供 XInput 监听轮询排除自身注入的虚拟手柄，避免“手柄触发 + 虚拟手柄输出”形成自反馈死锁。
    static VIRTUAL_PAD_SLOT: AtomicU8 = AtomicU8::new(NO_VIRTUAL_SLOT);

    fn probe_connected_xinput_slots() -> [bool; 4] {
        let mut connected = [false; 4];
        for (i, slot) in connected.iter_mut().enumerate() {
            let mut state = XINPUT_STATE::default();
            *slot = unsafe { XInputGetState(i as u32, &mut state) == 0 };
        }
        connected
    }

    fn detect_new_xinput_slot(before: &[bool; 4]) -> Option<u8> {
        for attempt in 0..10 {
            let after = probe_connected_xinput_slots();
            if let Some(idx) = (0..4).find(|&i| after[i] && !before[i]) {
                return Some(idx as u8);
            }
            if attempt < 9 {
                thread::sleep(Duration::from_millis(15));
            }
        }
        None
    }

    struct PadState {
        target: Option<Xbox360Wired<Client>>,
        last_connect_attempt: Option<Instant>,
        held_buttons: u16,
        held_lt: bool,
        held_rt: bool,
    }

    impl PadState {
        fn new() -> Self {
            Self {
                target: None,
                last_connect_attempt: None,
                held_buttons: 0,
                held_lt: false,
                held_rt: false,
            }
        }

        fn reset_connection(&mut self) {
            self.target = None;
            self.held_buttons = 0;
            self.held_lt = false;
            self.held_rt = false;
            VIRTUAL_PAD_SLOT.store(NO_VIRTUAL_SLOT, Ordering::Release);
        }

        /// 按需连接 ViGEmBus；若此前连接失败，每隔 2 秒允许重试（无需重启软件即可识别新装驱动）。
        fn ensure_pad(&mut self) -> Option<&mut Xbox360Wired<Client>> {
            if self.target.is_none() {
                let can_retry = self
                    .last_connect_attempt
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
                if !can_retry {
                    return None;
                }
                self.last_connect_attempt = Some(Instant::now());
                let before_slots = probe_connected_xinput_slots();
                self.target = Client::connect().ok().and_then(|client| {
                    let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                    target.plugin().ok()?;
                    target.wait_ready().ok()?;
                    Some(target)
                });
                if self.target.is_some() {
                    let slot = detect_new_xinput_slot(&before_slots).unwrap_or(NO_VIRTUAL_SLOT);
                    VIRTUAL_PAD_SLOT.store(slot, Ordering::Release);
                } else {
                    VIRTUAL_PAD_SLOT.store(NO_VIRTUAL_SLOT, Ordering::Release);
                }
            }
            self.target.as_mut()
        }

        fn build_report(&self, extra_buttons: u16, extra_lt: bool, extra_rt: bool) -> XGamepad {
            let mut report = XGamepad::default();
            report.buttons.raw = self.held_buttons | extra_buttons;
            report.left_trigger = if self.held_lt || extra_lt { 255 } else { 0 };
            report.right_trigger = if self.held_rt || extra_rt { 255 } else { 0 };
            report
        }
    }

    static VIRTUAL_PAD: OnceLock<Mutex<PadState>> = OnceLock::new();

    fn pad_state() -> &'static Mutex<PadState> {
        VIRTUAL_PAD.get_or_init(|| Mutex::new(PadState::new()))
    }

    fn button_to_xbuttons(btn: GamepadButton) -> Option<u16> {
        match btn {
            GamepadButton::A => Some(XButtons::A),
            GamepadButton::B => Some(XButtons::B),
            GamepadButton::X => Some(XButtons::X),
            GamepadButton::Y => Some(XButtons::Y),
            GamepadButton::Lb => Some(XButtons::LB),
            GamepadButton::Rb => Some(XButtons::RB),
            GamepadButton::L3 => Some(XButtons::LTHUMB),
            GamepadButton::R3 => Some(XButtons::RTHUMB),
            GamepadButton::Start => Some(XButtons::START),
            GamepadButton::Back => Some(XButtons::BACK),
            GamepadButton::Up => Some(XButtons::UP),
            GamepadButton::Down => Some(XButtons::DOWN),
            GamepadButton::Left => Some(XButtons::LEFT),
            GamepadButton::Right => Some(XButtons::RIGHT),
            GamepadButton::Lt | GamepadButton::Rt => None,
        }
    }

    pub fn virtual_slot() -> Option<u32> {
        let slot = VIRTUAL_PAD_SLOT.load(Ordering::Acquire);
        if slot < 4 {
            Some(slot as u32)
        } else {
            None
        }
    }

    pub fn tap_button(btn: GamepadButton, hold_ms: u64) -> bool {
        let extra_mask = button_to_xbuttons(btn).unwrap_or(0);
        let extra_lt = btn == GamepadButton::Lt;
        let extra_rt = btn == GamepadButton::Rt;

        {
            let Ok(mut state) = pad_state().lock() else {
                return false;
            };
            let report = state.build_report(extra_mask, extra_lt, extra_rt);
            let Some(pad) = state.ensure_pad() else {
                return false;
            };
            if pad.update(&report).is_err() {
                state.reset_connection();
                return false;
            }
        }

        thread::sleep(Duration::from_millis(hold_ms));

        let Ok(mut state) = pad_state().lock() else {
            return false;
        };
        let report = state.build_report(0, false, false);
        let Some(pad) = state.target.as_mut() else {
            return false;
        };
        if pad.update(&report).is_err() {
            state.reset_connection();
            return false;
        }
        true
    }

    pub fn set_button_held(btn: GamepadButton, down: bool) -> bool {
        let Ok(mut state) = pad_state().lock() else {
            return false;
        };
        let mut next_buttons = state.held_buttons;
        let mut next_lt = state.held_lt;
        let mut next_rt = state.held_rt;
        match btn {
            GamepadButton::Lt => next_lt = down,
            GamepadButton::Rt => next_rt = down,
            _ => {
                if let Some(mask) = button_to_xbuttons(btn) {
                    if down {
                        next_buttons |= mask;
                    } else {
                        next_buttons &= !mask;
                    }
                }
            }
        }
        let mut report = XGamepad::default();
        report.buttons.raw = next_buttons;
        report.left_trigger = if next_lt { 255 } else { 0 };
        report.right_trigger = if next_rt { 255 } else { 0 };

        let Some(pad) = state.ensure_pad() else {
            if !down {
                state.held_buttons = next_buttons;
                state.held_lt = next_lt;
                state.held_rt = next_rt;
            }
            return false;
        };
        if pad.update(&report).is_err() {
            state.reset_connection();
            return false;
        }
        state.held_buttons = next_buttons;
        state.held_lt = next_lt;
        state.held_rt = next_rt;
        true
    }

    pub fn release_all_buttons() {
        let Ok(mut state) = pad_state().lock() else {
            return;
        };
        if state.held_buttons == 0 && !state.held_lt && !state.held_rt {
            return;
        }
        state.held_buttons = 0;
        state.held_lt = false;
        state.held_rt = false;
        let report = state.build_report(0, false, false);
        if let Some(pad) = state.target.as_mut() {
            let _ = pad.update(&report);
        }
    }
}

#[cfg(windows)]
pub use imp::{release_all_buttons, set_button_held, tap_button, virtual_slot};

#[cfg(not(windows))]
pub fn virtual_slot() -> Option<u32> {
    None
}

#[cfg(not(windows))]
pub fn tap_button(_btn: GamepadButton, _hold_ms: u64) -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_button_held(_btn: GamepadButton, _down: bool) -> bool {
    false
}

#[cfg(not(windows))]
pub fn release_all_buttons() {}
