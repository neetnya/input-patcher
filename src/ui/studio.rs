use crate::config::{
    AppConfig, MacroStep, ProfileConfig, ProfileMode, RemapRule, ToggleHoldRule,
    MAX_REPEAT_INTERVAL_MS, MIN_REPEAT_INTERVAL_MS,
};
use crate::ui::icons::Icon;
use crate::ui::theme::*;
use crate::ui::widgets::{
    capture_button, capture_button_labeled, empty_hint, friendly_action_label, icon_button,
    precision_slider_u32, section_card, segmented_bar, subtle_action_button, toggle_switch,
    PrecisionSliderSpec,
};
use crate::win32::hooks::{InputRecorder, RecordedInput};
use crate::win32::window::{get_cursor_screen_pos, is_elevated};
use eframe::egui::{self, FontId, Rounding, Stroke, Ui};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioTab {
    Profile,
    /// 按当前预设类型专属展示：连发参数 / 动作步骤 / 转译与长按（滚轮模式与无预设时不显示）
    ModeConfig,
    General,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    RepeatTarget,
    HoldTrigger,
    NewRemapFrom,
    NewRemapTo,
    NewHoldTrigger,
    NewHoldTarget,
    NewMacroAction,
    GlobalHotkey,
}

impl CaptureTarget {
    fn allows_mouse_click(self) -> bool {
        matches!(
            self,
            Self::RepeatTarget | Self::NewRemapTo | Self::NewMacroAction
        )
    }

    fn allows_gamepad(self) -> bool {
        !matches!(self, Self::GlobalHotkey)
    }
}

pub struct StudioDrafts {
    pub tab: StudioTab,
    pub proc_buf: String,
    pub new_remap_from: String,
    pub new_remap_to: String,
    pub new_hold_trigger: String,
    pub new_hold_target: String,
    pub new_macro_action: String,
    pub new_macro_delay: u32,
    pub creating_new: bool,
    pub capturing: Option<CaptureTarget>,
    pub macro_recording: bool,
    pub last_macro_rec_ts: Option<u64>,
    pub recorder: Option<InputRecorder>,
    pub coord_pick_deadline: Option<Instant>,
}

impl StudioDrafts {
    pub fn new(initial_procs: String) -> Self {
        Self {
            tab: StudioTab::Profile,
            proc_buf: initial_procs,
            new_remap_from: String::new(),
            new_remap_to: String::new(),
            new_hold_trigger: String::new(),
            new_hold_target: String::new(),
            new_macro_action: String::new(),
            new_macro_delay: 120,
            creating_new: false,
            capturing: None,
            macro_recording: false,
            last_macro_rec_ts: None,
            recorder: None,
            coord_pick_deadline: None,
        }
    }

    pub fn cancel_pending_captures(&mut self) {
        self.capturing = None;
        self.macro_recording = false;
        self.last_macro_rec_ts = None;
        self.recorder = None;
        self.coord_pick_deadline = None;
    }

    pub fn toggle_capture(&mut self, ctx: &egui::Context, target: CaptureTarget, hud_hwnd: isize) {
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        if self.capturing == Some(target) {
            self.cancel_pending_captures();
        } else {
            self.macro_recording = false;
            self.last_macro_rec_ts = None;
            self.capturing = Some(target);
            let ignore_hwnd = if target.allows_mouse_click() {
                hud_hwnd
            } else {
                0
            };
            self.recorder = Some(InputRecorder::start(
                target.allows_mouse_click(),
                target.allows_gamepad(),
                ignore_hwnd,
            ));
        }
    }

    pub fn toggle_macro_record(&mut self, ctx: &egui::Context, hud_hwnd: isize) {
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        if self.macro_recording {
            self.cancel_pending_captures();
        } else {
            self.capturing = None;
            self.macro_recording = true;
            self.last_macro_rec_ts = None;
            self.recorder = Some(InputRecorder::start(true, true, hud_hwnd));
        }
    }
}

#[derive(Default)]
pub struct StudioResult {
    pub profile_changed: bool,
    pub general_changed: bool,
    pub hotkey_changed: bool,
    pub relaunch_admin: bool,
}

pub fn create_profile_of_mode(cfg: &mut AppConfig, mode: ProfileMode) -> usize {
    let n = cfg.profiles.len() + 1;
    let mut p = ProfileConfig::default_scroll();
    p.processes.clear();
    p.mode = mode;
    p.name = match mode {
        ProfileMode::Scroll => format!("自动滚轮 {}", n),
        ProfileMode::Repeat => format!("通用连发 {}", n),
        ProfileMode::Macro => format!("动作串 {}", n),
        ProfileMode::KeyPatch => format!("键位补丁 {}", n),
    };
    cfg.profiles.push(p);
    cfg.profiles.len() - 1
}

fn form_row(ui: &mut Ui, label: &str, add_field: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(58.0, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(egui::RichText::new(label).size(12.0).color(TEXT_SECONDARY));
            },
        );
        add_field(ui);
    });
}

