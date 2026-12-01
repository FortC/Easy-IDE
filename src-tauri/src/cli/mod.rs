//! EasyIDE CLI 工具入口（`easyide-cli`）：
//! 面向外部 AI Agent（Claude Code / Codex / Cursor / Antigravity / 脚本与 CI）的统一命令行与 MCP 接口。
//!
//! 设计原则：
//! - 零外部重依赖，冷启动毫秒级；
//! - 所有子命令支持 `--json` 输出统一结构化信封 `{ "ok": true, "data": ... }` / `{ "ok": false, "code": N, "error": "..." }`；
//! - 规范退出码：`0` 成功、`1` 运行错误、`2` 参数错误、`3` 安全策略拦截、`4` 无运行中 IDE 实例；
//! - 严格复用 EasyIDE 安全护栏（`safe_join`、`.easyide/recipes/` 写保护、`is_dangerous` 危险命令硬拦截）。

pub mod mcp;
pub mod ops;

use crate::automation;
use ops::{CliError, CliResult};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

/// `easyide-cli.exe` 进程主入口
pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with_args(&args)
}

#[derive(Default, Debug)]
struct GlobalOpts {
    workspace: Option<PathBuf>,
    pid: Option<u32>,
    json: bool,
    help: bool,
    version: bool,
}

/// 提取全局选项（支持出现在子命令之前或之后），其余参数原样保留
fn parse_global_opts(args: &[String]) -> Result<(GlobalOpts, Vec<String>), CliError> {
    let mut g = GlobalOpts::default();
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    let mut passthrough = false;
    while i < args.len() {
        let a = &args[i];
        if passthrough {
            rest.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            passthrough = true;
            rest.push(a.clone());
            i += 1;
            continue;
        }
        match a.as_str() {
            "--json" => {
                g.json = true;
                i += 1;
            }
            "-h" | "--help" => {
                g.help = true;
                i += 1;
            }
            "-V" | "--version" => {
                g.version = true;
                i += 1;
            }
            "-w" | "--workspace" => {
                let next = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--workspace 需要提供目录路径"))?;
                g.workspace = Some(PathBuf::from(next));
                i += 2;
            }
            "--pid" => {
                let next = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--pid 需要提供进程号"))?;
                let pid = next
                    .parse::<u32>()
                    .map_err(|_| CliError::usage(format!("无效的 PID：{}", next)))?;
                g.pid = Some(pid);
                i += 2;
            }
            s if s.starts_with("--workspace=") => {
                let v = &s["--workspace=".len()..];
                if v.is_empty() {
                    return Err(CliError::usage("--workspace 不能为空"));
                }
                g.workspace = Some(PathBuf::from(v));
                i += 1;
            }
            s if s.starts_with("--pid=") => {
                let v = &s["--pid=".len()..];
                let pid = v
                    .parse::<u32>()
                    .map_err(|_| CliError::usage(format!("无效的 PID：{}", v)))?;
                g.pid = Some(pid);
                i += 1;
            }
            _ => {
                rest.push(a.clone());
                i += 1;
            }
        }
    }
    Ok((g, rest))
}

fn run_with_args(args: &[String]) -> i32 {
    let (g, rest) = match parse_global_opts(args) {
        Ok(x) => x,
        Err(e) => return emit_error(false, e),
    };

    if g.version {
        if g.json {
            println!(
                "{}",
                json!({ "ok": true, "data": { "name": "easyide-cli", "version": env!("CARGO_PKG_VERSION") } })
            );
        } else {
            println!("easyide-cli {}", env!("CARGO_PKG_VERSION"));
        }
        return 0;
    }

    if rest.is_empty() || (g.help && rest.is_empty()) {
        if g.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "ok": true, "data": cli_schema() }))
                    .unwrap_or_default()
            );
        } else {
            print_root_help();
        }
        return 0;
    }

    if g.help {
        print_subcommand_help(&rest[0]);
        return 0;
    }

    // `mcp serve` 独占 stdio，直接进入 JSON-RPC 循环
    if rest[0] == "mcp" {
        if rest.get(1).map(String::as_str) == Some("serve") {
            let ws = match ops::resolve_workspace(g.workspace.as_deref()) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("[easyide-cli mcp] {}", e.message);
                    return e.code;
                }
            };
            return mcp::serve_stdio(ws, g.pid);
        }
        if rest.get(1).map(String::as_str) == Some("config") {
            let (cli_exe, _) = automation::locate_cli_binary();
            let in_path = cli_exe
                .parent()
                .map(automation::is_dir_in_user_path)
                .unwrap_or(false);
            let snippet = automation::build_mcp_config_snippet(&cli_exe, in_path);
            if g.json {
                let parsed: Value = serde_json::from_str(&snippet).unwrap_or(Value::Null);
                println!("{}", json!({ "ok": true, "data": parsed }));
            } else {
                println!("{}", snippet);
            }
            return 0;
        }
        return emit_error(g.json, CliError::usage("用法：easyide-cli mcp <serve|config>"));
    }

    match dispatch_command(&g, &rest) {
        Ok(data) => {
            if g.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "ok": true, "data": data }))
                        .unwrap_or_else(|_| r#"{"ok":true}"#.into())
                );
            } else {
                print_human(&rest, &data);
            }
            0
        }
        Err(err) => emit_error(g.json, err),
    }
}

