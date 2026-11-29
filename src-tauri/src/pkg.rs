//! 增量包：vcs 基线 diff（git/svn 统一分发）→ 源码/资源变更 → target/classes 产物映射 → 按模板（classes/war/fat-jar）打 zip。
//! 历史记录存 .easyide/packages.json。

use crate::vcs;
use std::path::Path;
use tauri::AppHandle;

#[derive(serde::Serialize, Clone, Debug)]
pub struct PkgResult {
    /// zip 绝对路径
    pub zip_path: String,
    /// 打进包里的条目（模板前缀后的路径）
    pub entries: Vec<String>,
    /// 有变更但无法映射的文件（如 pom.xml —— 提示需要完整构建）
    pub skipped: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct PkgHistoryItem {
    pub time: String,
    pub baseline: String,
    pub template: String,
    pub zip: String,
    pub count: usize,
    /// 基线所用版本控制："git" | "svn" | "batch"（旧历史记录缺省为空）
    #[serde(default)]
    pub vcs: String,
}

/// 打包批次：持久化在 `<工作区>/.easyide/pkg-batches.json`
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PkgBatch {
    pub id: String,
    pub name: String,
    pub created: String,
    pub updated: String,
    /// 工作区相对路径列表（支持文件或目录）
    pub files: Vec<String>,
}

/// 变更路径分类结果
enum ChangedKind {
    /// java 源码 → (模块相对路径, target/classes 内 java 相对路径)
    Java(String, String),
    /// 资源文件（resources/webapp）→ (模块相对路径, classes 直拷相对路径)
    Resource(String, String),
    /// 无法映射
    Other,
}

/// 单个变更路径的映射（纯函数，便于测试）
fn classify_changed(path: &str) -> ChangedKind {
    let p = path.replace('\\', "/");
    if let Some(idx) = p.find("/src/main/java/") {
        let rel = &p[idx + "/src/main/java/".len()..];
        if rel.ends_with(".java") {
            return ChangedKind::Java(p[..idx].to_string(), rel.to_string());
        }
    }
    if let Some(rel) = p.strip_prefix("src/main/java/") {
        if rel.ends_with(".java") {
            return ChangedKind::Java(String::new(), rel.to_string());
        }
    }
    for prefix in ["/src/main/resources/", "/src/main/webapp/"] {
        if let Some(idx) = p.find(prefix) {
            return ChangedKind::Resource(
                p[..idx].to_string(),
                p[idx + prefix.len()..].to_string(),
            );
        }
    }
    for prefix in ["src/main/resources/", "src/main/webapp/"] {
        if let Some(rel) = p.strip_prefix(prefix) {
            return ChangedKind::Resource(String::new(), rel.to_string());
        }
    }
    ChangedKind::Other
}

/// java 相对路径 → 产物相对路径（含内部类收集）
fn java_outputs(classes_dir: &Path, java_rel: &str) -> Vec<String> {
    let base = java_rel.trim_end_matches(".java");
    let mut out = vec![format!("{}.class", base.replace('\\', "/"))];
    // 内部类 Foo$1.class / Foo$Bar.class（不匹配 Foo$BarBaz 这种外部同前缀类——需以 $ 后内容无 / 为界，这里按前缀+后缀宽松收集再过滤）
    if let Some(parent) = classes_dir.join(base).parent() {
        let stem = base.rsplit('/').next().unwrap_or(base);
        if let Ok(entries) = std::fs::read_dir(parent) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(&format!("{}$", stem)) && name.ends_with(".class") {
                    let rel = e
                        .path()
                        .strip_prefix(classes_dir)
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or(name);
                    if !out.contains(&rel) {
                        out.push(rel);
                    }
                }
            }
        }
    }
    out
}

fn template_prefix(template: &str) -> &'static str {
    match template {
        "war" => "WEB-INF/classes/",
        "fatjar" => "BOOT-INF/classes/",
        _ => "",
    }
}