fn styled_text_edit(ui: &mut Ui, text: &mut String, width: f32, hint: &str) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .text_color(TEXT_PRIMARY)
            .hint_text(egui::RichText::new(hint).color(TEXT_HINT))
            .margin(egui::Margin::symmetric(8.0, 4.0)),
    )
}

/// 轮询按键录制（基于 GetAsyncKeyState + XInputGetState，支持键盘 + 鼠标 + XInput 手柄/扳机）和 3 秒倒计时坐标拾取
pub fn poll_studio_captures(
    ctx: &egui::Context,
    cfg: &mut AppConfig,
    active_idx: usize,
    drafts: &mut StudioDrafts,
    res: &mut StudioResult,
) {
    if drafts.capturing.is_some() || drafts.macro_recording {
        ctx.request_repaint_after(Duration::from_millis(16));
        let events = drafts
            .recorder
            .as_mut()
            .map(|r| r.poll())
            .unwrap_or_default();

        if let Some(target) = drafts.capturing {
            if let Some(ev) = events.into_iter().next() {
                match ev {
                    RecordedInput::Cancelled => {
                        drafts.cancel_pending_captures();
                    }
                    RecordedInput::Mouse { action, .. } => {
                        drafts.cancel_pending_captures();
                        match target {
                            CaptureTarget::RepeatTarget => {
                                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                                    p.repeat.target = action.to_string();
                                    res.profile_changed = true;
                                }
                            }
                            CaptureTarget::NewRemapTo => {
                                drafts.new_remap_to = action.to_string();
                            }
                            CaptureTarget::NewMacroAction => {
                                drafts.new_macro_action = action.to_string();
                            }
                            _ => {}
                        }
                    }
                    RecordedInput::Key { name, .. } => {
                        drafts.cancel_pending_captures();
                        match target {
                            CaptureTarget::RepeatTarget => {
                                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                                    p.repeat.target = format!("key:{}", name);
                                    res.profile_changed = true;
                                }
                            }
                            CaptureTarget::HoldTrigger => {
                                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                                    p.repeat.hold_trigger_key = Some(name);
                                    res.profile_changed = true;
                                }
                            }
                            CaptureTarget::NewRemapFrom => {
                                drafts.new_remap_from = name;
                            }
                            CaptureTarget::NewRemapTo => {
                                drafts.new_remap_to = format!("key:{}", name);
                            }
                            CaptureTarget::NewHoldTrigger => {
                                let was_same = drafts.new_hold_target.is_empty()
                                    || drafts.new_hold_target == drafts.new_hold_trigger;
                                drafts.new_hold_trigger = name.clone();
                                if was_same {
                                    drafts.new_hold_target = name;
                                }
                            }
                            CaptureTarget::NewHoldTarget => {
                                drafts.new_hold_target = name;
                            }
                            CaptureTarget::NewMacroAction => {
                                drafts.new_macro_action = format!("key:{}", name);
                            }
                            CaptureTarget::GlobalHotkey => {
                                cfg.general.toggle_hotkey = name;
                                res.hotkey_changed = true;
                                res.general_changed = true;
                            }
                        }
                    }
                    RecordedInput::Gamepad { button, .. } => {
                        drafts.cancel_pending_captures();
                        let gp_action = button.to_action_string();
                        match target {
                            CaptureTarget::RepeatTarget => {
                                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                                    p.repeat.target = gp_action;
                                    res.profile_changed = true;
                                }
                            }
                            CaptureTarget::HoldTrigger => {
                                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                                    p.repeat.hold_trigger_key = Some(gp_action);
                                    res.profile_changed = true;
                                }
                            }
                            CaptureTarget::NewRemapFrom => {
                                drafts.new_remap_from = gp_action;
                            }
                            CaptureTarget::NewRemapTo => {
                                drafts.new_remap_to = gp_action;
                            }
                            CaptureTarget::NewHoldTrigger => {
                                let was_same = drafts.new_hold_target.is_empty()
                                    || drafts.new_hold_target == drafts.new_hold_trigger;
                                drafts.new_hold_trigger = gp_action.clone();
                                if was_same {
                                    drafts.new_hold_target = gp_action;
                                }
                            }
                            CaptureTarget::NewHoldTarget => {
                                drafts.new_hold_target = gp_action;
                            }
                            CaptureTarget::NewMacroAction => {
                                drafts.new_macro_action = gp_action;
                            }
                            CaptureTarget::GlobalHotkey => {}
                        }
                    }
                }
            }
        } else if drafts.macro_recording {
            for ev in events {
                match ev {
                    RecordedInput::Cancelled => {
                        drafts.cancel_pending_captures();
                        break;
                    }
                    RecordedInput::Key { name, ts_ms } => {
                        if let Some(p) = cfg.profiles.get_mut(active_idx) {
                            if let Some(prev_ts) = drafts.last_macro_rec_ts {
                                if let Some(last) = p.macro_steps.last_mut() {
                                    last.delay_ms =
                                        ts_ms.saturating_sub(prev_ts).clamp(20, 5000) as u32;
                                }
                            }
                            p.macro_steps.push(MacroStep {
                                action: format!("key:{}", name),
                                delay_ms: 150,
                                fixed_x: None,
                                fixed_y: None,
                            });
                            drafts.last_macro_rec_ts = Some(ts_ms);
                            res.profile_changed = true;
                        }
                    }
                    RecordedInput::Mouse { action, ts_ms } => {
                        if let Some(p) = cfg.profiles.get_mut(active_idx) {
                            if let Some(prev_ts) = drafts.last_macro_rec_ts {
                                if let Some(last) = p.macro_steps.last_mut() {
                                    last.delay_ms =
                                        ts_ms.saturating_sub(prev_ts).clamp(20, 5000) as u32;
                                }
                            }
                            p.macro_steps.push(MacroStep {
                                action: action.to_string(),
                                delay_ms: 150,
                                fixed_x: None,
                                fixed_y: None,
                            });
                            drafts.last_macro_rec_ts = Some(ts_ms);
                            res.profile_changed = true;
                        }
                    }
                    RecordedInput::Gamepad { button, ts_ms } => {
                        if let Some(p) = cfg.profiles.get_mut(active_idx) {
                            if let Some(prev_ts) = drafts.last_macro_rec_ts {
                                if let Some(last) = p.macro_steps.last_mut() {
                                    last.delay_ms =
                                        ts_ms.saturating_sub(prev_ts).clamp(20, 5000) as u32;
                                }
                            }
                            p.macro_steps.push(MacroStep {
                                action: button.to_action_string(),
                                delay_ms: 150,
                                fixed_x: None,
                                fixed_y: None,
                            });
                            drafts.last_macro_rec_ts = Some(ts_ms);
                            res.profile_changed = true;
                        }
                    }
                }
            }
        }
    }

    if let Some(deadline) = drafts.coord_pick_deadline {
        ctx.request_repaint_after(Duration::from_millis(50));
        if Instant::now() >= deadline {
            drafts.coord_pick_deadline = None;
            if let Some((cx, cy)) = get_cursor_screen_pos() {
                if let Some(p) = cfg.profiles.get_mut(active_idx) {
                    p.repeat.fixed_x = Some(cx);
                    p.repeat.fixed_y = Some(cy);
                    res.profile_changed = true;
                }
            }
        }
    }
}

