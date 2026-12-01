//! 内置 MCP (Model Context Protocol) Stdio 服务端：`easyide-cli mcp serve [--workspace <dir>]`
//! - 零外部依赖，实现标准 JSON-RPC 2.0 over stdin/stdout（换行分隔 JSON 帧）；
//! - 兼容 Claude Code / Codex / Cursor / Antigravity / Gemini CLI 等主流外部 Agent 客户端；
//! - 复用 `cli::ops` 全部安全护栏（safe_join / .easyide/recipes 写保护 / 危险命令硬拦截）。

use super::ops::{self, CliError};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// 启动 MCP stdio 主循环（stdout 仅输出 JSON-RPC 帧，诊断日志统一走 stderr）
pub fn serve_stdio(default_workspace: PathBuf, default_pid: Option<u32>) -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("JSON 解析失败：{}", e) }
                });
                let _ = writeln!(out, "{}", err_resp);
                let _ = out.flush();
                continue;
            }
        };
        if let Some(resp) = handle_jsonrpc(&msg, &default_workspace, default_pid) {
            if writeln!(out, "{}", resp).is_err() || out.flush().is_err() {
                break;
            }
        }
    }
    0
}

/// 纯函数分发单条 JSON-RPC 消息（通知无 id 返回 None，便于单元测试）
pub fn handle_jsonrpc(
    msg: &Value,
    default_workspace: &Path,
    default_pid: Option<u32>,
) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    // JSON-RPC 通知（无 id，如 notifications/initialized）按规范不回包
    if id.is_none() {
        return None;
    }
    let id = id.unwrap();

    match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(MCP_PROTOCOL_VERSION);
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": client_ver,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "easyide-cli",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "EasyIDE 本地代码索引、安全文件读写补丁、Git/SVN、Maven、文档中心、技能与运行中 IDE 桌面窗口自动化操控工具集。"
                }
            }))
        }
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": mcp_tool_definitions()
            }
        })),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let result = dispatch_tool(name, &args, default_workspace, default_pid);
            let tool_payload = match result {
                Ok(data) => {
                    let pretty = serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string());
                    json!({
                        "content": [{ "type": "text", "text": pretty }],
                        "isError": false
                    })
                }
                Err(err) => json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&json!({
                            "ok": false,
                            "code": err.code,
                            "error": err.message,
                        })).unwrap_or(err.message)
                    }],
                    "isError": true
                }),
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": tool_payload
            }))
        }
        other => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("不支持的 MCP 方法：{}", other)
            }
        })),
    }
}

fn ws_from_args(args: &Value, default_ws: &Path) -> Result<PathBuf, CliError> {
    if let Some(s) = args.get("workspace").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        ops::resolve_workspace(Some(Path::new(s)))
    } else {
        Ok(default_ws.to_path_buf())
    }
}

fn pid_from_args(args: &Value, default_pid: Option<u32>) -> Option<u32> {
    args.get("pid")
        .and_then(|v| v.as_u64())
        .map(|n| n as u32)
        .or(default_pid)
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, CliError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| CliError::usage(format!("缺少必填参数：{}", key)))
}

