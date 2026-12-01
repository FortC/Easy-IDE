//! EasyIDE CLI 与内置 MCP 服务端共用的核心业务操作层（纯 Rust，零 Tauri AppHandle 依赖）。
//! 复用桌面端同一套代码索引缓存、笔记引擎、项目探测、安全路径护栏与危险命令硬拦截。

use crate::automation::{self, InstanceRecord};
use crate::code_index::engine::{parallel_text_search, CodeIndexEngine};
use crate::code_index::extract;
use crate::config;
use crate::index::engine::IndexEngine;
use crate::maven::pom;
use crate::project_model;
use crate::recipe::store as recipe_store;
use crate::skills;
use crate::state::{ensure_writable_in_vault, safe_join};
use crate::toolchain;
use crate::vcs::{self, VcsKind};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// 统一 CLI 错误类型（携带规范退出码，便于外部 Agent / 脚本精确分支处理）
#[derive(Debug, Clone)]
pub struct CliError {
    /// 1=运行错误, 2=参数错误, 3=安全策略拦截, 4=无运行中 IDE 实例
    pub code: i32,
    pub message: String,
}

impl CliError {
    pub fn runtime(msg: impl Into<String>) -> Self {
        Self { code: 1, message: msg.into() }
    }
    pub fn usage(msg: impl Into<String>) -> Self {
        Self { code: 2, message: msg.into() }
    }
    pub fn blocked(msg: impl Into<String>) -> Self {
        Self { code: 3, message: msg.into() }
    }
    pub fn no_instance(msg: impl Into<String>) -> Self {
        Self { code: 4, message: msg.into() }
    }
}

pub type CliResult<T = Value> = Result<T, CliError>;

/// 规范化工作区绝对路径（不存在或非目录直接报错）
pub fn resolve_workspace(opt: Option<&Path>) -> CliResult<PathBuf> {
    let raw = match opt {
        Some(p) => p.to_path_buf(),
        None => std::env::current_dir()
            .map_err(|e| CliError::runtime(format!("获取当前工作目录失败：{}", e)))?,
    };
    let meta = std::fs::metadata(&raw)
        .map_err(|e| CliError::usage(format!("无法访问工作区「{}」：{}", raw.display(), e)))?;
    if !meta.is_dir() {
        return Err(CliError::usage(format!(
            "工作区路径不是目录：{}",
            raw.display()
        )));
    }
    let abs = std::fs::canonicalize(&raw).unwrap_or(raw);
    Ok(strip_win_verbatim(&abs))
}

/// 去掉 Windows `\\?\` 长路径前缀，确保缓存 hash 与桌面端 `vault.root` 完全一致
pub fn strip_win_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// 加载并增量同步代码索引（复用与桌面端完全相同的缓存文件）
pub fn load_code_index(root: &Path, rebuild: bool) -> CodeIndexEngine {
    let cfg_dir = config::config_dir_standalone();
    let cache_path = CodeIndexEngine::cache_path(&cfg_dir, root);
    let mut engine = if rebuild {
        CodeIndexEngine::default()
    } else {
        CodeIndexEngine::load_cache(&cache_path).unwrap_or_default()
    };
    engine.refresh_against_disk(root);
    engine.save_cache(&cache_path);
    engine
}

/// 加载并增量同步笔记索引（复用与桌面端完全相同的缓存文件）
pub fn load_note_index(root: &Path, rebuild: bool) -> IndexEngine {
    let cfg_dir = config::config_dir_standalone();
    let cache_path = IndexEngine::cache_path(&cfg_dir, root);
    let mut engine = if rebuild {
        IndexEngine::default()
    } else {
        IndexEngine::load_cache(&cache_path).unwrap_or_default()
    };
    engine.refresh_against_disk(root);
    engine.save_cache(&cache_path);
    engine
}

// ---------------- 项目概览 / 目录 / 索引 ----------------

