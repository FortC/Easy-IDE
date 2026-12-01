//! Git 轻量集成：status / diff / log / tag —— 全部 shell 调用 git 命令行，不引 libgit2。
//! commit/push 等写操作不提供命令，交给 AI Agent 走确认门执行。

use super::{BlameLine, CommitInfo, FileStatus, VcsStatus};
use crate::config;
use crate::toolchain;
use std::path::Path;
use tauri::AppHandle;

/// git 可执行：settings.git_path 非空用之 → toolchain 自动探测取绝对路径 → 裸名 "git" 兜底
fn git_exe(app: Option<&AppHandle>) -> String {
    let settings = match app {
        Some(a) => config::load_settings(a),
        None => config::load_settings_standalone(),
    };
    let prefer = settings.git_path.trim();
    if !prefer.is_empty() {
        return prefer.to_string();
    }
    let info = toolchain::detect("git", "");
    if info.found && !info.path.is_empty() {
        return info.path;
    }
    "git".to_string()
}

/// 执行 git（stdout 为结果）；非零退出向上层返回 stderr 文本
fn git_exec(app: &AppHandle, root: &Path, args: &[&str]) -> Result<String, String> {
    git_exec_opt(Some(app), root, args)
}

fn git_exec_opt(app: Option<&AppHandle>, root: &Path, args: &[&str]) -> Result<String, String> {
    let (code, stdout, stderr) = git_raw_opt(app, root, args)?;
    if code != 0 {
        // 非 repo（"not a git repository"）等场景向上层返回错误文本
        return Err(stderr.trim().to_string());
    }
    Ok(stdout)
}

/// 执行 git 返回 (退出码, stdout, stderr)，仅启动失败报错。
/// `git diff --no-index` 等场景退出码 1 = "有差异"，是有效结果，由调用方自行判定。
fn git_raw(app: &AppHandle, root: &Path, args: &[&str]) -> Result<(i32, String, String), String> {
    git_raw_opt(Some(app), root, args)
}

fn git_raw_opt(
    app: Option<&AppHandle>,
    root: &Path,
    args: &[&str],
) -> Result<(i32, String, String), String> {
    let git = git_exe(app);
    // .cmd 走 cmd /C、.exe 直接启动；git_path 配成 Unix 脚本/未知格式时给可读报错（不裸报 os error 193）
    let mut cmd = toolchain::command_for(&git).map_err(|fmt| {
        format!(
            "Git 可执行路径「{}」{}，请到 设置 → 工具链 修正（需要 git.exe / git.cmd）",
            git,
            toolchain::describe_format(fmt)
        )
    })?;
    let out = cmd
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.quotepath=false",
            "-c",
            "i18n.logOutputEncoding=utf-8",
            "-c",
            "i18n.commitEncoding=utf-8",
        ])
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("git 启动失败：{}", e))?;
    Ok((
        out.status.code().unwrap_or(-1),
        crate::toolchain::decode_console_bytes(&out.stdout),
        crate::toolchain::decode_console_bytes(&out.stderr),
    ))
}

/// 是否 git 仓库。
///
/// ⚠️ 入参必须是**已解析出的仓库根目录**（`vcs::root::detect_repo_root` 的结果），
/// 而不是工作区根 —— 打开 monorepo 子目录时两者不同。
/// `.git` 在 worktree/submodule 场景下是文件，故用 `exists()` 而非 `is_dir()`。
pub fn is_repo(repo_dir: &Path) -> bool {
    repo_dir.join(".git").exists()
}

/// porcelain 行解析：XY 状态列 + 路径。
/// 重命名/复制（状态列含 R）按 " -> " 第一次出现分割取后段（新路径）；
/// 普通路径即使含 " -> " 字面量也不切分。
fn parse_porcelain_line(line: &str) -> Option<FileStatus> {
    if line.len() < 4 {
        return None;
    }
    let xy = &line[..2];
    let raw = line[3..].trim();
    let path = if xy.contains('R') {
        match raw.split_once(" -> ") {
            Some((_, new)) => new.trim().trim_matches('"').replace('\\', "/"),
            None => raw.trim_matches('"').replace('\\', "/"),
        }
    } else {
        raw.trim_matches('"').replace('\\', "/")
    };
    let status = if xy.ends_with('?') {
        "?".to_string()
    } else if xy.contains('U') || xy == "AA" || xy == "DD" {
        "C".to_string()
    } else {
        let c = xy.chars().rev().find(|c| *c != ' ').unwrap_or('M');
        c.to_string()
    };
    Some(FileStatus { path, status })
}

