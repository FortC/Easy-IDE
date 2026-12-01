//! AI Agent 命令层：
//! - 流式对话（OpenAI 兼容 / Anthropic 双协议 SSE，事件推送增量，可取消）
//! - 命令执行（工具链环境注入、输出流事件、进程树中止、危险命令硬拦截）
//! - 会话持久化（.easyide/sessions/*.json）
//!
//! Agent 循环（工具调用→观察→继续）由前端编排，Rust 是无状态执行器 + 确认门后端。

use crate::config;
use crate::state::AppState;
use crate::toolchain;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

/// 对话附带的图片（多模态识图：粘贴截图 / 拖拽 / 选图，支持 OpenAI 与 Anthropic 双协议）
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentImage {
    #[serde(default)]
    pub name: String,
    pub mime: String,
    /// 纯 base64 编码（不含 data:...;base64, 前缀）
    pub data: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct AgentMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<AgentImage>,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct AgentEvent {
    pub id: u64,
    pub text: String,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct AgentErrorEvent {
    pub id: u64,
    pub error: String,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct ConsoleLine {
    pub id: u32,
    pub line: String,
    pub stderr: bool,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct ConsoleExit {
    pub id: u32,
    pub code: Option<i32>,
}

static STREAM_SEQ: AtomicU64 = AtomicU64::new(1);
static CMD_SEQ: AtomicU64 = AtomicU64::new(1);

/// 进行中的流式请求取消标记
static CANCELS: Mutex<Option<HashMap<u64, Arc<AtomicBool>>>> = Mutex::new(None);
/// 进行中的命令：cmd_id -> 系统进程 pid（中止用 taskkill 进程树，不持进程句柄，避免与 wait 抢锁）
static LIVE_PIDS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

fn insert_cancel(id: u64, flag: Arc<AtomicBool>) {
    // 锁中毒不 panic：接管内部值继续用（下同）
    CANCELS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id, flag);
}

fn remove_cancel(id: u64) {
    let mut guard = CANCELS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(map) = guard.as_mut() {
        map.remove(&id);
    }
}

fn cancel_stream(id: u64) {
    let guard = CANCELS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(map) = guard.as_ref() {
        if let Some(flag) = map.get(&id) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

fn insert_pid(cmd_id: u32, pid: u32) {
    LIVE_PIDS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(cmd_id, pid);
}

fn remove_pid(cmd_id: u32) {
    let mut guard = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(map) = guard.as_mut() {
        map.remove(&cmd_id);
    }
}

fn pid_of(cmd_id: u32) -> Option<u32> {
    let guard = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner());
    guard.as_ref()?.get(&cmd_id).copied()
}

/// 终止单个进程树（Windows：taskkill /PID x /T /F，避免 mvn→java 等孙进程残留）。
/// 进程已退出时 taskkill 会失败：静默 + 日志，绝不向调用方报错打断 UI。
/// 走 `toolchain::hidden` 隐藏窗口 —— 否则每点一次「停止」就弹一个黑窗。
fn kill_process_tree(pid: u32) {
    match crate::toolchain::hidden_new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output()
    {
        Ok(out) if out.status.success() => {}
        Ok(out) => eprintln!(
            "[清理] taskkill PID {} 未成功（进程可能已退出）：{}",
            pid,
            crate::toolchain::decode_console_bytes(&out.stderr).trim()
        ),
        Err(e) => eprintln!("[清理] taskkill PID {} 执行失败：{}", pid, e),
    }
}

/// 退出清理入口：取出并清空 PID 登记表，逐个杀掉进程树。
/// 幂等：重复调用安全（第二次为空操作）；taskkill 在锁外执行，不阻塞登记/移除。
pub fn kill_all_tracked() {
    kill_all_tracked_with(kill_process_tree);
}

/// 可注入杀进程动作的实现，便于单元测试（真实入口见 [`kill_all_tracked`]）
fn kill_all_tracked_with(mut kill: impl FnMut(u32)) {
    let pids: Vec<u32> = {
        let mut guard = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner());
        match guard.as_mut() {
            Some(map) => map.drain().map(|(_, pid)| pid).collect(),
            None => Vec::new(),
        }
    };
    for pid in pids {
        kill(pid);
    }
}

/// 危险命令硬拦截（确认门之外的第二道防线；前端已确认的命令与配方快速通道都过这里）。
/// 按「命令行首词 + 参数组合」匹配，不做事宽泛子串匹配（`mvn -Dformat=...`、`gradle formatCheck`
/// 等正常命令不再被 `format ` 之类子串误伤）；`&`/`&&`/`||`/`|`/`;` 连接的多段命令逐段检查，
/// `cmd /C`、`bash -c`、`powershell -Command` 的内层脚本递归解析。
pub(crate) fn is_dangerous(command: &str) -> Option<&'static str> {
    for seg in split_segments(command) {
        if let Some(why) = segment_dangerous(seg) {
            return Some(why);
        }
    }
    None
}

/// 按 shell 连接符与换行切分命令段（只在 ASCII 分隔符处切，UTF-8 多字节不受影响）
fn split_segments(command: &str) -> Vec<&str> {
    let mut segs = Vec::new();
    let bytes = command.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'&' || c == b'|' || c == b';' || c == b'\n' || c == b'\r' {
            segs.push(&command[start..i]);
            // && / || / \r\n 视作单个连接符
            if ((c == b'&' || c == b'|') && i + 1 < bytes.len() && bytes[i + 1] == c)
                || (c == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n')
            {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
            continue;
        }
        i += 1;
    }
    segs.push(&command[start..]);
    segs
}

/// 展开 Windows 连写斜杠开关（如 `/s/q` → `["/s", "/q"]`、`/f/im` → `["/f", "/im"]`）
fn expand_win_flags(args: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for &a in args {
        if a.starts_with('/') && a[1..].contains('/') && !a.to_ascii_lowercase().starts_with("/w:") {
            let parts: Vec<&str> = a.split('/').filter(|p| !p.is_empty()).collect();
            if !parts.is_empty()
                && parts
                    .iter()
                    .all(|p| p.len() <= 3 && p.chars().all(|c| c.is_ascii_alphanumeric()))
            {
                for p in parts {
                    out.push(format!("/{}", p));
                }
                continue;
            }
        }
        out.push(a.to_string());
    }
    out
}

/// PowerShell 递归删除开关判定（支持 `-Recurse` / `-r` 等缩写前缀）
fn ps_has_recurse(args: &[&str]) -> bool {
    args.iter().any(|a| {
        let l = a.to_ascii_lowercase();
        l == "-r" || l == "-rec" || l.starts_with("-recurse")
    })
}

/// 单段命令判定：首词（去目录/扩展名）→ 危险程序 + 参数组合规则
fn segment_dangerous(segment: &str) -> Option<&'static str> {
    let seg = segment
        .trim()
        .trim_start_matches(['@', '('])
        .trim_end_matches(')')
        .trim();
    if seg.is_empty() {
        return None;
    }
    let (first, rest) = split_first_token(seg);
    let prog = program_name(first);
    let args: Vec<&str> = rest.split_whitespace().collect();
    let win_args = expand_win_flags(&args);
    match prog.as_str() {
        // rm：Unix `-rf` 组合，或 PowerShell `rm -Recurse`
        "rm" => (rm_recursive_force(&args) || ps_has_recurse(&args)).then_some("递归强制删除"),
        // PowerShell Remove-Item / ri
        "remove-item" | "ri" => ps_has_recurse(&args).then_some("递归删除目录/文件"),
        // rd / rmdir：带 /s（含 /s/q 连写）或 -r/-Recurse 递归删除
        "rd" | "rmdir" => (win_args
            .iter()
            .any(|a| a.eq_ignore_ascii_case("/s") || a == "-r" || a == "--recursive")
            || ps_has_recurse(&args))
        .then_some("递归删除目录"),
        // del / erase：递归静默删除（/s + /q 或 /s + /f）或 PowerShell -Recurse
        "del" | "erase" => {
            let has = |flag: &str| win_args.iter().any(|a| a.eq_ignore_ascii_case(flag));
            ((has("/s") && (has("/q") || has("/f"))) || ps_has_recurse(&args))
                .then_some("递归强制删除")
        }
        "format" | "format-volume" | "clear-disk" => Some("格式化/清空磁盘"),
        s if s.starts_with("mkfs") => Some("格式化文件系统"),
        // reg：delete / add 子命令（query/save 等只读子命令放行）
        "reg" => match args.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("delete") => Some("删除注册表项"),
            Some("add") => Some("写注册表"),
            _ => None,
        },
        "shutdown" | "stop-computer" | "restart-computer" => Some("关机/重启"),
        "taskkill" => win_args
            .iter()
            .any(|a| a.eq_ignore_ascii_case("/f"))
            .then_some("强制结束进程"),
        "diskpart" => Some("磁盘分区"),
        // cipher：/w（含 /w:<目录>）擦除磁盘数据
        "cipher" => win_args
            .iter()
            .any(|a| {
                let l = a.to_ascii_lowercase();
                l == "/w" || l.starts_with("/w:")
            })
            .then_some("擦除磁盘数据"),
        "iex" | "invoke-expression" => Some("动态执行任意脚本"),
        // powershell / pwsh：编码执行脚本；-Command 内层递归
        "powershell" | "pwsh" => {
            if args.iter().any(|a| {
                let l = a.to_ascii_lowercase();
                l == "-e" || l == "-enc" || l == "-ec" || l.starts_with("-encodedcommand")
            }) {
                Some("编码执行脚本")
            } else {
                recurse_after_flag(rest, &["-command", "-c"])
            }
        }
        // cmd /C、bash -c 等：取内层脚本递归判定
        "cmd" => recurse_after_flag(rest, &["/c", "/k"]),
        "bash" | "sh" | "zsh" => recurse_after_flag(rest, &["-c"]),
        _ => None,
    }
}

/// 取执行旗标之后的内层脚本递归判定（如 `cmd /C del /f /s /q x` 的内层）
fn recurse_after_flag(rest: &str, flags: &[&str]) -> Option<&'static str> {
    let lower = rest.to_ascii_lowercase();
    for flag in flags {
        if let Some(idx) = find_flag(&lower, flag) {
            let inner = rest[idx + flag.len()..].trim().trim_matches('"').trim();
            if !inner.is_empty() {
                return is_dangerous(inner);
            }
        }
    }
    None
}

