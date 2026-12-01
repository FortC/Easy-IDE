//! 系统级打开：Windows 默认打开方式 / 右键菜单 / 双击文件拉起应用。
//! 支持 .java / .pom / .xml / .md / .markdown / .canvas 等格式。
//! 启动参数中的文件路径 → 定位所属 vault（没有则以其所在文件夹建库）→ 打开文件。

use crate::state::AppState;
use tauri::{AppHandle, State};

#[derive(serde::Serialize)]
pub struct OpenNoteResult {
    pub root: String,
    pub notes: Vec<crate::index::model::NoteIndex>,
    pub rel: String,
    /// 临时打开时的原始文件绝对路径；保存时前端据此回写原文件。
    /// vault 模式恒为 None（编辑的就是原文件）。
    pub origin_abs: Option<String>,
}

#[derive(serde::Serialize, Debug, Clone)]
pub struct FileAssocStatus {
    pub ext: String,
    pub registered: bool,
    pub is_default: bool,
}

/// 支持注册为默认打开方式的文件格式（扩展名, ProgID, 中文描述）
const ASSOC_SPECS: &[(&str, &str, &str)] = &[
    ("java", "EasyIDE.java", "Java 源代码文件 (EasyIDE)"),
    ("pom", "EasyIDE.pom", "Maven POM 文件 (EasyIDE)"),
    ("xml", "EasyIDE.xml", "XML 配置文件 (EasyIDE)"),
    ("md", "EasyIDE.md", "Markdown 文档 (EasyIDE)"),
    ("markdown", "EasyIDE.md", "Markdown 文档 (EasyIDE)"),
    ("canvas", "EasyIDE.canvas", "EasyIDE 画布"),
];

/// 判断启动参数是否为支持直接从系统打开的文件路径（忽略 --flag 等命令行选项）
pub fn is_supported_os_file(arg: &str) -> bool {
    let trimmed = arg.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return false;
    }
    let lower = trimmed.to_lowercase();
    const EXTS: &[&str] = &[
        ".java", ".pom", ".xml", ".md", ".markdown", ".canvas",
        ".yml", ".yaml", ".properties", ".json", ".sql",
        ".ts", ".tsx", ".js", ".jsx", ".vue", ".html", ".css",
        ".rs", ".py", ".go", ".kt", ".gradle", ".txt",
    ];
    EXTS.iter().any(|e| lower.ends_with(e))
}