pub fn workspace_info(root: &Path) -> CliResult<Value> {
    let model = project_model::detect(root);
    let vcs_st = vcs::status_standalone(root, None);
    let code_idx = load_code_index(root, false);
    let live_instances: Vec<Value> = automation::list_live_instances()
        .into_iter()
        .map(|i| {
            json!({
                "pid": i.pid,
                "port": i.port,
                "version": i.version,
                "workspace": i.workspace,
                "started_at": i.started_at,
            })
        })
        .collect();
    let recipes = recipe_store::list(root);
    let run_configs = crate::commands::run_config::load_configs_payload(root);
    Ok(json!({
        "workspace": root.to_string_lossy().replace('\\', "/"),
        "project": model,
        "vcs": {
            "kind": vcs_st.kind,
            "is_repo": vcs_st.is_repo,
            "branch": vcs_st.branch,
            "revision": vcs_st.revision,
            "changed_files": vcs_st.files.len(),
            "ahead": vcs_st.ahead,
            "behind": vcs_st.behind,
            "repo_root": vcs_st.repo_root,
        },
        "index": {
            "text_files": code_idx.files.len(),
            "symbol_files": code_idx.symbols.len(),
        },
        "recipes_count": recipes.len(),
        "run_configs_count": run_configs.configs.len(),
        "live_ide_instances": live_instances,
    }))
}

pub fn list_tree(root: &Path, rel: Option<&str>, depth: usize) -> CliResult<Value> {
    let depth = depth.clamp(1, 8);
    fn walk(root: &Path, rel: Option<&str>, cur_depth: usize, max_depth: usize) -> CliResult<Vec<Value>> {
        let entries = crate::commands::fsops::list_dir_entries(root, rel)
            .map_err(|e| CliError::runtime(e))?;
        let mut out = Vec::with_capacity(entries.len());
        for e in entries {
            if e.is_dir && crate::code_index::engine::is_excluded_dir(&e.name) {
                continue;
            }
            if e.is_dir && cur_depth < max_depth {
                let children = walk(root, Some(&e.path), cur_depth + 1, max_depth)?;
                out.push(json!({
                    "name": e.name,
                    "path": e.path,
                    "is_dir": true,
                    "children": children,
                }));
            } else {
                out.push(json!({
                    "name": e.name,
                    "path": e.path,
                    "is_dir": e.is_dir,
                    "kind": e.kind,
                }));
            }
        }
        Ok(out)
    }
    let items = walk(root, rel, 1, depth)?;
    Ok(json!({
        "root": root.to_string_lossy().replace('\\', "/"),
        "path": rel.unwrap_or(""),
        "depth": depth,
        "entries": items,
    }))
}

pub fn rebuild_indexes(root: &Path) -> CliResult<Value> {
    let t0 = Instant::now();
    let code_idx = load_code_index(root, true);
    let note_idx = load_note_index(root, true);
    Ok(json!({
        "workspace": root.to_string_lossy().replace('\\', "/"),
        "text_files": code_idx.files.len(),
        "symbol_files": code_idx.symbols.len(),
        "notes": note_idx.notes.len(),
        "duration_ms": t0.elapsed().as_millis() as u64,
    }))
}

// ---------------- 多维检索 ----------------

pub fn search_files(root: &Path, query: &str, limit: usize) -> CliResult<Value> {
    if query.trim().is_empty() {
        return Err(CliError::usage("缺少搜索关键字"));
    }
    let idx = load_code_index(root, false);
    let hits = idx.search_files(query, limit.clamp(1, 500));
    Ok(json!({
        "query": query,
        "count": hits.len(),
        "hits": hits,
    }))
}

pub fn search_symbols(
    root: &Path,
    query: &str,
    kinds: Option<&[String]>,
    limit: usize,
) -> CliResult<Value> {
    if query.trim().is_empty() {
        return Err(CliError::usage("缺少符号关键字"));
    }
    let idx = load_code_index(root, false);
    let hits = idx.search_symbols(query, kinds, limit.clamp(1, 500));
    Ok(json!({
        "query": query,
        "count": hits.len(),
        "hits": hits,
    }))
}