/// 在小写串中找独立词边界出现的旗标位置（兼容 Windows `cmd /c"..."` 紧邻引号/括号写法）
fn find_flag(hay_lower: &str, flag: &str) -> Option<usize> {
    let bytes = hay_lower.as_bytes();
    let mut from = 0;
    while let Some(rel) = hay_lower[from..].find(flag) {
        let idx = from + rel;
        let after = idx + flag.len();
        let before_ok = idx == 0 || bytes[idx - 1].is_ascii_whitespace();
        let after_ok = after >= bytes.len()
            || bytes[after].is_ascii_whitespace()
            || bytes[after] == b'"'
            || bytes[after] == b'(';
        if before_ok && after_ok {
            return Some(idx);
        }
        from = after;
    }
    None
}

/// rm 参数组合：递归 + 强制才算"递归强制删除"（单 -r 或单 -f 不拦）
fn rm_recursive_force(args: &[&str]) -> bool {
    let mut recursive = false;
    let mut force = false;
    for a in args {
        let arg = a.trim();
        if arg == "--" {
            break; // 之后是路径参数
        }
        if arg == "--recursive" {
            recursive = true;
        } else if arg == "--force" {
            force = true;
        } else if arg.len() > 1 && arg.starts_with('-') && !arg.starts_with("--") {
            // 短选项簇：-rf / -fr / -Rfv 等
            for c in arg[1..].chars() {
                match c {
                    'r' | 'R' => recursive = true,
                    'f' | 'F' => force = true,
                    _ => {}
                }
            }
        }
        if recursive && force {
            return true;
        }
    }
    recursive && force
}

