//! 新浪财经 hq.sinajs.cn 封装（备用通道，GBK 编码的文本格式）。
//!
//! 必须带 `Referer: https://finance.sina.com.cn`，否则返回 403。
//!
//! 个股（33 字段）：
//! `var hq_str_sh600519="贵州茅台,今开,昨收,现价,最高,最低,买一,卖一,成交量(股),成交额(元),...,日期,时间,00";`
//!
//! 指数**不能**用个股写法，`list=sh000001` 会返回空串；要加 `s_` 前缀，
//! 且返回的是另一套 6 字段的简表格式：
//! `var hq_str_s_sh000001="上证指数,当前点数,涨跌额,涨跌幅%,成交量(手),成交额(万元)";`

use super::{http_client, Market, Quote, Source, Symbol, UA};
use encoding_rs::GBK;

pub async fn fetch_batch(symbols: &[Symbol]) -> Result<Vec<Quote>, String> {
    if symbols.is_empty() {
        return Ok(vec![]);
    }
    let list = symbols
        .iter()
        .map(request_code)
        .collect::<Vec<_>>()
        .join(",");
    let url = format!("https://hq.sinajs.cn/list={list}");

    let resp = http_client()
        .get(&url)
        .header("Referer", "https://finance.sina.com.cn")
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取响应失败: {e}"))?;
    // 新浪返回 GBK，直接按 UTF-8 解会把中文名称变成乱码
    let (text, _, _) = GBK.decode(&bytes);

    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(q) = parse_line(line, symbols) {
            out.push(q);
        }
    }
    Ok(out)
}

/// 指数需要 `s_` 前缀，个股不能加。判断依据是代码段：
/// 沪市 000xxx（上证系列指数）、深市 399xxx（深证/创业板系列指数）。
fn is_index(symbol: &Symbol) -> bool {
    match symbol.market {
        Market::Sh => symbol.digits.len() == 6 && symbol.digits.starts_with("000"),
        Market::Sz => symbol.digits.starts_with("399"),
        Market::Bj => false,
    }
}

fn request_code(symbol: &Symbol) -> String {
    if is_index(symbol) {
        format!("s_{}", symbol.sina_code())
    } else {
        symbol.sina_code()
    }
}

/// 解析单行 `var hq_str_sh600519="...";`
fn parse_line(line: &str, symbols: &[Symbol]) -> Option<Quote> {
    let line = line.trim();
    let rest = line.strip_prefix("var hq_str_")?;
    let (sina_code, payload) = rest.split_once('=')?;
    let payload = payload.trim().trim_end_matches(';').trim_matches('"');
    let code = sina_code.trim();
    if payload.is_empty() {
        log::warn!("新浪未返回 {code} 的数据（代码可能不被支持）");
        return None;
    }

    // s_ 前缀的是指数简表，字段布局与个股完全不同
    let (code, simple) = match code.strip_prefix("s_") {
        Some(rest) => (rest, true),
        None => (code, false),
    };
    let symbol = symbols
        .iter()
        .find(|s| s.sina_code().eq_ignore_ascii_case(code))?;

    if simple {
        return parse_index(payload, symbol);
    }

    let f: Vec<&str> = payload.split(',').collect();
    if f.len() < 10 {
        log::warn!(
            "新浪返回的 {} 只有 {} 个字段，无法解析: {}",
            symbol.raw,
            f.len(),
            payload.chars().take(120).collect::<String>()
        );
        return None;
    }
    let g = |i: usize| -> f64 { f.get(i).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0) };

    let prev_close = g(2);
    // 停牌 / 集合竞价前 price 为 0，交给 reconcile 用昨收兜底
    let price = g(3);
    let change_amt = if prev_close > 0.0 && price > 0.0 {
        price - prev_close
    } else {
        0.0
    };
    let change_pct = if prev_close > 0.0 && price > 0.0 {
        change_amt / prev_close * 100.0
    } else {
        0.0
    };

    let mut q = Quote {
        code: symbol.raw.clone(),
        name: f[0].trim().to_string(),
        price,
        prev_close,
        open: g(1),
        high: g(4),
        low: g(5),
        change_pct,
        change_amt,
        // 新浪给的是「股」，统一换算成「手」与东财口径对齐
        volume: g(8) / 100.0,
        amount: g(9),
        speed: None,
        source: Source::Sina,
        suspended: false,
    };
    // 新浪不直接给涨跌幅，上面已自行计算；reconcile 这里负责停牌兜底
    q.reconcile();
    Some(q)
}