fn emit_error(as_json: bool, err: CliError) -> i32 {
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": false,
                "code": err.code,
                "error": err.message,
            }))
            .unwrap_or_default()
        );
    } else {
        eprintln!("错误 [code={}]: {}", err.code, err.message);
    }
    err.code
}

/// 命令主分发（纯数据返回，便于单元测试直接调用）
fn dispatch_command(g: &GlobalOpts, args: &[String]) -> CliResult<Value> {
    let cmd = args[0].as_str();
    let sub = &args[1..];

    match cmd {
        "schema" => Ok(cli_schema()),
        "doctor" => ops::doctor_report(),
        "path" => handle_path_cmd(sub),
        "info" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            ops::workspace_info(&root)
        }
        "tree" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            let path = opt_str(sub, "--path");
            let depth = opt_usize(sub, "--depth")?.unwrap_or(2);
            ops::list_tree(&root, path.as_deref(), depth)
        }
        "index" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            match sub.first().map(String::as_str) {
                Some("rebuild") | None => ops::rebuild_indexes(&root),
                Some(other) => Err(CliError::usage(format!("未知 index 子命令：{}", other))),
            }
        }
        "search" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_search(&root, sub)
        }
        "file" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_file(&root, sub)
        }
        "vcs" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_vcs(&root, sub)
        }
        "maven" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_maven(&root, sub)
        }
        "notes" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_notes(&root, sub)
        }
        "docs" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            match sub.first().map(String::as_str) {
                Some("scan") | None => ops::docs_scan(&root),
                Some(other) => Err(CliError::usage(format!("未知 docs 子命令：{}", other))),
            }
        }
        "skills" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            match sub.first().map(String::as_str) {
                Some("list") | None => ops::skills_list(&root),
                Some("read") => {
                    let target = sub
                        .get(1)
                        .ok_or_else(|| CliError::usage("用法：easyide-cli skills read <id-or-path>"))?;
                    ops::skill_read(&root, target)
                }
                Some(other) => Err(CliError::usage(format!("未知 skills 子命令：{}", other))),
            }
        }
        "recipes" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            match sub.first().map(String::as_str) {
                Some("list") | None => ops::recipes_list(&root),
                Some(other) => Err(CliError::usage(format!("未知 recipes 子命令：{}", other))),
            }
        }
        "run-configs" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            match sub.first().map(String::as_str) {
                Some("list") | None => ops::run_configs_list(&root),
                Some(other) => Err(CliError::usage(format!("未知 run-configs 子命令：{}", other))),
            }
        }
        "exec" => {
            let root = ops::resolve_workspace(g.workspace.as_deref())?;
            handle_exec(&root, sub)
        }
        "ide" => handle_ide(g, sub),
        other => Err(CliError::usage(format!(
            "未知命令「{}」，运行 `easyide-cli --help` 查看全部子命令",
            other
        ))),
    }
}

fn handle_path_cmd(sub: &[String]) -> CliResult<Value> {
    let (cli_exe, cli_found) = automation::locate_cli_binary();
    let dir = cli_exe
        .parent()
        .ok_or_else(|| CliError::runtime("无法定位 easyide-cli 目录"))?;
    match sub.first().map(String::as_str).unwrap_or("status") {
        "status" => Ok(json!({
            "cli_exe": cli_exe.to_string_lossy(),
            "cli_found": cli_found,
            "in_path": automation::is_dir_in_user_path(dir),
        })),
        "install" => {
            let (in_path, msg) = automation::manage_user_path(dir, true).map_err(CliError::runtime)?;
            Ok(json!({ "in_path": in_path, "message": msg, "cli_exe": cli_exe.to_string_lossy() }))
        }
        "uninstall" => {
            let (in_path, msg) = automation::manage_user_path(dir, false).map_err(CliError::runtime)?;
            Ok(json!({ "in_path": in_path, "message": msg, "cli_exe": cli_exe.to_string_lossy() }))
        }
        other => Err(CliError::usage(format!("用法：easyide-cli path <status|install|uninstall>（收到：{}）", other))),
    }
}