/// 命令行首 token（支持引号包住的带空格路径），返回 (首词, 其余)
fn split_first_token(seg: &str) -> (&str, &str) {
    let s = seg.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        let first = &rest[..end];
        let remaining = rest.get(end + 1..).unwrap_or("").trim_start();
        (first, remaining)
    } else {
        match s.find(char::is_whitespace) {
            Some(idx) => (&s[..idx], s[idx..].trim_start()),
            None => (s, ""),
        }
    }
}

/// 程序名归一：去目录、去可执行扩展名、小写
fn program_name(token: &str) -> String {
    let base = token.rsplit(['\\', '/']).next().unwrap_or(token);
    let lower = base.to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com", ".ps1"] {
        if let Some(stripped) = lower.strip_suffix(ext) {
            return stripped.to_string();
        }
    }
    lower
}

// ---------------- 流式对话 ----------------

/// 清洗、合并连续同角色消息（Anthropic 严格要求 user/assistant 交替），并按协议编码图片块。
fn build_provider_history(messages: &[AgentMessage], anthropic: bool) -> Vec<Value> {
    // 1) 过滤空消息并合并连续同角色消息
    let mut merged: Vec<AgentMessage> = Vec::new();
    for m in messages.iter().filter(|m| {
        (m.role == "user" || m.role == "assistant")
            && (!m.content.trim().is_empty() || !m.images.is_empty())
    }) {
        if let Some(last) = merged.last_mut() {
            if last.role == m.role {
                if !m.content.trim().is_empty() {
                    if !last.content.trim().is_empty() {
                        last.content.push_str("\n\n");
                    }
                    last.content.push_str(&m.content);
                }
                last.images.extend(m.images.iter().cloned());
                continue;
            }
        }
        merged.push(m.clone());
    }

    // 2) 转换为 Anthropic 或 OpenAI 兼容 JSON（无图片保持纯字符串 content，兼容所有中转与本地模型）
    merged
        .into_iter()
        .map(|m| {
            if m.images.is_empty() {
                return json!({ "role": m.role, "content": m.content });
            }
            if anthropic {
                let mut blocks: Vec<Value> = Vec::with_capacity(m.images.len() + 1);
                for img in &m.images {
                    let mime = if img.mime.trim().is_empty() {
                        "image/png"
                    } else {
                        img.mime.trim()
                    };
                    if !img.data.trim().is_empty() {
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": mime,
                                "data": img.data.trim(),
                            }
                        }));
                    }
                }
                let txt = if m.content.trim().is_empty() {
                    "请查看附带的图片并结合上下文回答。"
                } else {
                    m.content.as_str()
                };
                blocks.push(json!({ "type": "text", "text": txt }));
                json!({ "role": m.role, "content": blocks })
            } else {
                let mut parts: Vec<Value> = Vec::with_capacity(m.images.len() + 1);
                let txt = if m.content.trim().is_empty() {
                    "请查看附带的图片并结合上下文回答。"
                } else {
                    m.content.as_str()
                };
                parts.push(json!({ "type": "text", "text": txt }));
                for img in &m.images {
                    let mime = if img.mime.trim().is_empty() {
                        "image/png"
                    } else {
                        img.mime.trim()
                    };
                    if !img.data.trim().is_empty() {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": {
                                "url": format!("data:{};base64,{}", mime, img.data.trim())
                            }
                        }));
                    }
                }
                json!({ "role": m.role, "content": parts })
            }
        })
        .collect()
}

