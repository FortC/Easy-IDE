//! 本地 IDE 自动化桥接（Local Automation Bridge）：
//! - 仅监听 `127.0.0.1:0`（OS 分配随机回环端口，多开窗口互不冲突），外部网络不可达；
//! - 每个实例启动时生成 256-bit 随机 Bearer 令牌，登记到 `<配置目录>/instances/<pid>.json`；
//! - 退出时自动摘除实例登记文件；客户端发现实例时自动探测 PID 存活并清理异常退出残留；
//! - 严格遵守 EasyIDE 安全红线：所有文件操作走 `safe_join` / `ensure_writable_in_vault`，
//!   拒绝写 `.easyide/recipes/` / `actions.json` / `run-configs.json`，命令强制过 `is_dangerous` 硬拦截；
//! - 支持两类调用：
//!   1) Rust 侧直达（利用已预热的内存代码/笔记索引、安全文件操作、项目探测、进程查询、窗口置顶）；
//!   2) 前端 UI 往返（打开文件并跳行、读取编辑器/控制台上下文、弹通知、刷新文件树、触发热构建与运行配置）。

use crate::code_index::engine::parallel_text_search;
use crate::config;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// 单行 RPC 请求最大长度（2 MB，防异常客户端耗尽内存）
const MAX_REQ_BYTES: usize = 2 * 1024 * 1024;
/// 前端 UI 往返超时（秒）
const UI_ROUNDTRIP_TIMEOUT_SECS: u64 = 12;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct InstanceRecord {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub version: String,
    pub workspace: Option<String>,
    pub started_at: String,
}

