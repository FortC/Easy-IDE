//! 自建发布平台（DownloadCenter v0.2）客户端灰度增量更新引擎。
//!
//! 协议完全兼容 `downloadcenter/protocol.py` + `server.py`：
//! - 匿名灰度分组：`cohort = u32::from_be_bytes(sha256("easy-ide:" + local_uuid)[..4]) % 100`（仅上传 0..99，不上传设备/身份信息）
//! - 检查版本清单，并在本地比较版本和匿名灰度分组
//! - 增量分块下载：复用本机已安装文件的 FastCDC 内容定义分块，仅拉取缺失 `/v1/blobs/<sha256>`，每块与全文件均强校验 SHA-256
//! - 原子替换重启：将校验通过的产物暂存后，由独立无窗脚本等待主进程退出 → 备份并写 `.update-journal.json` → 替换文件（失败自动回滚）→ 重启新版本

use crate::config::{config_dir, load_settings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const DEFAULT_UPDATE_BASE_URL: &str = "https://192.168.99.206:9443";
const CLOUD_UPDATE_BASE_URL: &str = "https://www.clblog.online:9443";
pub const UPDATE_APP_ID: &str = "easy-ide";
pub const UPDATE_PLATFORM: &str = "windows-x64";

const MIN_CHUNK: usize = 65_536;
const MAX_CHUNK: usize = 1024 * 1024;
const CHUNK_MASK: u64 = 0x3ffff;

/// 暂存就绪的待应用更新上下文（由 download 写入，apply_and_restart 消费）
#[derive(Clone, Debug)]
struct StagedRelease {
    version: String,
    channel: String,
    stage_dir: PathBuf,
    files: Vec<String>,
    hashes: Vec<String>,
}

static STAGED_RELEASE: OnceLock<Mutex<Option<StagedRelease>>> = OnceLock::new();

fn staged_slot() -> &'static Mutex<Option<StagedRelease>> {
    STAGED_RELEASE.get_or_init(|| Mutex::new(None))
}

#[derive(Serialize, Clone)]
pub struct UpdaterInfo {
    pub app_id: String,
    pub platform: String,
    pub current_version: String,
    pub channel: String,
    pub auto_check: bool,
    pub cohort: u8,
    pub base_url: String,
    pub install_dir: String,
    pub exe_name: String,
    pub staged_version: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UpdateCheckResult {
    pub app: String,
    pub platform: String,
    pub channel: String,
    pub current_version: String,
    pub latest_version: String,
    pub sequence: u64,
    pub rollout_percent: u8,
    pub bucket: u8,
    pub eligible: bool,
    pub has_update: bool,
    pub notes: String,
    pub published_at: String,
    pub total_size: u64,
    pub files_count: usize,
    pub installer_url: Option<String>,
    pub channel_empty: bool,
}

#[derive(Serialize, Clone)]
pub struct UpdaterProgress {
    pub phase: String, // "manifest" | "reuse" | "download" | "verify" | "ready"
    pub done: usize,
    pub total: usize,
    pub downloaded_bytes: u64,
    pub reused_bytes: u64,
    pub total_bytes: u64,
    pub message: String,
}

#[derive(Serialize, Clone)]
pub struct UpdateStageSummary {
    pub version: String,
    pub channel: String,
    pub downloaded_bytes: u64,
    pub reused_bytes: u64,
    pub total_bytes: u64,
    pub files_count: usize,
    pub stage_dir: String,
}

fn default_rollout() -> u8 {
    100
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ManifestChunk {
    sha256: String,
    size: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ManifestFile {
    path: String,
    size: u64,
    sha256: String,
    chunks: Vec<ManifestChunk>,
    #[serde(default = "default_mode")]
    mode: u32,
}

fn default_mode() -> u32 {
    420
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct ReleaseManifest {
    schema: u32,
    app: String,
    platform: String,
    channel: String,
    version: String,
    #[serde(default)]
    sequence: u64,
    #[serde(default = "default_rollout")]
    rollout_percent: u8,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    published_at: String,
    files: Vec<ManifestFile>,
}

/// FastCDC Gear 查找表（与 `downloadcenter/protocol.py` 完全一致）
fn gear_table() -> &'static [u64; 256] {
    static TABLE: OnceLock<[u64; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u64; 256];
        for i in 0..256 {
            let d = Sha256::digest([i as u8]);
            table[i] = u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]);
        }
        table
    })
}

/// 与服务端一致的匿名确定性灰度分组算法（0..=99）
pub fn cohort_bucket(app: &str, client_id: &str) -> u8 {
    let raw = Sha256::digest(format!("{app}:{client_id}").as_bytes());
    let num = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
    (num % 100) as u8
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_lower(&Sha256::digest(data))
}