/// 发起流式对话：立即返回流 id；增量经 `agent-delta`、完成经 `agent-done`、失败经 `agent-error` 推送
#[tauri::command]
pub fn agent_chat_stream(
    app: AppHandle,
    messages: Vec<AgentMessage>,
    system: String,
) -> Result<u64, String> {
    let settings = config::load_settings(&app);
    // 开启本地模型（Ollama / llama.cpp）时不依赖云端 API Key
    if !settings.local_llm_enabled && settings.ai_api_key.trim().is_empty() {
        return Err("未配置 AI API Key，请到 设置 → AI 中填写（或启用本地模型）".into());
    }
    let id = STREAM_SEQ.fetch_add(1, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    insert_cancel(id, cancel.clone());

    let anthropic = !settings.local_llm_enabled && settings.ai_provider == "anthropic";
    let history = build_provider_history(&messages, anthropic);
    std::thread::spawn(move || {
        let result = stream_chat_inner(&app, &settings, &history, &system, &cancel, id);
        remove_cancel(id);
        match result {
            Ok(full) => {
                let _ = app.emit("agent-done", AgentEvent { id, text: full });
            }
            Err(e) => {
                let _ = app.emit("agent-error", AgentErrorEvent { id, error: e });
            }
        }
    });
    Ok(id)
}

/// 取消进行中的流式请求
#[tauri::command]
pub fn agent_cancel(id: u64) {
    cancel_stream(id);
}

fn stream_chat_inner(
    app: &AppHandle,
    settings: &config::AppSettings,
    history: &[Value],
    system: &str,
    cancel: &AtomicBool,
    stream_id: u64,
) -> Result<String, String> {
    let client = super::ai::http_client_long()?;

    // B7-B 档：本地模型端点（Ollama / llama.cpp 等 OpenAI 兼容服务）。
    // 做法是**在进入分派前把 base/model/key 整体换成本地值**，而不是新写一条分支 ——
    // OpenAI 兼容端点与云端走的正是同一套请求体与 SSE 解析，复制一份只会带来
    // 「改了一处忘了另一处」的长期维护负担。
    let (base, model, api_key, anthropic) = if settings.local_llm_enabled {
        let lb = if settings.local_llm_base.trim().is_empty() {
            "http://localhost:11434/v1".to_string()
        } else {
            settings.local_llm_base.trim().trim_end_matches('/').to_string()
        };
        // 模型留空时给个 Ollama 常见值；用户没下模型会返回明确错误，比静默失败好
        let lm = if settings.local_llm_model.trim().is_empty() {
            "qwen2.5-coder:7b".to_string()
        } else {
            settings.local_llm_model.trim().to_string()
        };
        // 本地服务一般不校验 key，但 Ollama 兼容层仍期望 Authorization 头存在
        (lb, lm, "local".to_string(), false)
    } else {
        (
            settings.ai_base_url.trim().trim_end_matches('/').to_string(),
            settings.ai_model.clone(),
            settings.ai_api_key.clone(),
            settings.ai_provider == "anthropic",
        )
    };

    let (url, headers, body) = if anthropic {
        let url = super::ai::api_endpoint(&base, "messages");
        let mut body = json!({
            "model": model,
            "max_tokens": 8192,
            "stream": true,
            "messages": history,
            "system": system,
        });
        // 与插件一致：部分模型不接受 max_tokens 以外的限制，这里不额外传
        let _ = &mut body;
        (
            url,
            vec![
                ("x-api-key", api_key),
                ("anthropic-version", "2023-06-01".to_string()),
            ],
            body,
        )
    } else {
        let url = super::ai::api_endpoint(&base, "chat/completions");
        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend_from_slice(history);
        let body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
        });
        (
            url,
            vec![("Authorization", format!("Bearer {}", api_key))],
            body,
        )
    };

    let mut req = client.post(&url).json(&body);
    for (k, v) in &headers {
        req = req.header(*k, v);
    }
    let resp = req.send().map_err(|e| format!("请求失败：{}", e))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().unwrap_or_default();
        let msg = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .or_else(|| v.get("message").and_then(|m| m.as_str()))
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| text.chars().take(300).collect());
        return Err(format!("AI 服务返回 {}：{}", status.as_u16(), msg));
    }

    // SSE 逐行读取，同时透传思考过程（thinking_delta / reasoning_content）与正文增量，
    // 按字符量（24 字）或时间窗（32ms）自适应推送，兼顾推理模型首字反馈与低 IPC 开销
    let reader = BufReader::new(resp);
    let mut full = String::new();
    let mut buf = String::new();
    let mut thinking_full = String::new();
    let mut thinking_buf = String::new();
    let mut last_emit = std::time::Instant::now();
    let mut last_think_emit = std::time::Instant::now();
    let emit_interval = std::time::Duration::from_millis(32);
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err("已取消".into());
                }
                return Err(format!("流式连接中断：{}", e));
            }
        };
        let data = match line.strip_prefix("data:") {
            Some(d) => d.trim().to_string(),
            None => continue, // 注释行 / event: 行 / 空行
        };
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let v: Value = match serde_json::from_str(&data) {
            Ok(v) => v,
            Err(_) => continue, // 心跳或非 JSON 行
        };
        // 流中错误帧检测（Anthropic type=error 或兼容中转 error 对象）
        if v.get("type").and_then(|t| t.as_str()) == Some("error") || v.get("error").is_some() {
            let err_msg = v
                .get("error")
                .and_then(|e| e.get("message").and_then(|m| m.as_str()).or_else(|| e.as_str()))
                .unwrap_or("服务端流式返回异常");
            return Err(format!("AI 流式异常：{}", err_msg));
        }
        let (delta, thinking) = extract_sse_deltas(&v, anthropic);
        if !thinking.is_empty() {
            thinking_full.push_str(thinking);
            thinking_buf.push_str(thinking);
            if thinking_buf.chars().count() >= 24 || last_think_emit.elapsed() >= emit_interval {
                last_think_emit = std::time::Instant::now();
                let _ = app.emit(
                    "agent-thinking",
                    AgentEvent {
                        id: stream_id,
                        text: std::mem::take(&mut thinking_buf),
                    },
                );
            }
        }
        if delta.is_empty() {
            continue;
        }
        if !thinking_buf.is_empty() {
            let _ = app.emit(
                "agent-thinking",
                AgentEvent {
                    id: stream_id,
                    text: std::mem::take(&mut thinking_buf),
                },
            );
        }
        full.push_str(delta);
        buf.push_str(delta);
        if buf.chars().count() >= 24 || last_emit.elapsed() >= emit_interval {
            last_emit = std::time::Instant::now();
            let _ = app.emit("agent-delta", AgentEvent { id: stream_id, text: std::mem::take(&mut buf) });
        }
    }
    if !thinking_buf.is_empty() {
        let _ = app.emit("agent-thinking", AgentEvent { id: stream_id, text: thinking_buf });
    }
    if !buf.is_empty() {
        let _ = app.emit("agent-delta", AgentEvent { id: stream_id, text: buf });
    }
    if full.is_empty() {
        if !thinking_full.is_empty() {
            return Err("模型思考过程较长，达到了单次输出上限而未输出正文；可简化问题、拆分步骤或切换快速模型重试".into());
        }
        return Err("AI 返回内容为空（流中断或被安全策略拦截）".into());
    }
    Ok(full)
}

/// 从单帧 SSE JSON 中提取 `(正文增量, 思考过程增量)`：
/// 兼容 Anthropic `text_delta`/`thinking_delta` 与 OpenAI `content`/`reasoning_content`/`reasoning`
fn extract_sse_deltas<'a>(v: &'a Value, anthropic: bool) -> (&'a str, &'a str) {
    if anthropic {
        if v.get("type").and_then(|t| t.as_str()) == Some("content_block_delta") {
            let d = v.get("delta");
            let text = d.and_then(|x| x.get("text")).and_then(|t| t.as_str()).unwrap_or("");
            let thinking = d
                .and_then(|x| x.get("thinking"))
                .and_then(|t| t.as_str())
                .unwrap_or("");
            (text, thinking)
        } else {
            ("", "")
        }
    } else {
        let d = v
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"));
        let text = d.and_then(|x| x.get("content")).and_then(|c| c.as_str()).unwrap_or("");
        let thinking = d
            .and_then(|x| x.get("reasoning_content").or_else(|| x.get("reasoning")))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        (text, thinking)
    }
}