#[derive(Serialize, Deserialize, Debug)]
struct BridgeRequest {
    token: String,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct BridgeResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
struct FrontendBridgeEvent {
    req_id: u64,
    method: String,
    params: Value,
}

#[derive(Serialize, Clone, Debug)]
pub struct AutomationInfo {
    pub enabled: bool,
    pub running: bool,
    pub pid: u32,
    pub port: u16,
    pub instance_file: String,
    pub cli_exe_path: String,
    pub cli_found: bool,
    pub cli_in_path: bool,
    pub mcp_config_json: String,
}

struct BridgeRuntime {
    stop_flag: std::sync::Arc<AtomicBool>,
    record: InstanceRecord,
    record_path: PathBuf,
}

static RUNTIME: Mutex<Option<BridgeRuntime>> = Mutex::new(None);
static UI_REQ_SEQ: AtomicU64 = AtomicU64::new(1);
static UI_WAITERS: Mutex<Option<HashMap<u64, mpsc::Sender<Result<Value, String>>>>> =
    Mutex::new(None);

fn instances_dir(config_dir: &Path) -> PathBuf {
    let dir = config_dir.join("instances");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn instance_file_path(config_dir: &Path, pid: u32) -> PathBuf {
    instances_dir(config_dir).join(format!("{}.json", pid))
}

fn new_random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// 常量时间字节比较（防令牌时序侧信道）
pub(crate) fn ct_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn norm_path_key(p: &str) -> String {
    let s = p.trim().replace('\\', "/");
    let s = s.trim_end_matches('/');
    #[cfg(windows)]
    {
        s.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.to_string()
    }
}

/// 启动本地自动化桥接监听线程（幂等：已启动则直接返回）
pub fn start(app: AppHandle) -> Result<u16, String> {
    {
        let guard = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(rt) = guard.as_ref() {
            return Ok(rt.record.port);
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定本地自动化桥接端口失败：{}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取桥接端口失败：{}", e))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("配置桥接非阻塞模式失败：{}", e))?;

    let cfg_dir = config::config_dir(&app);
    let pid = std::process::id();
    let token = new_random_token();
    let workspace = app
        .state::<AppState>()
        .lock_vault()
        .as_ref()
        .map(|vc| vc.root.to_string_lossy().to_string());
    let record = InstanceRecord {
        pid,
        port,
        token: token.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        workspace,
        started_at: chrono::Local::now().to_rfc3339(),
    };
    let record_path = instance_file_path(&cfg_dir, pid);
    if let Ok(bytes) = serde_json::to_vec_pretty(&record) {
        config::atomic_write(&record_path, &bytes);
    }

    let stop_flag = std::sync::Arc::new(AtomicBool::new(false));
    {
        let mut guard = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        *guard = Some(BridgeRuntime {
            stop_flag: stop_flag.clone(),
            record,
            record_path,
        });
    }

    let bg_app = app.clone();
    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _addr)) => {
                    let app_c = bg_app.clone();
                    let tok_c = token.clone();
                    std::thread::spawn(move || {
                        handle_connection(stream, &app_c, &tok_c, port);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
        }
    });

    Ok(port)
}

/// 停止本地自动化桥接并删除实例登记文件（幂等，应用退出钩子调用）
pub fn stop() {
    let removed = {
        let mut guard = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        guard.take()
    };
    if let Some(rt) = removed {
        rt.stop_flag.store(true, Ordering::Release);
        let _ = std::fs::remove_file(&rt.record_path);
    }
    // 解除所有未决前端等待，防止退出挂起
    let mut waiters = UI_WAITERS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(map) = waiters.as_mut() {
        for (_, tx) in map.drain() {
            let _ = tx.send(Err("EasyIDE 已关闭".into()));
        }
    }
}

/// 切换/关闭工作区时实时更新 `<pid>.json` 中的 workspace 字段，方便 CLI 自动路由
pub fn update_workspace(workspace: Option<&str>) {
    let mut guard = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(rt) = guard.as_mut() else { return };
    rt.record.workspace = workspace.map(|s| s.to_string());
    if let Ok(bytes) = serde_json::to_vec_pretty(&rt.record) {
        config::atomic_write(&rt.record_path, &bytes);
    }
}

fn handle_connection(mut stream: TcpStream, app: &AppHandle, expected_token: &str, port: u16) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut line = String::new();
    {
        let reader = BufReader::new(stream.try_clone().unwrap_or_else(|_| {
            // 克隆失败不会出现于正常回环套接字，直接退出
            panic!("clone tcp stream failed")
        }));
        let mut limited = std::io::Read::take(reader, MAX_REQ_BYTES as u64);
        if limited.read_line(&mut line).is_err() || line.trim().is_empty() {
            return;
        }
    }

    let resp = match serde_json::from_str::<BridgeRequest>(line.trim()) {
        Err(e) => BridgeResponse {
            ok: false,
            result: None,
            error: Some(format!("请求 JSON 格式错误：{}", e)),
        },
        Ok(req) => {
            if !ct_eq(&req.token, expected_token) {
                BridgeResponse {
                    ok: false,
                    result: None,
                    error: Some("鉴权失败：无效的桥接令牌".into()),
                }
            } else {
                match dispatch_method(app, &req.method, req.params, port) {
                    Ok(v) => BridgeResponse {
                        ok: true,
                        result: Some(v),
                        error: None,
                    },
                    Err(e) => BridgeResponse {
                        ok: false,
                        result: None,
                        error: Some(e),
                    },
                }
            }
        }
    };

    if let Ok(mut out) = serde_json::to_string(&resp) {
        out.push('\n');
        let _ = stream.write_all(out.as_bytes());
        let _ = stream.flush();
    }
}

fn dispatch_method(
    app: &AppHandle,
    method: &str,
    params: Value,
    port: u16,
) -> Result<Value, String> {
    let state = app.state::<AppState>();
    match method {
        "ping" => {
            let ws = state
                .lock_vault()
                .as_ref()
                .map(|vc| vc.root.to_string_lossy().to_string());
            Ok(json!({
                "pid": std::process::id(),
                "version": env!("CARGO_PKG_VERSION"),
                "port": port,
                "workspace": ws,
            }))
        }
        "status" => {
            let (ws, note_count, file_count, symbol_files) = {
                let guard = state.lock_vault();
                match guard.as_ref() {
                    Some(vc) => (
                        Some(vc.root.to_string_lossy().to_string()),
                        vc.engine.notes.len(),
                        vc.code_engine.files.len(),
                        vc.code_engine.symbols.len(),
                    ),
                    None => (None, 0, 0, 0),
                }
            };
            let running = crate::commands::agent::agent_list_running();
            Ok(json!({
                "pid": std::process::id(),
                "version": env!("CARGO_PKG_VERSION"),
                "port": port,
                "workspace": ws,
                "indexed_notes": note_count,
                "indexed_files": file_count,
                "indexed_symbol_files": symbol_files,
                "running_processes": running,
            }))
        }
        "window.focus" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
                Ok(json!({ "focused": true }))
            } else {
                Err("主窗口不可用".into())
            }
        }
        "search.files" => {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50) as usize;
            let guard = state.lock_vault();
            let vc = guard.as_ref().ok_or("尚未打开工作区")?;
            let hits = vc.code_engine.search_files(&query, limit);
            serde_json::to_value(hits).map_err(|e| e.to_string())
        }
        "search.symbols" => {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50) as usize;
            let kinds: Option<Vec<String>> = params
                .get("kinds")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty());
            let guard = state.lock_vault();
            let vc = guard.as_ref().ok_or("尚未打开工作区")?;
            let hits = vc
                .code_engine
                .search_symbols(&query, kinds.as_deref(), limit);
            serde_json::to_value(hits).map_err(|e| e.to_string())
        }
        "search.outline" => {
            let path = params
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("缺少 path 参数")?;
            let norm = path.replace('\\', "/");
            let guard = state.lock_vault();
            let vc = guard.as_ref().ok_or("尚未打开工作区")?;
            let syms = vc.code_engine.file_symbols(&norm);
            serde_json::to_value(syms).map_err(|e| e.to_string())
        }
        "search.text" => {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let case_sensitive = params
                .get("case_sensitive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;
            let (root, candidates) = {
                let guard = state.lock_vault();
                let vc = guard.as_ref().ok_or("尚未打开工作区")?;
                (vc.root.clone(), vc.code_engine.search_candidates())
            };
            let hits = parallel_text_search(&root, &candidates, &query, case_sensitive, limit);
            serde_json::to_value(hits).map_err(|e| e.to_string())
        }
        "project.detect" => {
            let root = state.vault_root()?;
            let model = crate::project_model::detect(&root);
            serde_json::to_value(model).map_err(|e| e.to_string())
        }
        "run_config.list" => {
            let root = state.vault_root()?;
            let payload = crate::commands::run_config::load_configs_payload(&root);
            serde_json::to_value(payload).map_err(|e| e.to_string())
        }
        "recipe.list" => {
            let root = state.vault_root()?;
            let list = crate::recipe::store::list(&root);
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "command.running" => {
            let list = crate::commands::agent::agent_list_running();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "command.kill" => {
            let id = params
                .get("id")
                .and_then(|v| v.as_u64())
                .ok_or("缺少进程 id 参数")? as u32;
            let pid = crate::commands::agent::agent_list_running()
                .into_iter()
                .find(|p| p.id == id)
                .map(|p| p.pid);
            if let Some(pid) = pid {
                let _ = crate::toolchain::hidden_new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .output();
                Ok(json!({ "id": id, "pid": pid, "killed": true }))
            } else {
                Err(format!("未找到运行中的进程 id={}", id))
            }
        }
        "file.read" => {
            let root = state.vault_root()?;
            let path = params
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("缺少 path 参数")?;
            let full = crate::state::safe_join(&root, path).map_err(|e| e.to_string())?;
            let text = std::fs::read_to_string(&full).map_err(|e| format!("读取失败：{}", e))?;
            Ok(json!({ "path": path.replace('\\', "/"), "content": text }))
        }
        "file.write" => {
            let root = state.vault_root()?;
            let path = params
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("缺少 path 参数")?;
            let content = params
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or("缺少 content 参数")?;
            let full =
                crate::state::ensure_writable_in_vault(&root, path).map_err(|e| e.to_string())?;
            config::atomic_write_checked(&full, content.as_bytes())?;
            Ok(json!({ "path": path.replace('\\', "/"), "bytes": content.len() }))
        }
        // 其余方法统一转发至前端 UI 桥接执行（操作编辑器标签、控制台、热构建、运行配置、通知等）
        "ide.context"
        | "editor.open"
        | "editor.reload"
        | "editor.save"
        | "ide.notify"
        | "ide.refresh"
        | "ide.view"
        | "ide.vault.open"
        | "ide.console.tail"
        | "ide.console.problems"
        | "ide.console.clear"
        | "ide.run_config.execute"
        | "ide.recipe.run"
        | "ide.hot_reload"
        | "ide.ai.ask" => relay_to_frontend(app, method, params),
        other => Err(format!("未知的自动化方法：{}", other)),
    }
}

fn relay_to_frontend(app: &AppHandle, method: &str, params: Value) -> Result<Value, String> {
    let req_id = UI_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::channel::<Result<Value, String>>();
    {
        let mut guard = UI_WAITERS.lock().unwrap_or_else(|p| p.into_inner());
        guard.get_or_insert_with(HashMap::new).insert(req_id, tx);
    }
    if let Err(e) = app.emit(
        "cli-bridge-req",
        FrontendBridgeEvent {
            req_id,
            method: method.to_string(),
            params,
        },
    ) {
        let mut guard = UI_WAITERS.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(m) = guard.as_mut() {
            m.remove(&req_id);
        }
        return Err(format!("向前端投递指令失败：{}", e));
    }

    match rx.recv_timeout(Duration::from_secs(UI_ROUNDTRIP_TIMEOUT_SECS)) {
        Ok(res) => res,
        Err(_) => {
            let mut guard = UI_WAITERS.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(m) = guard.as_mut() {
                m.remove(&req_id);
            }
            Err(format!("等待 EasyIDE 界面响应超时（{}s）：{}", UI_ROUNDTRIP_TIMEOUT_SECS, method))
        }
    }
}

// ---------------- 客户端发现与 RPC 调用（供 easyide-cli 与 MCP 使用） ----------------

/// 列出当前机器上所有存活的 EasyIDE 实例，同时自动清理已退出进程的过期登记文件
pub fn list_live_instances() -> Vec<InstanceRecord> {
    list_live_instances_in(&config::config_dir_standalone())
}

pub fn list_live_instances_in(config_dir: &Path) -> Vec<InstanceRecord> {
    let dir = instances_dir(config_dir);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else {
            let _ = std::fs::remove_file(&p);
            continue;
        };
        let Ok(rec) = serde_json::from_slice::<InstanceRecord>(&bytes) else {
            let _ = std::fs::remove_file(&p);
            continue;
        };
        if crate::commands::agent::process_alive(rec.pid) {
            out.push(rec);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
    out.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    out
}

/// 按 `--pid` 或 `--workspace` 自动匹配目标运行实例
pub fn select_instance(
    instances: &[InstanceRecord],
    pid: Option<u32>,
    workspace: Option<&Path>,
) -> Result<InstanceRecord, String> {
    if instances.is_empty() {
        return Err("未检测到正在运行的 EasyIDE 实例（请先启动 EasyIDE，或在设置中确认已开启本地自动化桥接）".into());
    }
    if let Some(p) = pid {
        return instances
            .iter()
            .find(|i| i.pid == p)
            .cloned()
            .ok_or_else(|| format!("未找到 PID={} 的运行中 EasyIDE 实例", p));
    }
    if let Some(ws) = workspace {
        let target = norm_path_key(&ws.to_string_lossy());
        // 1) 精确匹配
        if let Some(hit) = instances.iter().find(|i| {
            i.workspace
                .as_deref()
                .is_some_and(|w| norm_path_key(w) == target)
        }) {
            return Ok(hit.clone());
        }
        // 2) 子目录匹配（当前目录位于某个已打开工作区内）
        if let Some(hit) = instances.iter().find(|i| {
            i.workspace.as_deref().is_some_and(|w| {
                let wk = norm_path_key(w);
                !wk.is_empty() && target.starts_with(&format!("{}/", wk))
            })
        }) {
            return Ok(hit.clone());
        }
    }
    if instances.len() == 1 {
        return Ok(instances[0].clone());
    }
    let summary: Vec<String> = instances
        .iter()
        .map(|i| format!("PID {} ({})", i.pid, i.workspace.as_deref().unwrap_or("未打开工作区")))
        .collect();
    Err(format!(
        "检测到多个运行中的 EasyIDE 实例，请通过 --pid 或 --workspace 指定目标：{}",
        summary.join("；")
    ))
}

/// 向运行中的 EasyIDE 实例发起一次同步 JSON-Line RPC 调用
pub fn call_instance(
    inst: &InstanceRecord,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let addr = format!("127.0.0.1:{}", inst.port);
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|e| format!("无效地址：{}", e))?,
        Duration::from_secs(3),
    )
    .map_err(|e| format!("连接 EasyIDE 实例（PID {}，端口 {}）失败：{}", inst.pid, inst.port, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = BridgeRequest {
        token: inst.token.clone(),
        method: method.to_string(),
        params,
    };
    let mut line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .map_err(|e| format!("发送指令失败：{}", e))?;
    stream.flush().map_err(|e| format!("发送指令失败：{}", e))?;

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader
        .read_line(&mut resp_line)
        .map_err(|e| format!("读取 EasyIDE 响应失败：{}", e))?;
    let resp: BridgeResponse = serde_json::from_str(resp_line.trim())
        .map_err(|e| format!("解析 EasyIDE 响应失败：{}", e))?;
    if resp.ok {
        Ok(resp.result.unwrap_or(Value::Null))
    } else {
        Err(resp.error.unwrap_or_else(|| "EasyIDE 返回未知错误".into()))
    }
}

// ---------------- CLI 可执行定位与用户 PATH 管理 ----------------

/// 定位与当前程序同目录的 `easyide-cli` 可执行文件
pub fn locate_cli_binary() -> (PathBuf, bool) {
    let cli_name = if cfg!(windows) {
        "easyide-cli.exe"
    } else {
        "easyide-cli"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(cli_name);
            if sibling.is_file() {
                return (sibling, true);
            }
            // 开发模式（cargo target/debug/easyide.exe）同样在同目录
            return (sibling, false);
        }
    }
    (PathBuf::from(cli_name), false)
}

/// 检查指定目录是否已在当前用户 PATH 中
pub fn is_dir_in_user_path(dir: &Path) -> bool {
    let target = norm_path_key(&dir.to_string_lossy());
    #[cfg(windows)]
    {
        if let Ok(raw) = read_hkcu_path() {
            return raw
                .split(';')
                .any(|seg| !seg.trim().is_empty() && norm_path_key(seg) == target);
        }
    }
    std::env::var("PATH")
        .unwrap_or_default()
        .split(if cfg!(windows) { ';' } else { ':' })
        .any(|seg| !seg.trim().is_empty() && norm_path_key(seg) == target)
}

#[cfg(windows)]
fn read_hkcu_path() -> Result<String, String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu
        .open_subkey("Environment")
        .map_err(|e| format!("读取用户环境变量失败：{}", e))?;
    Ok(env.get_value::<String, _>("Path").unwrap_or_default())
}

