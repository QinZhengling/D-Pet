//! 情绪状态机：行情 -> 宠物情绪档位 + 一次性叠加特效。
//!
//! 阈值全部来自 watchlist.json 的 `emotion_thresholds`，改配置即可调档，
//! 前端只负责把 `mood` 映射成动画，不重复实现一套判定逻辑。

use crate::config::{AppConfig, DriveMode, EmotionThresholds, WatchItem};
use crate::quote::{Quote, Source};
use crate::trading_hours::Session;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    /// 狂喜：跳舞 + 烟花
    Ecstatic,
    /// 开心：蹦跳
    Happy,
    /// 微笑：轻微摆动
    Smile,
    /// 平静：发呆
    Calm,
    /// 不安：张望
    Worried,
    /// 沮丧：抱头
    Sad,
    /// 崩溃：躺平
    Crash,
    /// 休市：睡觉
    Sleeping,
    /// 数据异常：保留上一次数据，显示问号
    NoData,
}

impl Mood {
    pub fn from_pct(pct: f64, t: &EmotionThresholds) -> Mood {
        if pct >= t.ecstatic {
            Mood::Ecstatic
        } else if pct >= t.happy {
            Mood::Happy
        } else if pct >= t.smile {
            Mood::Smile
        } else if pct > t.worried {
            Mood::Calm
        } else if pct > t.sad {
            Mood::Worried
        } else if pct > t.crash {
            Mood::Sad
        } else {
            Mood::Crash
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mood::Ecstatic => "狂喜",
            Mood::Happy => "开心",
            Mood::Smile => "微笑",
            Mood::Calm => "平静",
            Mood::Worried => "不安",
            Mood::Sad => "沮丧",
            Mood::Crash => "崩溃",
            Mood::Sleeping => "休息中",
            Mood::NoData => "数据异常",
        }
    }
}

/// 叠加在基础情绪之上的一次性提示动画，不改变情绪档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// 涨速过快（急拉）
    Surge,
    /// 涨速为负且过快（跳水）
    Plunge,
    /// 接近涨停
    LimitUp,
    /// 接近跌停
    LimitDown,
}

/// 一只标的在前端面板里要展示的全部信息（行情 + 持仓盈亏）。
#[derive(Debug, Clone, Serialize)]
pub struct Position {
    pub code: String,
    pub name: String,
    pub price: f64,
    pub change_pct: f64,
    pub change_amt: f64,
    pub amount: f64,
    pub suspended: bool,
    pub is_holding: bool,
    pub cost_price: Option<f64>,
    pub shares: Option<f64>,
    /// 相对成本价的浮盈百分比
    pub pnl_pct: Option<f64>,
    /// 浮盈金额（元），需要配置 shares
    pub pnl_amt: Option<f64>,
}

/// 推给前端的完整快照。
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub mood: Mood,
    pub mood_label: String,
    pub effects: Vec<Effect>,
    /// 驱动情绪的涨跌幅
    pub driver_pct: f64,
    /// 驱动情绪的标的（average / holding_pnl 模式下为 None）
    pub driver_code: Option<String>,
    pub driver_name: Option<String>,
    pub positions: Vec<Position>,
    /// 持仓合计浮盈（元），所有持仓都配了 shares 时才有值
    pub total_pnl_amt: Option<f64>,
    /// 持仓按成本加权的浮盈百分比
    pub total_pnl_pct: Option<f64>,
    pub session: Session,
    pub session_label: String,
    pub source: Source,
    pub degraded: bool,
    pub error: Option<String>,
    /// 本地时间戳（毫秒）
    pub updated_at: i64,
    /// 行情本身的时间（北京时间 HH:MM:SS）
    pub updated_at_label: String,
}

fn find_item<'a>(cfg: &'a AppConfig, code: &str) -> Option<&'a WatchItem> {
    cfg.watchlist.iter().find(|w| w.code == code)
}

