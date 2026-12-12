//! 多 Agent 团队调度后端（对标 T3 Code 多 CLI 并发编排）：
//! - 支持将子任务分发给本机已接入的 AI CLI（Claude Code / Codex / Gemini / OpenCode / Aider / 自定义）
//!   以及内置 OpenAI/Anthropic/Ollama API 引擎；
//! - 支持 UTF-8 stdin / `{prompt_file}` / `{prompt}` 三种传参方式，杜绝 Windows 下多行中文引号转义故障；
//! - 复用危险命令硬拦截与进程树清理（退出应用时自动终止残留子进程）；
//! - 团队历史与任务完成状态持久化于 `<工作区>/.easyide/teams.json`。

mod acp;

use crate::config;
use crate::state::AppState;
use crate::toolchain;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// 剥离 CLI 输出中的 ANSI 颜色/控制转义序列（Claude Code / Codex / Gemini CLI 常见彩色日志）
pub(crate) fn strip_ansi(input: &str) -> String {
    if !input.as_bytes().contains(&0x1b) {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' {
                            break;
                        }
                        if c == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// 批量读取子进程流：按时间窗（32ms）或行数（20 行）合并后再推送 IPC，减少高频日志下的桥接与 GC 开销
fn pump_cli_stream<R: std::io::Read>(
    stream: R,
    app: AppHandle,
    run_id: u32,
    team_id: String,
    task_id: String,
    stderr: bool,
) {
    let mut reader = BufReader::new(stream);
    let mut raw = Vec::new();
    let mut batch: Vec<String> = Vec::with_capacity(20);
    let mut last_flush = Instant::now();
    let flush_interval = Duration::from_millis(32);

    while let Ok(n) = reader.read_until(b'\n', &mut raw) {
        if n == 0 {
            break;
        }
        let decoded = toolchain::decode_console_bytes(&raw);
        let clean = strip_ansi(decoded.trim_end_matches(&['\r', '\n'][..]));
        raw.clear();
        batch.push(clean);
        if batch.len() >= 20 || last_flush.elapsed() >= flush_interval {
            let line = batch.join("\n");
            batch.clear();
            last_flush = Instant::now();
            let _ = app.emit(
                "team-task-log",
                TeamTaskLogEvent {
                    run_id,
                    team_id: team_id.clone(),
                    task_id: task_id.clone(),
                    line,
                    stderr,
                },
            );
        }
    }
    if !batch.is_empty() {
        let _ = app.emit(
            "team-task-log",
            TeamTaskLogEvent {
                run_id,
                team_id,
                task_id,
                line: batch.join("\n"),
                stderr,
            },
        );
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct TeamTaskDoc {
    pub id: String,
    pub role: String,
    pub cli_id: String,
    pub cli_name: String,
    pub prompt: String,
    /// "pending" | "running" | "done" | "failed" | "cancelled"
    pub status: String,
    pub command_preview: String,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub output: String,
    pub error: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct TeamRunDoc {
    pub id: String,
    pub title: String,
    pub goal: String,
    /// "parallel" | "sequential"
    pub mode: String,
    pub created: String,
    pub updated: String,
    /// "draft" | "running" | "done" | "partial" | "failed" | "cancelled"
    pub status: String,
    pub tasks: Vec<TeamTaskDoc>,
}

#[derive(Serialize, Clone, Debug)]
pub struct TeamWorkerStarted {
    pub run_id: u32,
    pub command: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct TeamTaskLogEvent {
    pub run_id: u32,
    pub team_id: String,
    pub task_id: String,
    pub line: String,
    pub stderr: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct TeamTaskDoneEvent {
    pub run_id: u32,
    pub team_id: String,
    pub task_id: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub error: String,
}

static WORKER_SEQ: AtomicU32 = AtomicU32::new(1);
static LIVE_PIDS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);
static LIVE_CANCELS: Mutex<Option<HashMap<u32, Arc<AtomicBool>>>> = Mutex::new(None);

fn insert_pid(run_id: u32, pid: u32) {
    LIVE_PIDS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(run_id, pid);
}

fn remove_pid(run_id: u32) {
    if let Some(map) = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        map.remove(&run_id);
    }
}

fn insert_cancel(run_id: u32, flag: Arc<AtomicBool>) {
    LIVE_CANCELS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(run_id, flag);
}

fn remove_cancel(run_id: u32) {
    if let Some(map) = LIVE_CANCELS.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        map.remove(&run_id);
    }
}

fn kill_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = toolchain::hidden_new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .output();
    }
}

/// 退出应用时清理所有仍在运行的团队 CLI 子进程
pub fn kill_all_tracked() {
    let pids: Vec<u32> = {
        let mut guard = LIVE_PIDS.lock().unwrap_or_else(|p| p.into_inner());
        match guard.as_mut() {
            Some(m) => m.drain().map(|(_, pid)| pid).collect(),
            None => Vec::new(),
        }
    };
    for pid in pids {
        kill_process_tree(pid);
    }
    let flags: Vec<Arc<AtomicBool>> = {
        let mut guard = LIVE_CANCELS.lock().unwrap_or_else(|p| p.into_inner());
        match guard.as_mut() {
            Some(m) => m.drain().map(|(_, f)| f).collect(),
            None => Vec::new(),
        }
    };
    for f in flags {
        f.store(true, Ordering::Relaxed);
    }
}

// ---------------- 持久化：<workspace>/.easyide/teams.json ----------------

fn teams_file(root: &Path) -> PathBuf {
    root.join(".easyide").join("teams.json")
}

fn load_teams(root: &Path) -> Vec<TeamRunDoc> {
    std::fs::read_to_string(teams_file(root))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<TeamRunDoc>>(&s).ok())
        .unwrap_or_default()
}

