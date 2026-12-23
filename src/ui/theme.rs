use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Rounding, Stroke, Vec2};

/// Obsidian Glass 设计系统色板（100% 不透明主体避免透出背后文字，保留透明圆角外框）
pub const BG_SHELL: Color32 = Color32::from_rgb(17, 19, 25);
pub const BG_CARD: Color32 = Color32::from_rgb(24, 27, 36);
pub const BG_WELL: Color32 = Color32::from_rgb(13, 15, 21);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(34, 39, 52);
pub const BG_HOVER: Color32 = Color32::from_rgb(44, 50, 66);
pub const BG_ACTIVE: Color32 = Color32::from_rgb(52, 60, 78);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 43, 57);
pub const BORDER_SHELL: Color32 = Color32::from_rgb(54, 61, 80);
pub const BORDER_FOCUS: Color32 = Color32::from_rgb(96, 165, 250);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(238, 242, 249);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(160, 171, 192);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(106, 117, 140);
pub const TEXT_HINT: Color32 = Color32::from_rgb(88, 98, 120);

pub const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(80, 148, 252);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(120, 180, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(12, 26, 50, 50);

pub const LIVE: Color32 = Color32::from_rgb(16, 185, 129);
pub const LIVE_BRIGHT: Color32 = Color32::from_rgb(52, 211, 153);
pub const LIVE_SOFT: Color32 = Color32::from_rgba_premultiplied(3, 30, 21, 42);

pub const AMBER: Color32 = Color32::from_rgb(245, 158, 11);
pub const AMBER_BRIGHT: Color32 = Color32::from_rgb(251, 191, 36);
pub const AMBER_SOFT: Color32 = Color32::from_rgba_premultiplied(40, 26, 2, 42);

pub const DANGER: Color32 = Color32::from_rgb(225, 29, 72);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(244, 63, 94);
pub const DANGER_SOFT: Color32 = Color32::from_rgba_premultiplied(40, 5, 13, 44);
pub const DANGER_BORDER: Color32 = Color32::from_rgb(159, 18, 57);
pub const DANGER_TEXT: Color32 = Color32::from_rgb(254, 205, 211);

pub const RADIUS_SHELL: f32 = 14.0;
pub const RADIUS_CARD: f32 = 10.0;
pub const RADIUS_CTRL: f32 = 7.0;
pub const RADIUS_PILL: f32 = 22.0;

/// 配置 Windows 高清晰度字体栈：
/// 优先使用微软雅黑统一拉丁数字与汉字基线，避免 `17档`、`5 刻度` 混排时数字上飘错位。
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut has_cjk = false;
    for path in [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui_cjk".to_owned(), FontData::from_owned(bytes));
            has_cjk = true;
            break;
        }
    }

    let mut has_mono = false;
    for path in [
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\CascadiaMono.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui_mono".to_owned(), FontData::from_owned(bytes));
            has_mono = true;
            break;
        }
    }

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_cjk {
        prop.insert(0, "ui_cjk".to_owned());
    }

    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    if has_mono {
        mono.insert(0, "ui_mono".to_owned());
    }
    if has_cjk {
        // 混排数值徽章时优先保证中英数字基线完全对齐
        mono.insert(0, "ui_cjk".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn setup_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    // 不设置 override_text_color，以免覆盖 TextEdit 的 hint_text 暗灰提示色
    visuals.override_text_color = None;
    visuals.window_rounding = Rounding::same(RADIUS_CARD);
    visuals.window_fill = BG_CARD;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SHELL);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = BG_WELL;
    visuals.faint_bg_color = BG_CARD;

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(RADIUS_CTRL);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(RADIUS_CTRL);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_FOCUS);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(RADIUS_CTRL);

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.weak_bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(RADIUS_CTRL);

    visuals.widgets.open.bg_fill = BG_ELEVATED;
    visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.rounding = Rounding::same(RADIUS_CTRL);

    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);

    // 锁定暗色主题并同时覆盖浅色槽位，防止系统浅色模式干扰
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(6.0, 6.0);
        style.spacing.button_padding = Vec2::new(8.0, 4.0);
        style.spacing.text_edit_width = 160.0;
        style.spacing.scroll.bar_width = 5.0;
        style.spacing.scroll.bar_inner_margin = 3.0;
        style.spacing.scroll.floating = true;
        style.interaction.tooltip_delay = 0.35;
    });
}
