//! 应用配置：settings.json / vaults.json，存放于 Tauri app 配置目录（vault 之外）。
//! vault 列表仅记录路径，不存任何笔记业务数据。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

// ---------------- 数据结构 ----------------

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,               // "dark" | "light"
    pub attachments_dir: String,     // 粘贴图片存放目录（vault 内相对路径）
    pub templates_dir: String,       // 模板文件夹
    pub daily_dir: String,           // 每日笔记存放目录
    pub daily_format: String,        // 日记文件名格式
    /// 日记使用的模板文件名（templates_dir 内，不含路径）
    pub daily_template: Option<String>,
    /// 新建日记自动附加的标签（空 = 不加）
    pub daily_tag: String,
    pub last_vault: Option<String>,
    pub mcp_configs: Vec<McpServerConfig>,
    pub active_mcp: Option<String>,
    pub sync_interval_minutes: u64, // 0 = 仅手动同步
    pub css_snippets: Vec<SnippetState>,
    /// AI 配置：openai 兼容接口 或 anthropic
    pub ai_provider: String, // "openai" | "anthropic"
    pub ai_base_url: String, // 自定义 baseURL（中转/兼容站）
    pub ai_api_key: String,
    pub ai_model: String,
    /// 界面语言：zh | en
    pub language: String,
    /// 全局字体缩放：xs | sm | md | lg | xl
    pub font_scale: String,
    /// 动效强度：full | reduced | off（与系统 prefers-reduced-motion 双保险）
    pub motion_level: String,
    /// 代码配色主题（"auto" 跟随界面；其余值见前端 lib/editorThemes.ts）
    pub code_theme: String,
    /// AI 日志模板
    pub log_template: String,
    /// AI 日志模板文件夹（vault 内相对路径，放 md/txt/skill 规则文件）
    pub log_templates_dir: String,
    /// 选中的日志模板文件名（空 = 使用内置默认模板）
    pub log_template_name: String,
    /// 工具链路径（空 = 自动探测）：JDK 主目录或 java.exe
    pub jdk_path: String,
    /// Maven 主目录或 mvn.cmd 路径
    pub maven_path: String,
    /// 全局默认 Maven settings.xml 路径（空 = 自动继承 .idea 或 Maven 默认）
    #[serde(default)]
    pub maven_settings: String,
    /// 全局默认 Maven 本地仓库路径（-Dmaven.repo.local；空 = 自动继承 .idea 或 ~/.m2/repository）
    #[serde(default)]
    pub maven_repo_local: String,
    /// Maven 默认并行构建线程数（如 "1C" / "2C" / "4"；空 = 单线程默认）
    #[serde(default)]
    pub maven_threads: String,
    /// Maven 构建默认跳过测试（-DskipTests）
    #[serde(default)]
    pub maven_skip_tests: bool,
    /// Maven 默认离线模式（-o）
    #[serde(default)]
    pub maven_offline: bool,
    /// 默认 JVM 初始堆内存（如 "512m"；空 = JVM 默认）
    #[serde(default)]
    pub jvm_xms: String,
    /// 默认 JVM 最大堆内存（如 "2048m"；空 = JVM 默认）
    #[serde(default)]
    pub jvm_xmx: String,
    /// 默认附加 JVM / MAVEN_OPTS 参数（如 "-Dfile.encoding=UTF-8 -XX:+UseG1GC"）
    #[serde(default)]
    pub jvm_options: String,
    /// 自动继承当前项目 `.idea` 配置（JDK / Maven / settings.xml / 本地仓库 / VM 参数，默认开启）
    #[serde(default = "default_true")]
    pub auto_inherit_idea: bool,
    /// node.exe 路径
    pub node_path: String,
    /// git.exe 路径
    pub git_path: String,
    /// svn.exe 路径（空 = 自动探测）
    #[serde(default)]
    pub svn_path: String,
    /// JRebel Agent 路径（jrebel64.dll / jrebel.jar 或所在目录；空 = 自动扫描 IDEA 插件目录）
    #[serde(default)]
    pub jrebel_path: String,
    /// 小计（jot）存放目录（vault 内相对路径；空 = "jots"）
    #[serde(default)]
    pub jot_dir: String,
    /// 自定义快捷键：action id → 键序列（如 "Ctrl+Shift+P"）；空 = 使用默认
    pub keybindings: std::collections::HashMap<String, String>,
    /// B7-B 档：是否启用本地模型端点（Ollama / llama.cpp 等 OpenAI 兼容服务）
    #[serde(default)]
    pub local_llm_enabled: bool,
    /// B7-B 档：本地端点 baseURL，如 http://localhost:11434/v1（默认即 Ollama）
    #[serde(default)]
    pub local_llm_base: String,
    /// B7-B 档：模型名，如 qwen2.5-coder:7b（留空时后端探测）
    #[serde(default)]
    pub local_llm_model: String,
    /// 多套 AI 接口档案（OpenAI / Anthropic / 兼容中转等独立保存，切换互不覆盖 Key）
    #[serde(default)]
    pub ai_profiles: Vec<AiProfile>,
    /// 当前激活的 AI 档案 id（空 = 直接使用顶层 ai_* 字段）
    #[serde(default)]
    pub active_ai_profile: String,
    /// 用户自定义的 AI CLI 快捷项（补充内置 claude / codex / gemini / opencode / aider）
    #[serde(default)]
    pub ai_custom_clis: Vec<AiCliItem>,
    /// 内置 AI CLI 的非交互团队调度模板覆盖（cli_id -> 命令模板，支持 {prompt} / {prompt_file}，不含占位符走 stdin）
    #[serde(default)]
    pub ai_cli_templates: HashMap<String, String>,
    /// 人工编写代码时是否启用 AI 行内代码预测（Ghost Text，默认开启）
    #[serde(default = "default_true")]
    pub ai_code_predict: bool,
    /// 应用发布平台灰度更新通道（"stable" | "beta"，默认 "stable"）
    #[serde(default = "default_update_channel")]
    pub update_channel: String,
    /// 启动后静默自动检查灰度更新（默认开启）
    #[serde(default = "default_true")]
    pub update_auto_check: bool,
    /// 本地自动化桥接服务（127.0.0.1 随机端口 + 令牌鉴权，供 easyide-cli 与外部 Agent 接入）
    #[serde(default = "default_true")]
    pub automation_bridge_enabled: bool,
}