fn save_teams(root: &Path, runs: &[TeamRunDoc]) -> Result<(), String> {
    const MAX_RUNS: usize = 25;
    const MAX_OUT_CHARS: usize = 48_000;
    let mut trimmed: Vec<TeamRunDoc> = runs.iter().take(MAX_RUNS).cloned().collect();
    for r in &mut trimmed {
        for t in &mut r.tasks {
            if t.output.chars().count() > MAX_OUT_CHARS {
                let tail: String = t
                    .output
                    .chars()
                    .rev()
                    .take(MAX_OUT_CHARS)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                t.output = format!("…（前段日志过长已裁剪）\n{}", tail);
            }
        }
    }
    let path = teams_file(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建团队目录失败：{}", e))?;
    }
    let json = serde_json::to_string_pretty(&trimmed).map_err(|e| format!("序列化团队失败：{}", e))?;
    std::fs::write(&path, json).map_err(|e| format!("保存团队历史失败：{}", e))
}

#[tauri::command]
pub fn team_runs_list(state: State<'_, AppState>) -> Result<Vec<TeamRunDoc>, String> {
    let root = {
        let guard = state.vault.lock().map_err(|_| "工作区锁异常".to_string())?;
        let Some(vc) = guard.as_ref() else {
            return Ok(vec![]);
        };
        vc.root.clone()
    };
    Ok(load_teams(&root))
}

#[tauri::command]
pub fn team_runs_save(state: State<'_, AppState>, runs: Vec<TeamRunDoc>) -> Result<(), String> {
    let root = {
        let guard = state.vault.lock().map_err(|_| "工作区锁异常".to_string())?;
        let Some(vc) = guard.as_ref() else {
            return Err("尚未打开工作区".into());
        };
        vc.root.clone()
    };
    save_teams(&root, &runs)
}

// ---------------- 命令模板解析与安全校验 ----------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkerInvocation {
    pub program: String,
    pub args: Vec<String>,
    pub use_stdin: bool,
    pub needs_prompt_file: bool,
    pub display: String,
}

