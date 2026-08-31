//! 角色包（character pack）系统。
//!
//! 一个文件夹 = 一个角色，放进 `characters/` 就能被发现，不需要改任何代码。
//! 这是刻意和「把角色写死在配置里」的做法拉开距离的地方：换角色、加角色都只是
//! 加文件夹，情绪 -> 动作的映射由角色包自己声明。
//!
//! ```text
//! characters/
//! ├── default/          # 内置 SVG 小猫，没有任何图片文件
//! │   └── pack.json
//! └── my-pet/
//!     ├── pack.json
//!     ├── idle.gif
//!     ├── happy.gif
//!     └── sleep.gif
//! ```

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 内置角色的 id：不需要任何素材，用前端那只 SVG 猫。
pub const BUILTIN_ID: &str = "default";

fn default_size() -> (u32, u32) {
    (150, 162)
}

/// 无事可做时的随机小动作配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BehaviorSpec {
    /// 待机时随机播放的动作（必须是 states 里存在的键）
    #[serde(default)]
    pub random_states: Vec<String>,
    /// 两次随机动作的间隔区间（毫秒）
    #[serde(default = "default_behavior_interval")]
    pub interval_ms: (u64, u64),
    /// 一个随机动作播放多久（毫秒）
    #[serde(default = "default_behavior_duration")]
    pub duration_ms: u64,
    /// 自动漫游的间隔区间（毫秒）；为 None 表示这个角色不会自己乱跑
    #[serde(default)]
    pub wander_interval_ms: Option<(u64, u64)>,
    /// 漫游时播放的动作
    #[serde(default)]
    pub move_state: Option<String>,
}

fn default_behavior_interval() -> (u64, u64) {
    (12000, 25000)
}

fn default_behavior_duration() -> u64 {
    2600
}

impl Default for BehaviorSpec {
    fn default() -> Self {
        Self {
            random_states: vec![],
            interval_ms: default_behavior_interval(),
            duration_ms: default_behavior_duration(),
            wander_interval_ms: None,
            move_state: None,
        }
    }
}

/// pack.json 的结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// 宠物显示尺寸（宽, 高），像素
    #[serde(default = "default_size")]
    pub size: (u32, u32),
    /// 动作名 -> 文件名（相对于角色包目录）。内置角色为空。
    #[serde(default)]
    pub states: HashMap<String, String>,
    /// 情绪 -> 动作名。缺哪个情绪就回落到 fallback 链。
    #[serde(default)]
    pub moods: HashMap<String, String>,
    #[serde(default)]
    pub behaviors: BehaviorSpec,
    /// true = 使用内置 SVG，不加载任何图片
    #[serde(default)]
    pub builtin: bool,
}

/// 交给前端的完整角色包（含解析后的目录）。
#[derive(Debug, Clone, Serialize)]
pub struct CharacterPack {
    #[serde(flatten)]
    pub manifest: CharacterManifest,
    /// 角色包所在目录，前端只用来展示
    pub dir: String,
}

/// 列表项，用于托盘/设置里选角色。
#[derive(Debug, Clone, Serialize)]
pub struct CharacterSummary {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub builtin: bool,
    pub state_count: usize,
}

/// 内置角色：没有素材，前端渲染那只 SVG 猫。
pub fn builtin_manifest() -> CharacterManifest {
    CharacterManifest {
        id: BUILTIN_ID.to_string(),
        name: "内置小猫".to_string(),
        author: None,
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        size: default_size(),
        states: HashMap::new(),
        moods: HashMap::new(),
        behaviors: BehaviorSpec {
            // SVG 猫的这几个动作是纯 CSS 实现的，不需要素材
            random_states: vec!["wave".into(), "play".into()],
            interval_ms: default_behavior_interval(),
            duration_ms: 2600,
            wander_interval_ms: Some((30000, 60000)),
            move_state: Some("moving".into()),
        },
        builtin: true,
    }
}

/// 角色包的搜索目录，顺序与 watchlist.json 的查找一致。
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("characters"));
        dirs.push(cwd.join("../characters"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.join("characters"));
        }
    }
    if let Some(d) = crate::config::user_config_dir() {
        dirs.push(d.join("characters"));
    }
    dirs
}

fn read_manifest(pack_dir: &Path) -> Option<CharacterManifest> {
    let file = pack_dir.join("pack.json");
    let text = std::fs::read_to_string(&file).ok()?;
    match serde_json::from_str::<CharacterManifest>(&text) {
        Ok(m) => Some(m),
        Err(e) => {
            log::warn!("角色包 {} 的 pack.json 解析失败: {e}", pack_dir.display());
            None
        }
    }
}