pub struct StudioEnv<'a> {
    pub last_external_process: &'a str,
    pub hotkey_registered: bool,
    pub hud_hwnd: isize,
}

pub fn show_studio(
    ctx: &egui::Context,
    ui: &mut Ui,
    cfg: &mut AppConfig,
    active_idx: &mut usize,
    drafts: &mut StudioDrafts,
    env: StudioEnv<'_>,
) -> StudioResult {
    let mut res = StudioResult::default();
    poll_studio_captures(ctx, cfg, *active_idx, drafts, &mut res);

    let active_mode = cfg.profiles.get(*active_idx).map(|p| p.mode);

    match active_mode {
        None | Some(ProfileMode::Scroll) => {
            if drafts.tab == StudioTab::ModeConfig {
                drafts.tab = StudioTab::Profile;
            }
            segmented_bar(
                ui,
                &[
                    (StudioTab::Profile, "预设", None),
                    (StudioTab::General, "全局", None),
                ],
                &mut drafts.tab,
                29.0,
            );
        }
        Some(ProfileMode::Repeat) => {
            segmented_bar(
                ui,
                &[
                    (StudioTab::Profile, "预设", None),
                    (StudioTab::ModeConfig, "连发参数", None),
                    (StudioTab::General, "全局", None),
                ],
                &mut drafts.tab,
                29.0,
            );
        }
        Some(ProfileMode::Macro) => {
            segmented_bar(
                ui,
                &[
                    (StudioTab::Profile, "预设", None),
                    (StudioTab::ModeConfig, "动作步骤", None),
                    (StudioTab::General, "全局", None),
                ],
                &mut drafts.tab,
                29.0,
            );
        }
        Some(ProfileMode::KeyPatch) => {
            segmented_bar(
                ui,
                &[
                    (StudioTab::Profile, "预设", None),
                    (StudioTab::ModeConfig, "转译/长按", None),
                    (StudioTab::General, "全局", None),
                ],
                &mut drafts.tab,
                29.0,
            );
        }
    }

    ui.add_space(7.0);

    let scroll_max_h = (ui.available_height() - 30.0).max(180.0);
    egui::ScrollArea::vertical()
        .id_salt("studio_scroll")
        .max_height(scroll_max_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(1.0);
            match drafts.tab {
                StudioTab::Profile => {
                    render_profile_tab(
                        ui,
                        cfg,
                        active_idx,
                        drafts,
                        env.last_external_process,
                        &mut res,
                    );
                }
                StudioTab::ModeConfig => match active_mode {
                    Some(ProfileMode::Repeat) => {
                        render_repeat_tab(ui, cfg, *active_idx, drafts, env.hud_hwnd, &mut res);
                    }
                    Some(ProfileMode::Macro) => {
                        render_macro_tab(ui, cfg, *active_idx, drafts, env.hud_hwnd, &mut res);
                    }
                    Some(ProfileMode::KeyPatch) => {
                        render_remap_hold_tab(ui, cfg, *active_idx, drafts, env.hud_hwnd, &mut res);
                    }
                    _ => {
                        render_profile_tab(
                            ui,
                            cfg,
                            active_idx,
                            drafts,
                            env.last_external_process,
                            &mut res,
                        );
                    }
                },
                StudioTab::General => {
                    render_general_tab(
                        ui,
                        cfg,
                        drafts,
                        env.hotkey_registered,
                        env.hud_hwnd,
                        &mut res,
                    );
                }
            }
            ui.add_space(2.0);
        });

    res
}