pub fn file_outline(root: &Path, rel: &str) -> CliResult<Value> {
    let full = safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let text = std::fs::read_to_string(&full)
        .map_err(|e| CliError::runtime(format!("读取文件失败：{}", e)))?;
    let norm = rel.replace('\\', "/");
    let syms = extract::extract(&norm, &text);
    Ok(json!({
        "path": norm,
        "language": extract::lang_of(&norm),
        "count": syms.len(),
        "symbols": syms,
    }))
}

pub fn search_text(
    root: &Path,
    query: &str,
    case_sensitive: bool,
    limit: usize,
) -> CliResult<Value> {
    if query.trim().is_empty() {
        return Err(CliError::usage("缺少全文搜索关键字"));
    }
    let idx = load_code_index(root, false);
    let candidates = idx.search_candidates();
    let hits = parallel_text_search(root, &candidates, query, case_sensitive, limit.clamp(1, 1000));
    Ok(json!({
        "query": query,
        "case_sensitive": case_sensitive,
        "count": hits.len(),
        "hits": hits,
    }))
}

// ---------------- 安全受控文件操作 ----------------

const MAX_CLI_READ_BYTES: u64 = 8 * 1024 * 1024;

pub fn file_read(
    root: &Path,
    rel: &str,
    from_line: Option<usize>,
    to_line: Option<usize>,
) -> CliResult<Value> {
    let full = safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let meta = std::fs::metadata(&full)
        .map_err(|e| CliError::runtime(format!("文件不存在或不可读：{}", e)))?;
    if meta.len() > MAX_CLI_READ_BYTES {
        return Err(CliError::runtime(format!(
            "文件过大（{:.1} MB），超过单次读取上限 8 MB",
            meta.len() as f64 / (1024.0 * 1024.0)
        )));
    }
    let raw = std::fs::read_to_string(&full)
        .map_err(|e| CliError::runtime(format!("读取文件失败：{}", e)))?;
    let all_lines: Vec<&str> = raw.lines().collect();
    let total_lines = all_lines.len();
    let (start, end, content) = if from_line.is_some() || to_line.is_some() {
        let s = from_line.unwrap_or(1).max(1);
        let e = to_line.unwrap_or(total_lines.max(1)).min(total_lines.max(1));
        if s > e || total_lines == 0 {
            (s, e, String::new())
        } else {
            (s, e, all_lines[s - 1..e].join("\n"))
        }
    } else {
        (1, total_lines, raw)
    };
    Ok(json!({
        "path": rel.replace('\\', "/"),
        "total_lines": total_lines,
        "from_line": start,
        "to_line": end,
        "bytes": meta.len(),
        "content": content,
    }))
}