// ---------------- 命令执行 ----------------

/// 执行命令（cwd=项目根，注入工具链环境）：
/// 立即返回 cmd_id；输出经 `console-output`、结束经 `console-exit` 推送。
#[tauri::command]
pub async fn agent_run_command(
    app: AppHandle,
    state: State<'_, AppState>,
    command: String,
) -> Result<SpawnResult, String> {
    if let Some(why) = is_dangerous(&command) {
        return Err(format!("已拦截危险命令（{}）：{}", why, command));
    }
    let root = {
        let guard = state.vault.lock().map_err(|e| e.to_string())?;
        guard
            .as_ref()
            .map(|vc| vc.root.clone())
            .ok_or_else(|| "尚未打开工作区".to_string())?
    };
    // 工具链环境构建可能 spawn java -version / mvn -v 等子进程，放后台线程避免阻塞 UI
    let bg_app = app.clone();
    let (root, env) = tauri::async_runtime::spawn_blocking(move || {
        let settings = config::load_settings(&bg_app);
        let env = toolchain::build_env_for_workspace(&settings, Some(&root));
        (root, env)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?;
    let (id, pid) = spawn_streaming_detached(app, command, root, env);
    Ok(SpawnResult { id, pid })
}

/// 流式执行命令（AI 执行与配方快速通道共用）：返回 cmd_id，
/// 进程启动结果：`cmd_id` 立即返回，进程在后台跑（B1）。
///
/// 关键点：以前 `agent_run_command` 只回传 `cmd_id`，前端只能靠 `console-exit`
/// 事件反推状态，于是 AI 主循环不得不 `await` 到进程退出 —— 启动 Spring Boot
/// 就永远等不到，`streaming` 卡在 true，用户只能点「停止」，而「停止」又会杀进程。
/// 现在把 `pid` 一并回传，前端可立刻显示「已启动 PID xxxx」。
#[derive(serde::Serialize, Clone, Debug)]
pub struct SpawnResult {
    pub id: u32,
    pub pid: u32,
}

/// 输出经 `console-output`、结束经 `console-exit` 推送，进程树可通过 agent_kill_command 终止。
/// **立即返回** cmd_id（不等待进程结束）——这是 B1 的核心：长驻进程不得阻塞调用方。
pub(crate) fn spawn_streaming(
    app: AppHandle,
    command: String,
    cwd: std::path::PathBuf,
    env: Vec<(String, String)>,
) -> u32 {
    let (id, _pid) = spawn_streaming_detached(app, command, cwd, env);
    id
}

/// 构造系统 Shell 命令：
/// - Windows：通过 `raw_arg` 传入 `cmd /S /C "<command>"`，避免 `Command::arg` 把命令内的 `"`
///   转义为 `\"`（`cmd.exe` 不识别 `\"` 转义，会把字面量 `\"` 原样传给 `mvn.cmd` 等子进程，
///   导致 `POM file "\"...\"" does not exist`）。配合 `/S`，cmd 恒定只剥离最外层一对引号，
///   内层带引号路径（如 `-f "a b/pom.xml"`、带空格的 `mvn.cmd` 路径、`&&` 串接）全部保真。
/// - 非 Windows：`sh -c <command>`。
pub(crate) fn build_shell_command(command: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = crate::toolchain::hidden_new("cmd");
        let trimmed = command.trim();
        cmd.arg("/S").arg("/C").raw_arg(format!("\"{}\"", trimmed));
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = crate::toolchain::hidden_new("sh");
        cmd.args(["-c", command]);
        cmd
    }
}

/// 与 [`spawn_streaming`] 同上，但额外回传 pid（长驻进程需要在 UI 上显示）。
pub(crate) fn spawn_streaming_detached(
    app: AppHandle,
    command: String,
    cwd: std::path::PathBuf,
    env: Vec<(String, String)>,
) -> (u32, u32) {
    let cmd = build_shell_command(&command);
    spawn_detached_with(app, cmd, cwd, env)
}

/// exe 与参数以独立 argv 传递的 spawn（文件树右键构建命令走这条）。
///
/// ⚠️ Windows 引号陷阱（实测结论）：`std::process::Command` 会把参数里的 `"` 转义成 `\"`，
/// cmd 的 /C 解析器不认这种转义；且 /C 命令首字符是引号时会剥掉首尾引号，多段带引号
/// 路径必碎。规避办法：先塞一个无引号首词 `call`（cmd 不再剥引号），exe 与各参数作为
/// 独立 argv（Rust 只在含空格的参数外加边界引号，cmd 原样保留），带空格路径由此保真。
/// `call` 对 .exe / 裸名 / 批处理均兼容（等价控制台手敲）。
pub(crate) fn spawn_streaming_detached_argv(
    app: AppHandle,
    exe: String,
    args: Vec<String>,
    cwd: std::path::PathBuf,
    env: Vec<(String, String)>,
) -> (u32, u32) {
    let mut cmd = crate::toolchain::hidden_new("cmd");
    cmd.arg("/C").arg("call").arg(&exe);
    cmd.args(&args);
    spawn_detached_with(app, cmd, cwd, env)
}

/// 流式转发 + 退出事件的公共主体：cmd 已配好程序与参数，这里负责
/// CREATE_NO_WINDOW 下的 spawn、pid 回传、stdout/stderr 逐行推送与进程登记。
fn spawn_detached_with(
    app: AppHandle,
    mut cmd: std::process::Command,
    cwd: std::path::PathBuf,
    env: Vec<(String, String)>,
) -> (u32, u32) {
    let id = CMD_SEQ.fetch_add(1, Ordering::Relaxed) as u32;
    // pid 要在 spawn 之后才有值；用 oneshot 把真实 pid 回传给调用方（立即返回，不等退出）
    let (tx, rx) = std::sync::mpsc::channel::<u32>();
    std::thread::spawn(move || {
        cmd.current_dir(&cwd);
        for (k, v) in &env {
            cmd.env(k, v);
        }
        let spawned = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                let _ = app.emit(
                    "console-output",
                    ConsoleLine { id, line: format!("启动失败：{}", e), stderr: true },
                );
                let _ = app.emit("console-exit", ConsoleExit { id, code: None });
                let _ = tx.send(0);
                return;
            }
        };
        let pid = child.id();
        insert_pid(id, pid);
        // spawn 已完成，pid 立刻可用（不等进程退出）
        let _ = tx.send(pid);
        // 两个读线程：stdout / stderr（按字节读行并兼容 GBK/CP_ACP，避免 Windows 非 UTF-8 输出导致断流与 BrokenPipe）
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let mut reader_count = 0usize;
        if let Some(out) = child.stdout.take() {
            reader_count += 1;
            let app2 = app.clone();
            let dtx = done_tx.clone();
            std::thread::spawn(move || {
                pump_pipe_lines(out, &app2, id, false);
                let _ = dtx.send(());
            });
        }
        if let Some(err) = child.stderr.take() {
            reader_count += 1;
            let app2 = app.clone();
            let dtx = done_tx.clone();
            std::thread::spawn(move || {
                pump_pipe_lines(err, &app2, id, true);
                let _ = dtx.send(());
            });
        }
        drop(done_tx);
        let status = child.wait();
        // 等待读线程刷完尾部报错输出再发 console-exit；限定短超时防孙进程继承句柄导致永久卡住
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
        for _ in 0..reader_count {
            let rem = deadline.saturating_duration_since(std::time::Instant::now());
            if done_rx.recv_timeout(rem).is_err() {
                break;
            }
        }
        remove_pid(id);
        let _ = app.emit(
            "console-exit",
            ConsoleExit { id, code: status.ok().and_then(|s| s.code()) },
        );
    });
    // rx.recv 只等到「spawn 完成」这一刻（毫秒级），拿不到 pid 时回落 0
    let pid = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap_or(0);
    (id, pid)
}