#[cfg(windows)]
fn write_hkcu_path(new_path: &str) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
    use winreg::{RegKey, RegValue};
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (env, _) = hkcu
        .create_subkey_with_flags("Environment", KEY_WRITE)
        .map_err(|e| format!("打开用户环境变量失败：{}", e))?;
    // 使用 REG_EXPAND_SZ 保留 %USERPROFILE% 等现有变量展开能力
    let mut wide: Vec<u16> = new_path.encode_utf16().collect();
    wide.push(0);
    let bytes: Vec<u8> = wide.iter().flat_map(|w| w.to_le_bytes()).collect();
    env.set_raw_value(
        "Path",
        &RegValue {
            bytes,
            vtype: winreg::enums::RegType::REG_EXPAND_SZ,
        },
    )
    .map_err(|e| format!("写入用户 PATH 失败：{}", e))?;

    // 广播 WM_SETTINGCHANGE，让新开终端立即生效（无需注销重启）
    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: *const u16,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }
    const HWND_BROADCAST: isize = 0xffff;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    let env_w: Vec<u16> = "Environment\0".encode_utf16().collect();
    let mut res: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            env_w.as_ptr(),
            SMTO_ABORTIFHUNG,
            1000,
            &mut res,
        );
    }
    Ok(())
}

/// 将 CLI 所在目录写入/移出当前用户 PATH（免管理员权限）
pub fn manage_user_path(dir: &Path, install: bool) -> Result<(bool, String), String> {
    #[cfg(windows)]
    {
        let dir_str = dir.to_string_lossy().trim_end_matches('\\').to_string();
        let target = norm_path_key(&dir_str);
        let raw = read_hkcu_path().unwrap_or_default();
        let mut parts: Vec<String> = raw
            .split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let exists = parts.iter().any(|s| norm_path_key(s) == target);
        if install {
            if exists {
                return Ok((true, format!("目录已在用户 PATH 中：{}", dir_str)));
            }
            parts.push(dir_str.clone());
            write_hkcu_path(&parts.join(";"))?;
            Ok((
                true,
                format!("已将 {} 加入用户 PATH，新开终端即可直接运行 easyide-cli", dir_str),
            ))
        } else {
            if !exists {
                return Ok((false, "用户 PATH 中未包含该目录".into()));
            }
            parts.retain(|s| norm_path_key(s) != target);
            write_hkcu_path(&parts.join(";"))?;
            Ok((false, format!("已从用户 PATH 移除 {}", dir_str)))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, install);
        Err("当前系统请将 easyide-cli 所在目录手动添加到 ~/.bashrc 或 ~/.zshrc 的 PATH 中".into())
    }
}