fn render_profile_tab(
    ui: &mut Ui,
    cfg: &mut AppConfig,
    active_idx: &mut usize,
    drafts: &mut StudioDrafts,
    last_external_process: &str,
    res: &mut StudioResult,
) {
    if let Some(p) = cfg.profiles.get_mut(*active_idx) {
        section_card(ui, |ui| {
            ui.label(
                egui::RichText::new("预设属性")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);

            form_row(ui, "预设名称", |ui| {
                let field_w = (ui.available_width() - 16.0).max(120.0);
                if styled_text_edit(ui, &mut p.name, field_w, "输入预设名称").changed() {
                    res.profile_changed = true;
                }
            });

            form_row(ui, "预设类型", |ui| {
                if segmented_bar(
                    ui,
                    &[
                        (ProfileMode::Scroll, "滚轮", None),
                        (ProfileMode::Repeat, "连发", None),
                        (ProfileMode::Macro, "动作", None),
                        (ProfileMode::KeyPatch, "键位", None),
                    ],
                    &mut p.mode,
                    26.0,
                ) {
                    res.profile_changed = true;
                }
            });

            form_row(ui, "绑定进程", |ui| {
                let field_w = (ui.available_width() - 16.0).max(120.0);
                if styled_text_edit(
                    ui,
                    &mut drafts.proc_buf,
                    field_w,
                    "如 Telegram.exe, game.exe",
                )
                .on_hover_text("多个进程名用英文逗号隔开；留空则仅手动切换")
                .changed()
                {
                    p.processes = drafts
                        .proc_buf
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    res.profile_changed = true;
                }
            });

            if !last_external_process.is_empty() {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(64.0);
                    let already = p.matches_process(last_external_process);
                    let btn_label = if already {
                        format!("已绑定 {}", last_external_process)
                    } else {
                        format!("捕获 {}", last_external_process)
                    };
                    if subtle_action_button(ui, Icon::Crosshair, &btn_label, false)
                        .on_hover_text("将上次切入的应用进程自动加入当前预设")
                        .clicked()
                        && !already
                    {
                        p.processes.push(last_external_process.to_string());
                        drafts.proc_buf = p.processes.join(", ");
                        res.profile_changed = true;
                    }
                });
            }
        });
    } else {
        let mut create_mode: Option<ProfileMode> = None;
        section_card(ui, |ui| {
            ui.label(
                egui::RichText::new("新建预设")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if subtle_action_button(ui, Icon::Plus, "自动滚轮", false).clicked() {
                    create_mode = Some(ProfileMode::Scroll);
                }
                if subtle_action_button(ui, Icon::Plus, "通用连发", false).clicked() {
                    create_mode = Some(ProfileMode::Repeat);
                }
                if subtle_action_button(ui, Icon::Plus, "动作串", false).clicked() {
                    create_mode = Some(ProfileMode::Macro);
                }
                if subtle_action_button(ui, Icon::Plus, "键位补丁", false).clicked() {
                    create_mode = Some(ProfileMode::KeyPatch);
                }
            });
        });
        if let Some(mode) = create_mode {
            *active_idx = create_profile_of_mode(cfg, mode);
            drafts.proc_buf.clear();
            res.profile_changed = true;
        }
    }
}

