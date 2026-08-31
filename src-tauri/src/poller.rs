//! 后台轮询服务：按交易时段自适应频率抓行情，结果以事件推给前端。
use crate::mood::{build_snapshot, Snapshot};
use crate::quote;
use crate::state::AppState;
use crate::trading_hours::{current_session, Session};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// 前端监听的事件名
pub const SNAPSHOT_EVENT: &str = "quotes://snapshot";

/// 抓一次并落盘到 state，同时推给前端。
pub async fn tick(app: &AppHandle) -> Snapshot {
    let state = app.state::<Arc<AppState>>().inner().clone();
    let cfg = state.config_snapshot();
    let session = current_session(&cfg.holidays);

    let outcome = quote::fetch_all(&cfg.codes(), cfg.enable_sina_fallback).await;

    // 本次抓取失败时沿用上一次的行情，宠物不至于突然「数据异常」
    let snapshot = if outcome.quotes.is_empty() {
        match state.snapshot() {
            Some(prev) => {
                let mut snap = build_snapshot(
                    &cfg,
                    &[],
                    session,
                    outcome.source,
                    true,
                    outcome.error.clone(),
                );
                // 保留上一次的持仓数据，只把状态标记为异常
                snap.positions = prev.positions;
                snap.driver_pct = prev.driver_pct;
                snap.driver_code = prev.driver_code;
                snap.driver_name = prev.driver_name;
                snap.total_pnl_amt = prev.total_pnl_amt;
                snap.total_pnl_pct = prev.total_pnl_pct;
                snap
            }
            None => build_snapshot(&cfg, &[], session, outcome.source, true, outcome.error.clone()),
        }
    } else {
        build_snapshot(
            &cfg,
            &outcome.quotes,
            session,
            outcome.source,
            outcome.degraded,
            outcome.error.clone(),
        )
    };

    state.store_snapshot(snapshot.clone());
    if let Err(e) = app.emit(SNAPSHOT_EVENT, &snapshot) {
        log::warn!("推送快照失败: {e}");
    }
    snapshot
}

/// 启动常驻轮询循环。
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<Arc<AppState>>().inner().clone();
        // 启动时先抓一次，无论是否在交易时段，让宠物立刻有数据
        tick(&app).await;

        loop {
            let cfg = state.config_snapshot();
            let session = current_session(&cfg.holidays);
            let wait = match session {
                Session::Open | Session::PreOpen => cfg.effective_poll_interval(),
                // 午休时行情不动，降频但不停，收盘价/委托盘仍会小幅变化
                Session::LunchBreak => cfg.effective_idle_interval(),
                _ => cfg.effective_idle_interval(),
            };

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
                _ = state.wake.notified() => {
                    log::debug!("收到立即刷新信号");
                }
            }

            let cfg = state.config_snapshot();
            let session = current_session(&cfg.holidays);
            // 休市时段默认不打扰上游；但仍要推一次快照，让前端把宠物切到睡觉
            if session.is_live() || session == Session::LunchBreak || cfg.poll_when_closed {
                tick(&app).await;
            } else {
                push_idle_snapshot(&app, session);
            }
        }
    });
}

/// 休市时不发请求，只把上一次的数据配上「休市」状态推给前端。
fn push_idle_snapshot(app: &AppHandle, session: Session) {
    let state = app.state::<Arc<AppState>>().inner().clone();
    let cfg = state.config_snapshot();
    let Some(mut prev) = state.snapshot() else {
        return;
    };
    let fresh = build_snapshot(&cfg, &[], session, prev.source, false, None);
    prev.mood = fresh.mood;
    prev.mood_label = fresh.mood_label;
    prev.effects = vec![];
    prev.session = session;
    prev.session_label = fresh.session_label;
    prev.updated_at = fresh.updated_at;
    prev.updated_at_label = fresh.updated_at_label;
    state.store_snapshot(prev.clone());
    let _ = app.emit(SNAPSHOT_EVENT, &prev);
}
