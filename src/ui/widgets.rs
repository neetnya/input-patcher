use crate::ui::icons::{paint_icon, Icon};
use crate::ui::theme::*;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveTone {
    Idle,
    Running,
    HoldOrPaused,
    Error,
}

impl LiveTone {
    pub fn color(self) -> Color32 {
        match self {
            Self::Idle => TEXT_MUTED,
            Self::Running => LIVE,
            Self::HoldOrPaused => AMBER,
            Self::Error => DANGER_HOVER,
        }
    }

    pub fn bright(self) -> Color32 {
        match self {
            Self::Idle => TEXT_SECONDARY,
            Self::Running => LIVE_BRIGHT,
            Self::HoldOrPaused => AMBER_BRIGHT,
            Self::Error => DANGER_TEXT,
        }
    }

    pub fn soft(self) -> Color32 {
        match self {
            Self::Idle => Color32::from_rgba_unmultiplied(106, 117, 140, 28),
            Self::Running => LIVE_SOFT,
            Self::HoldOrPaused => AMBER_SOFT,
            Self::Error => DANGER_SOFT,
        }
    }
}

/// 呼吸态状态圆点（运行中带柔和扩散光环）
pub fn paint_status_dot(ui: &mut Ui, center: Pos2, tone: LiveTone) {
    let painter = ui.painter();
    let base = tone.color();

    if matches!(tone, LiveTone::Running | LiveTone::HoldOrPaused) {
        let t = ui.input(|i| i.time) as f32;
        let pulse = (t * 3.0).sin() * 0.5 + 0.5;
        let halo_r = 4.2 + pulse * 2.8;
        let halo_alpha = ((1.0 - pulse * 0.72) * 85.0) as u8;
        let halo = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), halo_alpha);
        painter.circle_filled(center, halo_r, halo);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    painter.circle_filled(center, 3.6, base);
}

