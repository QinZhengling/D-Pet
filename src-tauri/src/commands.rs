//! 前端可调用的 Tauri command。
use crate::character::{self, CharacterPack, CharacterSummary};
use crate::config::{self, AppConfig};
use crate::mood::Snapshot;
use crate::poller;
use crate::quote::{self, Quote};
use crate::state::AppState;
use crate::windows;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// 取最近一次快照。前端启动时先调它，避免等到第一次轮询才有画面。
#[tauri::command]
pub fn get_snapshot(state: State<'_, Arc<AppState>>) -> Option<Snapshot> {
    state.snapshot()
}

/// 手动立即刷新一次（面板上的刷新按钮 / 托盘菜单）。
#[tauri::command]
pub async fn refresh_now(app: AppHandle) -> Snapshot {
    poller::tick(&app).await
}

/// 文档 8.1 中约定的原始接口：直接按代码列表抓行情，不走情绪状态机。
/// 保留它便于调试和被外部脚本复用。
#[tauri::command]
pub async fn fetch_quotes(
    codes: Vec<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<Quote>, String> {
    let allow_fallback = state.config_snapshot().enable_sina_fallback;
    let outcome = quote::fetch_all(&codes, allow_fallback).await;
    if outcome.quotes.is_empty() {
        Err(outcome.error.unwrap_or_else(|| "无数据".into()))
    } else {
        Ok(outcome.quotes)
    }
}

#[tauri::command]
pub fn get_config(state: State<'_, Arc<AppState>>) -> AppConfig {
    state.config_snapshot()
}

/// 重新读取 watchlist.json 并立刻触发一次抓取。
#[tauri::command]
pub fn reload_config(state: State<'_, Arc<AppState>>) -> AppConfig {
    state.reload_config()
}

/// 用系统默认程序打开 watchlist.json，方便直接改配置。
#[tauri::command]
pub fn open_config_file(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let path = state.config_path.clone();
    open_path(&path)
}

pub fn open_path(path: &std::path::Path) -> Result<(), String> {
    let path = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", "", &path])
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(&path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(&path).spawn();

    result.map(|_| ()).map_err(|e| format!("打开失败: {e}"))
}

/// 鼠标穿透开关。开启后宠物不再接收点击，可以点到它背后的窗口。
///
/// 注意：一旦开启，webview 收不到任何鼠标事件，所以**不能**靠 mouseleave 之类的
/// 前端事件把它关回来 —— 关闭入口固定在托盘菜单。
#[tauri::command]
pub fn set_click_through(app: AppHandle, enabled: bool) -> Result<(), String> {
    windows::set_click_through(&app, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn is_click_through(state: State<'_, Arc<AppState>>) -> bool {
    state.click_through.load(Ordering::Relaxed)
}

/// 点击宠物：切换持仓面板窗口的显隐，并把它摆到宠物旁边。
#[tauri::command]
pub fn toggle_panel(app: AppHandle) -> Result<(), String> {
    windows::toggle_panel(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn hide_panel(app: AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(windows::PANEL_LABEL) {
        w.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

// ---------- 角色包 ----------

/// 列出所有能用的角色包（内置角色永远在第一个）。
#[tauri::command]
pub fn list_characters() -> Vec<CharacterSummary> {
    character::list()
}

/// 取当前生效的角色包。
#[tauri::command]
pub fn get_character(state: State<'_, Arc<AppState>>) -> CharacterPack {
    character::load(&state.config_snapshot().character)
}

/// 读取某个动作的图片，返回 data URL。前端自己缓存，不要每帧调。
#[tauri::command]
pub fn get_character_asset(id: String, state: String) -> Result<String, String> {
    character::load_state_asset(&id, &state)
}

/// 切换角色：写回配置、按角色尺寸调整窗口、广播给前端。
#[tauri::command]
pub fn set_character(
    app: AppHandle,
    id: String,
    state: State<'_, Arc<AppState>>,
) -> Result<CharacterPack, String> {
    let pack = character::load(&id);
    // load() 找不到会回落到内置角色，这里以实际生效的 id 为准写回配置
    let effective = pack.manifest.id.clone();

    {
        let mut cfg = state.config.lock().expect("config lock");
        cfg.character = effective.clone();
        config::save(&state.config_path, &cfg)?;
    }

    windows::resize_pet(&app, pack.manifest.size).map_err(|e| e.to_string())?;
    windows::emit_character(&app, &pack).map_err(|e| e.to_string())?;
    Ok(pack)
}

/// 角色包搜索目录，配合前端「把角色放哪」的提示。
#[tauri::command]
pub fn character_dirs() -> Vec<String> {
    character::search_dirs()
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

/// 打开角色包目录，方便用户丢素材进去（不存在就先建出来）。
#[tauri::command]
pub fn open_characters_dir() -> Result<(), String> {
    let dir = character::search_dirs()
        .into_iter()
        .find(|d| d.exists())
        .or_else(|| {
            let candidate = character::search_dirs().into_iter().next()?;
            std::fs::create_dir_all(&candidate).ok()?;
            Some(candidate)
        })
        .ok_or("找不到可用的角色包目录")?;
    open_path(&dir)
}

// ---------- 语音播报 ----------

/// 写回配置并广播给前端。托盘和面板都用它，保证两边状态一致。
pub fn apply_speech_alerts(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let state = app.state::<Arc<AppState>>();
    {
        let mut cfg = state.config.lock().expect("config lock");
        cfg.speech_alerts = enabled;
        config::save(&state.config_path, &cfg)?;
    }
    use tauri::Emitter;
    app.emit("pet://speech", enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_speech_alerts(app: AppHandle, enabled: bool) -> Result<(), String> {
    apply_speech_alerts(&app, enabled)?;
    crate::tray::refresh_menu(&app);
    Ok(())
}
