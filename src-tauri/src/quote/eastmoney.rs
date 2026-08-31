//! 东方财富 push2 接口封装（主通道，JSON 格式）。
//!
//! - 批量：`/api/qt/ulist.np/get?secids=1.600519,0.000001`
//! - 单票：`/api/qt/stock/get?secid=1.600519`
//!
//! 两个接口都返回「整数 + 小数位数」的形式：`f1` 是价格字段的小数位数，
//! 价格类字段需要除以 10^f1；`f3/f170` 涨跌幅固定除以 100。
//! 字段缺失或停牌时上游会返回字符串 `"-"`，解析时统一按 None 处理。

use super::{http_client, Quote, Source, Symbol};
use serde_json::Value;

/// 批量接口字段：f1 小数位, f2 最新价, f3 涨跌幅, f4 涨跌额, f5 成交量(手),
/// f6 成交额(元), f12 代码, f14 名称, f15 最高, f16 最低, f17 今开, f18 昨收, f22 涨速
const BATCH_FIELDS: &str = "f1,f2,f3,f4,f5,f6,f12,f13,f14,f15,f16,f17,f18,f22";

/// 单票接口字段（命名与批量接口不同，见文档 4.1 节）
const SINGLE_FIELDS: &str = "f43,f44,f45,f46,f47,f48,f57,f58,f59,f60,f169,f170,f171";

