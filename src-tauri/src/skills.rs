//! 跨工具 Skill 自动探测与安全读取引擎（轻量零常驻占用，按需毫秒级扫描）。
//!
//! 扫描范围（优先级从高到低，同名时项目级覆盖全局）：
//! 1. 项目工作区：`.easyide/skills`、`.claude/skills`、`.claude/commands`、`.codex/skills`、
//!    `.agents/skills`、`.cursor/skills`、`.cursor/rules`、`.workbuddy/skills`、`skills`
//! 2. 本机用户目录：`~/.claude/skills`、`~/.claude/commands`、`~/.codex/skills`、
//!    `~/.codex/skills/.system`、`~/.workbuddy/skills`、`~/.agents/skills`、
//!    `~/.cursor/skills`、`~/.gemini/antigravity/skills`、`~/.opencode/skills`
//!
//! 安全红线：所有 `skill_read` / `skill_read_resource` 请求必须经规范路径校验，
//! 仅允许读取上述白名单根目录内的文件，拒绝 `..` 越界与任意磁盘读取。

use crate::state::AppState;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use tauri::State;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct SkillMeta {
    /// 稳定标识（用于 `/name` 调用，默认取 frontmatter.name 或目录/文件名）
    pub id: String,
    /// 展示名
    pub name: String,
    /// 摘要说明（来自 frontmatter.description 或正文首行）
    pub description: String,
    /// 来源标签：项目 | EasyIDE | Claude | Codex | WorkBuddy | Agents | Cursor | Gemini | OpenCode
    pub source: String,
    /// "project" | "global"
    pub scope: String,
    /// 技能入口文件绝对路径（SKILL.md 或命令 .md）
    pub path: String,
    /// 技能所在目录（用于读取 references/ / scripts/ / templates/ 等附属资源）
    pub dir: String,
    /// 是否包含附属参考文件/脚本
    pub has_resources: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct SkillDetail {
    pub meta: SkillMeta,
    /// 技能正文（去除了冗余超大二进制内容，保留完整指令）
    pub content: String,
    /// 同目录下可供 Agent 按需读取的附属文件相对路径列表
    pub resources: Vec<String>,
}

struct SkillRoot {
    dir: PathBuf,
    source: &'static str,
    scope: &'static str,
    /// 是否接受根目录直接存放单文件 `.md` / `.mdc`（如 `.claude/commands/*.md`）
    allow_flat_md: bool,
}

fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// 收集当前工作区 + 本机用户目录下的所有合法 Skill 根目录（按优先级排序）
fn collect_roots(workspace: Option<&Path>) -> Vec<SkillRoot> {
    let mut roots = Vec::new();
    if let Some(ws) = workspace {
        for (rel, source, flat) in [
            (".easyide/skills", "项目", true),
            (".claude/skills", "项目", false),
            (".claude/commands", "项目", true),
            (".codex/skills", "项目", false),
            (".agents/skills", "项目", false),
            (".workbuddy/skills", "项目", false),
            (".cursor/skills", "项目", false),
            (".cursor/rules", "项目", true),
            ("skills", "项目", false),
        ] {
            let d = ws.join(rel);
            if d.is_dir() {
                roots.push(SkillRoot {
                    dir: d,
                    source,
                    scope: "project",
                    allow_flat_md: flat,
                });
            }
        }
    }
    if let Some(home) = user_home() {
        for (rel, source, flat) in [
            (".claude/skills", "Claude", false),
            (".claude/commands", "Claude", true),
            (".codex/skills", "Codex", false),
            (".codex/skills/.system", "Codex", false),
            (".cc-switch/skills", "CC Switch", false),
            (".pi/agent/skills", "Pi", false),
            (".workbuddy/skills", "WorkBuddy", false),
            (".agents/skills", "Agents", false),
            (".cursor/skills", "Cursor", false),
            (".gemini/antigravity/skills", "Gemini", false),
            (".opencode/skills", "OpenCode", false),
        ] {
            let d = home.join(rel);
            if d.is_dir() {
                roots.push(SkillRoot {
                    dir: d,
                    source,
                    scope: "global",
                    allow_flat_md: flat,
                });
            }
        }
    }
    roots
}

/// 宽容解析 Markdown YAML Frontmatter（`--- ... ---`）。
/// 不直接强依赖 `serde_yaml`，因为大量中文 SKILL.md 的 description 中含未加引号的英文冒号（如 `使用场景:xxx`），
/// 标准 YAML 解析器会直接报错；行级提取可 100% 兼容所有真实 Skill 文件。
pub(crate) fn parse_frontmatter(raw: &str) -> (Option<String>, Option<String>, String) {
    let text = raw.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return (None, None, String::new());
    };
    if first.trim() != "---" {
        return (None, None, text.to_string());
    }
    let mut fm_lines: Vec<&str> = Vec::new();
    let mut closed = false;
    let mut body_offset = first.len();
    // 记录原文精确切片，避免丢换行
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let mut line_idx = 0usize;
    while pos < bytes.len() {
        let end = bytes[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|rel| pos + rel)
            .unwrap_or(bytes.len());
        let line = text[pos..end].trim_end_matches('\r');
        let next_pos = if end < bytes.len() { end + 1 } else { bytes.len() };
        if line_idx > 0 {
            if line.trim() == "---" {
                closed = true;
                body_offset = next_pos;
                break;
            }
            fm_lines.push(line);
        }
        pos = next_pos;
        line_idx += 1;
    }
    if !closed {
        return (None, None, text.to_string());
    }

    let mut name: Option<String> = None;
    let mut desc: Option<String> = None;
    let mut active_key: Option<&str> = None;
    let mut desc_buf = String::new();

    for line in fm_lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if !is_indented {
            if let Some(colon) = line.find(':') {
                let k = line[..colon].trim().to_ascii_lowercase();
                let v = clean_yaml_scalar(line[colon + 1..].trim());
                match k.as_str() {
                    "name" => {
                        active_key = Some("name");
                        if !v.is_empty() {
                            name = Some(v);
                        }
                    }
                    "description" => {
                        active_key = Some("description");
                        if !v.is_empty() && v != "|" && v != ">" && v != "|-" && v != ">-" {
                            desc_buf = v;
                        } else {
                            desc_buf.clear();
                        }
                    }
                    _ => {
                        active_key = None;
                    }
                }
                continue;
            }
        }
        if active_key == Some("description") {
            if !desc_buf.is_empty() {
                desc_buf.push(' ');
            }
            desc_buf.push_str(trimmed);
        }
    }
    if !desc_buf.trim().is_empty() {
        desc = Some(desc_buf.trim().to_string());
    }
    let body = text.get(body_offset..).unwrap_or("").trim_start().to_string();
    (name, desc, body)
}

