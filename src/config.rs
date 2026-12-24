use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const MIN_SPEED: u32 = 1;
pub const MAX_SPEED: u32 = 40;
pub const DEFAULT_SPEED: u32 = 22;

pub const MIN_AMPLITUDE: u32 = 1;
pub const MAX_AMPLITUDE: u32 = 20;
pub const DEFAULT_AMPLITUDE: u32 = 5;

pub const MIN_REPEAT_INTERVAL_MS: u32 = 20;
pub const MAX_REPEAT_SLIDER_MS: u32 = 60_000;
pub const MAX_REPEAT_INTERVAL_MS: u32 = 3_600_000;
pub const DEFAULT_REPEAT_INTERVAL_MS: u32 = 200;

/// XInput 标准手柄按键集合（含 14 个数字键与 LT/RT 模拟扳机）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GamepadButton {
    A = 0,
    B = 1,
    X = 2,
    Y = 3,
    Lb = 4,
    Rb = 5,
    Lt = 6,
    Rt = 7,
    L3 = 8,
    R3 = 9,
    Start = 10,
    Back = 11,
    Up = 12,
    Down = 13,
    Left = 14,
    Right = 15,
}

impl GamepadButton {
    pub const ALL: [GamepadButton; 16] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::Lb,
        Self::Rb,
        Self::Lt,
        Self::Rt,
        Self::L3,
        Self::R3,
        Self::Start,
        Self::Back,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    /// 规范键名（写入 `gamepad:<Name>`）
    pub const fn as_name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::Lb => "LB",
            Self::Rb => "RB",
            Self::Lt => "LT",
            Self::Rt => "RT",
            Self::L3 => "L3",
            Self::R3 => "R3",
            Self::Start => "Start",
            Self::Back => "Back",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// 统一配置格式：`gamepad:<Name>`（与键盘 A/B/X/Y/Up/Down 等严格区分，避免冲突）
    pub fn to_action_string(self) -> String {
        format!("gamepad:{}", self.as_name())
    }

    /// 对应的 XInput `wButtons` 位掩码；`LT` / `RT` 为模拟扳机轴，返回 `None`。
    pub const fn xinput_bit(self) -> Option<u16> {
        match self {
            Self::Up => Some(0x0001),
            Self::Down => Some(0x0002),
            Self::Left => Some(0x0004),
            Self::Right => Some(0x0008),
            Self::Start => Some(0x0010),
            Self::Back => Some(0x0020),
            Self::L3 => Some(0x0040),
            Self::R3 => Some(0x0080),
            Self::Lb => Some(0x0100),
            Self::Rb => Some(0x0200),
            Self::A => Some(0x1000),
            Self::B => Some(0x2000),
            Self::X => Some(0x4000),
            Self::Y => Some(0x8000),
            Self::Lt | Self::Rt => None,
        }
    }
}

/// 解析纯手柄键名（如 `"A"` / `"LB"` / `"LT"` / `"L3"` / `"DPAD_UP"`）。
pub fn parse_gamepad_button_name(name: &str) -> Option<GamepadButton> {
    match name.trim().to_ascii_uppercase().as_str() {
        "A" => Some(GamepadButton::A),
        "B" => Some(GamepadButton::B),
        "X" => Some(GamepadButton::X),
        "Y" => Some(GamepadButton::Y),
        "LB" | "L1" | "LSHOULDER" | "LEFT_SHOULDER" => Some(GamepadButton::Lb),
        "RB" | "R1" | "RSHOULDER" | "RIGHT_SHOULDER" => Some(GamepadButton::Rb),
        "LT" | "L2" | "LTRIGGER" | "LEFT_TRIGGER" => Some(GamepadButton::Lt),
        "RT" | "R2" | "RTRIGGER" | "RIGHT_TRIGGER" => Some(GamepadButton::Rt),
        "L3" | "LS" | "LTHUMB" | "LEFT_THUMB" => Some(GamepadButton::L3),
        "R3" | "RS" | "RTHUMB" | "RIGHT_THUMB" => Some(GamepadButton::R3),
        "START" | "MENU" | "OPTIONS" => Some(GamepadButton::Start),
        "BACK" | "VIEW" | "SELECT" | "SHARE" => Some(GamepadButton::Back),
        "UP" | "DPAD_UP" => Some(GamepadButton::Up),
        "DOWN" | "DPAD_DOWN" => Some(GamepadButton::Down),
        "LEFT" | "DPAD_LEFT" => Some(GamepadButton::Left),
        "RIGHT" | "DPAD_RIGHT" => Some(GamepadButton::Right),
        _ => None,
    }
}

