//! Vault 管理命令：打开/创建/关闭/移除知识库。

use crate::code_index::engine::CodeIndexEngine;
use crate::config;
use crate::index::engine::IndexEngine;
use crate::index::model::NoteIndex;
use crate::index::watcher;
use crate::state::{AppState, VaultContext};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub fn list_vaults(app: AppHandle) -> Vec<config::VaultEntry> {
    config::load_vaults(&app)
}

/// 打开已有 vault：增量加载索引、启动文件监听。
/// 缓存加载/文件 IO 放后台线程，避免大项目首开冻结窗口。
#[tauri::command]
pub async fn open_vault(app: AppHandle, path: String) -> Result<OpenVaultResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&path);
        let meta = std::fs::metadata(&root).map_err(|e| format!("无法访问文件夹：{}", e))?;
        if !meta.is_dir() {
            return Err("所选路径不是文件夹".into());
        }
        open_vault_inner(app, root, path)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 创建新 vault（空文件夹）并打开
#[tauri::command]
pub async fn create_vault(app: AppHandle, path: String) -> Result<OpenVaultResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&path);
        if root.exists() {
            return Err("目录已存在".into());
        }
        std::fs::create_dir_all(&root).map_err(|e| format!("创建失败：{}", e))?;
        open_vault_inner(app, root, path)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 打开 vault 主流程（可在后台线程整段执行；状态经 AppHandle 取，锁不跨 await 持有）
pub(crate) fn open_vault_inner(
    app: AppHandle,
    root: PathBuf,
    path: String,
) -> Result<OpenVaultResult, String> {
    let cache_path = IndexEngine::cache_path(&config::config_dir(&app), &root);

    // 关闭旧 vault 的监听与旧工作区终端会话（避免新工作区复用旧目录的 cmd.exe）
    {
        let state = app.state::<AppState>();
        let mut guard = state.lock_vault();
        if let Some(old) = guard.as_mut() {
            if let Some(w) = old.watcher.take() {
                w.stop();
            }
            if old.root != root {
                crate::commands::terminal::kill_session();
            }
        }
        *guard = None;
    }

    // 索引：只同步加载缓存（快），磁盘增量校验放后台线程且在锁外执行，杜绝首开阻塞主线程命令
    let engine = IndexEngine::load_cache(&cache_path).unwrap_or_default();
    let code_cache_path = CodeIndexEngine::cache_path(&config::config_dir(&app), &root);
    let code_engine = CodeIndexEngine::load_cache(&code_cache_path).unwrap_or_default();

    // 文档中心项目级状态（.easyide/md-assistant.json；不存在则用默认值）
    let docs = crate::docs_hub::hub::load_state(&root);

    let watch = watcher::spawn(root.clone(), app.clone())
        .map_err(|e| format!("文件监听启动失败：{}", e))?;

    let notes = engine.all_notes();
    let mut bg_engine = engine.clone();
    let mut bg_code_engine = code_engine.clone();
    let bg_cache_path = cache_path.clone();
    let bg_code_cache_path = code_cache_path.clone();
    {
        let state = app.state::<AppState>();
        let mut guard = state.lock_vault();
        *guard = Some(VaultContext {
            root: root.clone(),
            engine,
            cache_path,
            code_engine,
            code_cache_path,
            docs,
            watcher: Some(watch),
        });
    }

    // 记录 vault 列表与最近打开
    config::touch_vault(&app, &path);
    let mut settings = config::load_settings(&app);
    settings.last_vault = Some(path.clone());
    config::save_settings(&app, &settings);

    // 同步本地自动化桥接实例的工作区路径，供 easyide-cli 自动路由到本窗口
    crate::automation::update_workspace(Some(&path));

    // 窗口标题带项目名
    if let Some(w) = app.get_webview_window("main") {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let _ = w.set_title(&format!("{} — EasyIDE", name));
    }

    // 后台：**锁外**完成全盘增量校验与落盘缓存，仅在最后毫秒级持锁回填（合并扫描期间的 watcher 更新）
    {
        let bg_app = app.clone();
        let bg_root = root.clone();
        std::thread::spawn(move || {
            bg_engine.refresh_against_disk(&bg_root);
            bg_engine.save_cache(&bg_cache_path);
            bg_code_engine.refresh_against_disk(&bg_root);
            bg_code_engine.save_cache(&bg_code_cache_path);

            let state = bg_app.state::<AppState>();
            let mut guard = match state.vault.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let Some(vc) = guard.as_mut() else { return };
            if vc.root != bg_root {
                return; // 已切换工作区，丢弃
            }
            for (k, v) in &vc.engine.notes {
                if bg_root.join(k).exists()
                    && bg_engine.notes.get(k).is_none_or(|b| v.mtime > b.mtime)
                {
                    bg_engine.notes.insert(k.clone(), v.clone());
                }
            }
            for (k, v) in &vc.code_engine.files {
                if bg_root.join(k).exists()
                    && bg_code_engine.files.get(k).is_none_or(|b| v.mtime > b.mtime)
                {
                    bg_code_engine.files.insert(k.clone(), v.clone());
                    if let Some(sym) = vc.code_engine.symbols.get(k) {
                        bg_code_engine.symbols.insert(k.clone(), sym.clone());
                    }
                }
            }
            vc.engine = bg_engine;
            vc.code_engine = bg_code_engine;
            drop(guard);
            let _ = bg_app.emit("workspace-indexed", ());
        });
    }

    Ok(OpenVaultResult { root: path, notes })
}

