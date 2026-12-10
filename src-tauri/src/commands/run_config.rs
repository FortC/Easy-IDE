//! 仿 IntelliJ IDEA 运行/调试配置（Run/Debug Configurations）与 JRebel 热部署执行引擎。
//! 配置持久化于 `<工作区>/.easyide/run-configs.json`（受 state.rs 写保护，仅本模块可写）。
//! 支持：
//! - Maven 目标运行（如 tomcat7:run / spring-boot:run）与任意自定义命令；
//! - 自动识别单根聚合工程、嵌套代码目录（如 `code/xxx`）及平级多包结构项目中的所有 Maven 模块与 Profiles；
//! - 「解析工作区工件（Resolve Workspace Artifacts）」：自动匹配工作区内本地依赖模块，启动前仅增量同步过期依赖，
//!   并为 JRebel 生成覆盖全部本地依赖模块 `target/classes` 的 `rebel.xml`；
//! - 按配置独立指定 JDK、VM 参数、Maven 属性（`-Dkey=value`）、环境变量与 JDWP 远程调试端口（兼容 JDK 8 / 9+）；
//! - 深度扫描并一键导入项目已有 `.idea/runConfigurations/*.xml` 及 `.idea/workspace.xml` 中的 Maven 运行配置。

use crate::commands::agent;
use crate::config;
use crate::maven::pom::{self, PomInfo};
use crate::state::{safe_join, AppState};
use crate::toolchain::{self, JRebelInfo, JdkItem};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::{AppHandle, State};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RunConfig {
    pub id: String,
    pub name: String,
    /// "maven" | "command"
    pub kind: String,
    /// 相对工作区根目录的工作目录（空 = 根目录）
    pub working_dir: String,
    /// Maven goals（如 "tomcat7:run"）或完整命令
    pub command: String,
    /// Maven Profiles（空格或逗号分隔，支持 -test 禁用前缀）
    pub profiles: String,
    /// 额外 Maven 参数（如 "-U -Dmaven.javadoc.skip=true"）
    pub maven_args: String,
    /// 自定义 settings.xml 路径（空 = 自动继承 .idea 或默认）
    pub maven_settings: String,
    /// 自定义本地仓库路径（-Dmaven.repo.local=...；空 = 自动继承 .idea 或默认 ~/.m2/repository）
    pub maven_repo_local: String,
    pub skip_tests: bool,
    pub offline: bool,
    /// true = 继承「设置 → 工具链」中的 JDK；false = 使用下方 jdk_path
    pub inherit_jdk: bool,
    /// 本配置专用 JDK 主目录或 java.exe 路径
    pub jdk_path: String,
    /// JVM / MAVEN_OPTS 参数（如 "-Xms512m -Xmx2048m"）
    pub vm_options: String,
    /// Maven / Java 属性（生成 -Dkey=value 参数，对应 IDEA Java 选项 → 属性）
    pub properties: HashMap<String, String>,
    /// 解析工作区工件（兼容多模块 / 多包项目：自动同步本地依赖模块并纳入 JRebel 热替换）
    pub resolve_workspace_artifacts: bool,
    /// 附加环境变量
    pub env: HashMap<String, String>,
    /// Debug / JRebel Debug 的 JDWP 监听端口（默认 5005）
    pub debug_port: u16,
    /// 是否默认启用 JRebel（供快速启动与热部署判断）
    pub jrebel_enabled: bool,
    /// 以 JRebel 启动前自动确保 target/classes/rebel.xml 存在
    pub auto_rebel_xml: bool,
    /// 启动时自动展开底部控制台
    pub open_console: bool,
    /// 就绪检测正则（留空按目标自动推断）
    pub ready_pattern: String,
    /// 是否为长驻服务（用于状态绿点与热部署接管）
    pub background: bool,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: "maven".into(),
            working_dir: String::new(),
            command: "tomcat7:run".into(),
            profiles: String::new(),
            maven_args: String::new(),
            maven_settings: String::new(),
            maven_repo_local: String::new(),
            skip_tests: true,
            offline: false,
            inherit_jdk: true,
            jdk_path: String::new(),
            vm_options: String::new(),
            properties: HashMap::new(),
            resolve_workspace_artifacts: true,
            env: HashMap::new(),
            debug_port: 5005,
            jrebel_enabled: true,
            auto_rebel_xml: true,
            open_console: true,
            ready_pattern: String::new(),
            background: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct RunConfigsFile {
    version: u32,
    selected_id: String,
    configs: Vec<RunConfig>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RunConfigsPayload {
    pub selected_id: String,
    pub configs: Vec<RunConfig>,
}

/// 工作区自动识别的 Maven 模块（兼容单根聚合、嵌套代码仓、多包并列项目）
#[derive(Serialize, Clone, Debug)]
pub struct WorkspaceMavenModule {
    /// 相对工作区根路径（根目录用 ""）
    pub rel_path: String,
    pub name: String,
    pub group_id: String,
    pub artifact_id: String,
    pub version: String,
    pub packaging: String,
    /// 所属聚合父工程相对路径（无则 None）
    pub aggregator_rel: Option<String>,
    pub has_tomcat: bool,
    pub is_spring_boot: bool,
    pub has_webapp: bool,
    /// 推断的推荐运行目标（tomcat7:run / spring-boot:run / jetty:run / ""）
    pub suggested_goal: String,
    /// 本模块及父聚合 pom 中声明的 <profiles> id 列表
    pub profiles: Vec<String>,
    /// 本模块（含传递依赖）匹配到的工作区本地依赖模块 rel_path（拓扑顺序：底层依赖在前）
    pub workspace_deps: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RunConfigExecResult {
    pub id: u32,
    pub pid: u32,
    pub command: String,
    pub mode: String,
    pub jrebel_active: bool,
    pub jrebel_agent: String,
    pub debug_port: Option<u16>,
    pub ready_pattern: Option<String>,
    pub working_dir: String,
    pub label: String,
    pub background: bool,
    /// 供热部署编排监听的本地工作区依赖模块列表
    pub workspace_deps: Vec<String>,
}

fn vault_root(state: &State<'_, AppState>) -> Result<PathBuf, String> {
    state.vault_root()
}

/// 脱离 State 读取项目运行配置（供 automation 桥接与 easyide-cli 复用）
pub(crate) fn load_configs_payload(root: &Path) -> RunConfigsPayload {
    let f = load_file(root);
    RunConfigsPayload {
        selected_id: f.selected_id,
        configs: f.configs,
    }
}

fn configs_path(root: &Path) -> PathBuf {
    root.join(".easyide").join("run-configs.json")
}

fn load_file(root: &Path) -> RunConfigsFile {
    let p = configs_path(root);
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<RunConfigsFile>(&s).ok())
        .unwrap_or(RunConfigsFile {
            version: 1,
            selected_id: String::new(),
            configs: Vec::new(),
        })
}

fn save_file(root: &Path, data: &RunConfigsFile) -> Result<(), String> {
    let dir = root.join(".easyide");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 .easyide 目录失败：{}", e))?;
    let json = serde_json::to_string_pretty(data).map_err(|e| format!("序列化失败：{}", e))?;
    std::fs::write(configs_path(root), json).map_err(|e| format!("保存运行配置失败：{}", e))
}

fn quote_if_space(s: &str) -> String {
    if s.contains(' ') && !(s.starts_with('"') && s.ends_with('"')) {
        format!("\"{}\"", s)
    } else {
        s.to_string()
    }
}

fn norm_rel(rel: &str) -> String {
    let t = rel.trim().replace('\\', "/");
    let t = t.trim_start_matches("./").trim_matches('/');
    if t == "." {
        String::new()
    } else {
        t.to_string()
    }
}

/// 生成符合 JDK 版本的 JDWP 调试参数（JDK 8 仅支持 address=5005，JDK 9+ 使用 address=*:5005）
pub(crate) fn jdwp_arg_for_jdk(port: u16, jdk_version: &str) -> String {
    let v = jdk_version.trim();
    let is_jdk8 = v.starts_with("1.8") || v.starts_with("8.") || v == "8";
    let addr = if is_jdk8 {
        format!("{}", port)
    } else {
        format!("*:{}", port)
    };
    format!(
        "-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address={}",
        addr
    )
}

/// 多个项目同时调试时，保留首选端口；被占用则选择临时空闲端口，不修改保存的配置。
fn available_debug_port(preferred: u16) -> Result<u16, String> {
    use std::net::{Ipv4Addr, TcpListener};
    if TcpListener::bind((Ipv4Addr::UNSPECIFIED, preferred)).is_ok() {
        return Ok(preferred);
    }
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| format!("无法为调试器选择空闲端口：{e}"))?;
    listener.local_addr().map(|addr| addr.port())
        .map_err(|e| format!("无法读取调试器端口：{e}"))
}

/// 组装 Maven 命令行（不拼危险 shell 注入，仍经 is_dangerous 复检）
pub(crate) fn build_maven_command(
    cfg: &RunConfig,
    mvn_exe: &str,
    extra_boot_jvm: Option<&str>,
) -> String {
    let mut parts: Vec<String> = vec![quote_if_space(mvn_exe)];
    let goals = cfg.command.trim();
    if !goals.is_empty() {
        parts.push(goals.to_string());
    }
    let profs: Vec<&str> = cfg
        .profiles
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !profs.is_empty() {
        parts.push(format!("-P{}", profs.join(",")));
    }
    if cfg.skip_tests
        && !goals.contains("skipTests")
        && !cfg.maven_args.contains("skipTests")
        && !cfg.properties.contains_key("skipTests")
    {
        parts.push("-DskipTests".into());
    }
    if cfg.offline && !cfg.maven_args.split_whitespace().any(|t| t == "-o" || t == "--offline") {
        parts.push("-o".into());
    }
    let extra_tokens: Vec<String> = cfg
        .maven_args
        .split_whitespace()
        .map(String::from)
        .collect();
    let settings_xml = cfg.maven_settings.trim();
    if !settings_xml.is_empty() && !crate::maven::has_settings_flag(&extra_tokens) {
        parts.push("-s".into());
        parts.push(quote_if_space(settings_xml));
    }
    let repo_local = cfg.maven_repo_local.trim();
    if !repo_local.is_empty()
        && !crate::maven::has_repo_local_flag(&extra_tokens)
        && !cfg.properties.contains_key("maven.repo.local")
    {
        parts.push(format!("-Dmaven.repo.local={}", quote_if_space(repo_local)));
    }
    // IDEA Java 选项 → 属性（-Dkey=value，按键排序保持输出稳定）
    if !cfg.properties.is_empty() {
        let mut keys: Vec<&String> = cfg.properties.keys().collect();
        keys.sort();
        for k in keys {
            let key = k.trim();
            if key.is_empty() || key.chars().any(char::is_whitespace) {
                continue;
            }
            let val = cfg.properties.get(k).map(String::as_str).unwrap_or("").trim();
            if val.is_empty() {
                parts.push(format!("-D{}", key));
            } else {
                parts.push(format!("-D{}={}", key, quote_if_space(val)));
            }
        }
    }
    if let Some(jvm) = extra_boot_jvm {
        if !jvm.trim().is_empty() && goals.to_ascii_lowercase().contains("spring-boot:run") {
            let escaped = jvm.replace('"', "\\\"");
            parts.push(format!("-Dspring-boot.run.jvmArguments=\"{}\"", escaped));
        }
    }
    let extra = cfg.maven_args.trim();
    if !extra.is_empty() {
        parts.push(extra.to_string());
    }
    parts.join(" ")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 构造 JRebel 2.3 `rebel.xml` 内容（多包/多模块项目自动把本地工作区依赖模块的 `target/classes` 一并纳入监听）
pub(crate) fn build_rebel_xml_content(module_dir: &Path, extra_dep_dirs: &[PathBuf]) -> String {
    let mut dirs: Vec<String> = Vec::new();
    let main_cls = module_dir
        .join("target")
        .join("classes")
        .to_string_lossy()
        .replace('\\', "/");
    dirs.push(main_cls);
    for dep in extra_dep_dirs {
        let s = dep
            .join("target")
            .join("classes")
            .to_string_lossy()
            .replace('\\', "/");
        if !dirs.contains(&s) {
            dirs.push(s);
        }
    }
    let cp_entries = dirs
        .iter()
        .map(|d| format!("\t\t<dir name=\"{}\"/>", xml_escape(d)))
        .collect::<Vec<_>>()
        .join("\n");

    let webapp_dir = module_dir.join("src").join("main").join("webapp");
    let web_block = if webapp_dir.is_dir() {
        let web_str = webapp_dir.to_string_lossy().replace('\\', "/");
        format!(
            "\n\t<web>\n\t\t<link target=\"/\">\n\t\t\t<dir name=\"{}\"/>\n\t\t</link>\n\t</web>\n",
            xml_escape(&web_str)
        )
    } else {
        "\n".to_string()
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <application generated-by=\"easyide\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns=\"http://www.zeroturnaround.com\" xsi:schemaLocation=\"http://www.zeroturnaround.com http://update.zeroturnaround.com/jrebel/rebel-2_3.xsd\">\n\
         \t<classpath>\n{}\n\t</classpath>{}</application>\n",
        cp_entries, web_block
    )
}

/// 确保目标模块（以及启用「解析工作区工件」时的本地依赖模块）存在最新的 `rebel.xml`
fn ensure_rebel_xml_inner(
    root: &Path,
    working_dir: &str,
    to_resources: bool,
    extra_dep_rels: &[String],
) -> Result<String, String> {
    let mod_dir = safe_join(root, working_dir).map_err(|e| e.to_string())?;
    let mut dep_dirs: Vec<PathBuf> = Vec::new();
    for dep_rel in extra_dep_rels {
        if let Ok(d) = safe_join(root, dep_rel) {
            if d.is_dir() && d != mod_dir {
                dep_dirs.push(d);
            }
        }
    }

    let res_file = mod_dir.join("src").join("main").join("resources").join("rebel.xml");
    let cls_dir = mod_dir.join("target").join("classes");
    let cls_file = cls_dir.join("rebel.xml");

    if to_resources {
        let content = build_rebel_xml_content(&mod_dir, &dep_dirs);
        if let Some(p) = res_file.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("创建 resources 目录失败：{}", e))?;
        }
        std::fs::write(&res_file, &content).map_err(|e| format!("写入 rebel.xml 失败：{}", e))?;
        if cls_dir.is_dir() {
            let _ = std::fs::write(&cls_file, &content);
        }
        return Ok(res_file
            .strip_prefix(root)
            .unwrap_or(&res_file)
            .to_string_lossy()
            .replace('\\', "/"));
    }

    // 同步给每个本地工作区依赖模块补一份基础 target/classes/rebel.xml（不覆盖手写版）
    for dd in &dep_dirs {
        let d_cls_dir = dd.join("target").join("classes");
        let d_cls_file = d_cls_dir.join("rebel.xml");
        let d_res_file = dd.join("src").join("main").join("resources").join("rebel.xml");
        if d_res_file.is_file() {
            if let Ok(c) = std::fs::read_to_string(&d_res_file) {
                if std::fs::create_dir_all(&d_cls_dir).is_ok() {
                    let _ = std::fs::write(&d_cls_file, c);
                }
            }
        } else if !d_cls_file.is_file() && d_cls_dir.is_dir() {
            let _ = std::fs::write(&d_cls_file, build_rebel_xml_content(dd, &[]));
        }
    }

    if res_file.is_file() {
        if let Ok(existing) = std::fs::read_to_string(&res_file) {
            // 若是用户手写（非 easyide 生成），原样拷贝；若是 easyide 生成且本地依赖集合变了，用最新多模块内容同步到 target/classes
            let final_xml = if existing.contains("generated-by=\"easyide\"") && !dep_dirs.is_empty() {
                build_rebel_xml_content(&mod_dir, &dep_dirs)
            } else {
                existing
            };
            if std::fs::create_dir_all(&cls_dir).is_ok() {
                let _ = std::fs::write(&cls_file, final_xml);
            }
        }
        return Ok(res_file
            .strip_prefix(root)
            .unwrap_or(&res_file)
            .to_string_lossy()
            .replace('\\', "/"));
    }

    let should_write = if !cls_file.is_file() {
        true
    } else {
        std::fs::read_to_string(&cls_file)
            .map(|s| s.contains("generated-by=\"easyide\""))
            .unwrap_or(false)
    };
    if should_write {
        let content = build_rebel_xml_content(&mod_dir, &dep_dirs);
        std::fs::create_dir_all(&cls_dir).map_err(|e| format!("创建 target/classes 失败：{}", e))?;
        std::fs::write(&cls_file, content)
            .map_err(|e| format!("写入 target/classes/rebel.xml 失败：{}", e))?;
    }
    Ok(cls_file
        .strip_prefix(root)
        .unwrap_or(&cls_file)
        .to_string_lossy()
        .replace('\\', "/"))
}