/// 将用户勾选的格式清单（如 ["java", "pom", "xml", "md"]）展开为完整规格列表；
/// 传入空/None 时默认全部注册；勾选 md 时自动联动 markdown。
fn expand_assoc_specs(exts: Option<&[String]>) -> Vec<(&'static str, &'static str, &'static str)> {
    let Some(list) = exts else {
        return ASSOC_SPECS.to_vec();
    };
    let mut picked: Vec<String> = list
        .iter()
        .map(|s| s.trim().trim_start_matches('.').to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if picked.is_empty() {
        return ASSOC_SPECS.to_vec();
    }
    if picked.iter().any(|e| e == "md") && !picked.iter().any(|e| e == "markdown") {
        picked.push("markdown".into());
    }
    ASSOC_SPECS
        .iter()
        .copied()
        .filter(|(ext, _, _)| picked.iter().any(|p| p == ext))
        .collect()
}

// ---- 临时文件来源映射（rel 文件名 → 原始绝对路径），持久化到配置目录 ----

fn temp_origins_file(app: &AppHandle) -> std::path::PathBuf {
    crate::config::config_dir(app).join("temp-origins.json")
}

fn load_temp_origins(path: &std::path::Path) -> std::collections::HashMap<String, String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn store_temp_origins(path: &std::path::Path, map: &std::collections::HashMap<String, String>) {
    if let Ok(s) = serde_json::to_string(map) {
        crate::config::atomic_write(path, s.as_bytes());
    }
}

/// 取出启动时传入的待打开文件（读取后清空）
#[tauri::command]
pub fn get_pending_file(state: State<'_, AppState>) -> Option<String> {
    let mut pf = state.pending_file.lock().ok()?;
    pf.take()
}

/// 打开一个磁盘上的代码/文档文件（.java / .pom / .xml / .md / .canvas 等）：
/// 1) 在已知 vault 列表中找包含它的库（最长路径前缀）；
/// 2) 找不到则把它所在文件夹作为新库打开；
/// 3) 返回 vault 上下文 + 文件相对路径，前端直接展示。
/// 打开工作区是重 IO（缓存加载/监听启动），放后台线程避免冻结窗口。
#[tauri::command]
pub async fn open_path_from_os(
    app: AppHandle,
    path: String,
) -> Result<OpenNoteResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let abs = std::path::PathBuf::from(&path);
        if !abs.is_absolute() {
            return Err("必须使用绝对路径".into());
        }
        let abs_norm = abs.to_string_lossy().replace('\\', "/");
        let abs_norm = abs_norm.trim_end_matches('/').to_string();
        let lower = abs_norm.to_lowercase();

        // 找包含该文件的 vault（最长前缀优先）
        let vaults = crate::config::load_vaults(&app);
        let mut best: Option<String> = None;
        for v in &vaults {
            let vp = v.path.replace('\\', "/");
            let vp = vp.trim_end_matches('/').to_string();
            let vpl = vp.to_lowercase();
            if lower.starts_with(&format!("{}/", vpl)) {
                match &best {
                    Some(b) if b.len() >= vp.len() => {}
                    _ => best = Some(vp),
                }
            }
        }

        let root_str = match best {
            Some(v) => v,
            None => {
                // 不属于任何库：以文件所在文件夹为库（盘符根如 E:/a.md 须保留 E:/ 而非盘符相对路径 E:）
                match abs_norm.rsplit_once('/') {
                    Some((dir, _)) if dir.ends_with(':') => format!("{}/", dir),
                    Some((dir, _)) if !dir.is_empty() => dir.to_string(),
                    _ => abs_norm.clone(),
                }
            }
        };

        // root_str 与 abs_norm 在 Windows 下盘符大小写可能不一致（如 e:/proj vs E:/proj/a.md），按字符长度截断相对路径
        let prefix_chars = root_str.trim_end_matches('/').chars().count();
        let rel = abs_norm
            .chars()
            .skip(prefix_chars)
            .collect::<String>()
            .trim_start_matches('/')
            .to_string();

        let res = super::vault::open_vault_inner(
            app,
            std::path::PathBuf::from(root_str.clone()),
            root_str,
        )?;
        Ok(OpenNoteResult {
            root: res.root,
            notes: res.notes,
            rel,
            origin_abs: None,
        })
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

// ---- Windows 默认打开方式与右键菜单注册（HKCU 无需管理员，立即生效） ----

#[cfg(target_os = "windows")]
fn notify_shell_assoc_changed() {
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(
            w_event_id: i32,
            u_flags: u32,
            dw_item1: *const std::ffi::c_void,
            dw_item2: *const std::ffi::c_void,
        );
    }
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
}

#[cfg(not(target_os = "windows"))]
fn notify_shell_assoc_changed() {}

