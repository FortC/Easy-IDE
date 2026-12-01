//! SVN 轻量集成：status / diff / log / 基线变更 / 更新 / 提交 / 回滚 / 清理等，全部参数化调用 svn 命令行。

use super::{BlameLine, CommitInfo, FileStatus, VcsStatus};
use crate::config;
use crate::toolchain;
use std::path::Path;
use tauri::AppHandle;

/// svn 可执行：settings.svn_path 非空用之 → toolchain 自动探测取绝对路径 → 裸名 "svn" 兜底
fn svn_exe(app: Option<&AppHandle>) -> String {
    let settings = match app {
        Some(a) => config::load_settings(a),
        None => config::load_settings_standalone(),
    };
    let prefer = settings.svn_path.trim();
    if !prefer.is_empty() {
        return prefer.to_string();
    }
    let info = toolchain::detect("svn", "");
    if info.found && !info.path.is_empty() {
        return info.path;
    }
    "svn".to_string()
}

/// 执行 svn 返回 `(stdout, stderr)`；始终加 `--non-interactive` 防止认证/证书弹窗在无窗口后台挂死
fn svn_exec_raw(app: &AppHandle, root: &Path, args: &[&str]) -> Result<(String, String), String> {
    svn_exec_raw_opt(Some(app), root, args)
}

fn svn_exec_raw_opt(
    app: Option<&AppHandle>,
    root: &Path,
    args: &[&str],
) -> Result<(String, String), String> {
    let svn = svn_exe(app);
    // .cmd 走 cmd /C、.exe 直接启动；svn_path 配成 Unix 脚本/未知格式时给可读报错（不裸报 os error 193）
    let mut cmd = toolchain::command_for(&svn).map_err(|fmt| {
        format!(
            "SVN 可执行路径「{}」{}，请到 设置 → 工具链 修正（需要 svn.exe / svn.cmd）",
            svn,
            toolchain::describe_format(fmt)
        )
    })?;
    let out = cmd
        .arg("--non-interactive")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("SVN 启动失败：{}", e))?;
    let stdout = toolchain::decode_console_bytes(&out.stdout);
    let stderr = toolchain::decode_console_bytes(&out.stderr);
    if !out.status.success() {
        let err = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("svn {} 执行失败", args.first().copied().unwrap_or_default())
        };
        return Err(err);
    }
    Ok((stdout, stderr))
}

/// 执行 svn（stdout 为结果）
fn svn_exec(app: &AppHandle, root: &Path, args: &[&str]) -> Result<String, String> {
    svn_exec_raw_opt(Some(app), root, args).map(|(stdout, _)| stdout)
}

fn svn_exec_opt(app: Option<&AppHandle>, root: &Path, args: &[&str]) -> Result<String, String> {
    svn_exec_raw_opt(app, root, args).map(|(stdout, _)| stdout)
}

/// 是否 SVN 工作副本。
///
/// ⚠️ 入参必须是**已解析出的工作副本根目录**（`vcs::root::detect_repo_root` 的结果）。
/// 兼容 1.7+（根单个 `.svn`）与 1.6（每目录一个 `.svn`）—— 后者由
/// `detect_repo_root` 的「取最浅命中」收敛到工作副本根，这里只做存在性判断。
pub fn is_repo(repo_dir: &Path) -> bool {
    repo_dir.join(".svn").exists()
}

/// svn status / diff --summarize 行解析：前 7 列必须是 ASCII 状态位，路径从第 8 列起。
/// 过滤中文 SVN 输出的摘要/冲突分隔行，杜绝 `&line[7..]` 落在中文 UTF-8 字节中间 panic。
fn parse_status_line(line: &str) -> Option<(char, &str)> {
    let line = line.trim_end_matches('\r');
    if line.is_empty() {
        return None;
    }
    if line.len() < 8 || !line.is_char_boundary(7) || !line.as_bytes()[..7].iter().all(|b| b.is_ascii()) {
        return None;
    }
    let st = line.as_bytes()[0] as char;
    if st == '-' || st == ' ' && line.as_bytes()[1..7].iter().all(|b| *b == b' ') {
        // 过滤 `--- 变更列表` 或无状态标志的附加说明行
        if st == '-' {
            return None;
        }
    }
    let path = &line[7..];
    Some((st, path.strip_prefix(' ').unwrap_or(path)))
}

