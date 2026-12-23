#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod engine;
mod gamepad;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win32;

#[cfg(windows)]
fn main() {
    use crossbeam_channel::unbounded;
    use std::sync::{Arc, RwLock};

    win32::window::enable_dpi_awareness();

    // 单实例锁：若已有实例在运行，唤醒已有面板并退出
    let _instance_guard = match win32::window::acquire_single_instance() {
        Some(guard) => guard,
        None => return,
    };

    let cfg = config::load_config();
    let shared_profile = Arc::new(RwLock::new(cfg.profiles.first().cloned()));

    let (engine_tx, engine_rx) = unbounded();
    let (ui_tx, ui_rx) = unbounded();

    // 启动核心自动化调度引擎
    let engine_handle = engine::spawn_engine(
        engine_rx,
        ui_tx.clone(),
        shared_profile.clone(),
        cfg.general.clone(),
    );

    // 启动低级键鼠钩子（负责 Remap、Toggle Hold、Hold-to-Turbo、双击 Esc 急停、前台窗口切换监听）
    let hook_handle = win32::hooks::spawn_hook_thread(
        engine_tx.clone(),
        shared_profile.clone(),
        cfg.general.double_esc_panic,
    );

    // 运行不抢焦点悬浮 HUD 主循环（同时监听前台进程变化自动切预设）
    ui::hud::run_hud(cfg, shared_profile, engine_tx.clone(), ui_rx);

    // 优雅收尾：确保引擎释放所有长按锁定键并归还高精度定时器，钩子线程安全卸载
    let _ = engine_tx.send(engine::EngineCommand::Shutdown);
    win32::hooks::shutdown_hook_thread();
    let _ = engine_handle.join();
    let _ = hook_handle.join();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("input-patcher 仅支持在 Windows 上运行（当前用于跨平台逻辑校验与单元测试）。");
}