pub fn build_mcp_config_snippet(cli_path: &Path, in_path: bool) -> String {
    let cmd = if in_path {
        "easyide-cli".to_string()
    } else {
        cli_path.to_string_lossy().to_string()
    };
    serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "easyide": {
                "command": cmd,
                "args": ["mcp", "serve"]
            }
        }
    }))
    .unwrap_or_default()
}

// ---------------- Tauri Commands ----------------

/// 前端回传 `cli-bridge-req` 的执行结果
#[tauri::command]
pub fn cli_bridge_reply(
    req_id: u64,
    ok: bool,
    result: Option<Value>,
    error: Option<String>,
) {
    let tx = {
        let mut guard = UI_WAITERS.lock().unwrap_or_else(|p| p.into_inner());
        guard.as_mut().and_then(|m| m.remove(&req_id))
    };
    if let Some(tx) = tx {
        let payload = if ok {
            Ok(result.unwrap_or(Value::Null))
        } else {
            Err(error.unwrap_or_else(|| "前端执行失败".into()))
        };
        let _ = tx.send(payload);
    }
}

/// 查询本地自动化桥接状态与 CLI 接入信息（设置面板用）
#[tauri::command]
pub fn automation_info(app: AppHandle) -> AutomationInfo {
    let settings = config::load_settings(&app);
    let (running, port, instance_file) = {
        let guard = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        match guard.as_ref() {
            Some(rt) => (
                true,
                rt.record.port,
                rt.record_path.to_string_lossy().to_string(),
            ),
            None => (false, 0, String::new()),
        }
    };
    let (cli_exe, cli_found) = locate_cli_binary();
    let cli_in_path = cli_exe
        .parent()
        .map(is_dir_in_user_path)
        .unwrap_or(false);
    let mcp_config_json = build_mcp_config_snippet(&cli_exe, cli_in_path);
    AutomationInfo {
        enabled: settings.automation_bridge_enabled,
        running,
        pid: std::process::id(),
        port,
        instance_file,
        cli_exe_path: cli_exe.to_string_lossy().to_string(),
        cli_found,
        cli_in_path,
        mcp_config_json,
    }
}

