use crate::config::ScrollDirection;
use std::mem::size_of;
use std::thread;
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// 注入事件标记：低级钩子检测到该 `dwExtraInfo` 时直接放行，彻底避免递归死循环。
pub const INJECTED_MAGIC: usize = 0x4950_5443;

pub const WHEEL_DELTA: i32 = 120;

#[derive(Debug, Clone, Copy)]
pub enum MouseBtn {
    Left,
    Right,
    Middle,
}

/// 注入垂直或水平滚轮事件。
pub fn send_wheel(direction: ScrollDirection, amplitude: u32) -> bool {
    let steps = amplitude.max(1) as i32;
    let (flags, delta) = match direction {
        // Win32 垂直滚轮：负值向下滚，正值向上滚
        ScrollDirection::Down => (MOUSEEVENTF_WHEEL, -WHEEL_DELTA * steps),
        ScrollDirection::Up => (MOUSEEVENTF_WHEEL, WHEEL_DELTA * steps),
        // Win32 水平滚轮：正值向右滚，负值向左滚
        ScrollDirection::Right => (MOUSEEVENTF_HWHEEL, WHEEL_DELTA * steps),
        ScrollDirection::Left => (MOUSEEVENTF_HWHEEL, -WHEEL_DELTA * steps),
    };

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: delta as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECTED_MAGIC,
            },
        },
    };

    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

/// 注入鼠标点击；当提供 `fixed_x` / `fixed_y` 时先绝对定位到虚拟桌面坐标。
pub fn send_mouse_click(btn: MouseBtn, fixed_x: Option<i32>, fixed_y: Option<i32>) -> bool {
    send_mouse_click_held(btn, fixed_x, fixed_y, 20)
}

/// 注入鼠标点击并指定按下保持时长 `hold_ms`，高频连发时可缩短保持时间以保证节奏准确。
pub fn send_mouse_click_held(
    btn: MouseBtn,
    fixed_x: Option<i32>,
    fixed_y: Option<i32>,
    hold_ms: u64,
) -> bool {
    let (down_flag, up_flag) = match btn {
        MouseBtn::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseBtn::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseBtn::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };

    let mut move_flags = Default::default();
    let mut abs_x = 0;
    let mut abs_y = 0;
    if let (Some(x), Some(y)) = (fixed_x, fixed_y) {
        let (nx, ny) = to_virtual_desktop_abs(x, y);
        abs_x = nx;
        abs_y = ny;
        move_flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    }

    let down = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: abs_x,
                dy: abs_y,
                mouseData: 0,
                dwFlags: move_flags | down_flag,
                time: 0,
                dwExtraInfo: INJECTED_MAGIC,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: abs_x,
                dy: abs_y,
                mouseData: 0,
                dwFlags: move_flags | up_flag,
                time: 0,
                dwExtraInfo: INJECTED_MAGIC,
            },
        },
    };

    unsafe {
        let s1 = SendInput(&[down], size_of::<INPUT>() as i32);
        if s1 != 1 {
            return false;
        }
        let hold = hold_ms.clamp(4, 50);
        thread::sleep(Duration::from_millis(hold));
        SendInput(&[up], size_of::<INPUT>() as i32) == 1
    }
}

/// 通过硬件扫描码（`KEYEVENTF_SCANCODE`）注入按键按下或抬起，兼容 DirectInput / Unity / UE 游戏；
/// 若目标为鼠标侧键（`XButton1` / `XButton2`）则自动转为鼠标侧键注入，若无对应扫描码则回退至虚拟键码模式。
pub fn send_key_scancode(vk: u16, key_up: bool) -> bool {
    if vk == 0x05 || vk == 0x06 {
        let xbtn = if vk == 0x05 { 1u32 } else { 2u32 };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: xbtn,
                    dwFlags: if key_up {
                        MOUSEEVENTF_XUP
                    } else {
                        MOUSEEVENTF_XDOWN
                    },
                    time: 0,
                    dwExtraInfo: INJECTED_MAGIC,
                },
            },
        };
        return unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 };
    }

    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut flags = if scan != 0 {
        KEYEVENTF_SCANCODE
    } else {
        Default::default()
    };
    if is_extended_vk(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }

    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if scan != 0 {
                    Default::default()
                } else {
                    VIRTUAL_KEY(vk)
                },
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECTED_MAGIC,
            },
        },
    };

    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

/// 完整敲击一次按键，按下与抬起之间保留 `hold_ms`，防止游戏帧循环漏检。
pub fn send_key_tap(vk: u16, hold_ms: u64) -> bool {
    if !send_key_scancode(vk, false) {
        return false;
    }
    let hold = hold_ms.clamp(4, 50);
    thread::sleep(Duration::from_millis(hold));
    send_key_scancode(vk, true)
}

fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 // PageUp, PageDown, End, Home, Left, Up, Right, Down
            | 0x2D  // Insert
            | 0x2E  // Delete
            | 0x6F  // Num/ (VK_DIVIDE)
            | 0xA3  // RCtrl
            | 0xA5  // RAlt
    )
}

fn to_virtual_desktop_abs(x: i32, y: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = (GetSystemMetrics(SM_CXVIRTUALSCREEN) - 1).max(1) as i64;
        let vh = (GetSystemMetrics(SM_CYVIRTUALSCREEN) - 1).max(1) as i64;
        let nx = (((x - vx) as i64 * 65535 + vw / 2) / vw) as i32;
        let ny = (((y - vy) as i64 * 65535 + vh / 2) / vh) as i32;
        (nx, ny)
    }
}