/// 轻量命令行分词（保留双引号/单引号内部空格，不经过 shell 解释）
pub(super) fn split_cmd_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    for ch in input.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            has_token = true;
        } else if ch.is_whitespace() {
            if has_token || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has_token = false;
            }
        } else {
            cur.push(ch);
            has_token = true;
        }
    }
    if has_token || !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub(crate) fn resolve_worker_invocation(
    cli: &super::ai::AiCliStatus,
    prompt: &str,
    prompt_file_path: Option<&str>,
) -> Result<WorkerInvocation, String> {
    let raw_tpl = if !cli.task_template.trim().is_empty() {
        cli.task_template.trim().to_string()
    } else if !cli.args.trim().is_empty() {
        format!("{} {}", cli.command.trim(), cli.args.trim())
    } else {
        cli.command.trim().to_string()
    };
    if raw_tpl.is_empty() {
        return Err(format!("CLI「{}」未配置可执行命令", cli.name));
    }
    if let Some(why) = super::agent::is_dangerous(&raw_tpl) {
        return Err(format!("调度模板包含危险命令被拦截：{}", why));
    }

    let tokens = split_cmd_tokens(&raw_tpl);
    if tokens.is_empty() {
        return Err(format!("CLI「{}」调度模板为空", cli.name));
    }

    let needs_prompt_file = tokens.iter().any(|t| t.contains("{prompt_file}"));
    let uses_inline_prompt = tokens.iter().any(|t| t.contains("{prompt}"));
    let use_stdin = !needs_prompt_file && !uses_inline_prompt;

    // 若已探测到完整路径且模板首词与配置命令一致，优先使用绝对路径（规避 PATH 差异）
    let first = &tokens[0];
    let cmd_head = cli.command.split_whitespace().next().unwrap_or("");
    let program = if !cli.path.is_empty()
        && (first.eq_ignore_ascii_case(&cli.command)
            || first.eq_ignore_ascii_case(cmd_head)
            || Path::new(first)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case(cmd_head))
                .unwrap_or(false))
    {
        cli.path.clone()
    } else {
        first.clone()
    };

    let mut args = Vec::with_capacity(tokens.len().saturating_sub(1));
    for tok in tokens.iter().skip(1) {
        let mut s = tok.clone();
        if s.contains("{prompt}") {
            // 单行化避免 .cmd 批处理截断换行
            let one_line = prompt.replace('\r', " ").replace('\n', " ");
            s = s.replace("{prompt}", &one_line);
        }
        if s.contains("{prompt_file}") {
            let fp = prompt_file_path.unwrap_or("<prompt-file>");
            s = s.replace("{prompt_file}", fp);
        }
        args.push(s);
    }

    if cli.acp && !use_stdin {
        return Err("ACP 通过 stdio 传输消息，请移除提示词占位符".into());
    }
    let display = if cli.acp {
        format!("{} (ACP stdio)", raw_tpl)
    } else if use_stdin {
        format!("{} (stdin 传入任务)", raw_tpl)
    } else {
        raw_tpl
    };

    Ok(WorkerInvocation {
        program,
        args,
        use_stdin,
        needs_prompt_file,
        display,
    })
}

// 每个任务只修改自己的设置快照，团队记录中只保存档案 ID 和模型名。
fn api_engine(settings: &mut config::AppSettings, id: &str) -> Result<Option<String>, String> {
    if let Some(route) = id.strip_prefix("profile:") {
        let (profile_id, model): (String, String) = serde_json::from_str(route)
            .map_err(|_| "接口档案标识无效".to_string())?;
        let p = settings.ai_profiles.iter().find(|p| p.id == profile_id)
            .ok_or("接口档案已移除，请重新选择模型")?;
        if model.is_empty() || (model != p.model && !p.models.contains(&model)) {
            return Err("模型已从接口档案移除，请重新选择".into());
        }
        settings.local_llm_enabled = false;
        settings.ai_base_url = p.base_url.clone();
        settings.ai_provider = p.provider.clone();
        settings.ai_api_key = p.api_key.clone();
        settings.ai_model = model;
        return Ok(Some(format!("{} · {}", p.name, settings.ai_model)));
    }
    if id == "builtin-local" {
        settings.local_llm_enabled = true;
    } else if id != "builtin-api" {
        return Ok(None);
    }
    if settings.local_llm_enabled {
        Ok(Some(format!("本地模型 · {}", settings.local_llm_model)))
    } else {
        Ok(Some(format!("{} · {}", settings.ai_provider, settings.ai_model)))
    }
}

