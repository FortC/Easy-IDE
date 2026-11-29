//! 文件操作命令：读写 md/canvas、文件树、新建/重命名/删除、粘贴图片。
//! 所有相对路径都经 safe_join 校验，出不了 vault。

use crate::config;
use crate::state::{AppState, VaultContext};
use chrono::Local;
use std::path::Path;
use tauri::{AppHandle, State};

fn with_vault<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&VaultContext) -> Result<T, String>,
) -> Result<T, String> {
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    match guard.as_ref() {
        Some(vc) => f(vc),
        None => Err("尚未打开知识库".into()),
    }
}

/// 取工作区根目录快照（锁内取值，不跨 await 持锁）
fn vault_root(state: &State<'_, AppState>) -> Result<std::path::PathBuf, String> {
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    guard
        .as_ref()
        .map(|vc| vc.root.clone())
        .ok_or_else(|| "尚未打开知识库".to_string())
}

// ---------------- 读写 ----------------

/// 单次文本读取上限（避免误点数百 MB 日志/转储文件耗尽 WebView 内存）
const MAX_TEXT_READ_BYTES: u64 = 16 * 1024 * 1024;

#[tauri::command]
pub fn read_text_file(state: State<'_, AppState>, path: String) -> Result<String, String> {
    with_vault(&state, |vc| {
        let full = vc.safe_join(&path).map_err(|e| e.to_string())?;
        if let Ok(meta) = std::fs::metadata(&full) {
            if meta.len() > MAX_TEXT_READ_BYTES {
                return Err(format!(
                    "文件过大（{:.1} MB），超过编辑器读取上限 16 MB",
                    meta.len() as f64 / (1024.0 * 1024.0)
                ));
            }
        }
        std::fs::read_to_string(&full).map_err(|e| format!("读取失败：{}", e))
    })
}

/// 写文件（md / canvas / css 片段以外的 vault 内文本）
#[tauri::command]
pub fn write_text_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> Result<(), String> {
    with_vault(&state, |vc| {
        // 配方与保存动作目录由专属命令独占写入（防 ./ 或重复斜杠绕过及 Agent 注入）
        let full = crate::state::ensure_writable_in_vault(&vc.root, &path)
            .map_err(|e| e.to_string())?;
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{}", e))?;
        }
        std::fs::write(&full, content).map_err(|e| format!("写入失败：{}", e))
    })
}

#[tauri::command]
pub fn path_exists(state: State<'_, AppState>, path: String) -> Result<bool, String> {
    with_vault(&state, |vc| {
        let full = vc.safe_join(&path).map_err(|e| e.to_string())?;
        Ok(full.exists())
    })
}

// ---------------- 文件树 ----------------

#[derive(serde::Serialize)]
pub struct FsEntry {
    pub name: String,
    /// 相对路径（'/' 分隔）
    pub path: String,
    pub is_dir: bool,
    /// md / canvas / image / other
    pub kind: String,
}

fn entry_kind(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    for ext in [".md", ".markdown"] {
        if lower.ends_with(ext) {
            return "md";
        }
    }
    if lower.ends_with(".canvas") {
        return "canvas";
    }
    if lower.ends_with(".graph") {
        return "graph";
    }
    if [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".ico", ".avif",
    ]
    .iter()
    .any(|e| lower.ends_with(e))
    {
        return "image";
    }
    "other"
}

/// 列出某目录下一层内容（目录在前，按名称排序）
#[tauri::command]
pub fn list_dir(state: State<'_, AppState>, path: Option<String>) -> Result<Vec<FsEntry>, String> {
    with_vault(&state, |vc| {
        let full = vc
            .safe_join(path.as_deref().unwrap_or(""))
            .map_err(|e| e.to_string())?;
        let mut dirs: Vec<FsEntry> = vec![];
        let mut files: Vec<FsEntry> = vec![];
        let entries = std::fs::read_dir(&full).map_err(|e| format!("读取目录失败：{}", e))?;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // IDE 需要展示项目点文件（.github/.mvn/.gitignore 等），只隐藏版本库与应用私有目录
            // .svn 必须一并隐藏：SVN 1.6 每个子目录都有 .svn，不隐藏的话点开就是几千个文件
            if name == ".git" || name == ".svn" || name == ".easyide" || name == "Thumbs.db" {
                continue;
            }
            let rel = e
                .path()
                .strip_prefix(&vc.root)
                .unwrap_or(&e.path())
                .to_string_lossy()
                .replace('\\', "/");
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let item = FsEntry {
                name: name.clone(),
                path: rel,
                is_dir,
                kind: if is_dir { "dir".into() } else { entry_kind(&name).into() },
            };
            if is_dir {
                dirs.push(item);
            } else {
                files.push(item);
            }
        }
        dirs.sort_by_cached_key(|a| a.name.to_lowercase());
        files.sort_by_cached_key(|a| a.name.to_lowercase());
        dirs.extend(files);
        Ok(dirs)
    })
}

