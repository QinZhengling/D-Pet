//! watchlist.json 的加载 / 解析 / 热重载。
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn default_poll_interval() -> u64 {
    5
}
fn default_idle_poll_interval() -> u64 {
    60
}
fn default_drive_mode() -> DriveMode {
    DriveMode::Worst
}
fn default_true() -> bool {
    true
}

/// 用哪只股票（或哪种聚合方式）来驱动宠物的情绪。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriveMode {
    /// 跌幅最大的一只（最有警示意义）
    Worst,
    /// 涨幅最大的一只
    Best,
    /// 所有关注标的的算术平均涨跌幅
    Average,
    /// 只看持仓（is_holding = true），按成本价加权的实时盈亏百分比
    HoldingPnl,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchItem {
    /// 支持 "603893" / "sh600519" / "sz000001" / "bj430047" / "1.600519" 多种写法
    pub code: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub cost_price: Option<f64>,
    /// 持仓股数，配合 cost_price 计算盈亏金额；缺省按 1 股算（只看百分比）
    #[serde(default)]
    pub shares: Option<f64>,
    #[serde(default)]
    pub is_holding: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmotionThresholds {
    pub ecstatic: f64,
    pub happy: f64,
    pub smile: f64,
    pub worried: f64,
    pub sad: f64,
    pub crash: f64,
}

impl Default for EmotionThresholds {
    fn default() -> Self {
        Self {
            ecstatic: 7.0,
            happy: 3.0,
            smile: 0.5,
            worried: -0.5,
            sad: -3.0,
            crash: -7.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// 交易时段内的轮询间隔（秒），下限 3 秒，避免被上游限流
    #[serde(default = "default_poll_interval")]
    pub poll_interval_seconds: u64,
    /// 休市时段的轮询间隔（秒）
    #[serde(default = "default_idle_poll_interval")]
    pub idle_poll_interval_seconds: u64,
    #[serde(default)]
    pub watchlist: Vec<WatchItem>,
    #[serde(default)]
    pub emotion_thresholds: EmotionThresholds,
    #[serde(default = "default_drive_mode")]
    pub drive_mode: DriveMode,
    /// 东方财富失败时是否降级到新浪接口
    #[serde(default = "default_true")]
    pub enable_sina_fallback: bool,
    /// 休市时段是否继续轮询（用于收盘后仍显示当日收盘数据）
    #[serde(default)]
    pub poll_when_closed: bool,
    /// 节假日（YYYY-MM-DD），A股休市日无法用规则推算，需要手工补充
    #[serde(default)]
    pub holidays: Vec<String>,
    /// 当前角色包 id，对应 characters/<id>/pack.json
    #[serde(default = "default_character")]
    pub character: String,
    /// 涨停/跌停等提醒是否语音播报
    #[serde(default)]
    pub speech_alerts: bool,
}

fn default_character() -> String {
    crate::character::BUILTIN_ID.to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_interval_seconds: default_poll_interval(),
            idle_poll_interval_seconds: default_idle_poll_interval(),
            watchlist: vec![
                WatchItem {
                    code: "603893".into(),
                    name: Some("瑞芯微".into()),
                    cost_price: Some(214.5),
                    shares: Some(100.0),
                    is_holding: true,
                },
                WatchItem {
                    code: "002281".into(),
                    name: Some("光迅科技".into()),
                    cost_price: Some(186.0),
                    shares: Some(100.0),
                    is_holding: true,
                },
                WatchItem {
                    code: "603986".into(),
                    name: Some("兆易创新".into()),
                    cost_price: Some(456.0),
                    shares: Some(100.0),
                    is_holding: true,
                },
                WatchItem {
                    code: "sh000001".into(),
                    name: Some("上证指数".into()),
                    cost_price: None,
                    shares: None,
                    is_holding: false,
                },
            ],
            emotion_thresholds: EmotionThresholds::default(),
            drive_mode: default_drive_mode(),
            enable_sina_fallback: true,
            poll_when_closed: false,
            holidays: vec![],
            character: default_character(),
            speech_alerts: false,
        }
    }
}

impl AppConfig {
    /// 轮询间隔下限保护：公开接口建议 >= 3 秒一次。
    pub fn effective_poll_interval(&self) -> u64 {
        self.poll_interval_seconds.max(3)
    }

    pub fn effective_idle_interval(&self) -> u64 {
        self.idle_poll_interval_seconds.max(10)
    }

    pub fn codes(&self) -> Vec<String> {
        self.watchlist.iter().map(|w| w.code.clone()).collect()
    }
}

/// 用户配置目录：Windows 下是 %APPDATA%\dingpan-pet，其它平台是 ~/.config/dingpan-pet。
/// 安装到 Program Files 后 exe 同级目录通常不可写，配置就落到这里。
pub fn user_config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("dingpan-pet"))
}

/// 依次探测 watchlist.json 的位置：
/// 1. 环境变量 DINGPAN_WATCHLIST
/// 2. 当前工作目录（开发时 = 项目根），以及它的上一层（在 src-tauri/ 里跑时）
/// 3. 可执行文件同级目录（绿色版）
/// 4. 用户配置目录（安装版）
///
/// 都不存在时选一个可写的位置创建：优先 exe 同级，不可写就用用户配置目录。
pub fn resolve_config_path() -> PathBuf {
    if let Ok(p) = std::env::var("DINGPAN_WATCHLIST") {
        return PathBuf::from(p);
    }

    let cwd = std::env::current_dir().ok();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf));
    let cfg_dir = user_config_dir();

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(cwd) = &cwd {
        candidates.push(cwd.join("watchlist.json"));
        candidates.push(cwd.join("../watchlist.json"));
    }
    if let Some(dir) = &exe_dir {
        candidates.push(dir.join("watchlist.json"));
    }
    if let Some(dir) = &cfg_dir {
        candidates.push(dir.join("watchlist.json"));
    }
    for c in &candidates {
        if c.exists() {
            return c.clone();
        }
    }

    // 一个都不存在：挑个能写的地方
    if let Some(dir) = &exe_dir {
        if is_writable(dir) {
            return dir.join("watchlist.json");
        }
    }
    if let Some(dir) = &cfg_dir {
        let _ = std::fs::create_dir_all(dir);
        return dir.join("watchlist.json");
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("watchlist.json"))
}

/// 试写一个临时文件来判断目录是否可写（Program Files 下会失败）。
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".dingpan-write-test");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 读取配置；文件不存在时写出一份默认配置，保证首次运行即可用。
pub fn load_or_create(path: &Path) -> AppConfig {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
            Ok(cfg) => {
                log::info!("已加载配置 {} ({} 个标的)", path.display(), cfg.watchlist.len());
                cfg
            }
            Err(e) => {
                log::error!("解析 {} 失败，使用默认配置: {e}", path.display());
                AppConfig::default()
            }
        },
        Err(_) => {
            let cfg = AppConfig::default();
            if let Ok(text) = serde_json::to_string_pretty(&cfg) {
                let _ = std::fs::write(path, text);
                log::info!("未找到配置，已生成默认 {}", path.display());
            }
            cfg
        }
    }
}

/// 把配置写回文件。切换角色、改开关时用，保留用户手写的其余字段由 serde 负责。
pub fn save(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, text).map_err(|e| format!("写入 {} 失败: {e}", path.display()))
}