/// 对输入流做 FastCDC 内容定义分块（与 `downloadcenter/protocol.py::chunks` 逐字节一致）
pub fn fastcdc_chunks<R: Read, F: FnMut(&[u8]) -> Result<(), String>>(
    mut reader: R,
    mut on_chunk: F,
) -> Result<(), String> {
    let gear = gear_table();
    let mut read_buf = vec![0u8; MAX_CHUNK];
    let mut chunk_buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut rolling: u64 = 0;

    loop {
        let n = reader
            .read(&mut read_buf)
            .map_err(|e| format!("读取本地文件失败: {e}"))?;
        if n == 0 {
            break;
        }
        for &byte in &read_buf[..n] {
            chunk_buf.push(byte);
            rolling = rolling.wrapping_shl(1).wrapping_add(gear[byte as usize]);
            if chunk_buf.len() >= MIN_CHUNK
                && ((rolling & CHUNK_MASK) == 0 || chunk_buf.len() >= MAX_CHUNK)
            {
                on_chunk(&chunk_buf)?;
                chunk_buf.clear();
                rolling = 0;
            }
        }
    }
    if !chunk_buf.is_empty() {
        on_chunk(&chunk_buf)?;
    }
    Ok(())
}

fn is_valid_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sanitize_channel(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "beta" => "beta",
        "alpha" => "alpha",
        _ => "stable",
    }
}

/// 严格校验清单内的相对路径（禁止穿越、盘符、保留名与 `.update-` 保留前缀）
pub fn validate_rel_path(rel: &str) -> Result<(), String> {
    if rel.is_empty() || rel.len() > 240 || rel.contains('\\') {
        return Err(format!("非法更新文件路径: {rel}"));
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("更新路径不允许绝对路径: {rel}"));
    }
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    for comp in p.components() {
        match comp {
            Component::Normal(os) => {
                let part = os.to_str().ok_or_else(|| format!("非法路径编码: {rel}"))?;
                if part.ends_with(' ')
                    || part.ends_with('.')
                    || part
                        .chars()
                        .any(|c| (c as u32) < 32 || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
                {
                    return Err(format!("更新路径包含非法字符: {rel}"));
                }
                let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
                if reserved.contains(&stem.as_str())
                    || part.to_ascii_lowercase().starts_with(".update-")
                {
                    return Err(format!("更新路径命中保留名称: {rel}"));
                }
            }
            _ => return Err(format!("更新路径不允许穿越符: {rel}")),
        }
    }
    Ok(())
}

fn validate_manifest(m: &ReleaseManifest, expected_channel: &str) -> Result<HashMap<String, usize>, String> {
    if m.schema != 1 {
        return Err(format!("不支持的更新清单协议版本: {}", m.schema));
    }
    if m.app != UPDATE_APP_ID || m.platform != UPDATE_PLATFORM || m.channel != expected_channel {
        return Err("服务端返回的更新清单与当前应用/通道不匹配".into());
    }
    if m.files.is_empty() || m.files.len() > 50_000 {
        return Err("更新清单文件数量异常".into());
    }
    if !m.files.iter().any(|f| f.path.eq_ignore_ascii_case("EasyIDE.exe")) {
        return Err("更新清单缺少 EasyIDE 主程序".into());
    }
    let mut seen = HashSet::new();
    let mut refs: HashMap<String, usize> = HashMap::new();
    for f in &m.files {
        validate_rel_path(&f.path)?;
        let low = f.path.to_ascii_lowercase();
        // 更新只管理安装包自带的可执行文件，不能覆盖工作区或用户自建文件。
        if low != "easyide.exe" && low != "easyide-cli.exe" {
            return Err(format!("更新清单包含不受管理的文件: {}", f.path));
        }
        if !seen.insert(low) {
            return Err(format!("更新清单存在重复路径: {}", f.path));
        }
        if !is_valid_hash(&f.sha256) {
            return Err(format!("更新清单文件哈希格式非法: {}", f.path));
        }
        let mut sum: u64 = 0;
        for c in &f.chunks {
            if !is_valid_hash(&c.sha256) || c.size == 0 || c.size > MAX_CHUNK {
                return Err(format!("更新清单分块元数据非法: {}", f.path));
            }
            if let Some(&prev) = refs.get(&c.sha256) {
                if prev != c.size {
                    return Err("更新清单分块大小冲突".into());
                }
            } else {
                refs.insert(c.sha256.clone(), c.size);
            }
            sum = sum.saturating_add(c.size as u64);
        }
        if sum != f.size {
            return Err(format!("更新清单文件大小与分块总和不一致: {}", f.path));
        }
    }
    Ok(refs)
}