/// 带呼吸圆点的精简状态胶囊
pub fn status_pill(ui: &mut Ui, text: &str, tone: LiveTone) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, tone.bright());
    let needed_w = galley.size().x + 26.0;
    let truncated = needed_w > 168.0;
    let w = needed_w.min(168.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click_and_drag());

    {
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(11.0), tone.soft());
        painter.rect_stroke(
            rect,
            Rounding::same(11.0),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(
                    tone.color().r(),
                    tone.color().g(),
                    tone.color().b(),
                    75,
                ),
            ),
        );
    }

    let dot_center = Pos2::new(rect.left() + 10.0, rect.center().y);
    paint_status_dot(ui, dot_center, tone);

    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 18.0, rect.top()),
        Pos2::new(rect.right() - 6.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(text_rect).galley(
        Pos2::new(text_rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        tone.bright(),
    );

    if truncated {
        resp.on_hover_text(text)
    } else {
        resp
    }
}

/// 矢量图标按钮（清晰悬停态、激活态、危险态）
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    active: bool,
    danger: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let down = resp.is_pointer_button_down_on();

    let (bg, border, fg) = if danger {
        if down {
            (DANGER, DANGER_HOVER, Color32::WHITE)
        } else if hovered {
            (DANGER_SOFT, DANGER_BORDER, DANGER_TEXT)
        } else {
            (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT_MUTED)
        }
    } else if active {
        (ACCENT_SOFT, ACCENT, ACCENT_BRIGHT)
    } else if down {
        (BG_ACTIVE, BORDER_SHELL, Color32::WHITE)
    } else if hovered {
        (BG_HOVER, BORDER_SUBTLE, TEXT_PRIMARY)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT_SECONDARY)
    };

    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(RADIUS_CTRL), bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(rect, Rounding::same(RADIUS_CTRL), Stroke::new(1.0_f32, border));
    }

    let icon_rect = rect.shrink(size * 0.2);
    paint_icon(painter, icon, icon_rect, fg);

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// 顶部主启停按钮（带矢量播放/停止图标与微光质感）
pub fn hero_toggle_button(
    ui: &mut Ui,
    active: bool,
    label: &str,
    size: Vec2,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let down = resp.is_pointer_button_down_on();

    let (bg, border) = if active {
        if down {
            (Color32::from_rgb(190, 18, 60), DANGER_HOVER)
        } else if hovered {
            (DANGER_HOVER, Color32::from_rgb(251, 113, 133))
        } else {
            (DANGER, Color32::from_rgb(244, 63, 94))
        }
    } else if down {
        (Color32::from_rgb(37, 99, 235), ACCENT_BRIGHT)
    } else if hovered {
        (ACCENT_HOVER, ACCENT_BRIGHT)
    } else {
        (ACCENT, Color32::from_rgb(96, 165, 250))
    };

    let painter = ui.painter();
    let rounding = Rounding::same(size.y * 0.5).at_most(9.0);
    painter.rect_filled(rect, rounding, bg);
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, border));

    let font = FontId::proportional(13.0);
    let galley = painter.layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let icon_sz = 13.0;
    let gap = 5.0;
    let total_w = icon_sz + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;

    let icon_rect = Rect::from_center_size(
        Pos2::new(start_x + icon_sz * 0.5, rect.center().y),
        Vec2::splat(icon_sz),
    );
    paint_icon(
        painter,
        if active { Icon::Stop } else { Icon::Play },
        icon_rect,
        Color32::WHITE,
    );
    painter.galley(
        Pos2::new(start_x + icon_sz + gap, rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// 高质感精度滑块参数配置
pub struct PrecisionSliderSpec<'a> {
    pub id_salt: &'a str,
    pub label: &'a str,
    pub badge_text: &'a str,
    pub min: u32,
    pub max: u32,
    pub default_val: u32,
    pub wheel_step: i32,
    pub logarithmic: bool,
    pub accent: Color32,
}

/// 自定义高质感精度滑块：
/// - 按下即刻定位、拖拽丝滑高帧率跟随
/// - 右侧内置 `-` / `+` 微调步进按钮 + 等宽数值胶囊
/// - 悬停滚轮微调（并消费滚轮事件防止外层滚动区跟着乱滚）
/// - 双击轨道恢复默认值
pub fn precision_slider_u32(
    ui: &mut Ui,
    value: &mut u32,
    spec: PrecisionSliderSpec<'_>,
) -> bool {
    let PrecisionSliderSpec {
        id_salt,
        label,
        badge_text,
        min,
        max,
        default_val,
        wheel_step,
        logarithmic,
        accent,
    } = spec;
    let mut changed = false;
    let step_abs = wheel_step.unsigned_abs().max(1);

    // 标题 + 右对齐 [- 数值胶囊 +] 微调组
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(12.0)
                .color(TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let step_btn = |ui: &mut Ui, sym: &str, enabled: bool| -> bool {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
                let (bg, border, fg) = if !enabled {
                    (BG_WELL, BORDER_SUBTLE, TEXT_HINT)
                } else if resp.is_pointer_button_down_on() {
                    (BG_ACTIVE, ACCENT, Color32::WHITE)
                } else if resp.hovered() {
                    (BG_HOVER, BORDER_SHELL, Color32::WHITE)
                } else {
                    (BG_WELL, BORDER_SUBTLE, TEXT_SECONDARY)
                };
                ui.painter().rect_filled(r, Rounding::same(5.0), bg);
                ui.painter()
                    .rect_stroke(r, Rounding::same(5.0), Stroke::new(1.0_f32, border));
                ui.painter().text(
                    Pos2::new(r.center().x, r.center().y - 0.5),
                    Align2::CENTER_CENTER,
                    sym,
                    FontId::proportional(13.0),
                    fg,
                );
                enabled && resp.clicked()
            };

            if step_btn(ui, "+", *value < max) {
                let next = (*value).saturating_add(step_abs).min(max);
                if *value != next {
                    *value = next;
                    changed = true;
                }
            }

            let font = FontId::monospace(11.5);
            let galley = ui
                .painter()
                .layout_no_wrap(badge_text.to_string(), font, TEXT_PRIMARY);
            let pad = Vec2::new(7.0, 2.0);
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(galley.size().x + pad.x * 2.0, 20.0),
                Sense::hover(),
            );
            ui.painter().rect_filled(rect, Rounding::same(5.0), BG_WELL);
            ui.painter().rect_stroke(
                rect,
                Rounding::same(5.0),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );
            ui.painter().galley(
                Pos2::new(rect.left() + pad.x, rect.center().y - galley.size().y * 0.5),
                galley,
                TEXT_PRIMARY,
            );

            if step_btn(ui, "−", *value > min) {
                let next = (*value).saturating_sub(step_abs).max(min);
                if *value != next {
                    *value = next;
                    changed = true;
                }
            }
        });
    });

    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui
        .push_id(id_salt, |ui| {
            ui.allocate_exact_size(desired, Sense::click_and_drag())
        })
        .inner;

    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let thumb_pad = 8.0;
    let rail_left = rect.left() + thumb_pad;
    let rail_right = (rect.right() - thumb_pad).max(rail_left + 1.0);
    let rail_w = rail_right - rail_left;

    let to_norm = |v: u32| -> f32 {
        let clamped = v.clamp(min, max);
        if max <= min {
            return 0.0;
        }
        if logarithmic && min > 0 {
            let lmin = (min as f32).ln();
            let lmax = (max as f32).ln();
            (((clamped as f32).ln() - lmin) / (lmax - lmin)).clamp(0.0, 1.0)
        } else {
            ((clamped - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        }
    };

    let from_norm = |t: f32| -> u32 {
        let t = t.clamp(0.0, 1.0);
        if logarithmic && min > 0 {
            let lmin = (min as f32).ln();
            let lmax = (max as f32).ln();
            (lmin + t * (lmax - lmin)).exp().round().clamp(min as f32, max as f32) as u32
        } else {
            (min as f32 + t * (max - min) as f32).round().clamp(min as f32, max as f32) as u32
        }
    };

    // 双击复位默认值；按下即刻响应定位，拖动实时高帧率跟随
    if resp.double_clicked() {
        let next = default_val.clamp(min, max);
        if *value != next {
            *value = next;
            changed = true;
        }
    } else if resp.is_pointer_button_down_on() || resp.dragged() {
        ui.ctx().request_repaint();
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let t = ((pos.x - rail_left) / rail_w).clamp(0.0, 1.0);
            let next = from_norm(t);
            if *value != next {
                *value = next;
                changed = true;
            }
        }
    }

    // 悬停滚轮微调（主动消费滚轮事件，避免外层 ScrollArea 跟着滚动）
    if resp.hovered() {
        let scroll_y = ui.input_mut(|i| {
            let y = i.raw_scroll_delta.y;
            if y.abs() > 0.1 {
                i.raw_scroll_delta.y = 0.0;
                i.smooth_scroll_delta.y = 0.0;
            }
            y
        });
        if scroll_y.abs() > 0.1 {
            let dir = if scroll_y > 0.0 { 1 } else { -1 };
            let next = (*value as i64 + (dir * wheel_step) as i64)
                .clamp(min as i64, max as i64) as u32;
            if *value != next {
                *value = next;
                changed = true;
            }
        }
    }

    let norm = to_norm(*value);
    let cy = rect.center().y;
    let thumb_x = rail_left + norm * rail_w;
    let active_drag = resp.is_pointer_button_down_on() || resp.dragged();
    let hovered = resp.hovered() || active_drag;

    let painter = ui.painter();

    // 凹槽轨道（加粗至 6px 更易瞄准）
    let rail_rect = Rect::from_min_max(
        Pos2::new(rail_left, cy - 3.0),
        Pos2::new(rail_right, cy + 3.0),
    );
    painter.rect_filled(rail_rect, Rounding::same(3.0), BG_WELL);
    painter.rect_stroke(rail_rect, Rounding::same(3.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    // 已填充高亮轨道
    if thumb_x > rail_left + 1.0 {
        let fill_rect = Rect::from_min_max(
            Pos2::new(rail_left, cy - 3.0),
            Pos2::new(thumb_x, cy + 3.0),
        );
        painter.rect_filled(fill_rect, Rounding::same(3.0), accent);
    }

    // 滑块圆钮 + 悬停光晕
    let thumb_center = Pos2::new(thumb_x, cy);
    if hovered {
        let glow = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
        painter.circle_filled(thumb_center, 10.5, glow);
    }
    let knob_r = if active_drag {
        7.2
    } else if hovered {
        6.8
    } else {
        6.0
    };
    painter.circle_filled(thumb_center, knob_r, Color32::WHITE);
    painter.circle_stroke(thumb_center, knob_r, Stroke::new(1.8_f32, accent));

    resp.on_hover_text("点按/拖动调值 · 滚轮或右侧 ± 微调 · 双击恢复默认");
    changed
}

/// 精简凹槽分段选择器（支持等宽 2/3/4 项，可选内置矢量图标）
pub fn segmented_bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    items: &[(T, &str, Option<Icon>)],
    current: &mut T,
    height: f32,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let mut changed = false;
    let total_w = ui.available_width();
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(outer, Rounding::same(8.0), BG_WELL);
    painter.rect_stroke(outer, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let pad = 3.0;
    let inner = outer.shrink(pad);
    let gap = 3.0;
    let count = items.len() as f32;
    let seg_w = (inner.width() - gap * (count - 1.0)) / count;

    for (idx, (val, label, icon)) in items.iter().enumerate() {
        let left = inner.left() + idx as f32 * (seg_w + gap);
        let seg_rect = Rect::from_min_max(
            Pos2::new(left, inner.top()),
            Pos2::new(left + seg_w, inner.bottom()),
        );
        let seg_id = ui.id().with(("seg", idx, *label));
        let resp = ui.interact(seg_rect, seg_id, Sense::click());
        let selected = *current == *val;

        if selected {
            painter.rect_filled(seg_rect, Rounding::same(6.0), BG_ELEVATED);
            painter.rect_stroke(
                seg_rect,
                Rounding::same(6.0),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(96, 165, 250, 120)),
            );
        } else if resp.hovered() {
            painter.rect_filled(
                seg_rect,
                Rounding::same(6.0),
                Color32::from_rgba_unmultiplied(44, 50, 66, 140),
            );
        }

        let fg = if selected {
            Color32::WHITE
        } else if resp.hovered() {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };

        let font = FontId::proportional(12.0);
        let galley = painter.layout_no_wrap((*label).to_string(), font, fg);

        if let Some(ic) = icon {
            let icon_sz = 12.0;
            let icon_gap = 4.0;
            let content_w = icon_sz + icon_gap + galley.size().x;
            let start_x = seg_rect.center().x - content_w * 0.5;
            let icon_rect = Rect::from_center_size(
                Pos2::new(start_x + icon_sz * 0.5, seg_rect.center().y),
                Vec2::splat(icon_sz),
            );
            paint_icon(painter, *ic, icon_rect, if selected { ACCENT_BRIGHT } else { fg });
            painter.galley(
                Pos2::new(
                    start_x + icon_sz + icon_gap,
                    seg_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                fg,
            );
        } else {
            painter.galley(
                Pos2::new(
                    seg_rect.center().x - galley.size().x * 0.5,
                    seg_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                fg,
            );
        }

        if resp.clicked() && !selected {
            *current = *val;
            changed = true;
        }
    }

    changed
}

/// 现代胶囊切换开关（用于全局设置布尔项）
pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let desired = Vec2::new(34.0, 19.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
    }

    let anim = ui.ctx().animate_bool(resp.id, *on);
    let bg = Color32::from_rgb(
        egui::lerp(BG_WELL.r() as f32..=ACCENT.r() as f32, anim) as u8,
        egui::lerp(BG_WELL.g() as f32..=ACCENT.g() as f32, anim) as u8,
        egui::lerp(BG_WELL.b() as f32..=ACCENT.b() as f32, anim) as u8,
    );
    let border = if *on { ACCENT_BRIGHT } else { BORDER_SHELL };

    let painter = ui.painter();
    let r = rect.height() * 0.5;
    painter.rect_filled(rect, Rounding::same(r), bg);
    painter.rect_stroke(rect, Rounding::same(r), Stroke::new(1.0_f32, border));

    let knob_x = egui::lerp((rect.left() + r)..=(rect.right() - r), anim);
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), r - 3.0, Color32::WHITE);

    resp
}

