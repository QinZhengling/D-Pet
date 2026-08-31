//! A股交易时段判断（北京时间 UTC+8）。
use chrono::{DateTime, Datelike, FixedOffset, NaiveTime, Timelike, Utc, Weekday};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Session {
    /// 09:15-09:25 集合竞价
    PreOpen,
    /// 09:30-11:30 / 13:00-15:00 连续竞价
    Open,
    /// 11:30-13:00 午休
    LunchBreak,
    /// 交易日的盘前/盘后
    Closed,
    /// 周末或节假日
    Holiday,
}

impl Session {
    pub fn is_live(self) -> bool {
        matches!(self, Session::Open | Session::PreOpen)
    }

    pub fn label(self) -> &'static str {
        match self {
            Session::PreOpen => "集合竞价",
            Session::Open => "交易中",
            Session::LunchBreak => "午休中",
            Session::Closed => "已收盘",
            Session::Holiday => "休市中",
        }
    }
}

pub fn beijing_now() -> DateTime<FixedOffset> {
    let tz = FixedOffset::east_opt(8 * 3600).expect("valid offset");
    Utc::now().with_timezone(&tz)
}

fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).expect("valid time")
}

/// `holidays` 为 "YYYY-MM-DD" 列表（A股节假日无法用规则推算，靠配置补充）。
pub fn session_at(now: DateTime<FixedOffset>, holidays: &[String]) -> Session {
    if matches!(now.weekday(), Weekday::Sat | Weekday::Sun) {
        return Session::Holiday;
    }
    let today = now.format("%Y-%m-%d").to_string();
    if holidays.iter().any(|h| h.trim() == today) {
        return Session::Holiday;
    }

    let t = hm(now.hour(), now.minute());
    if t >= hm(9, 15) && t < hm(9, 25) {
        Session::PreOpen
    } else if t >= hm(9, 30) && t < hm(11, 30) {
        Session::Open
    } else if t >= hm(11, 30) && t < hm(13, 0) {
        Session::LunchBreak
    } else if t >= hm(13, 0) && t < hm(15, 0) {
        Session::Open
    } else {
        Session::Closed
    }
}

pub fn current_session(holidays: &[String]) -> Session {
    session_at(beijing_now(), holidays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn bj(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
    }

    #[test]
    fn weekday_sessions() {
        // 2026-08-31 是周一
        assert_eq!(session_at(bj(2026, 8, 31, 9, 0), &[]), Session::Closed);
        assert_eq!(session_at(bj(2026, 8, 31, 9, 20), &[]), Session::PreOpen);
        assert_eq!(session_at(bj(2026, 8, 31, 9, 27), &[]), Session::Closed);
        assert_eq!(session_at(bj(2026, 8, 31, 10, 0), &[]), Session::Open);
        assert_eq!(session_at(bj(2026, 8, 31, 12, 0), &[]), Session::LunchBreak);
        assert_eq!(session_at(bj(2026, 8, 31, 14, 59), &[]), Session::Open);
        assert_eq!(session_at(bj(2026, 8, 31, 15, 0), &[]), Session::Closed);
    }

    #[test]
    fn weekend_and_holiday() {
        // 2026-09-05 是周六
        assert_eq!(session_at(bj(2026, 9, 5, 10, 0), &[]), Session::Holiday);
        let holidays = vec!["2026-10-01".to_string()];
        assert_eq!(session_at(bj(2026, 10, 1, 10, 0), &holidays), Session::Holiday);
    }
}
