//! 工具链配置：JDK / Maven / Node / Git 的自动探测、版本解析与命令执行环境注入。
//! 路径可由用户在 设置 → 工具链 手动指定；为空时按 环境变量 → where → 常见安装目录 探测。

use crate::config::AppSettings;
use std::path::{Path, PathBuf};

#[derive(serde::Serialize, Clone, Debug)]
pub struct ToolInfo {
    pub kind: String,
    pub found: bool,
    /// 可执行文件或主目录的绝对路径
    pub path: String,
    /// 解析出的版本号（探测失败为空）
    pub version: String,
    pub error: String,
}

/// 本机已安装的 JDK 条目（供运行/调试配置下拉选择，仿 IDEA JRE 列表）
#[derive(serde::Serialize, Clone, Debug)]
pub struct JdkItem {
    pub name: String,
    pub home: String,
    pub java_exe: String,
    pub version: String,
}

/// JRebel Agent 探测结果（自动发现 IDEA 已安装的 JRebel 插件或用户指定路径）
#[derive(serde::Serialize, Clone, Debug)]
pub struct JRebelInfo {
    pub found: bool,
    /// jrebel64.dll / libjrebel64.so / jrebel.jar 绝对路径
    pub agent_path: String,
    /// "native" (-agentpath) | "jar" (-javaagent) | ""
    pub kind: String,
    /// 来源说明（如 "IntelliJIdea2024.3 插件" / "用户配置" / "REBEL_HOME"）
    pub source: String,
    pub error: String,
}

/// Windows `CREATE_NO_WINDOW` = 0x08000000
///
/// 用途：让子进程**不弹控制台窗口**。开发模式下 EasyIDE 自身是 console 子系统，
/// 所有 `std::process::Command` 都会继承并弹出黑窗（cmd/powershell/taskkill/where…），
/// 必须显式加此标志。release 模式下 `main.rs` 的 `windows_subsystem` 只隐藏自身窗口，
/// 隐藏不了子进程，所以两种模式都要加。
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 统一包装：非 Windows 直接返回原命令；Windows 附加 CREATE_NO_WINDOW。
///
/// 所有 spawn 子进程的地方都应经过它，避免漏网（问题 5 的根治点）。
pub fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
    cmd
}

/// 构造「已隐藏窗口」的新命令（等价于 `hidden(Command::new(..))`，少写一次可变借用）
pub fn hidden_new(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    hidden(&mut cmd);
    cmd
}

/// 解码单段非 UTF-8 字节：Windows 下按系统 ANSI 代码页（`CP_ACP`，中文系统为 CP936 GBK）解码，
/// 非 Windows 平台退回 `from_utf8_lossy`。
fn decode_ansi_bytes(bytes: &[u8]) -> String {
    #[cfg(windows)]
    {
        const CP_ACP: u32 = 0;
        extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                flags: u32,
                src: *const u8,
                src_len: i32,
                dst: *mut u16,
                dst_len: i32,
            ) -> i32;
        }
        if let Ok(src_len) = i32::try_from(bytes.len()) {
            unsafe {
                let needed = MultiByteToWideChar(
                    CP_ACP,
                    0,
                    bytes.as_ptr(),
                    src_len,
                    std::ptr::null_mut(),
                    0,
                );
                if needed > 0 {
                    let mut wide = vec![0u16; needed as usize];
                    let written = MultiByteToWideChar(
                        CP_ACP,
                        0,
                        bytes.as_ptr(),
                        src_len,
                        wide.as_mut_ptr(),
                        needed,
                    );
                    if written > 0 {
                        wide.truncate(written as usize);
                        return String::from_utf16_lossy(&wide);
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// 解码子进程输出字节：
/// 1) 整段是合法 UTF-8 时零拷贝直出；
/// 2) 否则按行逐段尝试 UTF-8，仅对非 UTF-8 行回退系统 ANSI 代码页（`CP_ACP`）。
/// 典型受益场景：Windows 中文环境下 `svn diff` 混合 GBK 头部行（`(修订版 N)`）与 UTF-8 源码正文行时，
/// 整段回退 GBK 会把 UTF-8 中文源码全变成乱码；按行判定则两类行都能正确还原。
pub fn decode_console_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let mut out = String::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if let Ok(s) = std::str::from_utf8(line) {
            out.push_str(s);
        } else {
            out.push_str(&decode_ansi_bytes(line));
        }
    }
    out
}

/// `where <name>` 找第一个可执行文件
fn where_is(name: &str) -> Option<String> {
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", &format!("where {}", name)]);
    let out = hidden(&mut cmd).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let line = decode_console_bytes(&out.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

// ---------------- 可执行格式识别（防 os error 193） ----------------
//
// Windows CreateProcess 只能直接启动 PE 文件：把无扩展名的 Unix 脚本
// （项目里的 mvnw、安装目录的 bin/mvn）或 .txt 之类文件直接 spawn 会报
// 「%1 不是有效的 Win32 应用程序。(os error 193)」。因此所有工具可执行
// 路径必须先过这里的格式分类：只接受 .exe / .cmd / .bat，批处理经 cmd /C。

/// Windows 可执行文件格式（按扩展名判定，纯函数，大小写不敏感）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecFormat {
    /// .exe：可直接 CreateProcess
    Exe,
    /// .cmd / .bat：必须经 cmd /C 启动
    Batch,
    /// 裸命令名（无目录无扩展名，如 "git"）：交给系统 PATH/PATHEXT 搜索
    BareName,
    /// 带目录的无扩展名文件 / .sh 等 Unix 脚本：Windows 不能直接执行
    UnixScript,
    /// 其它扩展名（.txt 等）：不是可执行文件
    Unknown,
}

/// 按扩展名判定可执行格式；windows = false 时不拦截（非 Windows 平台脚本可直接 exec）
pub fn exec_format(path: &str, windows: bool) -> ExecFormat {
    if !windows {
        return ExecFormat::Exe;
    }
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("exe") => ExecFormat::Exe,
        Some("cmd") | Some("bat") => ExecFormat::Batch,
        Some("sh") | Some("bash") => ExecFormat::UnixScript,
        Some(_) => ExecFormat::Unknown,
        None => {
            if p.components().count() == 1 {
                ExecFormat::BareName
            } else {
                // 带目录的无扩展名文件（mvnw / bin/mvn 等 Unix 脚本）：绝不直接 spawn
                ExecFormat::UnixScript
            }
        }
    }
}

/// 子进程启动方式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    /// 直接 CreateProcess（.exe / 裸命令名）
    Direct,
    /// 经 cmd /C 启动（.cmd / .bat 批处理）
    ViaCmd,
}

/// 启动方式判定；Windows 拒绝 Unix 脚本/未知格式（Err 带回被拒格式，调用方自定义文案）
pub fn launch_mode(path: &str, windows: bool) -> Result<LaunchMode, ExecFormat> {
    match exec_format(path, windows) {
        ExecFormat::Exe | ExecFormat::BareName => Ok(LaunchMode::Direct),
        ExecFormat::Batch => Ok(LaunchMode::ViaCmd),
        fmt => Err(fmt),
    }
}

/// 拒绝/格式描述（错误文案拼接用）
pub fn describe_format(fmt: ExecFormat) -> &'static str {
    match fmt {
        ExecFormat::Exe => "是 .exe 可执行文件",
        ExecFormat::Batch => "是批处理（需经 cmd /C 启动）",
        ExecFormat::BareName => "是裸命令名",
        ExecFormat::UnixScript => "是 Unix 脚本（Windows 不能直接执行）",
        ExecFormat::Unknown => "不是可执行文件",
    }
}