/// 把 `"-"` / null / 字符串数字统一解析成 f64。
fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() || s == "-" {
                None
            } else {
                s.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.trim().is_empty() && s != "-" => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// 10^decimals，价格字段的缩放因子。
fn scale(decimals: Option<f64>) -> f64 {
    let d = decimals.unwrap_or(2.0).clamp(0.0, 6.0) as i32;
    10f64.powi(d)
}

async fn get_json(url: &str) -> Result<Value, String> {
    let resp = http_client()
        .get(url)
        .header("Referer", "https://quote.eastmoney.com/")
        .send()
        .await
        .map_err(|e| format!("请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("JSON 解析失败: {e}"))
}

/// 批量抓取。一次请求拿完整个 watchlist，避免 N 次请求被限流。
pub async fn fetch_batch(symbols: &[Symbol]) -> Result<Vec<Quote>, String> {
    if symbols.is_empty() {
        return Ok(vec![]);
    }
    let secids = symbols
        .iter()
        .map(|s| s.secid())
        .collect::<Vec<_>>()
        .join(",");
    let url = format!(
        "https://push2.eastmoney.com/api/qt/ulist.np/get?secids={secids}&fields={BATCH_FIELDS}&fltt=1&invt=2&ut=fa5fd1943c7b386f172d6893dbfba10b"
    );

    let json = get_json(&url).await?;
    let rows = extract_rows(&json["data"]["diff"]);
    if rows.is_empty() {
        return Err("data.diff 为空".into());
    }

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        // 用「代码 + 市场」回找配置里的原始写法；沪深都可能出现 000001 这样的重号
        let code = match text(row.get("f12")) {
            Some(c) => c,
            None => continue,
        };
        let market = row.get("f13").and_then(|v| v.as_i64());
        let Some(symbol) = symbols.iter().find(|s| {
            s.digits == code && market.map_or(true, |m| m.to_string() == s.market.em_code())
        }) else {
            continue;
        };

        let f = scale(num(row.get("f1")));
        let mut q = Quote {
            code: symbol.raw.clone(),
            name: text(row.get("f14")).unwrap_or_else(|| symbol.digits.clone()),
            price: num(row.get("f2")).map(|v| v / f).unwrap_or(0.0),
            prev_close: num(row.get("f18")).map(|v| v / f).unwrap_or(0.0),
            open: num(row.get("f17")).map(|v| v / f).unwrap_or(0.0),
            high: num(row.get("f15")).map(|v| v / f).unwrap_or(0.0),
            low: num(row.get("f16")).map(|v| v / f).unwrap_or(0.0),
            change_pct: num(row.get("f3")).map(|v| v / 100.0).unwrap_or(0.0),
            change_amt: num(row.get("f4")).map(|v| v / f).unwrap_or(0.0),
            volume: num(row.get("f5")).unwrap_or(0.0),
            amount: num(row.get("f6")).unwrap_or(0.0),
            speed: num(row.get("f22")).map(|v| v / 100.0),
            source: Source::Eastmoney,
            suspended: false,
        };
        q.reconcile();
        out.push(q);
    }
    Ok(out)
}

/// 单票抓取，用于批量接口漏掉的标的。
pub async fn fetch_single(symbol: &Symbol) -> Result<Quote, String> {
    let url = format!(
        "https://push2.eastmoney.com/api/qt/stock/get?secid={}&fields={SINGLE_FIELDS}&fltt=1&invt=2&ut=fa5fd1943c7b386f172d6893dbfba10b",
        symbol.secid()
    );
    let json = get_json(&url).await?;
    let data = json.get("data").ok_or("无 data 字段")?;
    if data.is_null() {
        return Err(format!("{} 无行情数据", symbol.raw));
    }

    let f = scale(num(data.get("f59")));
    let mut q = Quote {
        code: symbol.raw.clone(),
        name: text(data.get("f58")).unwrap_or_else(|| symbol.digits.clone()),
        price: num(data.get("f43")).map(|v| v / f).unwrap_or(0.0),
        prev_close: num(data.get("f60")).map(|v| v / f).unwrap_or(0.0),
        open: num(data.get("f46")).map(|v| v / f).unwrap_or(0.0),
        high: num(data.get("f44")).map(|v| v / f).unwrap_or(0.0),
        low: num(data.get("f45")).map(|v| v / f).unwrap_or(0.0),
        change_pct: num(data.get("f170")).map(|v| v / 100.0).unwrap_or(0.0),
        change_amt: num(data.get("f169")).map(|v| v / f).unwrap_or(0.0),
        volume: num(data.get("f47")).unwrap_or(0.0),
        amount: num(data.get("f48")).unwrap_or(0.0),
        speed: num(data.get("f171")).map(|v| v / 100.0),
        source: Source::Eastmoney,
        suspended: false,
    };
    q.reconcile();
    Ok(q)
}

/// `data.diff` 在不同版本里可能是数组，也可能是 `{"0": {...}, "1": {...}}` 的对象。
fn extract_rows(diff: &Value) -> Vec<&serde_json::Map<String, Value>> {
    match diff {
        Value::Array(arr) => arr.iter().filter_map(|v| v.as_object()).collect(),
        Value::Object(map) => {
            let mut keyed: Vec<(usize, &serde_json::Map<String, Value>)> = map
                .iter()
                .filter_map(|(k, v)| Some((k.parse::<usize>().ok()?, v.as_object()?)))
                .collect();
            keyed.sort_by_key(|(i, _)| *i);
            keyed.into_iter().map(|(_, v)| v).collect()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_array_and_object_diff() {
        let arr = serde_json::json!([{"f12":"600519"}]);
        let obj = serde_json::json!({"1":{"f12":"000001"},"0":{"f12":"600519"}});
        assert_eq!(extract_rows(&arr).len(), 1);
        let rows = extract_rows(&obj);
        assert_eq!(rows.len(), 2);
        // 对象形式要按 key 的数字顺序还原
        assert_eq!(rows[0].get("f12").unwrap(), "600519");
    }

    #[test]
    fn tolerates_dash_and_string_numbers() {
        assert_eq!(num(Some(&serde_json::json!("-"))), None);
        assert_eq!(num(Some(&serde_json::json!("168550"))), Some(168550.0));
        assert_eq!(num(Some(&serde_json::json!(93))), Some(93.0));
        assert_eq!(num(None), None);
    }

    #[test]
    fn scale_uses_decimal_digits() {
        assert_eq!(scale(Some(2.0)), 100.0);
        assert_eq!(scale(Some(3.0)), 1000.0);
        assert_eq!(scale(None), 100.0);
    }
}