/// 构建增量包
pub fn build(app: &AppHandle, root: &Path, baseline: &str, template: &str) -> Result<PkgResult, String> {
    // 基线 diff 走 vcs 统一分发：git = diff --name-status <baseline> HEAD；svn = diff --summarize -r <baseline>:HEAD
    let kind = vcs::resolve_kind(root, None);
    if kind == vcs::VcsKind::None {
        return Err("未检测到版本控制（.git / .svn），无法计算基线变更".into());
    }
    let changed = vcs::changed_since(app, root, Some(kind), baseline)?;
    if changed.is_empty() {
        return Err("基线之后没有任何变更".into());
    }
    let prefix = template_prefix(template);
    let mut entries: Vec<String> = Vec::new(); // zip 内名称
    let mut files: Vec<(std::path::PathBuf, String)> = Vec::new(); // (磁盘绝对路径, zip 名称)
    let mut skipped: Vec<String> = Vec::new();

    for f in &changed {
        let norm_path = f.path.replace('\\', "/");
        if f.status == "D" {
            // 已删除源码不能从旧 target/classes 里把残留 .class 打进增量包
            skipped.push(format!("{}（已删除文件，跳过打包）", norm_path));
            continue;
        }
        if crate::state::safe_join(root, &norm_path).is_err() {
            skipped.push(format!("{}（非法路径，已跳过）", norm_path));
            continue;
        }
        match classify_changed(&norm_path) {
            ChangedKind::Java(module, java_rel) => {
                let classes_dir = if module.is_empty() {
                    root.join("target").join("classes")
                } else {
                    root.join(&module).join("target").join("classes")
                };
                if !classes_dir.exists() {
                    skipped.push(format!("{}（{} 不存在，请先构建）", norm_path, classes_dir.display()));
                    continue;
                }
                for out in java_outputs(&classes_dir, &java_rel) {
                    let full = classes_dir.join(&out);
                    if full.exists() {
                        let name = format!("{}{}", prefix, out);
                        if !entries.contains(&name) {
                            entries.push(name.clone());
                            files.push((full, name));
                        }
                    } else {
                        skipped.push(format!("{}（产物缺失）", norm_path));
                    }
                }
            }
            ChangedKind::Resource(module, rel) => {
                // 优先取所属模块 target/classes 下的过滤后资源副本；webapp 资源回落直拷源文件
                let from_classes = if module.is_empty() {
                    root.join("target").join("classes").join(&rel)
                } else {
                    root.join(&module).join("target").join("classes").join(&rel)
                };
                let source = root.join(&norm_path);
                let full = if from_classes.exists() {
                    from_classes
                } else if source.exists() {
                    source
                } else {
                    skipped.push(format!("{}（源文件缺失）", norm_path));
                    continue;
                };
                let name = format!("{}{}", prefix, rel);
                if !entries.contains(&name) {
                    entries.push(name.clone());
                    files.push((full, name));
                }
            }
            ChangedKind::Other => {
                skipped.push(format!("{}（构建配置或不可映射文件，建议完整打包）", norm_path));
            }
        }
    }

    if files.is_empty() {
        return Err(format!("没有可打包的产物（变更 {} 个，全部被跳过）", changed.len()));
    }

    // 打 zip 到项目根
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let zip_path = root.join(format!("增量包-{}.zip", stamp));
    let zf = std::fs::File::create(&zip_path).map_err(|e| format!("创建 ZIP 失败：{}", e))?;
    let mut zip = zip::ZipWriter::new(zf);
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (full, name) in &files {
        let bytes = std::fs::read(full).map_err(|e| format!("读取 {} 失败：{}", name, e))?;
        zip.start_file(name.clone(), opts)
            .map_err(|e| format!("写入 ZIP 失败：{}", e))?;
        std::io::Write::write_all(&mut zip, &bytes)
            .map_err(|e| format!("写入 ZIP 失败：{}", e))?;
    }
    zip.finish().map_err(|e| format!("完成 ZIP 失败：{}", e))?;

    let result = PkgResult {
        zip_path: zip_path.to_string_lossy().to_string(),
        entries,
        skipped,
    };
    append_history(root, &result, baseline, template, kind.as_str());
    Ok(result)
}

fn history_path(root: &Path) -> std::path::PathBuf {
    root.join(".easyide").join("packages.json")
}

