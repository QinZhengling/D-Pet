//! 行情抓取层：统一的 Quote 结构 + 东方财富（主）/ 新浪（备）双通道。
pub mod eastmoney;
pub mod sina;

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Market {
    /// 上交所（含科创板）
    Sh,
    /// 深交所（含创业板）
    Sz,
    /// 北交所
    Bj,
}

impl Market {
    /// 东方财富 secid 的市场前缀
    pub fn em_code(self) -> &'static str {
        match self {
            Market::Sh => "1",
            // 东方财富里深市与北交所同属 market=0
            Market::Sz | Market::Bj => "0",
        }
    }

    /// 新浪接口的前缀
    pub fn sina_prefix(self) -> &'static str {
        match self {
            Market::Sh => "sh",
            Market::Sz => "sz",
            Market::Bj => "bj",
        }
    }
}

/// 配置里写的原始代码 -> 结构化标的。
///
/// 支持：`603893`、`sh600519`、`SZ000001`、`bj430047`、`1.600519`（直接给 secid）。
/// 纯数字时按板块前缀推断市场：6/5/9 -> 沪，0/2/3 -> 深，4/8 -> 北。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub raw: String,
    pub market: Market,
    pub digits: String,
}

impl Symbol {
    pub fn parse(raw: &str) -> Option<Symbol> {
        let s = raw.trim();
        if s.is_empty() {
            return None;
        }
        let lower = s.to_ascii_lowercase();

        // "1.600519" / "0.000001" 形式，直接指定了东财市场号
        if let Some((m, d)) = lower.split_once('.') {
            if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
                let market = match m {
                    "1" => Market::Sh,
                    "0" => Market::Sz,
                    _ => return None,
                };
                return Some(Symbol {
                    raw: raw.to_string(),
                    market,
                    digits: d.to_string(),
                });
            }
        }

        // "sh600519" / "sz000001" / "bj430047"
        for (p, market) in [("sh", Market::Sh), ("sz", Market::Sz), ("bj", Market::Bj)] {
            if let Some(d) = lower.strip_prefix(p) {
                if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
                    return Some(Symbol {
                        raw: raw.to_string(),
                        market,
                        digits: d.to_string(),
                    });
                }
            }
        }

        if !lower.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let market = match lower.chars().next()? {
            '6' | '5' | '9' => Market::Sh,
            '0' | '2' | '3' => Market::Sz,
            '4' | '8' => Market::Bj,
            _ => Market::Sz,
        };
        Some(Symbol {
            raw: raw.to_string(),
            market,
            digits: lower,
        })
    }

    pub fn secid(&self) -> String {
        format!("{}.{}", self.market.em_code(), self.digits)
    }

    pub fn sina_code(&self) -> String {
        format!("{}{}", self.market.sina_prefix(), self.digits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Eastmoney,
    Sina,
}

/// 前端消费的统一行情结构。所有价格字段单位为「元」，change_pct 单位为 %。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    /// 与 watchlist 里配置的原始写法一致，便于前端做 join
    pub code: String,
    pub name: String,
    pub price: f64,
    pub prev_close: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    /// 涨跌幅，单位 %
    pub change_pct: f64,
    /// 涨跌额，单位 元
    pub change_amt: f64,
    /// 成交量（手）
    pub volume: f64,
    /// 成交额（元）
    pub amount: f64,
    /// 涨速（近一分钟涨跌幅，%），新浪通道拿不到时为 None
    pub speed: Option<f64>,
    pub source: Source,
    /// 停牌 / 尚未开盘导致最新价为 0 时置 true，前端不应据此判断暴跌
    pub suspended: bool,
}

impl Quote {
    /// 两件事：
    /// 1. 停牌 / 集合竞价前没有成交价时，用昨收兜底展示，避免被算成 -100% 暴跌；
    /// 2. 上游偶发字段口径变化（比如价格没按 f1 缩放）时，用 price/prev_close
    ///    反算涨跌幅，与接口给的值偏差过大就以反算值为准。
    pub fn reconcile(&mut self) {
        if self.price <= 0.0 {
            self.suspended = true;
            if self.prev_close > 0.0 {
                self.price = self.prev_close;
            }
            self.change_pct = 0.0;
            self.change_amt = 0.0;
            return;
        }
        self.suspended = false;
        if self.prev_close > 0.0 {
            let derived = (self.price - self.prev_close) / self.prev_close * 100.0;
            if (derived - self.change_pct).abs() > 0.5 {
                log::warn!(
                    "{} 涨跌幅口径异常: 接口 {:.2}% vs 反算 {:.2}%，采用反算值",
                    self.code,
                    self.change_pct,
                    derived
                );
                self.change_pct = derived;
                self.change_amt = self.price - self.prev_close;
            }
        }
    }
}