/// 热启停本地自动化桥接（免重启生效并持久化）
#[tauri::command]
pub fn automation_set_enabled(app: AppHandle, enabled: bool) -> Result<AutomationInfo, String> {
    let mut settings = config::load_settings(&app);
    settings.automation_bridge_enabled = enabled;
    config::save_settings(&app, &settings);
    if enabled {
        start(app.clone())?;
    } else {
        stop();
    }
    Ok(automation_info(app))
}

/// 管理用户 PATH 中的 easyide-cli 注册状态
#[tauri::command]
pub fn cli_path_manage(action: String) -> Result<Value, String> {
    let (cli_exe, cli_found) = locate_cli_binary();
    let dir = cli_exe
        .parent()
        .ok_or_else(|| "无法解析 easyide-cli 所在目录".to_string())?;
    match action.as_str() {
        "install" => {
            let (in_path, message) = manage_user_path(dir, true)?;
            Ok(json!({
                "in_path": in_path,
                "cli_found": cli_found,
                "cli_exe_path": cli_exe.to_string_lossy(),
                "message": message,
            }))
        }
        "uninstall" => {
            let (in_path, message) = manage_user_path(dir, false)?;
            Ok(json!({
                "in_path": in_path,
                "cli_found": cli_found,
                "cli_exe_path": cli_exe.to_string_lossy(),
                "message": message,
            }))
        }
        _ => Ok(json!({
            "in_path": is_dir_in_user_path(dir),
            "cli_found": cli_found,
            "cli_exe_path": cli_exe.to_string_lossy(),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_eq_matches_exact_only() {
        assert!(ct_eq("abc123", "abc123"));
        assert!(!ct_eq("abc123", "abc124"));
        assert!(!ct_eq("abc123", "abc12"));
        assert!(!ct_eq("", "a"));
        assert!(ct_eq("", ""));
    }

    #[test]
    fn select_instance_matches_pid_exact_and_subdir() {
        let list = vec![
            InstanceRecord {
                pid: 1001,
                port: 50001,
                token: "t1".into(),
                version: "0.3.1".into(),
                workspace: Some(r"E:\proj\alpha".into()),
                started_at: "2026-12-01T10:00:00Z".into(),
            },
            InstanceRecord {
                pid: 1002,
                port: 50002,
                token: "t2".into(),
                version: "0.3.1".into(),
                workspace: Some(r"E:\proj\beta".into()),
                started_at: "2026-12-01T11:00:00Z".into(),
            },
        ];
        // 指定 PID
        assert_eq!(select_instance(&list, Some(1001), None).unwrap().port, 50001);
        // 精确工作区匹配（兼容正反斜杠）
        assert_eq!(
            select_instance(&list, None, Some(Path::new("E:/proj/beta")))
                .unwrap()
                .pid,
            1002
        );
        // 子目录匹配
        assert_eq!(
            select_instance(&list, None, Some(Path::new(r"E:\proj\alpha\src\main")))
                .unwrap()
                .pid,
            1001
        );
        // 多实例且未指定目标 → 返回可读错误
        assert!(select_instance(&list, None, None).is_err());
        // 单实例兜底
        assert_eq!(
            select_instance(&list[..1], None, Some(Path::new(r"D:\other")))
                .unwrap()
                .pid,
            1001
        );
    }

    #[test]
    fn list_live_instances_sweeps_dead_pid_files() {
        let dir = std::env::temp_dir().join(format!(
            "easyide-auto-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let inst_dir = instances_dir(&dir);
        // 写入一个必然不存在的高 PID 残留文件 + 当前存活进程文件
        let dead_pid = 999_999_u32;
        let dead_rec = InstanceRecord {
            pid: dead_pid,
            port: 12345,
            token: "dead".into(),
            version: "0.3.1".into(),
            workspace: None,
            started_at: "2026-01-01T00:00:00Z".into(),
        };
        std::fs::write(
            inst_dir.join(format!("{}.json", dead_pid)),
            serde_json::to_vec(&dead_rec).unwrap(),
        )
        .unwrap();

        let cur_pid = std::process::id();
        let live_rec = InstanceRecord {
            pid: cur_pid,
            port: 23456,
            token: "live".into(),
            version: "0.3.1".into(),
            workspace: Some("E:/demo".into()),
            started_at: "2026-12-01T00:00:00Z".into(),
        };
        std::fs::write(
            inst_dir.join(format!("{}.json", cur_pid)),
            serde_json::to_vec(&live_rec).unwrap(),
        )
        .unwrap();

        let live = list_live_instances_in(&dir);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].pid, cur_pid);
        assert!(!inst_dir.join(format!("{}.json", dead_pid)).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