/// 紧凑快捷标签按钮
pub fn quick_chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let font = FontId::proportional(11.5);
    let fg_idle = if selected { ACCENT_BRIGHT } else { TEXT_SECONDARY };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg_idle);
    let desired = Vec2::new(galley.size().x + 14.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    let (bg, border, fg) = if selected {
        (ACCENT_SOFT, ACCENT, ACCENT_BRIGHT)
    } else if resp.hovered() {
        (BG_HOVER, BORDER_SHELL, TEXT_PRIMARY)
    } else {
        (BG_WELL, BORDER_SUBTLE, TEXT_SECONDARY)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(6.0), bg);
    painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, border));
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    resp
}

/// 键盘快捷键帽样式徽章
pub fn keycap_badge(ui: &mut Ui, text: &str) {
    let font = FontId::monospace(10.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, TEXT_SECONDARY);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 8.0, 16.0),
        Sense::hover(),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(4.0), BG_ELEVATED);
    painter.rect_stroke(rect, Rounding::same(4.0), Stroke::new(1.0_f32, BORDER_SUBTLE));
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        TEXT_SECONDARY,
    );
}

/// 统一全宽卡片容器（保证工作台内所有分组卡片右边缘齐平且不撑出父容器）
pub fn section_card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let full_w = ui.available_width();
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_min_width((full_w - 26.0).max(0.0));
            add_contents(ui)
        })
        .inner
}