// ---------------- 新建 / 重命名 / 删除 ----------------

/// 文件名净化：去掉 Windows 非法字符
fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "未命名".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 同名自动加序号：foo.md → foo 2.md
fn unique_path(mut full: std::path::PathBuf) -> std::path::PathBuf {
    if !full.exists() {
        return full;
    }
    let stem = full.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = full
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = full.parent().unwrap_or(Path::new("")).to_path_buf();
    for i in 2..1000 {
        full = parent.join(format!("{} {}{}", stem, i, ext));
        if !full.exists() {
            return full;
        }
    }
    full
}

/// 新建笔记（可选初始内容，例如模板）
#[tauri::command]
pub fn create_note(
    state: State<'_, AppState>,
    folder: Option<String>,
    title: String,
    content: Option<String>,
) -> Result<String, String> {
    with_vault(&state, |vc| {
        let dir = folder.unwrap_or_default();
        let name = sanitize_name(&title);
        let name = if name.to_lowercase().ends_with(".md") { name } else { format!("{}.md", name) };
        let dir_full = crate::state::ensure_writable_in_vault(&vc.root, &dir)
            .map_err(|e| e.to_string())?;
        let full = unique_path(dir_full.join(&name));
        if crate::state::is_protected_easyide_path(&vc.root, &full) {
            return Err("配方与动作配置文件由系统独占管理，不允许直接写入".into());
        }
        // 父目录不存在时自动创建（新建日记/模板等场景）
        std::fs::create_dir_all(&dir_full).map_err(|e| format!("创建目录失败：{}", e))?;
        std::fs::write(&full, content.unwrap_or_default())
            .map_err(|e| format!("创建失败：{}", e))?;
        Ok(full
            .strip_prefix(&vc.root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/"))
    })
}

#[tauri::command]
pub fn create_folder(
    state: State<'_, AppState>,
    parent: Option<String>,
    name: String,
) -> Result<String, String> {
    with_vault(&state, |vc| {
        let full = unique_path(
            crate::state::ensure_writable_in_vault(&vc.root, parent.as_deref().unwrap_or(""))
                .map_err(|e| e.to_string())?
                .join(sanitize_name(&name)),
        );
        if crate::state::is_protected_easyide_path(&vc.root, &full) {
            return Err("受保护目录不允许创建".into());
        }
        std::fs::create_dir_all(&full).map_err(|e| format!("创建失败：{}", e))?;
        Ok(full
            .strip_prefix(&vc.root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/"))
    })
}

/// 重命名（同目录）；笔记类文件在新名不含点号时自动保留原扩展名，代码文件允许自由改扩展名
#[tauri::command]
pub fn rename_path(
    state: State<'_, AppState>,
    path: String,
    new_name: String,
) -> Result<String, String> {
    with_vault(&state, |vc| {
        let old = crate::state::ensure_writable_in_vault(&vc.root, &path)
            .map_err(|e| e.to_string())?;
        if !old.exists() {
            return Err("文件不存在".into());
        }
        if old == vc.root {
            return Err("不能重命名工作区根目录".into());
        }
        let mut name = sanitize_name(&new_name);
        // 仅针对笔记/画布/图谱且用户输入不含扩展名时补全原扩展名；代码文件支持改后缀（如 Foo.txt → Foo.java）
        if old.is_file() && !name.contains('.') {
            let orig_ext = old
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()));
            if let Some(ext) = orig_ext {
                if matches!(ext.as_str(), ".md" | ".markdown" | ".canvas" | ".graph") {
                    name.push_str(&ext);
                }
            }
        }
        let parent = old.parent().unwrap_or(Path::new("")).to_path_buf();
        let candidate = parent.join(&name);
        if candidate == old {
            return Ok(old
                .strip_prefix(&vc.root)
                .unwrap_or(&old)
                .to_string_lossy()
                .replace('\\', "/"));
        }
        let new_full = unique_path(candidate);
        if crate::state::is_protected_easyide_path(&vc.root, &new_full) {
            return Err("配方与动作配置文件由系统独占管理，不允许覆盖".into());
        }
        std::fs::rename(&old, &new_full).map_err(|e| format!("重命名失败：{}", e))?;
        Ok(new_full
            .strip_prefix(&vc.root)
            .unwrap_or(&new_full)
            .to_string_lossy()
            .replace('\\', "/"))
    })
}

/// 删除到系统回收站
#[tauri::command]
pub fn delete_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    with_vault(&state, |vc| {
        let full = crate::state::ensure_writable_in_vault(&vc.root, &path)
            .map_err(|e| e.to_string())?;
        if full == vc.root {
            return Err("不能删除知识库根目录".into());
        }
        trash::delete(&full).map_err(|e| format!("删除失败：{}", e))
    })
}

// ---------------- 粘贴图片 ----------------

/// 保存粘贴的图片字节到附件目录，返回相对路径
#[tauri::command]
pub fn save_image(
    app: AppHandle,
    state: State<'_, AppState>,
    data: Vec<u8>,
    ext: String,
) -> Result<String, String> {
    let settings = config::load_settings(&app);
    with_vault(&state, |vc| {
        let dir = settings.attachments_dir.trim().trim_matches('/').to_string();
        let dir = if dir.is_empty() { "assets".to_string() } else { dir };
        let ext = ext.trim_start_matches('.').to_lowercase();
        let ext = if ext.is_empty() { "png".to_string() } else { ext };
        let now = Local::now();
        let name = format!("Pasted image {}.{}", now.format("%Y%m%d%H%M%S"), ext);
        let dir_full = crate::state::ensure_writable_in_vault(&vc.root, &dir)
            .map_err(|e| e.to_string())?;
        let full = unique_path(dir_full.join(&name));
        if crate::state::is_protected_easyide_path(&vc.root, &full) {
            return Err("不允许将图片保存到受保护配置目录".into());
        }
        std::fs::create_dir_all(&dir_full).map_err(|e| format!("创建附件目录失败：{}", e))?;
        std::fs::write(&full, &data).map_err(|e| format!("写入图片失败：{}", e))?;
        Ok(full
            .strip_prefix(&vc.root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/"))
    })
}

/// 全库文件列表（含修改时间）：日历看板按日期聚合
#[derive(serde::Serialize)]
pub struct FileWithTime {
    pub path: String,
    pub mtime: u64,
    /// md | canvas | image | other
    pub kind: String,
}

/// 全库文件列表（含修改时间）：日历看板按日期聚合（全库遍历放后台线程，避免大库冻结窗口）
#[tauri::command]
pub async fn list_all_files_with_mtime(
    state: State<'_, AppState>,
) -> Result<Vec<FileWithTime>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || walk_files_with_mtime(&root))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))
}