/// 解析带 `gamepad:` 前缀的动作/触发键字符串（如 `"gamepad:A"`、`"gamepad:RT"`）。
pub fn parse_gamepad_action(action: &str) -> Option<GamepadButton> {
    let trimmed = action.trim();
    let rest = trimmed
        .strip_prefix("gamepad:")
        .or_else(|| trimmed.strip_prefix("GAMEPAD:"))
        .or_else(|| {
            if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("gamepad:") {
                Some(&trimmed[8..])
            } else {
                None
            }
        })?;
    parse_gamepad_button_name(rest)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub profiles: Vec<ProfileConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub toggle_hotkey: String,
    pub always_on_top: bool,
    pub pause_on_hover_hud: bool,
    pub double_esc_panic: bool,
    pub release_on_window_change: bool,
    pub hud_x: Option<i32>,
    pub hud_y: Option<i32>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            toggle_hotkey: "S".to_string(),
            always_on_top: false,
            pause_on_hover_hud: true,
            double_esc_panic: true,
            release_on_window_change: true,
            hud_x: None,
            hud_y: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileMode {
    #[default]
    Scroll,
    Repeat,
    Macro,
    KeyPatch,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    #[default]
    Down,
    Up,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerMode {
    #[default]
    Toggle,
    Hold,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollConfig {
    pub speed: u32,
    pub amplitude: u32,
    pub direction: ScrollDirection,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            speed: DEFAULT_SPEED,
            amplitude: DEFAULT_AMPLITUDE,
            direction: ScrollDirection::Down,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RepeatConfig {
    /// 目标动作："mouse_left" / "mouse_right" / "mouse_middle" / "key:Enter" / "gamepad:A"
    pub target: String,
    pub interval_ms: u32,
    pub trigger: TriggerMode,
    /// trigger == Hold 时生效的按住触发键（如 "F" / "XButton1" / "gamepad:RB"）
    pub hold_trigger_key: Option<String>,
    /// 随机抖动百分比（0~30）
    pub jitter_percent: u8,
    /// 最大执行次数（0 表示无限）
    pub max_count: u64,
    /// 最大运行秒数（0 表示无限）
    pub max_duration_secs: u64,
    pub fixed_x: Option<i32>,
    pub fixed_y: Option<i32>,
}

impl Default for RepeatConfig {
    fn default() -> Self {
        Self {
            target: String::new(),
            interval_ms: 200,
            trigger: TriggerMode::Toggle,
            hold_trigger_key: None,
            jitter_percent: 10,
            max_count: 0,
            max_duration_secs: 0,
            fixed_x: None,
            fixed_y: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemapRule {
    pub from: String,
    pub to: String,
    pub fixed_x: Option<i32>,
    pub fixed_y: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToggleHoldRule {
    pub trigger: String,
    pub target: String,
    #[serde(default = "default_cancel_keys")]
    pub cancel_keys: Vec<String>,
}

fn default_cancel_keys() -> Vec<String> {
    vec!["Esc".to_string(), "Tab".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroStep {
    pub action: String,
    pub delay_ms: u32,
    pub fixed_x: Option<i32>,
    pub fixed_y: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileConfig {
    pub name: String,
    pub processes: Vec<String>,
    pub mode: ProfileMode,
    pub scroll: ScrollConfig,
    pub repeat: RepeatConfig,
    pub remaps: Vec<RemapRule>,
    pub toggle_holds: Vec<ToggleHoldRule>,
    pub macro_steps: Vec<MacroStep>,
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self::default_scroll()
    }
}

impl ProfileConfig {
    pub fn default_scroll() -> Self {
        Self {
            name: "自动滚轮".to_string(),
            processes: Vec::new(),
            mode: ProfileMode::Scroll,
            scroll: ScrollConfig::default(),
            repeat: RepeatConfig::default(),
            remaps: Vec::new(),
            toggle_holds: Vec::new(),
            macro_steps: Vec::new(),
        }
    }

    pub fn matches_process(&self, proc_name: &str) -> bool {
        self.processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case(proc_name))
    }
}

/// 沿用原 AutoScroll.ScrollService 的 1~40 档均匀速度曲线：
/// 1 -> 2000ms，20 -> 290ms，21 -> 200ms，22 -> 192ms，40 -> 50ms。
pub fn compute_scroll_interval_ms(speed: u32) -> u32 {
    let s = speed.clamp(MIN_SPEED, MAX_SPEED);
    if s >= 21 {
        let ms = 200.0 - (s - 21) as f64 * (150.0 / 19.0);
        ms.round() as u32
    } else {
        2000 - (s - 1) * 90
    }
}

/// 简易确定性伪随机抖动（避免引入 rand 依赖），返回在 `[base * (1 - pct), base * (1 + pct)]` 内的值。
pub fn apply_jitter_ms(base_ms: u32, jitter_percent: u8, seed: u64) -> u32 {
    let pct = jitter_percent.min(40) as f64 / 100.0;
    if pct <= 0.0 || base_ms < 10 {
        return base_ms.max(10);
    }
    // SplitMix64 混合一步，得到 [-1.0, 1.0] 的均匀分布
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let unit = (z as f64) / (u64::MAX as f64); // [0, 1]
    let factor = 1.0 + (unit * 2.0 - 1.0) * pct;
    ((base_ms as f64) * factor).round().max(10.0) as u32
}

/// 将可读键名解析为 Win32 Virtual-Key 码（VK_*）。
pub fn parse_vk_code(name: &str) -> Option<u16> {
    let trimmed = name.trim();
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    match upper.as_str() {
        "ENTER" | "RETURN" => Some(0x0D),
        "SPACE" => Some(0x20),
        "ESC" | "ESCAPE" => Some(0x1B),
        "TAB" => Some(0x09),
        "BACKSPACE" | "BS" => Some(0x08),
        "SHIFT" => Some(0x10),
        "LSHIFT" => Some(0xA0),
        "RSHIFT" => Some(0xA1),
        "CTRL" | "CONTROL" => Some(0x11),
        "LCTRL" => Some(0xA2),
        "RCTRL" => Some(0xA3),
        "ALT" | "MENU" => Some(0x12),
        "LALT" => Some(0xA4),
        "RALT" => Some(0xA5),
        "UP" => Some(0x26),
        "DOWN" => Some(0x28),
        "LEFT" => Some(0x25),
        "RIGHT" => Some(0x27),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "F15" => Some(0x7E),
        "XBUTTON1" => Some(0x05),
        "XBUTTON2" => Some(0x06),
        "CAPSLOCK" | "CAPS" => Some(0x14),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "NUM0" => Some(0x60),
        "NUM1" => Some(0x61),
        "NUM2" => Some(0x62),
        "NUM3" => Some(0x63),
        "NUM4" => Some(0x64),
        "NUM5" => Some(0x65),
        "NUM6" => Some(0x66),
        "NUM7" => Some(0x67),
        "NUM8" => Some(0x68),
        "NUM9" => Some(0x69),
        "NUM*" | "NUMMUL" => Some(0x6A),
        "NUM+" | "NUMADD" => Some(0x6B),
        "NUM-" | "NUMSUB" => Some(0x6D),
        "NUM." | "NUMDEC" => Some(0x6E),
        "NUM/" | "NUMDIV" => Some(0x6F),
        ";" | "SEMICOLON" => Some(0xBA),
        "=" | "EQUAL" => Some(0xBB),
        "," | "COMMA" => Some(0xBC),
        "-" | "MINUS" => Some(0xBD),
        "." | "PERIOD" => Some(0xBE),
        "/" | "SLASH" => Some(0xBF),
        "`" | "GRAVE" => Some(0xC0),
        "[" | "LBRACKET" => Some(0xDB),
        "\\" | "BACKSLASH" => Some(0xDC),
        "]" | "RBRACKET" => Some(0xDD),
        "'" | "QUOTE" => Some(0xDE),
        _ => None,
    }
}

/// 将 Win32 Virtual-Key 码转换为可读键名，供“按键录制”写回配置。
pub fn vk_to_key_name(vk: u16) -> Option<String> {
    if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        return Some((vk as u8 as char).to_string());
    }
    let name = match vk {
        0x05 => "XButton1",
        0x06 => "XButton2",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x10 => "Shift",
        0x11 => "Ctrl",
        0x12 => "Alt",
        0x14 => "CapsLock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2D => "Insert",
        0x2E => "Delete",
        0x60 => "Num0",
        0x61 => "Num1",
        0x62 => "Num2",
        0x63 => "Num3",
        0x64 => "Num4",
        0x65 => "Num5",
        0x66 => "Num6",
        0x67 => "Num7",
        0x68 => "Num8",
        0x69 => "Num9",
        0x6A => "Num*",
        0x6B => "Num+",
        0x6D => "Num-",
        0x6E => "Num.",
        0x6F => "Num/",
        0x70 => "F1",
        0x71 => "F2",
        0x72 => "F3",
        0x73 => "F4",
        0x74 => "F5",
        0x75 => "F6",
        0x76 => "F7",
        0x77 => "F8",
        0x78 => "F9",
        0x79 => "F10",
        0x7A => "F11",
        0x7B => "F12",
        0x7E => "F15",
        0xA0 => "LShift",
        0xA1 => "RShift",
        0xA2 => "LCtrl",
        0xA3 => "RCtrl",
        0xA4 => "LAlt",
        0xA5 => "RAlt",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => return None,
    };
    Some(name.to_string())
}

/// 配置文件路径：可执行文件同目录的 `config.toml`（绿色便携）
pub fn config_file_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("config.toml")))
        .unwrap_or_else(|| PathBuf::from("config.toml"))
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    if !path.exists() {
        let cfg = AppConfig::default();
        let _ = save_config(&cfg);
        return cfg;
    }
    match fs::read_to_string(&path) {
        Ok(content) => match toml::from_str(&content) {
            Ok(cfg) => cfg,
            Err(_) => {
                // 配置解析失败时备份原文件，避免后续自动保存静默覆盖用户配置
                let backup = path.with_extension("toml.bak");
                let _ = fs::copy(&path, &backup);
                AppConfig::default()
            }
        },
        Err(_) => AppConfig::default(),
    }
}

/// 原子写入配置文件，避免异常退出导致配置损坏。
pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_speed_curve_matches_original_autoscroll() {
        assert_eq!(compute_scroll_interval_ms(1), 2000);
        assert_eq!(compute_scroll_interval_ms(20), 290);
        assert_eq!(compute_scroll_interval_ms(21), 200);
        assert_eq!(compute_scroll_interval_ms(22), 192);
        assert_eq!(compute_scroll_interval_ms(40), 50);
    }

    #[test]
    fn jitter_stays_within_bounds() {
        for seed in 0..100 {
            let v = apply_jitter_ms(200, 15, seed);
            assert!((170..=230).contains(&v), "got {v} for seed {seed}");
        }
    }

    #[test]
    fn default_config_roundtrips_toml() {
        let cfg = AppConfig::default();
        assert!(cfg.profiles.is_empty());
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&text).unwrap();
        assert!(parsed.profiles.is_empty());

        let mut with_p = AppConfig::default();
        with_p.profiles.push(ProfileConfig::default_scroll());
        let text2 = toml::to_string_pretty(&with_p).unwrap();
        let parsed2: AppConfig = toml::from_str(&text2).unwrap();
        assert_eq!(parsed2.profiles.len(), 1);
        assert_eq!(parsed2.profiles[0].scroll.speed, DEFAULT_SPEED);
    }

    #[test]
    fn vk_parser_handles_common_keys() {
        assert_eq!(parse_vk_code("Enter"), Some(0x0D));
        assert_eq!(parse_vk_code("LShift"), Some(0xA0));
        assert_eq!(parse_vk_code("s"), Some(0x53));
        assert_eq!(parse_vk_code("F15"), Some(0x7E));
        assert_eq!(parse_vk_code("Num/"), Some(0x6F));
        assert_eq!(parse_vk_code("XButton1"), Some(0x05));
        assert_eq!(parse_vk_code("XButton2"), Some(0x06));
        for vk in [0x05, 0x06, 0x0D, 0x20, 0x45, 0x6F, 0x70, 0x77, 0xA0, 0xA2] {
            let name = vk_to_key_name(vk).unwrap();
            assert_eq!(parse_vk_code(&name), Some(vk));
        }
    }

    #[test]
    fn gamepad_button_roundtrips() {
        for btn in GamepadButton::ALL {
            let act = btn.to_action_string();
            assert_eq!(parse_gamepad_action(&act), Some(btn));
            assert_eq!(parse_gamepad_button_name(btn.as_name()), Some(btn));
        }
        assert_eq!(parse_gamepad_action("GAMEPAD:rt"), Some(GamepadButton::Rt));
        assert_eq!(parse_gamepad_action("Gamepad:L2"), Some(GamepadButton::Lt));
        assert_eq!(parse_gamepad_action("A"), None);
        assert_eq!(parse_vk_code("gamepad:A"), None);
    }
}