fn write_context_reg(exe: &str, exts: Option<&[String]>) -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;

    let specs = expand_assoc_specs(exts);
    if specs.is_empty() {
        return Err("请至少选择一种要注册的文件格式".into());
    }

    let cmd = format!("\"{}\" \"%1\"", exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu
        .open_subkey_with_flags("Software\\Classes", KEY_WRITE)
        .map_err(|e| format!("打开注册表失败：{}", e))?;

    // 应用级注册：使 Windows 10/11「设置 → 默认应用」可直接按应用或按后缀选择 EasyIDE
    let (app_open, _) = classes
        .create_subkey(r"Applications\EasyIDE.exe\shell\open\command")
        .map_err(|e| format!("写入注册表失败：{}", e))?;
    app_open.set_value("", &cmd).map_err(|e| e.to_string())?;
    let (app_sup, _) = classes
        .create_subkey(r"Applications\EasyIDE.exe\SupportedTypes")
        .map_err(|e| format!("写入注册表失败：{}", e))?;

    let (cap_key, _) = hkcu
        .create_subkey(r"Software\EasyIDE\Capabilities")
        .map_err(|e| format!("写入注册表失败：{}", e))?;
    cap_key.set_value("ApplicationName", &"EasyIDE").map_err(|e| e.to_string())?;
    cap_key
        .set_value("ApplicationDescription", &"轻量极速 AI 代码与 Markdown 文档 IDE")
        .map_err(|e| e.to_string())?;
    let (cap_assoc, _) = cap_key
        .create_subkey("FileAssociations")
        .map_err(|e| format!("写入注册表失败：{}", e))?;
    let (reg_apps, _) = hkcu
        .create_subkey(r"Software\RegisteredApplications")
        .map_err(|e| format!("写入注册表失败：{}", e))?;
    reg_apps
        .set_value("EasyIDE", &r"Software\EasyIDE\Capabilities")
        .map_err(|e| e.to_string())?;

    for (ext, prog_id, desc) in specs {
        // 1) ProgID（图标 + 打开命令）
        let (prog_key, _) = classes
            .create_subkey(prog_id)
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        prog_key.set_value("", &desc).map_err(|e| e.to_string())?;
        let (icon_key, _) = prog_key
            .create_subkey("DefaultIcon")
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        icon_key
            .set_value("", &format!("{},0", exe))
            .map_err(|e| e.to_string())?;
        let (open_key, _) = prog_key
            .create_subkey(r"shell\open\command")
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        open_key.set_value("", &cmd).map_err(|e| e.to_string())?;

        // 2) 右键菜单直达项："用 EasyIDE 打开"
        let shell_path = format!(r"SystemFileAssociations\.{}\shell\EasyIDE", ext);
        let (key, _) = classes
            .create_subkey(&shell_path)
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        key.set_value("", &"用 EasyIDE 打开").map_err(|e| e.to_string())?;
        key.set_value("Icon", &exe).map_err(|e| e.to_string())?;
        let (cmd_key, _) = key
            .create_subkey("command")
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        cmd_key.set_value("", &cmd).map_err(|e| e.to_string())?;

        // 3) 扩展名关联：默认 ProgID + OpenWithProgids + Capabilities + SupportedTypes
        let dot_ext = format!(".{}", ext);
        let (ext_root, _) = classes
            .create_subkey(&dot_ext)
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        ext_root.set_value("", &prog_id).map_err(|e| e.to_string())?;

        let (ow_key, _) = ext_root
            .create_subkey("OpenWithProgids")
            .map_err(|e| format!("写入注册表失败：{}", e))?;
        ow_key.set_value(prog_id, &"").map_err(|e| e.to_string())?;

        cap_assoc.set_value(&dot_ext, &prog_id).map_err(|e| e.to_string())?;
        app_sup.set_value(&dot_ext, &"").map_err(|e| e.to_string())?;
    }

    // 4) 文件夹右键菜单："用 EasyIDE 打开"（选中文件夹 + 文件夹空白处，启动独立窗口）
    let dir_cmd = format!("\"{}\" --vault \"%1\"", exe);
    if let Ok((dir_key, _)) = classes.create_subkey(r"Directory\shell\EasyIDE") {
        let _ = dir_key.set_value("", &"用 EasyIDE 打开");
        let _ = dir_key.set_value("Icon", &exe);
        if let Ok((cmd_key, _)) = dir_key.create_subkey("command") {
            let _ = cmd_key.set_value("", &dir_cmd);
        }
    }
    let bg_cmd = format!("\"{}\" --vault \"%V\"", exe);
    if let Ok((bg_key, _)) = classes.create_subkey(r"Directory\Background\shell\EasyIDE") {
        let _ = bg_key.set_value("", &"用 EasyIDE 打开");
        let _ = bg_key.set_value("Icon", &exe);
        if let Ok((cmd_key, _)) = bg_key.create_subkey("command") {
            let _ = cmd_key.set_value("", &bg_cmd);
        }
    }

    notify_shell_assoc_changed();
    Ok(())
}

fn remove_context_reg() -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu
        .open_subkey_with_flags("Software\\Classes", KEY_READ | KEY_WRITE)
        .map_err(|e| format!("打开注册表失败：{}", e))?;

    for (ext, prog_id, _) in ASSOC_SPECS {
        let _ = classes.delete_subkey_all(format!(r"SystemFileAssociations\.{}\shell\EasyIDE", ext));
        // 仅移除本应用注册的 ProgID 值，绝不整棵删除 OpenWithProgids（避免误删 VS Code / IDEA 等其它软件关联）
        if let Ok(ext_key) = classes.open_subkey_with_flags(format!(r".{}\OpenWithProgids", ext), KEY_WRITE) {
            let _ = ext_key.delete_value(prog_id);
            let _ = ext_key.delete_value("EasyIDE.file");
        }
        // 仅当默认关联正是 EasyIDE 时才恢复清空
        if let Ok(ext_root) = classes.open_subkey_with_flags(format!(".{}", ext), KEY_READ | KEY_WRITE) {
            if let Ok(cur) = ext_root.get_value::<String, _>("") {
                if cur.starts_with("EasyIDE.") {
                    let _ = ext_root.delete_value("");
                }
            }
        }
    }
    for (_, prog_id, _) in ASSOC_SPECS {
        let _ = classes.delete_subkey_all(prog_id);
    }
    let _ = classes.delete_subkey_all(r"Directory\shell\EasyIDE");
    let _ = classes.delete_subkey_all(r"Directory\Background\shell\EasyIDE");
    let _ = classes.delete_subkey_all("EasyIDE.file");
    let _ = classes.delete_subkey_all(r"Applications\EasyIDE.exe");
    if let Ok(reg_apps) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_WRITE) {
        let _ = reg_apps.delete_value("EasyIDE");
    }
    let _ = hkcu.delete_subkey_all(r"Software\EasyIDE");

    notify_shell_assoc_changed();
    Ok(())
}