// ---------------- 多包 / 多模块工作区自动识别与依赖图解析 ----------------

/// 规范化子模块相对路径（防止越界）
fn resolve_sub_rel(base_rel: &str, sub: &str) -> Option<String> {
    let sub = sub.trim().replace('\\', "/");
    if sub.is_empty() || Path::new(&sub).is_absolute() {
        return None;
    }
    let mut parts: Vec<String> = if base_rel.is_empty() {
        Vec::new()
    } else {
        base_rel.split('/').filter(|s| !s.is_empty()).map(String::from).collect()
    };
    for seg in sub.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_string()),
        }
    }
    Some(parts.join("/"))
}

/// 扫描工作区内全部 Maven 模块，解析父聚合关系、Profiles、可运行目标与工作区内本地传递依赖
pub(crate) fn scan_workspace_modules_inner(root: &Path) -> Vec<WorkspaceMavenModule> {
    let raw = pom::scan_all_workspace_poms(root);
    if raw.is_empty() {
        return Vec::new();
    }

    // 1) 建立相对路径 → PomInfo 映射、父聚合映射、坐标索引
    let mut info_map: HashMap<String, PomInfo> = HashMap::new();
    let mut effective_group: HashMap<String, String> = HashMap::new();
    let mut ga_to_rel: HashMap<(String, String), String> = HashMap::new();
    let mut art_to_rels: HashMap<String, Vec<String>> = HashMap::new();
    let mut aggregator_of: HashMap<String, String> = HashMap::new();

    for (rel, info) in &raw {
        let gid = if !info.group_id.is_empty() {
            info.group_id.clone()
        } else {
            info.parent
                .as_ref()
                .map(|p| p.group_id.clone())
                .unwrap_or_default()
        };
        if !info.artifact_id.is_empty() {
            if !gid.is_empty() {
                ga_to_rel.insert((gid.clone(), info.artifact_id.clone()), rel.clone());
            }
            art_to_rels
                .entry(info.artifact_id.clone())
                .or_default()
                .push(rel.clone());
        }
        effective_group.insert(rel.clone(), gid);
        info_map.insert(rel.clone(), info.clone());
    }

    // 记录每个模块所属的最近聚合父 pom（优先通过 <modules> 声明匹配）
    for (rel, info) in &raw {
        for m in &info.modules {
            if let Some(child_rel) = resolve_sub_rel(rel, m) {
                if info_map.contains_key(&child_rel) {
                    aggregator_of.entry(child_rel).or_insert_with(|| rel.clone());
                }
            }
        }
    }
    // 兜底：若模块声明了 <parent> 且该 parent 坐标正好在工作区内，归属到该父模块
    for (rel, info) in &raw {
        if aggregator_of.contains_key(rel) {
            continue;
        }
        if let Some(p) = &info.parent {
            if let Some(parent_rel) = ga_to_rel.get(&(p.group_id.clone(), p.artifact_id.clone())) {
                if parent_rel != rel {
                    aggregator_of.insert(rel.clone(), parent_rel.clone());
                }
            }
        }
    }

    // 2) 计算每个模块的直接本地工作区依赖（不含 test 范围）
    let mut direct_deps: HashMap<String, Vec<String>> = HashMap::new();
    for (rel, info) in &raw {
        let mut deps = Vec::new();
        for d in &info.dependencies {
            if d.scope.eq_ignore_ascii_case("test") {
                continue;
            }
            if d.artifact_id.is_empty() {
                continue;
            }
            let matched = if !d.group_id.is_empty() && !d.group_id.contains("${") {
                ga_to_rel.get(&(d.group_id.clone(), d.artifact_id.clone())).cloned()
            } else {
                // groupId 含未解析占位符（如 ${project.groupId}）时按 artifactId 唯一命中回退
                art_to_rels
                    .get(&d.artifact_id)
                    .and_then(|v| if v.len() == 1 { v.first().cloned() } else { None })
            };
            if let Some(target_rel) = matched {
                if target_rel != *rel && !deps.contains(&target_rel) {
                    deps.push(target_rel);
                }
            }
        }
        direct_deps.insert(rel.clone(), deps);
    }

    // 拓扑后序收集传递依赖（底层依赖在前，避免循环依赖死循环）
    fn collect_topo(
        cur: &str,
        direct: &HashMap<String, Vec<String>>,
        visiting: &mut HashSet<String>,
        visited: &mut HashSet<String>,
        order: &mut Vec<String>,
    ) {
        let Some(children) = direct.get(cur) else {
            return;
        };
        for dep in children {
            if visited.contains(dep) || visiting.contains(dep) {
                continue;
            }
            visiting.insert(dep.clone());
            collect_topo(dep, direct, visiting, visited, order);
            visiting.remove(dep);
            visited.insert(dep.clone());
            order.push(dep.clone());
        }
    }

    let mut modules: Vec<WorkspaceMavenModule> = Vec::with_capacity(raw.len());
    for (rel, info) in &raw {
        let dir = if rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let has_webapp = dir.join("src").join("main").join("webapp").is_dir();
        let has_tomcat = info.has_tomcat_plugin();
        let has_jetty = info.has_jetty_plugin();
        let is_boot = info.is_boot_app();
        let suggested_goal = if has_tomcat {
            "tomcat7:run".to_string()
        } else if is_boot {
            "spring-boot:run".to_string()
        } else if has_jetty {
            "jetty:run".to_string()
        } else if info.packaging.eq_ignore_ascii_case("war") || has_webapp {
            "tomcat7:run".to_string()
        } else {
            String::new()
        };

        // 合并自身与父聚合工程的 Profiles
        let mut profiles = info.profiles.clone();
        let mut cur_agg = aggregator_of.get(rel).cloned();
        let mut hops = 0;
        while let Some(agg) = cur_agg {
            if hops > 5 {
                break;
            }
            hops += 1;
            if let Some(pinfo) = info_map.get(&agg) {
                for pid in &pinfo.profiles {
                    if !profiles.contains(pid) {
                        profiles.push(pid.clone());
                    }
                }
            }
            cur_agg = aggregator_of.get(&agg).cloned();
        }

        let mut visiting = HashSet::new();
        let mut visited = HashSet::new();
        let mut ws_deps = Vec::new();
        visiting.insert(rel.clone());
        collect_topo(rel, &direct_deps, &mut visiting, &mut visited, &mut ws_deps);

        let fallback_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("root")
            .to_string();
        let name = if info.artifact_id.is_empty() {
            fallback_name
        } else {
            info.artifact_id.clone()
        };

        modules.push(WorkspaceMavenModule {
            rel_path: rel.clone(),
            name,
            group_id: effective_group.get(rel).cloned().unwrap_or_default(),
            artifact_id: info.artifact_id.clone(),
            version: info.version.clone(),
            packaging: info.packaging.clone(),
            aggregator_rel: aggregator_of.get(rel).cloned(),
            has_tomcat,
            is_spring_boot: is_boot,
            has_webapp,
            suggested_goal,
            profiles,
            workspace_deps: ws_deps,
        });
    }

    // 可启动模块优先，其次按路径字母序
    modules.sort_by(|a, b| {
        let ra = !a.suggested_goal.is_empty();
        let rb = !b.suggested_goal.is_empty();
        rb.cmp(&ra).then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    modules
}

/// 查找某目录（如 `src/main`）下最新文件的修改时间，与基准时间比较（发现任一更新即早退）
fn has_file_newer_than(dir: &Path, baseline: SystemTime, depth: usize) -> bool {
    if depth > 12 || !dir.is_dir() {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if has_file_newer_than(&p, baseline, depth + 1) {
                return true;
            }
        } else if let Ok(meta) = p.metadata() {
            if let Ok(mtime) = meta.modified() {
                if mtime > baseline {
                    return true;
                }
            }
        }
    }
    false
}

/// 判断一个工作区依赖模块的本地产物（target/classes 与 target/*.jar）是否缺失或落后于源码
fn is_module_artifact_stale(dep_dir: &Path) -> bool {
    let cls = dep_dir.join("target").join("classes");
    if !cls.is_dir() {
        return true;
    }
    let target = dep_dir.join("target");
    let mut latest_jar: Option<SystemTime> = None;
    if let Ok(rd) = std::fs::read_dir(&target) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                let ext_ok = p
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|s| s.eq_ignore_ascii_case("jar") || s.eq_ignore_ascii_case("war"))
                    .unwrap_or(false);
                if ext_ok {
                    if let Ok(mtime) = p.metadata().and_then(|m| m.modified()) {
                        latest_jar = Some(match latest_jar {
                            Some(prev) if prev >= mtime => prev,
                            _ => mtime,
                        });
                    }
                }
            }
        }
    }
    let Some(jar_time) = latest_jar else {
        return true;
    };
    let pom_mtime = dep_dir
        .join("pom.xml")
        .metadata()
        .and_then(|m| m.modified())
        .ok();
    if pom_mtime.map(|t| t > jar_time).unwrap_or(false) {
        return true;
    }
    has_file_newer_than(&dep_dir.join("src").join("main"), jar_time, 0)
}