fn walk_files_with_mtime(root: &Path) -> Vec<FileWithTime> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !name.starts_with('.')
                && !crate::code_index::engine::is_excluded_dir(&name)
                && name != "Thumbs.db"
        })
    {
        let Ok(e) = entry else { continue };
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let kind = entry_kind(&name).to_string();
        if kind == "other" {
            continue; // 只关注 md / canvas / graph / image
        }
        let rel = e
            .path()
            .strip_prefix(root)
            .unwrap_or(e.path())
            .to_string_lossy()
            .replace('\\', "/");
        let mtime = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(FileWithTime { path: rel, mtime, kind });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.mtime));
    out
}

/// 复制文件为副本：foo.md → foo 副本.md
#[tauri::command]
pub fn duplicate_file(state: State<'_, AppState>, path: String) -> Result<String, String> {
    with_vault(&state, |vc| {
        let src = crate::state::ensure_writable_in_vault(&vc.root, &path)
            .map_err(|e| e.to_string())?;
        if !src.exists() {
            return Err("文件不存在".into());
        }
        let stem = src.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let parent = src.parent().unwrap_or(Path::new("")).to_path_buf();
        let dst = unique_path(parent.join(format!("{} 副本{}", stem, ext)));
        if crate::state::is_protected_easyide_path(&vc.root, &dst) {
            return Err("不允许在受保护目录创建副本".into());
        }
        std::fs::copy(&src, &dst).map_err(|e| format!("复制失败：{}", e))?;
        Ok(dst
            .strip_prefix(&vc.root)
            .unwrap_or(&dst)
            .to_string_lossy()
            .replace('\\', "/"))
    })
}