/// 逐行按字节读取管道并做 UTF-8 / ANSI(GBK) 双栈解码，绝不因非 UTF-8 字节退出读循环；
/// 按 24ms 时间窗或 32 行批量打包为 `console-output-batch` 推送，降低高频编译/测试日志下 20-50 倍 IPC 开销。
fn pump_pipe_lines<R: std::io::Read>(pipe: R, app: &AppHandle, id: u32, stderr: bool) {
    let mut reader = BufReader::new(pipe);
    let mut buf = Vec::with_capacity(512);
    let mut batch: Vec<ConsoleLine> = Vec::with_capacity(32);
    let mut last_flush = std::time::Instant::now();
    let flush_interval = std::time::Duration::from_millis(24);
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                let line = crate::toolchain::decode_console_bytes(&buf);
                batch.push(ConsoleLine { id, line, stderr });
                if batch.len() >= 32 || last_flush.elapsed() >= flush_interval {
                    let out = std::mem::take(&mut batch);
                    last_flush = std::time::Instant::now();
                    let _ = app.emit("console-output-batch", out);
                }
            }
            Err(_) => break,
        }
    }
    if !batch.is_empty() {
        let _ = app.emit("console-output-batch", batch);
    }
}

/// 列出当前仍在运行的命令（B1：UI 恢复用 —— 重开面板后也知道项目还活着）。
#[tauri::command]
pub fn agent_list_running() -> Vec<RunningProc> {
    let snapshot: Vec<(u32, u32)> = {
        let guard = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner());
        match guard.as_ref() {
            Some(m) => m.iter().map(|(&id, &pid)| (id, pid)).collect(),
            None => return Vec::new(),
        }
    };
    let mut out: Vec<RunningProc> = snapshot
        .into_iter()
        .map(|(id, pid)| RunningProc {
            id,
            pid,
            alive: process_alive(pid),
        })
        .collect();
    // 按 cmd_id 排序，保证多次调用顺序稳定
    out.sort_by_key(|p| p.id);
    out
}

/// 运行中进程信息
#[derive(serde::Serialize, Clone, Debug)]
pub struct RunningProc {
    pub id: u32,
    pub pid: u32,
    /// PID 是否仍存活（登记可能已滞后于进程退出，故实探一次）
    pub alive: bool,
}

/// 探测进程是否存活：Windows 用 OpenProcess + GetExitCodeProcess(STILL_ACTIVE=259)，避免已退出但句柄未释放的假阳性。
pub(crate) fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        // PROCESS_QUERY_LIMITED_INFORMATION = 0x1000, STILL_ACTIVE = 259
        const QUERY_LIMITED: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        extern "system" {
            fn OpenProcess(dw: u32, b: i32, pid: u32) -> isize;
            fn GetExitCodeProcess(h: isize, code: *mut u32) -> i32;
            fn CloseHandle(h: isize) -> i32;
        }
        unsafe {
            let h = OpenProcess(QUERY_LIMITED, 0, pid);
            if h == 0 {
                return false;
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(h, &mut exit_code);
            CloseHandle(h);
            ok != 0 && exit_code == STILL_ACTIVE
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        true
    }
}

/// 中止命令（Windows：taskkill 进程树，避免 mvn→java 残留）
#[tauri::command]
pub async fn agent_kill_command(id: u32) -> Result<(), String> {
    let pid = pid_of(id);
    // taskkill 同步等待子进程结束，放后台线程避免阻塞 UI；已退出 PID 的失败在 kill_process_tree 内静默
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(pid) = pid {
            kill_process_tree(pid);
        }
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?;
    Ok(())
}