fn handle_search(root: &Path, sub: &[String]) -> CliResult<Value> {
    let kind = sub.first().map(String::as_str).unwrap_or("");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    match kind {
        "files" => {
            let query = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli search files <query> [--limit N]"))?;
            let limit = opt_usize(rest, "--limit")?.unwrap_or(50);
            ops::search_files(root, query, limit)
        }
        "symbols" => {
            let query = first_positional(rest).ok_or_else(|| {
                CliError::usage("用法：easyide-cli search symbols <query> [--kind class,method] [--limit N]")
            })?;
            let limit = opt_usize(rest, "--limit")?.unwrap_or(50);
            let kinds: Option<Vec<String>> = opt_str(rest, "--kind").map(|s| {
                s.split(',')
                    .map(|k| k.trim().to_string())
                    .filter(|k| !k.is_empty())
                    .collect()
            });
            ops::search_symbols(root, query, kinds.as_deref(), limit)
        }
        "outline" => {
            let path = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli search outline <rel-path>"))?;
            ops::file_outline(root, path)
        }
        "text" => {
            let query = first_positional(rest).ok_or_else(|| {
                CliError::usage("用法：easyide-cli search text <query> [--case-sensitive] [--limit N]")
            })?;
            let cs = has_flag(rest, "--case-sensitive") || has_flag(rest, "-s");
            let limit = opt_usize(rest, "--limit")?.unwrap_or(200);
            ops::search_text(root, query, cs, limit)
        }
        _ => Err(CliError::usage(
            "用法：easyide-cli search <files|symbols|outline|text> <query> [选项]",
        )),
    }
}

fn handle_file(root: &Path, sub: &[String]) -> CliResult<Value> {
    let op = sub.first().map(String::as_str).unwrap_or("");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    match op {
        "read" => {
            let path = first_positional(rest).ok_or_else(|| {
                CliError::usage("用法：easyide-cli file read <rel-path> [--from-line N] [--to-line N]")
            })?;
            let from_line = opt_usize(rest, "--from-line")?;
            let to_line = opt_usize(rest, "--to-line")?;
            ops::file_read(root, path, from_line, to_line)
        }
        "write" => {
            let path = first_positional(rest).ok_or_else(|| {
                CliError::usage(
                    "用法：easyide-cli file write <rel-path> (--content <text> | --from-file <abs> | --stdin) [--dry-run]",
                )
            })?;
            let content = read_content_input(rest, "--content", "--from-file")?;
            let dry_run = has_flag(rest, "--dry-run");
            ops::file_write(root, path, &content, dry_run)
        }
        "patch" => {
            let path = first_positional(rest).ok_or_else(|| {
                CliError::usage(
                    "用法：easyide-cli file patch <rel-path> (--old <text> | --old-file <path>) (--new <text> | --new-file <path>) [--all] [--dry-run]",
                )
            })?;
            let old_text = if let Some(f) = opt_str(rest, "--old-file") {
                std::fs::read_to_string(&f)
                    .map_err(|e| CliError::runtime(format!("读取 --old-file 失败：{}", e)))?
            } else {
                opt_str(rest, "--old")
                    .ok_or_else(|| CliError::usage("patch 需要提供 --old 或 --old-file"))?
            };
            let new_text = if let Some(f) = opt_str(rest, "--new-file") {
                std::fs::read_to_string(&f)
                    .map_err(|e| CliError::runtime(format!("读取 --new-file 失败：{}", e)))?
            } else {
                opt_str(rest, "--new")
                    .ok_or_else(|| CliError::usage("patch 需要提供 --new 或 --new-file"))?
            };
            let all = has_flag(rest, "--all");
            let dry_run = has_flag(rest, "--dry-run");
            ops::file_patch(root, path, &old_text, &new_text, all, dry_run)
        }
        "diff" => {
            let path = first_positional(rest).ok_or_else(|| {
                CliError::usage(
                    "用法：easyide-cli file diff <rel-path> (--content <text> | --from-file <abs> | --stdin)",
                )
            })?;
            let content = read_content_input(rest, "--content", "--from-file")?;
            ops::file_diff(root, path, &content)
        }
        _ => Err(CliError::usage("用法：easyide-cli file <read|write|patch|diff> <rel-path> [选项]")),
    }
}

