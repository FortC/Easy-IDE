//! 全局状态：当前打开的 vault 上下文。

use crate::code_index::engine::CodeIndexEngine;
use crate::docs_hub::model::DocsState;
use crate::index::engine::IndexEngine;
use crate::index::watcher::WatcherHandle;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

pub struct VaultContext {
    pub root: PathBuf,
    pub engine: IndexEngine,
    pub cache_path: PathBuf,
    /// 代码索引（符号/文件清单），与笔记引擎平行
    pub code_engine: CodeIndexEngine,
    pub code_cache_path: PathBuf,
    /// 文档中心项目级状态（.easyide/md-assistant.json 的内存镜像）
    pub docs: DocsState,
    pub watcher: Option<WatcherHandle>,
}

impl VaultContext {
    /// 相对路径 → 绝对路径（拒绝 `..`、绝对路径注入，保证不出 vault）
    pub fn safe_join(&self, rel: &str) -> anyhow::Result<PathBuf> {
        safe_join(&self.root, rel)
    }
}

/// 相对路径 → 绝对路径（拒绝 `..`、绝对路径、符号链接逃逸与 Windows 尾随点/空格戏法，保证不出 root）。
/// 自由函数版本：后台线程只需带 root 快照即可做同等路径校验。
pub fn safe_join(root: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    let rel_norm = rel.replace('\\', "/");
    let rel_path = Path::new(&rel_norm);
    if rel_path.is_absolute() {
        anyhow::bail!("非法路径：{:?}", rel);
    }
    let mut normalized = PathBuf::new();
    for c in rel_path.components() {
        match c {
            Component::CurDir => continue,
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                // Windows Win32 路径归一会静默剥离目录/文件名末尾的点与空格（如 `.easyide.` → `.easyide`）
                if s.ends_with('.') || s.ends_with(' ') {
                    anyhow::bail!("非法路径段：{:?}", rel);
                }
                normalized.push(seg);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                anyhow::bail!("非法路径：{:?}", rel);
            }
        }
    }
    let joined = root.join(&normalized);
    // 符号链接 / NTFS Junction 二次校验：对已存在的最深祖先做 canonicalize，防止工作区内软链指向外部
    if let Ok(root_canon) = std::fs::canonicalize(root) {
        let mut probe = joined.as_path();
        while !probe.exists() {
            match probe.parent() {
                Some(p) => probe = p,
                None => break,
            }
        }
        if probe.exists() {
            if let Ok(probe_canon) = std::fs::canonicalize(probe) {
                if !probe_canon.starts_with(&root_canon) {
                    anyhow::bail!("路径越过工作区边界：{:?}", rel);
                }
            }
        }
    }
    Ok(joined)
}

/// 判定目标路径是否命中 `.easyide` 内受保护的执行配置（`recipes/` 与 `actions.json`）。
/// 按 AGENTS.md 架构红线，这两处仅允许命令配方模块独占写入，防止通过普通文件接口注入命令。
pub fn is_protected_easyide_path(root: &Path, full: &Path) -> bool {
    let Ok(rel) = full.strip_prefix(root) else {
        return is_protected_components(full);
    };
    let segs: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => {
                Some(s.to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase())
            }
            _ => None,
        })
        .collect();
    if segs.first().map(String::as_str) == Some(".easyide") {
        if segs.len() == 1 {
            // 直接删/重命名整个 .easyide 目录同样会影响受保护配方
            return true;
        }
        return matches!(
            segs.get(1).map(String::as_str),
            Some("recipes" | "actions.json" | "run-configs.json")
        );
    }
    false
}

/// 任意绝对路径（如外部导出）的兜底检查：拒绝直接覆盖任何工作区下的 `.easyide/recipes` 或 `.easyide/actions.json`
pub fn is_protected_components(path: &Path) -> bool {
    let segs: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => {
                Some(s.to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase())
            }
            _ => None,
        })
        .collect();
    for w in segs.windows(2) {
        if w[0] == ".easyide"
            && (w[1] == "recipes" || w[1] == "actions.json" || w[1] == "run-configs.json")
        {
            return true;
        }
    }
    false
}

/// 校验工作区内可写路径：先过 `safe_join`，再拦截受保护的 `.easyide` 命令配置路径
pub fn ensure_writable_in_vault(root: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    let full = safe_join(root, rel)?;
    if is_protected_easyide_path(root, &full) {
        anyhow::bail!("配方与动作配置文件由系统独占管理，不允许直接写入或修改");
    }
    Ok(full)
}

/// 应用启动目标（由 CLI 参数解析，供前端首次挂载消费一次）
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct StartupTarget {
    /// "file" | "vault" | "picker" | "none"
    pub kind: String,
    pub path: Option<String>,
}

impl Default for StartupTarget {
    fn default() -> Self {
        Self {
            kind: "none".into(),
            path: None,
        }
    }
}

#[derive(Default)]
pub struct AppState {
    pub vault: Mutex<Option<VaultContext>>,
    /// 系统启动参数里带的文件路径（右键"用 EasyIDE 打开"传入，保留向后兼容）
    pub pending_file: Mutex<Option<String>>,
    /// 启动目标（支持 --vault <dir> / 目录参数 / 文件参数 / --new-window）
    pub startup_target: Mutex<Option<StartupTarget>>,
}

impl AppState {
    /// 获取 vault 互斥锁；若此前某线程意外 panic 导致锁中毒，平滑接管内部状态而非永久瘫痪
    pub fn lock_vault(&self) -> std::sync::MutexGuard<'_, Option<VaultContext>> {
        self.vault.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 获取当前工作区根目录快照（微秒级持锁，绝不跨 IO/await）
    pub fn vault_root(&self) -> Result<PathBuf, String> {
        self.lock_vault()
            .as_ref()
            .map(|vc| vc.root.clone())
            .ok_or_else(|| "尚未打开工作区".to_string())
    }
}