/// svn 状态字母 → 统一五类：A 新增 / D 删除或缺失 / ? 未跟踪 / C 冲突 / 其余（M/R/~/…）→ M
fn map_status(st: char) -> &'static str {
    match st {
        'A' => "A",
        'D' | '!' => "D",
        '?' => "?",
        'C' => "C",
        _ => "M",
    }
}

/// svn info → (branch, revision, decoded_url)：优先走 `--xml`（恒为 UTF-8 且不受中文界面本地化影响），回退文本解析
fn info_opt(app: Option<&AppHandle>, root: &Path) -> (String, String, String) {
    if let Ok(xml) = svn_exec_opt(app, root, &["info", "--xml"]) {
        if let Some(parsed) = parse_info_xml(&xml) {
            return parsed;
        }
    }
    let Ok(text) = svn_exec_opt(app, root, &["info"]) else {
        return (String::new(), String::new(), String::new());
    };
    let mut url = String::new();
    let mut rev = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("URL:") {
            url = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Revision:").or_else(|| line.strip_prefix("版本:")) {
            rev = v.trim().to_string();
        }
    }
    let branch = branch_from_url(&url);
    let revision = if rev.is_empty() { String::new() } else { format!("r{}", rev) };
    (branch, revision, percent_decode(&url))
}

/// 解析 `svn info --xml` 中的 `<url>` 与 `<entry revision="...">`
fn parse_info_xml(xml: &str) -> Option<(String, String, String)> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let entry = doc.descendants().find(|n| n.has_tag_name("entry"))?;
    let rev = entry.attribute("revision").unwrap_or("").trim();
    let url = entry
        .children()
        .find(|n| n.has_tag_name("url"))
        .and_then(|n| n.text())
        .unwrap_or("")
        .trim();
    let branch = branch_from_url(url);
    let revision = if rev.is_empty() { String::new() } else { format!("r{}", rev) };
    Some((branch, revision, percent_decode(url)))
}

/// RFC 3986 UTF-8 百分号解码（不把 `+` 当空格，避免误伤仓库名里的 `+`）。
/// 解决中文 SVN 路径在 `svn info` 中返回 `%E4%B8%AD%E6%B5%B7%E6%B2%B9erp` 导致界面显示乱码的问题。
fn percent_decode(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// URL 尾段：/trunk → "trunk"；/branches/x → "branches/x"；其他取最后一段（自动百分号解码中文路径）
fn branch_from_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return String::new();
    }
    let raw = if let Some(idx) = url.find("/branches/") {
        format!("branches/{}", &url[idx + "/branches/".len()..])
    } else {
        url.rsplit('/').next().unwrap_or_default().to_string()
    };
    percent_decode(&raw)
}

/// 解析 `svn status --xml`（恒为 UTF-8，中文文件名/带空格路径零乱码）
fn parse_status_xml(xml: &str) -> Option<Vec<FileStatus>> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut files = Vec::new();
    for entry in doc.descendants().filter(|n| n.has_tag_name("entry")) {
        let Some(raw_path) = entry.attribute("path") else {
            continue;
        };
        let norm = raw_path.trim().replace('\\', "/");
        if norm.is_empty() || norm == "." {
            continue;
        }
        let Some(wc) = entry.children().find(|n| n.has_tag_name("wc-status")) else {
            continue;
        };
        let item = wc.attribute("item").unwrap_or("");
        let props = wc.attribute("props").unwrap_or("none");
        let status = match item {
            "added" => "A",
            "deleted" | "missing" => "D",
            "unversioned" => "?",
            "conflicted" => "C",
            "modified" | "replaced" | "obstructed" | "incomplete" => "M",
            "normal" | "none" => match props {
                "conflicted" => "C",
                "modified" => "M",
                _ => continue,
            },
            _ => continue,
        };
        files.push(FileStatus {
            path: norm,
            status: status.to_string(),
        });
    }
    Some(files)
}

/// 工作区状态（优先走 `svn status --xml` 保证 UTF-8，失败回退文本解析）。
/// `repo_dir` = 已解析的工作副本根，不是工作区根。
pub fn status(app: &AppHandle, repo_dir: &Path) -> VcsStatus {
    status_opt(Some(app), repo_dir)
}