pub fn file_write(root: &Path, rel: &str, content: &str, dry_run: bool) -> CliResult<Value> {
    let full = ensure_writable_in_vault(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let old = std::fs::read_to_string(&full).unwrap_or_default();
    let norm = rel.replace('\\', "/");
    let diff = crate::difflib::unified_diff(&old, content, &norm);
    if !dry_run {
        config::atomic_write_checked(&full, content.as_bytes()).map_err(CliError::runtime)?;
    }
    Ok(json!({
        "path": norm,
        "dry_run": dry_run,
        "changed": old != content,
        "bytes": content.len(),
        "diff": diff,
    }))
}

pub fn file_patch(
    root: &Path,
    rel: &str,
    old_snippet: &str,
    new_snippet: &str,
    replace_all: bool,
    dry_run: bool,
) -> CliResult<Value> {
    if old_snippet.is_empty() {
        return Err(CliError::usage("patch 的 --old 内容不能为空"));
    }
    let full = ensure_writable_in_vault(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let current = std::fs::read_to_string(&full)
        .map_err(|e| CliError::runtime(format!("读取目标文件失败：{}", e)))?;
    let occurrences = current.matches(old_snippet).count();
    if occurrences == 0 {
        return Err(CliError::runtime("未在目标文件中找到匹配的旧文本片段"));
    }
    if occurrences > 1 && !replace_all {
        return Err(CliError::runtime(format!(
            "目标文本在文件中命中 {} 次，请提供更精确上下文或传 --all 全部替换",
            occurrences
        )));
    }
    let updated = if replace_all {
        current.replace(old_snippet, new_snippet)
    } else {
        current.replacen(old_snippet, new_snippet, 1)
    };
    let norm = rel.replace('\\', "/");
    let diff = crate::difflib::unified_diff(&current, &updated, &norm);
    if !dry_run {
        config::atomic_write_checked(&full, updated.as_bytes()).map_err(CliError::runtime)?;
    }
    Ok(json!({
        "path": norm,
        "dry_run": dry_run,
        "replacements": if replace_all { occurrences } else { 1 },
        "diff": diff,
    }))
}

pub fn file_diff(root: &Path, rel: &str, new_content: &str) -> CliResult<Value> {
    let full = safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let old = std::fs::read_to_string(&full).unwrap_or_default();
    let norm = rel.replace('\\', "/");
    let diff = crate::difflib::unified_diff(&old, new_content, &norm);
    Ok(json!({
        "path": norm,
        "changed": old != new_content,
        "diff": diff,
    }))
}

// ---------------- VCS / Maven / Notes / Docs / Skills / Recipes / RunConfigs ----------------

pub fn vcs_status(root: &Path, kind: Option<&str>) -> CliResult<Value> {
    let k = kind.and_then(VcsKind::parse);
    let st = vcs::status_standalone(root, k);
    serde_json::to_value(st).map_err(|e| CliError::runtime(e.to_string()))
}

pub fn vcs_diff(root: &Path, rel: &str, kind: Option<&str>) -> CliResult<Value> {
    let k = kind.and_then(VcsKind::parse);
    let diff = vcs::diff_file_standalone(root, k, rel).map_err(CliError::runtime)?;
    Ok(json!({
        "path": rel.replace('\\', "/"),
        "diff": diff,
    }))
}

pub fn vcs_log(root: &Path, limit: usize, kind: Option<&str>) -> CliResult<Value> {
    let k = kind.and_then(VcsKind::parse);
    let commits = vcs::log_standalone(root, k, limit.clamp(1, 200)).map_err(CliError::runtime)?;
    Ok(json!({
        "count": commits.len(),
        "commits": commits,
    }))
}

pub fn vcs_blame(root: &Path, rel: &str, kind: Option<&str>) -> CliResult<Value> {
    let k = kind.and_then(VcsKind::parse);
    let lines = vcs::blame_file_standalone(root, k, rel).map_err(CliError::runtime)?;
    Ok(json!({
        "path": rel.replace('\\', "/"),
        "count": lines.len(),
        "lines": lines,
    }))
}

pub fn maven_modules(root: &Path) -> CliResult<Value> {
    let tree = pom::scan_module_tree(root);
    Ok(json!({
        "count": tree.len(),
        "modules": tree,
    }))
}

pub fn maven_deps(root: &Path, module: Option<&str>) -> CliResult<Value> {
    let rel = module.unwrap_or("");
    if !rel.is_empty() {
        safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    }
    let deps = pom::module_dependencies(root, rel);
    Ok(json!({
        "module": rel,
        "count": deps.len(),
        "dependencies": deps,
    }))
}

pub fn notes_list(root: &Path, tag: Option<&str>) -> CliResult<Value> {
    let idx = load_note_index(root, false);
    let mut notes = idx.all_notes();
    if let Some(tg) = tag.map(|s| s.trim().trim_start_matches('#').to_lowercase()).filter(|s| !s.is_empty()) {
        let prefix = format!("{}/", tg);
        notes.retain(|n| {
            n.tags.iter().any(|x| {
                let xl = x.to_lowercase();
                xl == tg || xl.starts_with(&prefix)
            })
        });
    }
    Ok(json!({
        "count": notes.len(),
        "notes": notes,
    }))
}

pub fn notes_tags(root: &Path) -> CliResult<Value> {
    let idx = load_note_index(root, false);
    let tags = idx.tag_counts();
    Ok(json!({
        "count": tags.len(),
        "tags": tags,
    }))
}

pub fn notes_backlinks(root: &Path, rel: &str) -> CliResult<Value> {
    let _ = safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?;
    let idx = load_note_index(root, false);
    let norm = rel.replace('\\', "/");
    let links = idx.backlinks(&norm);
    Ok(json!({
        "path": norm,
        "count": links.len(),
        "backlinks": links,
    }))
}

pub fn docs_scan(root: &Path) -> CliResult<Value> {
    let state = crate::docs_hub::hub::load_state(root);
    let docs = crate::docs_hub::hub::scan(root, &state);
    Ok(json!({
        "count": docs.len(),
        "docs": docs,
    }))
}

pub fn skills_list(root: &Path) -> CliResult<Value> {
    let list = skills::list_all_skills(Some(root));
    Ok(json!({
        "count": list.len(),
        "skills": list,
    }))
}

pub fn skill_read(root: &Path, id_or_path: &str) -> CliResult<Value> {
    let q = id_or_path.trim();
    if q.is_empty() {
        return Err(CliError::usage("请指定技能 ID 或路径"));
    }
    let all = skills::list_all_skills(Some(root));
    let resolved_path = all
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(q) || m.name.eq_ignore_ascii_case(q))
        .map(|m| m.path.clone())
        .unwrap_or_else(|| q.to_string());
    let detail = skills::read_skill_detail(Some(root), &resolved_path)
        .map_err(CliError::runtime)?;
    serde_json::to_value(detail).map_err(|e| CliError::runtime(e.to_string()))
}

pub fn recipes_list(root: &Path) -> CliResult<Value> {
    let list = recipe_store::list(root);
    let enriched: Vec<Value> = list
        .into_iter()
        .map(|r| {
            let platform_ok = recipe_store::platform_matches(&r);
            let (fp_ok, changed_files) = recipe_store::check_fingerprint(root, &r);
            let state = if !platform_ok {
                "invalid"
            } else if !fp_ok {
                "stale"
            } else {
                "valid"
            };
            json!({
                "id": r.id(),
                "action": r.action,
                "variant": r.variant,
                "command": r.command,
                "cwd": r.cwd,
                "state": state,
                "changed_files": changed_files,
                "trusted": r.meta.trusted,
                "version": r.meta.version,
            })
        })
        .collect();
    Ok(json!({
        "count": enriched.len(),
        "recipes": enriched,
    }))
}

pub fn run_configs_list(root: &Path) -> CliResult<Value> {
    let payload = crate::commands::run_config::load_configs_payload(root);
    serde_json::to_value(payload).map_err(|e| CliError::runtime(e.to_string()))
}

// ---------------- 受控命令执行（工具链环境注入 + 危险命令硬拦截 + 超时清理） ----------------

pub fn exec_command(
    root: &Path,
    command: &str,
    rel_cwd: Option<&str>,
    timeout_secs: u64,
) -> CliResult<Value> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage("待执行命令不能为空"));
    }
    if let Some(why) = crate::commands::agent::is_dangerous(trimmed) {
        return Err(CliError::blocked(format!(
            "安全策略已拦截危险命令（{}）：{}",
            why, trimmed
        )));
    }
    let cwd = match rel_cwd.map(str::trim).filter(|s| !s.is_empty()) {
        Some(rel) => safe_join(root, rel).map_err(|e| CliError::blocked(e.to_string()))?,
        None => root.to_path_buf(),
    };
    let settings = config::load_settings_standalone();
    let env = toolchain::build_env_for_workspace(&settings, Some(root));
    let mut cmd = crate::commands::agent::build_shell_command(trimmed);
    cmd.current_dir(&cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in &env {
        cmd.env(k, v);
    }

    let t0 = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| CliError::runtime(format!("启动命令失败：{}", e)))?;
    let pid = child.id();

    let out_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            toolchain::decode_console_bytes(&buf)
        })
    });
    let err_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            toolchain::decode_console_bytes(&buf)
        })
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.clamp(1, 1800));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = toolchain::hidden_new("taskkill")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .output();
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(_) => break None,
        }
    };

    let stdout = out_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = err_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let exit_code = status.and_then(|s| s.code());

    if timed_out {
        return Err(CliError::runtime(format!(
            "命令执行超时（{}s），已终止进程树 PID {}",
            timeout_secs, pid
        )));
    }
    Ok(json!({
        "command": trimmed,
        "cwd": cwd.to_string_lossy().replace('\\', "/"),
        "exit_code": exit_code,
        "success": exit_code == Some(0),
        "duration_ms": t0.elapsed().as_millis() as u64,
        "stdout": stdout,
        "stderr": stderr,
    }))
}