/// 为「解析工作区工件」构造增量预安装命令（仅针对缺失或源码已改动的依赖模块；全部最新时返回空）
fn build_workspace_preinstall_cmds(
    root: &Path,
    cfg: &RunConfig,
    mvn_exe: &str,
    all_modules: &[WorkspaceMavenModule],
    ws_deps: &[String],
) -> Vec<String> {
    if ws_deps.is_empty() {
        return Vec::new();
    }
    let stale: Vec<&String> = ws_deps
        .iter()
        .filter(|rel| {
            let d = if rel.is_empty() {
                root.to_path_buf()
            } else {
                root.join(rel)
            };
            d.join("pom.xml").is_file() && is_module_artifact_stale(&d)
        })
        .collect();
    if stale.is_empty() {
        return Vec::new();
    }

    let mut common_flags: Vec<String> = vec![
        "-B".into(),
        "-T".into(),
        "1C".into(),
        "-DskipTests".into(),
        "-Dmaven.javadoc.skip=true".into(),
        "-Dmaven.source.skip=true".into(),
    ];
    if cfg.offline {
        common_flags.push("-o".into());
    }
    let settings_xml = cfg.maven_settings.trim();
    if !settings_xml.is_empty() {
        common_flags.push("-s".into());
        common_flags.push(quote_if_space(settings_xml));
    }
    let repo_local = cfg.maven_repo_local.trim();
    if !repo_local.is_empty() {
        common_flags.push(format!("-Dmaven.repo.local={}", quote_if_space(repo_local)));
    }
    let profs: Vec<&str> = cfg
        .profiles
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !profs.is_empty() {
        common_flags.push(format!("-P{}", profs.join(",")));
    }
    let flags_str = common_flags.join(" ");

    // 若全部过期依赖属于同一个聚合父工程，合成为一条并行 reactor `-pl ... -am install` 命令
    let agg_set: HashSet<Option<String>> = stale
        .iter()
        .map(|rel| {
            all_modules
                .iter()
                .find(|m| m.rel_path == **rel)
                .and_then(|m| m.aggregator_rel.clone())
        })
        .collect();
    if agg_set.len() == 1 {
        if let Some(Some(agg_rel)) = agg_set.into_iter().next() {
            let agg_dir = if agg_rel.is_empty() {
                root.to_path_buf()
            } else {
                root.join(&agg_rel)
            };
            let agg_pom = agg_dir.join("pom.xml");
            if agg_pom.is_file() {
                let mut pl_items: Vec<String> = Vec::new();
                for dep_rel in &stale {
                    let stripped = if agg_rel.is_empty() {
                        dep_rel.as_str()
                    } else {
                        dep_rel
                            .strip_prefix(&format!("{}/", agg_rel))
                            .unwrap_or(dep_rel.as_str())
                    };
                    if !stripped.is_empty() {
                        pl_items.push(stripped.to_string());
                    }
                }
                if !pl_items.is_empty() {
                    let pom_str = agg_pom.to_string_lossy().to_string();
                    return vec![format!(
                        "{} {} -f {} -pl {} -am install",
                        quote_if_space(mvn_exe),
                        flags_str,
                        quote_if_space(&pom_str),
                        pl_items.join(",")
                    )];
                }
            }
        }
    }

    // 独立平级多包结构：按拓扑顺序逐包安装有改动的本地依赖
    stale
        .into_iter()
        .map(|dep_rel| {
            let dep_pom = if dep_rel.is_empty() {
                root.join("pom.xml")
            } else {
                root.join(dep_rel).join("pom.xml")
            };
            let pom_str = dep_pom.to_string_lossy().to_string();
            format!(
                "{} {} -f {} install",
                quote_if_space(mvn_exe),
                flags_str,
                quote_if_space(&pom_str)
            )
        })
        .collect()
}

