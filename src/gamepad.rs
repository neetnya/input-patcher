//! V3 可选模块：虚拟 Xbox 360 手柄支持（基于 ViGEmBus）。
//!
//! 默认构建不启用该模块，避免未安装 ViGEmBus 驱动的机器报错；
//! 使用 `cargo build --release --features gamepad` 即可启用手柄连发、LT/RT 扳机、长按锁定等功能。

use crate::config::GamepadButton;

#[cfg(all(windows, feature = "gamepad"))]
mod imp {
    use crate::config::GamepadButton;
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::{Duration, Instant};
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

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

        /// 按需连接 ViGEmBus；若此前连接失败，每隔 2 秒允许重试（无需重启软件即可识别新装驱动）。
        fn ensure_pad(&mut self) -> Option<&mut Xbox360Wired<Client>> {
            if self.target.is_none() {
                let can_retry = self
                    .last_connect_attempt
                    .map_or(true, |t| t.elapsed() >= Duration::from_secs(2));
                if !can_retry {
                    return None;
                }
                self.last_connect_attempt = Some(Instant::now());
                self.target = Client::connect().ok().and_then(|client| {
                    let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                    target.plugin().ok()?;
                    target.wait_ready().ok()?;
                    Some(target)
                });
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

    pub fn is_supported() -> bool {
        true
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
                state.target = None;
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
            state.target = None;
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
            return false;
        };
        if pad.update(&report).is_err() {
            state.target = None;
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

#[cfg(all(windows, feature = "gamepad"))]
pub use imp::{is_supported, release_all_buttons, set_button_held, tap_button};

#[cfg(not(all(windows, feature = "gamepad")))]
pub fn is_supported() -> bool {
    false
}

#[cfg(not(all(windows, feature = "gamepad")))]
pub fn tap_button(_btn: GamepadButton, _hold_ms: u64) -> bool {
    false
}

#[cfg(not(all(windows, feature = "gamepad")))]
pub fn set_button_held(_btn: GamepadButton, _down: bool) -> bool {
    false
}

#[cfg(not(all(windows, feature = "gamepad")))]
pub fn release_all_buttons() {}