fn render_repeat_tab(
    ui: &mut Ui,
    cfg: &mut AppConfig,
    active_idx: usize,
    drafts: &mut StudioDrafts,
    hud_hwnd: isize,
    res: &mut StudioResult,
) {
    let Some(p) = cfg.profiles.get_mut(active_idx) else {
        return;
    };

    section_card(ui, |ui| {
        ui.label(
            egui::RichText::new("连发详细参数")
                .size(12.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(6.0);

        form_row(ui, "连发目标", |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cap_active = drafts.capturing == Some(CaptureTarget::RepeatTarget);
                if capture_button(ui, cap_active, "录制按键")
                    .on_hover_text("按下键盘键、XInput 手柄键（含 LT/RT）或在窗外点击鼠标，按 Esc 或再点取消")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::RepeatTarget, hud_hwnd);
                }
                let edit_w = (ui.available_width() - 16.0).max(80.0);
                if styled_text_edit(ui, &mut p.repeat.target, edit_w, "点击右侧录制按键").changed()
                {
                    res.profile_changed = true;
                }
            });
        });

        ui.add_space(2.0);
        let mut trig_str = p.repeat.hold_trigger_key.clone().unwrap_or_default();
        form_row(ui, "按住触发", |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cap_active = drafts.capturing == Some(CaptureTarget::HoldTrigger);
                if capture_button(ui, cap_active, "录制触发")
                    .on_hover_text("按下键盘键、鼠标侧键或 XInput 手柄键（含 LT/RT）设为 Hold 触发键，按 Esc 取消")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::HoldTrigger, hud_hwnd);
                }
                let edit_w = (ui.available_width() - 16.0).max(80.0);
                if styled_text_edit(ui, &mut trig_str, edit_w, "按住模式触发键（可选）").changed()
                {
                    p.repeat.hold_trigger_key = if trig_str.trim().is_empty() {
                        None
                    } else {
                        Some(trig_str.trim().to_string())
                    };
                    res.profile_changed = true;
                }
            });
        });

        ui.add_space(8.0);
        let mut jitter_u32 = p.repeat.jitter_percent as u32;
        let jitter_badge = format!("±{}%", jitter_u32);
        if precision_slider_u32(
            ui,
            &mut jitter_u32,
            PrecisionSliderSpec {
                id_salt: "studio_jitter",
                label: "随机时间抖动",
                badge_text: &jitter_badge,
                min: 0,
                max: 30,
                default_val: 10,
                wheel_step: 1,
                logarithmic: false,
                accent: ACCENT,
            },
        ) {
            p.repeat.jitter_percent = jitter_u32 as u8;
            res.profile_changed = true;
        }

        ui.add_space(8.0);
        form_row(ui, "精确间隔", |ui| {
            if ui
                .add(
                    egui::DragValue::new(&mut p.repeat.interval_ms)
                        .range(MIN_REPEAT_INTERVAL_MS..=MAX_REPEAT_INTERVAL_MS)
                        .speed(10.0)
                        .suffix(" ms"),
                )
                .on_hover_text("支持 20ms ~ 3600000ms（1 小时），拖动或双击直接输入数值")
                .changed()
            {
                res.profile_changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new("最高 1 小时")
                        .size(10.5)
                        .color(TEXT_HINT),
                );
            });
        });

        ui.add_space(4.0);
        form_row(ui, "计次上限", |ui| {
            let mut max_c = p.repeat.max_count as u32;
            if ui
                .add(
                    egui::DragValue::new(&mut max_c)
                        .range(0..=99999)
                        .suffix(" 次"),
                )
                .on_hover_text("0 表示无限次数，达到上限后自动停止")
                .changed()
            {
                p.repeat.max_count = max_c as u64;
                res.profile_changed = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("0 = 不限").size(10.5).color(TEXT_HINT));
            });
        });

        ui.add_space(4.0);
        let mut use_fixed = p.repeat.fixed_x.is_some() && p.repeat.fixed_y.is_some();
        form_row(ui, "固定坐标", |ui| {
            if toggle_switch(ui, &mut use_fixed).clicked() {
                if use_fixed {
                    p.repeat.fixed_x = Some(960);
                    p.repeat.fixed_y = Some(540);
                } else {
                    p.repeat.fixed_x = None;
                    p.repeat.fixed_y = None;
                    drafts.coord_pick_deadline = None;
                }
                res.profile_changed = true;
            }

            if use_fixed {
                ui.add_space(4.0);
                let mut fx = p.repeat.fixed_x.unwrap_or(960);
                let mut fy = p.repeat.fixed_y.unwrap_or(540);
                if ui.add(egui::DragValue::new(&mut fx).prefix("X:")).changed() {
                    p.repeat.fixed_x = Some(fx);
                    res.profile_changed = true;
                }
                if ui.add(egui::DragValue::new(&mut fy).prefix("Y:")).changed() {
                    p.repeat.fixed_y = Some(fy);
                    res.profile_changed = true;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(deadline) = drafts.coord_pick_deadline {
                    let remain = deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs_f32();
                    let cur_pos = get_cursor_screen_pos()
                        .map(|(x, y)| format!("({},{})", x, y))
                        .unwrap_or_default();
                    let label = format!("{:.1}s {}", remain, cur_pos);
                    if capture_button_labeled(ui, true, &label, &label)
                        .on_hover_text("把鼠标停在目标点击位置即可，点击取消")
                        .clicked()
                    {
                        drafts.coord_pick_deadline = None;
                    }
                } else if subtle_action_button(ui, Icon::Crosshair, "3秒拾取", false)
                    .on_hover_text("点击后 3 秒内将鼠标移到目标点，倒计时结束自动锁定坐标")
                    .clicked()
                {
                    drafts.coord_pick_deadline = Some(Instant::now() + Duration::from_secs(3));
                }
            });
        });
    });
}