fn append_history(root: &Path, result: &PkgResult, baseline: &str, template: &str, vcs: &str) {
    let path = history_path(root);
    let mut list: Vec<PkgHistoryItem> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    list.push(PkgHistoryItem {
        time: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        baseline: baseline.to_string(),
        template: template.to_string(),
        zip: result.zip_path.clone(),
        count: result.entries.len(),
        vcs: vcs.to_string(),
    });
    if list.len() > 30 {
        let drain = list.len() - 30;
        list.drain(0..drain);
    }
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("[pkg] 创建增量包历史目录失败：{}", e);
        }
    }
    match serde_json::to_string_pretty(&list) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&path, json) {
                eprintln!("[pkg] 写入增量包历史失败：{}", e);
            }
        }
        Err(e) => eprintln!("[pkg] 增量包历史序列化失败：{}", e),
    }
}

pub fn history(root: &Path) -> Vec<PkgHistoryItem> {
    std::fs::read_to_string(history_path(root))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

// ---------------- 打包批次持久化与按文件清单生成增量包 ----------------

fn batches_path(root: &Path) -> std::path::PathBuf {
    root.join(".easyide").join("pkg-batches.json")
}

pub fn list_batches(root: &Path) -> Vec<PkgBatch> {
    std::fs::read_to_string(batches_path(root))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_batches(root: &Path, batches: &[PkgBatch]) -> Result<(), String> {
    let mut cleaned: Vec<PkgBatch> = Vec::with_capacity(batches.len());
    for b in batches {
        let mut files = Vec::new();
        for f in &b.files {
            let norm = f.trim().replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string();
            if norm.is_empty() {
                continue;
            }
            // 安全校验：禁止越出工作区
            if crate::state::safe_join(root, &norm).is_err() {
                return Err(format!("非法路径（不允许越出工作区）：{}", f));
            }
            if !files.contains(&norm) {
                files.push(norm);
            }
        }
        cleaned.push(PkgBatch {
            id: b.id.clone(),
            name: b.name.trim().to_string(),
            created: b.created.clone(),
            updated: b.updated.clone(),
            files,
        });
    }
    let path = batches_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建批次目录失败：{}", e))?;
    }
    let json = serde_json::to_string_pretty(&cleaned).map_err(|e| format!("序列化批次失败：{}", e))?;
    std::fs::write(&path, json).map_err(|e| format!("保存打包批次失败：{}", e))
}

fn sanitize_zip_label(s: &str) -> String {
    let out: String = s
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_whitespace() {
                '-'
            } else {
                c
            }
        })
        .collect();
    out.trim_matches('-').chars().take(32).collect()
}