/// 扫描结果缓存。启动时托盘、窗口尺寸、前端会各取一次，没必要扫三遍磁盘；
/// 用户往 characters/ 里加了新角色时用 rescan() 让它失效。
static CACHE: Mutex<Option<Vec<(CharacterManifest, PathBuf)>>> = Mutex::new(None);

/// 丢弃扫描缓存，下次 discover() 会重新读盘。
pub fn rescan() {
    *CACHE.lock().expect("character cache") = None;
}

/// 扫描所有角色包（带缓存）。同 id 的以先找到的为准（cwd > exe 目录 > 用户配置目录）。
pub fn discover() -> Vec<(CharacterManifest, PathBuf)> {
    let mut cache = CACHE.lock().expect("character cache");
    if let Some(cached) = cache.as_ref() {
        return cached.clone();
    }
    let found = scan();
    *cache = Some(found.clone());
    found
}

fn scan() -> Vec<(CharacterManifest, PathBuf)> {
    let mut found: Vec<(CharacterManifest, PathBuf)> = vec![(builtin_manifest(), PathBuf::new())];

    for root in search_dirs() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Some(manifest) = read_manifest(&dir) else {
                continue;
            };
            if found.iter().any(|(m, _)| m.id == manifest.id) {
                continue;
            }
            log::info!("发现角色包 {} ({})", manifest.id, dir.display());
            found.push((manifest, dir));
        }
    }
    found
}

pub fn list() -> Vec<CharacterSummary> {
    discover()
        .into_iter()
        .map(|(m, _)| CharacterSummary {
            id: m.id,
            name: m.name,
            author: m.author,
            builtin: m.builtin,
            state_count: m.states.len(),
        })
        .collect()
}

/// 按 id 取角色包；找不到就回落到内置角色。
pub fn load(id: &str) -> CharacterPack {
    for (manifest, dir) in discover() {
        if manifest.id == id {
            return CharacterPack {
                manifest,
                dir: dir.to_string_lossy().to_string(),
            };
        }
    }
    log::warn!("找不到角色包 {id}，回落到内置角色");
    CharacterPack {
        manifest: builtin_manifest(),
        dir: String::new(),
    }
}

/// 读取某个动作的图片，转成 data URL 交给前端。
///
/// 用 data URL 而不是 asset 协议：角色包在用户自选目录下，asset 协议要预先声明
/// scope，用户新加一个目录就得改配置；GIF 普遍只有几百 KB，前端缓存一次即可。
pub fn load_state_asset(id: &str, state: &str) -> Result<String, String> {
    let pack = load(id);
    if pack.manifest.builtin {
        return Err("内置角色没有图片素材".into());
    }
    let file = pack
        .manifest
        .states
        .get(state)
        .ok_or_else(|| format!("角色 {id} 没有动作 {state}"))?;

    let path = Path::new(&pack.dir).join(file);
    // 防止 pack.json 里写 "../../../etc/passwd" 之类跳出角色包目录
    let base = std::fs::canonicalize(&pack.dir).map_err(|e| e.to_string())?;
    let real = std::fs::canonicalize(&path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    if !real.starts_with(&base) {
        return Err(format!("{} 超出角色包目录", path.display()));
    }

    let bytes = std::fs::read(&real).map_err(|e| format!("读取 {} 失败: {e}", real.display()))?;
    let mime = match real
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("gif") => "image/gif",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("apng") => "image/apng",
        other => return Err(format!("不支持的图片格式: {other:?}")),
    };
    Ok(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

/// 极简 base64（只用于把本地图片塞进 data URL，不值得为它引一个 crate）。
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18 & 63) as usize] as char);
        out.push(TABLE[(n >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6 & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        // 含高位字节，确认没有当成有符号数处理
        assert_eq!(base64_encode(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn rescan_clears_cache() {
        let first = discover().len();
        rescan();
        // 缓存失效后重新扫描，结果应当一致（磁盘没变）
        assert_eq!(discover().len(), first);
    }

    #[test]
    fn builtin_is_always_listed_first() {
        let all = discover();
        assert_eq!(all[0].0.id, BUILTIN_ID);
        assert!(all[0].0.builtin);
    }

    #[test]
    fn unknown_id_falls_back_to_builtin() {
        let pack = load("definitely-not-a-real-pack");
        assert_eq!(pack.manifest.id, BUILTIN_ID);
    }

    #[test]
    fn manifest_parses_minimal_json() {
        let json = r#"{
            "id": "mini",
            "name": "小测试",
            "states": { "idle": "idle.gif" },
            "moods": { "calm": "idle" }
        }"#;
        let m: CharacterManifest = serde_json::from_str(json).unwrap();
        assert_eq!(m.size, (150, 162));
        assert_eq!(m.behaviors.interval_ms, (12000, 25000));
        assert!(!m.builtin);
        assert_eq!(m.moods.get("calm").map(String::as_str), Some("idle"));
    }
}