fn render_macro_tab(
    ui: &mut Ui,
    cfg: &mut AppConfig,
    active_idx: usize,
    drafts: &mut StudioDrafts,
    hud_hwnd: isize,
    res: &mut StudioResult,
) {
    let Some(p) = cfg.profiles.get_mut(active_idx) else {
        return;
    };

    section_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("动作序列（{} 步）", p.macro_steps.len()))
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !p.macro_steps.is_empty()
                    && subtle_action_button(ui, Icon::Trash, "清空", true).clicked()
                {
                    p.macro_steps.clear();
                    res.profile_changed = true;
                }
                if capture_button_labeled(ui, drafts.macro_recording, "连续录制", "停止录制 (Esc)")
                    .on_hover_text("按下后依次敲击键盘、按 XInput 手柄键或在窗外点击鼠标，自动记录动作与间隔，按 Esc 结束")
                    .clicked()
                {
                    drafts.toggle_macro_record(ui.ctx(), hud_hwnd);
                }
            });
        });
        ui.add_space(6.0);

        if p.macro_steps.is_empty() {
            empty_hint(
                ui,
                if drafts.macro_recording {
                    "正在录制… 请按下键盘/手柄键或在窗外点击鼠标"
                } else {
                    "暂无动作步骤"
                },
                "点击右上角「连续录制」一口气录完动作与间隔，或在下方手动添加单步",
            );
        } else {
            let len = p.macro_steps.len();
            let mut remove_idx = None;
            let mut move_up = None;
            let mut move_down = None;

            for (i, step) in p.macro_steps.iter_mut().enumerate() {
                let action_text = friendly_action_label(&step.action);
                egui::Frame::none()
                    .fill(BG_WELL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("#{}", i + 1))
                                    .font(FontId::monospace(11.0))
                                    .color(ACCENT_BRIGHT),
                            );
                            ui.label(
                                egui::RichText::new(action_text)
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Trash, 20.0, false, true, "删除此步")
                                    .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                                // 始终为 ↓ 和 ↑ 保留固定 20px 槽位，让所有行的延迟输入框严格垂直对齐
                                if i + 1 < len {
                                    if icon_button(ui, Icon::ChevronDown, 20.0, false, false, "下移")
                                        .clicked()
                                    {
                                        move_down = Some(i);
                                    }
                                } else {
                                    ui.allocate_exact_size(egui::Vec2::splat(20.0), egui::Sense::hover());
                                }
                                if i > 0 {
                                    if icon_button(ui, Icon::ChevronUp, 20.0, false, false, "上移")
                                        .clicked()
                                    {
                                        move_up = Some(i);
                                    }
                                } else {
                                    ui.allocate_exact_size(egui::Vec2::splat(20.0), egui::Sense::hover());
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut step.delay_ms)
                                            .range(20..=5000)
                                            .suffix(" ms"),
                                    )
                                    .on_hover_text("此步执行后的等待延迟（拖动或点击输入）")
                                    .changed()
                                {
                                    res.profile_changed = true;
                                }
                            });
                        });
                    });
            }

            if let Some(i) = remove_idx {
                p.macro_steps.remove(i);
                res.profile_changed = true;
            } else if let Some(i) = move_up {
                p.macro_steps.swap(i - 1, i);
                res.profile_changed = true;
            } else if let Some(i) = move_down {
                p.macro_steps.swap(i, i + 1);
                res.profile_changed = true;
            }
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let cap_active = drafts.capturing == Some(CaptureTarget::NewMacroAction);
            let act_label = if drafts.new_macro_action.is_empty() {
                "单步录键".to_string()
            } else {
                friendly_action_label(&drafts.new_macro_action)
            };
            if capture_button(ui, cap_active, &act_label)
                .on_hover_text("按下键盘键、XInput 手柄键（含 LT/RT）或在窗外点击鼠标，按 Esc 或再点取消")
                .clicked()
            {
                drafts.toggle_capture(ui.ctx(), CaptureTarget::NewMacroAction, hud_hwnd);
            }
            ui.add(
                egui::DragValue::new(&mut drafts.new_macro_delay)
                    .range(20..=5000)
                    .suffix(" ms"),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if subtle_action_button(ui, Icon::Plus, "添加单步", false).clicked()
                    && !drafts.new_macro_action.trim().is_empty()
                {
                    p.macro_steps.push(MacroStep {
                        action: drafts.new_macro_action.trim().to_string(),
                        delay_ms: drafts.new_macro_delay,
                        fixed_x: None,
                        fixed_y: None,
                    });
                    res.profile_changed = true;
                }
            });
        });
    });
}