/// 当前分支：detached HEAD（abbrev-ref 得 "HEAD"）时显示 `HEAD@<短提交号>`
#[allow(dead_code)]
pub fn branch(app: &AppHandle, root: &Path) -> String {
    branch_opt(Some(app), root)
}

fn branch_opt(app: Option<&AppHandle>, root: &Path) -> String {
    let name = git_exec_opt(app, root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if name == "HEAD" {
        let rev = revision_opt(app, root);
        if rev.is_empty() {
            "HEAD".to_string()
        } else {
            format!("HEAD@{}", rev)
        }
    } else {
        name
    }
}

/// 短提交号（失败为空）
fn revision_opt(app: Option<&AppHandle>, root: &Path) -> String {
    git_exec_opt(app, root, &["rev-parse", "--short", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 本地领先 / 落后上游分支提交数（无上游时返回 0, 0）
fn ahead_behind_opt(app: Option<&AppHandle>, root: &Path) -> (u32, u32) {
    let Ok(text) = git_exec_opt(app, root, &["rev-list", "--left-right", "--count", "@{u}...HEAD"]) else {
        return (0, 0);
    };
    let mut parts = text.split_whitespace();
    let behind = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let ahead = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (ahead, behind)
}

/// origin 远端 URL
fn remote_url_opt(app: Option<&AppHandle>, root: &Path) -> String {
    git_exec_opt(app, root, &["remote", "get-url", "origin"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 工作区状态（porcelain 解析）。
/// `repo_dir` = 已解析的仓库根（`vcs::resolve_repo` 给出），不是工作区根。
pub fn status_opt(app: Option<&AppHandle>, repo_dir: &Path) -> VcsStatus {
    if !is_repo(repo_dir) {
        return VcsStatus {
            kind: "git".to_string(),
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
    let branch = branch_opt(app, repo_dir);
    let revision = revision_opt(app, repo_dir);
    let (ahead, behind) = ahead_behind_opt(app, repo_dir);
    let remote_url = remote_url_opt(app, repo_dir);
    let mut files = Vec::new();
    if let Ok(text) = git_exec_opt(app, repo_dir, &["status", "--porcelain", "-uall"]) {
        for line in text.lines() {
            if let Some(f) = parse_porcelain_line(line) {
                files.push(f);
            }
        }
    }
    VcsStatus {
        kind: "git".to_string(),
        is_repo: true,
        branch,
        revision,
        files,
        repo_root: None,
        nested: false,
        ahead,
        behind,
        remote_url,
    }
}

/// 单文件相对 HEAD 的 unified diff（同时覆盖已暂存与未暂存改动，用于编辑器修改行背景高亮）
pub fn diff_head_file(app: &AppHandle, root: &Path, path: &str) -> Result<String, String> {
    if let Ok(d) = git_exec(app, root, &["diff", "-U0", "HEAD", "--", path]) {
        if !d.trim().is_empty() {
            return Ok(d);
        }
    }
    if let Ok(d) = git_exec(app, root, &["diff", "-U0", "--", path]) {
        if !d.trim().is_empty() {
            return Ok(d);
        }
    }
    // 未跟踪新建文件：对比空文件，整份文件标为 added
    let (ls_code, ls_out, _) = git_raw(app, root, &["ls-files", "--error-unmatch", "--", path])?;
    if ls_code != 0 || ls_out.trim().is_empty() {
        let (code, stdout, _) = git_raw(app, root, &["diff", "-U0", "--no-index", "--", "NUL", path])?;
        if code == 0 || code == 1 {
            return Ok(stdout);
        }
    }
    Ok(String::new())
}

/// 解析 `git blame --line-porcelain` 输出为逐行提交追溯记录
fn parse_git_blame_porcelain(text: &str) -> Vec<BlameLine> {
    let mut out = Vec::new();
    let mut cur_rev = String::new();
    let mut cur_line: usize = 0;
    let mut cur_author = String::new();
    let mut cur_date = String::new();
    let mut cur_summary = String::new();

    for raw in text.lines() {
        if raw.starts_with('\t') {
            if cur_line > 0 {
                let is_uncommitted = !cur_rev.is_empty() && cur_rev.chars().all(|c| c == '0');
                let short_rev = if is_uncommitted {
                    String::new()
                } else {
                    cur_rev.chars().take(7).collect()
                };
                out.push(BlameLine {
                    line: cur_line,
                    rev: short_rev,
                    author: if is_uncommitted {
                        "未提交".to_string()
                    } else {
                        cur_author.clone()
                    },
                    date: if is_uncommitted {
                        String::new()
                    } else {
                        cur_date.clone()
                    },
                    summary: if is_uncommitted {
                        "本地未提交修改".to_string()
                    } else {
                        cur_summary.clone()
                    },
                });
                cur_line = 0;
            }
            continue;
        }
        if cur_line == 0 {
            let mut parts = raw.split_whitespace();
            if let (Some(hash), Some(_orig), Some(final_ln)) = (parts.next(), parts.next(), parts.next()) {
                if hash.len() >= 7 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                    if let Ok(ln) = final_ln.parse::<usize>() {
                        cur_rev = hash.to_string();
                        cur_line = ln;
                        cur_author.clear();
                        cur_date.clear();
                        cur_summary.clear();
                    }
                }
            }
            continue;
        }
        if let Some(v) = raw.strip_prefix("author ") {
            cur_author = v.trim().to_string();
        } else if let Some(v) = raw.strip_prefix("author-time ") {
            if let Ok(ts) = v.trim().parse::<i64>() {
                if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                    cur_date = dt.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string();
                }
            }
        } else if let Some(v) = raw.strip_prefix("summary ") {
            cur_summary = v.trim().to_string();
        }
    }
    out
}

/// 获取单文件逐行提交追溯（`git blame --line-porcelain`）
pub fn blame_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    path: &str,
) -> Result<Vec<BlameLine>, String> {
    let text = git_exec_opt(app, root, &["blame", "--line-porcelain", "--", path])?;
    Ok(parse_git_blame_porcelain(&text))
}

/// 单文件 unified diff
pub fn diff_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    path: &str,
) -> Result<String, String> {
    let d = git_exec_opt(app, root, &["diff", "--", path])?;
    if !d.trim().is_empty() {
        return Ok(d);
    }
    // 未跟踪文件：diff against /dev/null（Windows 用 NUL）。
    // `git diff --no-index` 退出码 1 表示"发现差异"，是有效 diff，不能当错误吞掉。
    let (code, stdout, _stderr) =
        git_raw_opt(app, root, &["diff", "--no-index", "--", "NUL", path])?;
    match code {
        0 | 1 => Ok(stdout),
        // NUL 不可用等异常：保持"没有差异内容"语义
        _ => Ok(String::new()),
    }
}

/// 最近提交
pub fn log_opt(app: Option<&AppHandle>, root: &Path, limit: usize) -> Vec<CommitInfo> {
    let mut out = Vec::new();
    let Ok(text) = git_exec_opt(
        app,
        root,
        &["log", "-n", &limit.to_string(), "--pretty=%h%x09%an · %ad%x09%s", "--date=short"],
    ) else {
        return out;
    };
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        if let (Some(hash), Some(date), Some(subject)) = (parts.next(), parts.next(), parts.next()) {
            out.push(CommitInfo {
                hash: hash.to_string(),
                date: date.to_string(),
                subject: subject.to_string(),
            });
        }
    }
    out
}

/// 本地分支列表（当前分支排首位）
pub fn branches(app: &AppHandle, root: &Path) -> Vec<String> {
    git_exec(app, root, &["branch", "--format=%(HEAD)%(refname:short)"])
        .map(|text| {
            let mut cur = Vec::new();
            let mut others = Vec::new();
            for line in text.lines() {
                let l = line.trim();
                if let Some(rest) = l.strip_prefix('*') {
                    let b = rest.trim();
                    if !b.is_empty() {
                        cur.push(b.to_string());
                    }
                } else if !l.is_empty() {
                    others.push(l.to_string());
                }
            }
            cur.extend(others);
            cur
        })
        .unwrap_or_default()
}

/// 校验分支名不含非法字符或选项前缀
fn validate_branch(name: &str) -> Result<String, String> {
    let b = name.trim();
    if b.is_empty()
        || b.starts_with('-')
        || b.contains("..")
        || b.chars().any(|c| c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
    {
        return Err(format!("非法分支名：{}", name));
    }
    Ok(b.to_string())
}

/// 截断超大 diff/show 输出（按 UTF-8 字符边界），防巨型二进制/lockfile 拖卡弹窗
fn cap_output(s: String, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s;
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("\n…（内容过长已截断）");
    out
}

/// 推送：若新分支尚未绑定上游，自动回退 `git push -u origin <当前分支>`
fn smart_push(
    app: &AppHandle,
    root: &Path,
    run: &impl Fn(Vec<String>) -> Result<(String, String), String>,
) -> Result<(String, String), String> {
    match run(vec!["push".into()]) {
        Ok(ok) => Ok(ok),
        Err(err) => {
            let low = err.to_lowercase();
            if low.contains("no upstream branch") || low.contains("set-upstream") {
                let cur = branch(app, root);
                if !cur.is_empty() && !cur.starts_with("HEAD") {
                    return run(vec!["push".into(), "-u".into(), "origin".into(), cur]);
                }
            }
            Err(err)
        }
    }
}

/// 将路径追加写入 `.gitignore`（去重）
fn append_gitignore(root: &Path, paths: &[String]) -> Result<(String, String), String> {
    if paths.is_empty() {
        return Err("请先选择要忽略的文件或目录".into());
    }
    let gi_path = root.join(".gitignore");
    let existing = std::fs::read_to_string(&gi_path).unwrap_or_default();
    let existing_lines: std::collections::HashSet<&str> =
        existing.lines().map(str::trim).collect();
    let mut added = Vec::new();
    for p in paths {
        let norm = p.trim().trim_start_matches("./").replace('\\', "/");
        if norm.is_empty() {
            continue;
        }
        let entry = if root.join(&norm).is_dir() && !norm.ends_with('/') {
            format!("{}/", norm)
        } else {
            norm
        };
        if !existing_lines.contains(entry.as_str()) {
            added.push(entry);
        }
    }
    if added.is_empty() {
        return Ok(("update .gitignore".into(), "所选路径已在 .gitignore 中".into()));
    }
    let mut next = existing;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    for line in &added {
        next.push_str(line);
        next.push('\n');
    }
    std::fs::write(&gi_path, next).map_err(|e| format!("写入 .gitignore 失败：{}", e))?;
    Ok(("update .gitignore".into(), format!("已加入 .gitignore：{}", added.join("、"))))
}

/// 执行安全参数化的 Git 常见操作（全程 argv 直传，零 shell 拼接）
pub fn exec_action(
    app: &AppHandle,
    root: &Path,
    action: &str,
    paths: &[String],
    message: Option<&str>,
    branch_arg: Option<&str>,
) -> Result<(String, String), String> {
    let run = |args: Vec<String>| -> Result<(String, String), String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let display = format!("git {}", refs.join(" "));
        let (code, stdout, stderr) = git_raw(app, root, &refs)?;
        let combined = [stdout.trim(), stderr.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if code != 0 {
            return Err(if combined.is_empty() {
                format!("{} 执行失败（退出码 {}）", display, code)
            } else {
                combined
            });
        }
        Ok((display, combined))
    };

    match action {
        "update" | "pull" => run(vec!["pull".into()]),
        "pull_rebase" => run(vec!["pull".into(), "--rebase".into()]),
        "push" => smart_push(app, root, &run),
        "fetch" => run(vec!["fetch".into(), "--all".into(), "--prune".into()]),
        "add" => {
            if paths.is_empty() {
                run(vec!["add".into(), "-A".into()])
            } else {
                let mut a = vec!["add".into(), "--".into()];
                a.extend(paths.iter().cloned());
                run(a)
            }
        }
        "unstage" => {
            if paths.is_empty() {
                run(vec!["reset".into(), "HEAD".into()])
            } else {
                let mut a = vec!["reset".into(), "HEAD".into(), "--".into()];
                a.extend(paths.iter().cloned());
                run(a)
            }
        }
        "commit" | "commit_push" | "commit_amend" | "commit_amend_push" => {
            let amend = action == "commit_amend" || action == "commit_amend_push";
            let do_push = action == "commit_push" || action == "commit_amend_push";
            let msg = message.unwrap_or("").trim();
            if !amend && msg.is_empty() {
                return Err("请填写提交说明".into());
            }
            if !paths.is_empty() {
                let mut add_args = vec!["add".into(), "--".into()];
                add_args.extend(paths.iter().cloned());
                run(add_args)?;
            } else {
                run(vec!["add".into(), "-A".into()])?;
            }
            let mut c_args = vec!["commit".into()];
            if amend {
                c_args.push("--amend".into());
            }
            if msg.is_empty() {
                c_args.push("--no-edit".into());
            } else {
                c_args.push("-m".into());
                c_args.push(msg.to_string());
            }
            if !paths.is_empty() && !amend {
                c_args.push("--".into());
                c_args.extend(paths.iter().cloned());
            }
            let (cmd1, out1) = run(c_args)?;
            if do_push {
                let (cmd2, out2) = smart_push(app, root, &run)?;
                let merged = [out1, out2]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok((format!("{} && {}", cmd1, cmd2), merged))
            } else {
                Ok((cmd1, out1))
            }
        }
        "revert" => {
            if paths.is_empty() {
                return Err("请先选择要回滚的文件或目录".into());
            }
            // 区分已在 HEAD 中的路径与仅新增暂存（尚未进 HEAD）的路径，避免 `checkout HEAD --` 报 pathspec 错误
            let mut in_head = Vec::new();
            let mut staged_only = Vec::new();
            for p in paths {
                let is_dir = root.join(p).is_dir();
                if is_dir || p == "." {
                    in_head.push(p.clone());
                    continue;
                }
                let head_spec = format!("HEAD:{}", p);
                let (code, _, _) = git_raw(app, root, &["cat-file", "-e", &head_spec])?;
                if code == 0 {
                    in_head.push(p.clone());
                } else {
                    // 检查是否在暂存区（新 add 的文件）：取消暂存即可，不删磁盘原文件
                    let (ls_code, ls_out, _) = git_raw(app, root, &["ls-files", "--", p])?;
                    if ls_code == 0 && !ls_out.trim().is_empty() {
                        staged_only.push(p.clone());
                    }
                }
            }
            if in_head.is_empty() && staged_only.is_empty() {
                return Err("所选文件尚未纳入 Git 版本控制，无需回滚".into());
            }
            let mut cmds = Vec::new();
            let mut outs = Vec::new();
            if !staged_only.is_empty() {
                let mut unstage = vec!["reset".into(), "HEAD".into(), "--".into()];
                unstage.extend(staged_only);
                let (c, o) = run(unstage)?;
                cmds.push(c);
                if !o.is_empty() {
                    outs.push(o);
                }
            }
            if !in_head.is_empty() {
                let mut unstage = vec!["reset".into(), "HEAD".into(), "--".into()];
                unstage.extend(in_head.iter().cloned());
                let _ = run(unstage);
                let mut co = vec!["checkout".into(), "HEAD".into(), "--".into()];
                co.extend(in_head);
                let (c, o) = run(co)?;
                cmds.push(c);
                if !o.is_empty() {
                    outs.push(o);
                }
            }
            Ok((cmds.join(" && "), outs.join("\n")))
        }
        "resolve_mine" | "resolve_theirs" => {
            if paths.is_empty() {
                return Err("请先选择冲突文件".into());
            }
            let side = if action == "resolve_mine" { "--ours" } else { "--theirs" };
            let mut co = vec!["checkout".into(), side.into(), "--".into()];
            co.extend(paths.iter().cloned());
            let (c1, o1) = run(co)?;
            let mut add = vec!["add".into(), "--".into()];
            add.extend(paths.iter().cloned());
            let (c2, o2) = run(add)?;
            let merged = [o1, o2].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
            Ok((format!("{} && {}", c1, c2), merged))
        }
        "ignore" => append_gitignore(root, paths),
        "stash" => {
            let msg = message.unwrap_or("").trim();
            if msg.is_empty() {
                run(vec!["stash".into(), "push".into(), "-u".into()])
            } else {
                run(vec!["stash".into(), "push".into(), "-u".into(), "-m".into(), msg.to_string()])
            }
        }
        "stash_pop" => run(vec!["stash".into(), "pop".into()]),
        "checkout" => {
            let b = validate_branch(branch_arg.unwrap_or(""))?;
            run(vec!["checkout".into(), b])
        }
        "create_branch" => {
            let b = validate_branch(branch_arg.unwrap_or(""))?;
            run(vec!["checkout".into(), "-b".into(), b])
        }
        "merge" => {
            let b = validate_branch(branch_arg.unwrap_or(""))?;
            run(vec!["merge".into(), b])
        }
        "delete_branch" => {
            let b = validate_branch(branch_arg.unwrap_or(""))?;
            run(vec!["branch".into(), "-d".into(), b])
        }
        "show_commit" => {
            let rev = validate_branch(branch_arg.unwrap_or(""))?;
            let (c, o) = run(vec!["show".into(), "--stat".into(), "--patch".into(), "-n".into(), "1".into(), rev])?;
            Ok((c, cap_output(o, 45_000)))
        }
        other => Err(format!("不支持的 Git 操作：{}", other)),
    }
}

/// 标签列表
pub fn tags(app: &AppHandle, root: &Path) -> Vec<String> {
    git_exec(app, root, &["tag", "--sort=-creatordate"])
        .map(|t| t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// 变更文件（增量包基线）：baseline..HEAD + 未提交修改
pub fn changed_since(
    app: &AppHandle,
    root: &Path,
    baseline: &str,
) -> Result<Vec<FileStatus>, String> {
    let mut out: Vec<FileStatus> = Vec::new();
    let text = git_exec(app, root, &["diff", "--name-status", baseline, "HEAD"])?;
    for line in text.lines() {
        let mut parts = line.split('\t');
        let Some(st) = parts.next() else { continue };
        let status = st.chars().next().unwrap_or('M').to_string();
        // R100\told\tnew：取新路径
        let paths: Vec<&str> = parts.collect();
        let path = paths.last().copied().unwrap_or_default().to_string();
        if !path.is_empty() {
            out.push(FileStatus { path, status });
        }
    }
    // 工作区未提交（M/A，不含删除）
    if let Ok(wt) = git_exec(app, root, &["status", "--porcelain"]) {
        for line in wt.lines() {
            if let Some(f) = parse_porcelain_line(line) {
                let status = if f.status == "?" { "?" } else { "M" };
                if !out.iter().any(|x| x.path == f.path) {
                    out.push(FileStatus { path: f.path, status: status.to_string() });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_line_parse_shape() {
        // 解析逻辑内联在 status()，此处验证字段抽取的字符串约定
        let line = "M  src/A.java";
        assert_eq!(&line[..2], "M ");
        assert_eq!(line[3..].trim(), "src/A.java");
        let untracked = "?? docs/new.md";
        assert!(untracked[..2].ends_with('?'));
        let renamed = "R  old/x.md -> new/x.md";
        let path = renamed[3..].trim().rsplit(" -> ").next().unwrap();
        assert_eq!(path, "new/x.md");
    }

    #[test]
    fn porcelain_rename_split_only_for_renamed() {
        let renamed = parse_porcelain_line("R  old/x.md -> new/x.md").unwrap();
        assert_eq!(renamed.path, "new/x.md");
        assert_eq!(renamed.status, "R");
        // 普通路径含 " -> " 字面量不再误切
        let plain = parse_porcelain_line("M  docs/a -> b.md").unwrap();
        assert_eq!(plain.path, "docs/a -> b.md");
        assert_eq!(plain.status, "M");
        let untracked = parse_porcelain_line("?? docs/new.md").unwrap();
        assert_eq!(untracked.status, "?");
        assert_eq!(untracked.path, "docs/new.md");
        // 带引号的重命名：取引号内的新路径
        let quoted = parse_porcelain_line("R  \"old name.md\" -> \"new name.md\"").unwrap();
        assert_eq!(quoted.path, "new name.md");
    }

    #[test]
    fn parses_git_blame_porcelain_committed_and_uncommitted() {
        let sample = "\
3a8b9c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f6a7b 1 1 1
author cyuhao
author-time 1764140000
summary 修复登录接口超时
filename src/App.java
\tpublic class App {
0000000000000000000000000000000000000000 2 2 1
author Not Committed Yet
author-time 1764140100
summary Version of src/App.java from index
filename src/App.java
\t    int x = 1;
";
        let rows = parse_git_blame_porcelain(sample);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].line, 1);
        assert_eq!(rows[0].rev, "3a8b9c1");
        assert_eq!(rows[0].author, "cyuhao");
        assert_eq!(rows[0].summary, "修复登录接口超时");
        assert_eq!(rows[1].line, 2);
        assert_eq!(rows[1].rev, "");
        assert_eq!(rows[1].author, "未提交");
    }
}