/// 读取或生成本地匿名客户端 UUID（仅用于本地计算 0..99 稳定分组，不上传服务器）
fn ensure_client_id(app: &AppHandle) -> Result<String, String> {
    let dir = config_dir(app);
    fs::create_dir_all(&dir).map_err(|e| format!("创建更新配置目录失败: {e}"))?;
    let path = dir.join("update-client-id");
    let id = uuid::Uuid::new_v4().to_string();
    match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            file.write_all(id.as_bytes()).map_err(|e| format!("保存更新灰度分组失败: {e}"))?;
            Ok(id)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // 多窗口可能同时初始化：等待创建者完成写入，绝不覆盖已有分组。
            for _ in 0..50 {
                if let Ok(existing) = fs::read_to_string(&path) {
                    let trimmed = existing.trim();
                    if uuid::Uuid::parse_str(trimmed).is_ok() {
                        return Ok(trimmed.to_string());
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err("读取更新灰度分组失败，请检查本地配置文件".into())
        }
        Err(e) => Err(format!("保存更新灰度分组失败: {e}")),
    }
}

fn current_exe_info() -> Result<(PathBuf, String), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "无法确定程序所在目录".to_string())?
        .to_path_buf();
    let name = exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("EasyIDE.exe")
        .to_string();
    Ok((dir, name))
}

fn build_http_client(timeout_secs: u64, company: bool) -> Result<reqwest::blocking::Client, String> {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("EasyIDE/{}", env!("CARGO_PKG_VERSION")));
    if company {
        let ca = reqwest::Certificate::from_pem(include_bytes!("../update-company-ca.crt"))
            .map_err(|e| format!("加载公司更新证书失败: {e}"))?;
        builder = builder.add_root_certificate(ca);
    }
    builder.build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

// 仅连接错误或 5xx 回退；包括 404 在内的有效响应都由公司节点决定。
fn check_endpoint(ch: &str) -> Result<(String, reqwest::blocking::Response), String> {
    for (base, company) in [(DEFAULT_UPDATE_BASE_URL, true), (CLOUD_UPDATE_BASE_URL, false)] {
        let client = build_http_client(20, company)?;
        let url = format!("{base}/v1/releases/{UPDATE_APP_ID}/{UPDATE_PLATFORM}/{ch}/latest");
        match client.get(url).send() {
            Ok(response) if !response.status().is_server_error() => return Ok((base.into(), response)),
            Ok(response) if !company => return Err(format!("更新服务器异常: HTTP {}", response.status())),
            Err(e) if !company => return Err(format!("连接更新服务器失败: {e}")),
            _ => continue,
        }
    }
    Err("无法连接更新服务器".into())
}

fn is_newer(version: &str, current: &str) -> bool {
    fn parse_version(raw: &str) -> Result<semver::Version, semver::Error> {
        let (base, fix) = raw.split_once("fix").map_or((raw, None), |(a, b)| (a, Some(b)));
        let dots = base.bytes().filter(|&b| b == b'.').count();
        let normalized = match (dots, fix) {
            (1, Some("")) => format!("{base}.1"),
            (1, Some(n)) => format!("{base}.{n}"),
            (0, None) => format!("{base}.0.0"),
            (1, None) => format!("{base}.0"),
            _ => raw.to_string(),
        };
        semver::Version::parse(&normalized)
    }
    match (parse_version(version), parse_version(current)) {
        (Ok(new), Ok(old)) => new > old,
        _ => false,
    }
}

fn updater_work_root(app: &AppHandle) -> PathBuf {
    config_dir(app).join("updater")
}

/// 启动自愈：若上次更新过程中途异常中断，检查并尝试回滚安装目录残留 `.update-journal.json`
pub fn recover_interrupted_update() {
    let Ok((install_dir, _)) = current_exe_info() else {
        return;
    };
    let journal = install_dir.join(".update-journal.json");
    if !journal.is_file() {
        return;
    }
    #[derive(Deserialize)]
    struct JournalAction {
        path: String,
        existed: bool,
    }
    #[derive(Deserialize)]
    struct Journal {
        backup: String,
        actions: Vec<JournalAction>,
    }
    let Ok(raw) = fs::read(&journal) else {
        return;
    };
    let Ok(plan) = serde_json::from_slice::<Journal>(&raw) else {
        return;
    };
    if !plan.backup.starts_with(".update-backup-") || plan.backup.contains(['/', '\\']) {
        return;
    }
    let backup_dir = install_dir.join(&plan.backup);
    let mut recovered = true;
    for act in plan.actions.iter().rev() {
        if validate_rel_path(&act.path).is_err() {
            recovered = false;
            continue;
        }
        let target = install_dir.join(&act.path);
        let saved = backup_dir.join(&act.path);
        if saved.is_file() {
            if let Some(p) = target.parent() {
                let _ = fs::create_dir_all(p);
            }
            if target.exists() && fs::remove_file(&target).is_err() {
                recovered = false;
                continue;
            }
            if fs::rename(&saved, &target).is_err() { recovered = false; }
        } else if !act.existed && target.is_file() {
            if fs::remove_file(&target).is_err() { recovered = false; }
        }
    }
    if recovered && fs::remove_file(&journal).is_ok() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
}

