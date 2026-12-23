use eframe::egui::{Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Close,
    Minimize,
    MinimizePill,
    ExpandPanel,
    Pin,
    Sliders,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    ArrowDown,
    ArrowUp,
    ArrowLeft,
    ArrowRight,
    Plus,
    Trash,
    Copy,
    Crosshair,
    Shield,
}

/// 纯矢量绘制抗锯齿图标，避免系统字体中 Unicode 符号错位或缺失（豆腐块）
pub fn paint_icon(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let r = s * 0.36;
    let stroke = Stroke::new((s * 0.11).clamp(1.3_f32, 2.0_f32), color);

    match icon {
        Icon::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.65, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.95, c.y),
                Pos2::new(c.x - r * 0.65, c.y + r * 0.85),
            ];
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Stop => {
            let half = r * 0.72;
            let sq = Rect::from_center_size(c, Vec2::splat(half * 2.0));
            painter.rect_filled(sq, Rounding::same(2.0), color);
        }
        Icon::Close => {
            let d = r * 0.78;
            painter.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], stroke);
        }
        Icon::Minimize => {
            let w = r * 0.85;
            painter.line_segment([Pos2::new(c.x - w, c.y + r * 0.1), Pos2::new(c.x + w, c.y + r * 0.1)], stroke);
        }
        Icon::Pin => {
            // 清晰极简斜置图钉轮廓
            let d = r * 0.82;
            // 钉帽
            painter.line_segment([Pos2::new(c.x - d * 0.1, c.y - d * 0.95), Pos2::new(c.x + d * 0.95, c.y + d * 0.1)], stroke);
            // 钉身斜连线
            painter.line_segment([Pos2::new(c.x + d * 0.15, c.y - d * 0.7), Pos2::new(c.x - d * 0.3, c.y - d * 0.1)], stroke);
            painter.line_segment([Pos2::new(c.x + d * 0.7, c.y - d * 0.15), Pos2::new(c.x + d * 0.1, c.y + d * 0.3)], stroke);
            // 底座横杠
            painter.line_segment([Pos2::new(c.x - d * 0.55, c.y - d * 0.25), Pos2::new(c.x + d * 0.25, c.y + d * 0.55)], stroke);
            // 针尖
            painter.line_segment([Pos2::new(c.x - d * 0.15, c.y + d * 0.15), Pos2::new(c.x - d * 0.88, c.y + d * 0.88)], stroke);
        }
        Icon::MinimizePill => {
            // 简洁胶囊收缩图标（圆角横条）
            let box_rect = Rect::from_center_size(c, Vec2::new(r * 2.1, r * 1.05));
            painter.rect_stroke(box_rect, Rounding::same(r * 0.55), stroke);
            painter.circle_filled(Pos2::new(box_rect.left() + r * 0.55, c.y), r * 0.22, color);
        }
        Icon::ExpandPanel => {
            // 展开完整面板（双角箭头）
            let d = r * 0.72;
            painter.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x + d * 0.1, c.y - d), Pos2::new(c.x + d, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x + d, c.y - d * 0.1), Pos2::new(c.x + d, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x - d * 0.1, c.y + d), Pos2::new(c.x - d, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x - d, c.y + d * 0.1), Pos2::new(c.x - d, c.y + d)], stroke);
        }
        Icon::Sliders => {
            let w = r * 1.05;
            let dy = r * 0.68;
            for (row_y, knob_x) in [
                (c.y - dy, c.x - w * 0.35),
                (c.y, c.x + w * 0.35),
                (c.y + dy, c.x - w * 0.15),
            ] {
                painter.line_segment([Pos2::new(c.x - w, row_y), Pos2::new(c.x + w, row_y)], stroke);
                painter.circle_filled(Pos2::new(knob_x, row_y), r * 0.24, color);
            }
        }
        Icon::ChevronLeft => {
            let dx = r * 0.45;
            let dy = r * 0.78;
            painter.line_segment([Pos2::new(c.x + dx, c.y - dy), Pos2::new(c.x - dx, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - dx, c.y), Pos2::new(c.x + dx, c.y + dy)], stroke);
        }
        Icon::ChevronRight => {
            let dx = r * 0.45;
            let dy = r * 0.78;
            painter.line_segment([Pos2::new(c.x - dx, c.y - dy), Pos2::new(c.x + dx, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x + dx, c.y), Pos2::new(c.x - dx, c.y + dy)], stroke);
        }
        Icon::ChevronDown => {
            let dx = r * 0.75;
            let dy = r * 0.42;
            painter.line_segment([Pos2::new(c.x - dx, c.y - dy), Pos2::new(c.x, c.y + dy)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y + dy), Pos2::new(c.x + dx, c.y - dy)], stroke);
        }
        Icon::ChevronUp => {
            let dx = r * 0.75;
            let dy = r * 0.42;
            painter.line_segment([Pos2::new(c.x - dx, c.y + dy), Pos2::new(c.x, c.y - dy)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - dy), Pos2::new(c.x + dx, c.y + dy)], stroke);
        }
        Icon::ArrowDown => {
            let d = r * 0.85;
            let h = r * 0.55;
            painter.line_segment([Pos2::new(c.x, c.y - d), Pos2::new(c.x, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x - h, c.y + d - h), Pos2::new(c.x, c.y + d)], stroke);
            painter.line_segment([Pos2::new(c.x + h, c.y + d - h), Pos2::new(c.x, c.y + d)], stroke);
        }
        Icon::ArrowUp => {
            let d = r * 0.85;
            let h = r * 0.55;
            painter.line_segment([Pos2::new(c.x, c.y + d), Pos2::new(c.x, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x - h, c.y - d + h), Pos2::new(c.x, c.y - d)], stroke);
            painter.line_segment([Pos2::new(c.x + h, c.y - d + h), Pos2::new(c.x, c.y - d)], stroke);
        }
        Icon::ArrowLeft => {
            let d = r * 0.85;
            let h = r * 0.55;
            painter.line_segment([Pos2::new(c.x + d, c.y), Pos2::new(c.x - d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - d + h, c.y - h), Pos2::new(c.x - d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x - d + h, c.y + h), Pos2::new(c.x - d, c.y)], stroke);
        }
        Icon::ArrowRight => {
            let d = r * 0.85;
            let h = r * 0.55;
            painter.line_segment([Pos2::new(c.x - d, c.y), Pos2::new(c.x + d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x + d - h, c.y - h), Pos2::new(c.x + d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x + d - h, c.y + h), Pos2::new(c.x + d, c.y)], stroke);
        }
        Icon::Plus => {
            let d = r * 0.82;
            painter.line_segment([Pos2::new(c.x - d, c.y), Pos2::new(c.x + d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - d), Pos2::new(c.x, c.y + d)], stroke);
        }
        Icon::Trash => {
            let w = r * 0.85;
            let h = r * 0.92;
            // 顶盖与把手
            painter.line_segment(
                [Pos2::new(c.x - w * 1.05, c.y - h * 0.52), Pos2::new(c.x + w * 1.05, c.y - h * 0.52)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - w * 0.35, c.y - h * 0.92), Pos2::new(c.x + w * 0.35, c.y - h * 0.92)],
                stroke,
            );
            // 梯形桶身
            let pts = vec![
                Pos2::new(c.x - w * 0.78, c.y - h * 0.52),
                Pos2::new(c.x - w * 0.62, c.y + h * 0.92),
                Pos2::new(c.x + w * 0.62, c.y + h * 0.92),
                Pos2::new(c.x + w * 0.78, c.y - h * 0.52),
            ];
            painter.add(Shape::line(pts, stroke));
        }
        Icon::Copy => {
            let d = r * 0.68;
            let back = Rect::from_min_max(Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d * 0.45, c.y + d * 0.45));
            let front = Rect::from_min_max(Pos2::new(c.x - d * 0.45, c.y - d * 0.45), Pos2::new(c.x + d, c.y + d));
            painter.rect_stroke(back, Rounding::same(1.5), stroke);
            painter.rect_stroke(front, Rounding::same(1.5), stroke);
        }
        Icon::Crosshair => {
            let rad = r * 0.65;
            let ext = r * 1.05;
            painter.circle_stroke(c, rad, stroke);
            painter.line_segment([Pos2::new(c.x - ext, c.y), Pos2::new(c.x - rad * 0.55, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x + rad * 0.55, c.y), Pos2::new(c.x + ext, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - ext), Pos2::new(c.x, c.y - rad * 0.55)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y + rad * 0.55), Pos2::new(c.x, c.y + ext)], stroke);
        }
        Icon::Shield => {
            let w = r * 0.8;
            let h = r * 0.95;
            let pts = vec![
                Pos2::new(c.x, c.y - h),
                Pos2::new(c.x + w, c.y - h * 0.55),
                Pos2::new(c.x + w * 0.85, c.y + h * 0.3),
                Pos2::new(c.x, c.y + h),
                Pos2::new(c.x - w * 0.85, c.y + h * 0.3),
                Pos2::new(c.x - w, c.y - h * 0.55),
                Pos2::new(c.x, c.y - h),
            ];
            painter.add(Shape::line(pts, stroke));
        }
    }
}
