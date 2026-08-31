//! 窗口相关的动作：宠物显隐、鼠标穿透、持仓面板的定位与显隐。
//!
//! 面板做成独立窗口而不是宠物窗口里的一块区域，是因为透明窗口里「没画东西」的
//! 区域在 Windows 上依然会吃掉鼠标点击。窗口贴着宠物本体大小，透明死区最小。

use crate::state::AppState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use crate::character::CharacterPack;
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition};

pub const PET_LABEL: &str = "pet";
pub const PANEL_LABEL: &str = "panel";

/// 面板与宠物之间的间距（物理像素）
const GAP: i32 = 8;

/// 涨跌幅标签占的高度：窗口要比宠物本体高这么多
const BADGE_HEIGHT: u32 = 30;

/// 按角色包声明的尺寸调整宠物窗口。窗口贴着宠物本体，透明死区最小。
pub fn resize_pet(app: &AppHandle, size: (u32, u32)) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(PET_LABEL) {
        w.set_size(LogicalSize::new(size.0, size.1 + BADGE_HEIGHT))?;
    }
    Ok(())
}

/// 角色换了，通知两个窗口重新渲染。
pub fn emit_character(app: &AppHandle, pack: &CharacterPack) -> tauri::Result<()> {
    use tauri::Emitter;
    app.emit("pet://character", pack)
}

pub fn set_click_through(app: &AppHandle, enabled: bool) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(PET_LABEL) {
        w.set_ignore_cursor_events(enabled)?;
    }
    // 穿透时面板没法点，直接收起来
    if enabled {
        if let Some(p) = app.get_webview_window(PANEL_LABEL) {
            let _ = p.hide();
        }
    }
    let state = app.state::<Arc<AppState>>();
    state.click_through.store(enabled, Ordering::Relaxed);
    let _ = app.emit_click_through(enabled);
    Ok(())
}

/// 让前端把「穿透中」的视觉提示同步过去。
trait EmitClickThrough {
    fn emit_click_through(&self, enabled: bool) -> tauri::Result<()>;
}

impl EmitClickThrough for AppHandle {
    fn emit_click_through(&self, enabled: bool) -> tauri::Result<()> {
        use tauri::Emitter;
        self.emit("pet://click-through", enabled)
    }
}

pub fn toggle_click_through(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<Arc<AppState>>();
    let next = !state.click_through.load(Ordering::Relaxed);
    set_click_through(app, next)
}

pub fn toggle_pet_visibility(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(PET_LABEL) {
        if w.is_visible().unwrap_or(false) {
            w.hide()?;
            if let Some(p) = app.get_webview_window(PANEL_LABEL) {
                let _ = p.hide();
            }
        } else {
            w.show()?;
            w.set_focus()?;
        }
    }
    Ok(())
}

pub fn toggle_panel(app: &AppHandle) -> tauri::Result<()> {
    let Some(panel) = app.get_webview_window(PANEL_LABEL) else {
        return Ok(());
    };
    if panel.is_visible().unwrap_or(false) {
        panel.hide()?;
        return Ok(());
    }
    position_panel(app)?;
    panel.show()?;
    panel.set_focus()?;
    Ok(())
}

/// 把面板摆在宠物上方；上方放不下就放到下方，左右都做屏幕边界收敛。
pub fn position_panel(app: &AppHandle) -> tauri::Result<()> {
    let (Some(pet), Some(panel)) = (
        app.get_webview_window(PET_LABEL),
        app.get_webview_window(PANEL_LABEL),
    ) else {
        return Ok(());
    };

    let pet_pos = pet.outer_position()?;
    let pet_size = pet.outer_size()?;
    let panel_size = panel.outer_size()?;

    let mut x = pet_pos.x + pet_size.width as i32 / 2 - panel_size.width as i32 / 2;
    let mut y = pet_pos.y - panel_size.height as i32 - GAP;

    if let Some(monitor) = pet.current_monitor()? {
        let m_pos = monitor.position();
        let m_size = monitor.size();
        let min_x = m_pos.x;
        let max_x = m_pos.x + m_size.width as i32 - panel_size.width as i32;
        let min_y = m_pos.y;
        let max_y = m_pos.y + m_size.height as i32 - panel_size.height as i32;

        if y < min_y {
            // 上方放不下，改放宠物下方
            y = pet_pos.y + pet_size.height as i32 + GAP;
        }
        x = x.clamp(min_x, max_x.max(min_x));
        y = y.clamp(min_y, max_y.max(min_y));
    }

    panel.set_position(PhysicalPosition::new(x, y))?;
    Ok(())
}
