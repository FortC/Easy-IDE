//! 文件监听：notify 递归监听 vault，防抖后增量更新索引并向前端推送事件。

use crate::state::{AppState, VaultContext};
use anyhow::Result;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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
        loop {
            if stop_rx.try_recv().is_ok() {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(ev) => {
                    for p in ev.paths {
                        // 尽早过滤排除目录（避免 mvn/npm 构建在 target/node_modules 下产生数万事件风暴）
                        let Ok(rel_os) = p.strip_prefix(&root) else { continue };
                        let rel = rel_os.to_string_lossy().replace('\\', "/");
                        if rel.is_empty() || is_in_excluded_dir(&rel) {
                            continue;
                        }
                        // 忽略仍存在的目录事件；已删除路径（!p.exists()）放行以清理 .gitignore 等无后缀文件索引
                        if !p.is_dir() {
                            pending.insert(p);
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if pending.is_empty() {
                        continue;
                    }
                    handle_batch(&app, &root, std::mem::take(&mut pending));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(WatcherHandle { stop: stop_tx, _watcher: watcher })
}

fn handle_batch(app: &AppHandle, root: &std::path::Path, paths: HashSet<PathBuf>) {
    let mut payload = VaultChangedPayload {
        updated: vec![],
        removed: vec![],
        canvas_changed: vec![],
        graph_changed: vec![],
        code_changed: vec![],
    };
    {
        let state = app.state::<AppState>();
        // 锁中毒不 panic：接管内部值继续用
        let mut guard = state.vault.lock().unwrap_or_else(|p| p.into_inner());
        let vc: &mut VaultContext = match guard.as_mut() {
            Some(vc) => vc,
            None => return,
        };
        if vc.root != root {
            return; // 已经切换了 vault，丢弃旧事件
        }
        for full in paths {
            let Ok(rel_os) = full.strip_prefix(root) else { continue };
            let rel = rel_os.to_string_lossy().replace('\\', "/");
            if rel.is_empty() || is_in_excluded_dir(&rel) {
                continue;
            }
            let lower = rel.to_lowercase();
            let is_md = lower.ends_with(".md") || lower.ends_with(".markdown");
            let is_canvas = lower.ends_with(".canvas");
            let is_graph = lower.ends_with(".graph");
            let is_text = vc.code_engine.is_trackable(&rel)
                || vc.code_engine.files.contains_key(&rel)
                || vc.engine.notes.contains_key(&rel);
            if !is_md && !is_canvas && !is_graph && !is_text {
                continue; // 二进制资源或无关目录变化不影响索引
            }
            if is_canvas {
                payload.canvas_changed.push(rel);
                continue;
            }
            if is_graph {
                payload.graph_changed.push(rel);
                continue;
            }
            if is_md {
                match vc.engine.update_file(root, &rel) {
                    Some(note) => payload.updated.push(note),
                    None => payload.removed.push(rel),
                }
            } else {
                // 代码/文本文件：只归代码索引管（笔记引擎不得吞非 md 文件）
                payload.code_changed.push(rel);
            }
        }
        if !payload.updated.is_empty() || !payload.removed.is_empty() {
            vc.engine.save_cache(&vc.cache_path);
        }
        let mut actual_code_changed = Vec::new();
        for rel in &payload.code_changed {
            if vc.code_engine.update_file(root, rel) {
                actual_code_changed.push(rel.clone());
            }
        }
        payload.code_changed = actual_code_changed;
        if !payload.code_changed.is_empty() {
            vc.code_engine.save_cache(&vc.code_cache_path);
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
}