/// 带图标的紧凑动作按钮
pub fn subtle_action_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    danger: bool,
) -> Response {
    let font = FontId::proportional(11.5);
    let fg_probe = if danger { DANGER_TEXT } else { TEXT_PRIMARY };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg_probe);
    let w = galley.size().x + 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());

    let (bg, border, fg) = if danger {
        if resp.hovered() {
            (DANGER_SOFT, DANGER_BORDER, DANGER_TEXT)
        } else {
            (BG_WELL, BORDER_SUBTLE, Color32::from_rgb(244, 114, 142))
        }
    } else if resp.hovered() {
        (BG_HOVER, BORDER_SHELL, Color32::WHITE)
    } else {
        (BG_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY)
    };

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(6.0), bg);
    painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, border));

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Vec2::splat(11.5),
    );
    paint_icon(painter, icon, icon_rect, fg);
    painter.galley(
        Pos2::new(rect.left() + 21.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );

    resp
}

/// 将底层配置动作名翻译为可读中文标签
pub fn friendly_action_label(action: &str) -> String {
    let t = action.trim();
    if t.eq_ignore_ascii_case("mouse_left") {
        return "鼠标左键".to_string();
    }
    if t.eq_ignore_ascii_case("mouse_right") {
        return "鼠标右键".to_string();
    }
    if t.eq_ignore_ascii_case("mouse_middle") {
        return "鼠标中键".to_string();
    }
    if let Some((prefix, rest)) = t.split_once(':') {
        if prefix.eq_ignore_ascii_case("key") {
            return format!("按键 {}", rest);
        }
        if prefix.eq_ignore_ascii_case("gamepad") {
            return format!("手柄 {}", rest);
        }
    }
    t.to_string()
}