/// 构造子进程命令：.cmd/.bat → cmd /C；.exe/裸名 → 直接 spawn；
/// 其余格式（.sh / 无扩展名 / .txt 等）拒绝启动，Err 带回被拒格式。
/// 结果已带 CREATE_NO_WINDOW（不弹黑窗）。
pub fn command_for(exe: &str) -> Result<std::process::Command, ExecFormat> {
    match launch_mode(exe, cfg!(target_os = "windows"))? {
        LaunchMode::ViaCmd => {
            let mut cmd = hidden_new("cmd");
            // 首词 call 避免 cmd /C 在路径含空格/括号或后接带引号参数时误剥首尾引号
            cmd.arg("/C").arg("call").arg(exe);
            Ok(cmd)
        }
        LaunchMode::Direct => Ok(hidden_new(exe)),
    }
}

/// Windows 候选过滤与同目录升级（防 os error 193）：
/// - .exe / .cmd / .bat → 保留；
/// - Unix 脚本（无扩展名 / .sh）→ 尝试同目录同名升级（bin/mvn → bin/mvn.cmd、mvnw → mvnw.cmd，
///   优先 .cmd 再 .bat 再 .exe），无 Windows 版则跳过；
/// - 其它扩展名（.txt 等）→ 跳过。
///
/// 非 Windows 平台原样返回。
pub fn normalize_windows_candidates(cands: Vec<PathBuf>) -> Vec<PathBuf> {
    if !cfg!(target_os = "windows") {
        return cands;
    }
    let mut out = Vec::new();
    for p in cands {
        match exec_format(&p.to_string_lossy(), true) {
            ExecFormat::Exe | ExecFormat::Batch | ExecFormat::BareName => out.push(p),
            ExecFormat::UnixScript => {
                if let Some(up) = upgrade_sibling(&p) {
                    out.push(up);
                }
            }
            ExecFormat::Unknown => {}
        }
    }
    out
}

/// Unix 脚本 → 同目录 Windows 可执行升级：优先 .cmd，再 .bat，再 .exe
fn upgrade_sibling(p: &Path) -> Option<PathBuf> {
    let stem = p.file_stem()?.to_string_lossy().to_string();
    for ext in ["cmd", "bat", "exe"] {
        let cand = p.with_file_name(format!("{}.{}", stem, ext));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// 取第一个格式合法的候选（内部走 normalize_windows_candidates）
fn first_valid(cands: Vec<PathBuf>) -> Option<PathBuf> {
    normalize_windows_candidates(cands).into_iter().next()
}

/// 版本探测：启动 `<exe> <args>` 返回合并输出（stdout+stderr）；启动失败返回 None
fn probe_output(exe: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = command_for(&exe.to_string_lossy()).ok()?;
    let out = cmd.args(args).output().ok()?;
    Some(format!(
        "{}{}",
        decode_console_bytes(&out.stdout),
        decode_console_bytes(&out.stderr)
    ))
}

/// 列出目录下匹配前缀的子目录（如 C:\Program Files\Java\jdk-*）
fn glob_dirs(parent: &str, prefixes: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(parent) else { return out };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if !p.is_dir() {
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if prefixes.iter().any(|pre| name.starts_with(pre)) {
            out.push(p);
        }
    }
    out
}

/// IntelliJ IDEA 全局 `jdk.table.xml` 中登记的一条 JDK 记录
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdeaJdkEntry {
    pub name: String,
    pub version: String,
    pub home_path: String,
}

/// 扫描本机 JetBrains 配置目录（按版本倒序，新版本优先）
fn jetbrains_config_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            let jb = PathBuf::from(&base).join("JetBrains");
            if let Ok(rd) = std::fs::read_dir(&jb) {
                let mut entries: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                entries.sort_by(|a, b| b.cmp(a));
                dirs.extend(entries);
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let prof = PathBuf::from(&profile);
        if let Ok(rd) = std::fs::read_dir(&prof) {
            let mut old_ideas: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir()
                        && p.file_name()
                            .map(|n| n.to_string_lossy().starts_with(".IntelliJIdea"))
                            .unwrap_or(false)
                })
                .collect();
            old_ideas.sort_by(|a, b| b.cmp(a));
            for d in old_ideas {
                dirs.push(d.join("config"));
            }
        }
    }
    dirs
}