// ---------------- 会话持久化 ----------------

fn sessions_dir(root: &std::path::Path) -> std::path::PathBuf {
    root.join(".easyide").join("sessions")
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub updated: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SessionDoc {
    pub id: String,
    pub title: String,
    pub updated: String,
    pub messages: Vec<AgentMessage>,
}

#[tauri::command]
pub async fn agent_sessions_list(state: State<'_, AppState>) -> Result<Vec<SessionMeta>, String> {
    let root = state.vault_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let dir = sessions_dir(&root);
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "json").unwrap_or(false) {
                    if let Some(doc) = std::fs::read_to_string(&p)
                        .ok()
                        .and_then(|t| serde_json::from_str::<SessionDoc>(&t).ok())
                    {
                        out.push(SessionMeta { id: doc.id, title: doc.title, updated: doc.updated });
                    }
                }
            }
        }
        out.sort_by(|a, b| b.updated.cmp(&a.updated));
        out.truncate(50);
        Ok(out)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[tauri::command]
pub async fn agent_session_load(
    state: State<'_, AppState>,
    id: String,
) -> Result<SessionDoc, String> {
    let root = state.vault_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = sessions_dir(&root).join(format!("{}.json", sanitize_id(&id)));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("读取会话失败：{}", e))?;
        serde_json::from_str(&text).map_err(|e| format!("解析会话失败：{}", e))
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[tauri::command]
pub async fn agent_session_save(
    state: State<'_, AppState>,
    session: SessionDoc,
) -> Result<(), String> {
    let root = state.vault_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let dir = sessions_dir(&root);
        let path = dir.join(format!("{}.json", sanitize_id(&session.id)));
        let json = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
        config::atomic_write_checked(&path, json.as_bytes())
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[tauri::command]
pub async fn agent_session_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let root = state.vault_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = sessions_dir(&root).join(format!("{}.json", sanitize_id(&id)));
        let _ = std::fs::remove_file(&path);
        Ok(())
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

// ---------------- 工具链探测 ----------------

/// 工具链探测（spawn java -version / mvn -v 等子进程，放后台线程避免阻塞 UI）
#[tauri::command]
pub async fn toolchain_detect(
    kind: String,
    prefer: Option<String>,
) -> Result<toolchain::ToolInfo, String> {
    let prefer = prefer.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || toolchain::detect(&kind, &prefer))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))
}

// ---------------- 文件修改提案 ----------------