// ---------------- 在线 IDE 实例桥接操作 ----------------

pub fn ide_resolve(pid: Option<u32>, workspace: Option<&Path>) -> CliResult<InstanceRecord> {
    let list = automation::list_live_instances();
    automation::select_instance(&list, pid, workspace).map_err(CliError::no_instance)
}

pub fn ide_call(
    pid: Option<u32>,
    workspace: Option<&Path>,
    method: &str,
    params: Value,
) -> CliResult<Value> {
    let inst = ide_resolve(pid, workspace)?;
    automation::call_instance(&inst, method, params).map_err(CliError::runtime)
}

pub fn ide_instances() -> CliResult<Value> {
    let list: Vec<Value> = automation::list_live_instances()
        .into_iter()
        .map(|i| {
            json!({
                "pid": i.pid,
                "port": i.port,
                "version": i.version,
                "workspace": i.workspace,
                "started_at": i.started_at,
            })
        })
        .collect();
    Ok(json!({
        "count": list.len(),
        "instances": list,
    }))
}

/// 启动新的 EasyIDE GUI 实例打开指定工作区（寻找同目录的 EasyIDE.exe）
pub fn launch_ide_gui(vault_dir: &Path) -> CliResult<Value> {
    let gui_name = if cfg!(windows) { "EasyIDE.exe" } else { "easyide" };
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(gui_name)))
        .filter(|p| p.is_file())
        .ok_or_else(|| CliError::runtime(format!("未在 CLI 同目录找到 {}", gui_name)))?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("--vault").arg(vault_dir);
    let child = cmd
        .spawn()
        .map_err(|e| CliError::runtime(format!("启动 EasyIDE 失败：{}", e)))?;
    Ok(json!({
        "launched": true,
        "pid": child.id(),
        "exe": exe.to_string_lossy(),
        "workspace": vault_dir.to_string_lossy().replace('\\', "/"),
    }))
}