/// 按键录制按钮（未激活时紧凑精致，录制中琥珀色呼吸提示）
pub fn capture_button(ui: &mut Ui, active: bool, idle_label: &str) -> Response {
    capture_button_labeled(ui, active, idle_label, "按任意键… (Esc)")
}

/// 可自定义激活文案的录制/倒计时按钮
pub fn capture_button_labeled(
    ui: &mut Ui,
    active: bool,
    idle_label: &str,
    active_label: &str,
) -> Response {
    let text = if active { active_label } else { idle_label };
    let font = FontId::proportional(11.5);
    let probe_col = if active { AMBER_BRIGHT } else { ACCENT_BRIGHT };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, probe_col);
    let w = galley.size().x + if active { 24.0 } else { 18.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());

    let (bg, border, fg) = if active {
        (AMBER_SOFT, AMBER, AMBER_BRIGHT)
    } else if resp.hovered() {
        (ACCENT_SOFT, ACCENT, ACCENT_BRIGHT)
    } else {
        (BG_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY)
    };

    {
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(6.0), bg);
        painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, border));
    }

    if active {
        paint_status_dot(
            ui,
            Pos2::new(rect.left() + 10.0, rect.center().y),
            LiveTone::HoldOrPaused,
        );
        ui.painter().galley(
            Pos2::new(rect.left() + 18.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    } else {
        ui.painter().galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }

    resp
}

/// 精简居中标签辅助（用于空态提示）
pub fn empty_hint(ui: &mut Ui, title: &str, subtitle: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(8.0), BG_WELL);
    painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));
    painter.text(
        Pos2::new(rect.center().x, rect.center().y - 7.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(12.0),
        TEXT_SECONDARY,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.center().y + 9.0),
        Align2::CENTER_CENTER,
        subtitle,
        FontId::proportional(10.5),
        TEXT_MUTED,
    );
}
