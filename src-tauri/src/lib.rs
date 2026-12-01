//! EasyIDE 入口：命令注册 + 自定义资源协议。
//! emdasset://vault/<percent-encoded 相对路径> —— 只允许读当前 vault 内文件。

mod automation;
pub mod cli;
mod code_index;
mod commands;
mod difflib;
mod config;
mod docs_hub;
mod vcs;
mod maven;
mod pkg;
mod project_model;
mod recipe;
mod skills;
mod toolchain;
mod tray;
mod updater;
mod index;
mod local_llm;
mod mcp;
mod state;

use std::path::{Component, Path, PathBuf};
use tauri::Manager;

pub fn run() {
    // PF7 冷启动分段埋点：记录 Rust 侧起点，经初始化脚本注入前端，
    // 前端可算出「窗口创建 → Vue 挂载完成」耗时，定位瓶颈在 Rust 还是 JS。
    let rust_start = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let rust_start_ms = rust_start.to_string();

    tauri::Builder::default()
        // 多实例架构：不再锁定单实例，允许同时打开多个独立的 EasyIDE 应用窗口，
        // 各自拥有独立的工作区上下文、编辑器、终端、AI 会话与运行进程。
        .plugin(tauri_plugin_dialog::init())
        .manage(state::AppState::default())
        .register_uri_scheme_protocol("emdasset", |ctx, request| {
            serve_asset(ctx.app_handle(), &request.uri().to_string())
        })
        .setup(move |app| {
            // 若上次灰度自更新中途异常中断，启动时自动按 .update-journal.json 恢复原文件
            updater::recover_interrupted_update();
            // PF7：把 Rust 启动时刻注入前端（相对 epoch 毫秒），
            // 前端 main.ts 读取 __easyideTauriStart 计算 tauri_to_mount 段
            if let Some(w) = app.get_webview_window("main") {
                let s = rust_start_ms.clone();
                let _ = w.eval(format!(
                    "window.__easyideTauriStart = {} - performance.timeOrigin;",
                    s
                ));
            }
            // 解析启动参数：支持 --vault <dir> / 裸目录路径 / 文件路径 / --new-window
            let cli_args: Vec<String> = std::env::args().skip(1).collect();
            if let Some(target) = parse_startup_args(&cli_args, |p| Path::new(p).is_dir()) {
                let st = app.state::<state::AppState>();
                if target.kind == "file" {
                    if let (Some(file), Ok(mut pf)) = (target.path.clone(), st.pending_file.lock()) {
                        *pf = Some(file);
                    }
                }
                if let Ok(mut guard) = st.startup_target.lock() {
                    *guard = Some(target);
                };
            }
            // 系统托盘：仅主实例创建（分身窗口自动跳过，关闭即干净退出）
            if let Err(e) = tray::init(app.handle()) {
                eprintln!("[托盘] 创建失败，关闭窗口将直接退出：{}", e);
            }
            // 本地 IDE 自动化桥接（127.0.0.1 随机端口 + 随机令牌，供 easyide-cli 与外部 Agent 接入）
            if config::load_settings(app.handle()).automation_bridge_enabled {
                if let Err(e) = automation::start(app.handle().clone()) {
                    eprintln!("[自动化桥接] 启动失败：{}", e);
                }
            }
            Ok(())
        })
        // 关闭请求（标题栏关闭按钮 / Alt+F4）：主实例隐藏到托盘，独立分身窗口直接退出
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if tray::minimize_to_tray_enabled() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault::list_vaults,
            commands::vault::open_vault,
            commands::vault::create_vault,
            commands::vault::close_vault,
            commands::vault::forget_vault,
            commands::vault::open_in_new_window,
            commands::vault::get_startup_target,
            commands::fsops::read_text_file,
            commands::fsops::write_text_file,
            commands::fsops::path_exists,
            commands::fsops::list_dir,
            commands::fsops::create_note,
            commands::fsops::create_folder,
            commands::fsops::rename_path,
            commands::fsops::delete_path,
            commands::fsops::reveal_in_explorer,
            commands::fsops::save_image,
            commands::fsops::write_external,
            commands::search::search_files,
            commands::search::search_content,
            commands::search::search_by_tag,
            commands::index_cmd::rebuild_index,
            commands::index_cmd::get_all_notes,
            commands::index_cmd::get_tags,
            commands::index_cmd::get_backlinks,
            commands::index_cmd::resolve_link,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::get_config_dirs,
            commands::settings::get_vault_root,
            commands::mcp_cmd::mcp_test,
            commands::mcp_cmd::mcp_sync,
            commands::settings::snippet_files,
            commands::settings::read_snippet_file,
            commands::settings::create_snippet_file,
            commands::settings::delete_snippet_file,
            commands::os_open::get_pending_file,
            commands::os_open::open_path_from_os,
            commands::os_open::open_as_temp,
            commands::os_open::save_temp_back,
            commands::os_open::register_context_menu,
            commands::os_open::unregister_context_menu,
            commands::os_open::get_file_assoc_status,
            commands::os_open::open_default_apps_settings,
            commands::fsops::import_files,
            commands::fsops::paste_clipboard_files,
            commands::fsops::read_external_binary,
            commands::fsops::list_all_files_with_mtime,
            commands::fsops::duplicate_file,
            commands::fsops::delete_files,
            commands::ai::ai_chat,
            commands::ai::ai_code_predict,
            commands::ai::ai_list_models,
            commands::ai::ai_env_hints,
            commands::ai::ai_import_local_configs,
            commands::ai::ai_cli_detect,
            commands::code_index::code_symbol_search,
            commands::code_index::code_file_symbols,
            commands::code_index::code_file_search,
            commands::code_index::code_text_search,
            commands::docs::docs_scan,
            commands::docs::docs_move,
            commands::docs::docs_ignore,
            commands::docs::docs_unignore,
            commands::docs::docs_zip,
            commands::docs::docs_generate_agents,
            commands::docs::docs_update_settings,
            commands::docs::docs_set_mapping,
            commands::docs::docs_ai_classify,
            commands::docs::docs_quick_op,
            commands::agent::agent_chat_stream,
            commands::agent::agent_cancel,
            commands::agent::agent_run_command,
            commands::agent::agent_kill_command,
            commands::agent::agent_list_running,
            commands::team::team_runs_list,
            commands::team::team_runs_save,
            commands::team::team_preview_command,
            commands::team::team_run_worker,
            commands::team::team_kill_worker,
            commands::recipe_cmd::saved_actions_list,
            commands::recipe_cmd::saved_actions_save,
            commands::recipe_cmd::saved_action_run,
            commands::run_config::run_configs_list,
            commands::run_config::run_configs_save,
            commands::run_config::run_configs_import_idea,
            commands::run_config::run_configs_scan_modules,
            commands::run_config::run_config_ensure_rebel_xml,
            commands::run_config::run_config_execute,
            commands::run_config::toolchain_list_jdks,
            commands::run_config::toolchain_detect_jrebel,
            commands::build_cmd::build_detect,
            commands::build_cmd::build_goal_run,
            commands::build_cmd::quick_sync_hot_assets,
            commands::build_cmd::build_list_frontend_targets,
            commands::agent::agent_sessions_list,
            commands::agent::agent_session_load,
            commands::agent::agent_session_save,
            commands::agent::agent_session_delete,
            skills::skills_list,
            skills::skill_read,
            skills::skill_read_resource,
            commands::agent::toolchain_detect,
            commands::tools::vcs_status,
            commands::tools::vcs_diff,
            commands::tools::vcs_log,
            commands::tools::vcs_tags,
            commands::tools::vcs_branches,
            commands::tools::vcs_exec_action,
            commands::tools::vcs_file_line_changes,
            commands::tools::vcs_blame,
            commands::tools::maven_dep_tree,
            commands::tools::maven_module_tree,
            commands::tools::maven_module_deps,
            commands::tools::maven_apply_exclusion,
            commands::tools::toolchain_refresh,
            commands::tools::idea_detect_project_config,
            commands::tools::local_llm_probe,
            commands::tools::pkg_baselines,
            commands::tools::pkg_build,
            commands::tools::pkg_history,
            commands::tools::pkg_batches_list,
            commands::tools::pkg_batches_save,
            commands::tools::pkg_build_files,
            commands::agent::diff_preview,
            commands::recipe_cmd::project_detect,
            commands::recipe_cmd::recipe_list,
            commands::recipe_cmd::recipe_get,
            commands::recipe_cmd::recipe_save,
            commands::recipe_cmd::recipe_delete,
            commands::recipe_cmd::recipe_check,
            commands::recipe_cmd::recipe_run,
            commands::recipe_cmd::recipe_trust,
            commands::recipe_cmd::recipe_record_usage,
            commands::terminal::terminal_create,
            commands::terminal::terminal_write,
            commands::terminal::terminal_resize,
            commands::terminal::terminal_kill,
            commands::terminal::terminal_alive,
            updater::updater_info,
            updater::updater_check,
            updater::updater_download,
            updater::updater_apply_and_restart,
            automation::cli_bridge_reply,
            automation::automation_info,
            automation::automation_set_enabled,
            automation::cli_path_manage,
        ])
        .build(tauri::generate_context!())
        .expect("EasyIDE 启动失败")
        .run(|_app, event| {
            // 退出清理钩子（ExitRequested 与 Exit 都幂等，重复调用安全）：
            // 杀掉所有已登记子进程树 + 终止终端 ConPTY 会话 + 清理自动化桥接实例登记，杜绝僵尸进程与残留文件
            match event {
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit => {
                    automation::stop();
                    commands::agent::kill_all_tracked();
                    commands::team::kill_all_tracked();
                    commands::terminal::kill_session();
                }
                _ => {}
            }
        });
}