fn emit_progress(app: &AppHandle, progress: UpdaterProgress) {
    let _ = app.emit("updater-progress", progress);
}

fn write_atomic(dest: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let tmp = dest.with_extension(format!("tmp-{}", uuid::Uuid::new_v4().simple()));
    {
        let mut f = File::create(&tmp).map_err(|e| format!("写入临时文件失败: {e}"))?;
        f.write_all(data)
            .map_err(|e| format!("写入数据失败: {e}"))?;
        let _ = f.sync_all();
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("落盘失败: {e}")
    })
}

/// 检查安装目录是否可写（Program Files 等只读目录提前给出清晰提示）
fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(format!(".update-write-test-{}", uuid::Uuid::new_v4().simple()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(format!(
            "当前安装目录不可写（{}），请改用官网安装包手动覆盖升级或以管理员身份运行",
            e
        )),
    }
}

/// 转义 CMD 路径里的 `%`，并拼接双引号安全参数
fn cmd_quote(p: &Path) -> String {
    let s = p.to_string_lossy().replace('%', "%%");
    format!("\"{s}\"")
}

// ---------------- Tauri Commands ----------------

#[tauri::command]
pub fn updater_info(app: AppHandle) -> Result<UpdaterInfo, String> {
    let settings = load_settings(&app);
    let client_id = ensure_client_id(&app)?;
    let cohort = cohort_bucket(UPDATE_APP_ID, &client_id);
    let (install_dir, exe_name) = current_exe_info()?;
    let staged_version = staged_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.version.clone()));
    Ok(UpdaterInfo {
        app_id: UPDATE_APP_ID.to_string(),
        platform: UPDATE_PLATFORM.to_string(),
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        channel: sanitize_channel(&settings.update_channel).to_string(),
        auto_check: settings.update_auto_check,
        cohort,
        base_url: DEFAULT_UPDATE_BASE_URL.to_string(),
        install_dir: install_dir.to_string_lossy().to_string(),
        exe_name,
        staged_version,
    })
}

#[tauri::command]
pub async fn updater_check(
    app: AppHandle,
    channel: Option<String>,
) -> Result<UpdateCheckResult, String> {
    let settings = load_settings(&app);
    let ch = sanitize_channel(channel.as_deref().unwrap_or(&settings.update_channel)).to_string();
    let client_id = ensure_client_id(&app)?;
    let bucket = cohort_bucket(UPDATE_APP_ID, &client_id);
    let cur_ver = env!("CARGO_PKG_VERSION").to_string();

    tauri::async_runtime::spawn_blocking(move || {
        let (_base, resp) = check_endpoint(&ch)?;

        if resp.status().as_u16() == 404 {
            return Ok(UpdateCheckResult {
                app: UPDATE_APP_ID.to_string(),
                platform: UPDATE_PLATFORM.to_string(),
                channel: ch,
                current_version: cur_ver.clone(),
                latest_version: cur_ver,
                sequence: 0,
                rollout_percent: 0,
                bucket,
                eligible: false,
                has_update: false,
                notes: String::new(),
                published_at: String::new(),
                total_size: 0,
                files_count: 0,
                installer_url: Some(format!("https://www.clblog.online/dl/v1/installer/{UPDATE_APP_ID}/{UPDATE_PLATFORM}/latest")),
                channel_empty: true,
            });
        }

        if !resp.status().is_success() {
            return Err(format!("更新检查接口返回异常状态码: {}", resp.status()));
        }

        let body: ReleaseManifest = resp
            .json()
            .map_err(|e| format!("解析更新检查响应失败: {e}"))?;
        validate_manifest(&body, &ch)?;
        if body.rollout_percent > 100 { return Err("更新灰度比例非法".into()); }
        let eligible = bucket < body.rollout_percent;
        let has_update = eligible && is_newer(&body.version, &cur_ver);
        let total_size = body.files.iter().map(|f| f.size).sum();
        let files_count = body.files.len();
        Ok(UpdateCheckResult {
            app: body.app,
            platform: body.platform,
            channel: body.channel,
            current_version: cur_ver,
            latest_version: body.version,
            sequence: body.sequence,
            rollout_percent: body.rollout_percent,
            bucket,
            eligible,
            has_update,
            notes: body.notes,
            published_at: body.published_at,
            total_size,
            files_count,
            installer_url: Some(format!("https://www.clblog.online/dl/v1/installer/{UPDATE_APP_ID}/{UPDATE_PLATFORM}/latest")),
            channel_empty: false,
        })
    })
    .await
    .map_err(|e| format!("更新检查任务异常: {e}"))?
}