/// 批量删除（到回收站；批量回收站操作放后台线程，避免大文件冻结窗口）
#[tauri::command]
pub async fn delete_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut deleted = Vec::new();
        let mut errors = Vec::new();
        for p in &paths {
            let full = crate::state::ensure_writable_in_vault(&root, p).map_err(|e| e.to_string())?;
            if full == root {
                continue;
            }
            match trash::delete(&full) {
                Ok(()) => deleted.push(p.clone()),
                Err(e) => errors.push(format!("{}: {}", p, e)),
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        Ok(deleted)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 导出用：把文本写到 vault 外（用户通过保存对话框选定的绝对路径）
#[tauri::command]
pub fn write_external(path: String, content: String) -> Result<(), String> {
    let full = Path::new(&path);
    if !full.is_absolute() {
        return Err("必须使用绝对路径".into());
    }
    if crate::state::is_protected_components(full) {
        return Err("不允许覆盖受保护的配方与动作配置文件".into());
    }
    std::fs::write(full, content).map_err(|e| format!("写入失败：{}", e))
}

/// 读取 vault 外文件的字节（图片导入画布等场景，路径来自系统文件对话框）
#[tauri::command]
pub fn read_external_binary(path: String) -> Result<Vec<u8>, String> {
    let full = Path::new(&path);
    if !full.is_absolute() {
        return Err("必须使用绝对路径".into());
    }
    if let Ok(meta) = std::fs::metadata(full) {
        if meta.len() > 64 * 1024 * 1024 {
            return Err("资源文件超过 64 MB 读取上限".into());
        }
    }
    std::fs::read(full).map_err(|e| format!("读取失败：{}", e))
}

const MAX_COPY_DEPTH: usize = 32;
const MAX_COPY_FILES: usize = 5000;

/// 递归复制文件或目录（带深度、文件数上限与自包含目录防护）
fn copy_entry_recursive(
    src: &Path,
    dst: &Path,
    depth: usize,
    copied_files: &mut usize,
) -> Result<(), String> {
    if depth > MAX_COPY_DEPTH {
        return Err(format!("目录嵌套超过 {} 层，已中止复制", MAX_COPY_DEPTH));
    }
    if src.is_dir() {
        std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败：{}", e))?;
        let rd = std::fs::read_dir(src).map_err(|e| format!("读取目录失败：{}", e))?;
        for entry in rd.flatten() {
            let child_src = entry.path();
            let Some(name) = child_src.file_name() else {
                continue;
            };
            let child_dst = dst.join(name);
            copy_entry_recursive(&child_src, &child_dst, depth + 1, copied_files)?;
        }
        Ok(())
    } else {
        *copied_files += 1;
        if *copied_files > MAX_COPY_FILES {
            return Err(format!("单次复制文件数超过 {} 上限，已中止", MAX_COPY_FILES));
        }
        std::fs::copy(src, dst)
            .map(|_| ())
            .map_err(|e| format!("复制 {} 失败：{}", src.display(), e))
    }
}

/// 将若干外部绝对路径（支持文件与文件夹）安全复制到工作区指定相对目录
fn copy_paths_into_vault(
    root: &Path,
    folder: &str,
    paths: &[String],
) -> Result<Vec<String>, String> {
    let dir_full =
        crate::state::ensure_writable_in_vault(root, folder).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir_full).map_err(|e| format!("创建目录失败：{}", e))?;
    let dir_canon = std::fs::canonicalize(&dir_full).unwrap_or_else(|_| dir_full.clone());

    let mut imported = Vec::new();
    let mut copied_files = 0usize;
    for p in paths {
        let src = Path::new(p);
        if !src.is_absolute() || !src.exists() {
            continue;
        }
        // 防止把目录复制到它自身或其子目录中导致无限递归
        if src.is_dir() {
            if let Ok(src_canon) = std::fs::canonicalize(src) {
                if dir_canon == src_canon || dir_canon.starts_with(&src_canon) {
                    return Err(format!("不能把目录「{}」复制到其自身子目录中", src.display()));
                }
            }
        }
        let name = src
            .file_name()
            .map(|n| sanitize_name(&n.to_string_lossy()))
            .unwrap_or_else(|| "导入文件".into());
        let full = unique_path(dir_full.join(&name));
        if crate::state::is_protected_easyide_path(root, &full) {
            continue;
        }
        copy_entry_recursive(src, &full, 0, &mut copied_files)?;
        imported.push(
            full.strip_prefix(root)
                .unwrap_or(&full)
                .to_string_lossy()
                .replace('\\', "/"),
        );
    }
    Ok(imported)
}

/// 读取操作系统剪贴板中复制的文件/文件夹路径列表（Windows CF_HDROP，零外部 crate 依赖）
#[cfg(target_os = "windows")]
fn read_clipboard_file_paths() -> Result<Vec<String>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    const CF_HDROP: u32 = 15;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: *mut std::ffi::c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut std::ffi::c_void;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn DragQueryFileW(
            hdrop: *mut std::ffi::c_void,
            idx: u32,
            buf: *mut u16,
            cch: u32,
        ) -> u32;
    }

    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return Ok(Vec::new());
        }
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("无法打开系统剪贴板（可能正被其它程序占用），请重试".into());
        }
        let result = (|| {
            let hdrop = GetClipboardData(CF_HDROP);
            if hdrop.is_null() {
                return Ok(Vec::new());
            }
            let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0);
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1);
                if got > 0 {
                    let s = OsString::from_wide(&buf[..got as usize])
                        .to_string_lossy()
                        .to_string();
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }
            Ok(out)
        })();
        CloseClipboard();
        result
    }
}