fn serve_asset(app: &tauri::AppHandle, uri: &str) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{Response, StatusCode};
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap()
    };

    // emdasset://vault/<encoded-rel-path>
    let rest = match uri.strip_prefix("emdasset://vault/") {
        Some(r) => r,
        None => return not_found(),
    };
    let rel = percent_encoding::percent_decode_str(rest)
        .decode_utf8_lossy()
        .to_string();

    // 相对路径安全校验（拒绝绝对路径与 .. 穿越）
    let rel_path = Path::new(&rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return not_found();
    }

    let state = app.state::<state::AppState>();
    let guard = match state.vault.lock() {
        Ok(g) => g,
        Err(_) => return not_found(),
    };
    let vc = match guard.as_ref() {
        Some(vc) => vc,
        None => return not_found(),
    };
    let full: PathBuf = match vc.safe_join(&rel) {
        Ok(p) => p,
        Err(_) => return not_found(),
    };
    if let Ok(meta) = std::fs::metadata(&full) {
        if meta.len() > 64 * 1024 * 1024 {
            return not_found();
        }
    }

    let bytes = match std::fs::read(&full) {
        Ok(b) => b,
        Err(_) => return not_found(),
    };
    let mime = mime_of(full.extension().and_then(|e| e.to_str()).unwrap_or(""));
    Response::builder()
        .header("Content-Type", mime)
        .header("Cache-Control", "max-age=300")
        .body(bytes)
        .unwrap()
}