#[tauri::command]
pub fn close_vault(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut guard = state.lock_vault();
        if let Some(vc) = guard.as_mut() {
            if let Some(w) = vc.watcher.take() {
                w.stop();
            }
        }
        *guard = None;
    }
    crate::automation::update_workspace(None);
    crate::commands::terminal::kill_session();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title("EasyIDE");
    }
    Ok(())
}

#[tauri::command]
pub fn forget_vault(app: AppHandle, path: String) -> Result<(), String> {
    let mut vaults = config::load_vaults(&app);
    vaults.retain(|v| v.path != path);
    config::save_vaults(&app, &vaults);
    let mut settings = config::load_settings(&app);
    if settings.last_vault.as_deref() == Some(path.as_str()) {
        settings.last_vault = vaults.first().map(|v| v.path.clone());
        config::save_settings(&app, &settings);
    }
    Ok(())
}

/// 分身启动一个新的独立 EasyIDE 应用进程（参照 IDEA 多窗口独立运行模型）：
/// - 传入 `Some(dir)`：新进程直接打开该目录作为独立工作区
/// - 传入 `None`：新进程停留在欢迎页供自由选择或新建项目
pub fn spawn_new_instance(vault_path: Option<&str>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径：{}", e))?;
    let mut cmd = std::process::Command::new(&exe);
    match vault_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dir) => {
            let meta = std::fs::metadata(dir).map_err(|e| format!("无法访问目录：{}", e))?;
            if !meta.is_dir() {
                return Err("所选路径不是文件夹".into());
            }
            cmd.arg("--vault").arg(dir);
        }
        None => {
            cmd.arg("--new-window");
        }
    }
    cmd.spawn()
        .map_err(|e| format!("启动独立窗口失败：{}", e))?;
    Ok(())
}

/// 在新的独立 EasyIDE 应用窗口中打开指定目录（或空字符串/None 打开空白欢迎窗口）
#[tauri::command]
pub fn open_in_new_window(path: Option<String>) -> Result<(), String> {
    spawn_new_instance(path.as_deref())
}

/// 获取并清空本次启动的命令行目标（vault / file / picker / none）
#[tauri::command]
pub fn get_startup_target(state: State<'_, AppState>) -> crate::state::StartupTarget {
    state
        .startup_target
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .unwrap_or_default()
}

#[derive(serde::Serialize)]
pub struct OpenVaultResult {
    pub root: String,
    pub notes: Vec<NoteIndex>,
}