// ---------------- 环境诊断与 CLI 自描述 Schema ----------------

pub fn doctor_report() -> CliResult<Value> {
    let settings = config::load_settings_standalone();
    let cfg_dir = config::config_dir_standalone();
    let (cli_exe, cli_found) = automation::locate_cli_binary();
    let cli_in_path = cli_exe
        .parent()
        .map(automation::is_dir_in_user_path)
        .unwrap_or(false);
    let instances = automation::list_live_instances();
    let vaults = config::load_vaults_standalone();
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "config_dir": cfg_dir.to_string_lossy(),
        "cli_exe": cli_exe.to_string_lossy(),
        "cli_found": cli_found,
        "cli_in_path": cli_in_path,
        "automation_bridge_enabled": settings.automation_bridge_enabled,
        "known_vaults_count": vaults.len(),
        "live_ide_instances": instances.iter().map(|i| json!({
            "pid": i.pid,
            "port": i.port,
            "workspace": i.workspace,
            "version": i.version,
        })).collect::<Vec<_>>(),
        "toolchain": {
            "jdk": toolchain::detect("jdk", &settings.jdk_path),
            "maven": toolchain::detect("maven", &settings.maven_path),
            "node": toolchain::detect("node", &settings.node_path),
            "git": toolchain::detect("git", &settings.git_path),
            "svn": toolchain::detect("svn", &settings.svn_path),
        },
        "mcp_config": serde_json::from_str::<Value>(&automation::build_mcp_config_snippet(&cli_exe, cli_in_path)).unwrap_or(Value::Null),
    }))
}