#[cfg(not(target_os = "windows"))]
fn read_clipboard_file_paths() -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

/// 导入文件：把外部文件/文件夹复制进 vault 指定目录（同名自动加序号；批量复制放后台线程）
#[tauri::command]
pub async fn import_files(
    state: State<'_, AppState>,
    folder: Option<String>,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let dir = folder.unwrap_or_default();
        copy_paths_into_vault(&root, &dir, &paths)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 粘贴系统剪贴板中的外部文件/文件夹到工作区指定目录（左侧目录树 Ctrl+V / 右键粘贴）
#[tauri::command]
pub async fn paste_clipboard_files(
    state: State<'_, AppState>,
    folder: Option<String>,
) -> Result<Vec<String>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let paths = read_clipboard_file_paths()?;
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let dir = folder.unwrap_or_default();
        copy_paths_into_vault(&root, &dir, &paths)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 在系统文件资源管理器中定位并高亮指定相对路径（仿 IDEA Open In -> Explorer）
#[tauri::command]
pub fn reveal_in_explorer(state: State<'_, AppState>, path: Option<String>) -> Result<(), String> {
    let rel = path.unwrap_or_default();
    let full = with_vault(&state, |vc| {
        vc.safe_join(rel.trim()).map_err(|e| e.to_string())
    })?;
    if !full.exists() {
        return Err("目标路径在磁盘上不存在".into());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let win_path = full.to_string_lossy().replace('/', "\\").replace('"', "");
        let mut cmd = std::process::Command::new("explorer.exe");
        if rel.trim().is_empty() {
            cmd.arg(&win_path);
        } else {
            cmd.raw_arg(format!("/select,\"{}\"", win_path));
        }
        cmd.spawn()
            .map_err(|e| format!("打开资源管理器失败：{}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&full)
            .spawn()
            .map_err(|e| format!("打开 Finder 失败：{}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if full.is_dir() {
            full.as_path()
        } else {
            full.parent().unwrap_or(full.as_path())
        };
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开文件管理器失败：{}", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_paths_into_vault_handles_files_folders_and_prevents_self_copy() {
        let base = std::env::temp_dir().join(format!(
            "easyide-paste-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let ext = base.join("external");
        let vault = base.join("vault");
        std::fs::create_dir_all(ext.join("sub")).unwrap();
        std::fs::create_dir_all(vault.join("target")).unwrap();
        std::fs::write(ext.join("hello.java"), "class Hello {}").unwrap();
        std::fs::write(ext.join("sub").join("nested.txt"), "ok").unwrap();

        let copied = copy_paths_into_vault(
            &vault,
            "target",
            &[
                ext.join("hello.java").to_string_lossy().to_string(),
                ext.join("sub").to_string_lossy().to_string(),
            ],
        )
        .unwrap();
        assert_eq!(copied.len(), 2);
        assert!(vault.join("target").join("hello.java").is_file());
        assert!(vault.join("target").join("sub").join("nested.txt").is_file());

        // 同名再次粘贴应自动加序号而不是覆盖
        let copied2 = copy_paths_into_vault(
            &vault,
            "target",
            &[ext.join("hello.java").to_string_lossy().to_string()],
        )
        .unwrap();
        assert_eq!(copied2.len(), 1);
        assert_ne!(copied2[0], "target/hello.java");

        // 目录粘贴进自身子目录必须被拒绝
        let err = copy_paths_into_vault(
            &vault,
            "target/sub",
            &[vault.join("target").to_string_lossy().to_string()],
        );
        assert!(err.is_err());

        std::fs::remove_dir_all(&base).ok();
    }
}