fn build_positions(cfg: &AppConfig, quotes: &[Quote]) -> Vec<Position> {
    quotes
        .iter()
        .map(|q| {
            let item = find_item(cfg, &q.code);
            let cost_price = item.and_then(|i| i.cost_price).filter(|c| *c > 0.0);
            let shares = item.and_then(|i| i.shares).filter(|s| *s > 0.0);
            let pnl_pct = cost_price.map(|c| (q.price - c) / c * 100.0);
            let pnl_amt = match (cost_price, shares) {
                (Some(c), Some(s)) => Some((q.price - c) * s),
                _ => None,
            };
            Position {
                code: q.code.clone(),
                // 配置里写了名字就用配置的（有时比接口的简称更好认）
                name: item
                    .and_then(|i| i.name.clone())
                    .unwrap_or_else(|| q.name.clone()),
                price: q.price,
                change_pct: q.change_pct,
                change_amt: q.change_amt,
                amount: q.amount,
                suspended: q.suspended,
                is_holding: item.map(|i| i.is_holding).unwrap_or(false),
                cost_price,
                shares,
                pnl_pct,
                pnl_amt,
            }
        })
        .collect()
}

/// 按 drive_mode 选出驱动情绪的涨跌幅。返回 (pct, 驱动标的)。
fn pick_driver<'a>(cfg: &AppConfig, positions: &'a [Position]) -> (f64, Option<&'a Position>) {
    // 停牌的标的不参与情绪判定，否则一只停牌股会把宠物永远钉在「平静」
    let live: Vec<&Position> = positions.iter().filter(|p| !p.suspended).collect();
    if live.is_empty() {
        return (0.0, None);
    }
    let holdings: Vec<&Position> = live.iter().copied().filter(|p| p.is_holding).collect();
    // 配了持仓就只看持仓，没配就看全部关注列表
    let pool: &[&Position] = if holdings.is_empty() { &live } else { &holdings };

    match cfg.drive_mode {
        DriveMode::Worst => {
            let p = pool
                .iter()
                .copied()
                .min_by(|a, b| a.change_pct.total_cmp(&b.change_pct));
            (p.map(|p| p.change_pct).unwrap_or(0.0), p)
        }
        DriveMode::Best => {
            let p = pool
                .iter()
                .copied()
                .max_by(|a, b| a.change_pct.total_cmp(&b.change_pct));
            (p.map(|p| p.change_pct).unwrap_or(0.0), p)
        }
        DriveMode::Average => {
            let sum: f64 = pool.iter().map(|p| p.change_pct).sum();
            (sum / pool.len() as f64, None)
        }
        DriveMode::HoldingPnl => {
            // 按成本市值加权；没配 shares 的按 1 股算，退化成等权平均
            let mut cost_total = 0.0;
            let mut pnl_total = 0.0;
            let mut counted = 0;
            for p in pool {
                if let (Some(c), Some(pnl)) = (p.cost_price, p.pnl_pct) {
                    let w = c * p.shares.unwrap_or(1.0);
                    cost_total += w;
                    pnl_total += pnl * w;
                    counted += 1;
                }
            }
            if counted == 0 || cost_total <= 0.0 {
                // 没有任何成本价可用时退回「看最差的一只」，不至于永远显示平静
                let p = pool
                    .iter()
                    .copied()
                    .min_by(|a, b| a.change_pct.total_cmp(&b.change_pct));
                return (p.map(|p| p.change_pct).unwrap_or(0.0), p);
            }
            (pnl_total / cost_total, None)
        }
    }
}