fn read_content_input(args: &[String], text_flag: &str, file_flag: &str) -> CliResult<String> {
    if let Some(t) = opt_str(args, text_flag) {
        return Ok(t);
    }
    if let Some(f) = opt_str(args, file_flag) {
        return std::fs::read_to_string(&f)
            .map_err(|e| CliError::runtime(format!("读取 {} 失败：{}", file_flag, e)));
    }
    if has_flag(args, "--stdin") {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| CliError::runtime(format!("读取 stdin 失败：{}", e)))?;
        return Ok(buf);
    }
    Err(CliError::usage(format!(
        "请提供 {}、{} 或 --stdin 作为输入内容",
        text_flag, file_flag
    )))
}

fn handle_vcs(root: &Path, sub: &[String]) -> CliResult<Value> {
    let op = sub.first().map(String::as_str).unwrap_or("status");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    let kind = opt_str(rest, "--kind");
    match op {
        "status" => ops::vcs_status(root, kind.as_deref()),
        "diff" => {
            let path = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli vcs diff <rel-path> [--kind git|svn]"))?;
            ops::vcs_diff(root, path, kind.as_deref())
        }
        "log" => {
            let limit = opt_usize(rest, "--limit")?.unwrap_or(20);
            ops::vcs_log(root, limit, kind.as_deref())
        }
        "blame" => {
            let path = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli vcs blame <rel-path> [--kind git|svn]"))?;
            ops::vcs_blame(root, path, kind.as_deref())
        }
        other => Err(CliError::usage(format!("未知 vcs 子命令：{}", other))),
    }
}

fn handle_maven(root: &Path, sub: &[String]) -> CliResult<Value> {
    let op = sub.first().map(String::as_str).unwrap_or("modules");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    match op {
        "modules" => ops::maven_modules(root),
        "deps" => {
            let module = opt_str(rest, "--module").or_else(|| first_positional(rest).map(String::from));
            ops::maven_deps(root, module.as_deref())
        }
        other => Err(CliError::usage(format!("未知 maven 子命令：{}", other))),
    }
}

fn handle_notes(root: &Path, sub: &[String]) -> CliResult<Value> {
    let op = sub.first().map(String::as_str).unwrap_or("list");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    match op {
        "list" => {
            let tag = opt_str(rest, "--tag");
            ops::notes_list(root, tag.as_deref())
        }
        "tags" => ops::notes_tags(root),
        "backlinks" => {
            let path = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli notes backlinks <rel-path>"))?;
            ops::notes_backlinks(root, path)
        }
        other => Err(CliError::usage(format!("未知 notes 子命令：{}", other))),
    }
}

fn handle_exec(root: &Path, sub: &[String]) -> CliResult<Value> {
    let mut cwd: Option<String> = None;
    let mut timeout: u64 = 120;
    let mut cmd_parts: Vec<String> = Vec::new();
    let mut i = 0;
    let mut passthrough = false;
    while i < sub.len() {
        let a = &sub[i];
        if !passthrough {
            if a == "--" {
                passthrough = true;
                i += 1;
                continue;
            }
            if a == "--cwd" {
                cwd = Some(
                    sub.get(i + 1)
                        .ok_or_else(|| CliError::usage("--cwd 需要相对目录参数"))?
                        .clone(),
                );
                i += 2;
                continue;
            }
            if a == "--timeout" {
                let raw = sub
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--timeout 需要秒数"))?;
                timeout = raw
                    .parse::<u64>()
                    .map_err(|_| CliError::usage(format!("无效的 --timeout 值：{}", raw)))?;
                i += 2;
                continue;
            }
        }
        cmd_parts.push(a.clone());
        i += 1;
    }
    let command = cmd_parts.join(" ");
    if command.trim().is_empty() {
        return Err(CliError::usage(
            "用法：easyide-cli exec [--cwd <rel>] [--timeout <sec>] -- <command>",
        ));
    }
    ops::exec_command(root, &command, cwd.as_deref(), timeout)
}