fn clean_yaml_scalar(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].trim().to_string()
    } else {
        t.to_string()
    }
}

fn fallback_description(body: &str) -> String {
    for line in body.lines() {
        let t = line.trim().trim_start_matches('#').trim();
        if !t.is_empty() && !t.starts_with("```") {
            return t.chars().take(140).collect();
        }
    }
    String::new()
}

/// 列出技能目录内的附属文本/脚本资源（最多 40 个，跳过隐藏目录与超大二进制）
fn list_skill_resources(skill_dir: &Path, entry_file: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(base: &Path, cur: &Path, entry: &Path, depth: usize, out: &mut Vec<String>) {
        if depth > 3 || out.len() >= 40 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(cur) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= 40 {
                break;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "__pycache__" | "target") {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, entry, depth + 1, out);
            } else if p != entry {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    walk(skill_dir, skill_dir, entry_file, 0, &mut out);
    out
}

fn has_any_resource(skill_dir: &Path, entry_file: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(skill_dir) else {
        return false;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p == entry_file {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        return true;
    }
    false
}

fn inspect_skill_file(
    entry_file: &Path,
    skill_dir: &Path,
    default_id: &str,
    source: &str,
    scope: &str,
    check_resources: bool,
) -> Option<SkillMeta> {
    // 列表扫描阶段只读前 4KB（frontmatter + 首段），百个 Skill 耗时 <10ms
    let raw = read_prefix_utf8(entry_file, 4096)?;
    let (fm_name, fm_desc, body) = parse_frontmatter(&raw);
    let raw_id = fm_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_id);
    let id = sanitize_skill_id(raw_id, default_id);
    let description = fm_desc
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_description(&body));
    let short_desc: String = description.chars().take(180).collect();
    let has_resources = check_resources && has_any_resource(skill_dir, entry_file);
    Some(SkillMeta {
        id: id.clone(),
        name: fm_name.unwrap_or(id),
        description: short_desc,
        source: source.to_string(),
        scope: scope.to_string(),
        path: entry_file.to_string_lossy().to_string(),
        dir: skill_dir.to_string_lossy().to_string(),
        has_resources,
    })
}