fn mime_of(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// 解析启动命令行参数（纯函数，便于单测）：
/// - `--vault <dir>` / `--vault=<dir>`：直接打开指定目录
/// - 裸目录路径（`is_dir(arg)` 为 true）：直接打开该目录（如资源管理器右键或终端 `EasyIDE.exe D:\proj`）
/// - 支持的源码/文档文件路径：进入系统打开文件流程
/// - `--new-window` / `--blank`：进入空白欢迎页，不自动恢复上次项目
fn parse_startup_args<F>(args: &[String], is_dir: F) -> Option<state::StartupTarget>
where
    F: Fn(&str) -> bool,
{
    let mut want_picker = false;
    let mut file_hit: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].trim();
        if a == "--vault" {
            if let Some(next) = args.get(i + 1) {
                let dir = next.trim();
                if !dir.is_empty() {
                    return Some(state::StartupTarget {
                        kind: "vault".into(),
                        path: Some(dir.to_string()),
                    });
                }
            }
            i += 2;
            continue;
        }
        if let Some(dir) = a.strip_prefix("--vault=") {
            let dir = dir.trim();
            if !dir.is_empty() {
                return Some(state::StartupTarget {
                    kind: "vault".into(),
                    path: Some(dir.to_string()),
                });
            }
            i += 1;
            continue;
        }
        if a == "--new-window" || a == "--blank" {
            want_picker = true;
            i += 1;
            continue;
        }
        if !a.is_empty() && !a.starts_with('-') {
            if is_dir(a) {
                return Some(state::StartupTarget {
                    kind: "vault".into(),
                    path: Some(a.to_string()),
                });
            }
            if commands::os_open::is_supported_os_file(a) {
                file_hit = Some(a.to_string());
            }
        }
        i += 1;
    }
    if let Some(f) = file_hit {
        return Some(state::StartupTarget {
            kind: "file".into(),
            path: Some(f),
        });
    }
    if want_picker {
        return Some(state::StartupTarget {
            kind: "picker".into(),
            path: None,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_startup_args_supports_vault_picker_dir_and_file() {
        let to_vec = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        // --vault <dir>
        let r = parse_startup_args(&to_vec(&["--vault", r"D:\proj\a"]), |_| false).unwrap();
        assert_eq!(r.kind, "vault");
        assert_eq!(r.path.as_deref(), Some(r"D:\proj\a"));

        // --vault=<dir>
        let r = parse_startup_args(&to_vec(&["--vault=D:/proj/b"]), |_| false).unwrap();
        assert_eq!(r.kind, "vault");
        assert_eq!(r.path.as_deref(), Some("D:/proj/b"));

        // --new-window
        let r = parse_startup_args(&to_vec(&["--new-window"]), |_| false).unwrap();
        assert_eq!(r.kind, "picker");
        assert_eq!(r.path, None);

        // 裸目录路径
        let r = parse_startup_args(&to_vec(&[r"D:\proj\c"]), |p| p == r"D:\proj\c").unwrap();
        assert_eq!(r.kind, "vault");
        assert_eq!(r.path.as_deref(), Some(r"D:\proj\c"));

        // 单文件
        let r = parse_startup_args(&to_vec(&[r"D:\proj\App.java"]), |_| false).unwrap();
        assert_eq!(r.kind, "file");
        assert_eq!(r.path.as_deref(), Some(r"D:\proj\App.java"));

        // 无参数
        assert!(parse_startup_args(&[], |_| false).is_none());
    }
}