fn handle_ide(g: &GlobalOpts, sub: &[String]) -> CliResult<Value> {
    let op = sub.first().map(String::as_str).unwrap_or("instances");
    let rest = if sub.len() > 1 { &sub[1..] } else { &[] };
    // 用于路由的默认工作区：优先 --workspace，否则取当前目录（不强求存在）
    let route_ws: Option<PathBuf> = g
        .workspace
        .clone()
        .or_else(|| std::env::current_dir().ok());

    match op {
        "instances" | "ls" => ops::ide_instances(),
        "ping" => ops::ide_call(g.pid, route_ws.as_deref(), "ping", json!({})),
        "status" => ops::ide_call(g.pid, route_ws.as_deref(), "status", json!({})),
        "context" => ops::ide_call(g.pid, route_ws.as_deref(), "ide.context", json!({})),
        "focus" => ops::ide_call(g.pid, route_ws.as_deref(), "window.focus", json!({})),
        "refresh" => ops::ide_call(g.pid, route_ws.as_deref(), "ide.refresh", json!({})),
        "problems" => ops::ide_call(g.pid, route_ws.as_deref(), "ide.console.problems", json!({})),
        "open" => {
            let path = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli ide open <rel-path> [--line N] [--col N] [--focus]"))?;
            let line = opt_usize(rest, "--line")?;
            let col = opt_usize(rest, "--col")?;
            let focus = has_flag(rest, "--focus");
            let res = ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "editor.open",
                json!({ "path": path, "line": line, "col": col }),
            )?;
            if focus {
                let _ = ops::ide_call(g.pid, route_ws.as_deref(), "window.focus", json!({}));
            }
            Ok(res)
        }
        "reload" => {
            let path = first_positional(rest);
            let force = has_flag(rest, "--force");
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "editor.reload",
                json!({ "path": path, "force": force }),
            )
        }
        "save" => {
            let path = first_positional(rest);
            let all = has_flag(rest, "--all");
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "editor.save",
                json!({ "path": path, "all": all }),
            )
        }
        "notify" => {
            let message = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli ide notify <message> [--level info|success|error]"))?;
            let level = opt_str(rest, "--level").unwrap_or_else(|| "info".into());
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "ide.notify",
                json!({ "message": message, "level": level }),
            )
        }
        "view" => {
            let mut p = serde_json::Map::new();
            if let Some(v) = opt_str(rest, "--view") {
                p.insert("view".into(), json!(v));
            }
            if let Some(v) = opt_str(rest, "--left") {
                p.insert("left_tab".into(), json!(v));
            }
            if let Some(v) = opt_str(rest, "--right") {
                p.insert("right_tab".into(), json!(v));
            }
            if let Some(v) = opt_str(rest, "--console") {
                p.insert("console_tab".into(), json!(v));
            }
            ops::ide_call(g.pid, route_ws.as_deref(), "ide.view", Value::Object(p))
        }
        "open-vault" => {
            let dir_arg = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli ide open-vault <dir> [--launch]"))?;
            let abs = ops::resolve_workspace(Some(Path::new(dir_arg)))?;
            let launch = has_flag(rest, "--launch");
            match ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "ide.vault.open",
                json!({ "path": abs.to_string_lossy().replace('\\', "/") }),
            ) {
                Ok(v) => Ok(v),
                Err(e) if e.code == 4 && launch => ops::launch_ide_gui(&abs),
                Err(e) => Err(e),
            }
        }
        "console" => {
            if has_flag(rest, "--clear") {
                ops::ide_call(g.pid, route_ws.as_deref(), "ide.console.clear", json!({}))
            } else {
                let lines = opt_usize(rest, "--lines")?.unwrap_or(80);
                ops::ide_call(
                    g.pid,
                    route_ws.as_deref(),
                    "ide.console.tail",
                    json!({ "lines": lines }),
                )
            }
        }
        "run" => {
            let id = opt_str(rest, "--id");
            let name = opt_str(rest, "--name").or_else(|| first_positional(rest).map(String::from));
            let mode = opt_str(rest, "--mode").unwrap_or_else(|| "run".into());
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "ide.run_config.execute",
                json!({ "id": id, "name": name, "mode": mode }),
            )
        }
        "hot-reload" => {
            let scope = opt_str(rest, "--scope").unwrap_or_else(|| "auto".into());
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "ide.hot_reload",
                json!({ "scope": scope }),
            )
        }
        "ai" => {
            let prompt = first_positional(rest)
                .ok_or_else(|| CliError::usage("用法：easyide-cli ide ai <prompt> [--file <rel>]"))?;
            let files = collect_repeated_opt(rest, "--file");
            ops::ide_call(
                g.pid,
                route_ws.as_deref(),
                "ide.ai.ask",
                json!({ "prompt": prompt, "files": files, "open_panel": true }),
            )
        }
        other => Err(CliError::usage(format!(
            "未知 ide 子命令「{}」，可用：instances | status | context | open | reload | save | notify | refresh | focus | view | open-vault | console | problems | run | hot-reload | ai",
            other
        ))),
    }
}

