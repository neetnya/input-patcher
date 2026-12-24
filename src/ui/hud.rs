use crate::config::{
    compute_scroll_interval_ms, parse_vk_code, save_config, AppConfig, ProfileConfig, ProfileMode,
    ScrollDirection, TriggerMode, DEFAULT_AMPLITUDE, DEFAULT_REPEAT_INTERVAL_MS, DEFAULT_SPEED,
    MAX_AMPLITUDE, MAX_REPEAT_SLIDER_MS, MAX_SPEED, MIN_AMPLITUDE, MIN_REPEAT_INTERVAL_MS,
    MIN_SPEED,
};
use crate::engine::{register_ui_wakeup, EngineCommand, UiStatus};
use crate::ui::icons::{paint_icon, Icon};
use crate::ui::studio::{
    create_profile_of_mode, poll_studio_captures, show_studio, CaptureTarget, StudioDrafts,
    StudioEnv, StudioResult, StudioTab,
};
use crate::ui::theme::*;
use crate::ui::widgets::{
    capture_button, empty_hint, friendly_action_label, hero_toggle_button, icon_button,
    keycap_badge, paint_status_dot, precision_slider_u32, quick_chip, section_card, segmented_bar,
    status_pill, subtle_action_button, LiveTone, PrecisionSliderSpec,
};
use crate::win32::hooks::{
    is_hooks_armed, register_foreground_listener, set_double_esc_panic, set_hooks_armed,
    set_hooks_suspended,
};
use crate::win32::window::{
    clamp_window_to_monitor, get_cursor_screen_pos, get_foreground_process_name,
    get_window_screen_pos, install_hud_subclass, is_left_mouse_down, is_window_minimized,
    minimize_window, relaunch_as_admin, reposition_for_new_size, reregister_hud_hotkey,
    set_allow_activate, set_always_on_top, set_window_screen_pos, unregister_hud_hotkey,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Ui, Vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

const MINI_W: f32 = 266.0;
const MINI_H: f32 = 46.0;
const COMPACT_W: f32 = 356.0;
const COMPACT_H_EMPTY: f32 = 232.0;
const COMPACT_H_SCROLL: f32 = 312.0;
const COMPACT_H_REPEAT: f32 = 330.0;
const COMPACT_H_MACRO: f32 = 304.0;
const COMPACT_H_MACRO_EMPTY: f32 = 242.0;
const COMPACT_H_KEYPATCH: f32 = 304.0;
const COMPACT_H_KEYPATCH_EMPTY: f32 = 242.0;
const STUDIO_W: f32 = 408.0;
const STUDIO_H: f32 = 480.0;

#[derive(Debug, Clone, Copy)]
struct WindowDragState {
    start_cursor: (i32, i32),
    start_win: (i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Mini,
    Compact,
    Studio,
}

fn repeat_interval_step(ms: u32) -> i32 {
    match ms {
        0..=249 => 10,
        250..=999 => 50,
        1000..=4999 => 100,
        5000..=19_999 => 500,
        _ => 1000,
    }
}

fn format_repeat_interval_badge(ms: u32) -> String {
    if ms < 1000 {
        let hz = 1000.0 / (ms.max(1) as f32);
        format!("{}ms · {:.1}/s", ms, hz)
    } else if ms < 60_000 {
        if ms.is_multiple_of(1000) {
            format!("{}s · {}ms", ms / 1000, ms)
        } else {
            format!("{:.2}s · {}ms", ms as f32 / 1000.0, ms)
        }
    } else {
        let mins = ms / 60_000;
        let rem_ms = ms % 60_000;
        if rem_ms == 0 {
            format!("{}m", mins)
        } else {
            format!("{}m {:.1}s", mins, rem_ms as f32 / 1000.0)
        }
    }
}

fn mode_short_label(mode: ProfileMode) -> &'static str {
    match mode {
        ProfileMode::Scroll => "滚轮",
        ProfileMode::Repeat => "连发",
        ProfileMode::Macro => "动作",
        ProfileMode::KeyPatch => "键位",
    }
}

fn compact_height_for_profile(profile: Option<&ProfileConfig>) -> f32 {
    let Some(p) = profile else {
        return COMPACT_H_EMPTY;
    };
    match p.mode {
        ProfileMode::Scroll => COMPACT_H_SCROLL,
        ProfileMode::Repeat => COMPACT_H_REPEAT,
        ProfileMode::Macro => {
            if p.macro_steps.is_empty() {
                COMPACT_H_MACRO_EMPTY
            } else {
                COMPACT_H_MACRO
            }
        }
        ProfileMode::KeyPatch => {
            if p.remaps.is_empty() && p.toggle_holds.is_empty() {
                COMPACT_H_KEYPATCH_EMPTY
            } else {
                COMPACT_H_KEYPATCH
            }
        }
    }
}

pub fn run_hud(
    cfg: AppConfig,
    shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
    engine_tx: Sender<EngineCommand>,
    ui_rx: Receiver<UiStatus>,
) {
    let initial_h = compact_height_for_profile(cfg.profiles.first());

    let icon_rgba = include_bytes!("../../assets/icon_64.rgba").to_vec();
    let app_icon = egui::IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    let mut vp = egui::ViewportBuilder::default()
        .with_title("InputPatcher")
        .with_icon(app_icon)
        .with_inner_size([COMPACT_W, initial_h])
        .with_min_inner_size([200.0, 42.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_taskbar(true);

    if let (Some(x), Some(y)) = (cfg.general.hud_x, cfg.general.hud_y) {
        vp = vp.with_position([x as f32, y as f32]);
    }

    let options = eframe::NativeOptions {
        viewport: vp,
        centered: cfg.general.hud_x.is_none() || cfg.general.hud_y.is_none(),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "InputPatcher",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            setup_style(&cc.egui_ctx);

            let mut hwnd_raw: isize = 0;
            if let Ok(wh) = cc.window_handle() {
                if let RawWindowHandle::Win32(h) = wh.as_raw() {
                    hwnd_raw = h.hwnd.get();
                }
            }

            let hotkey_vk = parse_vk_code(&cfg.general.toggle_hotkey).unwrap_or(0x53) as u32;
            let initial_allow_activate = !cfg.general.always_on_top;
            let hotkey_registered = install_hud_subclass(
                hwnd_raw,
                hotkey_vk,
                initial_allow_activate,
                engine_tx.clone(),
            );
            set_always_on_top(hwnd_raw, cfg.general.always_on_top);
            clamp_window_to_monitor(hwnd_raw);
            if hwnd_raw != 0 {
                let _ = engine_tx.send(EngineCommand::SetHudHwnd(hwnd_raw));
            }

            let repaint_ctx = cc.egui_ctx.clone();
            register_ui_wakeup(move || repaint_ctx.request_repaint());

            let (fg_tx, fg_rx) = unbounded();
            let fg_repaint_ctx = cc.egui_ctx.clone();
            register_foreground_listener(fg_tx, move || fg_repaint_ctx.request_repaint());

            Ok(Box::new(HudApp::new(
                cfg,
                shared_profile,
                engine_tx,
                ui_rx,
                fg_rx,
                hwnd_raw,
                hotkey_registered,
            )))
        }),
    );
}

struct HudApp {
    cfg: AppConfig,
    active_idx: usize,
    self_process: String,
    last_external_process: String,
    shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
    engine_tx: Sender<EngineCommand>,
    ui_rx: Receiver<UiStatus>,
    fg_rx: Receiver<String>,
    status: UiStatus,
    hwnd_raw: isize,
    hotkey_registered: bool,
    hooks_armed: bool,
    view_mode: ViewMode,
    profile_picker_open: bool,
    profile_selector_rect: Rect,
    last_viewport_size: Vec2,
    config_dirty_since: Option<Instant>,
    window_drag: Option<WindowDragState>,
    drafts: StudioDrafts,
}

impl HudApp {
    fn new(
        cfg: AppConfig,
        shared_profile: Arc<RwLock<Option<ProfileConfig>>>,
        engine_tx: Sender<EngineCommand>,
        ui_rx: Receiver<UiStatus>,
        fg_rx: Receiver<String>,
        hwnd_raw: isize,
        hotkey_registered: bool,
    ) -> Self {
        let initial_procs = cfg
            .profiles
            .first()
            .map(|p| p.processes.join(", "))
            .unwrap_or_default();
        let self_process = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "input-patcher.exe".to_string());
        let initial_external = get_foreground_process_name()
            .filter(|p| !p.eq_ignore_ascii_case(&self_process))
            .unwrap_or_default();
        let initial_h = compact_height_for_profile(cfg.profiles.first());

        Self {
            cfg,
            active_idx: 0,
            self_process,
            last_external_process: initial_external,
            shared_profile,
            engine_tx,
            ui_rx,
            fg_rx,
            status: UiStatus::default(),
            hwnd_raw,
            hotkey_registered,
            hooks_armed: true,
            view_mode: ViewMode::Compact,
            profile_picker_open: false,
            profile_selector_rect: Rect::NOTHING,
            last_viewport_size: Vec2::new(COMPACT_W, initial_h),
            config_dirty_since: None,
            window_drag: None,
            drafts: StudioDrafts::new(initial_procs),
        }
    }

    fn is_hook_driven_mode(&self) -> bool {
        self.cfg.profiles.get(self.active_idx).is_some_and(|p| {
            p.mode == ProfileMode::KeyPatch
                || (p.mode == ProfileMode::Repeat && p.repeat.trigger == TriggerMode::Hold)
        })
    }

    fn set_armed(&mut self, armed: bool) {
        if self.hooks_armed != armed {
            self.hooks_armed = armed;
            set_hooks_armed(armed);
            if !armed {
                let _ = self.engine_tx.send(EngineCommand::ReleaseAllHolds);
                let _ = self.engine_tx.send(EngineCommand::SetHoldTurbo(false));
            }
        }
    }

    fn mark_config_dirty(&mut self) {
        self.config_dirty_since = Some(Instant::now());
    }

    fn flush_dirty_config(&mut self, force: bool) {
        let should_save = match self.config_dirty_since {
            Some(since) => force || since.elapsed() >= Duration::from_millis(280),
            None => false,
        };
        if should_save {
            self.config_dirty_since = None;
            let _ = save_config(&self.cfg);
        }
    }

    fn sync_profile(&mut self, persist: bool) {
        let next = self.cfg.profiles.get(self.active_idx).cloned();
        if let Ok(mut guard) = self.shared_profile.write() {
            *guard = next;
        }
        let _ = self.engine_tx.send(EngineCommand::ProfileUpdated);
        if persist {
            // 仅标记脏状态延迟落盘，彻底消除拖动滑块时每帧同步写磁盘造成的卡顿
            self.mark_config_dirty();
        }
    }

    fn apply_window_chrome_policy(&self) {
        // 迷你胶囊模式天然保持置顶；标准/工作台遵循用户的「窗口置顶」开关
        let effective_topmost = self.cfg.general.always_on_top || self.view_mode == ViewMode::Mini;
        // 仅在置顶悬浮且非工作台编辑态时启用不抢焦点，普通窗口模式保持完全正常的交互与激活
        let allow_activate = !effective_topmost || self.view_mode == ViewMode::Studio;
        set_always_on_top(self.hwnd_raw, effective_topmost);
        set_allow_activate(self.hwnd_raw, allow_activate);
    }

    fn begin_manual_drag(&mut self) {
        if self.window_drag.is_none() {
            if let (Some(cur), Some(win)) = (
                get_cursor_screen_pos(),
                get_window_screen_pos(self.hwnd_raw),
            ) {
                self.window_drag = Some(WindowDragState {
                    start_cursor: cur,
                    start_win: win,
                });
            }
        }
    }

    fn step_manual_drag(&mut self, ctx: &egui::Context) {
        let Some(drag) = self.window_drag else {
            return;
        };
        if !is_left_mouse_down() {
            self.window_drag = None;
            self.save_window_pos(ctx);
            return;
        }
        ctx.request_repaint();
        if let Some(cur) = get_cursor_screen_pos() {
            let nx = drag.start_win.0 + (cur.0 - drag.start_cursor.0);
            let ny = drag.start_win.1 + (cur.1 - drag.start_cursor.1);
            set_window_screen_pos(self.hwnd_raw, nx, ny);
        }
    }

    fn sync_general(&mut self, reregister_hotkey: bool) {
        set_double_esc_panic(self.cfg.general.double_esc_panic);
        self.apply_window_chrome_policy();
        let _ = self
            .engine_tx
            .send(EngineCommand::UpdateGeneral(self.cfg.general.clone()));
        if reregister_hotkey {
            if let Some(vk) = parse_vk_code(&self.cfg.general.toggle_hotkey) {
                self.hotkey_registered = reregister_hud_hotkey(self.hwnd_raw, vk as u32);
            } else {
                self.hotkey_registered = false;
            }
        }
        self.mark_config_dirty();
    }

    fn refresh_proc_buf(&mut self) {
        self.drafts.proc_buf = self
            .cfg
            .profiles
            .get(self.active_idx)
            .map(|p| p.processes.join(", "))
            .unwrap_or_default();
    }

    fn select_profile(&mut self, idx: usize, persist: bool) {
        if idx < self.cfg.profiles.len() && idx != self.active_idx {
            self.active_idx = idx;
            self.refresh_proc_buf();
            self.sync_profile(persist);
        }
    }

    fn create_and_activate(&mut self, ctx: &egui::Context, mode: ProfileMode) {
        let idx = create_profile_of_mode(&mut self.cfg, mode);
        self.active_idx = idx;
        self.refresh_proc_buf();
        self.sync_profile(true);
        self.profile_picker_open = false;
        self.sync_viewport_and_position(ctx);
    }

    fn cycle_profile(&mut self, delta: isize) {
        let len = self.cfg.profiles.len();
        if len <= 1 {
            return;
        }
        let next = (self.active_idx as isize + delta).rem_euclid(len as isize) as usize;
        self.select_profile(next, true);
    }

    fn target_viewport_size(&self) -> Vec2 {
        match self.view_mode {
            ViewMode::Mini => Vec2::new(MINI_W, MINI_H),
            ViewMode::Compact => Vec2::new(
                COMPACT_W,
                compact_height_for_profile(self.cfg.profiles.get(self.active_idx)),
            ),
            ViewMode::Studio => Vec2::new(STUDIO_W, STUDIO_H),
        }
    }

    fn request_relaunch_admin(&mut self, ctx: &egui::Context) {
        self.save_window_pos(ctx);
        self.flush_dirty_config(true);
        unregister_hud_hotkey(self.hwnd_raw);
        if relaunch_as_admin() {
            let _ = self.engine_tx.send(EngineCommand::Shutdown);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if let Some(vk) = parse_vk_code(&self.cfg.general.toggle_hotkey) {
            self.hotkey_registered = reregister_hud_hotkey(self.hwnd_raw, vk as u32);
        }
    }

    fn sync_viewport_and_position(&mut self, ctx: &egui::Context) {
        let want = self.target_viewport_size();
        if (want - self.last_viewport_size).length_sq() > 0.25 {
            self.last_viewport_size = want;
            let ppp = ctx.pixels_per_point();
            let w_px = (want.x * ppp).round() as i32;
            let h_px = (want.y * ppp).round() as i32;
            reposition_for_new_size(self.hwnd_raw, w_px, h_px);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
        }
    }

    fn set_view_mode(&mut self, ctx: &egui::Context, mode: ViewMode) {
        if self.view_mode == mode {
            return;
        }
        let leaving_studio = self.view_mode == ViewMode::Studio;
        let entering_studio = mode == ViewMode::Studio;

        self.view_mode = mode;
        if mode != ViewMode::Compact {
            self.profile_picker_open = false;
        }

        if entering_studio {
            set_hooks_suspended(true);
            let _ = self.engine_tx.send(EngineCommand::ReleaseAllHolds);
        } else if leaving_studio {
            self.drafts.cancel_pending_captures();
            set_hooks_suspended(false);
        }

        self.apply_window_chrome_policy();
        self.sync_viewport_and_position(ctx);
    }

    fn open_studio_at(&mut self, ctx: &egui::Context, tab: StudioTab) {
        self.drafts.tab = tab;
        self.set_view_mode(ctx, ViewMode::Studio);
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        self.hooks_armed = is_hooks_armed();
        self.flush_dirty_config(false);
        if let Some(since) = self.config_dirty_since {
            let remain = Duration::from_millis(285).saturating_sub(since.elapsed());
            ctx.request_repaint_after(remain.max(Duration::from_millis(16)));
        }
        while let Ok(next_status) = self.ui_rx.try_recv() {
            self.status = next_status;
        }
        while let Ok(proc_name) = self.fg_rx.try_recv() {
            if proc_name.eq_ignore_ascii_case(&self.self_process) {
                continue;
            }
            if !proc_name.eq_ignore_ascii_case(&self.last_external_process) {
                self.last_external_process = proc_name.clone();
                if self.cfg.general.release_on_window_change {
                    let _ = self.engine_tx.send(EngineCommand::ReleaseAllHolds);
                }
                if let Some(idx) = self
                    .cfg
                    .profiles
                    .iter()
                    .position(|p| p.matches_process(&proc_name))
                {
                    self.select_profile(idx, false);
                }
            }
        }
    }

    fn save_window_pos(&mut self, ctx: &egui::Context) {
        if is_window_minimized(self.hwnd_raw) {
            return;
        }
        if let Some((wx, wy)) = get_window_screen_pos(self.hwnd_raw) {
            let ppp = ctx.pixels_per_point().max(1.0);
            self.cfg.general.hud_x = Some((wx as f32 / ppp).round() as i32);
            self.cfg.general.hud_y = Some((wy as f32 / ppp).round() as i32);
            self.mark_config_dirty();
        } else if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            self.cfg.general.hud_x = Some(outer.min.x.round() as i32);
            self.cfg.general.hud_y = Some(outer.min.y.round() as i32);
            self.mark_config_dirty();
        }
    }

    fn live_state(&self) -> (String, LiveTone, bool) {
        if self.view_mode == ViewMode::Studio {
            return ("编辑中 · 钩子暂停".to_string(), LiveTone::HoldOrPaused, false);
        }
        let Some(p) = self.cfg.profiles.get(self.active_idx) else {
            return ("未配置预设".to_string(), LiveTone::Idle, false);
        };
        let active = self.status.running || self.status.hold_turbo_active;
        if let Some(ref adv) = self.status.advisory {
            let tone = if self.status.is_error {
                LiveTone::Error
            } else {
                LiveTone::HoldOrPaused
            };
            return (adv.clone(), tone, active);
        }
        if self.status.hold_turbo_active {
            return ("按住连发中".to_string(), LiveTone::HoldOrPaused, true);
        }
        if self.status.running {
            return ("运行中".to_string(), LiveTone::Running, true);
        }
        if self.status.held_key_count > 0 {
            return (
                format!("已锁定 {} 键", self.status.held_key_count),
                LiveTone::HoldOrPaused,
                false,
            );
        }
        if p.mode == ProfileMode::KeyPatch {
            if self.hooks_armed {
                return ("键位补丁生效中".to_string(), LiveTone::Running, false);
            } else {
                return ("键位补丁已停用".to_string(), LiveTone::Idle, false);
            }
        }
        if p.mode == ProfileMode::Repeat && p.repeat.trigger == TriggerMode::Hold {
            if self.hooks_armed {
                let trig = p
                    .repeat
                    .hold_trigger_key
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(friendly_action_label)
                    .unwrap_or_else(|| "触发键".to_string());
                return (format!("按住 {} 触发", trig), LiveTone::Running, false);
            } else {
                return ("按住触发已停用".to_string(), LiveTone::Idle, false);
            }
        }
        ("待命".to_string(), LiveTone::Idle, false)
    }

    fn trigger_primary_action(&mut self) {
        if self.cfg.profiles.is_empty() {
            return;
        }
        if self.is_hook_driven_mode() {
            let next = !self.hooks_armed;
            self.set_armed(next);
            if self.status.running {
                let _ = self.engine_tx.send(EngineCommand::StopAll { reason: None });
            }
        } else {
            let _ = self.engine_tx.send(EngineCommand::ToggleRunning);
        }
    }

    fn render_mini_capsule(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let (_, tone, active) = self.live_state();
        let hook_mode = self.is_hook_driven_mode();
        let has_profile = !self.cfg.profiles.is_empty();
        let primary_on = has_profile && if hook_mode { self.hooks_armed } else { active };

        let border_col = match tone {
            LiveTone::Running => Color32::from_rgba_unmultiplied(16, 185, 129, 175),
            LiveTone::HoldOrPaused => Color32::from_rgba_unmultiplied(245, 158, 11, 175),
            LiveTone::Error => DANGER_BORDER,
            LiveTone::Idle => BORDER_SHELL,
        };

        let outer_frame = egui::Frame::none()
            .outer_margin(egui::Margin::same(2.0))
            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
            .fill(BG_SHELL)
            .stroke(Stroke::new(1.2_f32, border_col))
            .rounding(Rounding::same(RADIUS_PILL));

        outer_frame.show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let (btn_rect, btn_resp) =
                    ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
                let btn_bg = if !has_profile {
                    BG_ELEVATED
                } else if primary_on {
                    if btn_resp.hovered() {
                        DANGER_HOVER
                    } else {
                        DANGER
                    }
                } else if btn_resp.hovered() {
                    ACCENT_HOVER
                } else {
                    ACCENT
                };
                ui.painter().circle_filled(btn_rect.center(), 13.5, btn_bg);
                paint_icon(
                    ui.painter(),
                    if primary_on { Icon::Stop } else { Icon::Play },
                    btn_rect.shrink(6.5),
                    if has_profile { Color32::WHITE } else { TEXT_MUTED },
                );
                if btn_resp.clicked() {
                    if has_profile {
                        self.trigger_primary_action();
                    } else {
                        self.set_view_mode(ctx, ViewMode::Compact);
                    }
                }

                let summary = self.mini_summary_text();
                let mid_w = (ui.available_width() - 56.0).max(60.0);
                let (mid_rect, mid_resp) =
                    ui.allocate_exact_size(Vec2::new(mid_w, 28.0), Sense::click_and_drag());

                let dot_pos = Pos2::new(mid_rect.left() + 8.0, mid_rect.center().y);
                paint_status_dot(ui, dot_pos, tone);

                let text_rect = Rect::from_min_max(
                    Pos2::new(mid_rect.left() + 18.0, mid_rect.top()),
                    Pos2::new(mid_rect.right() - 2.0, mid_rect.bottom()),
                );
                let galley = ui.painter().layout_no_wrap(
                    summary,
                    FontId::proportional(12.0),
                    if primary_on { TEXT_PRIMARY } else { TEXT_SECONDARY },
                );
                ui.painter().with_clip_rect(text_rect).galley(
                    Pos2::new(text_rect.left(), mid_rect.center().y - galley.size().y * 0.5),
                    galley,
                    TEXT_PRIMARY,
                );

                if mid_resp.hovered() {
                    let sy = ui.input(|i| i.raw_scroll_delta.y);
                    if sy.abs() > 0.1 {
                        let dir = if sy > 0.0 { 1 } else { -1 };
                        let mut changed = false;
                        if let Some(p) = self.cfg.profiles.get_mut(self.active_idx) {
                            match p.mode {
                                ProfileMode::Scroll => {
                                    let next = (p.scroll.speed as i32 + dir)
                                        .clamp(MIN_SPEED as i32, MAX_SPEED as i32)
                                        as u32;
                                    if p.scroll.speed != next {
                                        p.scroll.speed = next;
                                        changed = true;
                                    }
                                }
                                ProfileMode::Repeat => {
                                    let step = repeat_interval_step(p.repeat.interval_ms);
                                    let next = (p.repeat.interval_ms as i64 - (dir * step) as i64)
                                        .clamp(
                                            MIN_REPEAT_INTERVAL_MS as i64,
                                            MAX_REPEAT_SLIDER_MS as i64,
                                        ) as u32;
                                    if p.repeat.interval_ms != next {
                                        p.repeat.interval_ms = next;
                                        changed = true;
                                    }
                                }
                                ProfileMode::Macro | ProfileMode::KeyPatch => {}
                            }
                        }
                        if changed {
                            self.sync_profile(true);
                        }
                    }
                }

                if mid_resp.drag_started() {
                    self.begin_manual_drag();
                }
                if mid_resp.double_clicked() || mid_resp.secondary_clicked() {
                    self.set_view_mode(ctx, ViewMode::Compact);
                }
                mid_resp.on_hover_text("拖动移动 · 滚轮快慢微调 · 双击或右键展开");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, 24.0, false, true, "退出").clicked() {
                        self.save_window_pos(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if icon_button(ui, Icon::ExpandPanel, 24.0, false, false, "展开面板").clicked() {
                        self.set_view_mode(ctx, ViewMode::Compact);
                    }
                });
            });
        });
    }

    fn mini_summary_text(&self) -> String {
        let Some(p) = self.cfg.profiles.get(self.active_idx) else {
            return "暂无预设 · 双击新建".to_string();
        };
        match p.mode {
            ProfileMode::Scroll => {
                let ms = compute_scroll_interval_ms(p.scroll.speed);
                format!("滚轮 {}档 · {}ms", p.scroll.speed, ms)
            }
            ProfileMode::Repeat => {
                let ms = p.repeat.interval_ms.max(1);
                let tgt = friendly_action_label(&p.repeat.target);
                if ms < 1000 {
                    let hz = 1000.0 / (ms as f32);
                    format!("连发 {:.1}/s · {}", hz, tgt)
                } else if ms.is_multiple_of(1000) {
                    format!("每 {}s · {}", ms / 1000, tgt)
                } else {
                    format!("每 {:.1}s · {}", ms as f32 / 1000.0, tgt)
                }
            }
            ProfileMode::Macro => format!("动作串 · {} 步", p.macro_steps.len()),
            ProfileMode::KeyPatch => {
                format!("键位 · 转译{} 锁{}", p.remaps.len(), p.toggle_holds.len())
            }
        }
    }

    fn render_panel_shell(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        if self.view_mode == ViewMode::Compact && self.drafts.capturing.is_some() {
            let mut cap_res = StudioResult::default();
            poll_studio_captures(ctx, &mut self.cfg, self.active_idx, &mut self.drafts, &mut cap_res);
            if cap_res.profile_changed {
                self.sync_profile(true);
            }
        }

        let (status_text, tone, active) = self.live_state();
        let border_col = match tone {
            LiveTone::Running => Color32::from_rgba_unmultiplied(16, 185, 129, 155),
            LiveTone::HoldOrPaused => Color32::from_rgba_unmultiplied(245, 158, 11, 155),
            LiveTone::Error => DANGER_BORDER,
            LiveTone::Idle => BORDER_SHELL,
        };

        let shell_frame = egui::Frame::none()
            .outer_margin(egui::Margin::same(2.0))
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .fill(BG_SHELL)
            .stroke(Stroke::new(1.1_f32, border_col))
            .rounding(Rounding::same(RADIUS_SHELL));

        shell_frame.show(ui, |ui| {
            if self.view_mode == ViewMode::Studio {
                self.render_studio_view(ctx, ui, &status_text, tone);
            } else {
                self.render_compact_view(ctx, ui, &status_text, tone, active);
            }
        });

        if self.view_mode == ViewMode::Compact && self.profile_picker_open && !self.cfg.profiles.is_empty() {
            self.render_floating_profile_dropdown(ctx);
        }
    }

    fn render_compact_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        status_text: &str,
        tone: LiveTone,
        active: bool,
    ) {
        self.render_compact_header(ctx, ui, status_text, tone);
        ui.add_space(7.0);

        if self.cfg.profiles.is_empty() {
            self.render_empty_welcome_card(ctx, ui);
        } else {
            self.render_profile_and_hero_row(ui, active);
            ui.add_space(8.0);

            let profile_changed = self.render_mode_card(ctx, ui);
            if profile_changed {
                self.sync_profile(true);
                self.sync_viewport_and_position(ctx);
            }
        }

        ui.add_space(6.0);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            self.render_footer(ctx, ui);
        });
    }

    fn render_empty_welcome_card(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let mut create_mode: Option<ProfileMode> = None;

        section_card(ui, |ui| {
            ui.label(
                egui::RichText::new("尚未创建任何预设")
                    .size(13.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("选择一种功能类型创建首个预设（配置保存在同目录）")
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
            ui.add_space(10.0);

            let card_btn = |ui: &mut Ui, label: &str| -> bool {
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
                let (bg, border, fg) = if resp.hovered() {
                    (BG_HOVER, ACCENT, Color32::WHITE)
                } else {
                    (BG_ELEVATED, BORDER_SUBTLE, TEXT_PRIMARY)
                };
                let painter = ui.painter();
                painter.rect_filled(rect, Rounding::same(7.0), bg);
                painter.rect_stroke(rect, Rounding::same(7.0), Stroke::new(1.0_f32, border));
                paint_icon(
                    painter,
                    Icon::Plus,
                    Rect::from_center_size(Pos2::new(rect.left() + 16.0, rect.center().y), Vec2::splat(11.5)),
                    if resp.hovered() { ACCENT_BRIGHT } else { TEXT_SECONDARY },
                );
                painter.text(
                    Pos2::new(rect.left() + 28.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(12.0),
                    fg,
                );
                resp.clicked()
            };

            ui.columns(2, |cols| {
                if card_btn(&mut cols[0], "自动滚轮") {
                    create_mode = Some(ProfileMode::Scroll);
                }
                if card_btn(&mut cols[1], "通用连发") {
                    create_mode = Some(ProfileMode::Repeat);
                }
            });
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                if card_btn(&mut cols[0], "动作串") {
                    create_mode = Some(ProfileMode::Macro);
                }
                if card_btn(&mut cols[1], "键位转译/长按") {
                    create_mode = Some(ProfileMode::KeyPatch);
                }
            });
        });

        if let Some(mode) = create_mode {
            self.create_and_activate(ctx, mode);
        }
    }

    fn render_studio_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        status_text: &str,
        tone: LiveTone,
    ) {
        ui.horizontal(|ui| {
            if subtle_action_button(ui, Icon::ChevronLeft, "返回", false)
                .on_hover_text("返回悬浮控制面板（自动恢复钩子拦截与不抢焦点）")
                .clicked()
            {
                self.set_view_mode(ctx, ViewMode::Compact);
                return;
            }

            let pill_resp = status_pill(ui, status_text, tone);
            if pill_resp.drag_started() {
                self.begin_manual_drag();
            }

            let drag_w = (ui.available_width() - 36.0).max(8.0);
            let (_, drag_resp) = ui.allocate_exact_size(Vec2::new(drag_w, 24.0), Sense::click_and_drag());
            if drag_resp.is_pointer_button_down_on() || drag_resp.drag_started() {
                self.begin_manual_drag();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, 24.0, false, true, "退出").clicked() {
                    self.save_window_pos(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });

        ui.add_space(6.0);
        self.render_studio_profile_bar(ctx, ui);
        ui.add_space(7.0);

        let studio_res = show_studio(
            ctx,
            ui,
            &mut self.cfg,
            &mut self.active_idx,
            &mut self.drafts,
            StudioEnv {
                last_external_process: &self.last_external_process,
                hotkey_registered: self.hotkey_registered,
                hud_hwnd: self.hwnd_raw,
            },
        );
        if studio_res.profile_changed {
            self.sync_profile(true);
        }
        if studio_res.general_changed {
            self.sync_general(studio_res.hotkey_changed);
        }
        if studio_res.relaunch_admin {
            self.request_relaunch_admin(ctx);
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            self.render_footer(ctx, ui);
        });
    }

    fn render_studio_profile_bar(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let has_profile = !self.cfg.profiles.is_empty();
        let mut do_duplicate = false;
        let mut do_delete = false;
        let mut create_mode: Option<ProfileMode> = None;

        ui.horizontal(|ui| {
            // 右侧操作按钮区：新建 + (复制 / 删除)，含间距精确预留防撑爆窗口右边框
            let actions_w = if has_profile { 98.0 } else { 34.0 };
            let bar_w = (ui.available_width() - actions_w).max(140.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 28.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, Rounding::same(8.0), BG_CARD);
            painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

            if let Some(p) = self.cfg.profiles.get(self.active_idx) {
                let mode_badge = mode_short_label(p.mode);
                let label = format!(
                    "{} · {} ({}/{})",
                    mode_badge,
                    p.name,
                    self.active_idx + 1,
                    self.cfg.profiles.len()
                );

                let prev_rect =
                    Rect::from_min_max(rect.min, Pos2::new(rect.left() + 26.0, rect.bottom()));
                let next_rect =
                    Rect::from_min_max(Pos2::new(rect.right() - 26.0, rect.top()), rect.max);

                let prev_resp =
                    ui.interact(prev_rect, ui.make_persistent_id("st_prof_prev"), Sense::click());
                let next_resp =
                    ui.interact(next_rect, ui.make_persistent_id("st_prof_next"), Sense::click());

                if prev_resp.hovered() {
                    painter.rect_filled(prev_rect.shrink(3.0), Rounding::same(5.0), BG_HOVER);
                }
                if next_resp.hovered() {
                    painter.rect_filled(next_rect.shrink(3.0), Rounding::same(5.0), BG_HOVER);
                }
                paint_icon(
                    painter,
                    Icon::ChevronLeft,
                    Rect::from_center_size(prev_rect.center(), Vec2::splat(12.0)),
                    if prev_resp.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
                );
                paint_icon(
                    painter,
                    Icon::ChevronRight,
                    Rect::from_center_size(next_rect.center(), Vec2::splat(12.0)),
                    if next_resp.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
                );

                let text_clip = Rect::from_min_max(
                    Pos2::new(prev_rect.right() + 2.0, rect.top()),
                    Pos2::new(next_rect.left() - 2.0, rect.bottom()),
                );
                let galley =
                    painter.layout_no_wrap(label, FontId::proportional(12.0), TEXT_PRIMARY);
                painter.with_clip_rect(text_clip).galley(
                    Pos2::new(
                        (text_clip.center().x - galley.size().x * 0.5).max(text_clip.left()),
                        rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    TEXT_PRIMARY,
                );

                if prev_resp.on_hover_text("切换上一个预设").clicked() {
                    self.cycle_profile(-1);
                }
                if next_resp.on_hover_text("切换下一个预设").clicked() {
                    self.cycle_profile(1);
                }
            } else {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "暂无预设",
                    FontId::proportional(11.5),
                    TEXT_MUTED,
                );
            }

            if icon_button(
                ui,
                Icon::Plus,
                26.0,
                self.drafts.creating_new,
                false,
                "新建预设",
            )
            .clicked()
            {
                self.drafts.creating_new = !self.drafts.creating_new;
            }
            if has_profile {
                if icon_button(ui, Icon::Copy, 26.0, false, false, "复制当前预设").clicked() {
                    do_duplicate = true;
                }
                if icon_button(ui, Icon::Trash, 26.0, false, true, "删除当前预设").clicked() {
                    do_delete = true;
                }
            }
        });

        // 点 [+] 后在预设栏正下方展开紧凑类型选择条
        if self.drafts.creating_new {
            ui.add_space(5.0);
            egui::Frame::none()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, ACCENT))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("新建:")
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                        );
                        if quick_chip(ui, "自动滚轮", false).clicked() {
                            create_mode = Some(ProfileMode::Scroll);
                        }
                        if quick_chip(ui, "通用连发", false).clicked() {
                            create_mode = Some(ProfileMode::Repeat);
                        }
                        if quick_chip(ui, "动作串", false).clicked() {
                            create_mode = Some(ProfileMode::Macro);
                        }
                        if quick_chip(ui, "键位补丁", false).clicked() {
                            create_mode = Some(ProfileMode::KeyPatch);
                        }
                    });
                });
        }

        if let Some(mode) = create_mode {
            self.drafts.creating_new = false;
            self.drafts.tab = StudioTab::Profile;
            self.create_and_activate(ctx, mode);
        } else if do_duplicate {
            if let Some(mut copy) = self.cfg.profiles.get(self.active_idx).cloned() {
                copy.name = format!("{} (副本)", copy.name);
                copy.processes.clear();
                self.cfg.profiles.push(copy);
                self.active_idx = self.cfg.profiles.len() - 1;
                self.refresh_proc_buf();
                self.sync_profile(true);
            }
        } else if do_delete && !self.cfg.profiles.is_empty() {
            self.cfg.profiles.remove(self.active_idx);
            if self.cfg.profiles.is_empty() {
                self.active_idx = 0;
            } else if self.active_idx >= self.cfg.profiles.len() {
                self.active_idx = self.cfg.profiles.len() - 1;
            }
            self.refresh_proc_buf();
            self.sync_profile(true);
        }
    }

    fn render_compact_header(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        status_text: &str,
        tone: LiveTone,
    ) {
        let has_profiles = !self.cfg.profiles.is_empty();
        let pinned = self.cfg.general.always_on_top;

        ui.horizontal(|ui| {
            let pill_resp = status_pill(ui, status_text, tone);
            if pill_resp.drag_started() {
                self.begin_manual_drag();
            }

            let right_btns_w = if has_profiles { 150.0 } else { 120.0 };
            let drag_w = (ui.available_width() - right_btns_w).max(8.0);
            let (_, drag_resp) = ui.allocate_exact_size(Vec2::new(drag_w, 24.0), Sense::click_and_drag());
            if drag_resp.is_pointer_button_down_on() || drag_resp.drag_started() {
                self.begin_manual_drag();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, 24.0, false, true, "退出 InputPatcher").clicked() {
                    self.save_window_pos(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if icon_button(ui, Icon::Sliders, 24.0, false, false, "预设与全局设置").clicked() {
                    self.set_view_mode(ctx, ViewMode::Studio);
                }
                if icon_button(ui, Icon::Minimize, 24.0, false, false, "最小化到任务栏").clicked() {
                    minimize_window(self.hwnd_raw);
                }
                if has_profiles
                    && icon_button(ui, Icon::MinimizePill, 24.0, false, false, "收起为置顶胶囊")
                        .clicked()
                {
                    self.set_view_mode(ctx, ViewMode::Mini);
                }
                if icon_button(
                    ui,
                    Icon::Pin,
                    24.0,
                    pinned,
                    false,
                    if pinned {
                        "已置顶（点击取消置顶）"
                    } else {
                        "置顶悬浮（不抢焦点）"
                    },
                )
                .clicked()
                {
                    self.cfg.general.always_on_top = !pinned;
                    self.sync_general(false);
                }
            });
        });
    }

    fn render_profile_and_hero_row(&mut self, ui: &mut Ui, active: bool) {
        let (current_name, current_mode) = self
            .cfg
            .profiles
            .get(self.active_idx)
            .map(|p| (p.name.clone(), p.mode))
            .unwrap_or_else(|| ("默认预设".to_string(), ProfileMode::Scroll));
        let mode_badge = mode_short_label(current_mode);
        let matched_proc = self.cfg.profiles.get(self.active_idx).is_some_and(|p| {
            !self.last_external_process.is_empty() && p.matches_process(&self.last_external_process)
        });

        ui.horizontal(|ui| {
            let hero_w = 88.0;
            let selector_w = (ui.available_width() - hero_w - 8.0).max(140.0);
            let (sel_rect, _) = ui.allocate_exact_size(Vec2::new(selector_w, 34.0), Sense::hover());
            self.profile_selector_rect = sel_rect;

            let painter = ui.painter();
            painter.rect_filled(sel_rect, Rounding::same(9.0), BG_CARD);
            painter.rect_stroke(
                sel_rect,
                Rounding::same(9.0),
                Stroke::new(
                    1.0_f32,
                    if self.profile_picker_open {
                        ACCENT
                    } else {
                        BORDER_SUBTLE
                    },
                ),
            );

            let prev_rect = Rect::from_min_max(
                sel_rect.min,
                Pos2::new(sel_rect.left() + 26.0, sel_rect.bottom()),
            );
            let next_rect = Rect::from_min_max(
                Pos2::new(sel_rect.right() - 26.0, sel_rect.top()),
                sel_rect.max,
            );
            let mid_rect = Rect::from_min_max(
                Pos2::new(prev_rect.right(), sel_rect.top()),
                Pos2::new(next_rect.left(), sel_rect.bottom()),
            );

            let prev_resp =
                ui.interact(prev_rect, ui.make_persistent_id("prof_prev"), Sense::click());
            let next_resp =
                ui.interact(next_rect, ui.make_persistent_id("prof_next"), Sense::click());
            let mid_resp = ui.interact(mid_rect, ui.make_persistent_id("prof_mid"), Sense::click());

            if prev_resp.hovered() {
                painter.rect_filled(prev_rect.shrink(3.0), Rounding::same(6.0), BG_HOVER);
            }
            if next_resp.hovered() {
                painter.rect_filled(next_rect.shrink(3.0), Rounding::same(6.0), BG_HOVER);
            }
            if mid_resp.hovered() {
                painter.rect_filled(mid_rect.shrink(3.0), Rounding::same(6.0), BG_HOVER);
            }

            paint_icon(
                painter,
                Icon::ChevronLeft,
                Rect::from_center_size(prev_rect.center(), Vec2::splat(13.0)),
                if prev_resp.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
            );
            paint_icon(
                painter,
                Icon::ChevronRight,
                Rect::from_center_size(next_rect.center(), Vec2::splat(13.0)),
                if next_resp.hovered() { TEXT_PRIMARY } else { TEXT_MUTED },
            );

            let clip_rect = mid_rect.shrink2(Vec2::new(4.0, 2.0));
            let badge_galley = painter.layout_no_wrap(
                mode_badge.to_string(),
                FontId::proportional(10.0),
                ACCENT_BRIGHT,
            );
            let badge_w = badge_galley.size().x + 10.0;
            let title_galley =
                painter.layout_no_wrap(current_name, FontId::proportional(12.5), TEXT_PRIMARY);
            let arrow_sz = 10.0;
            let dot_w = if matched_proc { 8.0 } else { 0.0 };
            let content_w = (dot_w + badge_w + 5.0 + title_galley.size().x + 4.0 + arrow_sz)
                .min(clip_rect.width());
            let mut x = clip_rect.center().x - content_w * 0.5;

            if matched_proc {
                painter.circle_filled(Pos2::new(x + 2.5, clip_rect.center().y), 2.8, LIVE);
                x += dot_w;
            }
            let badge_rect = Rect::from_center_size(
                Pos2::new(x + badge_w * 0.5, clip_rect.center().y),
                Vec2::new(badge_w, 17.0),
            );
            painter.rect_filled(badge_rect, Rounding::same(4.5), ACCENT_SOFT);
            painter.galley(
                Pos2::new(
                    badge_rect.center().x - badge_galley.size().x * 0.5,
                    badge_rect.center().y - badge_galley.size().y * 0.5,
                ),
                badge_galley,
                ACCENT_BRIGHT,
            );
            x += badge_w + 5.0;

            let text_clip = Rect::from_min_max(
                Pos2::new(x, clip_rect.top()),
                Pos2::new((clip_rect.right() - arrow_sz - 3.0).max(x), clip_rect.bottom()),
            );
            painter.with_clip_rect(text_clip).galley(
                Pos2::new(text_clip.left(), clip_rect.center().y - title_galley.size().y * 0.5),
                title_galley,
                TEXT_PRIMARY,
            );
            paint_icon(
                painter,
                if self.profile_picker_open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                Rect::from_center_size(
                    Pos2::new(
                        (clip_rect.center().x + content_w * 0.5 - arrow_sz * 0.5)
                            .min(clip_rect.right() - arrow_sz * 0.5),
                        clip_rect.center().y,
                    ),
                    Vec2::splat(arrow_sz),
                ),
                TEXT_MUTED,
            );

            if prev_resp.on_hover_text("上一个预设").clicked() {
                self.cycle_profile(-1);
            }
            if next_resp.on_hover_text("下一个预设").clicked() {
                self.cycle_profile(1);
            }
            if mid_resp.on_hover_text("点击展开预设菜单").clicked() {
                self.profile_picker_open = !self.profile_picker_open;
            }

            let hook_mode = self.is_hook_driven_mode();
            let (btn_active, btn_label, btn_tip) = if hook_mode {
                if self.hooks_armed {
                    (true, "停用", "停用当前钩子规则".to_string())
                } else {
                    (false, "启用", "启用当前钩子规则".to_string())
                }
            } else {
                (
                    active,
                    if active { "停止" } else { "开始" },
                    format!(
                        "{}（全局热键 Ctrl+Shift+{}）",
                        if active { "停止当前任务" } else { "启动当前任务" },
                        self.cfg.general.toggle_hotkey
                    ),
                )
            };

            if hero_toggle_button(ui, btn_active, btn_label, Vec2::new(hero_w, 34.0), &btn_tip)
                .clicked()
            {
                self.trigger_primary_action();
            }
        });
    }

    fn render_floating_profile_dropdown(&mut self, ctx: &egui::Context) {
        if !self.profile_selector_rect.is_positive() {
            return;
        }
        let anchor = Pos2::new(
            self.profile_selector_rect.left(),
            self.profile_selector_rect.bottom() + 5.0,
        );
        let dropdown_w = (self.profile_selector_rect.width() + 96.0).min(COMPACT_W - 28.0);

        let mut pick_idx = None;
        let mut quick_create: Option<ProfileMode> = None;

        let area_resp = egui::Area::new(egui::Id::new("floating_profile_dropdown"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_rgb(20, 23, 31))
                    .stroke(Stroke::new(1.0_f32, BORDER_SHELL))
                    .rounding(Rounding::same(10.0))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 6.0),
                        blur: 14.0,
                        spread: 0.0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                    })
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(dropdown_w - 16.0);
                        egui::ScrollArea::vertical()
                            .id_salt("floating_profile_list")
                            .max_height(106.0)
                            .show(ui, |ui| {
                                for (i, p) in self.cfg.profiles.iter().enumerate() {
                                    let is_cur = i == self.active_idx;
                                    let mode_tag = mode_short_label(p.mode);
                                    let w = ui.available_width();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::click());

                                    let bg = if is_cur {
                                        ACCENT_SOFT
                                    } else if resp.hovered() {
                                        BG_HOVER
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let painter = ui.painter();
                                    if bg != Color32::TRANSPARENT {
                                        painter.rect_filled(rect, Rounding::same(6.0), bg);
                                    }
                                    if is_cur {
                                        painter.rect_stroke(
                                            rect,
                                            Rounding::same(6.0),
                                            Stroke::new(1.0_f32, ACCENT),
                                        );
                                    }

                                    let tag_galley = painter.layout_no_wrap(
                                        mode_tag.to_string(),
                                        FontId::proportional(10.5),
                                        if is_cur { ACCENT_BRIGHT } else { TEXT_MUTED },
                                    );
                                    let tag_x = rect.right() - tag_galley.size().x - 8.0;
                                    painter.galley(
                                        Pos2::new(
                                            tag_x,
                                            rect.center().y - tag_galley.size().y * 0.5,
                                        ),
                                        tag_galley,
                                        TEXT_MUTED,
                                    );

                                    let name_clip = Rect::from_min_max(
                                        Pos2::new(rect.left() + 8.0, rect.top()),
                                        Pos2::new((tag_x - 6.0).max(rect.left() + 12.0), rect.bottom()),
                                    );
                                    let name_galley = painter.layout_no_wrap(
                                        p.name.clone(),
                                        FontId::proportional(12.0),
                                        if is_cur { Color32::WHITE } else { TEXT_PRIMARY },
                                    );
                                    painter.with_clip_rect(name_clip).galley(
                                        Pos2::new(
                                            name_clip.left(),
                                            rect.center().y - name_galley.size().y * 0.5,
                                        ),
                                        name_galley,
                                        TEXT_PRIMARY,
                                    );

                                    if resp.clicked() {
                                        pick_idx = Some(i);
                                    }
                                }
                            });

                        ui.add_space(5.0);
                        ui.horizontal(|ui| {
                            if quick_chip(ui, "+ 滚轮", false).clicked() {
                                quick_create = Some(ProfileMode::Scroll);
                            }
                            if quick_chip(ui, "+ 连发", false).clicked() {
                                quick_create = Some(ProfileMode::Repeat);
                            }
                            if quick_chip(ui, "+ 动作", false).clicked() {
                                quick_create = Some(ProfileMode::Macro);
                            }
                            if quick_chip(ui, "+ 键位", false).clicked() {
                                quick_create = Some(ProfileMode::KeyPatch);
                            }
                        });
                    });
            });

        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    !area_resp.response.rect.contains(pos)
                        && !self.profile_selector_rect.contains(pos)
                })
        });
        let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        if let Some(i) = pick_idx {
            self.select_profile(i, true);
            self.profile_picker_open = false;
            self.sync_viewport_and_position(ctx);
        } else if let Some(mode) = quick_create {
            self.create_and_activate(ctx, mode);
        } else if clicked_outside || esc_pressed {
            self.profile_picker_open = false;
        }
    }

    fn render_mode_card(&mut self, ctx: &egui::Context, ui: &mut Ui) -> bool {
        let mut changed = false;
        let mut jump_to_tab: Option<StudioTab> = None;

        section_card(ui, |ui| {
            let Some(p) = self.cfg.profiles.get_mut(self.active_idx) else {
                return;
            };

            match p.mode {
                ProfileMode::Scroll => {
                    let ms = compute_scroll_interval_ms(p.scroll.speed);
                    let speed_badge = format!("{}档 · {}ms", p.scroll.speed, ms);
                    if precision_slider_u32(
                        ui,
                        &mut p.scroll.speed,
                        PrecisionSliderSpec {
                            id_salt: "scroll_speed",
                            label: "滚动速度",
                            badge_text: &speed_badge,
                            min: MIN_SPEED,
                            max: MAX_SPEED,
                            default_val: DEFAULT_SPEED,
                            wheel_step: 1,
                            logarithmic: false,
                            accent: ACCENT,
                        },
                    ) {
                        changed = true;
                    }

                    ui.add_space(6.0);

                    let amp_badge = format!("{} 刻度", p.scroll.amplitude);
                    if precision_slider_u32(
                        ui,
                        &mut p.scroll.amplitude,
                        PrecisionSliderSpec {
                            id_salt: "scroll_amp",
                            label: "单次幅度",
                            badge_text: &amp_badge,
                            min: MIN_AMPLITUDE,
                            max: MAX_AMPLITUDE,
                            default_val: DEFAULT_AMPLITUDE,
                            wheel_step: 1,
                            logarithmic: false,
                            accent: ACCENT,
                        },
                    ) {
                        changed = true;
                    }

                    ui.add_space(8.0);

                    if segmented_bar(
                        ui,
                        &[
                            (ScrollDirection::Down, "向下", Some(Icon::ArrowDown)),
                            (ScrollDirection::Up, "向上", Some(Icon::ArrowUp)),
                            (ScrollDirection::Left, "向左", Some(Icon::ArrowLeft)),
                            (ScrollDirection::Right, "向右", Some(Icon::ArrowRight)),
                        ],
                        &mut p.scroll.direction,
                        28.0,
                    ) {
                        changed = true;
                    }
                }
                ProfileMode::Repeat => {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("连发目标").size(12.0).color(TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let cap_active =
                                self.drafts.capturing == Some(CaptureTarget::RepeatTarget);
                            if capture_button(ui, cap_active, "录键")
                                .on_hover_text("按下键盘键、XInput 手柄键（含 LT/RT）或在窗外点击鼠标，按 Esc 或再点取消")
                                .clicked()
                            {
                                self.drafts
                                    .toggle_capture(ctx, CaptureTarget::RepeatTarget, self.hwnd_raw);
                            }
                            let (target_txt, target_col) = if p.repeat.target.trim().is_empty() {
                                ("未设置".to_string(), TEXT_HINT)
                            } else {
                                (friendly_action_label(&p.repeat.target), TEXT_PRIMARY)
                            };
                            ui.label(
                                egui::RichText::new(target_txt)
                                    .size(12.0)
                                    .strong()
                                    .color(target_col),
                            );
                        });
                    });

                    ui.add_space(6.0);

                    let interval_badge = format_repeat_interval_badge(p.repeat.interval_ms);
                    let step = repeat_interval_step(p.repeat.interval_ms);
                    if precision_slider_u32(
                        ui,
                        &mut p.repeat.interval_ms,
                        PrecisionSliderSpec {
                            id_salt: "repeat_interval",
                            label: "连发间隔",
                            badge_text: &interval_badge,
                            min: MIN_REPEAT_INTERVAL_MS,
                            max: MAX_REPEAT_SLIDER_MS,
                            default_val: DEFAULT_REPEAT_INTERVAL_MS,
                            wheel_step: step,
                            logarithmic: true,
                            accent: ACCENT,
                        },
                    ) {
                        changed = true;
                    }

                    ui.add_space(5.0);

                    let hold_label = match &p.repeat.hold_trigger_key {
                        Some(k) if !k.is_empty() => {
                            format!("按住 {} 触发", friendly_action_label(k))
                        }
                        _ => "按住触发".to_string(),
                    };
                    if segmented_bar(
                        ui,
                        &[
                            (TriggerMode::Toggle, "托管循环", None),
                            (TriggerMode::Hold, hold_label.as_str(), None),
                        ],
                        &mut p.repeat.trigger,
                        27.0,
                    ) {
                        changed = true;
                    }

                    ui.add_space(5.0);

                    ui.horizontal(|ui| {
                        let jitter_txt = format!("抖动 ±{}%", p.repeat.jitter_percent);
                        if quick_chip(ui, &jitter_txt, false).clicked() {
                            jump_to_tab = Some(StudioTab::ModeConfig);
                        }
                        if p.repeat.fixed_x.is_some()
                            && quick_chip(ui, "已设固定坐标", true).clicked()
                        {
                            jump_to_tab = Some(StudioTab::ModeConfig);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quick_chip(ui, "高级参数", false).clicked() {
                                jump_to_tab = Some(StudioTab::ModeConfig);
                            }
                        });
                    });
                }
                ProfileMode::Macro => {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "循环动作序列（共 {} 步）",
                                p.macro_steps.len()
                            ))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quick_chip(ui, "编辑步骤", false).clicked() {
                                jump_to_tab = Some(StudioTab::ModeConfig);
                            }
                        });
                    });

                    ui.add_space(6.0);

                    if p.macro_steps.is_empty() {
                        empty_hint(ui, "尚未添加动作步骤", "点击右上角「编辑步骤」创建循环序列");
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("compact_macro_preview")
                            .max_height(114.0)
                            .show(ui, |ui| {
                                for (i, step) in p.macro_steps.iter().enumerate() {
                                    let w = ui.available_width();
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
                                    let painter = ui.painter();
                                    painter.rect_filled(rect, Rounding::same(5.0), BG_WELL);
                                    painter.text(
                                        Pos2::new(rect.left() + 8.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("#{}", i + 1),
                                        FontId::monospace(10.5),
                                        ACCENT_BRIGHT,
                                    );
                                    painter.text(
                                        Pos2::new(rect.left() + 30.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        friendly_action_label(&step.action),
                                        FontId::proportional(11.5),
                                        TEXT_PRIMARY,
                                    );
                                    painter.text(
                                        Pos2::new(rect.right() - 8.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        format!("{} ms", step.delay_ms),
                                        FontId::monospace(10.5),
                                        TEXT_MUTED,
                                    );
                                }
                            });
                    }
                }
                ProfileMode::KeyPatch => {
                    let total = p.remaps.len() + p.toggle_holds.len();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "键位转译 {} · 长按锁 {}",
                                p.remaps.len(),
                                p.toggle_holds.len()
                            ))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if quick_chip(ui, "编辑规则", false).clicked() {
                                jump_to_tab = Some(StudioTab::ModeConfig);
                            }
                        });
                    });

                    ui.add_space(6.0);

                    if total == 0 {
                        empty_hint(ui, "尚未添加键位规则", "点击右上角「编辑规则」添加转译或长按锁");
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("compact_keypatch_preview")
                            .max_height(114.0)
                            .show(ui, |ui| {
                                for r in &p.remaps {
                                    let w = ui.available_width();
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
                                    let painter = ui.painter();
                                    painter.rect_filled(rect, Rounding::same(5.0), BG_WELL);
                                    painter.text(
                                        Pos2::new(rect.left() + 8.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        "转译",
                                        FontId::proportional(10.5),
                                        ACCENT_BRIGHT,
                                    );
                                    painter.text(
                                        Pos2::new(rect.left() + 40.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("{} → {}", friendly_action_label(&r.from), friendly_action_label(&r.to)),
                                        FontId::proportional(11.5),
                                        TEXT_PRIMARY,
                                    );
                                }
                                for h in &p.toggle_holds {
                                    let w = ui.available_width();
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
                                    let painter = ui.painter();
                                    painter.rect_filled(rect, Rounding::same(5.0), BG_WELL);
                                    painter.text(
                                        Pos2::new(rect.left() + 8.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        "长按",
                                        FontId::proportional(10.5),
                                        AMBER_BRIGHT,
                                    );
                                    let hold_desc = if h.trigger.eq_ignore_ascii_case(&h.target) {
                                        format!("按 {} 切换长按", friendly_action_label(&h.trigger))
                                    } else {
                                        format!(
                                            "按 {} → 长按 {}",
                                            friendly_action_label(&h.trigger),
                                            friendly_action_label(&h.target)
                                        )
                                    };
                                    painter.text(
                                        Pos2::new(rect.left() + 40.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        hold_desc,
                                        FontId::proportional(11.5),
                                        TEXT_PRIMARY,
                                    );
                                }
                            });
                    }
                }
            }
        });

        if let Some(tab) = jump_to_tab {
            self.open_studio_at(ctx, tab);
        }

        changed
    }

    fn render_footer(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        if self.status.needs_elevation {
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
            let bg = if resp.hovered() {
                Color32::from_rgb(159, 18, 57)
            } else {
                Color32::from_rgb(127, 29, 29)
            };
            ui.painter().rect_filled(rect, Rounding::same(6.0), bg);
            ui.painter()
                .rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, DANGER_HOVER));
            paint_icon(
                ui.painter(),
                Icon::Shield,
                Rect::from_center_size(
                    Pos2::new(rect.left() + 14.0, rect.center().y),
                    Vec2::splat(13.0),
                ),
                DANGER_TEXT,
            );
            ui.painter().text(
                Pos2::new(rect.center().x + 6.0, rect.center().y),
                Align2::CENTER_CENTER,
                "目标为管理员窗口 · 点击以管理员重启",
                FontId::proportional(11.5),
                Color32::WHITE,
            );
            if resp.clicked() {
                self.request_relaunch_admin(ctx);
            }
            return;
        }

        ui.horizontal(|ui| {
            if self.hotkey_registered {
                keycap_badge(ui, &format!("Ctrl+Shift+{}", self.cfg.general.toggle_hotkey));
                ui.label(egui::RichText::new("启停").size(10.5).color(TEXT_MUTED));
            }
            if self.cfg.general.double_esc_panic {
                keycap_badge(ui, "Esc×2");
                ui.label(egui::RichText::new("急停").size(10.5).color(TEXT_MUTED));
            }

            if !self.last_external_process.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let proc_label = truncate_str(&self.last_external_process, 17);
                    ui.label(
                        egui::RichText::new(proc_label)
                            .font(FontId::monospace(10.0))
                            .color(TEXT_MUTED),
                    )
                    .on_hover_text(format!("当前前台进程：{}", self.last_external_process));
                });
            }
        });
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

impl eframe::App for HudApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.drafts.cancel_pending_captures();
        unregister_hud_hotkey(self.hwnd_raw);
        let _ = self.engine_tx.send(EngineCommand::Shutdown);
        self.config_dirty_since = None;
        let _ = save_config(&self.cfg);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_window_pos(ctx);
        }
        self.step_manual_drag(ctx);
        self.poll_background(ctx);
        self.sync_viewport_and_position(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| match self.view_mode {
                ViewMode::Mini => self.render_mini_capsule(ctx, ui),
                ViewMode::Compact | ViewMode::Studio => self.render_panel_shell(ctx, ui),
            });
    }
}