fn sanitize_skill_id(raw: &str, fallback: &str) -> String {
    let s: String = raw
        .trim()
        .trim_start_matches('/')
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .collect();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

fn read_prefix_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    // 若在 UTF-8 多字节字符中间截断，回退到合法边界
    while !buf.is_empty() && std::str::from_utf8(&buf).is_err() && buf.len() > n.saturating_sub(4) {
        buf.pop();
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// 扫描给定根目录列表并返回去重后的 Skill 元数据列表
fn scan_roots(roots: &[SkillRoot]) -> Vec<SkillMeta> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::<String>::new();
    let mut seen_paths = HashSet::<String>::new();

    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root.dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();

        for p in entries {
            let fname = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if fname.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                // 标准文件夹技能：<dir>/SKILL.md（兼容 skill.md）
                let entry = if p.join("SKILL.md").is_file() {
                    Some(p.join("SKILL.md"))
                } else if p.join("skill.md").is_file() {
                    Some(p.join("skill.md"))
                } else {
                    None
                };
                if let Some(entry_file) = entry {
                    let canon = std::fs::canonicalize(&entry_file)
                        .unwrap_or_else(|_| entry_file.clone())
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    if !seen_paths.insert(canon) {
                        continue;
                    }
                    if let Some(meta) =
                        inspect_skill_file(&entry_file, &p, &fname, root.source, root.scope, true)
                    {
                        let key = meta.id.to_ascii_lowercase();
                        if seen_ids.insert(key) {
                            out.push(meta);
                        }
                    }
                }
            } else if root.allow_flat_md && p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "md" || ext == "mdc" {
                    let stem = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| fname.clone());
                    if stem.eq_ignore_ascii_case("readme") {
                        continue;
                    }
                    let canon = std::fs::canonicalize(&p)
                        .unwrap_or_else(|_| p.clone())
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    if !seen_paths.insert(canon) {
                        continue;
                    }
                    if let Some(meta) = inspect_skill_file(
                        &p,
                        &root.dir,
                        &stem,
                        root.source,
                        root.scope,
                        false,
                    ) {
                        let key = meta.id.to_ascii_lowercase();
                        if seen_ids.insert(key) {
                            out.push(meta);
                        }
                    }
                }
            }
        }
    }

    // 项目级优先，其次按名称字母序
    out.sort_by(|a, b| {
        let pa = a.scope == "project";
        let pb = b.scope == "project";
        pb.cmp(&pa)
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
    });
    out
}

/// 校验目标路径是否位于允许的 Skill 根目录内（防任意路径读取）
fn ensure_inside_allowed_roots(target: &Path, roots: &[SkillRoot]) -> Result<PathBuf, String> {
    let canon_target = std::fs::canonicalize(target)
        .map_err(|_| format!("技能文件不存在：{}", target.display()))?;
    for r in roots {
        if let Ok(canon_root) = std::fs::canonicalize(&r.dir) {
            if canon_target.starts_with(&canon_root) {
                return Ok(canon_target);
            }
        }
    }
    Err("安全拦截：该路径不在已授权的 Skill 目录范围内".into())
}

pub fn list_all_skills(workspace: Option<&Path>) -> Vec<SkillMeta> {
    let roots = collect_roots(workspace);
    scan_roots(&roots)
}

pub fn read_skill_detail(
    workspace: Option<&Path>,
    skill_path: &str,
) -> Result<SkillDetail, String> {
    let roots = collect_roots(workspace);
    let target = ensure_inside_allowed_roots(Path::new(skill_path.trim()), &roots)?;
    let raw = std::fs::read_to_string(&target)
        .map_err(|e| format!("读取技能失败：{}", e))?;
    // 单技能正文上限 32KB，防超大文档打爆上下文
    let capped: String = if raw.len() > 32_768 {
        let mut s: String = raw.chars().take(16_000).collect();
        s.push_str("\n\n…（技能正文已截断，请按需用 read_skill_file 读取附属参考文档）");
        s
    } else {
        raw.clone()
    };

    // 匹配对应 meta（优先复用扫描出的元数据，保持 source/scope 一致）
    let all = scan_roots(&roots);
    let canon_str = target.to_string_lossy().to_ascii_lowercase();
    let meta = all
        .into_iter()
        .find(|m| {
            std::fs::canonicalize(&m.path)
                .map(|p| p.to_string_lossy().to_ascii_lowercase() == canon_str)
                .unwrap_or(false)
        })
        .unwrap_or_else(|| {
            let dir = target.parent().unwrap_or(Path::new(""));
            let default_id = dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "skill".into());
            let (fm_name, fm_desc, body) = parse_frontmatter(&raw);
            let id = fm_name.clone().unwrap_or(default_id);
            SkillMeta {
                id: id.clone(),
                name: fm_name.unwrap_or(id),
                description: fm_desc.unwrap_or_else(|| fallback_description(&body)),
                source: "Skill".into(),
                scope: "global".into(),
                path: target.to_string_lossy().to_string(),
                dir: dir.to_string_lossy().to_string(),
                has_resources: false,
            }
        });

    let skill_dir = PathBuf::from(&meta.dir);
    let resources = if target
        .file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("SKILL.md"))
        .unwrap_or(false)
    {
        list_skill_resources(&skill_dir, &target)
    } else {
        Vec::new()
    };

    Ok(SkillDetail {
        meta,
        content: capped,
        resources,
    })
}