// ---------------- 轻量参数提取工具 ----------------

const BOOLEAN_FLAGS: &[&str] = &[
    "--dry-run",
    "--all",
    "--stdin",
    "--case-sensitive",
    "-s",
    "--focus",
    "--force",
    "--launch",
    "--clear",
];

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn opt_str(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{}=", flag);
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = a.strip_prefix(&prefix) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

fn collect_repeated_opt(args: &[String], flag: &str) -> Vec<String> {
    let prefix = format!("{}=", flag);
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == flag {
            if let Some(v) = args.get(i + 1) {
                out.push(v.clone());
            }
            i += 2;
            continue;
        }
        if let Some(v) = a.strip_prefix(&prefix) {
            out.push(v.to_string());
        }
        i += 1;
    }
    out
}

fn opt_usize(args: &[String], flag: &str) -> CliResult<Option<usize>> {
    match opt_str(args, flag) {
        Some(raw) => raw
            .parse::<usize>()
            .map(Some)
            .map_err(|_| CliError::usage(format!("{} 需要正整数，收到：{}", flag, raw))),
        None => Ok(None),
    }
}

fn first_positional(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return args.get(i + 1).map(String::as_str);
        }
        if a.starts_with('-') {
            if BOOLEAN_FLAGS.contains(&a) || a.contains('=') {
                i += 1;
            } else {
                i += 2;
            }
            continue;
        }
        return Some(a);
    }
    None
}

// ---------------- 人类可读输出 & 帮助 / Schema ----------------