/// 解析 IntelliJ IDEA `options/jdk.table.xml` 中的 JavaSDK 列表
pub fn parse_idea_jdk_table_xml(xml: &str) -> Vec<IdeaJdkEntry> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for jdk in doc.descendants().filter(|n| n.has_tag_name("jdk")) {
        let mut name = String::new();
        let mut sdk_type = String::new();
        let mut version = String::new();
        let mut home_path = String::new();
        for ch in jdk.children().filter(|c| c.is_element()) {
            let val = ch.attribute("value").unwrap_or("").trim();
            match ch.tag_name().name() {
                "name" => name = val.to_string(),
                "type" => sdk_type = val.to_string(),
                "version" => version = val.to_string(),
                "homePath" => {
                    if let Some(clean) = crate::maven::sanitize_idea_path(val, None) {
                        home_path = clean;
                    }
                }
                _ => {}
            }
        }
        if (sdk_type.is_empty() || sdk_type == "JavaSDK")
            && !name.is_empty()
            && !home_path.is_empty()
        {
            out.push(IdeaJdkEntry {
                name,
                version,
                home_path,
            });
        }
    }
    out
}

/// 读取本机 IntelliJ IDEA 登记的全部 JavaSDK（新版 IDEA 优先，按名去重）
pub fn list_idea_jdks() -> Vec<IdeaJdkEntry> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();
    for dir in jetbrains_config_dirs() {
        let table = dir.join("options").join("jdk.table.xml");
        let Ok(xml) = std::fs::read_to_string(&table) else {
            continue;
        };
        for item in parse_idea_jdk_table_xml(&xml) {
            let key = item.name.to_ascii_lowercase();
            if seen.insert(key) {
                out.push(item);
            }
        }
    }
    out
}