/// 预览某个引擎的实际调度命令（用于内联确认门展示）
#[tauri::command]
pub fn team_preview_command(app: AppHandle, cli_id: String) -> Result<String, String> {
    let mut settings = config::load_settings(&app);
    if let Some(label) = api_engine(&mut settings, &cli_id)? {
        return Ok(label);
    }
    let clis = super::ai::detect_ai_clis(&settings.ai_custom_clis, &settings.ai_cli_templates);
    let cli = clis
        .into_iter()
        .find(|c| c.id == cli_id)
        .ok_or_else(|| format!("未找到指定的 AI CLI：{}", cli_id))?;
    let inv = resolve_worker_invocation(&cli, "<任务提示词>", Some(".easyide/team-prompts/<task>.txt"))?;
    Ok(inv.display)
}

/// 启动单个团队成员任务（内置 API 或外部 AI CLI 子进程），实时推送 team-task-log / team-task-done
#[tauri::command]
pub fn team_run_worker(
    app: AppHandle,
    state: State<'_, AppState>,
    team_id: String,
    task_id: String,
    cli_id: String,
    prompt: String,
    role: String,
    context_summary: Option<String>,
    expected_command: Option<String>,
    expected_root: Option<String>,
) -> Result<TeamWorkerStarted, String> {
    let root = {
        let guard = state.vault.lock().map_err(|_| "工作区锁异常".to_string())?;
        let Some(vc) = guard.as_ref() else {
            return Err("尚未打开工作区".into());
        };
        vc.root.clone()
    };

    if expected_root.as_deref().is_some_and(|path| Path::new(path) != root) {
        return Err("工作区已切换，请重新发送".into());
    }
    let check_preview = |command: &str| -> Result<(), String> {
        if expected_command.as_deref().is_some_and(|preview| preview != command) {
            return Err("引擎配置已变化，请重新预览".into());
        }
        Ok(())
    };

    let full_prompt = match context_summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(ctx) => format!(
            "【你的角色】{}\n【前序团队成员产出摘要】\n{}\n\n【本阶段子任务】\n{}",
            role, ctx, prompt
        ),
        None => format!("【你的角色】{}\n【任务要求】\n{}", role, prompt),
    };

    let mut settings = config::load_settings(&app);
    let run_id = WORKER_SEQ.fetch_add(1, Ordering::Relaxed);

    // 路径 1：内置 API Agent（OpenAI / Anthropic / 本地 Ollama）
    if let Some(cmd_label) = api_engine(&mut settings, &cli_id)? {
        check_preview(&cmd_label)?;
        if !settings.local_llm_enabled && settings.ai_api_key.trim().is_empty() {
            return Err("内置 AI 尚未配置 API Key 或本地模型，请先在「设置 → AI」配置".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        insert_cancel(run_id, cancel.clone());

        let app_bg = app.clone();
        let tid = team_id.clone();
        let k_id = task_id.clone();
        let role_sys = format!(
            "你是 EasyIDE 多 Agent 协作团队中的「{}」成员。当前项目根目录：{}。\
            请直接针对子任务给出清晰、可执行、结构化的结果（含关键文件路径、代码片段或结论），简洁务实。",
            role,
            root.display()
        );

        std::thread::spawn(move || {
            let t0 = Instant::now();
            let _ = app_bg.emit(
                "team-task-log",
                TeamTaskLogEvent {
                    run_id,
                    team_id: tid.clone(),
                    task_id: k_id.clone(),
                    line: format!("[{}] 正在调用内置 AI 引擎处理子任务…", role),
                    stderr: false,
                },
            );
            let res = super::ai::chat_blocking(&settings, &full_prompt, Some(&role_sys));
            remove_cancel(run_id);
            let duration_ms = t0.elapsed().as_millis() as u64;
            if cancel.load(Ordering::Relaxed) {
                let _ = app_bg.emit(
                    "team-task-done",
                    TeamTaskDoneEvent {
                        run_id,
                        team_id: tid,
                        task_id: k_id,
                        ok: false,
                        exit_code: None,
                        duration_ms,
                        error: "已取消".into(),
                    },
                );
                return;
            }
            match res {
                Ok(text) => {
                    if !text.is_empty() {
                        let _ = app_bg.emit(
                            "team-task-log",
                            TeamTaskLogEvent {
                                run_id,
                                team_id: tid.clone(),
                                task_id: k_id.clone(),
                                line: text,
                                stderr: false,
                            },
                        );
                    }
                    let _ = app_bg.emit(
                        "team-task-done",
                        TeamTaskDoneEvent {
                            run_id,
                            team_id: tid,
                            task_id: k_id,
                            ok: true,
                            exit_code: Some(0),
                            duration_ms,
                            error: String::new(),
                        },
                    );
                }
                Err(e) => {
                    let _ = app_bg.emit(
                        "team-task-log",
                        TeamTaskLogEvent {
                            run_id,
                            team_id: tid.clone(),
                            task_id: k_id.clone(),
                            line: e.clone(),
                            stderr: true,
                        },
                    );
                    let _ = app_bg.emit(
                        "team-task-done",
                        TeamTaskDoneEvent {
                            run_id,
                            team_id: tid,
                            task_id: k_id,
                            ok: false,
                            exit_code: Some(1),
                            duration_ms,
                            error: e,
                        },
                    );
                }
            }
        });

        return Ok(TeamWorkerStarted {
            run_id,
            command: cmd_label,
        });
    }

    // 路径 2：本机外部 AI CLI（Claude Code / Codex / Gemini / OpenCode / Aider / 自定义）
    let clis = super::ai::detect_ai_clis(&settings.ai_custom_clis, &settings.ai_cli_templates);
    let cli = clis
        .into_iter()
        .find(|c| c.id == cli_id)
        .ok_or_else(|| format!("未找到指定的 AI CLI：{}", cli_id))?;
    if !cli.found {
        return Err(format!(
            "未在本机 PATH 检测到「{}」（{}），请先安装或在「设置 → AI」检查路径",
            cli.name, cli.command
        ));
    }

    let inv = resolve_worker_invocation(&cli, "", None)?;
    check_preview(&inv.display)?;
    if cli.acp {
        return acp::start(app, root, inv, run_id, team_id, task_id, full_prompt);
    }

    // 按需生成临时提示词文件（如 Aider --message-file）
    let mut temp_prompt_file: Option<PathBuf> = None;
    let prompt_file_str = if cli.task_template.contains("{prompt_file}") {
        let dir = root.join(".easyide").join("team-prompts");
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建提示词临时目录失败：{}", e))?;
        let p = dir.join(format!("task-{}-{}.txt", run_id, task_id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")));
        std::fs::write(&p, full_prompt.as_bytes()).map_err(|e| format!("写入提示词文件失败：{}", e))?;
        let s = p.to_string_lossy().to_string();
        temp_prompt_file = Some(p);
        Some(s)
    } else {
        None
    };

    let inv = resolve_worker_invocation(&cli, &full_prompt, prompt_file_str.as_deref())?;
    let mut cmd = toolchain::command_for(&inv.program).map_err(|fmt| {
        if let Some(ref p) = temp_prompt_file {
            let _ = std::fs::remove_file(p);
        }
        format!(
            "无法启动「{}」（{}）：{}",
            cli.name,
            inv.program,
            toolchain::describe_format(fmt)
        )
    })?;
    cmd.args(&inv.args)
        .current_dir(&root)
        .stdin(if inv.use_stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // 注入工具链环境变量 + UTF-8 编码提示
    let env = toolchain::build_env(&settings);
    cmd.envs(env);
    cmd.env("PYTHONIOENCODING", "utf-8");

    let mut child = cmd.spawn().map_err(|e| {
        if let Some(ref p) = temp_prompt_file {
            let _ = std::fs::remove_file(p);
        }
        format!("启动「{}」失败：{}", cli.name, e)
    })?;

    let pid = child.id();
    insert_pid(run_id, pid);
    let cancel = Arc::new(AtomicBool::new(false));
    insert_cancel(run_id, cancel.clone());

    // 若使用 stdin 传参，立即写入完整 UTF-8 提示词并关闭 stdin（触发 CLI 开始响应）
    if inv.use_stdin {
        if let Some(mut stdin) = child.stdin.take() {
            let payload = full_prompt.into_bytes();
            std::thread::spawn(move || {
                let _ = stdin.write_all(&payload);
                let _ = stdin.flush();
            });
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let app_bg = app.clone();
    let tid = team_id.clone();
    let k_id = task_id.clone();
    let display = inv.display.clone();

    std::thread::spawn(move || {
        let t0 = Instant::now();
        let app_out = app_bg.clone();
        let tid_out = tid.clone();
        let kid_out = k_id.clone();
        let h_out = stdout.map(|out| {
            std::thread::spawn(move || {
                pump_cli_stream(out, app_out, run_id, tid_out, kid_out, false);
            })
        });

        let app_err = app_bg.clone();
        let tid_err = tid.clone();
        let kid_err = k_id.clone();
        let h_err = stderr.map(|err| {
            std::thread::spawn(move || {
                pump_cli_stream(err, app_err, run_id, tid_err, kid_err, true);
            })
        });

        let status = child.wait();
        if let Some(h) = h_out {
            let _ = h.join();
        }
        if let Some(h) = h_err {
            let _ = h.join();
        }
        remove_pid(run_id);
        remove_cancel(run_id);
        if let Some(ref p) = temp_prompt_file {
            let _ = std::fs::remove_file(p);
        }

        let duration_ms = t0.elapsed().as_millis() as u64;
        let cancelled = cancel.load(Ordering::Relaxed);
        let (ok, exit_code, error) = match status {
            Ok(st) => {
                let code = st.code();
                if cancelled {
                    (false, code, "已中止".into())
                } else if st.success() {
                    (true, code, String::new())
                } else {
                    (false, code, format!("进程退出码 {:?}", code))
                }
            }
            Err(e) => (false, None, format!("等待进程异常：{}", e)),
        };

        let _ = app_bg.emit(
            "team-task-done",
            TeamTaskDoneEvent {
                run_id,
                team_id: tid,
                task_id: k_id,
                ok,
                exit_code,
                duration_ms,
                error,
            },
        );
    });

    Ok(TeamWorkerStarted {
        run_id,
        command: display,
    })
}

/// 停止某个正在运行的团队成员（终止子进程树或标记取消内置 API）
#[tauri::command]
pub fn team_kill_worker(run_id: u32) -> Result<(), String> {
    if let Some(flag) = LIVE_CANCELS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .and_then(|m| m.get(&run_id).cloned())
    {
        flag.store(true, Ordering::Relaxed);
    }
    if acp::is_running(run_id) {
        return Ok(());
    }
    let pid = LIVE_PIDS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&run_id));
    if let Some(p) = pid {
        kill_process_tree(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::ai::AiCliStatus;

    #[test]
    fn api_routes_are_isolated_and_validate_models() {
        let mut base = config::AppSettings::default();
        base.local_llm_enabled = true;
        base.ai_profiles.push(config::AiProfile {
            id: "test".into(), name: "Demo".into(), provider: "anthropic".into(),
            model: "alpha".into(), models: vec!["beta".into()], ..Default::default()
        });
        let mut copy = base.clone();
        assert!(api_engine(&mut copy, r#"profile:["test","beta"]"#).unwrap().is_some());
        assert!(!copy.local_llm_enabled);
        assert_eq!(copy.ai_model, "beta");
        assert_eq!(copy.ai_provider, "anthropic");
        assert!(base.local_llm_enabled);
        assert!(api_engine(&mut copy, r#"profile:["test","unknown"]"#).is_err());
    }

    fn mock_cli(id: &str, cmd: &str, tpl: &str, path: &str) -> AiCliStatus {
        AiCliStatus {
            acp: false,
            id: id.into(),
            name: id.into(),
            command: cmd.into(),
            args: String::new(),
            task_template: tpl.into(),
            found: !path.is_empty(),
            path: path.into(),
            install_hint: String::new(),
            custom: false,
        }
    }

    #[test]
    fn resolve_invocation_supports_stdin_prompt_and_file_templates() {
        // 1) stdin 模式（Claude Code / Codex）
        let claude = mock_cli("claude", "claude", "claude -p", r"C:\npm\claude.cmd");
        let inv = resolve_worker_invocation(&claude, "分析架构", None).unwrap();
        assert_eq!(inv.program, r"C:\npm\claude.cmd");
        assert_eq!(inv.args, vec!["-p"]);
        assert!(inv.use_stdin);
        assert!(!inv.needs_prompt_file);

        // 2) inline {prompt} 模式（多行自动单行化）
        let oc = mock_cli("opencode", "opencode", "opencode run {prompt}", "");
        let inv2 = resolve_worker_invocation(&oc, "line1\nline2", None).unwrap();
        assert_eq!(inv2.args, vec!["run", "line1 line2"]);
        assert!(!inv2.use_stdin);

        // 3) {prompt_file} 模式（Aider）
        let aider = mock_cli("aider", "aider", "aider --message-file {prompt_file} --yes", "");
        let inv3 = resolve_worker_invocation(&aider, "fix bug", Some("p.txt")).unwrap();
        assert_eq!(inv3.args, vec!["--message-file", "p.txt", "--yes"]);
        assert!(inv3.needs_prompt_file);
        assert!(!inv3.use_stdin);
    }

    #[test]
    fn strip_ansi_cleans_escape_codes() {
        assert_eq!(strip_ansi("\x1b[32mOK\x1b[0m 普通文本"), "OK 普通文本");
        assert_eq!(strip_ansi("plain text"), "plain text");
        assert_eq!(strip_ansi("\x1b]0;title\x07done"), "done");
    }

    #[test]
    fn dangerous_template_is_rejected() {
        let bad = mock_cli("bad", "rm", "rm -rf /", "");
        assert!(resolve_worker_invocation(&bad, "hi", None).is_err());
    }

    #[test]
    fn teams_persistence_roundtrip_and_cap() {
        let dir = std::env::temp_dir().join(format!("easyide-team-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let runs = vec![TeamRunDoc {
            id: "t1".into(),
            title: "订单重构团队".into(),
            goal: "重构导出接口并补单测".into(),
            mode: "parallel".into(),
            created: "2026-11-25 15:00".into(),
            updated: "2026-11-25 15:05".into(),
            status: "done".into(),
            tasks: vec![TeamTaskDoc {
                id: "k1".into(),
                role: "架构分析".into(),
                cli_id: "claude".into(),
                cli_name: "Claude Code".into(),
                prompt: "梳理导出链路".into(),
                status: "done".into(),
                command_preview: "claude -p".into(),
                duration_ms: Some(3200),
                exit_code: Some(0),
                output: "分析完成".into(),
                error: String::new(),
            }],
        }];
        save_teams(&dir, &runs).unwrap();
        let loaded = load_teams(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "订单重构团队");
        assert_eq!(loaded[0].tasks[0].exit_code, Some(0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