fn infer_ready_pattern(cfg: &RunConfig) -> Option<String> {
    let custom = cfg.ready_pattern.trim();
    if !custom.is_empty() {
        return Some(custom.to_string());
    }
    let low = cfg.command.to_ascii_lowercase();
    if low.contains("tomcat") || low.contains("jetty") || low.contains("spring-boot:run") {
        Some(
            r"Started .* in |Tomcat started on port|Starting ProtocolHandler|Server startup in|Running war on"
                .into(),
        )
    } else {
        None
    }
}

fn infer_background(cfg: &RunConfig) -> bool {
    if cfg.background {
        return true;
    }
    let low = cfg.command.to_ascii_lowercase();
    low.contains("tomcat")
        || low.contains("spring-boot:run")
        || low.contains("jetty:run")
        || low.contains("dev")
        || low.contains("serve")
}

/// 解析 IntelliJ `.idea/runConfigurations/*.xml` 或 `.idea/workspace.xml` 中的 Maven 运行配置
pub(crate) fn parse_idea_run_xml(xml: &str, project_rel: &str, workspace_root: Option<&Path>) -> Vec<RunConfig> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("configuration")) {
        if node.attribute("default") == Some("true") {
            continue;
        }
        let cfg_type = node.attribute("type").unwrap_or("");
        if cfg_type != "MavenRunConfiguration" {
            continue;
        }
        let name = node.attribute("name").unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        let mut working_dir = project_rel.to_string();
        let mut goals: Vec<String> = Vec::new();
        let mut profiles: Vec<String> = Vec::new();
        let mut vm_options = String::new();
        let mut maven_settings = String::new();
        let mut maven_repo_local = String::new();
        let mut skip_tests = true;
        let mut resolve_workspace_artifacts = true;
        let mut properties: HashMap<String, String> = HashMap::new();
        let mut env: HashMap<String, String> = HashMap::new();
        let proj_dir_abs: Option<PathBuf> = workspace_root.map(|ws| {
            if project_rel.is_empty() {
                ws.to_path_buf()
            } else {
                ws.join(project_rel)
            }
        });

        for sub in node.descendants() {
            if sub.has_tag_name("option") {
                match sub.attribute("name") {
                    Some("myGeneralSettings") => {
                        if let Some(gs) = sub
                            .descendants()
                            .find(|n| n.has_tag_name("MavenGeneralSettings"))
                        {
                            let parsed = crate::maven::parse_maven_general_settings_node(
                                gs,
                                proj_dir_abs.as_deref(),
                            );
                            if !parsed.settings_file.is_empty() {
                                maven_settings = parsed.settings_file;
                            }
                            if !parsed.local_repository.is_empty() {
                                maven_repo_local = parsed.local_repository;
                            }
                        }
                    }
                    Some("workingDirPath") => {
                        if let Some(val) = sub.attribute("value") {
                            let v = val.replace('\\', "/");
                            if let Some(rest) = v.strip_prefix("$PROJECT_DIR$") {
                                let trimmed = rest.trim_start_matches('/');
                                working_dir = if project_rel.is_empty() {
                                    trimmed.to_string()
                                } else if trimmed.is_empty() {
                                    project_rel.to_string()
                                } else {
                                    format!("{}/{}", project_rel, trimmed)
                                };
                            } else if let Some(ws) = workspace_root {
                                let ws_norm = ws.to_string_lossy().replace('\\', "/");
                                let ws_low = ws_norm.trim_end_matches('/').to_ascii_lowercase();
                                let v_low = v.to_ascii_lowercase();
                                if v_low == ws_low {
                                    working_dir = String::new();
                                } else if v_low.starts_with(&format!("{}/", ws_low)) {
                                    working_dir = v[ws_low.len() + 1..].to_string();
                                }
                            }
                        }
                    }
                    Some("goals") => {
                        for g in sub.descendants().filter(|n| n.has_tag_name("option")) {
                            if let Some(v) = g.attribute("value") {
                                let t = v.trim();
                                if !t.is_empty() {
                                    goals.push(t.to_string());
                                }
                            }
                        }
                    }
                    Some("profilesMap") => {
                        for entry in sub.descendants().filter(|n| n.has_tag_name("entry")) {
                            if let (Some(k), Some(v)) =
                                (entry.attribute("key"), entry.attribute("value"))
                            {
                                if v == "true" {
                                    profiles.push(k.to_string());
                                } else if v == "false" {
                                    profiles.push(format!("-{}", k));
                                }
                            }
                        }
                    }
                    Some("resolveToWorkspace") => {
                        if let Some(v) = sub.attribute("value") {
                            resolve_workspace_artifacts = !v.eq_ignore_ascii_case("false");
                        }
                    }
                    Some("skipTests") => {
                        if let Some(v) = sub.attribute("value") {
                            skip_tests = v.eq_ignore_ascii_case("true");
                        }
                    }
                    Some("vmOptions") => {
                        if let Some(v) = sub.attribute("value") {
                            if !v.trim().is_empty() {
                                vm_options = v.trim().to_string();
                            }
                        }
                    }
                    Some("mavenProperties") => {
                        for entry in sub.descendants().filter(|n| n.has_tag_name("entry")) {
                            if let Some(k) = entry.attribute("key") {
                                let kk = k.trim();
                                if !kk.is_empty() {
                                    properties.insert(
                                        kk.to_string(),
                                        entry.attribute("value").unwrap_or("").to_string(),
                                    );
                                }
                            }
                        }
                    }
                    Some("environmentProperties") => {
                        for entry in sub.descendants().filter(|n| n.has_tag_name("entry")) {
                            if let Some(k) = entry.attribute("key") {
                                let kk = k.trim();
                                if !kk.is_empty() {
                                    env.insert(
                                        kk.to_string(),
                                        entry.attribute("value").unwrap_or("").to_string(),
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let command = if goals.is_empty() {
            "tomcat7:run".into()
        } else {
            goals.join(" ")
        };
        let is_bg = {
            let l = command.to_ascii_lowercase();
            l.contains("tomcat") || l.contains("run") || l.contains("jetty")
        };
        out.push(RunConfig {
            id: format!("rc-{}", uuid::Uuid::new_v4().simple()),
            name,
            kind: "maven".into(),
            working_dir: norm_rel(&working_dir),
            command,
            profiles: profiles.join(" "),
            maven_settings,
            maven_repo_local,
            skip_tests,
            resolve_workspace_artifacts,
            vm_options,
            properties,
            env,
            background: is_bg,
            ..RunConfig::default()
        });
    }
    out
}

/// 扫描工作区根及子模块（深度 ≤ 3）下的 `.idea/` 目录，导入 IDEA 已有的 Maven 运行配置
fn import_idea_configs_inner(root: &Path) -> Vec<RunConfig> {
    let mut idea_dirs: Vec<(String, PathBuf)> = Vec::new();

    fn walk_idea(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
        if depth > 3 || out.len() >= 24 {
            return;
        }
        let idea = dir.join(".idea");
        if idea.is_dir() {
            let rel = dir
                .strip_prefix(root)
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, idea));
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') || n == "node_modules" || n == "target" || n == "src" || n == "dist" {
                continue;
            }
            walk_idea(root, &p, depth + 1, out);
        }
    }

    walk_idea(root, root, 0, &mut idea_dirs);

    let mut imported = Vec::new();
    let mut seen = HashSet::<String>::new();
    for (proj_rel, idea) in idea_dirs {
        let mut xml_files = Vec::new();
        let rc_dir = idea.join("runConfigurations");
        if let Ok(rd) = std::fs::read_dir(&rc_dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("xml") {
                    xml_files.push(p);
                }
            }
        }
        let ws = idea.join("workspace.xml");
        if ws.is_file() {
            xml_files.push(ws);
        }
        for file in xml_files {
            if let Ok(text) = std::fs::read_to_string(&file) {
                for cfg in parse_idea_run_xml(&text, &proj_rel, Some(root)) {
                    let key = format!("{}|{}|{}", cfg.name, cfg.working_dir, cfg.command);
                    if seen.insert(key) {
                        imported.push(cfg);
                    }
                }
            }
        }
    }
    imported
}

// ---------------- Tauri Commands ----------------

#[tauri::command]
pub fn run_configs_list(state: State<'_, AppState>) -> RunConfigsPayload {
    let Ok(root) = vault_root(&state) else {
        return RunConfigsPayload {
            selected_id: String::new(),
            configs: Vec::new(),
        };
    };
    let f = load_file(&root);
    RunConfigsPayload {
        selected_id: f.selected_id,
        configs: f.configs,
    }
}

#[tauri::command]
pub fn run_configs_save(
    state: State<'_, AppState>,
    configs: Vec<RunConfig>,
    selected_id: Option<String>,
) -> Result<(), String> {
    let root = vault_root(&state)?;
    for c in &configs {
        if !c.working_dir.trim().is_empty() {
            safe_join(&root, &c.working_dir).map_err(|e| format!("无效工作目录：{}", e))?;
        }
        if let Some(why) = agent::is_dangerous(&c.command) {
            return Err(format!("危险命令不允许保存（{}）：{}", why, c.command));
        }
        if !c.maven_args.is_empty() {
            if let Some(why) = agent::is_dangerous(&c.maven_args) {
                return Err(format!("危险参数不允许保存（{}）", why));
            }
        }
        if !c.maven_settings.is_empty() {
            if let Some(why) = agent::is_dangerous(&c.maven_settings) {
                return Err(format!("危险 settings.xml 路径不允许保存（{}）", why));
            }
        }
        if !c.maven_repo_local.is_empty() {
            if let Some(why) = agent::is_dangerous(&c.maven_repo_local) {
                return Err(format!("危险本地仓库路径不允许保存（{}）", why));
            }
        }
        for (k, v) in &c.properties {
            let pair = format!("-D{}={}", k, v);
            if let Some(why) = agent::is_dangerous(&pair) {
                return Err(format!("危险属性参数不允许保存（{}）", why));
            }
        }
    }
    let sel = selected_id.unwrap_or_else(|| {
        configs.first().map(|c| c.id.clone()).unwrap_or_default()
    });
    save_file(
        &root,
        &RunConfigsFile {
            version: 1,
            selected_id: sel,
            configs,
        },
    )
}

#[tauri::command]
pub async fn run_configs_import_idea(state: State<'_, AppState>) -> Result<Vec<RunConfig>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || import_idea_configs_inner(&root))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))
}

/// 扫描整个工作区的所有 Maven 模块（支持单根聚合、嵌套目录及多包结构项目），供目录自动识别与工件解析使用
#[tauri::command]
pub async fn run_configs_scan_modules(
    state: State<'_, AppState>,
) -> Result<Vec<WorkspaceMavenModule>, String> {
    let root = vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || scan_workspace_modules_inner(&root))
        .await
        .map_err(|e| format!("后台任务异常：{}", e))
}

#[tauri::command]
pub async fn run_config_ensure_rebel_xml(
    state: State<'_, AppState>,
    working_dir: Option<String>,
    to_resources: Option<bool>,
    resolve_workspace: Option<bool>,
) -> Result<String, String> {
    let root = vault_root(&state)?;
    let wd = norm_rel(&working_dir.unwrap_or_default());
    let to_res = to_resources.unwrap_or(true);
    let resolve_ws = resolve_workspace.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let extra_deps = if resolve_ws {
            scan_workspace_modules_inner(&root)
                .into_iter()
                .find(|m| norm_rel(&m.rel_path) == wd)
                .map(|m| m.workspace_deps)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        ensure_rebel_xml_inner(&root, &wd, to_res, &extra_deps)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

#[tauri::command]
pub async fn toolchain_list_jdks(app: AppHandle) -> Result<Vec<JdkItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = config::load_settings(&app);
        toolchain::list_jdks(&settings.jdk_path)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))
}

#[tauri::command]
pub async fn toolchain_detect_jrebel(
    app: AppHandle,
    prefer: Option<String>,
) -> Result<JRebelInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = config::load_settings(&app);
        let p = prefer.unwrap_or(settings.jrebel_path);
        toolchain::detect_jrebel(&p)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))
}