/// 查询 .java / .pom / .xml / .md 的系统关联状态（只读 HKCU）
#[tauri::command]
pub fn get_file_assoc_status() -> Result<Vec<FileAssocStatus>, String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.open_subkey_with_flags("Software\\Classes", KEY_READ).ok();
    let mut out = Vec::with_capacity(4);
    for (ext, prog_id) in [
        ("java", "EasyIDE.java"),
        ("pom", "EasyIDE.pom"),
        ("xml", "EasyIDE.xml"),
        ("md", "EasyIDE.md"),
    ] {
        let mut registered = false;
        let mut is_default = false;
        if let Some(ref cls) = classes {
            if let Ok(ow) = cls.open_subkey_with_flags(format!(r".{}\OpenWithProgids", ext), KEY_READ) {
                if ow.get_raw_value(prog_id).is_ok() || ow.get_raw_value("EasyIDE.file").is_ok() {
                    registered = true;
                }
            }
            // 检查 UserChoice（Windows 10/11 优先）或 HKCU\Software\Classes\.<ext> 默认值
            let uc_path = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{}\UserChoice",
                ext
            );
            if let Ok(uc) = hkcu.open_subkey_with_flags(&uc_path, KEY_READ) {
                if let Ok(p) = uc.get_value::<String, _>("ProgId") {
                    if p == prog_id || p.starts_with("EasyIDE.") || p.eq_ignore_ascii_case("Applications\\EasyIDE.exe") {
                        is_default = true;
                        registered = true;
                    }
                }
            } else if let Ok(er) = cls.open_subkey_with_flags(format!(".{}", ext), KEY_READ) {
                if let Ok(p) = er.get_value::<String, _>("") {
                    if p == prog_id || p.starts_with("EasyIDE.") {
                        is_default = true;
                        registered = true;
                    }
                }
            }
        }
        out.push(FileAssocStatus {
            ext: ext.to_string(),
            registered,
            is_default,
        });
    }
    Ok(out)
}

/// 临时文件打开：拷贝到内置临时目录后以该目录为 vault 打开（拷贝 + 打开放后台线程）
#[tauri::command]
pub async fn open_as_temp(
    app: AppHandle,
    path: String,
) -> Result<OpenNoteResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = std::path::PathBuf::from(&path);
        if !src.is_absolute() || !src.exists() {
            return Err("文件不存在".into());
        }

        // 临时目录：app_config_dir/temp/
        let temp_dir = crate::config::config_dir(&app).join("temp");
        std::fs::create_dir_all(&temp_dir).map_err(|e| format!("创建临时目录失败：{}", e))?;

        // 拷贝文件
        let name = src.file_name().unwrap_or_default().to_string_lossy().to_string();
        let dst = temp_dir.join(&name);
        std::fs::copy(&src, &dst).map_err(|e| format!("拷贝失败：{}", e))?;

        // 记录「临时副本 → 原始文件」映射并持久化，保存时前端据此回写原文件
        let origins_path = temp_origins_file(&app);
        let mut origins = load_temp_origins(&origins_path);
        origins.insert(
            name.clone(),
            src.to_string_lossy().to_string(),
        );
        store_temp_origins(&origins_path, &origins);

        // 以临时目录为 vault 打开
        let root_str = temp_dir.to_string_lossy().to_string();
        let res = super::vault::open_vault_inner(app, temp_dir, root_str)?;
        Ok(OpenNoteResult {
            root: res.root,
            notes: res.notes,
            rel: name,
            origin_abs: Some(src.to_string_lossy().to_string()),
        })
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 临时文件保存回写：按「临时副本文件名」查来源映射，把内容写回原始文件。
/// 返回 Ok(true) = 已回写；Ok(false) = 该文件不是临时打开（无映射，调用方可忽略）。
/// 映射存在但原始文件丢失时返回 Err —— 不能静默吞掉用户的编辑。
#[tauri::command]
pub fn save_temp_back(app: AppHandle, path: String, content: String) -> Result<bool, String> {
    let origins_path = temp_origins_file(&app);
    let origins = load_temp_origins(&origins_path);
    let Some(origin) = origins.get(&path) else {
        return Ok(false);
    };
    let dst = std::path::PathBuf::from(origin);
    if !dst.exists() {
        return Err(format!("原始文件已不存在：{}", origin));
    }
    std::fs::write(&dst, content).map_err(|e| format!("回写原文件失败：{}", e))?;
    Ok(true)
}