pub fn status_opt(app: Option<&AppHandle>, repo_dir: &Path) -> VcsStatus {
    if !is_repo(repo_dir) {
        return VcsStatus {
            kind: "svn".to_string(),
            is_repo: false,
            branch: String::new(),
            revision: String::new(),
            files: Vec::new(),
            repo_root: None,
            nested: false,
            ahead: 0,
            behind: 0,
            remote_url: String::new(),
        };
    }
    let (branch, revision, remote_url) = info_opt(app, repo_dir);
    let files = if let Ok(xml) = svn_exec_opt(app, repo_dir, &["status", "--xml"]) {
        parse_status_xml(&xml).unwrap_or_default()
    } else {
        let mut fallback = Vec::new();
        if let Ok(text) = svn_exec_opt(app, repo_dir, &["status"]) {
            for line in text.lines() {
                if let Some((st, path)) = parse_status_line(line) {
                    let norm = path.trim().replace('\\', "/");
                    if norm.is_empty() {
                        continue;
                    }
                    fallback.push(FileStatus {
                        path: norm,
                        status: map_status(st).to_string(),
                    });
                }
            }
        }
        fallback
    };
    VcsStatus {
        kind: "svn".to_string(),
        is_repo: true,
        branch,
        revision,
        files,
        repo_root: None,
        nested: false,
        ahead: 0,
        behind: 0,
        remote_url,
    }
}

/// 解析 `svn blame --xml`（UTF-8 恒定安全，无本地修改行自动标为「未提交」）
fn parse_svn_blame_xml(xml: &str) -> Option<Vec<BlameLine>> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut out = Vec::new();
    for entry in doc.descendants().filter(|n| n.has_tag_name("entry")) {
        let Some(ln) = entry.attribute("line-number").and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        if let Some(commit) = entry.children().find(|n| n.has_tag_name("commit")) {
            let rev_num = commit.attribute("revision").unwrap_or("").trim();
            let rev = if rev_num.is_empty() {
                String::new()
            } else {
                format!("r{}", rev_num)
            };
            let author = commit
                .children()
                .find(|n| n.has_tag_name("author"))
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim()
                .to_string();
            let raw_date = commit
                .children()
                .find(|n| n.has_tag_name("date"))
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim();
            let date = if raw_date.len() >= 10 {
                raw_date[..10].to_string()
            } else {
                raw_date.to_string()
            };
            out.push(BlameLine {
                line: ln,
                rev,
                author,
                date,
                summary: String::new(),
            });
        } else {
            out.push(BlameLine {
                line: ln,
                rev: String::new(),
                author: "未提交".to_string(),
                date: String::new(),
                summary: "本地未提交修改".to_string(),
            });
        }
    }
    Some(out)
}

/// 获取单文件逐行提交追溯（`svn blame --xml`）
pub fn blame_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    path: &str,
) -> Result<Vec<BlameLine>, String> {
    let xml = svn_exec_opt(app, root, &["blame", "--xml", "--", path])?;
    parse_svn_blame_xml(&xml).ok_or_else(|| "解析 SVN 提交追溯信息失败".to_string())
}

/// 单文件 unified diff（空输出 = 没有差异内容；加 `--` 防路径被当作命令行选项）
pub fn diff_file(app: &AppHandle, root: &Path, path: &str) -> Result<String, String> {
    diff_file_opt(Some(app), root, path)
}

pub fn diff_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    path: &str,
) -> Result<String, String> {
    svn_exec_opt(app, root, &["diff", "--", path])
}