fn print_human(args: &[String], data: &Value) {
    // 若是 `file read` 或 `vcs diff` / `file diff` 等以纯文本为主的命令，直接输出正文，方便管道消费
    if args.first().map(String::as_str) == Some("file") {
        match args.get(1).map(String::as_str) {
            Some("read") => {
                if let Some(c) = data.get("content").and_then(|v| v.as_str()) {
                    println!("{}", c);
                    return;
                }
            }
            Some("diff") | Some("write") | Some("patch") => {
                if let Some(d) = data.get("diff").and_then(|v| v.as_str()) {
                    if !d.is_empty() {
                        println!("{}", d);
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    if args.first().map(String::as_str) == Some("vcs") && args.get(1).map(String::as_str) == Some("diff") {
        if let Some(d) = data.get("diff").and_then(|v| v.as_str()) {
            println!("{}", d);
            return;
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string())
    );
}

pub fn cli_schema() -> Value {
    json!({
        "name": "easyide-cli",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "EasyIDE 自动化与外部 Agent 接入 CLI（支持离线工作区操作、运行中桌面实例本地桥接与标准 MCP Stdio 服务端）",
        "global_flags": [
            { "flag": "-w, --workspace <dir>", "description": "工作区目录（默认当前目录）" },
            { "flag": "--pid <pid>", "description": "多开窗口时指定目标 EasyIDE 进程 PID" },
            { "flag": "--json", "description": "输出结构化 JSON 信封 {ok, data|error}" }
        ],
        "exit_codes": {
            "0": "成功",
            "1": "运行错误",
            "2": "参数或用法错误",
            "3": "安全策略拦截（路径越界 / 受保护配置写拦截 / 危险命令拦截）",
            "4": "未找到运行中的 EasyIDE 实例"
        },
        "commands": [
            "info",
            "tree [--path <rel>] [--depth N]",
            "index rebuild",
            "search files <query> [--limit N]",
            "search symbols <query> [--kind class,method] [--limit N]",
            "search outline <rel-path>",
            "search text <query> [--case-sensitive] [--limit N]",
            "file read <rel-path> [--from-line N] [--to-line N]",
            "file write <rel-path> (--content <text> | --from-file <abs> | --stdin) [--dry-run]",
            "file patch <rel-path> --old <text> --new <text> [--all] [--dry-run]",
            "file diff <rel-path> (--content <text> | --from-file <abs> | --stdin)",
            "vcs status|diff|log|blame [--kind git|svn]",
            "maven modules|deps [--module <rel>]",
            "notes list|tags|backlinks",
            "docs scan",
            "skills list|read <id-or-path>",
            "recipes list",
            "run-configs list",
            "exec [--cwd <rel>] [--timeout <sec>] -- <command>",
            "ide instances|status|context|open|reload|save|notify|refresh|focus|view|open-vault|console|problems|run|hot-reload|ai",
            "mcp serve | mcp config",
            "doctor",
            "path status|install|uninstall",
            "schema"
        ],
        "mcp_tools": mcp::mcp_tool_definitions(),
    })
}

fn print_root_help() {
    println!(
        r#"easyide-cli {ver} — EasyIDE 外部 Agent 接入与自动化命令行工具

用法:
  easyide-cli [全局选项] <命令> [子命令与参数]

全局选项:
  -w, --workspace <dir>   指定工作区目录（默认当前目录）
      --pid <pid>         多开窗口时指定目标 EasyIDE 进程 PID
      --json              输出结构化 JSON 信封 {{ok, data|error}}（推荐 Agent 使用）
  -V, --version           显示版本号
  -h, --help              显示帮助

工作区与代码索引（离线直达，复用 EasyIDE 缓存）:
  info                    项目探测 + VCS + 索引概览 + 活动实例
  tree                    目录树（--path <rel> --depth <N>）
  index rebuild           重建代码与笔记索引缓存
  search files <q>        模糊文件名检索（同 Ctrl+P）
  search symbols <q>      跨语言符号检索（--kind class,method）
  search outline <file>   单文件符号大纲（同 Ctrl+F12）
  search text <q>         多线程并行全文搜索（--case-sensitive --limit N）

安全文件与补丁（遵循 safe_join 与 .easyide 写保护）:
  file read <path>        读取文件（支持 --from-line N --to-line N）
  file write <path>       原子写入（--content / --from-file / --stdin，支持 --dry-run）
  file patch <path>       精确片段替换（--old/--old-file --new/--new-file --all --dry-run）
  file diff <path>        生成 unified diff

开发工具集与命令执行:
  vcs status|diff|log|blame   Git / SVN 统一查询（支持嵌套子仓）
  maven modules|deps          离线 Maven pom.xml 模块树与依赖
  notes list|tags|backlinks   Markdown 知识库查询
  docs scan                   项目文档中心分类扫描
  skills list|read <id>       探测与读取项目及本机 Skills
  recipes list                项目命令配方及构建指纹状态
  run-configs list            项目运行配置列表
  exec [--timeout N] -- <cmd> 注入 EasyIDE 工具链环境执行（含危险命令硬拦截）

在线操控运行中的 EasyIDE 窗口（127.0.0.1 令牌鉴权桥接）:
  ide instances               列出所有运行中的 EasyIDE 实例
  ide status | context        查看实时活动文件、标签、光标、问题与日志
  ide open <path> [--line N]  在 IDE 中打开文件并跳到指定行（--focus 置顶）
  ide reload | save           重载或保存打开的标签
  ide notify <msg>            弹出 IDE 通知（--level info|success|error）
  ide refresh | focus | view  刷新文件树/VCS、聚焦窗口、切换面板视图
  ide open-vault <dir>        切换目录（--launch 在未运行时自动启动 GUI）
  ide console | problems      读取控制台末尾日志或底部「问题」列表
  ide run | hot-reload        触发运行配置或小锤子免重启热构建（Ctrl+F9）
  ide ai <prompt>             向右侧 AI 面板发送指令（可重复 --file <rel>）

MCP 协议与环境接入:
  mcp serve                   启动标准 MCP Stdio 服务端（供 Claude/Codex/Cursor/Antigravity 直连）
  mcp config                  打印开箱即用的 mcpServers JSON 配置片段
  path status|install|uninstall  管理 Windows 用户 PATH 注册（免管理员）
  doctor                      检查 CLI、PATH、工具链与运行中实例状态
  schema                      输出全部命令与 MCP 工具的 JSON 规范
"#,
        ver = env!("CARGO_PKG_VERSION")
    );
}

fn print_subcommand_help(cmd: &str) {
    println!("子命令 `{}` 帮助：\n", cmd);
    print_root_help();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_tmp_workspace() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "easyide-cli-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src").join("UserService.java"),
            "package demo;\n\npublic class UserService {\n    public String greet(String name) {\n        return \"hi \" + name;\n    }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("README.md"),
            "# Demo Project\n\nSome notes with #backend tag.\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn cli_file_read_patch_write_and_security_guards() {
        let ws = mk_tmp_workspace();

        // 1) 行区间读取
        let read = ops::file_read(&ws, "src/UserService.java", Some(3), Some(5)).unwrap();
        assert_eq!(read["total_lines"], 7);
        assert!(read["content"].as_str().unwrap().contains("public class UserService"));

        // 2) dry-run patch 不改磁盘
        let dry = ops::file_patch(&ws, "src/UserService.java", "hi ", "hello ", false, true).unwrap();
        assert_eq!(dry["dry_run"], true);
        assert!(dry["diff"].as_str().unwrap().contains("-        return \"hi \" + name;"));
        assert!(std::fs::read_to_string(ws.join("src/UserService.java"))
            .unwrap()
            .contains("\"hi \""));

        // 3) 真实 patch 落盘
        let patched = ops::file_patch(&ws, "src/UserService.java", "hi ", "hello ", false, false).unwrap();
        assert_eq!(patched["replacements"], 1);
        assert!(std::fs::read_to_string(ws.join("src/UserService.java"))
            .unwrap()
            .contains("\"hello \""));

        // 4) 安全边界：拒绝路径逃逸与受保护的 .easyide/recipes 写入
        let esc = ops::file_read(&ws, "../outside.txt", None, None).unwrap_err();
        assert_eq!(esc.code, 3);
        let prot = ops::file_write(&ws, ".easyide/recipes/run.json", "{}", false).unwrap_err();
        assert_eq!(prot.code, 3);
        let prot2 = ops::file_write(&ws, ".easyide/actions.json", "[]", false).unwrap_err();
        assert_eq!(prot2.code, 3);

        // 5) 危险命令拦截
        let dang = ops::exec_command(&ws, "rm -rf /", None, 10).unwrap_err();
        assert_eq!(dang.code, 3);

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn cli_search_outline_and_mcp_jsonrpc_roundtrip() {
        let ws = mk_tmp_workspace();

        // 搜索文件 / 符号 / 大纲 / 全文
        let f_res = ops::search_files(&ws, "UserService", 10).unwrap();
        assert_eq!(f_res["count"], 1);
        let s_res = ops::search_symbols(&ws, "greet", None, 10).unwrap();
        assert!(s_res["count"].as_u64().unwrap() >= 1);
        let o_res = ops::file_outline(&ws, "src/UserService.java").unwrap();
        assert!(o_res["count"].as_u64().unwrap() >= 2);
        let t_res = ops::search_text(&ws, "UserService", false, 10).unwrap();
        assert!(t_res["count"].as_u64().unwrap() >= 1);

        // MCP initialize
        let init = mcp::handle_jsonrpc(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2024-11-05" } }),
            &ws,
            None,
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "easyide-cli");

        // MCP notification 无 id 不回包
        assert!(mcp::handle_jsonrpc(
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            &ws,
            None,
        )
        .is_none());

        // MCP tools/list
        let list = mcp::handle_jsonrpc(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            &ws,
            None,
        )
        .unwrap();
        assert!(list["result"]["tools"].as_array().unwrap().len() >= 18);

        // MCP tools/call: easyide_search_symbols
        let call = mcp::handle_jsonrpc(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "easyide_search_symbols", "arguments": { "query": "UserService" } }
            }),
            &ws,
            None,
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert!(call["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("UserService"));

        // MCP tools/call 安全拦截：写 .easyide/recipes 必须返回 isError=true
        let blocked = mcp::handle_jsonrpc(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "easyide_write_file",
                    "arguments": { "path": ".easyide/recipes/hack.json", "content": "{}" }
                }
            }),
            &ws,
            None,
        )
        .unwrap();
        assert_eq!(blocked["result"]["isError"], true);

        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn parse_global_opts_supports_flags_before_and_after_subcommand() {
        let raw: Vec<String> = vec![
            "search",
            "files",
            "App",
            "--workspace",
            "D:/demo",
            "--pid=42",
            "--json",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let (g, rest) = parse_global_opts(&raw).unwrap();
        assert!(g.json);
        assert_eq!(g.pid, Some(42));
        assert_eq!(g.workspace.unwrap(), PathBuf::from("D:/demo"));
        assert_eq!(rest, vec!["search", "files", "App"]);
    }

    #[test]
    fn cli_exec_runs_safe_command_and_captures_output() {
        let ws = mk_tmp_workspace();
        let res = ops::exec_command(&ws, "echo easyide-cli-ok", None, 15).unwrap();
        assert_eq!(res["success"], true);
        assert_eq!(res["exit_code"], 0);
        assert!(res["stdout"].as_str().unwrap().contains("easyide-cli-ok"));
        let _ = std::fs::remove_dir_all(&ws);
    }
}