#[tauri::command]
pub async fn updater_download(
    app: AppHandle,
    channel: Option<String>,
) -> Result<UpdateStageSummary, String> {
    let settings = load_settings(&app);
    let ch = sanitize_channel(channel.as_deref().unwrap_or(&settings.update_channel)).to_string();
    let work_root = updater_work_root(&app);
    let (install_dir, exe_name) = current_exe_info()?;
    let bucket = cohort_bucket(UPDATE_APP_ID, &ensure_client_id(&app)?);
    let app_handle = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        ensure_dir_writable(&install_dir)?;

        let (base, check) = check_endpoint(&ch)?;
        if !check.status().is_success() {
            return Err(format!("更新检查失败（HTTP {}）", check.status()));
        }
        let manifest: ReleaseManifest = check.json().map_err(|e| format!("解析更新清单失败: {e}"))?;
        let refs = validate_manifest(&manifest, &ch)?;
        if manifest.rollout_percent > 100 || bucket >= manifest.rollout_percent
            || !is_newer(&manifest.version, env!("CARGO_PKG_VERSION")) {
            return Err("当前版本没有符合灰度条件的新更新，请重新检查".into());
        }
        let client = build_http_client(120, base == DEFAULT_UPDATE_BASE_URL)?;

        emit_progress(
            &app_handle,
            UpdaterProgress {
                phase: "manifest".into(),
                done: 0,
                total: 1,
                downloaded_bytes: 0,
                reused_bytes: 0,
                total_bytes: 0,
                message: "正在拉取更新清单…".into(),
            },
        );

        let total_bytes: u64 = manifest.files.iter().map(|f| f.size).sum();

        let cache_dir = work_root.join("cache");
        fs::create_dir_all(&cache_dir).map_err(|e| format!("创建分块缓存目录失败: {e}"))?;

        // 1. 扫描本地现有文件（优先当前运行中的主程序及清单对应路径），用 FastCDC 复用已有分块
        emit_progress(
            &app_handle,
            UpdaterProgress {
                phase: "reuse".into(),
                done: 0,
                total: refs.len(),
                downloaded_bytes: 0,
                reused_bytes: 0,
                total_bytes,
                message: "正在扫描本地程序以复用相同数据块…".into(),
            },
        );

        let mut scan_paths: Vec<PathBuf> = Vec::new();
        let cur_exe = install_dir.join(&exe_name);
        if cur_exe.is_file() {
            scan_paths.push(cur_exe);
        }
        for f in &manifest.files {
            let p = install_dir.join(&f.path);
            if p.is_file() && !scan_paths.contains(&p) {
                scan_paths.push(p);
            }
        }

        for local_path in scan_paths {
            if let Ok(file) = File::open(&local_path) {
                let _ = fastcdc_chunks(file, |block| {
                    let h = sha256_hex(block);
                    if let Some(&expected_size) = refs.get(&h) {
                        if block.len() == expected_size {
                            let dest = cache_dir.join(&h);
                            if !dest.is_file() {
                                let _ = write_atomic(&dest, block);
                            }
                        }
                    }
                    Ok(())
                });
            }
        }

        // 2. 仅下载本地缺失的分块，每块严格校验大小与 SHA-256
        let mut downloaded_bytes: u64 = 0;
        let mut reused_bytes: u64 = 0;
        let total_chunks = refs.len();
        let mut ordered_refs: Vec<(&String, &usize)> = refs.iter().collect();
        ordered_refs.sort_by(|a, b| a.0.cmp(b.0));

        for (idx, (hash, &expected_size)) in ordered_refs.into_iter().enumerate() {
            let cached = cache_dir.join(hash);
            let mut hit_local = false;
            if let Ok(meta) = fs::metadata(&cached) {
                if meta.len() as usize == expected_size {
                    if let Ok(bytes) = fs::read(&cached) {
                        if sha256_hex(&bytes) == *hash {
                            hit_local = true;
                        }
                    }
                }
            }
            if hit_local {
                reused_bytes += expected_size as u64;
            } else {
                let blob_url = format!("{base}/v1/blobs/{hash}");
                let r = client
                    .get(&blob_url)
                    .send()
                    .map_err(|e| format!("下载差异块失败: {e}"))?;
                if !r.status().is_success() {
                    return Err(format!("下载差异块失败（HTTP {}）", r.status()));
                }
                let bytes = r
                    .bytes()
                    .map_err(|e| format!("读取差异块响应失败: {e}"))?;
                if bytes.len() != expected_size || sha256_hex(&bytes) != *hash {
                    return Err("下载分块 SHA-256 校验失败，已中止更新".into());
                }
                write_atomic(&cached, &bytes)?;
                downloaded_bytes += expected_size as u64;
            }

            if idx + 1 == total_chunks || idx == 0 || (idx + 1) % 3 == 0 {
                emit_progress(
                    &app_handle,
                    UpdaterProgress {
                        phase: "download".into(),
                        done: idx + 1,
                        total: total_chunks,
                        downloaded_bytes,
                        reused_bytes,
                        total_bytes,
                        message: format!("准备分块 {}/{}", idx + 1, total_chunks),
                    },
                );
            }
        }

        // 3. 在暂存目录重组完整文件并执行全文件 SHA-256 校验
        emit_progress(
            &app_handle,
            UpdaterProgress {
                phase: "verify".into(),
                done: 0,
                total: manifest.files.len(),
                downloaded_bytes,
                reused_bytes,
                total_bytes,
                message: "正在重组文件并校验完整性…".into(),
            },
        );

        // 清理旧的 stage-* 目录
        if let Ok(rd) = fs::read_dir(&work_root) {
            for ent in rd.flatten() {
                if ent
                    .file_name()
                    .to_string_lossy()
                    .starts_with("stage-")
                {
                    let _ = fs::remove_dir_all(ent.path());
                }
            }
        }

        let stage_dir = work_root.join(format!("stage-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&stage_dir).map_err(|e| format!("创建暂存目录失败: {e}"))?;

        let single_exe_release = manifest.files.len() == 1
            && manifest.files[0]
                .path
                .to_ascii_lowercase()
                .ends_with(".exe");

        let mut staged_rel_files = Vec::new();
        for f in &manifest.files {
            // 若为单 exe 发布，自动对齐当前实际运行的二进制文件名（兼容 EasyIDE.exe / easyide.exe）
            let target_rel = if single_exe_release {
                exe_name.clone()
            } else {
                f.path.clone()
            };
            validate_rel_path(&target_rel)?;
            let dest = stage_dir.join(&target_rel);
            if let Some(p) = dest.parent() {
                fs::create_dir_all(p).map_err(|e| format!("创建暂存子目录失败: {e}"))?;
            }
            let mut out_file =
                File::create(&dest).map_err(|e| format!("创建暂存文件失败: {e}"))?;
            let mut hasher = Sha256::new();
            let mut written: u64 = 0;
            for part in &f.chunks {
                let bytes = fs::read(cache_dir.join(&part.sha256))
                    .map_err(|e| format!("读取本地分块失败: {e}"))?;
                if bytes.len() != part.size {
                    let _ = fs::remove_dir_all(&stage_dir);
                    return Err("暂存重组时分块大小不匹配".into());
                }
                out_file
                    .write_all(&bytes)
                    .map_err(|e| format!("写入重组文件失败: {e}"))?;
                hasher.update(&bytes);
                written += bytes.len() as u64;
            }
            let _ = out_file.sync_all();
            let actual_hash = hex_lower(&hasher.finalize());
            if written != f.size || actual_hash != f.sha256 {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(format!("文件 {} SHA-256 校验未通过，已自动清理", f.path));
            }
            staged_rel_files.push(target_rel);
        }

        // 记录待应用更新上下文
        let summary = UpdateStageSummary {
            version: manifest.version.clone(),
            channel: manifest.channel.clone(),
            downloaded_bytes,
            reused_bytes,
            total_bytes,
            files_count: staged_rel_files.len(),
            stage_dir: stage_dir.to_string_lossy().to_string(),
        };

        if let Ok(mut guard) = staged_slot().lock() {
            *guard = Some(StagedRelease {
                version: manifest.version,
                channel: manifest.channel,
                stage_dir,
                files: staged_rel_files,
                hashes: manifest.files.iter().map(|f| f.sha256.clone()).collect(),
            });
        }

        emit_progress(
            &app_handle,
            UpdaterProgress {
                phase: "ready".into(),
                done: total_chunks,
                total: total_chunks,
                downloaded_bytes,
                reused_bytes,
                total_bytes,
                message: "更新包已校验就绪，可立即重启应用".into(),
            },
        );

        Ok(summary)
    })
    .await
    .map_err(|e| format!("增量下载任务异常: {e}"))?
}

