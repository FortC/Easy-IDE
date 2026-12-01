//! 版本控制统一抽象（Git / SVN，只读集成）：
//! status / diff / log / tag / 基线变更 统一数据模型与分发，git 优先自动探测。
//! commit/push/update 等写操作不提供命令，交给 AI Agent 走确认门执行。

pub mod git;
pub mod root;
pub mod svn;

use root::RepoScope;
use std::path::Path;
use tauri::AppHandle;

/// 已定位的仓库：类型 + 实际仓库根（相对工作区根）
#[derive(Clone, Debug)]
pub struct Resolved {
    pub kind: VcsKind,
    pub scope: RepoScope,
    /// 探测到的仓库根绝对目录（执行 git/svn 命令的 cwd）
    pub dir: std::path::PathBuf,
}

/// 版本控制类型
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VcsKind {
    Git,
    Svn,
    /// 未检测到仓库
    None,
}

impl VcsKind {
    /// 序列化/前端徽标用短名
    pub fn as_str(self) -> &'static str {
        match self {
            VcsKind::Git => "git",
            VcsKind::Svn => "svn",
            VcsKind::None => "none",
        }
    }

    /// 命令层 kind 参数解析："git" / "svn" 强制指定；其余（含空）= 自动探测
    pub fn parse(s: &str) -> Option<VcsKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "git" => Some(VcsKind::Git),
            "svn" => Some(VcsKind::Svn),
            _ => None,
        }
    }
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct FileStatus {
    pub path: String,
    /// M 修改 / A 新增 / D 删除 / R 重命名 / ? 未跟踪
    pub status: String,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct VcsStatus {
    /// "git" | "svn" | "none"
    pub kind: String,
    pub is_repo: bool,
    /// git 分支名（detached HEAD 显示 HEAD@<短提交号>）；svn 显示 URL 尾段（trunk / branches/x）
    pub branch: String,
    /// git 短提交号；svn 显示 r<版本号>
    pub revision: String,
    pub files: Vec<FileStatus>,
    /// 仓库根相对工作区根的路径（null = 仓库根就是工作区根）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    /// 仓库根在工作区根的子目录里 —— 前端据此提示「你打开的是子目录」
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nested: bool,
    /// Git 本地领先远端的待推送提交数
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ahead: u32,
    /// Git 本地落后远端的待拉取提交数
    #[serde(default, skip_serializing_if = "is_zero")]
    pub behind: u32,
    /// 远端仓库 URL（Git origin / SVN 完整解码 URL）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remote_url: String,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct CommitInfo {
    /// git 短提交号；svn 显示 r<版本号>
    pub hash: String,
    pub subject: String,
    /// 作者时间（原文）
    pub date: String,
}

/// 探测工作区内的版本控制仓库（按 git 优先排序，可能同时返回 Git 与 Svn）。
/// 已支持向子层级扫描，见`root::detect_repo_root`。
pub fn detect_vcs(root: &Path) -> Vec<VcsKind> {
    let mut out = Vec::new();
    if root::detect_repo_root(root, ".git").is_some() {
        out.push(VcsKind::Git);
    }
    if root::detect_repo_root(root, ".svn").is_some() {
        out.push(VcsKind::Svn);
    }
    out
}

/// 解析生效的仓库：显式指定优先，否则 git 优先自动探测。
/// 与 `resolve_kind` 的区别：本函数同时给出**实际仓库根目录**，
/// 避免下游再各自探测一遍（原来 status/is_repo 二次判定就是这个毛病的来源）。
pub fn resolve_repo(root: &Path, kind: Option<VcsKind>) -> Option<Resolved> {
    let k = match kind {
        Some(k) if k != VcsKind::None => k,
        _ => detect_vcs(root).into_iter().next()?,
    };
    let marker = match k {
        VcsKind::Git => ".git",
        VcsKind::Svn => ".svn",
        VcsKind::None => return None,
    };
    let scope = root::detect_repo_root(root, marker)?;
    let dir = root::resolve_dir(root, &scope);
    Some(Resolved { kind: k, scope, dir })
}

/// 解析实际生效的类型（保留给只需要 kind、不需要路径的调用方）
pub fn resolve_kind(root: &Path, kind: Option<VcsKind>) -> VcsKind {
    resolve_repo(root, kind).map(|r| r.kind).unwrap_or(VcsKind::None)
}

fn not_repo(kind: &str) -> VcsStatus {
    VcsStatus {
        kind: kind.to_string(),
        is_repo: false,
        branch: String::new(),
        revision: String::new(),
        files: Vec::new(),
        repo_root: None,
        nested: false,
        ahead: 0,
        behind: 0,
        remote_url: String::new(),
    }
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct VcsAffectedFile {
    /// M / U / A / D / G / C / R
    pub status: String,
    pub path: String,
}

/// 编辑器行级变更标记（供 CodeMirror 左侧状态条与行背景着色）
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LineChange {
    /// 1-based 行号
    pub line: usize,
    /// "added" | "modified" | "deleted"
    pub kind: String,
}

/// 单行提交追溯信息（Git Blame / SVN Blame 统一结构）
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct BlameLine {
    /// 1-based 行号
    pub line: usize,
    /// 提交号（Git 7 位短哈希 / SVN r<rev>；本地未提交行返回空串）
    pub rev: String,
    /// 提交作者
    pub author: String,
    /// 提交日期（YYYY-MM-DD）
    pub date: String,
    /// 提交说明首行（Git porcelain 直接返回；SVN 可选为空）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct VcsActionResult {
    pub command: String,
    pub output: String,
    /// 一句话中文执行结果摘要（如「已更新 5 个文件（修改 3 / 新增 1 / 删除 1）· r32516」）
    pub summary: String,
    /// 变更/受影响文件清单（已映射为工作区相对路径，供前端列表展示并点击直达）
    pub files: Vec<VcsAffectedFile>,
    /// 受影响文件总数
    pub file_count: usize,
    /// 冲突文件数（> 0 时前端突出警示）
    pub conflicts: usize,
    /// 产生的版本号或短提交号（如 r32516 / 3a8b9c1）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub revision: String,
    /// 命令执行耗时（毫秒）
    pub duration_ms: u64,
}

/// 把仓库相对路径转成工作区相对路径（统一 `/` 分隔；子目录仓库补前缀，否则文件树对不上）
fn remap(scope: &RepoScope, files: Vec<FileStatus>) -> Vec<FileStatus> {
    files
        .into_iter()
        .map(|mut f| {
            let norm = f.path.replace('\\', "/");
            f.path = match scope {
                RepoScope::AtRoot => norm,
                RepoScope::Child(_) => root::to_workspace_path(scope, &norm),
            };
            f
        })
        .collect()
}

/// 工作区状态（kind 为空自动探测；无仓库返回 is_repo=false）
pub fn status(app: &AppHandle, root: &Path, kind: Option<VcsKind>) -> VcsStatus {
    status_opt(Some(app), root, kind)
}

/// 脱离 Tauri AppHandle 的工作区状态探测（供 easyide-cli 复用）
pub fn status_standalone(root: &Path, kind: Option<VcsKind>) -> VcsStatus {
    status_opt(None, root, kind)
}

fn status_opt(app: Option<&AppHandle>, root: &Path, kind: Option<VcsKind>) -> VcsStatus {
    let Some(r) = resolve_repo(root, kind) else {
        return not_repo("none");
    };
    let st = match r.kind {
        VcsKind::Git => git::status_opt(app, &r.dir),
        VcsKind::Svn => svn::status_opt(app, &r.dir),
        VcsKind::None => not_repo("none"),
    };
    let (repo_root, nested) = match &r.scope {
        RepoScope::AtRoot => (None, false),
        RepoScope::Child(rel) => (Some(rel.clone()), true),
    };
    VcsStatus {
        kind: r.kind.as_str().to_string(),
        is_repo: true,
        branch: st.branch,
        revision: st.revision,
        files: remap(&r.scope, st.files),
        repo_root,
        nested,
        ahead: st.ahead,
        behind: st.behind,
        remote_url: st.remote_url,
    }
}

/// 单文件 unified diff（空结果 = 没有差异内容）
pub fn diff_file(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<String, String> {
    diff_file_opt(Some(app), root, kind, path)
}

/// 脱离 AppHandle 的单文件 unified diff（供 easyide-cli 复用）
pub fn diff_file_standalone(
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<String, String> {
    diff_file_opt(None, root, kind, path)
}

fn diff_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<String, String> {
    // 校验目标路径不越出工作区边界（防 git diff --no-index 读取工作区外任意文件或 svn 选项注入）
    let _ = crate::state::safe_join(root, path).map_err(|e| e.to_string())?;
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    // diff 的路径参数要相对**仓库根**，而调用方给的是工作区相对路径
    let rel = to_single_repo_rel(&r.scope, path)?;
    match r.kind {
        VcsKind::Git => git::diff_file_opt(app, &r.dir, &rel),
        VcsKind::Svn => svn::diff_file_opt(app, &r.dir, &rel),
        VcsKind::None => Err("未检测到版本控制（.git / .svn）".into()),
    }
}

fn to_single_repo_rel(scope: &RepoScope, path: &str) -> Result<String, String> {
    let norm = path.replace('\\', "/");
    let rel = match scope {
        RepoScope::AtRoot => norm,
        RepoScope::Child(rp) => {
            let prefix = format!("{}/", rp.trim_end_matches('/'));
            norm.strip_prefix(&prefix).unwrap_or(&norm).to_string()
        }
    };
    if rel.starts_with('-') || rel.is_empty() {
        return Err("非法文件路径".into());
    }
    Ok(rel)
}

/// 解析 unified diff（`@@ -a,b +c,d @@` 块）为精确的 1-based 行变更清单（区分新增/修改/删除）
pub fn parse_unified_diff_lines(diff: &str) -> Vec<LineChange> {
    let mut out: Vec<LineChange> = Vec::new();
    let lines: Vec<&str> = diff.lines().collect();
    let mut i = 0usize;
    let mut cur_new: usize = 0;
    let mut in_hunk = false;

    while i < lines.len() {
        let l = lines[i];
        if l.starts_with("@@ ") {
            // 格式：@@ -old_start[,old_cnt] +new_start[,new_cnt] @@
            if let Some(plus_idx) = l.find('+') {
                let tail = &l[plus_idx + 1..];
                let num_str: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = num_str.parse::<usize>() {
                    cur_new = n;
                    in_hunk = true;
                }
            }
            i += 1;
            continue;
        }
        if !in_hunk {
            i += 1;
            continue;
        }
        if l.starts_with("diff ") || l.starts_with("Index: ") || l.starts_with("+++ ") || l.starts_with("--- ") {
            in_hunk = false;
            i += 1;
            continue;
        }
        if l.starts_with('\\') {
            // "\ No newline at end of file"
            i += 1;
            continue;
        }
        if l.starts_with('-') || l.starts_with('+') {
            // 将连续的 '-' 块与紧随其后的 '+' 块成对归组：既有删又有增 → modified，多出增 → added，纯删 → deleted
            let mut del_cnt = 0usize;
            while i < lines.len() && lines[i].starts_with('-') && !lines[i].starts_with("--- ") {
                del_cnt += 1;
                i += 1;
            }
            while i < lines.len() && lines[i].starts_with('\\') {
                i += 1;
            }
            let mut add_cnt = 0usize;
            let add_start = cur_new.max(1);
            while i < lines.len() && lines[i].starts_with('+') && !lines[i].starts_with("+++ ") {
                add_cnt += 1;
                cur_new += 1;
                i += 1;
            }
            if add_cnt > 0 {
                let kind = if del_cnt > 0 { "modified" } else { "added" };
                for offset in 0..add_cnt {
                    out.push(LineChange {
                        line: add_start + offset,
                        kind: kind.to_string(),
                    });
                }
            } else if del_cnt > 0 {
                out.push(LineChange {
                    line: cur_new.max(1),
                    kind: "deleted".to_string(),
                });
            }
            continue;
        }
        // 上下文行（以空格开头）
        cur_new += 1;
        i += 1;
    }
    out
}

/// 获取单文件相对于 HEAD / BASE 的行级变更（用于编辑器左侧标记与背景色区分）
pub fn file_line_changes(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<Vec<LineChange>, String> {
    let _ = crate::state::safe_join(root, path).map_err(|e| e.to_string())?;
    let Some(r) = resolve_repo(root, kind) else {
        return Ok(Vec::new());
    };
    let rel = to_single_repo_rel(&r.scope, path)?;
    let diff = match r.kind {
        VcsKind::Git => git::diff_head_file(app, &r.dir, &rel)?,
        VcsKind::Svn => svn::diff_file(app, &r.dir, &rel).unwrap_or_default(),
        VcsKind::None => String::new(),
    };
    if diff.trim().is_empty() {
        return Ok(Vec::new());
    }
    Ok(parse_unified_diff_lines(&diff))
}

/// 获取单文件每行代码的最近提交追溯信息（Git Blame / SVN Blame）
pub fn blame_file(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<Vec<BlameLine>, String> {
    blame_file_opt(Some(app), root, kind, path)
}

/// 脱离 AppHandle 的单文件 Blame（供 easyide-cli 复用）
pub fn blame_file_standalone(
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<Vec<BlameLine>, String> {
    blame_file_opt(None, root, kind, path)
}

fn blame_file_opt(
    app: Option<&AppHandle>,
    root: &Path,
    kind: Option<VcsKind>,
    path: &str,
) -> Result<Vec<BlameLine>, String> {
    let _ = crate::state::safe_join(root, path).map_err(|e| e.to_string())?;
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    let rel = to_single_repo_rel(&r.scope, path)?;
    match r.kind {
        VcsKind::Git => git::blame_file_opt(app, &r.dir, &rel),
        VcsKind::Svn => svn::blame_file_opt(app, &r.dir, &rel),
        VcsKind::None => Err("未检测到版本控制（.git / .svn）".into()),
    }
}

/// 最近提交
pub fn log(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    limit: usize,
) -> Result<Vec<CommitInfo>, String> {
    log_opt(Some(app), root, kind, limit)
}

/// 脱离 AppHandle 的提交历史（供 easyide-cli 复用）
pub fn log_standalone(
    root: &Path,
    kind: Option<VcsKind>,
    limit: usize,
) -> Result<Vec<CommitInfo>, String> {
    log_opt(None, root, kind, limit)
}

fn log_opt(
    app: Option<&AppHandle>,
    root: &Path,
    kind: Option<VcsKind>,
    limit: usize,
) -> Result<Vec<CommitInfo>, String> {
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    match r.kind {
        VcsKind::Git => Ok(git::log_opt(app, &r.dir, limit)),
        VcsKind::Svn => svn::log_opt(app, &r.dir, limit),
        VcsKind::None => Err("未检测到版本控制（.git / .svn）".into()),
    }
}

/// 标签 / 基线列表（git = tag 列表；svn = 最近版本号）
pub fn tags(app: &AppHandle, root: &Path, kind: Option<VcsKind>) -> Result<Vec<String>, String> {
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    match r.kind {
        VcsKind::Git => Ok(git::tags(app, &r.dir)),
        VcsKind::Svn => svn::tags(app, &r.dir),
        VcsKind::None => Err("未检测到版本控制（.git / .svn）".into()),
    }
}

/// 本地分支列表（仅 Git；SVN 返回空）
pub fn branches(app: &AppHandle, root: &Path, kind: Option<VcsKind>) -> Result<Vec<String>, String> {
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    match r.kind {
        VcsKind::Git => Ok(git::branches(app, &r.dir)),
        VcsKind::Svn => Ok(Vec::new()),
        VcsKind::None => Err("未检测到版本控制（.git / .svn）".into()),
    }
}

/// 将工作区相对路径列表安全转换为仓库相对路径（校验工作区边界，防越界与选项注入）
fn to_repo_paths(root: &Path, scope: &RepoScope, paths: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for raw in paths {
        let p = raw.trim();
        if p.is_empty() {
            continue;
        }
        let _ = crate::state::safe_join(root, p).map_err(|e| e.to_string())?;
        let norm = p.replace('\\', "/");
        let rel = match scope {
            RepoScope::AtRoot => norm,
            RepoScope::Child(rp) => {
                let rp_trim = rp.trim_end_matches('/');
                if norm == rp_trim || rp_trim.starts_with(&format!("{}/", norm)) {
                    ".".to_string()
                } else {
                    let prefix = format!("{}/", rp_trim);
                    norm.strip_prefix(&prefix).unwrap_or(&norm).to_string()
                }
            }
        };
        if rel.starts_with('-') {
            return Err(format!("非法文件路径：{}", p));
        }
        out.push(rel);
    }
    Ok(out)
}

/// 统一执行 Git / SVN 常见命令（更新/拉取/提交/推送/还原/加入/暂存/清理/切分支等）
pub fn exec_action(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    action: &str,
    paths: &[String],
    message: Option<&str>,
    branch: Option<&str>,
) -> Result<VcsActionResult, String> {
    let started = std::time::Instant::now();
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    let repo_paths = to_repo_paths(root, &r.scope, paths)?;
    let (command, output) = match r.kind {
        VcsKind::Git => git::exec_action(app, &r.dir, action, &repo_paths, message, branch)?,
        VcsKind::Svn => svn::exec_action(app, &r.dir, action, &repo_paths, message, branch)?,
        VcsKind::None => return Err("未检测到版本控制（.git / .svn）".into()),
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    Ok(summarize_action(
        r.kind,
        &r.scope,
        action,
        paths,
        branch,
        command,
        output,
        duration_ms,
    ))
}

fn remap_single_path(scope: &RepoScope, raw: &str) -> String {
    let norm = raw.trim().trim_matches('"').trim_matches('\'').replace('\\', "/");
    let norm = norm.trim_start_matches("./").to_string();
    match scope {
        RepoScope::AtRoot => norm,
        RepoScope::Child(_) => root::to_workspace_path(scope, &norm),
    }
}

/// 解析 `svn update / add / switch / merge` 单行状态（严格匹配前 5 列 ASCII 状态位，零误判英文/中文说明行）
fn parse_svn_update_line(line: &str) -> Option<(&'static str, String)> {
    let line = line.trim_end_matches('\r');
    if line.len() < 6 || !line.is_char_boundary(5) {
        return None;
    }
    let prefix = &line.as_bytes()[..5];
    if prefix[4] != b' ' {
        return None;
    }
    let mut flag: Option<u8> = None;
    for &b in &prefix[..4] {
        match b {
            b' ' => {}
            b'C' => flag = Some(b'C'),
            b'A' | b'D' | b'U' | b'G' | b'R' | b'E' | b'B' => {
                if flag != Some(b'C') && flag.is_none() {
                    flag = Some(b);
                }
            }
            _ => return None,
        }
    }
    let code = flag?;
    let path = line[5..].trim();
    if path.is_empty() {
        return None;
    }
    let st = match code {
        b'A' => "A",
        b'D' => "D",
        b'C' => "C",
        b'G' => "G",
        b'R' => "R",
        _ => "U",
    };
    Some((st, path.to_string()))
}

/// 解析 `svn commit` 输出中的文件行（兼容中英文客户端）
fn parse_svn_commit_line(line: &str) -> Option<(&'static str, String)> {
    let trimmed = line.trim();
    let specs: &[(&str, &str)] = &[
        ("Sending ", "M"),
        ("Adding ", "A"),
        ("Deleting ", "D"),
        ("Replacing ", "R"),
        ("正在发送", "M"),
        ("正在增加", "A"),
        ("正在删除", "D"),
        ("正在替换", "R"),
    ];
    for (prefix, st) in specs {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let mut p = rest.trim();
            if let Some(after_bin) = p.strip_prefix("(bin)") {
                p = after_bin.trim();
            }
            if !p.is_empty() {
                return Some((st, p.to_string()));
            }
        }
    }
    None
}

/// 解析 `svn revert` 输出行（兼容英文 `Reverted 'x'` 与中文 `已恢复“x”` / `已还原“x”`）
fn parse_svn_revert_line(line: &str) -> Option<String> {
    let t = line.trim();
    for prefix in ["Reverted ", "已恢复", "已还原"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            let p = rest
                .trim()
                .trim_matches(|c| matches!(c, '\'' | '"' | '“' | '”' | '‘' | '’' | '。' | '.'));
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
    }
    None
}

/// 从 SVN 输出提取版本号（兼容英文 `revision 32516` 与中文 `版本 32516` / `版本为 32516`）
fn extract_svn_revision(output: &str) -> String {
    for line in output.lines().rev() {
        let t = line.trim();
        for marker in ["revision ", "版本为 ", "版本为", "版本 ", "版本"] {
            if let Some(idx) = t.rfind(marker) {
                let tail = &t[idx + marker.len()..];
                let digits: String = tail
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    return format!("r{}", digits);
                }
            }
        }
    }
    String::new()
}

/// 从 Git 输出提取 `[branch hash]` 提交号与 `N file(s) changed, X insertions(+), Y deletions(-)` 统计
fn parse_git_stats(output: &str) -> (String, usize, usize, usize) {
    let mut rev = String::new();
    let mut files_changed: usize = 0;
    let mut ins: usize = 0;
    let mut del: usize = 0;
    for line in output.lines() {
        let t = line.trim();
        // [main 3a8b9c1] commit msg 或 [main (root-commit) 3a8b9c1] commit msg
        if rev.is_empty() && t.starts_with('[') {
            if let Some(end) = t.find(']') {
                let inside = &t[1..end];
                if let Some(last_tok) = inside.split_whitespace().last() {
                    if last_tok.len() >= 6 && last_tok.chars().all(|c| c.is_ascii_hexdigit()) {
                        rev = last_tok.to_string();
                    }
                }
            }
        }
        if t.contains("file changed") || t.contains("files changed") {
            for part in t.split(',') {
                let p = part.trim();
                let num: usize = p
                    .split_whitespace()
                    .next()
                    .and_then(|w| w.parse().ok())
                    .unwrap_or(0);
                if p.contains("file") {
                    files_changed = files_changed.max(num);
                } else if p.contains("insertion") {
                    ins = num;
                } else if p.contains("deletion") {
                    del = num;
                }
            }
        }
    }
    (rev, files_changed, ins, del)
}

/// 从 Git pull / merge / commit 输出中抽取受影响文件列表与冲突列表
fn parse_git_affected_files(output: &str, scope: &RepoScope) -> (Vec<VcsAffectedFile>, usize) {
    let mut files: Vec<VcsAffectedFile> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut conflicts = 0usize;

    let mut push_file = |status: &str, raw_path: &str| {
        let mapped = remap_single_path(scope, raw_path);
        if mapped.is_empty() {
            return;
        }
        if seen.insert(mapped.clone()) {
            files.push(VcsAffectedFile {
                status: status.to_string(),
                path: mapped,
            });
        } else if status == "C" {
            if let Some(item) = files.iter_mut().find(|f| f.path == mapped) {
                item.status = "C".to_string();
            }
        }
    };

    for line in output.lines() {
        let t = line.trim();
        if t.starts_with("CONFLICT (") {
            conflicts += 1;
            if let Some((_, tail)) = t.rsplit_once(" in ") {
                push_file("C", tail);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("create mode ") {
            if let Some((_, p)) = rest.split_once(' ') {
                push_file("A", p);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("delete mode ") {
            if let Some((_, p)) = rest.split_once(' ') {
                push_file("D", p);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("rename ") {
            let clean = rest.split(" (").next().unwrap_or(rest).trim();
            push_file("R", clean);
            continue;
        }
        // diffstat 行： ` src/Foo.java | 12 +++---` 或 ` img.png | Bin 0 -> 100 bytes`
        if let Some((left, right)) = line.split_once(" | ") {
            let p = left.trim();
            let r = right.trim();
            if !p.is_empty()
                && !p.starts_with("From ")
                && (r.starts_with("Bin ")
                    || r.chars().next().is_some_and(|c| c.is_ascii_digit()))
            {
                push_file("M", p);
            }
        }
    }
    (files, conflicts)
}

fn format_bucket_breakdown(updated: usize, added: usize, deleted: usize) -> String {
    let mut parts = Vec::new();
    if updated > 0 {
        parts.push(format!("修改 {}", updated));
    }
    if added > 0 {
        parts.push(format!("新增 {}", added));
    }
    if deleted > 0 {
        parts.push(format!("删除 {}", deleted));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("（{}）", parts.join(" / "))
    }
}

fn format_line_delta(ins: usize, del: usize) -> String {
    if ins == 0 && del == 0 {
        String::new()
    } else if ins > 0 && del > 0 {
        format!("（+{} / -{} 行）", ins, del)
    } else if ins > 0 {
        format!("（+{} 行）", ins)
    } else {
        format!("（-{} 行）", del)
    }
}

/// 将原始 Git / SVN 命令输出解析为面向用户的结构化中文摘要与文件明细（纯函数，全单测覆盖）
#[allow(clippy::too_many_arguments)]
fn summarize_action(
    kind: VcsKind,
    scope: &RepoScope,
    action: &str,
    req_paths: &[String],
    branch_arg: Option<&str>,
    command: String,
    output: String,
    duration_ms: u64,
) -> VcsActionResult {
    let mut files: Vec<VcsAffectedFile> = Vec::new();
    let mut conflicts = 0usize;
    let mut revision = String::new();
    let mut file_count = 0usize;
    let summary: String;

    match kind {
        VcsKind::Svn => {
            revision = extract_svn_revision(&output);
            let rev_suffix = if revision.is_empty() {
                String::new()
            } else {
                format!(" · {}", revision)
            };
            match action {
                "update" | "pull" | "update_all" | "update_rev" | "switch" | "merge" => {
                    let mut upd = 0usize;
                    let mut add = 0usize;
                    let mut del = 0usize;
                    for line in output.lines() {
                        if let Some((st, raw_p)) = parse_svn_update_line(line) {
                            match st {
                                "A" => add += 1,
                                "D" => del += 1,
                                "C" => conflicts += 1,
                                _ => upd += 1,
                            }
                            files.push(VcsAffectedFile {
                                status: st.to_string(),
                                path: remap_single_path(scope, &raw_p),
                            });
                        }
                    }
                    file_count = files.len();
                    let verb = match action {
                        "switch" => "SVN 切换分支",
                        "merge" => "SVN 合并",
                        "update_rev" => "SVN 切换版本",
                        _ => "SVN 更新",
                    };
                    if conflicts > 0 {
                        summary = format!(
                            "{}完成：涉及 {} 个文件，存在 {} 个冲突（请处理）{}",
                            verb, file_count, conflicts, rev_suffix
                        );
                    } else if file_count == 0 {
                        summary = if action == "switch" || action == "update_rev" {
                            format!("{}成功{}", verb, rev_suffix)
                        } else {
                            format!("{}完成：已是最新代码，无需更新{}", verb, rev_suffix)
                        };
                    } else {
                        summary = format!(
                            "{}完成：共更新 {} 个文件{}{}",
                            verb,
                            file_count,
                            format_bucket_breakdown(upd, add, del),
                            rev_suffix
                        );
                    }
                }
                "commit" | "commit_push" => {
                    let mut upd = 0usize;
                    let mut add = 0usize;
                    let mut del = 0usize;
                    for line in output.lines() {
                        if let Some((st, raw_p)) = parse_svn_commit_line(line) {
                            match st {
                                "A" => add += 1,
                                "D" => del += 1,
                                _ => upd += 1,
                            }
                            files.push(VcsAffectedFile {
                                status: st.to_string(),
                                path: remap_single_path(scope, &raw_p),
                            });
                        }
                    }
                    file_count = files.len();
                    if file_count == 0 && revision.is_empty() && output.trim().is_empty() {
                        summary = "SVN 提交完成：没有检测到可提交的本地改动".into();
                    } else {
                        let shown = if file_count > 0 { file_count } else { req_paths.len() };
                        if shown > 0 {
                            summary = format!(
                                "SVN 提交并推送成功：共提交 {} 个文件{}{}",
                                shown,
                                format_bucket_breakdown(upd, add, del),
                                rev_suffix
                            );
                        } else {
                            summary = format!("SVN 提交并推送成功{}", rev_suffix);
                        }
                    }
                }
                "add" => {
                    for line in output.lines() {
                        if let Some((st, raw_p)) = parse_svn_update_line(line) {
                            files.push(VcsAffectedFile {
                                status: st.to_string(),
                                path: remap_single_path(scope, &raw_p),
                            });
                        }
                    }
                    file_count = if files.is_empty() { req_paths.len() } else { files.len() };
                    summary = format!("已将 {} 个文件加入 SVN 版本控制", file_count);
                }
                "revert" => {
                    for line in output.lines() {
                        if let Some(raw_p) = parse_svn_revert_line(line) {
                            files.push(VcsAffectedFile {
                                status: "M".to_string(),
                                path: remap_single_path(scope, &raw_p),
                            });
                        }
                    }
                    file_count = files.len();
                    summary = if file_count > 0 {
                        format!("已还原 {} 个文件的本地修改", file_count)
                    } else if !req_paths.is_empty() {
                        format!("已完成还原（{} 项，无未提交改动）", req_paths.len())
                    } else {
                        "已完成还原".into()
                    };
                }
                "cleanup" => {
                    summary = "SVN 工作副本清理完成".into();
                }
                "lock" => {
                    file_count = req_paths.len();
                    summary = format!("已锁定 {} 个 SVN 文件", file_count.max(1));
                }
                "unlock" => {
                    file_count = req_paths.len();
                    summary = format!("已解锁 {} 个 SVN 文件", file_count.max(1));
                }
                "delete_keep_local" => {
                    file_count = req_paths.len();
                    summary = format!("已将 {} 个文件移出 SVN 控制（保留本地文件）", file_count.max(1));
                }
                "delete" => {
                    file_count = req_paths.len();
                    summary = format!("已标记从 SVN 删除 {} 个文件", file_count.max(1));
                }
                "resolve_mine" | "resolve_theirs" => {
                    file_count = req_paths.len();
                    let mode = if action == "resolve_mine" { "保留本地" } else { "采用远端" };
                    summary = format!("已解决 {} 个冲突文件（{}）", file_count.max(1), mode);
                }
                "ignore" => {
                    file_count = req_paths.len();
                    summary = output.lines().next().unwrap_or("已更新 svn:ignore").to_string();
                }
                _ => {
                    summary = output
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or(&command)
                        .to_string();
                }
            }
        }
        VcsKind::Git => {
            let (git_rev, stat_files, ins, del) = parse_git_stats(&output);
            revision = git_rev;
            let (parsed_files, parsed_conflicts) = parse_git_affected_files(&output, scope);
            files = parsed_files;
            conflicts = parsed_conflicts;
            let rev_suffix = if revision.is_empty() {
                String::new()
            } else {
                format!(" · {}", revision)
            };
            let delta = format_line_delta(ins, del);
            let low = output.to_lowercase();

            match action {
                "pull" | "update" | "pull_rebase" => {
                    file_count = stat_files.max(files.len());
                    let label = if action == "pull_rebase" { "Git Rebase 拉取" } else { "Git 拉取" };
                    if conflicts > 0 {
                        summary = format!(
                            "{}完成，存在 {} 个合并冲突（涉及 {} 个文件）",
                            label,
                            conflicts,
                            file_count.max(conflicts)
                        );
                    } else if low.contains("already up to date")
                        || low.contains("already up-to-date")
                        || output.contains("已经是最新的")
                    {
                        summary = format!("{}完成：已是最新代码，无需更新", label);
                    } else if file_count > 0 {
                        summary = format!("{}成功：已更新 {} 个文件{}", label, file_count, delta);
                    } else {
                        summary = format!("{}成功：已与远端同步", label);
                    }
                }
                "commit" | "commit_push" | "commit_amend" | "commit_amend_push" => {
                    let do_push = action == "commit_push" || action == "commit_amend_push";
                    let amend = action == "commit_amend" || action == "commit_amend_push";
                    file_count = stat_files.max(files.len()).max(req_paths.len());
                    let prefix = match (amend, do_push) {
                        (true, true) => "追加提交并推送成功",
                        (true, false) => "追加提交成功",
                        (false, true) => "提交并推送成功",
                        (false, false) => "提交成功",
                    };
                    if file_count > 0 {
                        summary = format!(
                            "{}：共 {} 个文件{}{}{}",
                            prefix,
                            file_count,
                            delta,
                            rev_suffix,
                            if do_push { "，已推送至远端" } else { "" }
                        );
                    } else {
                        summary = format!(
                            "{}{}{}",
                            prefix,
                            rev_suffix,
                            if do_push { "，已推送至远端" } else { "" }
                        );
                    }
                }
                "push" => {
                    if low.contains("everything up-to-date") || output.contains("一切都是最新的") {
                        summary = "远端已是最新，无需推送".into();
                    } else {
                        let br = output
                            .lines()
                            .find_map(|l| l.split_once("->").map(|(_, r)| r.trim().to_string()))
                            .unwrap_or_default();
                        summary = if !br.is_empty() {
                            format!("Git 推送成功：已同步分支 {}", br)
                        } else {
                            "Git 推送成功：已同步本地提交至远端".into()
                        };
                    }
                }
                "fetch" => {
                    let ref_cnt = output.lines().filter(|l| l.contains("->")).count();
                    summary = if ref_cnt > 0 {
                        format!("Git 抓取完成：同步了 {} 条远端引用", ref_cnt)
                    } else {
                        "Git 抓取完成：远端无新提交".into()
                    };
                }
                "add" => {
                    file_count = req_paths.len();
                    summary = if file_count > 0 {
                        format!("已暂存 {} 个文件", file_count)
                    } else {
                        "已暂存全部变更文件".into()
                    };
                }
                "unstage" => {
                    file_count = req_paths.len();
                    summary = if file_count > 0 {
                        format!("已取消暂存 {} 个文件", file_count)
                    } else {
                        "已取消全部文件暂存".into()
                    };
                }
                "revert" => {
                    file_count = req_paths.len();
                    summary = format!("已还原 {} 个文件的本地修改", file_count.max(1));
                }
                "stash" => {
                    summary = if low.contains("no local changes to save") {
                        "工作区无改动，无需储藏".into()
                    } else {
                        "已储藏当前工作区改动".into()
                    };
                }
                "stash_pop" => {
                    summary = if conflicts > 0 {
                        format!("恢复储藏完成，存在 {} 个冲突（请处理）", conflicts)
                    } else {
                        "已恢复最近一次储藏的改动".into()
                    };
                }
                "checkout" => {
                    let b = branch_arg.unwrap_or("").trim();
                    summary = format!("已切换到分支 {}", b);
                }
                "create_branch" => {
                    let b = branch_arg.unwrap_or("").trim();
                    summary = format!("已新建并切换到分支 {}", b);
                }
                "merge" => {
                    let b = branch_arg.unwrap_or("").trim();
                    file_count = stat_files.max(files.len());
                    if conflicts > 0 {
                        summary = format!("合并分支 {} 存在 {} 个冲突（请处理）", b, conflicts);
                    } else if low.contains("already up to date") || low.contains("already up-to-date") {
                        summary = format!("分支 {} 已是最新，无需合并", b);
                    } else if file_count > 0 {
                        summary = format!("已合并分支 {}：更新 {} 个文件{}", b, file_count, delta);
                    } else {
                        summary = format!("已成功合并分支 {}", b);
                    }
                }
                "delete_branch" => {
                    let b = branch_arg.unwrap_or("").trim();
                    summary = format!("已删除本地分支 {}", b);
                }
                "resolve_mine" | "resolve_theirs" => {
                    file_count = req_paths.len();
                    let mode = if action == "resolve_mine" { "保留本地" } else { "采用远端" };
                    summary = format!("已解决 {} 个冲突文件（{}）", file_count.max(1), mode);
                }
                "ignore" => {
                    file_count = req_paths.len();
                    summary = output.lines().next().unwrap_or("已更新 .gitignore").to_string();
                }
                _ => {
                    summary = output
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or(&command)
                        .to_string();
                }
            }
        }
        VcsKind::None => {
            summary = command.clone();
        }
    }

    VcsActionResult {
        command,
        output,
        summary,
        files,
        file_count,
        conflicts,
        revision,
        duration_ms,
    }
}

/// 基线之后的变更文件（增量包基线 diff）
pub fn changed_since(
    app: &AppHandle,
    root: &Path,
    kind: Option<VcsKind>,
    baseline: &str,
) -> Result<Vec<FileStatus>, String> {
    let base = baseline.trim();
    if base.is_empty() || base.starts_with('-') {
        return Err("非法基线参数".into());
    }
    let r = resolve_repo(root, kind).ok_or("未检测到版本控制（.git / .svn）")?;
    let files = match r.kind {
        VcsKind::Git => git::changed_since(app, &r.dir, base)?,
        VcsKind::Svn => svn::changed_since(app, &r.dir, base)?,
        VcsKind::None => return Err("未检测到版本控制（.git / .svn）".into()),
    };
    Ok(remap(&r.scope, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_parse_and_name() {
        assert_eq!(VcsKind::parse("git"), Some(VcsKind::Git));
        assert_eq!(VcsKind::parse("SVN"), Some(VcsKind::Svn));
        assert_eq!(VcsKind::parse(""), None);
        assert_eq!(VcsKind::parse("hg"), None);
        assert_eq!(VcsKind::Git.as_str(), "git");
        assert_eq!(VcsKind::Svn.as_str(), "svn");
        assert_eq!(VcsKind::None.as_str(), "none");
    }

    #[test]
    fn detect_orders_git_first() {
        let root = std::env::temp_dir().join(format!("easyide-vcs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join(".svn")).unwrap();
        assert_eq!(detect_vcs(&root), vec![VcsKind::Git, VcsKind::Svn]);
        assert_eq!(resolve_kind(&root, None), VcsKind::Git);
        assert_eq!(resolve_kind(&root, Some(VcsKind::Svn)), VcsKind::Svn);
        std::fs::remove_dir_all(&root).ok();

        let empty = std::env::temp_dir().join(format!("easyide-vcs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&empty).unwrap();
        assert!(detect_vcs(&empty).is_empty());
        assert_eq!(resolve_kind(&empty, None), VcsKind::None);
        std::fs::remove_dir_all(&empty).ok();
    }

    #[test]
    fn resolves_nested_repo_dir_and_remaps_paths() {
        // 打开 monorepo 根，仓库实际在 packages/web —— 修复前这里直接认不出仓库
        let root = std::env::temp_dir().join(format!("easyide-vcs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("packages/web/.git")).unwrap();

        assert_eq!(detect_vcs(&root), vec![VcsKind::Git]);

        let r = resolve_repo(&root, None).expect("应解析出子目录仓库");
        assert_eq!(r.kind, VcsKind::Git);
        assert_eq!(
            r.scope,
            RepoScope::Child("packages/web".into()),
            "仓库根应是子目录 packages/web"
        );
        assert!(r.dir.ends_with("packages/web"), "命令 cwd 必须落在真实仓库根");

        // 仓库相对路径要补前缀，否则文件树着色对不上
        let files = vec![FileStatus {
            path: "src/App.vue".into(),
            status: "M".into(),
        }];
        let out = remap(&r.scope, files);
        assert_eq!(out[0].path, "packages/web/src/App.vue");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn at_root_scope_leaves_paths_untouched() {
        let root = std::env::temp_dir().join(format!("easyide-vcs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let r = resolve_repo(&root, Some(VcsKind::Git)).unwrap();
        assert_eq!(r.scope, RepoScope::AtRoot);
        let files = vec![FileStatus { path: "a/B.java".into(), status: "M".into() }];
        assert_eq!(remap(&r.scope, files)[0].path, "a/B.java");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn no_repo_yields_none_not_error() {
        let root = std::env::temp_dir().join(format!("easyide-vcs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(resolve_repo(&root, None).is_none());
        // 显式指定也不该 panic
        assert!(resolve_repo(&root, Some(VcsKind::Git)).is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn summarizes_svn_and_git_update_commit_outputs() {
        // SVN 更新（多文件 + 子目录仓库映射）
        let svn_upd = "Updating '.':\nU    src/A.java\nA    src/B.java\nD    src/Old.java\nUpdated to revision 32516.\n";
        let r = summarize_action(
            VcsKind::Svn,
            &RepoScope::Child("code/trunk".into()),
            "update",
            &[],
            None,
            "svn update".into(),
            svn_upd.into(),
            420,
        );
        assert_eq!(r.file_count, 3);
        assert_eq!(r.conflicts, 0);
        assert_eq!(r.revision, "r32516");
        assert!(r.summary.contains("共更新 3 个文件"));
        assert!(r.summary.contains("r32516"));
        assert_eq!(r.files[0].path, "code/trunk/src/A.java");

        // SVN 已是最新（中文输出）
        let svn_up_to_date = "正在升级 '.':\n版本 32516。\n";
        let r2 = summarize_action(
            VcsKind::Svn,
            &RepoScope::AtRoot,
            "update",
            &[],
            None,
            "svn update".into(),
            svn_up_to_date.into(),
            120,
        );
        assert_eq!(r2.file_count, 0);
        assert_eq!(r2.revision, "r32516");
        assert!(r2.summary.contains("已是最新代码"));

        // SVN 提交（中文 + 英文混合验证）
        let svn_ci = "正在发送       src/A.java\n正在增加       src/B.java\n正在传输文件数据..done\n提交后的版本为 32517。\n";
        let r3 = summarize_action(
            VcsKind::Svn,
            &RepoScope::AtRoot,
            "commit_push",
            &["src/A.java".into(), "src/B.java".into()],
            None,
            "svn commit".into(),
            svn_ci.into(),
            850,
        );
        assert_eq!(r3.file_count, 2);
        assert_eq!(r3.revision, "r32517");
        assert!(r3.summary.contains("共提交 2 个文件"));
        assert!(r3.summary.contains("r32517"));

        // Git 提交并推送
        let git_ci = "[main 3a8b9c1] 修复登录超时\n 2 files changed, 18 insertions(+), 4 deletions(-)\n create mode 100644 src/New.java\nTo origin\n   1111111..3a8b9c1  main -> main\n";
        let r4 = summarize_action(
            VcsKind::Git,
            &RepoScope::AtRoot,
            "commit_push",
            &["src/New.java".into(), "src/Auth.java".into()],
            None,
            "git commit && git push".into(),
            git_ci.into(),
            610,
        );
        assert_eq!(r4.file_count, 2);
        assert_eq!(r4.revision, "3a8b9c1");
        assert!(r4.summary.contains("提交并推送成功"));
        assert!(r4.summary.contains("2 个文件"));
        assert!(r4.summary.contains("+18 / -4 行"));

        // Git 拉取已是最新
        let r5 = summarize_action(
            VcsKind::Git,
            &RepoScope::AtRoot,
            "pull",
            &[],
            None,
            "git pull".into(),
            "Already up to date.\n".into(),
            200,
        );
        assert!(r5.summary.contains("已是最新代码"));
    }

    #[test]
    fn parses_unified_diff_into_line_changes() {
        let diff = "\
diff --git a/App.java b/App.java
--- a/App.java
+++ b/App.java
@@ -2,5 +2,6 @@ class App {
     int a = 1;
-    int b = 2;
+    int b = 20;
+    int c = 30;
     int d = 4;
-    int gone = 0;
     int e = 5;
@@ -20,0 +22,2 @@
+    void added1() {}
+    void added2() {}
";
        let changes = parse_unified_diff_lines(diff);
        assert!(changes.contains(&LineChange { line: 3, kind: "modified".into() }));
        assert!(changes.contains(&LineChange { line: 4, kind: "modified".into() }));
        assert!(changes.contains(&LineChange { line: 6, kind: "deleted".into() }));
        assert!(changes.contains(&LineChange { line: 22, kind: "added".into() }));
        assert!(changes.contains(&LineChange { line: 23, kind: "added".into() }));
    }
}
