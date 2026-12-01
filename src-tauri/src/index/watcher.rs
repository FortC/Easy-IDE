//! 文件监听：notify 递归监听 vault，防抖后在全局锁外完成磁盘读与解析，
//! 仅微秒级持锁写回内存索引并推送事件；索引缓存去抖异步落盘（避免每次保存都阻塞写数 MB JSON）。

use crate::code_index::engine::{prepare_file_update, PreparedCodeUpdate};
use crate::index::engine::parse_file_for_update;
use crate::state::AppState;
use anyhow::Result;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// 空闲防抖窗口：连续事件静默 180ms 后立即冲刷
const DEBOUNCE_IDLE: Duration = Duration::from_millis(180);
/// 最长等待上限：持续编辑/外部 Agent 批量写入时最多 600ms 必然冲刷一次，防止饥饿
const DEBOUNCE_MAX_WAIT: Duration = Duration::from_millis(600);
/// 索引缓存合并落盘间隔：避免每 400ms 自动保存一次就全量序列化数 MB JSON
const CACHE_FLUSH_INTERVAL: Duration = Duration::from_secs(4);

pub struct WatcherHandle {
    stop: Sender<()>,
    _watcher: RecommendedWatcher,
}

impl WatcherHandle {
    pub fn stop(&self) {
        let _ = self.stop.send(());
    }
}

/// 监听事件推送给前端的数据
#[derive(serde::Serialize, Clone)]
pub struct VaultChangedPayload {
    /// 更新后的笔记索引（仅变化的）
    pub updated: Vec<crate::index::model::NoteIndex>,
    /// 已删除的笔记路径
    pub removed: Vec<String>,
    /// 变化的 canvas 文件（相对路径）
    pub canvas_changed: Vec<String>,
    /// 变化的 graph 文件（相对路径）
    pub graph_changed: Vec<String>,
    /// 变化的代码/文本文件（相对路径，供代码索引消费方使用）
    pub code_changed: Vec<String>,
}

/// 判断相对路径是否穿过排除目录（node_modules / target / .git / .svn / .easyide 等）
fn is_in_excluded_dir(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        // 根目录下的单段路径：排除 .git / .svn / .easyide 本身，允许 .gitignore / .env 等点文件
        return parts.first().is_some_and(|p| crate::code_index::engine::is_excluded_dir(p));
    }
    parts[..parts.len() - 1]
        .iter()
        .any(|dir| crate::code_index::engine::is_excluded_dir(dir))
}

/// 忽略原子写临时文件、编辑器交换文件与系统元数据文件，杜绝无意义的重绘风暴
fn is_temp_or_noise_file(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let lower = name.to_ascii_lowercase();
    lower.contains(".easyide-tmp.")
        || lower.starts_with("~$")
        || lower == ".ds_store"
        || lower == "thumbs.db"
        || lower.ends_with(".swp")
        || lower.ends_with(".swx")
        || lower.ends_with("~")
}

pub fn spawn(root: PathBuf, app: AppHandle) -> Result<WatcherHandle> {
    let (tx, rx): (Sender<Event>, Receiver<Event>) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: std::result::Result<Event, notify::Error>| {
        if let Ok(ev) = res {
            let _ = tx.send(ev);
        }
    })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;

    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut pending: HashSet<PathBuf> = HashSet::new();
        let mut first_pending_at: Option<Instant> = None;
        let mut note_cache_dirty = false;
        let mut code_cache_dirty = false;
        let mut last_cache_flush = Instant::now();

        loop {
            if stop_rx.try_recv().is_ok() {
                if !pending.is_empty() {
                    let (nd, cd) = handle_batch(&app, &root, std::mem::take(&mut pending));
                    note_cache_dirty |= nd;
                    code_cache_dirty |= cd;
                }
                if note_cache_dirty || code_cache_dirty {
                    flush_dirty_caches(&app, &root, note_cache_dirty, code_cache_dirty);
                }
                break;
            }
            match rx.recv_timeout(DEBOUNCE_IDLE) {
                Ok(ev) => {
                    for p in ev.paths {
                        // 尽早过滤排除目录与临时文件（避免 mvn/npm 构建在 target/node_modules 下产生数万事件风暴）
                        let Ok(rel_os) = p.strip_prefix(&root) else { continue };
                        let rel = rel_os.to_string_lossy().replace('\\', "/");
                        if rel.is_empty() || is_in_excluded_dir(&rel) || is_temp_or_noise_file(&rel) {
                            continue;
                        }
                        // 忽略仍存在的目录事件；已删除路径（!p.exists()）放行以清理索引
                        if !p.is_dir() {
                            if pending.is_empty() {
                                first_pending_at = Some(Instant::now());
                            }
                            pending.insert(p);
                        }
                    }
                    // 持续高频写入保护：达到最长等待上限立即冲刷一批，不无限延后
                    if !pending.is_empty()
                        && first_pending_at.is_some_and(|t| t.elapsed() >= DEBOUNCE_MAX_WAIT)
                    {
                        first_pending_at = None;
                        let (nd, cd) = handle_batch(&app, &root, std::mem::take(&mut pending));
                        note_cache_dirty |= nd;
                        code_cache_dirty |= cd;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if !pending.is_empty() {
                        first_pending_at = None;
                        let (nd, cd) = handle_batch(&app, &root, std::mem::take(&mut pending));
                        note_cache_dirty |= nd;
                        code_cache_dirty |= cd;
                    }
                    if (note_cache_dirty || code_cache_dirty)
                        && last_cache_flush.elapsed() >= CACHE_FLUSH_INTERVAL
                    {
                        flush_dirty_caches(&app, &root, note_cache_dirty, code_cache_dirty);
                        note_cache_dirty = false;
                        code_cache_dirty = false;
                        last_cache_flush = Instant::now();
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    if note_cache_dirty || code_cache_dirty {
                        flush_dirty_caches(&app, &root, note_cache_dirty, code_cache_dirty);
                    }
                    break;
                }
            }
        }
    });

    Ok(WatcherHandle { stop: stop_tx, _watcher: watcher })
}