/// 解析 `svn log --xml`（恒为 UTF-8，彻底消除 Windows 控制台代码页差异与日期本地化干扰）
fn parse_log_xml(xml: &str) -> Option<Vec<CommitInfo>> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut out = Vec::new();
    for entry in doc.descendants().filter(|n| n.has_tag_name("logentry")) {
        let rev = entry.attribute("revision").unwrap_or("").trim();
        if rev.is_empty() {
            continue;
        }
        let author = entry
            .children()
            .find(|n| n.has_tag_name("author"))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim();
        let raw_date = entry
            .children()
            .find(|n| n.has_tag_name("date"))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim();
        let short_date = if raw_date.len() >= 16 && raw_date.as_bytes()[10] == b'T' {
            format!("{} {}", &raw_date[..10], &raw_date[11..16])
        } else if raw_date.len() >= 10 {
            raw_date[..10].to_string()
        } else {
            raw_date.to_string()
        };
        let date = if !author.is_empty() && !short_date.is_empty() {
            format!("{} · {}", author, short_date)
        } else if !author.is_empty() {
            author.to_string()
        } else {
            short_date
        };
        let subject = entry
            .children()
            .find(|n| n.has_tag_name("msg"))
            .and_then(|n| n.text())
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string();
        out.push(CommitInfo {
            hash: format!("r{}", rev),
            subject,
            date,
        });
    }
    Some(out)
}

/// 最近提交（优先走 `svn log --xml -l N` 保证中文提交说明无乱码，回退文本解析）
pub fn log(app: &AppHandle, root: &Path, limit: usize) -> Result<Vec<CommitInfo>, String> {
    log_opt(Some(app), root, limit)
}

pub fn log_opt(
    app: Option<&AppHandle>,
    root: &Path,
    limit: usize,
) -> Result<Vec<CommitInfo>, String> {
    let limit_str = limit.to_string();
    if let Ok(xml) = svn_exec_opt(app, root, &["log", "--xml", "-l", &limit_str]) {
        if let Some(parsed) = parse_log_xml(&xml) {
            return Ok(parsed);
        }
    }
    let text = svn_exec_opt(app, root, &["log", "-l", &limit_str])?;
    Ok(parse_log(&text))
}

/// 校验 SVN 版本号（如 r1234 / 1234 / HEAD / PREV）
fn validate_svn_rev(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("HEAD") || s.eq_ignore_ascii_case("PREV") || s.eq_ignore_ascii_case("BASE") {
        return Ok(s.to_ascii_uppercase());
    }
    let digits = s.strip_prefix('r').or_else(|| s.strip_prefix('R')).unwrap_or(s);
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        return Ok(digits.to_string());
    }
    Err(format!("无效的 SVN 版本号：{}", raw))
}

/// 校验 SVN 切换/合并目标 URL（允许 http(s)://、svn://、svn+ssh://、^/...，禁止 `-` 选项注入）
fn validate_svn_target(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') || s.chars().any(|c| c.is_control()) {
        return Err(format!("无效的 SVN 目标地址：{}", raw));
    }
    Ok(s.to_string())
}

/// 截断超大 diff/log 输出
fn cap_output(s: String, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s;
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("\n…（内容过长已截断）");
    out
}