fn default_true() -> bool {
    true
}

fn default_update_channel() -> String {
    "stable".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AiProfile {
    pub id: String,
    pub name: String,
    /// "openai" | "anthropic"
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// 该档案关联的候选模型列表（从 CC Switch / Pi 导入或拉取模型列表后自动沉淀，供面板快捷切换）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AiCliItem {
    pub acp: bool,
    pub id: String,
    pub name: String,
    /// 启动命令（如 `claude`、`codex` 或自定义脚本）
    pub command: String,
    /// 默认附加参数（可选）
    pub args: String,
    /// 多 Agent 团队非交互调度模板（可选；支持 {prompt} / {prompt_file}，留空则向 stdin 写入任务提示词）
    #[serde(default)]
    pub task_template: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SnippetState {
    pub name: String,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub enabled: bool,
    /// 同步四操作绑定的工具名（空 = 按约定名自动匹配）
    pub tool_map: McpToolMap,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct McpToolMap {
    pub list: Option<String>,
    pub download: Option<String>,
    pub upload: Option<String>,
    pub delete: Option<String>,
    pub mkdir: Option<String>,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            args: vec![],
            env: HashMap::new(),
            enabled: true,
            tool_map: McpToolMap::default(),
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            attachments_dir: "assets".into(),
            templates_dir: "templates".into(),
            daily_dir: "daily".into(),
            daily_format: "YYYY-MM-DD".into(),
            daily_template: None,
            daily_tag: String::new(),
            last_vault: None,
            mcp_configs: vec![],
            active_mcp: None,
            sync_interval_minutes: 0,
            css_snippets: vec![],
            ai_provider: "openai".into(),
            ai_base_url: "https://api.openai.com/v1".into(),
            ai_api_key: String::new(),
            ai_model: "gpt-4o-mini".into(),
            language: "zh".into(),
            font_scale: "sm".into(),
            motion_level: "full".into(),
            code_theme: "auto".into(),
            log_template: String::new(),
            log_templates_dir: "log-templates".into(),
            log_template_name: String::new(),
            jdk_path: String::new(),
            maven_path: String::new(),
            maven_settings: String::new(),
            maven_repo_local: String::new(),
            maven_threads: String::new(),
            maven_skip_tests: false,
            maven_offline: false,
            jvm_xms: String::new(),
            jvm_xmx: String::new(),
            jvm_options: String::new(),
            auto_inherit_idea: true,
            node_path: String::new(),
            git_path: String::new(),
            svn_path: String::new(),
            jrebel_path: String::new(),
            jot_dir: String::new(),
            keybindings: std::collections::HashMap::new(),
            // 本地模型默认关闭：用户没装 Ollama 时开着只会让请求全部失败
            local_llm_enabled: false,
            local_llm_base: "http://localhost:11434/v1".into(),
            local_llm_model: String::new(),
            ai_profiles: vec![],
            active_ai_profile: String::new(),
            ai_custom_clis: vec![],
            ai_cli_templates: HashMap::new(),
            ai_code_predict: true,
            update_channel: "stable".into(),
            update_auto_check: true,
            automation_bridge_enabled: true,
        }
    }
}

impl AppSettings {
    /// 小计目录（空 = 默认 "jots"）。当前 Rust 侧尚未消费，供后续/对等逻辑取值兜底
    #[allow(dead_code)]
    pub fn jot_dir_or_default(&self) -> &str {
        let d = self.jot_dir.trim();
        if d.is_empty() {
            "jots"
        } else {
            d
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct VaultEntry {
    pub path: String,
    pub name: String,
    pub last_opened: String,
}

// ---------------- 读写 ----------------

pub const APP_IDENTIFIER: &str = "com.easyide.app";

/// 脱离 Tauri 运行时解析与桌面端一致的配置目录（供 easyide-cli 与桌面端共享配置、缓存与实例注册表）
pub fn config_dir_standalone() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|h| PathBuf::from(h).join("AppData").join("Roaming"))
        })
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);

    let dir = base.join(APP_IDENTIFIER);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn config_dir(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| config_dir_standalone());
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn snippets_dir(app: &AppHandle) -> PathBuf {
    let dir = config_dir(app).join("snippets");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &std::path::Path, default: T) -> T {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(default),
        Err(_) => default,
    }
}

