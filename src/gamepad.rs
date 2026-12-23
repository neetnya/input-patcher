//! V3 可选模块：虚拟 Xbox 360 手柄支持（基于 ViGEmBus）。
//!
//! 默认构建不启用该模块，避免未安装 ViGEmBus 驱动的机器报错；
//! 使用 `cargo build --release --features gamepad` 即可启用手柄商店连发 A、冲刺锁定等功能。

#[cfg(all(windows, feature = "gamepad"))]
mod imp {
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::Duration;
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

    static VIRTUAL_PAD: OnceLock<Mutex<Option<Xbox360Wired<Client>>>> = OnceLock::new();

    fn get_pad() -> &'static Mutex<Option<Xbox360Wired<Client>>> {
        VIRTUAL_PAD.get_or_init(|| {
            let pad = Client::connect().ok().and_then(|client| {
                let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                target.plugin().ok()?;
                target.wait_ready().ok()?;
                Some(target)
            });
            Mutex::new(pad)
        })
    }

    fn parse_xbutton(name: &str) -> Option<u16> {
        match name.trim().to_ascii_uppercase().as_str() {
            "A" => Some(XButtons::A),
            "B" => Some(XButtons::B),
            "X" => Some(XButtons::X),
            "Y" => Some(XButtons::Y),
            "LB" => Some(XButtons::LB),
            "RB" => Some(XButtons::RB),
            "L3" | "LTHUMB" => Some(XButtons::LTHUMB),
            "R3" | "RTHUMB" => Some(XButtons::RTHUMB),
            "START" => Some(XButtons::START),
            "BACK" => Some(XButtons::BACK),
            "UP" => Some(XButtons::UP),
            "DOWN" => Some(XButtons::DOWN),
            "LEFT" => Some(XButtons::LEFT),
            "RIGHT" => Some(XButtons::RIGHT),
            _ => None,
        }
    }

    pub fn tap_button(name: &str, hold_ms: u64) -> bool {
        let Some(mask) = parse_xbutton(name) else {
            return false;
        };
        let Ok(mut guard) = get_pad().lock() else {
            return false;
        };
        let Some(pad) = guard.as_mut() else {
            return false;
        };

        let mut report = XGamepad::default();
        report.buttons.raw = mask;
        if pad.update(&report).is_err() {
            return false;
        }
        thread::sleep(Duration::from_millis(hold_ms));
        report.buttons.raw = 0;
        pad.update(&report).is_ok()
    }
}

#[cfg(all(windows, feature = "gamepad"))]
pub use imp::tap_button;

#[cfg(not(all(windows, feature = "gamepad")))]
pub fn tap_button(_name: &str, _hold_ms: u64) -> bool {
    false
}