/// 执行安全参数化的 SVN 常见操作（全程 argv 直传 + `--non-interactive`，零 shell 拼接）
pub fn exec_action(
    app: &AppHandle,
    root: &Path,
    action: &str,
    paths: &[String],
    message: Option<&str>,
    target_arg: Option<&str>,
) -> Result<(String, String), String> {
    let run = |args: Vec<String>| -> Result<(String, String), String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let display = format!("svn {}", refs.join(" "));
        let (stdout, stderr) = svn_exec_raw(app, root, &refs)?;
        let combined = [stdout.trim(), stderr.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Ok((display, combined))
    };

    match action {
        "update" | "pull" => {
            let mut a = vec!["update".into()];
            if !paths.is_empty() {
                a.push("--".into());
                a.extend(paths.iter().cloned());
            }
            run(a)
        }
        "update_all" => run(vec!["update".into()]),
        "update_rev" => {
            let rev = validate_svn_rev(target_arg.unwrap_or(""))?;
            let mut a = vec!["update".into(), "-r".into(), rev];
            if !paths.is_empty() {
                a.push("--".into());
                a.extend(paths.iter().cloned());
            }
            run(a)
        }
        "add" => {
            if paths.is_empty() {
                return Err("请先选择要加入版本控制的文件或目录".into());
            }
            let mut a = vec!["add".into(), "--force".into(), "--parents".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "commit" | "commit_push" => {
            let msg = message.unwrap_or("").trim();
            if msg.is_empty() {
                return Err("请填写提交说明".into());
            }
            // 对显式勾选的文件中尚未纳入版本控制的项先自动 svn add，避免提交报「未受版本控制」
            if !paths.is_empty() {
                let st = status(app, root);
                let untracked: Vec<String> = paths
                    .iter()
                    .filter(|p| st.files.iter().any(|f| f.path == **p && f.status == "?"))
                    .cloned()
                    .collect();
                if !untracked.is_empty() {
                    let mut add_args =
                        vec!["add".into(), "--force".into(), "--parents".into(), "--".into()];
                    add_args.extend(untracked);
                    let _ = run(add_args);
                }
            }
            // 使用 UTF-8 临时提交说明文件 + `--encoding UTF-8`，杜绝 Windows 代码页导致中文提交说明乱码
            let msg_file = std::env::temp_dir()
                .join(format!("easyide-svn-msg-{}.txt", uuid::Uuid::new_v4()));
            let mut a = if std::fs::write(&msg_file, msg.as_bytes()).is_ok() {
                vec![
                    "commit".into(),
                    "-F".into(),
                    msg_file.to_string_lossy().to_string(),
                    "--encoding".into(),
                    "UTF-8".into(),
                ]
            } else {
                vec!["commit".into(), "-m".into(), msg.to_string()]
            };
            if !paths.is_empty() {
                a.push("--".into());
                a.extend(paths.iter().cloned());
            }
            let res = run(a);
            let _ = std::fs::remove_file(&msg_file);
            res.map(|(_, output)| {
                let target_hint = if paths.is_empty() {
                    String::new()
                } else {
                    format!(" -- {}", paths.join(" "))
                };
                (format!("svn commit -m \"{}\"{}", msg, target_hint), output)
            })
        }
        "revert" => {
            if paths.is_empty() {
                return Err("请先选择要回滚的文件或目录".into());
            }
            let mut a = vec!["revert".into(), "-R".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "cleanup" => {
            let mut a = vec!["cleanup".into()];
            if !paths.is_empty() {
                a.push("--".into());
                a.extend(paths.iter().cloned());
            }
            run(a)
        }
        "delete" => {
            if paths.is_empty() {
                return Err("请先选择要从 SVN 删除的文件".into());
            }
            let mut a = vec!["delete".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "delete_keep_local" => {
            if paths.is_empty() {
                return Err("请先选择要移出 SVN 控制的文件".into());
            }
            let mut a = vec!["delete".into(), "--keep-local".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "lock" => {
            if paths.is_empty() {
                return Err("请先选择要锁定的文件".into());
            }
            let mut a = vec!["lock".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "unlock" => {
            if paths.is_empty() {
                return Err("请先选择要解锁的文件".into());
            }
            let mut a = vec!["unlock".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "switch" => {
            let url = validate_svn_target(target_arg.unwrap_or(""))?;
            run(vec!["switch".into(), url])
        }
        "merge" => {
            let url = validate_svn_target(target_arg.unwrap_or(""))?;
            run(vec!["merge".into(), url])
        }
        "ignore" => {
            if paths.is_empty() {
                return Err("请先选择要忽略的文件或目录".into());
            }
            let mut ignored = Vec::new();
            for p in paths {
                let norm = p.trim().trim_end_matches('/').replace('\\', "/");
                if norm.is_empty() || norm == "." {
                    continue;
                }
                let (parent, name) = match norm.rsplit_once('/') {
                    Some((dir, n)) => (dir.to_string(), n.to_string()),
                    None => (".".to_string(), norm.clone()),
                };
                let existing = svn_exec(app, root, &["propget", "svn:ignore", "--", &parent])
                    .unwrap_or_default();
                let mut lines: Vec<String> = existing
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if !lines.iter().any(|l| l == &name) {
                    lines.push(name.clone());
                    let val = lines.join("\n");
                    run(vec!["propset".into(), "svn:ignore".into(), val, "--".into(), parent])?;
                    ignored.push(norm);
                }
            }
            if ignored.is_empty() {
                Ok(("svn propset svn:ignore".into(), "所选路径已在 svn:ignore 中".into()))
            } else {
                Ok(("svn propset svn:ignore".into(), format!("已加入 svn:ignore：{}", ignored.join("、"))))
            }
        }
        "show_commit" => {
            let rev = validate_svn_rev(target_arg.unwrap_or(""))?;
            let log_out = svn_exec(app, root, &["log", "-v", "-r", &rev]).unwrap_or_default();
            let diff_out = svn_exec(app, root, &["diff", "-c", &rev]).unwrap_or_default();
            let merged = [log_out.trim(), diff_out.trim()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            Ok((format!("svn diff -c {}", rev), cap_output(merged, 45_000)))
        }
        "resolve_mine" => {
            if paths.is_empty() {
                return Err("请先选择冲突文件".into());
            }
            let mut a = vec!["resolve".into(), "--accept".into(), "working".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        "resolve_theirs" => {
            if paths.is_empty() {
                return Err("请先选择冲突文件".into());
            }
            let mut a = vec!["resolve".into(), "--accept".into(), "theirs-full".into(), "--".into()];
            a.extend(paths.iter().cloned());
            run(a)
        }
        other => Err(format!("不支持的 SVN 操作：{}", other)),
    }
}

/// 基线选择：最近 30 个版本号（r<rev>）
pub fn tags(app: &AppHandle, root: &Path) -> Result<Vec<String>, String> {
    Ok(log(app, root, 30)?.into_iter().map(|c| c.hash).collect())
}

/// 基线之后的变更文件（增量包基线）：svn diff --summarize -r <baseline>:HEAD
pub fn changed_since(
    app: &AppHandle,
    root: &Path,
    baseline: &str,
) -> Result<Vec<FileStatus>, String> {
    let range = format!("{}:HEAD", baseline.trim());
    let text = svn_exec(app, root, &["diff", "--summarize", "-r", &range])?;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some((st, path)) = parse_status_line(line) {
            if path.is_empty() {
                continue;
            }
            out.push(FileStatus {
                path: path.to_string(),
                status: map_status(st).to_string(),
            });
        }
    }
    Ok(out)
}

/// svn log 文本解析：`r<rev> | <author> | <date>` 头行 + 空行后首个非空行作 subject
fn parse_log(text: &str) -> Vec<CommitInfo> {
    let mut out: Vec<CommitInfo> = Vec::new();
    let mut cur: Option<CommitInfo> = None;
    let mut body_started = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with("--------") {
            continue; // 分隔线
        }
        if let Some((hash, date)) = parse_log_header(line) {
            if let Some(c) = cur.take() {
                out.push(c);
            }
            cur = Some(CommitInfo { hash, subject: String::new(), date });
            body_started = false;
            continue;
        }
        if let Some(c) = cur.as_mut() {
            if c.subject.is_empty() {
                if line.trim().is_empty() {
                    body_started = true;
                } else if body_started {
                    // 空行后首个非空行作 subject（多行消息只取第一行）
                    c.subject = line.trim().to_string();
                }
            }
        }
    }
    if let Some(c) = cur.take() {
        out.push(c);
    }
    out
}

/// 头行：`r123 | alice | 2026-01-01 12:00:00 +0800 (...) | N lines`
fn parse_log_header(line: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = line.split('|').collect();
    if parts.len() < 3 {
        return None;
    }
    let rev = parts[0].trim();
    let digits = rev.strip_prefix('r')?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // parts[2] 为日期原文（其后可能还有 "N lines" 字段，不取）
    let date = parts[2].trim().to_string();
    Some((rev.to_string(), date))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_parse_and_map() {
        assert_eq!(parse_status_line("M       src/Main.java"), Some(('M', "src/Main.java")));
        assert_eq!(parse_status_line("A       docs/new.md"), Some(('A', "docs/new.md")));
        assert_eq!(parse_status_line("?       tmp/cache"), Some(('?', "tmp/cache")));
        assert_eq!(parse_status_line("!       lost.txt"), Some(('!', "lost.txt")));
        // 路径含 " -> " 字面量不误切；中文摘要行不 panic
        assert_eq!(parse_status_line("M       a -> b.md"), Some(('M', "a -> b.md")));
        assert_eq!(parse_status_line("摘要冲突：文本冲突 1 个"), None);
        assert_eq!(parse_status_line("--- 变更列表 'ignore-on-commit':"), None);
        assert_eq!(
            parse_info_xml(r#"<?xml version="1.0"?><info><entry revision="42"><url>https://svn.example.com/repo/trunk</url></entry></info>"#),
            Some(("trunk".to_string(), "r42".to_string(), "https://svn.example.com/repo/trunk".to_string()))
        );
        assert_eq!(validate_svn_rev("r32510").unwrap(), "32510");
        assert_eq!(validate_svn_rev("HEAD").unwrap(), "HEAD");
        assert!(validate_svn_rev("--force").is_err());
        assert_eq!(map_status('A'), "A");
        assert_eq!(map_status('D'), "D");
        assert_eq!(map_status('?'), "?");
        assert_eq!(map_status('M'), "M");
        assert_eq!(map_status('C'), "C");
        assert_eq!(map_status('!'), "D");
        assert_eq!(map_status('~'), "M");
        assert_eq!(map_status('R'), "M");
    }

    #[test]
    fn log_parse_subject_after_blank() {
        let text = "\
------------------------------------------------------------------------
r3 | zhangsan | 2026-01-01 10:00:00 +0800 (Thu, 01 Jan 2026) | 2 lines

修复登录超时
补充说明第二行
------------------------------------------------------------------------
r2 | lisi | 2025-12-31 09:00:00 +0800 (Wed, 31 Dec 2025) | 1 line

初始化工程
------------------------------------------------------------------------
";
        let log = parse_log(text);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].hash, "r3");
        assert_eq!(log[0].subject, "修复登录超时");
        assert!(log[0].date.starts_with("2026-01-01"));
        assert_eq!(log[1].hash, "r2");
        assert_eq!(log[1].subject, "初始化工程");
    }

    #[test]
    fn branch_from_url_tail() {
        assert_eq!(branch_from_url("https://svn.example.com/repo/trunk"), "trunk");
        assert_eq!(
            branch_from_url("https://svn.example.com/repo/branches/feature-x"),
            "branches/feature-x"
        );
        // 中文 SVN URL 百分号编码应还原为可读中文，不显示 %E4%B8%AD...
        assert_eq!(
            branch_from_url("https://svn.example.com/svn/%E4%B8%AD%E6%B5%B7%E6%B2%B9erp"),
            "中海油erp"
        );
        assert_eq!(
            branch_from_url("https://svn.example.com/svn/branches/%E6%96%B0%E5%8A%9F%E8%83%BD"),
            "branches/新功能"
        );
        assert_eq!(branch_from_url(""), "");
    }

    #[test]
    fn parse_status_and_log_xml_utf8() {
        let st_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<status><target path=".">
  <entry path="src\中文目录\Test.java"><wc-status item="modified" props="none" revision="10"/></entry>
  <entry path="docs\新建.md"><wc-status item="unversioned" props="none"/></entry>
  <entry path="old.txt"><wc-status item="deleted" props="none"/></entry>
  <entry path="ok.txt"><wc-status item="normal" props="none"/></entry>
</target></status>"#;
        let files = parse_status_xml(st_xml).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[0], FileStatus { path: "src/中文目录/Test.java".into(), status: "M".into() });
        assert_eq!(files[1], FileStatus { path: "docs/新建.md".into(), status: "?".into() });
        assert_eq!(files[2], FileStatus { path: "old.txt".into(), status: "D".into() });

        let log_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<log>
  <logentry revision="32510">
    <author>zhangsan</author>
    <date>2026-11-26T08:45:12.000000Z</date>
    <msg>修复中文提交说明显示
第二行补充</msg>
  </logentry>
</log>"#;
        let commits = parse_log_xml(log_xml).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "r32510");
        assert_eq!(commits[0].subject, "修复中文提交说明显示");
        assert_eq!(commits[0].date, "zhangsan · 2026-11-26 08:45");
    }

    #[test]
    fn parses_svn_blame_xml_utf8() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<blame><target path="App.java">
  <entry line-number="1"><commit revision="32510"><author>cyuhao</author><date>2026-11-26T08:45:12.000000Z</date></commit></entry>
  <entry line-number="2"></entry>
</target></blame>"#;
        let rows = parse_svn_blame_xml(xml).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].rev, "r32510");
        assert_eq!(rows[0].author, "cyuhao");
        assert_eq!(rows[0].date, "2026-11-26");
        assert_eq!(rows[1].rev, "");
        assert_eq!(rows[1].author, "未提交");
    }
}