pub fn read_skill_resource_inner(
    workspace: Option<&Path>,
    skill_dir: &str,
    rel_path: &str,
) -> Result<String, String> {
    let rel = Path::new(rel_path.trim());
    if rel.is_absolute()
        || rel.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err("非法资源相对路径".into());
    }
    let roots = collect_roots(workspace);
    let canon_dir = ensure_inside_allowed_roots(Path::new(skill_dir.trim()), &roots)?;
    let full = ensure_inside_allowed_roots(&canon_dir.join(rel), &roots)?;
    if !full.starts_with(&canon_dir) {
        return Err("安全拦截：资源路径越出技能目录".into());
    }
    let raw = std::fs::read_to_string(&full)
        .map_err(|e| format!("读取技能附属文件失败：{}", e))?;
    if raw.len() > 24_000 {
        let mut s: String = raw.chars().take(12_000).collect();
        s.push_str("\n\n…（附属文件已截断）");
        Ok(s)
    } else {
        Ok(raw)
    }
}

// ---------------- Tauri Commands ----------------

fn workspace_opt(state: &State<'_, AppState>) -> Option<PathBuf> {
    state
        .vault
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|vc| vc.root.clone()))
}

#[tauri::command]
pub async fn skills_list(state: State<'_, AppState>) -> Result<Vec<SkillMeta>, String> {
    let ws = workspace_opt(&state);
    tauri::async_runtime::spawn_blocking(move || list_all_skills(ws.as_deref()))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))
}

#[tauri::command]
pub async fn skill_read(
    state: State<'_, AppState>,
    path: String,
) -> Result<SkillDetail, String> {
    let ws = workspace_opt(&state);
    tauri::async_runtime::spawn_blocking(move || read_skill_detail(ws.as_deref(), &path))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))?
}

#[tauri::command]
pub async fn skill_read_resource(
    state: State<'_, AppState>,
    skill_dir: String,
    rel_path: String,
) -> Result<String, String> {
    let ws = workspace_opt(&state);
    tauri::async_runtime::spawn_blocking(move || {
        read_skill_resource_inner(ws.as_deref(), &skill_dir, &rel_path)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_handles_unquoted_chinese_colons() {
        let md = "---\nname: create-prd\ndescription: 根据描述生成PRD，使用场景:需求整理; 输出:标准化文档\n---\n\n# 标题\n正文内容";
        let (name, desc, body) = parse_frontmatter(md);
        assert_eq!(name.as_deref(), Some("create-prd"));
        assert!(desc.unwrap().contains("使用场景:需求整理"));
        assert!(body.starts_with("# 标题"));
    }

    #[test]
    fn project_skill_overrides_global_and_lists_resources() {
        let tmp = std::env::temp_dir().join(format!("easyide-skills-{}", uuid::Uuid::new_v4()));
        let proj_skill = tmp.join("ws").join(".claude").join("skills").join("demo");
        let global_skill = tmp.join("home").join(".claude").join("skills").join("demo");
        std::fs::create_dir_all(proj_skill.join("references")).unwrap();
        std::fs::create_dir_all(&global_skill).unwrap();

        std::fs::write(
            proj_skill.join("SKILL.md"),
            "---\nname: demo\ndescription: 项目级版本\n---\n# 项目内容",
        )
        .unwrap();
        std::fs::write(proj_skill.join("references").join("guide.md"), "参考指南").unwrap();
        std::fs::write(
            global_skill.join("SKILL.md"),
            "---\nname: demo\ndescription: 全局版本\n---\n# 全局内容",
        )
        .unwrap();

        let roots = vec![
            SkillRoot {
                dir: tmp.join("ws").join(".claude").join("skills"),
                source: "项目",
                scope: "project",
                allow_flat_md: false,
            },
            SkillRoot {
                dir: tmp.join("home").join(".claude").join("skills"),
                source: "Claude",
                scope: "global",
                allow_flat_md: false,
            },
        ];
        let list = scan_roots(&roots);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].scope, "project");
        assert_eq!(list[0].description, "项目级版本");
        assert!(list[0].has_resources);

        let res = list_skill_resources(&proj_skill, &proj_skill.join("SKILL.md"));
        assert_eq!(res, vec!["references/guide.md".to_string()]);

        // 安全边界：越界路径被拒
        let outside = tmp.join("secret.txt");
        std::fs::write(&outside, "secret").unwrap();
        assert!(ensure_inside_allowed_roots(&outside, &roots).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