/// 生成旧内容(磁盘) → 新内容(AI 提案) 的 unified diff 预览
#[tauri::command]
pub async fn diff_preview(
    state: State<'_, AppState>,
    path: String,
    new_content: String,
) -> Result<String, String> {
    let root = state.vault_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        let full = crate::state::safe_join(&root, &path).map_err(|e| format!("非法路径：{}", e))?;
        let old = std::fs::read_to_string(&full).unwrap_or_default();
        Ok(crate::difflib::unified_diff(&old, &new_content, &path))
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[cfg(test)]
mod tests {
    use super::{
        build_provider_history, build_shell_command, extract_sse_deltas, insert_pid, is_dangerous,
        kill_all_tracked_with, pid_of, AgentImage, AgentMessage,
    };
    use serde_json::json;

    #[test]
    fn multimodal_history_encodes_openai_and_anthropic() {
        let msgs = vec![
            AgentMessage {
                role: "user".into(),
                content: "看下这张报错图".into(),
                images: vec![AgentImage {
                    name: "err.png".into(),
                    mime: "image/png".into(),
                    data: "AAAA".into(),
                }],
            },
            AgentMessage {
                role: "assistant".into(),
                content: "收到".into(),
                images: vec![],
            },
        ];
        let oai = build_provider_history(&msgs, false);
        assert_eq!(oai.len(), 2);
        assert_eq!(oai[0]["content"][0]["type"], "text");
        assert_eq!(
            oai[0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,AAAA"
        );
        assert_eq!(oai[1]["content"], "收到");

        let ant = build_provider_history(&msgs, true);
        assert_eq!(ant[0]["content"][0]["type"], "image");
        assert_eq!(ant[0]["content"][0]["source"]["media_type"], "image/png");
        assert_eq!(ant[0]["content"][0]["source"]["data"], "AAAA");
        assert_eq!(ant[0]["content"][1]["type"], "text");
        assert_eq!(ant[1]["content"], "收到");
    }

    #[test]
    fn dangerous_commands_blocked() {
        // 12 条原规则的防护语义全部保留
        assert!(is_dangerous("rm -rf /").is_some());
        assert!(is_dangerous("rm -rf build").is_some());
        assert!(is_dangerous("rm -r -f node_modules").is_some());
        assert!(is_dangerous("rm -fr .").is_some());
        assert!(is_dangerous("rd /s /q folder").is_some());
        assert!(is_dangerous("del /f /s /q C:\\temp").is_some());
        assert!(is_dangerous("format C:").is_some());
        assert!(is_dangerous("mkfs.ext4 /dev/sda1").is_some());
        assert!(is_dangerous("reg delete HKLM\\Software\\Foo /f").is_some());
        assert!(is_dangerous("reg add HKLM\\Software\\Foo").is_some());
        assert!(is_dangerous("shutdown /s /t 0").is_some());
        assert!(is_dangerous("taskkill /f /im java.exe").is_some());
        assert!(is_dangerous("diskpart /s script.txt").is_some());
        assert!(is_dangerous("cipher /w:C:\\secure").is_some());
        assert!(is_dangerous("powershell -enc SQBFAFgA").is_some());
        assert!(is_dangerous("powershell -EncodedCommand SQBFAFgA").is_some());
        // 多段命令逐段检查、内层脚本递归、Windows 连写斜杠与 PowerShell 变体
        assert!(is_dangerous("echo ok && rm -rf /").is_some());
        assert!(is_dangerous("cmd /c del /f /s /q C:\\temp").is_some());
        assert!(is_dangerous("cmd /c\"del /s/q C:\\temp\"").is_some());
        assert!(is_dangerous("rd /s/q build").is_some());
        assert!(is_dangerous("del /s /q .").is_some());
        assert!(is_dangerous("taskkill /f/im java.exe").is_some());
        assert!(is_dangerous("(rm -rf /)").is_some());
        assert!(is_dangerous("echo ok\nrm -rf /").is_some());
        assert!(is_dangerous("powershell -c \"Remove-Item -Recurse -Force build\"").is_some());
        assert!(is_dangerous("bash -c \"rm -rf /\"").is_some());
    }

    #[test]
    fn normal_commands_allowed() {
        assert!(is_dangerous("mvn -B dependency:tree -Dformat=xml").is_none());
        assert!(is_dangerous("gradle formatCheck").is_none());
        assert!(is_dangerous("mvn clean install").is_none());
        assert!(is_dangerous("npm run build").is_none());
        assert!(is_dangerous("git status").is_none());
        assert!(is_dangerous("git log --format=%h%x09%s").is_none());
        assert!(is_dangerous("git diff --no-index -- NUL a -> b.md").is_none());
        assert!(is_dangerous("echo shutdown 演示").is_none());
        assert!(is_dangerous("del file.txt").is_none());
        assert!(is_dangerous("rm node_modules.lock").is_none());
        assert!(is_dangerous("cipher").is_none());
        assert!(is_dangerous("reg query HKLM\\Software").is_none());
        assert!(is_dangerous("cmd /c mvn -v").is_none());
        assert!(is_dangerous("mvnw.cmd -B package").is_none());
    }

    /// kill_all_tracked 幂等性：清空登记表并逐个杀进程，重复调用是空操作
    /// （单用例独占 LIVE_PIDS 静态，避免并发测试互相清空）
    #[test]
    fn kill_all_tracked_is_idempotent() {
        insert_pid(900_001, 111);
        insert_pid(900_002, 222);
        let mut killed = Vec::new();
        kill_all_tracked_with(|pid| killed.push(pid));
        killed.sort_unstable();
        assert_eq!(killed, vec![111, 222]);
        // 登记表已清空：等待线程事后的 remove_pid 也不会再命中
        assert!(pid_of(900_001).is_none());
        assert!(pid_of(900_002).is_none());
        // 幂等：再次调用（如 ExitRequested 后又收到 Exit）不杀任何进程、不报错
        let mut again = Vec::new();
        kill_all_tracked_with(|pid| again.push(pid));
        assert!(again.is_empty());
    }

    /// 回归测试：Windows 下命令含双引号（如 `mvn -q -B compile -f "code/.../pom.xml"`、
    /// 带空格路径、&& 串接）不得被转义为字面量 `\"` 传给批处理脚本
    #[cfg(windows)]
    #[test]
    fn build_shell_command_preserves_quotes_on_windows() {
        let dir = std::env::temp_dir().join(format!("easyide-cmd-{}", uuid::Uuid::new_v4()));
        let spaced = dir.join("sub dir");
        std::fs::create_dir_all(&spaced).unwrap();
        let bat = spaced.join("fake_mvn.cmd");
        std::fs::write(&bat, b"@echo off\r\necho ARGS=[%*]\r\n").unwrap();

        // 1) 带引号的 -f 参数（热部署典型命令）
        let line1 = format!(
            "\"{}\" -q -B compile -f \"code/epointbhcs-parent/epointbhcs-action/pom.xml\"",
            bat.display()
        );
        let out1 = build_shell_command(&line1).output().unwrap();
        assert!(out1.status.success(), "stderr: {}", String::from_utf8_lossy(&out1.stderr));
        let s1 = String::from_utf8_lossy(&out1.stdout);
        assert!(
            s1.contains(r#"ARGS=[-q -B compile -f "code/epointbhcs-parent/epointbhcs-action/pom.xml"]"#),
            "unexpected stdout: {}",
            s1
        );
        assert!(!s1.contains(r#"\""#), "escaped quote leaked into argv: {}", s1);

        // 2) 带空格路径的 && 串接（多包前置 install && 主目标）
        let line2 = format!(
            "\"{}\" -f \"a b/pom.xml\" install && \"{}\" tomcat7:run",
            bat.display(),
            bat.display()
        );
        let out2 = build_shell_command(&line2).output().unwrap();
        assert!(out2.status.success(), "stderr: {}", String::from_utf8_lossy(&out2.stderr));
        let s2 = String::from_utf8_lossy(&out2.stdout);
        assert!(s2.contains(r#"ARGS=[-f "a b/pom.xml" install]"#), "stdout: {}", s2);
        assert!(s2.contains("ARGS=[tomcat7:run]"), "stdout: {}", s2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_sse_deltas_handles_thinking_and_content() {
        let anth_think = json!({
            "type": "content_block_delta",
            "delta": {"type": "thinking_delta", "thinking": "先分析需求"}
        });
        assert_eq!(extract_sse_deltas(&anth_think, true), ("", "先分析需求"));

        let anth_text = json!({
            "type": "content_block_delta",
            "delta": {"type": "text_delta", "text": "最终答复"}
        });
        assert_eq!(extract_sse_deltas(&anth_text, true), ("最终答复", ""));

        let oai_think = json!({
            "choices": [{"delta": {"content": null, "reasoning_content": "逐步推导"}}]
        });
        assert_eq!(extract_sse_deltas(&oai_think, false), ("", "逐步推导"));

        let oai_text = json!({
            "choices": [{"delta": {"content": "OK", "reasoning_content": null}}]
        });
        assert_eq!(extract_sse_deltas(&oai_text, false), ("OK", ""));
    }
}