/// 共享的 HTTP 客户端：连接复用 + 统一超时，避免每次轮询重建 TLS 连接。
pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(4))
            .user_agent(UA)
            .build()
            .expect("build http client")
    })
}

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// 抓取结果：即使部分失败也返回已成功的部分。
#[derive(Debug, Clone, Serialize)]
pub struct FetchOutcome {
    pub quotes: Vec<Quote>,
    /// 本次数据来自哪个通道
    pub source: Source,
    /// 主通道失败、降级到备用通道时为 true
    pub degraded: bool,
    /// 完全没取到数据时的错误说明
    pub error: Option<String>,
}

/// 主入口：先走东方财富批量接口，失败或漏取时按配置降级到新浪。
pub async fn fetch_all(codes: &[String], allow_sina_fallback: bool) -> FetchOutcome {
    let symbols: Vec<Symbol> = codes.iter().filter_map(|c| Symbol::parse(c)).collect();
    if symbols.is_empty() {
        return FetchOutcome {
            quotes: vec![],
            source: Source::Eastmoney,
            degraded: false,
            error: Some("watchlist 为空或代码格式无法识别".into()),
        };
    }

    let mut last_err: Option<String>;
    match eastmoney::fetch_batch(&symbols).await {
        Ok(mut quotes) if !quotes.is_empty() => {
            // 批量接口漏掉的标的（新股 / 退市 / 代码写错），逐个用单票接口补一次
            let missing: Vec<Symbol> = symbols
                .iter()
                .filter(|s| !quotes.iter().any(|q| q.code == s.raw))
                .cloned()
                .collect();
            for s in &missing {
                match eastmoney::fetch_single(s).await {
                    Ok(q) => quotes.push(q),
                    Err(e) => log::warn!("补抓 {} 失败: {e}", s.raw),
                }
            }
            sort_by_watchlist(&mut quotes, codes);
            return FetchOutcome {
                quotes,
                source: Source::Eastmoney,
                degraded: false,
                error: None,
            };
        }
        Ok(_) => last_err = Some("东方财富返回空数据".into()),
        Err(e) => {
            log::warn!("东方财富抓取失败: {e}");
            last_err = Some(e);
        }
    }

    if allow_sina_fallback {
        match sina::fetch_batch(&symbols).await {
            Ok(mut quotes) if !quotes.is_empty() => {
                sort_by_watchlist(&mut quotes, codes);
                log::info!("已降级到新浪通道，取到 {} 条", quotes.len());
                return FetchOutcome {
                    quotes,
                    source: Source::Sina,
                    degraded: true,
                    error: None,
                };
            }
            Ok(_) => last_err = Some("新浪返回空数据".into()),
            Err(e) => {
                log::warn!("新浪抓取失败: {e}");
                last_err = Some(e);
            }
        }
    }

    FetchOutcome {
        quotes: vec![],
        source: Source::Eastmoney,
        degraded: true,
        error: last_err.or_else(|| Some("未知错误".into())),
    }
}

/// 让返回顺序与 watchlist 配置顺序一致，前端渲染列表才稳定。
fn sort_by_watchlist(quotes: &mut [Quote], codes: &[String]) {
    quotes.sort_by_key(|q| codes.iter().position(|c| c == &q.code).unwrap_or(usize::MAX));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_plain_codes() {
        assert_eq!(Symbol::parse("600519").unwrap().secid(), "1.600519");
        assert_eq!(Symbol::parse("688981").unwrap().secid(), "1.688981");
        assert_eq!(Symbol::parse("000001").unwrap().secid(), "0.000001");
        assert_eq!(Symbol::parse("300750").unwrap().secid(), "0.300750");
        assert_eq!(Symbol::parse("430047").unwrap().secid(), "0.430047");
        assert_eq!(Symbol::parse("430047").unwrap().sina_code(), "bj430047");
    }

    #[test]
    fn parse_prefixed_codes() {
        assert_eq!(Symbol::parse("sh000001").unwrap().secid(), "1.000001");
        assert_eq!(Symbol::parse("SZ399001").unwrap().secid(), "0.399001");
        assert_eq!(Symbol::parse("1.600519").unwrap().secid(), "1.600519");
        assert_eq!(Symbol::parse("sh600519").unwrap().sina_code(), "sh600519");
        assert!(Symbol::parse("").is_none());
        assert!(Symbol::parse("abc").is_none());
    }

    #[test]
    fn reconcile_fixes_bad_scaling() {
        let mut q = Quote {
            code: "600519".into(),
            name: "贵州茅台".into(),
            price: 1685.5,
            prev_close: 1670.0,
            open: 1669.0,
            high: 1699.0,
            low: 1680.0,
            change_pct: 93.0, // 上游漏了 /100 的情况
            change_amt: 15.5,
            volume: 0.0,
            amount: 0.0,
            speed: None,
            source: Source::Eastmoney,
            suspended: false,
        };
        q.reconcile();
        assert!((q.change_pct - 0.928).abs() < 0.01, "got {}", q.change_pct);
    }
}