static ATOMIC_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 构造同目录唯一临时路径（PID + 原子序号，避免同进程多线程并发写同路径互相撞文件）
fn unique_tmp_path(path: &std::path::Path) -> PathBuf {
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let tmp_name = format!(".{}.easyide-tmp.{}.{}", file_name, std::process::id(), seq);
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

/// 可返回错误的多进程/多线程安全原子写入：
/// - 符号链接直接原位写入，避免破坏链接目标；
/// - 常规文件先写同目录唯一临时文件再重命名覆盖，Windows 并发读锁时短暂重试；
/// - 若重命名仍被占用（如杀毒扫描），回退直写兜底，绝不静默丢数据。
pub fn atomic_write_checked(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{}", e))?;
        }
    }
    if path
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return std::fs::write(path, bytes).map_err(|e| format!("写入失败：{}", e));
    }
    let tmp = unique_tmp_path(path);
    std::fs::write(&tmp, bytes).map_err(|e| format!("写入临时文件失败：{}", e))?;
    let mut last_err = None;
    for attempt in 0..5 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
    }
    // Windows 下目标文件偶发被杀毒/索引器短时读锁，回退直接写入避免静默丢稿
    let fallback = std::fs::write(path, bytes);
    let _ = std::fs::remove_file(&tmp);
    match fallback {
        Ok(()) => Ok(()),
        Err(e) => Err(format!(
            "写入失败：{}（原子替换失败：{}）",
            e,
            last_err.map(|x| x.to_string()).unwrap_or_default()
        )),
    }
}

/// 多进程安全原子写入（配置与缓存用，失败仅记 stderr 日志不崩溃）
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) {
    if let Err(e) = atomic_write_checked(path, bytes) {
        eprintln!("[config] 写入 {} 失败：{}", path.display(), e);
    }
}

fn write_json<T: Serialize + ?Sized>(path: &std::path::Path, value: &T) {
    static CONFIG_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = CONFIG_WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if let Ok(json) = serde_json::to_vec_pretty(value) {
        atomic_write(path, &json);
    }
}

