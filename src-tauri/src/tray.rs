//! 系统托盘：显隐 / 面板 / 角色 / 穿透 / 语音 / 重载配置 / 开机自启 / 退出。
//!
//! 菜单每次变更后整体重建：勾选项和角色列表都从当前真实状态生成，
//! 不用手动同步各个菜单项的状态，新加的角色包也能立刻出现在列表里。

use crate::state::AppState;
use crate::{character, commands, poller, windows};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_autostart::ManagerExt;

pub const TRAY_ID: &str = "main";

/// 切换角色的菜单项 id 前缀
const CHAR_PREFIX: &str = "char:";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<Arc<AppState>>();
    let cfg = state.config_snapshot();
    let click_through_on = state.click_through.load(Ordering::Relaxed);

    let show = MenuItem::with_id(app, "toggle_pet", "显示 / 隐藏桌宠", true, None::<&str>)?;
    let panel = MenuItem::with_id(app, "toggle_panel", "持仓面板", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "立即刷新行情", true, None::<&str>)?;

    // 角色子菜单：当前角色打勾，点一下就换
    let packs = character::list();
    let mut char_items: Vec<CheckMenuItem<Wry>> = Vec::with_capacity(packs.len());
    for p in &packs {
        let label = match &p.author {
            Some(a) if !a.is_empty() => format!("{} · {}", p.name, a),
            _ => p.name.clone(),
        };
        char_items.push(CheckMenuItem::with_id(
            app,
            format!("{CHAR_PREFIX}{}", p.id),
            label,
            true,
            p.id == cfg.character,
            None::<&str>,
        )?);
    }
    let open_chars = MenuItem::with_id(app, "open_characters", "打开角色目录…", true, None::<&str>)?;
    let rescan = MenuItem::with_id(app, "rescan_characters", "重新扫描角色", true, None::<&str>)?;

    let mut char_refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = Vec::new();
    for it in &char_items {
        char_refs.push(it);
    }
    let sep = PredefinedMenuItem::separator(app)?;
    char_refs.push(&sep);
    char_refs.push(&open_chars);
    char_refs.push(&rescan);
    let characters = Submenu::with_items(app, "角色", true, &char_refs)?;

    let click_through = CheckMenuItem::with_id(
        app,
        "click_through",
        "鼠标穿透（点击穿过宠物）",
        true,
        click_through_on,
        None::<&str>,
    )?;
    let speech = CheckMenuItem::with_id(
        app,
        "speech",
        "语音播报（涨停 / 跌停 / 急拉）",
        true,
        cfg.speech_alerts,
        None::<&str>,
    )?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "开机自启动",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;

    let reload = MenuItem::with_id(app, "reload_config", "重新加载配置", true, None::<&str>)?;
    let open_cfg = MenuItem::with_id(app, "open_config", "打开 watchlist.json", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    Menu::with_items(
        app,
        &[
            &show,
            &panel,
            &refresh,
            &PredefinedMenuItem::separator(app)?,
            &characters,
            &PredefinedMenuItem::separator(app)?,
            &click_through,
            &speech,
            &autostart,
            &PredefinedMenuItem::separator(app)?,
            &reload,
            &open_cfg,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )
}

/// 状态变了就整体重建菜单，保证勾选项与真实状态一致。
pub fn refresh_menu(app: &AppHandle) {
    match build_menu(app) {
        Ok(menu) => {
            if let Some(tray) = app.tray_by_id(TRAY_ID) {
                if let Err(e) = tray.set_menu(Some(menu)) {
                    log::warn!("更新托盘菜单失败: {e}");
                }
            }
        }
        Err(e) => log::warn!("构建托盘菜单失败: {e}"),
    }
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let handle = app.handle().clone();
    let menu = build_menu(&handle)?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".into()))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("盯盘桌宠")
        .menu(&menu)
        // 左键点托盘图标 = 唤出宠物；菜单只在右键弹出
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = windows::toggle_pet_visibility(tray.app_handle());
            }
        })
        .on_menu_event(move |app, event| {
            let app = app.clone();
            let id = event.id().as_ref().to_string();

            // 切换角色
            if let Some(pack_id) = id.strip_prefix(CHAR_PREFIX) {
                let state = app.state::<Arc<AppState>>();
                let pack = character::load(pack_id);
                {
                    let mut cfg = state.config.lock().expect("config lock");
                    cfg.character = pack.manifest.id.clone();
                    if let Err(e) = crate::config::save(&state.config_path, &cfg) {
                        log::error!("保存角色选择失败: {e}");
                    }
                }
                let _ = windows::resize_pet(&app, pack.manifest.size);
                let _ = windows::emit_character(&app, &pack);
                refresh_menu(&app);
                return;
            }

            match id.as_str() {
                "toggle_pet" => {
                    let _ = windows::toggle_pet_visibility(&app);
                }
                "toggle_panel" => {
                    let _ = windows::toggle_panel(&app);
                }
                "refresh" => {
                    tauri::async_runtime::spawn(async move {
                        poller::tick(&app).await;
                    });
                }
                "click_through" => {
                    let _ = windows::toggle_click_through(&app);
                    refresh_menu(&app);
                }
                "speech" => {
                    let state = app.state::<Arc<AppState>>();
                    let next = !state.config_snapshot().speech_alerts;
                    if let Err(e) = commands::apply_speech_alerts(&app, next) {
                        log::error!("切换语音播报失败: {e}");
                    }
                    refresh_menu(&app);
                }
                "autostart" => {
                    let mgr = app.autolaunch();
                    let enabled = mgr.is_enabled().unwrap_or(false);
                    let result = if enabled { mgr.disable() } else { mgr.enable() };
                    if let Err(e) = result {
                        log::error!("切换开机自启失败: {e}");
                    }
                    refresh_menu(&app);
                }
                "open_characters" => {
                    if let Err(e) = commands::open_characters_dir() {
                        log::error!("{e}");
                    }
                }
                "rescan_characters" => {
                    character::rescan();
                    refresh_menu(&app);
                }
                "reload_config" => {
                    let state = app.state::<Arc<AppState>>();
                    state.reload_config();
                    character::rescan();
                    refresh_menu(&app);
                }
                "open_config" => {
                    let state = app.state::<Arc<AppState>>();
                    let path = state.config_path.clone();
                    if let Err(e) = commands::open_path(&path) {
                        log::error!("{e}");
                    }
                }
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .build(app)?;

    Ok(())
}