/// 解析项目 `.idea/misc.xml` 中的 `<component name="ProjectRootManager" project-jdk-name="..." />`
pub fn parse_idea_project_jdk_name(misc_xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(misc_xml).ok()?;
    for comp in doc.descendants().filter(|n| {
        n.has_tag_name("component") && n.attribute("name") == Some("ProjectRootManager")
    }) {
        if let Some(t) = comp.attribute("project-jdk-type") {
            if !t.is_empty() && t != "JavaSDK" {
                continue;
            }
        }
        if let Some(name) = comp.attribute("project-jdk-name") {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn jdk_home_has_java(home: &str) -> bool {
    let exe = if cfg!(target_os = "windows") {
        Path::new(home).join("bin").join("java.exe")
    } else {
        Path::new(home).join("bin").join("java")
    };
    exe.is_file()
}

/// 根据 IDEA 的 `project-jdk-name`（如 `"1.8"` / `"temurin-1.8"` / `"17"`）解析本机真实 JDK 主目录：
/// ① 精确匹配 `jdk.table.xml` → ② 忽略大小写匹配 → ③ 按版本号前缀回退匹配本机已安装 JDK。
pub fn resolve_idea_jdk_home(jdk_name: &str) -> Option<String> {
    let target = jdk_name.trim();
    if target.is_empty() {
        return None;
    }
    let table = list_idea_jdks();
    if let Some(hit) = table
        .iter()
        .find(|e| e.name == target && jdk_home_has_java(&e.home_path))
    {
        return Some(hit.home_path.clone());
    }
    if let Some(hit) = table
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(target) && jdk_home_has_java(&e.home_path))
    {
        return Some(hit.home_path.clone());
    }
    // 版本号前缀兜底（例如 "1.8" / "temurin-1.8" / "corretto-17" 命中本机同主版本 JDK）
    let ver_hint: String = target
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .find(|seg| !seg.is_empty())
        .unwrap_or("")
        .to_string();
    if !ver_hint.is_empty() {
        let major_prefix = if ver_hint == "8" {
            "1.8".to_string()
        } else {
            ver_hint
        };
        for item in list_jdks("") {
            if item.version.starts_with(&major_prefix) && jdk_home_has_java(&item.home) {
                return Some(item.home);
            }
        }
    }
    None
}

/// 规范化 JVM 堆内存开关（支持 `"512m"` / `"-Xms512m"` / `"2048"` → `"-Xms512m"` 等；非法字符丢弃）
pub fn normalize_mem_flag(prefix: &str, raw: &str) -> Option<String> {
    let mut t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(rest) = t.strip_prefix(prefix) {
        t = rest.trim();
    } else if t.len() > prefix.len() && t[..prefix.len()].eq_ignore_ascii_case(prefix) {
        t = t[prefix.len()..].trim();
    }
    if t.is_empty() || t.len() > 16 {
        return None;
    }
    let bytes = t.as_bytes();
    let last = *bytes.last()?;
    let (digits, unit) = if matches!(last, b'k' | b'K' | b'm' | b'M' | b'g' | b'G') {
        (&t[..t.len() - 1], Some((last as char).to_ascii_lowercase()))
    } else {
        (t, Some('m'))
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}{}{}", prefix, digits, unit.unwrap_or('m')))
}

/// 清洗单段 JVM 参数字符串（拒绝 cmd/sh 命令注入分隔符与控制字符）
pub fn sanitize_vm_options(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.chars().any(|c| {
        c.is_control() || matches!(c, '&' | '|' | ';' | '<' | '>' | '^' | '`' | '$')
    }) {
        return String::new();
    }
    trimmed.to_string()
}

/// 合并两段 JVM 参数（`override_opts` 优先：若其已含 `-Xms`/`-Xmx`，自动剔除 `base` 中对应旧值，防重复）
pub fn merge_jvm_opts(base: &str, override_opts: &str) -> String {
    let b = sanitize_vm_options(base);
    let o = sanitize_vm_options(override_opts);
    if b.is_empty() {
        return o;
    }
    if o.is_empty() {
        return b;
    }
    let o_has_xms = o.split_whitespace().any(|t| t.starts_with("-Xms"));
    let o_has_xmx = o.split_whitespace().any(|t| t.starts_with("-Xmx"));
    let mut kept: Vec<&str> = b
        .split_whitespace()
        .filter(|t| !(o_has_xms && t.starts_with("-Xms")) && !(o_has_xmx && t.starts_with("-Xmx")))
        .collect();
    kept.push(&o);
    kept.join(" ")
}

/// 组装全局默认 JVM 参数（`jvm_xms` / `jvm_xmx` / `jvm_options`）并与更高优先级 `override_opts` 合并
pub fn build_jvm_opts(settings: &AppSettings, override_opts: &str) -> String {
    let extra = sanitize_vm_options(override_opts);
    let global_extra = sanitize_vm_options(&settings.jvm_options);
    let has_xms = extra.split_whitespace().any(|t| t.starts_with("-Xms"))
        || global_extra.split_whitespace().any(|t| t.starts_with("-Xms"));
    let has_xmx = extra.split_whitespace().any(|t| t.starts_with("-Xmx"))
        || global_extra.split_whitespace().any(|t| t.starts_with("-Xmx"));

    let mut base_parts: Vec<String> = Vec::new();
    if !has_xms {
        if let Some(f) = normalize_mem_flag("-Xms", &settings.jvm_xms) {
            base_parts.push(f);
        }
    }
    if !has_xmx {
        if let Some(f) = normalize_mem_flag("-Xmx", &settings.jvm_xmx) {
            base_parts.push(f);
        }
    }
    if !global_extra.is_empty() {
        base_parts.push(global_extra);
    }
    let base = base_parts.join(" ");
    merge_jvm_opts(&base, &extra)
}

fn jdk_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // JAVA_HOME（可能指向 JDK 根，也可能直接是 bin）
    if let Ok(home) = std::env::var("JAVA_HOME") {
        let h = PathBuf::from(&home);
        if h.join("bin").join("java.exe").exists() {
            out.push(h.join("bin").join("java.exe"));
        }
    }
    if let Some(p) = where_is("java") {
        out.push(PathBuf::from(p));
    }
    // IntelliJ IDEA 全局 jdk.table.xml 中登记的 JDK（覆盖任意自定义安装目录，如 D:\Apps\...\jdk）
    for item in list_idea_jdks() {
        let exe = PathBuf::from(&item.home_path).join("bin").join("java.exe");
        if exe.is_file() {
            out.push(exe);
        }
    }
    // IntelliJ IDEA 下载的 JDK 均放在 %USERPROFILE%\.jdks（如 temurin-1.8 / corretto-17）
    if let Ok(profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let dot_jdks = PathBuf::from(&profile).join(".jdks");
        if let Ok(rd) = std::fs::read_dir(&dot_jdks) {
            for e in rd.flatten() {
                let exe = e.path().join("bin").join("java.exe");
                if exe.exists() {
                    out.push(exe);
                }
            }
        }
    }
    for base in [
        r"C:\Program Files\Java",
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Microsoft",
        r"C:\Program Files\Zulu",
        r"C:\Program Files\Amazon Corretto",
        r"C:\Program Files\BellSoft",
        r"C:\Program Files\Semeru",
        r"C:\Program Files\Android\Android Studio\jbr",
        r"C:\Program Files\JetBrains",
        r"D:\Java",
        r"D:\jdk",
    ] {
        for d in glob_dirs(base, &["jdk", "jre", "jbr", "temurin", "zulu", "corretto", "openjdk", "semeru"]) {
            let exe = d.join("bin").join("java.exe");
            if exe.exists() {
                out.push(exe);
            } else if d.file_name().map(|n| n == "bin").unwrap_or(false) {
                let p = d.join("java.exe");
                if p.exists() {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// 枚举本机可用的全部 JDK（去重 + 探测版本），供运行配置 JRE 下拉框选用
pub fn list_jdks(prefer: &str) -> Vec<JdkItem> {
    let mut candidates = resolve_preferred(prefer, &["java.exe"]);
    candidates.extend(jdk_candidates());
    let valid = normalize_windows_candidates(candidates);
    let mut seen = std::collections::HashSet::<String>::new();
    let mut out = Vec::new();
    for exe in valid {
        if !exe.exists() {
            continue;
        }
        let home = exe
            .parent()
            .and_then(|b| b.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| exe.clone());
        let key = std::fs::canonicalize(&home)
            .unwrap_or_else(|_| home.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let ver = probe_output(&exe, &["-version"])
            .map(|text| parse_between(&text, '"', '"').unwrap_or_default())
            .unwrap_or_default();
        let dir_name = home
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "JDK".into());
        let name = if ver.is_empty() {
            dir_name
        } else {
            format!("{} (java {})", dir_name, ver)
        };
        out.push(JdkItem {
            name,
            home: home.to_string_lossy().to_string(),
            java_exe: exe.to_string_lossy().to_string(),
            version: ver,
        });
    }
    out
}

/// 从给定文件或目录解析 JRebel Agent（优先 native jrebel64.dll，其次 jrebel.jar）
fn probe_jrebel_in(p: &Path, source: &str) -> Option<JRebelInfo> {
    if p.is_file() {
        let lower = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if lower.ends_with(".dll") || lower.ends_with(".so") || lower.ends_with(".dylib") {
            return Some(JRebelInfo {
                found: true,
                agent_path: p.to_string_lossy().to_string(),
                kind: "native".into(),
                source: source.into(),
                error: String::new(),
            });
        }
        if lower.ends_with(".jar") {
            return Some(JRebelInfo {
                found: true,
                agent_path: p.to_string_lossy().to_string(),
                kind: "jar".into(),
                source: source.into(),
                error: String::new(),
            });
        }
        return None;
    }
    if !p.is_dir() {
        return None;
    }
    // 常见目录布局：直接放 jrebel6 / jr-ide-idea 插件根 / JRebel 安装根
    #[cfg(target_os = "windows")]
    let native_rels = [
        "lib/jrebel64.dll",
        "jrebel6/lib/jrebel64.dll",
        "lib/jrebel6/lib/jrebel64.dll",
        "jrebel/lib/jrebel64.dll",
        "jrebel64.dll",
        "lib/jrebel32.dll",
    ];
    #[cfg(target_os = "macos")]
    let native_rels = [
        "lib/libjrebel64.dylib",
        "jrebel6/lib/libjrebel64.dylib",
        "lib/jrebel6/lib/libjrebel64.dylib",
        "libjrebel64.dylib",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let native_rels = [
        "lib/libjrebel64.so",
        "jrebel6/lib/libjrebel64.so",
        "lib/jrebel6/lib/libjrebel64.so",
        "libjrebel64.so",
    ];
    for rel in native_rels {
        let cand = p.join(rel);
        if cand.is_file() {
            return Some(JRebelInfo {
                found: true,
                agent_path: cand.to_string_lossy().to_string(),
                kind: "native".into(),
                source: source.into(),
                error: String::new(),
            });
        }
    }
    for rel in ["jrebel.jar", "jrebel6/jrebel.jar", "lib/jrebel6/jrebel.jar"] {
        let cand = p.join(rel);
        if cand.is_file() {
            return Some(JRebelInfo {
                found: true,
                agent_path: cand.to_string_lossy().to_string(),
                kind: "jar".into(),
                source: source.into(),
                error: String::new(),
            });
        }
    }
    None
}

/// 自动探测本机 JRebel Agent：
/// 1) 用户设置路径（设置 → 工具链）
/// 2) 环境变量 REBEL_HOME / JREBEL_HOME
/// 3) IntelliJ IDEA 插件目录（%APPDATA%\JetBrains\IntelliJIdea*\plugins\jr-ide-idea 等，按版本倒序取最新）
/// 4) %USERPROFILE%\.jrebel
pub fn detect_jrebel(prefer: &str) -> JRebelInfo {
    let trimmed = prefer.trim();
    if !trimmed.is_empty() {
        if let Some(info) = probe_jrebel_in(Path::new(trimmed), "用户配置") {
            return info;
        }
    }
    for env_key in ["REBEL_HOME", "JREBEL_HOME"] {
        if let Ok(v) = std::env::var(env_key) {
            if let Some(info) = probe_jrebel_in(Path::new(v.trim()), env_key) {
                return info;
            }
        }
    }
    // 扫描 JetBrains 插件目录（支持 Roaming / Local 两个位置及老版本 .IntelliJIdea*）
    let mut jb_roots: Vec<(String, PathBuf)> = Vec::new();
    for env_key in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            let jb = PathBuf::from(&base).join("JetBrains");
            if let Ok(rd) = std::fs::read_dir(&jb) {
                let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                // 倒序使新版本 IDEA（如 IntelliJIdea2025.1）优先于旧版本
                entries.sort_by(|a, b| b.cmp(a));
                for dir in entries {
                    let name = dir
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    for plugin_sub in ["plugins/jr-ide-idea", "jr-ide-idea"] {
                        let p = dir.join(plugin_sub);
                        if p.exists() {
                            jb_roots.push((format!("{} 插件", name), p));
                        }
                    }
                }
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let prof = PathBuf::from(&profile);
        if let Ok(rd) = std::fs::read_dir(&prof) {
            let mut old_ideas: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().starts_with(".IntelliJIdea"))
                        .unwrap_or(false)
                })
                .collect();
            old_ideas.sort_by(|a, b| b.cmp(a));
            for dir in old_ideas {
                let name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                jb_roots.push((format!("{} 插件", name), dir.join("config/plugins/jr-ide-idea")));
            }
        }
        jb_roots.push(("~/.jrebel".into(), prof.join(".jrebel")));
    }
    for (src, dir) in jb_roots {
        if let Some(info) = probe_jrebel_in(&dir, &src) {
            return info;
        }
    }
    JRebelInfo {
        found: false,
        agent_path: String::new(),
        kind: String::new(),
        source: String::new(),
        error: "未自动检测到 JRebel 插件（可在 设置 → 工具链 中手动指定 jrebel64.dll 或 jrebel.jar 路径）".into(),
    }
}

/// 探测单个工具；prefer 为用户设置路径（空则自动）。
/// 所有候选先过 Windows 可执行格式过滤（Unix 脚本/未知格式不参与探测，防 os error 193）。
pub fn detect(kind: &str, prefer: &str) -> ToolInfo {
    match kind {
        "jdk" => {
            let exe = first_valid(resolve_preferred(prefer, &["java.exe"]).into_iter().chain(jdk_candidates()).collect());
            match exe {
                Some(p) => {
                    // java -version 输出到 stderr
                    let ver = probe_output(&p, &["-version"])
                        .map(|text| parse_between(&text, '"', '"').unwrap_or_default())
                        .unwrap_or_default();
                    ToolInfo { kind: "jdk".into(), found: true, path: p.to_string_lossy().to_string(), version: ver, error: String::new() }
                }
                None => ToolInfo { kind: "jdk".into(), found: false, path: String::new(), version: String::new(), error: "未找到 JDK".into() },
            }
        }
        "maven" => {
            let exe = first_valid(resolve_preferred(prefer, &["mvn.cmd", "mvn.bat", "mvn.exe"]).into_iter().chain(maven_candidates()).collect());
            match exe {
                Some(p) => {
                    let ver = probe_output(&p, &["-v"])
                        .and_then(|text| {
                            text.lines()
                                .find(|l| l.contains("Apache Maven"))
                                .and_then(|l| l.split_whitespace().nth(2).map(|s| s.to_string()))
                        })
                        .unwrap_or_default();
                    ToolInfo { kind: "maven".into(), found: true, path: p.to_string_lossy().to_string(), version: ver, error: String::new() }
                }
                None => ToolInfo { kind: "maven".into(), found: false, path: String::new(), version: String::new(), error: "未找到 Maven".into() },
            }
        }
        "node" => detect_simple("node", prefer, &["-v"]),
        "git" => detect_simple("git", prefer, &["--version"]),
        "svn" => {
            // 候选：where svn / SVN_HOME / TortoiseSVN / SlikSvn（prefer 为空也要走候选探测）
            let exe = first_valid(resolve_preferred(prefer, &["svn.exe"]).into_iter().chain(svn_candidates()).collect());
            match exe {
                Some(p) => {
                    let ver = probe_output(&p, &["--version", "--quiet"])
                        .map(|text| text.trim().to_string())
                        .unwrap_or_default();
                    ToolInfo { kind: "svn".into(), found: true, path: p.to_string_lossy().to_string(), version: ver, error: String::new() }
                }
                None => ToolInfo { kind: "svn".into(), found: false, path: String::new(), version: String::new(), error: "未找到 SVN".into() },
            }
        }
        "jrebel" => {
            let info = detect_jrebel(prefer);
            ToolInfo {
                kind: "jrebel".into(),
                found: info.found,
                path: info.agent_path,
                version: if info.found {
                    format!("{} · {}", info.source, info.kind)
                } else {
                    String::new()
                },
                error: info.error,
            }
        }
        _ => ToolInfo { kind: kind.into(), found: false, path: String::new(), version: String::new(), error: "未知工具".into() },
    }
}

fn maven_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = where_is("mvn") {
        out.push(PathBuf::from(p));
    }
    if let Ok(home) = std::env::var("MAVEN_HOME").or_else(|_| std::env::var("M2_HOME")) {
        let h = PathBuf::from(home);
        let mvn = h.join("bin").join("mvn.cmd");
        if mvn.exists() {
            out.push(mvn);
        }
    }
    for base in [r"C:\Program Files\apache-maven", r"C:\apache-maven", r"C:\tools\apache-maven"] {
        for d in glob_dirs(base, &["apache-maven"]) {
            let mvn = d.join("bin").join("mvn.cmd");
            if mvn.exists() {
                out.push(mvn);
            }
        }
    }
    out
}

fn svn_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = where_is("svn") {
        out.push(PathBuf::from(p));
    }
    if let Ok(home) = std::env::var("SVN_HOME") {
        let exe = PathBuf::from(home).join("bin").join("svn.exe");
        if exe.exists() {
            out.push(exe);
        }
    }
    for p in [
        r"C:\Program Files\TortoiseSVN\bin\svn.exe",
        r"C:\Program Files\SlikSvn\bin\svn.exe",
    ] {
        let exe = PathBuf::from(p);
        if exe.exists() {
            out.push(exe);
        }
    }
    out
}

fn resolve_preferred(prefer: &str, exes: &[&str]) -> Vec<PathBuf> {
    let p = prefer.trim();
    if p.is_empty() {
        return vec![];
    }
    let path = PathBuf::from(p);
    if path.is_file() {
        // 用户指定文件同样过滤 Windows 格式（Unix 脚本/未知格式不返回，防 os error 193）
        return normalize_windows_candidates(vec![path]);
    }
    // 指向主目录：补 bin/<exe>（候选同样过滤）
    let found: Vec<PathBuf> = exes
        .iter()
        .map(|exe| path.join("bin").join(exe))
        .filter(|full| full.exists())
        .collect();
    normalize_windows_candidates(found)
}

fn detect_simple(kind: &str, prefer: &str, ver_args: &[&str]) -> ToolInfo {
    let exe = first_valid(
        resolve_preferred(prefer, &[&format!("{}.exe", kind)])
            .into_iter()
            .chain(where_is(kind).map(PathBuf::from))
            .collect(),
    );
    match exe {
        Some(p) => {
            let ver = probe_output(&p, ver_args)
                .map(|text| {
                    text.split_whitespace()
                        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
                        .unwrap_or("")
                        .to_string()
                })
                .unwrap_or_default();
            ToolInfo { kind: kind.into(), found: true, path: p.to_string_lossy().to_string(), version: ver, error: String::new() }
        }
        None => ToolInfo { kind: kind.into(), found: false, path: String::new(), version: String::new(), error: format!("未找到 {}", kind) },
    }
}

/// 取 `open` 与 `close` 之间的内容（如 java -version 的 "17.0.2" ）
fn parse_between(s: &str, open: char, close: char) -> Option<String> {
    let start = s.find(open)?;
    let rest = &s[start + 1..];
    let end = rest.find(close)?;
    Some(rest[..end].to_string())
}

/// 为命令执行构造环境变量（JAVA_HOME / PATH 前置），AI 生成的命令自动使用配置的工具链。
/// 探测涉及 spawn `java -version` 等子进程，按工具路径指纹缓存（配方快速通道 <50ms 的前提）。
type EnvPairs = Vec<(String, String)>;
static ENV_CACHE: std::sync::Mutex<Option<(String, EnvPairs)>> = std::sync::Mutex::new(None);

/// 手动失效环境缓存（设置 → 工具链"重新探测"）：新装 Maven/JDK 等后免重启生效
pub fn invalidate() {
    if let Ok(mut cache) = ENV_CACHE.lock() {
        *cache = None;
    }
}

pub fn build_env(settings: &AppSettings) -> Vec<(String, String)> {
    build_env_for_workspace(settings, None)
}

/// 仅构建工具链路径与 `JAVA_HOME`（不注入 `MAVEN_OPTS`，供 `run_config_execute` 统一合并 JRebel/JDWP/VM 参数后写入）
pub fn build_env_paths_only(
    settings: &AppSettings,
    eff_jdk: &str,
    eff_maven: &str,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    let mut path_prefix: Vec<String> = Vec::new();
    if !eff_jdk.trim().is_empty() {
        let info = detect("jdk", eff_jdk);
        if info.found {
            let exe = PathBuf::from(&info.path);
            if let Some(bin) = exe.parent() {
                path_prefix.push(bin.to_string_lossy().to_string());
                if let Some(home) = bin.parent() {
                    env.push(("JAVA_HOME".into(), home.to_string_lossy().to_string()));
                }
            }
        }
    }
    for (setting, kind) in [
        (eff_maven, "maven"),
        (settings.node_path.as_str(), "node"),
        (settings.git_path.as_str(), "git"),
        (settings.svn_path.as_str(), "svn"),
    ] {
        if setting.trim().is_empty() {
            continue;
        }
        let info = detect(kind, setting);
        if info.found {
            if let Some(bin) = Path::new(&info.path).parent() {
                path_prefix.push(bin.to_string_lossy().to_string());
            }
        }
    }
    if !path_prefix.is_empty() {
        let old = std::env::var("PATH").unwrap_or_default();
        env.push(("PATH".into(), format!("{};{}", path_prefix.join(";"), old)));
    }
    env
}

/// 为工作区命令执行构造完整环境变量（自动继承 `.idea` JDK/Maven/VM 参数 + 全局 JVM 内存 `MAVEN_OPTS` + `JAVA_HOME` + `PATH`）
pub fn build_env_for_workspace(
    settings: &AppSettings,
    root: Option<&Path>,
) -> Vec<(String, String)> {
    let root_key = root
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let key = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        root_key,
        settings.jdk_path,
        settings.maven_path,
        settings.node_path,
        settings.git_path,
        settings.svn_path,
        settings.jvm_xms,
        settings.jvm_xmx,
        settings.jvm_options,
        settings.auto_inherit_idea
    );
    if let Ok(cache) = ENV_CACHE.lock() {
        if let Some((k, env)) = cache.as_ref() {
            if *k == key {
                return env.clone();
            }
        }
    }
    let env = build_env_workspace_uncached(settings, root);
    if let Ok(mut cache) = ENV_CACHE.lock() {
        *cache = Some((key, env.clone()));
    }
    env
}

fn build_env_workspace_uncached(
    settings: &AppSettings,
    root: Option<&Path>,
) -> Vec<(String, String)> {
    let idea = match root {
        Some(ws) if settings.auto_inherit_idea => crate::maven::detect_idea_project_config(ws),
        _ => crate::maven::IdeaProjectConfig::default(),
    };
    let eff_jdk = if !idea.jdk_home.is_empty() {
        idea.jdk_home.as_str()
    } else {
        settings.jdk_path.as_str()
    };
    let eff_maven = if !idea.maven_home.is_empty() && Path::new(&idea.maven_home).exists() {
        idea.maven_home.as_str()
    } else {
        settings.maven_path.as_str()
    };
    let mut env = build_env_paths_only(settings, eff_jdk, eff_maven);
    let jvm_opts = build_jvm_opts(settings, &idea.vm_options);
    if !jvm_opts.is_empty() {
        let sys_maven_opts = std::env::var("MAVEN_OPTS").unwrap_or_default();
        let merged = merge_jvm_opts(&sys_maven_opts, &jvm_opts);
        if !merged.is_empty() {
            env.push(("MAVEN_OPTS".into(), merged));
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_format_classify() {
        // .exe 直接可跑；.cmd/.bat 走 cmd /C
        assert_eq!(exec_format(r"C:\maven\bin\mvn.exe", true), ExecFormat::Exe);
        assert_eq!(exec_format(r"C:\maven\bin\mvn.cmd", true), ExecFormat::Batch);
        assert_eq!(exec_format(r"C:\maven\bin\MVN.CMD", true), ExecFormat::Batch);
        assert_eq!(exec_format(r"C:\maven\bin\mvn.bat", true), ExecFormat::Batch);
        // 无扩展名的 Unix 脚本（mvnw / bin/mvn）与 .sh：Windows 不可直接执行
        assert_eq!(exec_format(r"C:\proj\mvnw", true), ExecFormat::UnixScript);
        assert_eq!(exec_format(r"C:\maven\bin\mvn", true), ExecFormat::UnixScript);
        assert_eq!(exec_format(r"C:\tools\mvn.sh", true), ExecFormat::UnixScript);
        // 其它扩展名：不是可执行文件
        assert_eq!(exec_format(r"C:\tools\mvn.txt", true), ExecFormat::Unknown);
        // 裸命令名交给系统 PATH/PATHEXT 搜索
        assert_eq!(exec_format("git", true), ExecFormat::BareName);
        assert_eq!(exec_format("mvn", true), ExecFormat::BareName);
        // 非 Windows 平台不做拦截
        assert_eq!(exec_format("/opt/maven/bin/mvn", false), ExecFormat::Exe);
    }

    #[test]
    fn launch_mode_selection() {
        // .cmd/.bat → cmd /C；.exe/裸名 → 直接 spawn
        assert_eq!(launch_mode(r"C:\maven\bin\mvn.cmd", true), Ok(LaunchMode::ViaCmd));
        assert_eq!(launch_mode(r"C:\maven\bin\mvn.bat", true), Ok(LaunchMode::ViaCmd));
        assert_eq!(launch_mode(r"C:\maven\bin\mvn.exe", true), Ok(LaunchMode::Direct));
        assert_eq!(launch_mode("git", true), Ok(LaunchMode::Direct));
        // Unix 脚本/未知格式：拒绝启动（os error 193 根因）
        assert_eq!(launch_mode(r"C:\proj\mvnw", true), Err(ExecFormat::UnixScript));
        assert_eq!(launch_mode(r"C:\maven\bin\mvn", true), Err(ExecFormat::UnixScript));
        assert_eq!(launch_mode(r"C:\tools\mvn.txt", true), Err(ExecFormat::Unknown));
        // 拒绝原因文案可读
        assert!(describe_format(ExecFormat::UnixScript).contains("Unix 脚本"));
        assert!(describe_format(ExecFormat::Unknown).contains("不是可执行文件"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn command_for_wraps_batch_with_cmd_c() {
        let cmd = command_for(r"C:\maven\bin\mvn.cmd").unwrap();
        assert_eq!(cmd.get_program(), "cmd");
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(args, vec!["/C", "call", r"C:\maven\bin\mvn.cmd"]);
        let direct = command_for(r"C:\maven\bin\mvn.exe").unwrap();
        assert_eq!(direct.get_program(), r"C:\maven\bin\mvn.exe");
        let bare = command_for("git").unwrap();
        assert_eq!(bare.get_program(), "git");
        // Unix 脚本绝不直接 spawn
        assert_eq!(command_for(r"C:\proj\mvnw").err(), Some(ExecFormat::UnixScript));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn candidates_filter_unix_script_and_upgrade() {
        let root = std::env::temp_dir().join(format!("easyide-toolc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let mvn_sh = root.join("bin").join("mvn");
        std::fs::write(&mvn_sh, b"#!/bin/sh").unwrap();

        // 只有 Unix 脚本 → 被跳过，绝不进入候选（否则 spawn 即 os error 193）
        assert!(normalize_windows_candidates(vec![mvn_sh.clone()]).is_empty());

        // 同目录出现 bin/mvn.cmd → 升级为 mvn.cmd（bin/mvn.cmd 优先）
        let mvn_cmd = root.join("bin").join("mvn.cmd");
        std::fs::write(&mvn_cmd, b"@echo off").unwrap();
        assert_eq!(normalize_windows_candidates(vec![mvn_sh.clone()]), vec![mvn_cmd.clone()]);
        // .cmd/.exe 本身直接保留
        let mvn_exe = root.join("bin").join("mvn.exe");
        std::fs::write(&mvn_exe, b"x").unwrap();
        assert_eq!(
            normalize_windows_candidates(vec![mvn_cmd.clone(), mvn_exe.clone()]),
            vec![mvn_cmd.clone(), mvn_exe.clone()]
        );

        // mvnw（Unix 脚本）→ 升级为 mvnw.cmd；没有 Windows 版则跳过并可提示
        let mvnw = root.join("mvnw");
        std::fs::write(&mvnw, b"#!/bin/sh").unwrap();
        assert!(normalize_windows_candidates(vec![mvnw.clone()]).is_empty());
        let mvnw_cmd = root.join("mvnw.cmd");
        std::fs::write(&mvnw_cmd, b"@echo off").unwrap();
        assert_eq!(normalize_windows_candidates(vec![mvnw]), vec![mvnw_cmd]);

        // 未知扩展名（.txt）直接丢弃，不做同名升级
        let txt = root.join("notes.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(normalize_windows_candidates(vec![txt]).is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn decode_console_bytes_preserves_utf8_lines_in_mixed_output() {
        // 模拟 Windows svn diff：头部含非 UTF-8 字节，正文含合法 UTF-8 中文行
        let mut raw = Vec::new();
        raw.extend_from_slice(b"--- a.java (\xd0\xde\xb6\xa9\xb0\xe6 1)\n");
        raw.extend_from_slice("+ logger.info(\"用户删除\");\n".as_bytes());
        let decoded = decode_console_bytes(&raw);
        assert!(
            decoded.contains("用户删除"),
            "混排输出里的 UTF-8 中文行不应被误按 GBK 解码成乱码：{}",
            decoded
        );
    }

    #[test]
    fn parse_idea_jdk_table_and_misc_xml() {
        let table = r#"<application>
  <component name="ProjectJdkTable">
    <jdk version="2">
      <name value="1.8" />
      <type value="JavaSDK" />
      <version value="Eclipse Temurin 1.8.0_312" />
      <homePath value="D:/Apps/env/jdk" />
    </jdk>
    <jdk version="2">
      <name value="Python 3.11" />
      <type value="Python SDK" />
      <homePath value="C:/Python311" />
    </jdk>
  </component>
</application>"#;
        let jdks = parse_idea_jdk_table_xml(table);
        assert_eq!(jdks.len(), 1);
        assert_eq!(jdks[0].name, "1.8");
        assert_eq!(jdks[0].home_path, "D:/Apps/env/jdk");

        let misc = r#"<project version="4">
  <component name="ProjectRootManager" version="2" languageLevel="JDK_1_8" project-jdk-name="1.8" project-jdk-type="JavaSDK" />
</project>"#;
        assert_eq!(parse_idea_project_jdk_name(misc).as_deref(), Some("1.8"));
    }

    #[test]
    fn jvm_memory_flags_and_override_merging() {
        assert_eq!(normalize_mem_flag("-Xms", "512m").as_deref(), Some("-Xms512m"));
        assert_eq!(normalize_mem_flag("-Xms", "1024").as_deref(), Some("-Xms1024m"));
        assert_eq!(normalize_mem_flag("-Xmx", "-Xmx4g").as_deref(), Some("-Xmx4g"));
        assert_eq!(normalize_mem_flag("-Xmx", "2g & del"), None);

        let settings = AppSettings {
            jvm_xms: "512m".into(),
            jvm_xmx: "2048m".into(),
            jvm_options: "-Dfile.encoding=UTF-8".into(),
            ..Default::default()
        };
        assert_eq!(
            build_jvm_opts(&settings, ""),
            "-Xms512m -Xmx2048m -Dfile.encoding=UTF-8"
        );
        // 单条运行配置覆盖 -Xmx 时，不再重复拼接全局 -Xmx
        assert_eq!(
            build_jvm_opts(&settings, "-Xmx4096m -XX:+UseG1GC"),
            "-Xms512m -Dfile.encoding=UTF-8 -Xmx4096m -XX:+UseG1GC"
        );
    }
}