/// 指数简表：`名称,当前点数,涨跌额,涨跌幅%,成交量(手),成交额(万元)`
fn parse_index(payload: &str, symbol: &Symbol) -> Option<Quote> {
    let f: Vec<&str> = payload.split(',').collect();
    if f.len() < 6 {
        log::warn!("新浪指数 {} 字段数异常({})", symbol.raw, f.len());
        return None;
    }
    let g = |i: usize| -> f64 { f.get(i).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0) };

    let price = g(1);
    let change_amt = g(2);
    let change_pct = g(3);
    let mut q = Quote {
        code: symbol.raw.clone(),
        name: f[0].trim().to_string(),
        price,
        // 简表不给昨收，用「现价 - 涨跌额」反推，面板上的涨跌显示才对得上
        prev_close: price - change_amt,
        // 简表也不给开盘/最高/最低，指数场景下够用了
        open: 0.0,
        high: 0.0,
        low: 0.0,
        change_pct,
        change_amt,
        volume: g(4),
        // 简表的成交额单位是万元，换算成元与个股口径统一
        amount: g(5) * 10_000.0,
        speed: None,
        source: Source::Sina,
        suspended: false,
    };
    // 指数的涨跌幅是接口直接给的，reconcile 只做停牌兜底
    q.reconcile();
    Some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sina_line() {
        let symbols = vec![Symbol::parse("600519").unwrap()];
        let line = "var hq_str_sh600519=\"贵州茅台,1669.000,1670.000,1685.500,1699.000,1680.000,1685.400,1685.500,312345600,5268000000.000,2026-08-31,15:00:00,00\";";
        let q = parse_line(line, &symbols).expect("should parse");
        assert_eq!(q.code, "600519");
        assert_eq!(q.name, "贵州茅台");
        assert!((q.price - 1685.5).abs() < 1e-6);
        assert!((q.change_pct - 0.9281).abs() < 1e-3, "got {}", q.change_pct);
        assert!((q.volume - 3123456.0).abs() < 1e-6);
        assert!(!q.suspended);
    }

    #[test]
    fn empty_payload_is_skipped() {
        let symbols = vec![Symbol::parse("600519").unwrap()];
        assert!(parse_line("var hq_str_sh600519=\"\";", &symbols).is_none());
        assert!(parse_line("", &symbols).is_none());
    }

    #[test]
    fn indices_use_s_prefix_and_simple_layout() {
        let idx = Symbol::parse("sh000001").unwrap();
        let stock = Symbol::parse("600519").unwrap();
        let cyb = Symbol::parse("sz399006").unwrap();
        assert!(is_index(&idx));
        assert!(is_index(&cyb));
        assert!(!is_index(&stock));
        assert_eq!(request_code(&idx), "s_sh000001");
        assert_eq!(request_code(&stock), "sh600519");

        let symbols = vec![idx];
        let line = "var hq_str_s_sh000001=\"上证指数,3205.1234,-5.00,-0.16,123456,1234567\";";
        let q = parse_line(line, &symbols).expect("index should parse");
        assert_eq!(q.code, "sh000001");
        assert_eq!(q.name, "上证指数");
        assert!((q.price - 3205.1234).abs() < 1e-6);
        assert!((q.change_pct + 0.16).abs() < 1e-6);
        assert!((q.prev_close - 3210.1234).abs() < 1e-6);
        // 成交额从「万元」换算成「元」
        assert!((q.amount - 12_345_670_000.0).abs() < 1.0);
    }

    #[test]
    fn zero_price_before_open_is_suspended_not_crash() {
        let symbols = vec![Symbol::parse("600519").unwrap()];
        let line = "var hq_str_sh600519=\"贵州茅台,0.000,1670.000,0.000,0.000,0.000,0.000,0.000,0,0.000,2026-08-31,09:20:00,00\";";
        let q = parse_line(line, &symbols).unwrap();
        assert_eq!(q.change_pct, 0.0);
        assert!(q.suspended);
        assert!((q.price - 1670.0).abs() < 1e-6);
    }
}