fn render_remap_hold_tab(
    ui: &mut Ui,
    cfg: &mut AppConfig,
    active_idx: usize,
    drafts: &mut StudioDrafts,
    hud_hwnd: isize,
    res: &mut StudioResult,
) {
    let Some(p) = cfg.profiles.get_mut(active_idx) else {
        return;
    };

    section_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("临时键位转译")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} 项", p.remaps.len()))
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
        });
        ui.add_space(5.0);

        if p.remaps.is_empty() {
            empty_hint(ui, "暂无转译规则", "录制原键与目标动作后点击添加");
        } else {
            let mut remove_idx = None;
            for (i, r) in p.remaps.iter().enumerate() {
                egui::Frame::none()
                    .fill(BG_WELL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(friendly_action_label(&r.from))
                                    .font(FontId::monospace(11.5))
                                    .color(ACCENT_BRIGHT),
                            );
                            ui.label(egui::RichText::new("→").size(12.0).color(TEXT_MUTED));
                            ui.label(
                                egui::RichText::new(friendly_action_label(&r.to))
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Trash, 20.0, false, true, "删除规则")
                                    .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                            });
                        });
                    });
            }
            if let Some(i) = remove_idx {
                p.remaps.remove(i);
                res.profile_changed = true;
            }
        }

        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let cap_from = drafts.capturing == Some(CaptureTarget::NewRemapFrom);
                let cap_to = drafts.capturing == Some(CaptureTarget::NewRemapTo);
                let from_lbl = if drafts.new_remap_from.is_empty() {
                    "录制原键".to_string()
                } else {
                    friendly_action_label(&drafts.new_remap_from)
                };
                let to_lbl = if drafts.new_remap_to.is_empty() {
                    "录制目标".to_string()
                } else {
                    friendly_action_label(&drafts.new_remap_to)
                };
                if capture_button(ui, cap_from, &from_lbl)
                    .on_hover_text("点击后按下键盘键、鼠标侧键或 XInput 手柄键（含 LT/RT）")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::NewRemapFrom, hud_hwnd);
                }
                ui.label(egui::RichText::new("→").color(TEXT_MUTED));
                if capture_button(ui, cap_to, &to_lbl)
                    .on_hover_text("按下目标键盘键、XInput 手柄键（含 LT/RT）或在窗外点击鼠标，按 Esc 或再点取消")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::NewRemapTo, hud_hwnd);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if subtle_action_button(ui, Icon::Plus, "添加", false).clicked()
                        && !drafts.new_remap_from.trim().is_empty()
                        && !drafts.new_remap_to.trim().is_empty()
                    {
                        p.remaps.push(RemapRule {
                            from: drafts.new_remap_from.trim().to_string(),
                            to: drafts.new_remap_to.trim().to_string(),
                            fixed_x: None,
                            fixed_y: None,
                        });
                        res.profile_changed = true;
                    }
                });
            },
        );
    });

    ui.add_space(7.0);

    section_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("长按锁定")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} 项", p.toggle_holds.len()))
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
        });
        ui.add_space(5.0);

        if p.toggle_holds.is_empty() {
            empty_hint(ui, "暂无长按锁定", "按一下开关键即持续按住目标键，再按一下或按 Esc 松开");
        } else {
            let mut remove_idx = None;
            for (i, h) in p.toggle_holds.iter().enumerate() {
                egui::Frame::none()
                    .fill(BG_WELL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if h.trigger.eq_ignore_ascii_case(&h.target) {
                                ui.label(egui::RichText::new("按").size(11.5).color(TEXT_MUTED));
                                ui.label(
                                    egui::RichText::new(friendly_action_label(&h.trigger))
                                        .font(FontId::monospace(11.5))
                                        .color(AMBER_BRIGHT),
                                );
                                ui.label(
                                    egui::RichText::new("切换持续按住")
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                );
                            } else {
                                ui.label(egui::RichText::new("按").size(11.5).color(TEXT_MUTED));
                                ui.label(
                                    egui::RichText::new(friendly_action_label(&h.trigger))
                                        .font(FontId::monospace(11.5))
                                        .color(AMBER_BRIGHT),
                                );
                                ui.label(
                                    egui::RichText::new("→ 持续按住")
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.label(
                                    egui::RichText::new(friendly_action_label(&h.target))
                                        .font(FontId::monospace(11.5))
                                        .color(TEXT_PRIMARY),
                                );
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Trash, 20.0, false, true, "删除规则")
                                    .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                            });
                        });
                    });
            }
            if let Some(i) = remove_idx {
                p.toggle_holds.remove(i);
                res.profile_changed = true;
            }
        }

        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::Vec2::new(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let cap_trig = drafts.capturing == Some(CaptureTarget::NewHoldTrigger);
                let cap_tgt = drafts.capturing == Some(CaptureTarget::NewHoldTarget);
                let trig_lbl = if drafts.new_hold_trigger.is_empty() {
                    "选开关键".to_string()
                } else {
                    friendly_action_label(&drafts.new_hold_trigger)
                };
                let tgt_lbl = if drafts.new_hold_target.is_empty() {
                    "长按目标键".to_string()
                } else {
                    friendly_action_label(&drafts.new_hold_target)
                };
                ui.label(egui::RichText::new("按").size(11.5).color(TEXT_MUTED));
                if capture_button(ui, cap_trig, &trig_lbl)
                    .on_hover_text("录完开关键会自动同步为目标键；如需用不同键，再点右侧修改目标键")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::NewHoldTrigger, hud_hwnd);
                }
                ui.label(egui::RichText::new("长按").size(11.5).color(TEXT_MUTED));
                if capture_button(ui, cap_tgt, &tgt_lbl)
                    .on_hover_text("系统帮你持续按住不放的目标键")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::NewHoldTarget, hud_hwnd);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if subtle_action_button(ui, Icon::Plus, "添加", false).clicked()
                        && !drafts.new_hold_trigger.trim().is_empty()
                        && !drafts.new_hold_target.trim().is_empty()
                    {
                        p.toggle_holds.push(ToggleHoldRule {
                            trigger: drafts.new_hold_trigger.trim().to_string(),
                            target: drafts.new_hold_target.trim().to_string(),
                            cancel_keys: vec!["Esc".to_string(), "Tab".to_string()],
                        });
                        res.profile_changed = true;
                    }
                });
            },
        );
    });
}