/// 锁外把脏缓存落盘（短暂持锁克隆快照，序列化与写盘完全不占全局锁）
fn flush_dirty_caches(app: &AppHandle, root: &Path, note_dirty: bool, code_dirty: bool) {
    let state = app.state::<AppState>();
    let (note_snap, code_snap) = {
        let guard = state.lock_vault();
        let Some(vc) = guard.as_ref() else { return };
        if vc.root != root {
            return;
        }
        let n = if note_dirty {
            Some((vc.engine.clone(), vc.cache_path.clone()))
        } else {
            None
        };
        let c = if code_dirty {
            Some((vc.code_engine.clone(), vc.code_cache_path.clone()))
        } else {
            None
        };
        (n, c)
    };
    if let Some((engine, path)) = note_snap {
        engine.save_cache(&path);
    }
    if let Some((code_engine, path)) = code_snap {
        code_engine.save_cache(&path);
    }
}

/// 返回 `(note_cache_dirty, code_cache_dirty)`
fn handle_batch(app: &AppHandle, root: &Path, paths: HashSet<PathBuf>) -> (bool, bool) {
    let mut payload = VaultChangedPayload {
        updated: vec![],
        removed: vec![],
        canvas_changed: vec![],
        graph_changed: vec![],
        code_changed: vec![],
    };

    // 第一阶段：收集规范相对路径，并在微秒级锁内取出需要比对的旧 mtime/size 快照
    let mut md_rels: Vec<String> = Vec::new();
    let mut code_candidates: Vec<String> = Vec::new();
    for full in paths {
        let Ok(rel_os) = full.strip_prefix(root) else { continue };
        let rel = rel_os.to_string_lossy().replace('\\', "/");
        if rel.is_empty() || is_in_excluded_dir(&rel) || is_temp_or_noise_file(&rel) {
            continue;
        }
        let lower = rel.to_ascii_lowercase();
        if lower.ends_with(".canvas") {
            payload.canvas_changed.push(rel);
        } else if lower.ends_with(".graph") {
            payload.graph_changed.push(rel);
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            md_rels.push(rel);
        } else {
            code_candidates.push(rel);
        }
    }

    // 锁内只做哈希查询：过滤出受追踪的代码文件并获取其先前 (mtime, size)
    let code_prev: HashMap<String, Option<(u64, u64)>> = {
        let state = app.state::<AppState>();
        let guard = state.lock_vault();
        let Some(vc) = guard.as_ref() else { return (false, false) };
        if vc.root != root {
            return (false, false);
        }
        let mut map = HashMap::new();
        for rel in code_candidates {
            if let Some(entry) = vc.code_engine.files.get(&rel) {
                map.insert(rel, Some((entry.mtime, entry.size)));
            } else if vc.code_engine.is_trackable(&rel) {
                map.insert(rel, None);
            }
        }
        map
    };

    // 第二阶段（完全锁外）：读盘、解析 Markdown、提取代码符号
    let parsed_mds: Vec<(String, Option<crate::index::model::NoteIndex>)> = md_rels
        .into_iter()
        .map(|rel| {
            let parsed = parse_file_for_update(root, &rel);
            (rel, parsed)
        })
        .collect();

    let prepared_codes: Vec<(String, PreparedCodeUpdate)> = code_prev
        .into_iter()
        .map(|(rel, prev)| {
            let upd = prepare_file_update(root, &rel, prev);
            (rel, upd)
        })
        .collect();

    // 第三阶段（微秒级持锁）：仅做纯内存 BTreeMap 写入
    let mut note_dirty = false;
    let mut code_dirty = false;
    {
        let state = app.state::<AppState>();
        let mut guard = state.lock_vault();
        let Some(vc) = guard.as_mut() else { return (false, false) };
        if vc.root != root {
            return (false, false); // 已经切换了 vault，丢弃旧事件
        }
        for (rel, parsed) in parsed_mds {
            match vc.engine.apply_update(&rel, parsed) {
                Some(note) => {
                    payload.updated.push(note);
                    note_dirty = true;
                }
                None => {
                    payload.removed.push(rel);
                    note_dirty = true;
                }
            }
        }
        for (rel, upd) in prepared_codes {
            if vc.code_engine.apply_prepared_update(&rel, upd) {
                payload.code_changed.push(rel);
                code_dirty = true;
            }
        }
    }

    if !payload.updated.is_empty()
        || !payload.removed.is_empty()
        || !payload.canvas_changed.is_empty()
        || !payload.graph_changed.is_empty()
        || !payload.code_changed.is_empty()
    {
        let _ = app.emit("vault-changed", payload);
    }
    (note_dirty, code_dirty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_and_noise_files_are_filtered() {
        assert!(is_temp_or_noise_file("src/.Foo.java.easyide-tmp.1234.1"));
        assert!(is_temp_or_noise_file("docs/~$report.docx"));
        assert!(is_temp_or_noise_file(".DS_Store"));
        assert!(is_temp_or_noise_file("src/Main.java.swp"));
        assert!(!is_temp_or_noise_file("src/Main.java"));
        assert!(!is_temp_or_noise_file(".gitignore"));
    }
}