/// 涨速 / 触板判定，产出叠加特效。
fn detect_effects(quotes: &[Quote], positions: &[Position]) -> Vec<Effect> {
    let mut effects = Vec::new();
    // 涨速（近一分钟涨跌幅）超过 ±0.5% 视为急拉/跳水
    if quotes.iter().any(|q| q.speed.unwrap_or(0.0) >= 0.5) {
        effects.push(Effect::Surge);
    }
    if quotes.iter().any(|q| q.speed.unwrap_or(0.0) <= -0.5) {
        effects.push(Effect::Plunge);
    }
    // 主板 ±10%、创业板/科创板 ±20%，这里统一用 9.8% 作为「接近涨停」的近似
    if positions.iter().any(|p| !p.suspended && p.change_pct >= 9.8) {
        effects.push(Effect::LimitUp);
    }
    if positions.iter().any(|p| !p.suspended && p.change_pct <= -9.8) {
        effects.push(Effect::LimitDown);
    }
    effects
}

pub fn build_snapshot(
    cfg: &AppConfig,
    quotes: &[Quote],
    session: Session,
    source: Source,
    degraded: bool,
    error: Option<String>,
) -> Snapshot {
    let positions = build_positions(cfg, quotes);
    let (driver_pct, driver) = pick_driver(cfg, &positions);
    let effects = detect_effects(quotes, &positions);

    // 收盘/休市睡觉，但午休仍保持上午的表情，避免中午突然睡着
    let mood = if !session.is_live() && !matches!(session, Session::LunchBreak) {
        Mood::Sleeping
    } else if quotes.is_empty() {
        Mood::NoData
    } else {
        Mood::from_pct(driver_pct, &cfg.emotion_thresholds)
    };

    // 持仓合计盈亏：只要有一只持仓没配 shares，金额合计就不可信，只给百分比
    let holdings: Vec<&Position> = positions.iter().filter(|p| p.is_holding).collect();
    let total_pnl_amt = if !holdings.is_empty() && holdings.iter().all(|p| p.pnl_amt.is_some()) {
        Some(holdings.iter().filter_map(|p| p.pnl_amt).sum())
    } else {
        None
    };
    let cost_total: f64 = holdings
        .iter()
        .filter_map(|p| Some(p.cost_price? * p.shares.unwrap_or(1.0)))
        .sum();
    let total_pnl_pct = if cost_total > 0.0 {
        let weighted: f64 = holdings
            .iter()
            .filter_map(|p| Some(p.pnl_pct? * p.cost_price? * p.shares.unwrap_or(1.0)))
            .sum();
        Some(weighted / cost_total)
    } else {
        None
    };

    let now = crate::trading_hours::beijing_now();
    Snapshot {
        mood,
        mood_label: mood.label().to_string(),
        effects,
        driver_pct,
        driver_code: driver.map(|p| p.code.clone()),
        driver_name: driver.map(|p| p.name.clone()),
        positions,
        total_pnl_amt,
        total_pnl_pct,
        session,
        session_label: session.label().to_string(),
        source,
        degraded,
        error,
        updated_at: now.timestamp_millis(),
        updated_at_label: now.format("%H:%M:%S").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WatchItem;

    fn cfg_with(mode: DriveMode, items: Vec<WatchItem>) -> AppConfig {
        AppConfig {
            drive_mode: mode,
            watchlist: items,
            ..AppConfig::default()
        }
    }

    fn quote(code: &str, price: f64, pct: f64) -> Quote {
        Quote {
            code: code.into(),
            name: code.into(),
            price,
            prev_close: price / (1.0 + pct / 100.0),
            open: price,
            high: price,
            low: price,
            change_pct: pct,
            change_amt: 0.0,
            volume: 0.0,
            amount: 0.0,
            speed: None,
            source: Source::Eastmoney,
            suspended: false,
        }
    }

    fn item(code: &str, cost: Option<f64>, shares: Option<f64>, holding: bool) -> WatchItem {
        WatchItem {
            code: code.into(),
            name: None,
            cost_price: cost,
            shares,
            is_holding: holding,
        }
    }

    #[test]
    fn mood_bands_match_doc() {
        let t = EmotionThresholds::default();
        assert_eq!(Mood::from_pct(9.9, &t), Mood::Ecstatic);
        assert_eq!(Mood::from_pct(7.0, &t), Mood::Ecstatic);
        assert_eq!(Mood::from_pct(4.0, &t), Mood::Happy);
        assert_eq!(Mood::from_pct(1.0, &t), Mood::Smile);
        assert_eq!(Mood::from_pct(0.0, &t), Mood::Calm);
        assert_eq!(Mood::from_pct(-0.4, &t), Mood::Calm);
        assert_eq!(Mood::from_pct(-1.0, &t), Mood::Worried);
        assert_eq!(Mood::from_pct(-5.0, &t), Mood::Sad);
        assert_eq!(Mood::from_pct(-9.9, &t), Mood::Crash);
    }

    #[test]
    fn worst_mode_ignores_non_holdings_when_holdings_exist() {
        let cfg = cfg_with(
            DriveMode::Worst,
            vec![
                item("600001", None, None, true),
                item("600002", None, None, false),
            ],
        );
        let quotes = vec![quote("600001", 10.0, 2.0), quote("600002", 10.0, -8.0)];
        let snap = build_snapshot(&cfg, &quotes, Session::Open, Source::Eastmoney, false, None);
        assert_eq!(snap.driver_code.as_deref(), Some("600001"));
        assert_eq!(snap.mood, Mood::Smile);
    }

    #[test]
    fn suspended_stock_does_not_drive_mood() {
        let cfg = cfg_with(
            DriveMode::Worst,
            vec![item("600001", None, None, true), item("600002", None, None, true)],
        );
        let mut suspended = quote("600001", 10.0, 0.0);
        suspended.suspended = true;
        let quotes = vec![suspended, quote("600002", 10.0, 5.0)];
        let snap = build_snapshot(&cfg, &quotes, Session::Open, Source::Eastmoney, false, None);
        assert_eq!(snap.driver_code.as_deref(), Some("600002"));
        assert_eq!(snap.mood, Mood::Happy);
    }

    #[test]
    fn holding_pnl_is_cost_weighted() {
        let cfg = cfg_with(
            DriveMode::HoldingPnl,
            vec![
                item("600001", Some(100.0), Some(100.0), true),
                item("600002", Some(10.0), Some(100.0), true),
            ],
        );
        // 大仓位 +10%，小仓位 -10%，加权后应接近 +8.2%
        let quotes = vec![quote("600001", 110.0, 1.0), quote("600002", 9.0, -1.0)];
        let snap = build_snapshot(&cfg, &quotes, Session::Open, Source::Eastmoney, false, None);
        assert!((snap.driver_pct - 8.18).abs() < 0.05, "got {}", snap.driver_pct);
        assert_eq!(snap.total_pnl_amt, Some(900.0));
    }

    #[test]
    fn closed_session_sleeps_but_lunch_break_does_not() {
        let cfg = cfg_with(DriveMode::Worst, vec![item("600001", None, None, true)]);
        let quotes = vec![quote("600001", 10.0, -5.0)];
        let closed = build_snapshot(&cfg, &quotes, Session::Closed, Source::Eastmoney, false, None);
        assert_eq!(closed.mood, Mood::Sleeping);
        let lunch =
            build_snapshot(&cfg, &quotes, Session::LunchBreak, Source::Eastmoney, false, None);
        assert_eq!(lunch.mood, Mood::Sad);
    }

    #[test]
    fn empty_quotes_report_no_data() {
        let cfg = cfg_with(DriveMode::Worst, vec![]);
        let snap = build_snapshot(&cfg, &[], Session::Open, Source::Eastmoney, true, Some("boom".into()));
        assert_eq!(snap.mood, Mood::NoData);
        assert_eq!(snap.error.as_deref(), Some("boom"));
    }

    #[test]
    fn limit_up_effect_fires_near_limit() {
        let cfg = cfg_with(DriveMode::Best, vec![item("600001", None, None, true)]);
        let quotes = vec![quote("600001", 11.0, 10.0)];
        let snap = build_snapshot(&cfg, &quotes, Session::Open, Source::Eastmoney, false, None);
        assert!(snap.effects.contains(&Effect::LimitUp));
    }
}
