//! 全局共享状态：配置、最近一次快照、窗口开关。
use crate::config::{load_or_create, AppConfig};
use crate::mood::Snapshot;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use tokio::sync::Notify;

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub config_path: PathBuf,
    /// 最近一次成功的快照。抓取失败时前端继续显示它，而不是白屏。
    pub last_snapshot: Mutex<Option<Snapshot>>,
    pub click_through: AtomicBool,
    /// 用于「立即刷新」：改配置或手动刷新时唤醒轮询循环，不用等下一个 tick
    pub wake: Notify,
}

impl AppState {
    pub fn new() -> Self {
        let config_path = crate::config::resolve_config_path();
        let config = load_or_create(&config_path);
        Self {
            config: Mutex::new(config),
            config_path,
            last_snapshot: Mutex::new(None),
            click_through: AtomicBool::new(false),
            wake: Notify::new(),
        }
    }

    /// 取配置快照。锁只在这个函数里短暂持有，绝不跨 await，避免阻塞异步运行时。
    pub fn config_snapshot(&self) -> AppConfig {
        self.config.lock().expect("config lock").clone()
    }

    pub fn reload_config(&self) -> AppConfig {
        let fresh = load_or_create(&self.config_path);
        *self.config.lock().expect("config lock") = fresh.clone();
        self.wake.notify_one();
        fresh
    }

    pub fn store_snapshot(&self, snap: Snapshot) {
        *self.last_snapshot.lock().expect("snapshot lock") = Some(snap);
    }

    pub fn snapshot(&self) -> Option<Snapshot> {
        self.last_snapshot.lock().expect("snapshot lock").clone()
    }
}