/// 打开 Windows 设置 → 默认应用（让用户把 EasyIDE 设为 .java/.pom/.xml/.md 默认应用）
/// 走 CREATE_NO_WINDOW：否则 `cmd /C start` 会闪一个黑窗。
#[tauri::command]
pub fn open_default_apps_settings() -> Result<(), String> {
    crate::toolchain::hidden_new("cmd")
        .args(["/C", "start", "", "ms-settings:defaultapps"])
        .spawn()
        .map_err(|e| format!("打开系统默认应用设置失败：{}", e))?;
    Ok(())
}

/// 注册文件关联、右键菜单与默认打开方式候选（使用当前运行的 exe 路径；可按后缀筛选）
#[tauri::command]
pub fn register_context_menu(exts: Option<Vec<String>>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("获取程序路径失败：{}", e))?;
    let exe = exe.to_string_lossy().to_string();
    write_context_reg(&exe, exts.as_deref())
}

/// 取消注册
#[tauri::command]
pub fn unregister_context_menu() -> Result<(), String> {
    remove_context_reg()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_origins_roundtrip() {
        let dir = std::env::temp_dir().join(format!("easyide-test-origins-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("temp-origins.json");

        assert!(load_temp_origins(&file).is_empty(), "不存在的映射文件应返回空表");

        let mut map = std::collections::HashMap::new();
        map.insert("a.md".to_string(), r"C:\docs\a.md".to_string());
        map.insert("b.md".to_string(), "/home/u/b.md".to_string());
        store_temp_origins(&file, &map);

        let loaded = load_temp_origins(&file);
        assert_eq!(loaded.get("a.md").unwrap(), r"C:\docs\a.md");
        assert_eq!(loaded.get("b.md").unwrap(), "/home/u/b.md");

        // 同名文件再次临时打开 → 覆盖旧来源（语义：映射始终对应当前副本）
        map.insert("a.md".to_string(), r"C:\other\a.md".to_string());
        store_temp_origins(&file, &map);
        let reloaded = load_temp_origins(&file);
        assert_eq!(reloaded.len(), 2);
        assert_eq!(reloaded.get("a.md").unwrap(), r"C:\other\a.md");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn temp_origins_tolerates_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("easyide-test-origins-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("temp-origins.json");
        std::fs::write(&file, "{not valid json").unwrap();
        assert!(load_temp_origins(&file).is_empty(), "损坏的映射文件应回退为空表而非报错");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn supported_os_file_accepts_java_pom_xml_md() {
        assert!(is_supported_os_file(r"D:\proj\App.java"));
        assert!(is_supported_os_file(r"D:\proj\pom.xml"));
        assert!(is_supported_os_file(r"C:\m2\spring-boot-3.2.pom"));
        assert!(is_supported_os_file(r"D:\docs\README.MD"));
        assert!(is_supported_os_file(r"D:\docs\board.canvas"));
        assert!(!is_supported_os_file("--minimized"));
        assert!(!is_supported_os_file(r"D:\bin\app.exe"));
    }

    #[test]
    fn expand_assoc_specs_links_md_and_markdown() {
        let list = vec!["java".to_string(), ".pom".to_string(), "xml".to_string(), "md".to_string()];
        let specs = expand_assoc_specs(Some(&list));
        let exts: Vec<&str> = specs.iter().map(|(e, _, _)| *e).collect();
        assert!(exts.contains(&"java"));
        assert!(exts.contains(&"pom"));
        assert!(exts.contains(&"xml"));
        assert!(exts.contains(&"md"));
        assert!(exts.contains(&"markdown"));
        assert!(!exts.contains(&"canvas"));
    }
}
