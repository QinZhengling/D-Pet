// Windows 下 release 构建不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod character;
mod commands;
mod config;
mod mood;
mod poller;
mod quote;
mod state;
mod trading_hours;
mod tray;
mod windows;

use state::AppState;
use std::sync::Arc;
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Debug
                } else {
                    log::LevelFilter::Info
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(Arc::new(AppState::new()))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::refresh_now,
            commands::fetch_quotes,
            commands::get_config,
            commands::reload_config,
            commands::open_config_file,
            commands::set_click_through,
            commands::is_click_through,
            commands::toggle_panel,
            commands::hide_panel,
            commands::quit_app,
            commands::list_characters,
            commands::get_character,
            commands::get_character_asset,
            commands::set_character,
            commands::character_dirs,
            commands::open_characters_dir,
            commands::set_speech_alerts,
        ])
        .setup(|app| {
            tray::setup(app)?;

            // 按配置里的角色调整窗口尺寸（不同角色素材大小不同）
            {
                let state = app.state::<Arc<AppState>>();
                let pack = character::load(&state.config_snapshot().character);
                let _ = windows::resize_pet(app.handle(), pack.manifest.size);
            }

            // 面板窗口默认隐藏，第一次点击宠物时再定位显示
            if let Some(panel) = app.get_webview_window(windows::PANEL_LABEL) {
                let _ = panel.hide();
            }

            poller::spawn(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // 注意：这里刻意不做「面板失焦自动收起」。点宠物会让宠物窗口获得焦点、
            // 面板随之失焦隐藏，紧接着 toggle_panel 又把它打开 —— 面板就永远关不掉了。
            // 收起入口：面板上的 ×、Esc、再点一次宠物、托盘菜单。

            // 关掉宠物窗口等于退出；关面板只是收起
            WindowEvent::CloseRequested { api, .. } => {
                if window.label() == windows::PANEL_LABEL {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            // 宠物被拖走后，面板跟着重新定位
            WindowEvent::Moved(_) if window.label() == windows::PET_LABEL => {
                let _ = windows::position_panel(window.app_handle());
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