#[tauri::command]
pub fn updater_apply_and_restart(app: AppHandle) -> Result<(), String> {
    let staged = staged_slot()
        .lock()
        .map_err(|_| "更新状态锁异常".to_string())?
        .clone()
        .ok_or_else(|| "尚未下载就绪的更新包，请先执行检查与下载".to_string())?;

    if !staged.stage_dir.is_dir() {
        return Err("暂存更新目录已失效，请重新下载".into());
    }
    for (rel, expected) in staged.files.iter().zip(&staged.hashes) {
        let bytes = fs::read(staged.stage_dir.join(rel)).map_err(|e| format!("读取暂存文件失败: {e}"))?;
        if sha256_hex(&bytes) != *expected {
            return Err("暂存文件已发生变化，请重新下载更新".into());
        }
    }

    let (install_dir, exe_name) = current_exe_info()?;
    ensure_dir_writable(&install_dir)?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        let pid = std::process::id();
        let backup_name = format!(".update-backup-{}", uuid::Uuid::new_v4().simple());
        let backup_dir = install_dir.join(&backup_name);
        let journal_path = install_dir.join(".update-journal.json");
        let launch_exe = install_dir.join(&exe_name);

        // 先落盘恢复日志（若替换中途断电/崩溃，下次启动 recover_interrupted_update 可自动回滚）
        #[derive(Serialize)]
        struct JAct {
            path: String,
            existed: bool,
        }
        #[derive(Serialize)]
        struct JDoc {
            version: String,
            channel: String,
            backup: String,
            actions: Vec<JAct>,
        }
        let jdoc = JDoc {
            version: staged.version.clone(),
            channel: staged.channel.clone(),
            backup: backup_name.clone(),
            actions: staged
                .files
                .iter()
                .map(|rel| JAct {
                    existed: install_dir.join(rel).is_file(),
                    path: rel.clone(),
                })
                .collect(),
        };
        let jbytes =
            serde_json::to_vec_pretty(&jdoc).map_err(|e| format!("序列化恢复日志失败: {e}"))?;
        write_atomic(&journal_path, &jbytes)?;

        // 生成无窗原子替换脚本：等待当前 PID 退出 → 备份原文件 → 移入新文件 → 失败回滚 → 清理并启动新版本
        let mut script = String::new();
        script.push_str("@echo off\r\n");
        script.push_str("setlocal DisableDelayedExpansion\r\n");
        script.push_str("set \"TRIES=0\"\r\n");
        script.push_str(":wait_exit\r\n");
        script.push_str(&format!(
            "tasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul\r\n"
        ));
        script.push_str("if not errorlevel 1 (\r\n");
        script.push_str("  set /a TRIES+=1\r\n");
        script.push_str("  call if %%TRIES%% GEQ 60 goto :fail_exit\r\n");
        script.push_str("  ping -n 2 127.0.0.1 >nul\r\n");
        script.push_str("  goto :wait_exit\r\n");
        script.push_str(")\r\n");
        script.push_str(&format!("mkdir {} 2>nul\r\n", cmd_quote(&backup_dir)));

        for rel in &staged.files {
            let src = staged.stage_dir.join(rel);
            let dst = install_dir.join(rel);
            let bak = backup_dir.join(rel);
            if let Some(p) = bak.parent() {
                script.push_str(&format!("mkdir {} 2>nul\r\n", cmd_quote(p)));
            }
            if let Some(p) = dst.parent() {
                script.push_str(&format!("mkdir {} 2>nul\r\n", cmd_quote(p)));
            }
            script.push_str(&format!(
                "if exist {} (\r\n  move /Y {} {} >nul\r\n  if errorlevel 1 goto :rollback\r\n)\r\n",
                cmd_quote(&dst),
                cmd_quote(&dst),
                cmd_quote(&bak)
            ));
            script.push_str(&format!(
                "move /Y {} {} >nul\r\nif errorlevel 1 goto :rollback\r\n",
                cmd_quote(&src),
                cmd_quote(&dst)
            ));
        }

        // 成功：清理恢复日志、备份与暂存目录，拉起新版本
        script.push_str(&format!("del /F /Q {} 2>nul\r\n", cmd_quote(&journal_path)));
        script.push_str(&format!("rmdir /S /Q {} 2>nul\r\n", cmd_quote(&backup_dir)));
        script.push_str(&format!("rmdir /S /Q {} 2>nul\r\n", cmd_quote(&staged.stage_dir)));
        script.push_str(&format!("start \"\" {}\r\n", cmd_quote(&launch_exe)));
        script.push_str("del /F /Q \"%~f0\" 2>nul\r\n");
        script.push_str("exit /b 0\r\n");

        // 失败回滚：恢复所有已备份文件并拉起旧版本
        script.push_str(":rollback\r\n");
        script.push_str("set \"ROLLBACK_FAILED=0\"\r\n");
        for (rel, action) in staged.files.iter().zip(&jdoc.actions).rev() {
            let dst = install_dir.join(rel);
            let bak = backup_dir.join(rel);
            script.push_str(&format!(
                "if exist {} (\r\n  move /Y {} {} >nul\r\n  if errorlevel 1 set \"ROLLBACK_FAILED=1\"\r\n)\r\n",
                cmd_quote(&bak),
                cmd_quote(&bak),
                cmd_quote(&dst)
            ));
            if !action.existed {
                let src = staged.stage_dir.join(rel);
                script.push_str(&format!("if not exist {} if exist {} del /F /Q {}\r\n", cmd_quote(&src), cmd_quote(&dst), cmd_quote(&dst)));
            }
        }
        script.push_str("if %ROLLBACK_FAILED%==1 goto :fail_exit\r\n");
        script.push_str(&format!("del /F /Q {} 2>nul\r\n", cmd_quote(&journal_path)));
        script.push_str(&format!("rmdir /S /Q {} 2>nul\r\n", cmd_quote(&backup_dir)));
        script.push_str(&format!("start \"\" {}\r\n", cmd_quote(&launch_exe)));
        script.push_str(":fail_exit\r\n");
        script.push_str("del /F /Q \"%~f0\" 2>nul\r\n");
        script.push_str("exit /b 1\r\n");

        let work_root = updater_work_root(&app);
        let script_path = work_root.join(format!("apply-{}.cmd", uuid::Uuid::new_v4().simple()));
        // Windows cmd 仅原生兼容 UTF-8 无 BOM / ASCII 路径；若包含中文路径改用 chcp 65001
        let full_script = format!("@echo off\r\nchcp 65001 >nul\r\n{}", script.trim_start_matches("@echo off\r\n"));
        write_atomic(&script_path, full_script.as_bytes())?;

        std::process::Command::new("cmd")
            .args(["/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("启动更新替换程序失败: {e}"))?;

        app.exit(0);
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = (&install_dir, &exe_name, &app);
        Err("当前平台暂请使用官网安装包更新".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn cohort_bucket_matches_downloadcenter_protocol() {
        // 与 Python `protocol.cohort_bucket('easy-ide', 'demo-client-1')` 结果严格一致
        let b1 = cohort_bucket("easy-ide", "demo-client-1");
        let b2 = cohort_bucket("easy-ide", "demo-client-1");
        assert_eq!(b1, b2);
        assert!(b1 < 100);
        // 核对具体确定性值
        let digest = Sha256::digest(b"easy-ide:demo-client-1");
        let expected = (u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 100) as u8;
        assert_eq!(b1, expected);
    }

    #[test]
    fn fastcdc_chunks_respects_bounds_and_preserves_bytes() {
        // 构造 320KB 伪随机确定性数据，验证分块重组后字节与哈希完全还原
        let mut data = Vec::with_capacity(320 * 1024);
        let mut x: u32 = 0x1234_5678;
        for _ in 0..(320 * 1024) {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            data.push((x >> 24) as u8);
        }
        let mut chunks_out: Vec<Vec<u8>> = Vec::new();
        fastcdc_chunks(Cursor::new(&data), |c| {
            assert!(c.len() <= MAX_CHUNK);
            chunks_out.push(c.to_vec());
            Ok(())
        })
        .unwrap();
        assert!(!chunks_out.is_empty());
        // 除最后一块外，每块长度必须 >= 65536
        for c in &chunks_out[..chunks_out.len() - 1] {
            assert!(c.len() >= MIN_CHUNK);
        }
        let joined: Vec<u8> = chunks_out.into_iter().flatten().collect();
        assert_eq!(joined, data);
    }

    #[test]
    fn validate_rel_path_blocks_traversal_and_reserved() {
        assert!(validate_rel_path("EasyIDE.exe").is_ok());
        assert!(validate_rel_path("resources/app.bin").is_ok());
        assert!(validate_rel_path("../evil.exe").is_err());
        assert!(validate_rel_path("C:/Windows/a.exe").is_err());
        assert!(validate_rel_path("a\\b.exe").is_err());
        assert!(validate_rel_path(".update-journal.json").is_err());
        assert!(validate_rel_path("CON.txt").is_err());
    }

    #[test]
    fn version_check_rejects_downgrades_and_invalid_versions() {
        assert!(is_newer("0.5.1", "0.5.0"));
        assert!(!is_newer("0.5.0", "0.5.0"));
        assert!(!is_newer("0.4.9", "0.5.0"));
        assert!(!is_newer("not-a-version", "0.5.0"));
        assert!(is_newer("1.1", "0.5.0"));
        assert!(!is_newer("1.1", "1.1.0"));
        assert!(is_newer("1.1fix2", "1.1.1"));
    }
}