fn dispatch_tool(
    name: &str,
    args: &Value,
    default_ws: &Path,
    default_pid: Option<u32>,
) -> Result<Value, CliError> {
    match name {
        "easyide_project_info" => {
            let root = ws_from_args(args, default_ws)?;
            ops::workspace_info(&root)
        }
        "easyide_list_dir" => {
            let root = ws_from_args(args, default_ws)?;
            let path = args.get("path").and_then(|v| v.as_str());
            let depth = args.get("depth").and_then(|v| v.as_u64()).unwrap_or(2) as usize;
            ops::list_tree(&root, path, depth)
        }
        "easyide_search_files" => {
            let root = ws_from_args(args, default_ws)?;
            let query = req_str(args, "query")?;
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            ops::search_files(&root, query, limit)
        }
        "easyide_search_symbols" => {
            let root = ws_from_args(args, default_ws)?;
            let query = req_str(args, "query")?;
            let kinds: Option<Vec<String>> = args
                .get("kinds")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .filter(|v: &Vec<String>| !v.is_empty());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            ops::search_symbols(&root, query, kinds.as_deref(), limit)
        }
        "easyide_file_outline" => {
            let root = ws_from_args(args, default_ws)?;
            let path = req_str(args, "path")?;
            ops::file_outline(&root, path)
        }
        "easyide_search_text" => {
            let root = ws_from_args(args, default_ws)?;
            let query = req_str(args, "query")?;
            let case_sensitive = args.get("case_sensitive").and_then(|v| v.as_bool()).unwrap_or(false);
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
            ops::search_text(&root, query, case_sensitive, limit)
        }
        "easyide_read_file" => {
            let root = ws_from_args(args, default_ws)?;
            let path = req_str(args, "path")?;
            let from_line = args.get("from_line").and_then(|v| v.as_u64()).map(|n| n as usize);
            let to_line = args.get("to_line").and_then(|v| v.as_u64()).map(|n| n as usize);
            ops::file_read(&root, path, from_line, to_line)
        }
        "easyide_write_file" => {
            let root = ws_from_args(args, default_ws)?;
            let path = req_str(args, "path")?;
            let content = req_str(args, "content")?;
            let dry_run = args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(false);
            ops::file_write(&root, path, content, dry_run)
        }
        "easyide_patch_file" => {
            let root = ws_from_args(args, default_ws)?;
            let path = req_str(args, "path")?;
            let old_text = req_str(args, "old_text")?;
            let new_text = req_str(args, "new_text")?;
            let replace_all = args.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
            let dry_run = args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(false);
            ops::file_patch(&root, path, old_text, new_text, replace_all, dry_run)
        }
        "easyide_vcs_status" => {
            let root = ws_from_args(args, default_ws)?;
            let kind = args.get("kind").and_then(|v| v.as_str());
            ops::vcs_status(&root, kind)
        }
        "easyide_vcs_diff" => {
            let root = ws_from_args(args, default_ws)?;
            let path = req_str(args, "path")?;
            let kind = args.get("kind").and_then(|v| v.as_str());
            ops::vcs_diff(&root, path, kind)
        }
        "easyide_maven_modules" => {
            let root = ws_from_args(args, default_ws)?;
            if let Some(m) = args.get("module").and_then(|v| v.as_str()) {
                ops::maven_deps(&root, Some(m))
            } else {
                ops::maven_modules(&root)
            }
        }
        "easyide_docs_scan" => {
            let root = ws_from_args(args, default_ws)?;
            ops::docs_scan(&root)
        }
        "easyide_skills_list" => {
            let root = ws_from_args(args, default_ws)?;
            ops::skills_list(&root)
        }
        "easyide_skill_read" => {
            let root = ws_from_args(args, default_ws)?;
            let skill = req_str(args, "skill")?;
            ops::skill_read(&root, skill)
        }
        "easyide_exec" => {
            let root = ws_from_args(args, default_ws)?;
            let command = req_str(args, "command")?;
            let cwd = args.get("cwd").and_then(|v| v.as_str());
            let timeout = args.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(120);
            ops::exec_command(&root, command, cwd, timeout)
        }
        "easyide_ide_context" => {
            let root = ws_from_args(args, default_ws)?;
            let pid = pid_from_args(args, default_pid);
            ops::ide_call(pid, Some(&root), "ide.context", json!({}))
        }
        "easyide_ide_open" => {
            let root = ws_from_args(args, default_ws)?;
            let pid = pid_from_args(args, default_pid);
            let path = req_str(args, "path")?;
            let line = args.get("line").and_then(|v| v.as_u64());
            let col = args.get("col").and_then(|v| v.as_u64());
            let focus = args.get("focus").and_then(|v| v.as_bool()).unwrap_or(false);
            let res = ops::ide_call(
                pid,
                Some(&root),
                "editor.open",
                json!({ "path": path, "line": line, "col": col }),
            )?;
            if focus {
                let _ = ops::ide_call(pid, Some(&root), "window.focus", json!({}));
            }
            Ok(res)
        }
        "easyide_ide_action" => {
            let root = ws_from_args(args, default_ws)?;
            let pid = pid_from_args(args, default_pid);
            let action = req_str(args, "action")?;
            let payload = args.get("params").cloned().unwrap_or_else(|| json!({}));
            let method = match action {
                "instances" => return ops::ide_instances(),
                "status" => "status",
                "notify" => "ide.notify",
                "refresh" => "ide.refresh",
                "reload" => "editor.reload",
                "save" => "editor.save",
                "focus" => "window.focus",
                "view" => "ide.view",
                "console_tail" => "ide.console.tail",
                "problems" => "ide.console.problems",
                "console_clear" => "ide.console.clear",
                "hot_reload" => "ide.hot_reload",
                "run_config" => "ide.run_config.execute",
                "recipe_run" => "ide.recipe.run",
                "ai_ask" => "ide.ai.ask",
                other => {
                    return Err(CliError::usage(format!(
                        "不支持的 easyide_ide_action 动作：{}",
                        other
                    )));
                }
            };
            ops::ide_call(pid, Some(&root), method, payload)
        }
        other => Err(CliError::usage(format!("未知 MCP 工具：{}", other))),
    }
}