/// 按指定模式运行某条配置：mode = "run" | "debug" | "jrebel" | "jrebel_debug"
#[tauri::command]
pub async fn run_config_execute(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    mode: String,
) -> Result<RunConfigExecResult, String> {
    let root = vault_root(&state)?;
    let bg_app = app.clone();
    let mode_bg = mode.clone();
    let prep = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let file = load_file(&root);
        let cfg = file
            .configs
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| "未找到对应的运行配置".to_string())?;
        let wd_norm = norm_rel(&cfg.working_dir);
        let cwd_full = safe_join(&root, &wd_norm)
            .map_err(|e| format!("工作目录无效：{}", e))?;
        if !cwd_full.is_dir() {
            return Err(format!("工作目录不存在：{}", cfg.working_dir));
        }

        let settings = config::load_settings(&bg_app);
        let use_jrebel = mode_bg == "jrebel" || mode_bg == "jrebel_debug";
        let use_debug = mode_bg == "debug" || mode_bg == "jrebel_debug";

        // 0) 若启用「解析工作区工件」，扫描多包/多模块依赖图
        let (all_modules, workspace_deps) = if cfg.kind == "maven" && cfg.resolve_workspace_artifacts {
            let mods = scan_workspace_modules_inner(&root);
            let deps = mods
                .iter()
                .find(|m| norm_rel(&m.rel_path) == wd_norm)
                .map(|m| m.workspace_deps.clone())
                .unwrap_or_default();
            (mods, deps)
        } else {
            (Vec::new(), Vec::new())
        };

        // 1) JRebel Agent 解析与多模块 rebel.xml 预备
        let mut jrebel_agent = String::new();
        let mut jvm_args: Vec<String> = Vec::new();
        if use_jrebel {
            let info = toolchain::detect_jrebel(&settings.jrebel_path);
            if !info.found {
                return Err(info.error);
            }
            jrebel_agent = info.agent_path.clone();
            let flag = if info.kind == "jar" {
                format!("-javaagent:{}", quote_if_space(&info.agent_path))
            } else {
                format!("-agentpath:{}", quote_if_space(&info.agent_path))
            };
            jvm_args.push(flag);
            jvm_args.push("-Drebel.remoting_plugin=false".into());
            if cfg.auto_rebel_xml {
                let _ = ensure_rebel_xml_inner(&root, &wd_norm, false, &workspace_deps);
            }
        }

        // 2) JDK 与工作区 .idea 环境选择（单条配置显式 JDK > .idea 项目 JDK > 全局设置 JDK > 自动探测）
        let idea_cfg = if settings.auto_inherit_idea {
            crate::maven::detect_idea_project_config(&root)
        } else {
            crate::maven::IdeaProjectConfig::default()
        };
        let eff_mvn = crate::maven::resolve_effective_maven(&root, &settings);
        let mut eff_settings = settings.clone();
        if !cfg.inherit_jdk && !cfg.jdk_path.trim().is_empty() {
            eff_settings.jdk_path = cfg.jdk_path.trim().to_string();
        } else if !idea_cfg.jdk_home.is_empty() {
            eff_settings.jdk_path = idea_cfg.jdk_home.clone();
        }
        let jdk_info = toolchain::detect("jdk", &eff_settings.jdk_path);
        let mut env = toolchain::build_env_paths_only(
            &eff_settings,
            &eff_settings.jdk_path,
            &eff_mvn.maven_home,
        );

        // 3) JDWP Debug 端口注入（兼容 JDK 8 与 JDK 9+）
        let debug_port = if use_debug {
            let preferred = if cfg.debug_port == 0 { 5005 } else { cfg.debug_port };
            let p = available_debug_port(preferred)?;
            jvm_args.push(jdwp_arg_for_jdk(p, &jdk_info.version));
            Some(p)
        } else {
            None
        };

        // 4) 合并 JVM 内存与参数（全局默认 -Xms/-Xmx/vmOptions → .idea MavenRunner vmOptions → 单条配置 vm_options 覆盖）
        let project_and_cfg_vm = toolchain::merge_jvm_opts(&idea_cfg.vm_options, &cfg.vm_options);
        let merged_vm = toolchain::build_jvm_opts(&eff_settings, &project_and_cfg_vm);
        if !merged_vm.is_empty() {
            jvm_args.push(merged_vm);
        }
        let joined_jvm = jvm_args.join(" ");

        // 5) 附加配置级环境变量（保留已有 MAVEN_OPTS 并追加 JVM 参数）
        for (k, v) in &cfg.env {
            let key = k.trim();
            if !key.is_empty() {
                env.retain(|(ek, _)| !ek.eq_ignore_ascii_case(key));
                env.push((key.to_string(), v.clone()));
            }
        }

        if !joined_jvm.is_empty() {
            let existing_maven_opts = env
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("MAVEN_OPTS"))
                .map(|(_, v)| v.clone())
                .or_else(|| std::env::var("MAVEN_OPTS").ok())
                .unwrap_or_default();
            let merged = toolchain::merge_jvm_opts(&existing_maven_opts, &joined_jvm);
            env.retain(|(k, _)| !k.eq_ignore_ascii_case("MAVEN_OPTS"));
            env.push(("MAVEN_OPTS".into(), merged));
        }

        // 6) 构造最终执行命令（自动继承「项目 .idea → 全局设置」的 Maven/settings/localRepository；
        //    若启用解析工作区工件且有过期依赖，先自动增量 install 再启动主目标）
        let final_cmd = if cfg.kind == "maven" {
            let mut eff_cfg = cfg.clone();
            if eff_cfg.maven_settings.trim().is_empty()
                && !eff_mvn.settings_file.is_empty()
                && Path::new(&eff_mvn.settings_file).is_file()
            {
                eff_cfg.maven_settings = eff_mvn.settings_file.clone();
            }
            if eff_cfg.maven_repo_local.trim().is_empty() && !eff_mvn.local_repository.is_empty() {
                eff_cfg.maven_repo_local = eff_mvn.local_repository.clone();
            }
            if !eff_cfg.offline && eff_mvn.offline {
                eff_cfg.offline = true;
            }
            let mvn_exe = crate::maven::resolve_mvn_for(&cwd_full, &root, &eff_settings)?;
            let main_cmd = build_maven_command(
                &eff_cfg,
                &mvn_exe,
                if joined_jvm.is_empty() { None } else { Some(&joined_jvm) },
            );
            let pre_cmds = if eff_cfg.resolve_workspace_artifacts && !workspace_deps.is_empty() {
                build_workspace_preinstall_cmds(
                    &root,
                    &eff_cfg,
                    &mvn_exe,
                    &all_modules,
                    &workspace_deps,
                )
            } else {
                Vec::new()
            };
            if pre_cmds.is_empty() {
                main_cmd
            } else {
                let mut chain = pre_cmds;
                chain.push(main_cmd);
                chain.join(" && ")
            }
        } else {
            let raw = cfg.command.trim().to_string();
            if !joined_jvm.is_empty() && raw.to_ascii_lowercase().starts_with("java ") {
                format!("java {} {}", joined_jvm, raw[5..].trim_start())
            } else {
                if !joined_jvm.is_empty() {
                    env.retain(|(k, _)| !k.eq_ignore_ascii_case("JAVA_TOOL_OPTIONS"));
                    env.push(("JAVA_TOOL_OPTIONS".into(), joined_jvm.clone()));
                }
                raw
            }
        };

        if final_cmd.trim().is_empty() {
            return Err("运行命令不能为空".into());
        }
        if let Some(why) = agent::is_dangerous(&final_cmd) {
            return Err(format!("已拦截危险命令（{}）：{}", why, final_cmd));
        }

        Ok((
            cfg,
            cwd_full,
            env,
            final_cmd,
            use_jrebel,
            jrebel_agent,
            debug_port,
            workspace_deps,
        ))
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))??;

    let (cfg, cwd_full, env, final_cmd, use_jrebel, jrebel_agent, debug_port, workspace_deps) = prep;
    let ready_pattern = infer_ready_pattern(&cfg);
    let background = infer_background(&cfg);
    let (run_id, pid) =
        agent::spawn_streaming_detached(app, final_cmd.clone(), cwd_full, env);

    Ok(RunConfigExecResult {
        id: run_id,
        pid,
        command: final_cmd,
        mode,
        jrebel_active: use_jrebel,
        jrebel_agent,
        debug_port,
        ready_pattern,
        working_dir: cfg.working_dir,
        label: cfg.name,
        background,
        workspace_deps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_ws() -> PathBuf {
        let d = std::env::temp_dir().join(format!("easyide-rc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn jdwp_arg_handles_jdk8_and_jdk17() {
        assert!(jdwp_arg_for_jdk(5005, "1.8.0_312").ends_with("address=5005"));
        assert!(jdwp_arg_for_jdk(5005, "17.0.9").ends_with("address=*:5005"));
        assert!(jdwp_arg_for_jdk(8000, "").ends_with("address=*:8000"));
    }

    #[test]
    fn debug_port_avoids_an_occupied_listener() {
        let occupied = std::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = occupied.local_addr().unwrap().port();
        let selected = available_debug_port(port).unwrap();
        assert_ne!(selected, port);
        assert!(std::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, selected)).is_ok());
    }

    #[test]
    fn build_maven_command_formats_profiles_properties_and_flags() {
        let mut props = HashMap::new();
        props.insert("maven.tomcat.port".into(), "8090".into());
        props.insert("env.mode".into(), "dev local".into());
        let cfg = RunConfig {
            command: "tomcat7:run".into(),
            profiles: "dev -test".into(),
            skip_tests: true,
            offline: true,
            properties: props,
            maven_args: "-U".into(),
            ..RunConfig::default()
        };
        let cmd = build_maven_command(&cfg, "mvn", None);
        assert_eq!(
            cmd,
            "mvn tomcat7:run -Pdev,-test -DskipTests -o -Denv.mode=\"dev local\" -Dmaven.tomcat.port=8090 -U"
        );
    }

    #[test]
    fn build_maven_command_emits_settings_and_local_repo_without_duplicates() {
        let cfg = RunConfig {
            command: "tomcat7:run".into(),
            maven_settings: r"D:\env\maven\conf\settings.xml".into(),
            maven_repo_local: r"D:\my repo".into(),
            skip_tests: false,
            ..RunConfig::default()
        };
        let cmd = build_maven_command(&cfg, "mvn", None);
        assert_eq!(
            cmd,
            r#"mvn tomcat7:run -s D:\env\maven\conf\settings.xml -Dmaven.repo.local="D:\my repo""#
        );
        // 若 maven_args 已手工传了 -s 与 maven.repo.local，则不重复拼接
        let cfg_dup = RunConfig {
            maven_args: r"-s C:\alt\settings.xml -Dmaven.repo.local=C:\alt-repo".into(),
            ..cfg
        };
        let cmd2 = build_maven_command(&cfg_dup, "mvn", None);
        assert_eq!(
            cmd2,
            r"mvn tomcat7:run -s C:\alt\settings.xml -Dmaven.repo.local=C:\alt-repo"
        );
    }

    #[test]
    fn parse_idea_maven_run_configuration_xml() {
        let xml = r#"
        <component name="ProjectRunConfigurationManager">
          <configuration default="false" name="EpointWXPS [tomcat7:run]" type="MavenRunConfiguration" factoryName="Maven">
            <MavenSettings>
              <option name="myRunnerParameters">
                <MavenRunnerParameters>
                  <option name="profilesMap">
                    <map>
                      <entry key="dev" value="true" />
                      <entry key="test" value="false" />
                    </map>
                  </option>
                  <option name="resolveToWorkspace" value="true" />
                  <option name="workingDirPath" value="$PROJECT_DIR$/EpointWXPS" />
                  <option name="goals">
                    <list>
                      <option value="tomcat7:run" />
                    </list>
                  </option>
                </MavenRunnerParameters>
              </option>
              <option name="myRunnerSettings">
                <MavenRunnerSettings>
                  <option name="vmOptions" value="-Xmx2048m" />
                  <option name="skipTests" value="true" />
                  <option name="mavenProperties">
                    <map>
                      <entry key="maven.tomcat.port" value="8080" />
                    </map>
                  </option>
                </MavenRunnerSettings>
              </option>
            </MavenSettings>
          </configuration>
        </component>
        "#;
        let list = parse_idea_run_xml(xml, "code", None);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "EpointWXPS [tomcat7:run]");
        assert_eq!(list[0].working_dir, "code/EpointWXPS");
        assert_eq!(list[0].command, "tomcat7:run");
        assert_eq!(list[0].profiles, "dev -test");
        assert_eq!(list[0].vm_options, "-Xmx2048m");
        assert!(list[0].resolve_workspace_artifacts);
        assert_eq!(
            list[0].properties.get("maven.tomcat.port").map(String::as_str),
            Some("8080")
        );
    }

    #[test]
    fn rebel_xml_includes_classes_deps_and_webapp() {
        let tmp = tmp_ws();
        let web_mod = tmp.join("web");
        let core_mod = tmp.join("core");
        std::fs::create_dir_all(web_mod.join("src").join("main").join("webapp")).unwrap();
        std::fs::create_dir_all(&core_mod).unwrap();
        let xml = build_rebel_xml_content(&web_mod, &[core_mod]);
        assert!(xml.contains("web/target/classes"));
        assert!(xml.contains("core/target/classes"));
        assert!(xml.contains("src/main/webapp"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scans_multi_package_workspace_and_resolves_transitive_deps() {
        let root = tmp_ws();
        // 模拟无根 pom.xml 的多包嵌套项目：code/common + code/service + code/epoint-web
        let common = root.join("code").join("common");
        let svc = root.join("code").join("service");
        let web = root.join("code").join("epoint-web");
        std::fs::create_dir_all(&common).unwrap();
        std::fs::create_dir_all(&svc).unwrap();
        std::fs::create_dir_all(web.join("src").join("main").join("webapp")).unwrap();

        std::fs::write(
            common.join("pom.xml"),
            r#"<project><groupId>com.epoint</groupId><artifactId>epoint-common</artifactId><version>1.0</version></project>"#,
        )
        .unwrap();
        std::fs::write(
            svc.join("pom.xml"),
            r#"<project><groupId>com.epoint</groupId><artifactId>epoint-service</artifactId><version>1.0</version>
               <dependencies><dependency><groupId>com.epoint</groupId><artifactId>epoint-common</artifactId></dependency></dependencies>
               </project>"#,
        )
        .unwrap();
        std::fs::write(
            web.join("pom.xml"),
            r#"<project><groupId>com.epoint</groupId><artifactId>EpointWXPS</artifactId><version>1.0</version>
               <packaging>war</packaging>
               <profiles><profile><id>dev</id></profile><profile><id>prod</id></profile></profiles>
               <dependencies><dependency><groupId>com.epoint</groupId><artifactId>epoint-service</artifactId></dependency></dependencies>
               <build><plugins><plugin><artifactId>tomcat7-maven-plugin</artifactId></plugin></plugins></build>
               </project>"#,
        )
        .unwrap();

        let mods = scan_workspace_modules_inner(&root);
        assert_eq!(mods.len(), 3);
        // 可运行的 war/tomcat7 模块排最前
        assert_eq!(mods[0].artifact_id, "EpointWXPS");
        assert_eq!(mods[0].rel_path, "code/epoint-web");
        assert_eq!(mods[0].suggested_goal, "tomcat7:run");
        assert_eq!(mods[0].profiles, vec!["dev".to_string(), "prod".to_string()]);
        // 传递依赖按拓扑顺序：common 先于 service
        assert_eq!(
            mods[0].workspace_deps,
            vec!["code/common".to_string(), "code/service".to_string()]
        );

        // 同时验证 pom::scan_module_tree 也能在无根 pom.xml 时扫描到多包模块
        let tree = pom::scan_module_tree(&root);
        assert_eq!(tree.len(), 3);

        let _ = std::fs::remove_dir_all(&root);
    }
}