pub fn load_settings_from_dir(dir: &std::path::Path) -> AppSettings {
    read_json(&dir.join("settings.json"), AppSettings::default())
}

pub fn load_settings_standalone() -> AppSettings {
    load_settings_from_dir(&config_dir_standalone())
}

pub fn load_settings(app: &AppHandle) -> AppSettings {
    load_settings_from_dir(&config_dir(app))
}

pub fn save_settings(app: &AppHandle, settings: &AppSettings) {
    write_json(&config_dir(app).join("settings.json"), settings);
}

pub fn load_vaults_from_dir(dir: &std::path::Path) -> Vec<VaultEntry> {
    read_json(&dir.join("vaults.json"), Vec::new())
}

pub fn load_vaults_standalone() -> Vec<VaultEntry> {
    load_vaults_from_dir(&config_dir_standalone())
}

pub fn load_vaults(app: &AppHandle) -> Vec<VaultEntry> {
    load_vaults_from_dir(&config_dir(app))
}

pub fn save_vaults(app: &AppHandle, vaults: &[VaultEntry]) {
    write_json(&config_dir(app).join("vaults.json"), vaults);
}

/// 记录 vault 打开（新增或更新 last_opened）
pub fn touch_vault(app: &AppHandle, path: &str) {
    let mut vaults = load_vaults(app);
    let name = std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let now = chrono::Local::now().to_rfc3339();
    match vaults.iter_mut().find(|v| v.path == path) {
        Some(v) => {
            v.last_opened = now;
            v.name = name;
        }
        None => vaults.push(VaultEntry {
            path: path.to_string(),
            name,
            last_opened: now,
        }),
    }
    vaults.sort_by(|a, b| b.last_opened.cmp(&a.last_opened));
    save_vaults(app, &vaults);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_keeps_svn_path_and_jot_dir() {
        // 旧配置（缺 svn_path / jot_dir）能反序列化，新字段取默认
        let old = r#"{"theme":"light","git_path":"C:/git/git.exe"}"#;
        let s: AppSettings = serde_json::from_str(old).unwrap();
        assert_eq!(s.theme, "light");
        assert_eq!(s.git_path, "C:/git/git.exe");
        assert_eq!(s.svn_path, "");
        assert_eq!(s.jot_dir, "");
        assert_eq!(s.jot_dir_or_default(), "jots");
        // 序列化 → 反序列化无损往返
        let json = serde_json::to_string(&s).unwrap();
        let s2: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s2.git_path, "C:/git/git.exe");
        assert_eq!(s2.svn_path, "");
        assert_eq!(s2.jot_dir, "");

        let s3 = AppSettings {
            svn_path: "C:/svn/svn.exe".into(),
            jot_dir: "my-jots".into(),
            ..Default::default()
        };
        assert_eq!(s3.jot_dir_or_default(), "my-jots");
        let json3 = serde_json::to_string(&s3).unwrap();
        assert!(json3.contains("svn_path"));
        let s4: AppSettings = serde_json::from_str(&json3).unwrap();
        assert_eq!(s4.svn_path, "C:/svn/svn.exe");
        assert_eq!(s4.jot_dir, "my-jots");
        // 新增 Maven/JVM/IDEA 继承字段向后兼容：旧 JSON 默认开启 auto_inherit_idea
        assert!(s.auto_inherit_idea);
        assert_eq!(s.maven_settings, "");
        assert_eq!(s.maven_repo_local, "");
        assert_eq!(s.jvm_xms, "");
        assert_eq!(s.jvm_xmx, "");
        assert!(s.automation_bridge_enabled);
    }

    #[test]
    fn atomic_write_concurrent_threads_leave_no_tmp_files() {
        let dir = std::env::temp_dir().join(format!(
            "easyide-atomic-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("state.json");
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let p = target.clone();
                std::thread::spawn(move || {
                    for j in 0..10 {
                        let body = format!(r#"{{"thread":{},"iter":{}}}"#, i, j);
                        atomic_write_checked(&p, body.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let final_text = std::fs::read_to_string(&target).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&final_text).unwrap();
        assert!(parsed.get("thread").is_some());
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".easyide-tmp."))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {:?}", leftovers);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