/// 全部对外暴露的 MCP 工具定义（同步供 `easyide-cli schema` 与 `tools/list` 共用）
pub fn mcp_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "easyide_project_info",
            "description": "获取工作区项目模型（类型/语言/模块/建议命令）、Git/SVN 状态、索引规模、配方/运行配置数及运行中 EasyIDE 实例列表。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string", "description": "可选工作区根目录绝对路径（省略则用默认工作区）" }
                }
            }
        }),
        json!({
            "name": "easyide_list_dir",
            "description": "按层级列出工作区目录结构（自动排除 .git / .svn / .easyide / node_modules / target 等构建与私有目录）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string", "description": "相对目录路径（留空表示根目录）" },
                    "depth": { "type": "integer", "description": "遍历深度 1-8，默认 2" }
                }
            }
        }),
        json!({
            "name": "easyide_search_files",
            "description": "使用 EasyIDE 索引按文件名/路径进行前缀与驼峰模糊检索（同 Ctrl+P）。",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "workspace": { "type": "string" },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 50 }
                }
            }
        }),
        json!({
            "name": "easyide_search_symbols",
            "description": "跨语言检索类、接口、方法、函数、字段等符号定义（Java/TS/JS/Vue/Python/Rust/Go/Kotlin，同 Ctrl+N）。",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "workspace": { "type": "string" },
                    "query": { "type": "string" },
                    "kinds": { "type": "array", "items": { "type": "string" }, "description": "可选过滤，如 [\"class\",\"method\"]" },
                    "limit": { "type": "integer", "default": 50 }
                }
            }
        }),
        json!({
            "name": "easyide_file_outline",
            "description": "提取单个源码文件的全部符号结构大纲（类/方法/函数/字段及行号，同 Ctrl+F12）。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string", "description": "相对路径" }
                }
            }
        }),
        json!({
            "name": "easyide_search_text",
            "description": "多线程并行全文检索工作区所有文本/源码文件（同 Ctrl+Shift+F）。",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "workspace": { "type": "string" },
                    "query": { "type": "string" },
                    "case_sensitive": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 200 }
                }
            }
        }),
        json!({
            "name": "easyide_read_file",
            "description": "安全读取工作区内文本文件（经 safe_join 边界校验），支持 from_line/to_line 行区间读取节省上下文。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string" },
                    "from_line": { "type": "integer", "description": "1 基起始行" },
                    "to_line": { "type": "integer", "description": "1 基结束行（含）" }
                }
            }
        }),
        json!({
            "name": "easyide_write_file",
            "description": "安全原子写入工作区内文件（严格拦截越界路径与 .easyide/recipes/actions/run-configs 写保护），支持 dry_run 仅返回 unified diff。",
            "inputSchema": {
                "type": "object",
                "required": ["path", "content"],
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string" },
                    "content": { "type": "string" },
                    "dry_run": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "easyide_patch_file",
            "description": "精确替换文件中的目标片段并原子落盘，返回 unified diff；默认要求唯一命中防止误改，支持 dry_run 预览。",
            "inputSchema": {
                "type": "object",
                "required": ["path", "old_text", "new_text"],
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string" },
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" },
                    "replace_all": { "type": "boolean", "default": false },
                    "dry_run": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "easyide_vcs_status",
            "description": "查询 Git / SVN 工作区状态、分支、版本号与变更文件列表（自动识别嵌套子目录仓库）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "kind": { "type": "string", "enum": ["git", "svn"] }
                }
            }
        }),
        json!({
            "name": "easyide_vcs_diff",
            "description": "获取单个文件在 Git / SVN 中的 unified diff。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string" },
                    "path": { "type": "string" },
                    "kind": { "type": "string", "enum": ["git", "svn"] }
                }
            }
        }),
        json!({
            "name": "easyide_maven_modules",
            "description": "离线解析工作区 Maven 多模块 pom.xml 树；传入 module 时返回该模块的依赖明细。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "module": { "type": "string", "description": "可选模块相对路径，省略则返回全项目模块树" }
                }
            }
        }),
        json!({
            "name": "easyide_docs_scan",
            "description": "扫描项目文档中心全部 Markdown 文档及其五级分类结果。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "easyide_skills_list",
            "description": "列出当前项目及本机已安装的 Claude / Codex / EasyIDE Skills。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "easyide_skill_read",
            "description": "安全读取指定 Skill（按 id / name / path）的完整指令正文与附属资源列表。",
            "inputSchema": {
                "type": "object",
                "required": ["skill"],
                "properties": {
                    "workspace": { "type": "string" },
                    "skill": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "easyide_exec",
            "description": "在工作区执行构建/测试/检查命令：自动注入 EasyIDE 工具链环境（JDK/Maven/Node/Git + .idea 继承），强制经过危险命令硬拦截与超时进程树清理。",
            "inputSchema": {
                "type": "object",
                "required": ["command"],
                "properties": {
                    "workspace": { "type": "string" },
                    "command": { "type": "string" },
                    "cwd": { "type": "string", "description": "可选相对子目录" },
                    "timeout_secs": { "type": "integer", "default": 120 }
                }
            }
        }),
        json!({
            "name": "easyide_ide_context",
            "description": "查询正在运行的 EasyIDE 桌面窗口实时上下文：活动文件、打开的标签、未保存脏标签、光标行列、当前面板视图、运行中进程、编译问题及控制台末尾日志。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "pid": { "type": "integer", "description": "多开窗口时可选指定目标进程 PID" }
                }
            }
        }),
        json!({
            "name": "easyide_ide_open",
            "description": "在正在运行的 EasyIDE 桌面窗口中打开指定文件并精确定位到行号/列号。",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "workspace": { "type": "string" },
                    "pid": { "type": "integer" },
                    "path": { "type": "string" },
                    "line": { "type": "integer", "description": "1 基行号" },
                    "col": { "type": "integer", "description": "1 基列号" },
                    "focus": { "type": "boolean", "default": false, "description": "是否同时置顶窗口" }
                }
            }
        }),
        json!({
            "name": "easyide_ide_action",
            "description": "向运行中的 EasyIDE 桌面窗口发送自动化动作：instances / status / notify / refresh / reload / save / focus / view / console_tail / problems / console_clear / hot_reload / run_config / recipe_run / ai_ask。",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "workspace": { "type": "string" },
                    "pid": { "type": "integer" },
                    "action": {
                        "type": "string",
                        "enum": [
                            "instances", "status", "notify", "refresh", "reload", "save",
                            "focus", "view", "console_tail", "problems", "console_clear",
                            "hot_reload", "run_config", "recipe_run", "ai_ask"
                        ]
                    },
                    "params": { "type": "object", "description": "对应动作参数（如 notify 的 {message, level}，hot_reload 的 {scope}，run_config 的 {name, mode}）" }
                }
            }
        }),
    ]
}