type BoolSettingRow = (&'static str, &'static str, fn(&mut AppConfig) -> &mut bool);

fn render_general_tab(
    ui: &mut Ui,
    cfg: &mut AppConfig,
    drafts: &mut StudioDrafts,
    hotkey_registered: bool,
    hud_hwnd: isize,
    res: &mut StudioResult,
) {
    section_card(ui, |ui| {
        ui.label(
            egui::RichText::new("行为与安全网")
                .size(12.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(6.0);

        let rows: [BoolSettingRow; 4] = [
            (
                "窗口置顶（不抢焦点）",
                "开启后悬浮在最前且点击不抢焦点；关闭为普通窗口",
                |c| &mut c.general.always_on_top,
            ),
            (
                "悬停面板自动暂停",
                "鼠标移入悬浮窗时暂停注入，移出自动恢复",
                |c| &mut c.general.pause_on_hover_hud,
            ),
            (
                "双击 Esc 紧急全停",
                "400ms 内连按两次 Esc 立即中止所有自动化",
                |c| &mut c.general.double_esc_panic,
            ),
            (
                "切窗自动释放长按",
                "切换前台窗口时松开所有已锁定按键防卡键",
                |c| &mut c.general.release_on_window_change,
            ),
        ];

        for (i, (title, desc, accessor)) in rows.into_iter().enumerate() {
            if i > 0 {
                ui.add_space(5.0);
            }
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(title).size(12.0).color(TEXT_PRIMARY));
                    ui.label(egui::RichText::new(desc).size(10.5).color(TEXT_MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let val = accessor(cfg);
                    if toggle_switch(ui, val).clicked() {
                        res.general_changed = true;
                    }
                });
            });
        }
    });

    ui.add_space(7.0);

    section_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("全局启停热键")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (st_txt, st_col) = if hotkey_registered {
                    ("已生效", LIVE_BRIGHT)
                } else {
                    ("热键冲突", AMBER_BRIGHT)
                };
                ui.label(egui::RichText::new(st_txt).size(11.0).color(st_col));
            });
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let hk_text = format!("Ctrl + Shift + {}", cfg.general.toggle_hotkey);
            let font = FontId::monospace(11.5);
            let galley = ui.painter().layout_no_wrap(hk_text, font, TEXT_PRIMARY);
            let (hk_rect, _) = ui.allocate_exact_size(
                egui::Vec2::new(galley.size().x + 16.0, 24.0),
                egui::Sense::hover(),
            );
            ui.painter()
                .rect_filled(hk_rect, Rounding::same(6.0), BG_WELL);
            ui.painter().rect_stroke(
                hk_rect,
                Rounding::same(6.0),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );
            ui.painter().galley(
                egui::Pos2::new(
                    hk_rect.center().x - galley.size().x * 0.5,
                    hk_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                TEXT_PRIMARY,
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cap_hk = drafts.capturing == Some(CaptureTarget::GlobalHotkey);
                if capture_button(ui, cap_hk, "录制热键")
                    .on_hover_text("按下单个按键替换 Ctrl+Shift+<Key>")
                    .clicked()
                {
                    drafts.toggle_capture(ui.ctx(), CaptureTarget::GlobalHotkey, hud_hwnd);
                }
            });
        });
    });

    ui.add_space(7.0);

    section_card(ui, |ui| {
        ui.horizontal(|ui| {
            let elevated = is_elevated();
            ui.label(
                egui::RichText::new(if elevated {
                    "当前权限：管理员（可注入高权限游戏窗口）"
                } else {
                    "当前权限：标准用户"
                })
                .size(11.5)
                .color(if elevated { LIVE_BRIGHT } else { TEXT_SECONDARY }),
            );
            if !elevated {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if subtle_action_button(ui, Icon::Shield, "提权重启", false).clicked() {
                        res.relaunch_admin = true;
                    }
                });
            }
        });
    });
}