/// 展开用户选中的文件/目录清单（目录自动递归收集子文件，跳过编译产物与隐藏版本库目录）
fn expand_selected_paths(root: &Path, raw_paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in raw_paths {
        let norm = raw.trim().replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string();
        if norm.is_empty() {
            continue;
        }
        let Ok(full) = crate::state::safe_join(root, &norm) else {
            continue;
        };
        if full.is_file() {
            if !out.contains(&norm) {
                out.push(norm);
            }
        } else if full.is_dir() {
            for entry in walkdir::WalkDir::new(&full)
                .into_iter()
                .filter_entry(|e| {
                    if e.depth() == 0 {
                        return true;
                    }
                    let name = e.file_name().to_string_lossy();
                    !name.starts_with('.') && !crate::code_index::engine::is_excluded_dir(&name)
                })
            {
                let Ok(e) = entry else { continue };
                if !e.file_type().is_file() {
                    continue;
                }
                if let Ok(rel) = e.path().strip_prefix(root) {
                    let s = rel.to_string_lossy().replace('\\', "/");
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            }
        }
    }
    out
}

/// 按显式文件/目录批次构建增量包：
/// - `src/main/java/*.java` → 映射所属模块 `target/classes` 下 `.class`（含 `$*.class` 内部类）
/// - `src/main/resources/*` → 优先 `target/classes` 副本，回落源文件
/// - `src/main/webapp/*` → `war` 模板置于 web 根（如 `WEB-INF/...`、`pages/...`），其余按相对路径
/// - 其它显式选中的文件（如 `.sql`、`.js`、`.jsp`、`.yml`）：`include_raw = true` 时按相对路径直拷入包
pub fn build_from_paths(
    root: &Path,
    raw_paths: &[String],
    template: &str,
    batch_name: Option<&str>,
    include_raw: bool,
) -> Result<PkgResult, String> {
    let expanded = expand_selected_paths(root, raw_paths);
    if expanded.is_empty() {
        return Err("批次中没有找到可打包的有效文件（请确认文件未被删除）".into());
    }
    let prefix = template_prefix(template);
    let mut entries: Vec<String> = Vec::new();
    let mut files: Vec<(std::path::PathBuf, String)> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    for norm_path in &expanded {
        let Ok(full_src) = crate::state::safe_join(root, norm_path) else {
            skipped.push(format!("{}（非法路径，已跳过）", norm_path));
            continue;
        };
        let is_webapp = norm_path.contains("/src/main/webapp/") || norm_path.starts_with("src/main/webapp/");
        match classify_changed(norm_path) {
            ChangedKind::Java(module, java_rel) => {
                let classes_dir = if module.is_empty() {
                    root.join("target").join("classes")
                } else {
                    root.join(&module).join("target").join("classes")
                };
                if !classes_dir.exists() {
                    skipped.push(format!("{}（{} 不存在，请先编译）", norm_path, classes_dir.display()));
                    continue;
                }
                for out in java_outputs(&classes_dir, &java_rel) {
                    let full = classes_dir.join(&out);
                    if full.exists() {
                        let name = format!("{}{}", prefix, out);
                        if !entries.contains(&name) {
                            entries.push(name.clone());
                            files.push((full, name));
                        }
                    } else {
                        skipped.push(format!("{}（编译产物缺失，请先编译）", norm_path));
                    }
                }
            }
            ChangedKind::Resource(module, rel) => {
                let from_classes = if module.is_empty() {
                    root.join("target").join("classes").join(&rel)
                } else {
                    root.join(&module).join("target").join("classes").join(&rel)
                };
                let full = if !is_webapp && from_classes.exists() {
                    from_classes
                } else if full_src.exists() {
                    full_src
                } else {
                    skipped.push(format!("{}（源文件缺失）", norm_path));
                    continue;
                };
                let name = if is_webapp && template == "war" {
                    rel
                } else {
                    format!("{}{}", prefix, rel)
                };
                if !entries.contains(&name) {
                    entries.push(name.clone());
                    files.push((full, name));
                }
            }
            ChangedKind::Other => {
                if include_raw && full_src.is_file() {
                    let name = norm_path.clone();
                    if !entries.contains(&name) {
                        entries.push(name.clone());
                        files.push((full_src, name));
                    }
                } else {
                    skipped.push(format!("{}（非标准 Java/资源路径，已跳过）", norm_path));
                }
            }
        }
    }

    if files.is_empty() {
        return Err(format!("没有可打包的产物（共 {} 个文件，全部被跳过）", expanded.len()));
    }

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let label = batch_name.map(sanitize_zip_label).unwrap_or_default();
    let zip_name = if label.is_empty() {
        format!("增量包-批次-{}.zip", stamp)
    } else {
        format!("增量包-{}-{}.zip", label, stamp)
    };
    let zip_path = root.join(zip_name);
    let zf = std::fs::File::create(&zip_path).map_err(|e| format!("创建 ZIP 失败：{}", e))?;
    let mut zip = zip::ZipWriter::new(zf);
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (full, name) in &files {
        let bytes = std::fs::read(full).map_err(|e| format!("读取 {} 失败：{}", name, e))?;
        zip.start_file(name.clone(), opts)
            .map_err(|e| format!("写入 ZIP 失败：{}", e))?;
        std::io::Write::write_all(&mut zip, &bytes)
            .map_err(|e| format!("写入 ZIP 失败：{}", e))?;
    }
    zip.finish().map_err(|e| format!("完成 ZIP 失败：{}", e))?;

    let result = PkgResult {
        zip_path: zip_path.to_string_lossy().to_string(),
        entries,
        skipped,
    };
    let hist_base = match batch_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => format!("批次:{}", n),
        None => "批次打包".into(),
    };
    append_history(root, &result, &hist_base, template, "batch");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_paths() {
        match classify_changed("src/main/java/com/a/Foo.java") {
            ChangedKind::Java(m, rel) => {
                assert_eq!(m, "");
                assert_eq!(rel, "com/a/Foo.java");
            }
            _ => panic!("应识别为 java"),
        }
        match classify_changed("中文模块\\src\\main\\java\\com\\a\\Foo.java") {
            ChangedKind::Java(m, rel) => {
                assert_eq!(m, "中文模块");
                assert_eq!(rel, "com/a/Foo.java");
            }
            _ => panic!("应识别为模块 java（兼容反斜杠与中文路径）"),
        }
        match classify_changed("src/main/resources/app.yml") {
            ChangedKind::Resource(m, r) => {
                assert_eq!(m, "");
                assert_eq!(r, "app.yml");
            }
            _ => panic!("应识别为资源"),
        }
        match classify_changed("web/src/main/webapp/index.html") {
            ChangedKind::Resource(m, r) => {
                assert_eq!(m, "web");
                assert_eq!(r, "index.html");
            }
            _ => panic!("webapp 资源"),
        }
        assert!(matches!(classify_changed("pom.xml"), ChangedKind::Other));
        assert!(matches!(classify_changed("README.md"), ChangedKind::Other));
    }

    #[test]
    fn inner_classes_collected() {
        let root = std::env::temp_dir().join(format!("easyide-pkg-{}", uuid::Uuid::new_v4()));
        let classes = root.join("target").join("classes").join("com").join("demo");
        std::fs::create_dir_all(&classes).unwrap();
        std::fs::write(classes.join("Foo.class"), b"x").unwrap();
        std::fs::write(classes.join("Foo$1.class"), b"x").unwrap();
        std::fs::write(classes.join("Foo$Bar.class"), b"x").unwrap();
        std::fs::write(classes.join("FooBar.class"), b"x").unwrap(); // 不应收集
        let outs = java_outputs(&root.join("target").join("classes"), "com/demo/Foo.java");
        assert!(outs.contains(&"com/demo/Foo.class".to_string()));
        assert!(outs.contains(&"com/demo/Foo$1.class".to_string()));
        assert!(outs.contains(&"com/demo/Foo$Bar.class".to_string()));
        assert!(!outs.iter().any(|o| o.contains("FooBar")));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn template_prefixes() {
        assert_eq!(template_prefix("war"), "WEB-INF/classes/");
        assert_eq!(template_prefix("fatjar"), "BOOT-INF/classes/");
        assert_eq!(template_prefix("classes"), "");
    }

    #[test]
    fn batches_roundtrip_and_build_from_paths() {
        let root = std::env::temp_dir().join(format!("easyide-pkg-batch-{}", uuid::Uuid::new_v4()));
        // 构造一个 Java 源码 + 对应 .class/内部类 + webapp + sql 目录
        let java_src = root.join("modA/src/main/java/com/demo");
        let cls_dir = root.join("modA/target/classes/com/demo");
        let web_dir = root.join("modA/src/main/webapp/pages");
        let sql_dir = root.join("sql");
        std::fs::create_dir_all(&java_src).unwrap();
        std::fs::create_dir_all(&cls_dir).unwrap();
        std::fs::create_dir_all(&web_dir).unwrap();
        std::fs::create_dir_all(&sql_dir).unwrap();
        std::fs::write(java_src.join("App.java"), b"class App {}").unwrap();
        std::fs::write(cls_dir.join("App.class"), b"cls").unwrap();
        std::fs::write(cls_dir.join("App$Inner.class"), b"inner").unwrap();
        std::fs::write(web_dir.join("index.jsp"), b"<html/>").unwrap();
        std::fs::write(sql_dir.join("01_init.sql"), b"SELECT 1;").unwrap();

        let batch = PkgBatch {
            id: "b1".into(),
            name: "上线批次1".into(),
            created: "2026-11-25".into(),
            updated: "2026-11-25".into(),
            files: vec![
                "modA/src/main/java/com/demo/App.java".into(),
                "modA/src/main/webapp/pages/index.jsp".into(),
                "sql".into(),
            ],
        };
        save_batches(&root, &[batch.clone()]).unwrap();
        assert_eq!(list_batches(&root), vec![batch.clone()]);

        let res = build_from_paths(&root, &batch.files, "war", Some("上线批次1"), true).unwrap();
        assert!(Path::new(&res.zip_path).is_file());
        assert!(res.entries.contains(&"WEB-INF/classes/com/demo/App.class".to_string()));
        assert!(res.entries.contains(&"WEB-INF/classes/com/demo/App$Inner.class".to_string()));
        assert!(res.entries.contains(&"pages/index.jsp".to_string()));
        assert!(res.entries.contains(&"sql/01_init.sql".to_string()));
        std::fs::remove_dir_all(&root).ok();
    }
}
