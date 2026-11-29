//! 文件树右键「构建命令」：按项目结构探测构建体系（Maven / Gradle / npm），
//! 生成常用目标菜单供用户手动执行，也支持自定义目标参数。
//!
//! 与 AI 执行命令的区别：这里是用户点菜单发起（用户即批准），无需确认门；
//! 但仍过危险命令硬拦截，目标参数走字符白名单（命令经 cmd 拼接执行，
//! shell 元字符一律拒绝），可执行路径复用 toolchain 的格式校验（防 os error 193）。

use crate::commands::agent::spawn_streaming_detached_argv;
use crate::config;
use crate::maven;
use crate::state::AppState;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, State};

/// 右键目标处探测到的一个构建模块
#[derive(serde::Serialize, Clone, Debug)]
pub struct BuildTarget {
    /// "maven" | "gradle" | "npm"
    pub kind: String,
    /// 模块目录（工作区相对路径，"" = 工作区根）
    pub dir: String,
    /// 构建文件相对路径（菜单副标题）
    pub file: String,
    /// 模块显示名（目录名；根模块为空串，前端回落「工作区根」）
    pub name: String,
    /// npm scripts 名（仅 npm；已过滤不安全字符，maven/gradle 为空）
    pub scripts: Vec<String>,
    /// npm 包管理器 npm | pnpm | yarn（按 lockfile 判定；仅 npm）
    pub pm: String,
}

#[derive(serde::Deserialize)]
pub struct BuildRunArgs {
    /// "maven" | "gradle" | "npm"
    pub kind: String,
    /// 模块目录（工作区相对路径，"" = 根）
    pub dir: String,
    /// 目标参数（如 `install -DskipTests`；npm 非自定义时为 script 名）
    pub goal: String,
    /// true = 用户自由输入（与预置目标同一套字符白名单）
    pub custom: bool,
}

#[derive(serde::Serialize)]
pub struct BuildRunResult {
    pub id: u32,
    pub pid: u32,
    /// 实际执行的命令（控制台展示用，可直接粘回终端）
    pub command: String,
}

/// 沿路径链向上最多收集的 maven 目标数（多层父子聚合够用即可，防菜单过长）
const MAX_MAVEN_TARGETS: usize = 4;

// ---------------- 探测 ----------------

/// 从右键目标（文件/目录/空白=根）出发，沿目录链向上探测构建体系：
/// pom.xml → maven（最近优先，沿链至多 4 层）；build.gradle(.kts) → gradle（只取最近）；
/// package.json → npm（只取最近，附 scripts 与包管理器）。
#[tauri::command]
pub fn build_detect(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<Vec<BuildTarget>, String> {
    let root = super::recipe_cmd::vault_root(&state)?;
    let abs = normalize_inside(&root, path.as_deref().unwrap_or(""))?;
    let start = if abs.is_dir() {
        abs
    } else {
        abs.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone())
    };

    let mut out: Vec<BuildTarget> = Vec::new();
    let mut maven_count = 0usize;
    let mut dir = start.as_path();
    loop {
        let rel = rel_of(&root, dir);
        if maven_count < MAX_MAVEN_TARGETS && dir.join("pom.xml").is_file() {
            maven_count += 1;
            out.push(BuildTarget {
                kind: "maven".into(),
                dir: rel.clone(),
                file: join_rel(&rel, "pom.xml"),
                name: dir_name(dir),
                scripts: Vec::new(),
                pm: String::new(),
            });
        }
        if !out.iter().any(|t| t.kind == "gradle") {
            let gradle_file = if dir.join("build.gradle.kts").is_file() {
                Some("build.gradle.kts")
            } else if dir.join("build.gradle").is_file() {
                Some("build.gradle")
            } else {
                None
            };
            if let Some(f) = gradle_file {
                out.push(BuildTarget {
                    kind: "gradle".into(),
                    dir: rel.clone(),
                    file: join_rel(&rel, f),
                    name: dir_name(dir),
                    scripts: Vec::new(),
                    pm: String::new(),
                });
            }
        }
        if !out.iter().any(|t| t.kind == "npm") && dir.join("package.json").is_file() {
            out.push(BuildTarget {
                kind: "npm".into(),
                dir: rel.clone(),
                file: join_rel(&rel, "package.json"),
                name: dir_name(dir),
                scripts: npm_scripts(dir),
                pm: npm_pm(dir),
            });
        }
        if dir == root.as_path() {
            break;
        }
        match dir.parent() {
            Some(p) if p.starts_with(&root) => dir = p,
            _ => break,
        }
    }
    Ok(out)
}

/// package.json 的 scripts 名（只留单 token 且无 shell 元字符的，按名排序）
fn npm_scripts(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut names: Vec<String> = v
        .get("scripts")
        .and_then(|s| s.as_object())
        .map(|m| m.keys().filter(|k| safe_token(k)).cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// 包管理器按 lockfile 判定：pnpm-lock.yaml → pnpm，yarn.lock → yarn，其余 npm
fn npm_pm(dir: &Path) -> String {
    if dir.join("pnpm-lock.yaml").is_file() || dir.join("pnpm-workspace.yaml").is_file() {
        "pnpm".into()
    } else if dir.join("yarn.lock").is_file() {
        "yarn".into()
    } else {
        "npm".into()
    }
}

// ---------------- 执行 ----------------

/// 执行一条构建目标：解析工具可执行 → 拼 argv → 危险命令硬拦截 → spawn（立即返回）。
/// 工作目录恒为工作区根，模块用工具自身的目录参数定位（mvn -f / gradle -p / npm --prefix），
/// 这样路径含空格也不会碎。
#[tauri::command]
pub async fn build_goal_run(
    app: AppHandle,
    state: State<'_, AppState>,
    args: BuildRunArgs,
) -> Result<BuildRunResult, String> {
    let root = super::recipe_cmd::vault_root(&state)?;
    let module_abs = normalize_inside(&root, &args.dir)?;
    if !module_abs.is_dir() {
        return Err(format!("模块目录不存在：{}", args.dir));
    }
    let module_rel = rel_of(&root, &module_abs);

    // 设置、工作区工具链环境（含 .idea JDK 与全局 JVM 内存）与生效 Maven 配置一次加载
    let bg_app = app.clone();
    let root_bg = root.clone();
    let is_maven = args.kind == "maven";
    let (settings, env, eff_mvn) = tauri::async_runtime::spawn_blocking(move || {
        let settings = crate::config::load_settings(&bg_app);
        let env = crate::toolchain::build_env_for_workspace(&settings, Some(&root_bg));
        let eff_mvn = if is_maven {
            maven::resolve_effective_maven(&root_bg, &settings)
        } else {
            maven::EffectiveMavenConfig::default()
        };
        (settings, env, eff_mvn)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?;

    let (exe, mut prefix_args) = match args.kind.as_str() {
        "maven" => {
            let mvn = resolve_maven(&module_abs, &root, &settings)?;
            let pom = join_rel(&module_rel, "pom.xml");
            if !module_abs.join("pom.xml").is_file() {
                return Err(format!("{} 下没有 pom.xml", module_rel));
            }
            (mvn, vec!["-f".to_string(), pom])
        }
        "gradle" => {
            let gradle = resolve_gradle(&module_abs, &root);
            if gradle == "gradle" && !module_abs.join("settings.gradle").is_file()
                && !module_abs.join("settings.gradle.kts").is_file()
                && !module_abs.join("build.gradle").is_file()
                && !module_abs.join("build.gradle.kts").is_file()
            {
                return Err("未找到 gradlew 与 Gradle 构建文件".to_string());
            }
            // 根模块即工作目录本身，免 -p；子模块用 -p 定位
            let p = if module_rel.is_empty() {
                Vec::new()
            } else {
                vec!["-p".to_string(), module_rel.clone()]
            };
            (gradle, p)
        }
        "npm" => {
            let pm = npm_pm(&module_abs);
            let p = if module_rel.is_empty() {
                Vec::new()
            } else {
                let flag = match pm.as_str() {
                    "pnpm" => "--dir",
                    "yarn" => "--cwd",
                    _ => "--prefix",
                };
                vec![flag.to_string(), module_rel.clone()]
            };
            (pm, p)
        }
        other => return Err(format!("未知构建体系：{}", other)),
    };

    // 目标参数：npm 预置目标是 script 名（run <script>）；其余为空格分隔的工具参数
    let goal_args: Vec<String> = if args.kind == "npm" && !args.custom {
        if !safe_token(&args.goal) {
            return Err("非法的 script 名".to_string());
        }
        vec!["run".to_string(), args.goal.clone()]
    } else {
        if !safe_args(&args.goal) {
            return Err("目标参数含不允许的字符（仅限字母数字与 - _ . : = / , + @ * [ ] 空格）".to_string());
        }
        args.goal.split_whitespace().map(String::from).collect()
    };
    if goal_args.is_empty() {
        return Err("目标参数为空".to_string());
    }

    // Maven 自动继承「项目 .idea → 全局设置」中的 settings.xml / 本地仓库 / 离线 / 跳过测试 / 并行线程
    if is_maven {
        if !maven::has_settings_flag(&goal_args)
            && !eff_mvn.settings_file.is_empty()
            && Path::new(&eff_mvn.settings_file).is_file()
        {
            prefix_args.push("-s".to_string());
            prefix_args.push(eff_mvn.settings_file);
        }
        if !maven::has_repo_local_flag(&goal_args) && !eff_mvn.local_repository.is_empty() {
            prefix_args.push(format!("-Dmaven.repo.local={}", eff_mvn.local_repository));
        }
        if eff_mvn.offline
            && !goal_args.iter().any(|a| a == "-o" || a == "--offline")
        {
            prefix_args.push("-o".to_string());
        }
        let is_test_goal = goal_args.iter().any(|a| a == "test" || a.ends_with(":test"));
        let is_dep_goal = goal_args.iter().any(|a| a.starts_with("dependency:"));
        if eff_mvn.skip_tests
            && !is_test_goal
            && !is_dep_goal
            && !goal_args.iter().any(|a| a.contains("skipTests"))
        {
            prefix_args.push("-DskipTests".to_string());
        }
        let supports_threads = goal_args.iter().any(|a| {
            matches!(
                a.as_str(),
                "compile" | "test-compile" | "package" | "install" | "verify"
            )
        }) && !goal_args.iter().any(|a| a.contains(":run") || a.starts_with("dependency:"));
        if !eff_mvn.threads.is_empty()
            && supports_threads
            && !goal_args
                .iter()
                .any(|a| a == "-T" || a == "--threads" || a.starts_with("-T"))
        {
            prefix_args.push("-T".to_string());
            prefix_args.push(eff_mvn.threads);
        }
    }

    let mut argv = prefix_args;
    argv.extend(goal_args);
    let display = display_command(&exe, &argv);
    if let Some(why) = crate::commands::agent::is_dangerous(&display) {
        return Err(format!("已拦截危险命令（{}）：{}", why, display));
    }

    let (id, pid) = spawn_streaming_detached_argv(app, exe, argv, root, env);
    Ok(BuildRunResult { id, pid, command: display })
}

// ---------------- IDEA 小锤子：前后端免重启快速构建辅助 ----------------

#[derive(serde::Serialize, Clone, Debug)]
pub struct HotSyncResult {
    /// 同步到已展开 webapp 目录的前端静态资源文件数（html/js/css/jsp 等）
    pub webapp_files: usize,
    /// 同步到 WEB-INF/classes 的编译产物（.class / 资源文件）数
    pub class_files: usize,
    /// 命中的目标展开目录（工作区相对路径）
    pub targets: Vec<String>,
}

/// 递归增量拷贝：仅拷贝目标不存在或源文件修改时间更新的文件（跳过 excluded 子目录名）
fn sync_dir_newer(src: &Path, dst: &Path, skip_subpaths: &[&str], rel_prefix: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(src) else {
        return 0;
    };
    let mut copied = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let child_rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        if skip_subpaths.iter().any(|s| child_rel.eq_ignore_ascii_case(s)) {
            continue;
        }
        let s_path = entry.path();
        let d_path = dst.join(&name);
        let Ok(s_meta) = entry.metadata() else {
            continue;
        };
        if s_meta.is_dir() {
            copied += sync_dir_newer(&s_path, &d_path, skip_subpaths, &child_rel);
        } else if s_meta.is_file() {
            let need = match std::fs::metadata(&d_path) {
                Ok(d_meta) => {
                    let sm = s_meta.modified().ok();
                    let dm = d_meta.modified().ok();
                    sm.is_none() || dm.is_none() || sm > dm || s_meta.len() != d_meta.len()
                }
                Err(_) => true,
            };
            if need {
                if let Some(p) = d_path.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                if std::fs::copy(&s_path, &d_path).is_ok() {
                    copied += 1;
                }
            }
        }
    }
    copied
}

/// 在模块的 `target/` 下寻找已展开的 WAR / Webapp 目录（含 `WEB-INF` 子目录）
fn find_exploded_webapp_dirs(module_dir: &Path) -> Vec<PathBuf> {
    let target = module_dir.join("target");
    let Ok(entries) = std::fs::read_dir(&target) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("WEB-INF").is_dir() {
            out.push(p);
        }
    }
    out
}

/// 快速热同步：把 `src/main/webapp` 静态前端文件与 `target/classes` 编译产物同步到已展开 WAR 目录，
/// 配合 Tomcat / JRebel / DevTools 无需重启服务即可直接生效。
#[tauri::command]
pub async fn quick_sync_hot_assets(
    state: State<'_, AppState>,
    module_dirs: Option<Vec<String>>,
    include_classes: Option<bool>,
) -> Result<HotSyncResult, String> {
    let root = super::recipe_cmd::vault_root(&state)?;
    let sync_classes = include_classes.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dirs) = module_dirs {
            for rel in dirs {
                if let Ok(abs) = normalize_inside(&root, &rel) {
                    if abs.is_dir() && !candidates.contains(&abs) {
                        candidates.push(abs);
                    }
                }
            }
        }
        if candidates.is_empty() {
            // 自动扫描工作区（至多 4 层）包含 src/main/webapp 或 pom.xml 的模块
            for entry in walkdir::WalkDir::new(&root)
                .max_depth(4)
                .into_iter()
                .filter_entry(|e| {
                    let n = e.file_name().to_string_lossy();
                    !matches!(
                        n.as_ref(),
                        "target" | "node_modules" | "dist" | "build" | ".git" | ".svn" | ".easyide" | ".idea"
                    )
                })
                .flatten()
            {
                if entry.file_type().is_dir()
                    && (entry.path().join("src").join("main").join("webapp").is_dir()
                        || entry.path().join("target").join("classes").is_dir())
                {
                    candidates.push(entry.path().to_path_buf());
                }
            }
        }

        let mut webapp_files = 0usize;
        let mut class_files = 0usize;
        let mut targets = Vec::new();
        for mod_dir in candidates {
            let exploded_list = find_exploded_webapp_dirs(&mod_dir);
            if exploded_list.is_empty() {
                continue;
            }
            let webapp_src = mod_dir.join("src").join("main").join("webapp");
            let classes_src = mod_dir.join("target").join("classes");
            for exp in exploded_list {
                let mut touched = false;
                if webapp_src.is_dir() {
                    let n = sync_dir_newer(&webapp_src, &exp, &["WEB-INF/classes", "WEB-INF/lib"], "");
                    if n > 0 {
                        webapp_files += n;
                        touched = true;
                    }
                }
                if sync_classes && classes_src.is_dir() {
                    let dst_cls = exp.join("WEB-INF").join("classes");
                    if dst_cls.is_dir() {
                        let n = sync_dir_newer(&classes_src, &dst_cls, &[], "");
                        if n > 0 {
                            class_files += n;
                            touched = true;
                        }
                    }
                }
                if touched {
                    targets.push(rel_of(&root, &exp));
                }
            }
        }
        Ok(HotSyncResult {
            webapp_files,
            class_files,
            targets,
        })
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

/// 扫描工作区中的前端构建目标（package.json 含 build 脚本，深度 ≤ 3，排除 node_modules/target/dist）
#[tauri::command]
pub async fn build_list_frontend_targets(
    state: State<'_, AppState>,
) -> Result<Vec<BuildTarget>, String> {
    let root = super::recipe_cmd::vault_root(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for entry in walkdir::WalkDir::new(&root)
            .max_depth(3)
            .into_iter()
            .filter_entry(|e| {
                let n = e.file_name().to_string_lossy();
                !matches!(
                    n.as_ref(),
                    "node_modules" | "target" | "dist" | "build" | ".git" | ".svn" | ".easyide" | ".idea"
                )
            })
            .flatten()
        {
            if entry.file_type().is_file() && entry.file_name() == "package.json" {
                let Some(dir) = entry.path().parent() else { continue };
                let scripts = npm_scripts(dir);
                if scripts.iter().any(|s| s == "build" || s.starts_with("build:")) {
                    let rel = rel_of(&root, dir);
                    out.push(BuildTarget {
                        kind: "npm".into(),
                        dir: rel.clone(),
                        file: join_rel(&rel, "package.json"),
                        name: dir_name(dir),
                        scripts,
                        pm: npm_pm(dir),
                    });
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| format!("后台任务异常：{}", e))?
}

// ---------------- 工具解析 ----------------

/// Maven 可执行：模块目录 wrapper → 工作区根 wrapper → settings/自动探测链（resolve_mvn）。
/// 项目自带 mvnw.cmd 是「真理源」，优先级高于一切外部安装。
fn resolve_maven(
    module: &Path,
    root: &Path,
    settings: &config::AppSettings,
) -> Result<String, String> {
    let windows = cfg!(target_os = "windows");
    for dir in [module, root] {
        if let (Some(w), _) = maven::resolve_wrapper(dir, windows) {
            return Ok(w.to_string_lossy().to_string());
        }
    }
    maven::resolve_mvn(root, settings)
}

/// Gradle 可执行：模块目录 → 工作区根的 gradlew.cmd/.bat/.exe；都没有则回落裸名 gradle
/// （经设置页/系统 PATH 解析，找不到时控制台报「不是内部或外部命令」可见可查）。
fn resolve_gradle(module: &Path, root: &Path) -> String {
    let windows = cfg!(target_os = "windows");
    let names: &[&str] = if windows {
        &["gradlew.cmd", "gradlew.bat", "gradlew.exe"]
    } else {
        &["gradlew"]
    };
    for dir in [module, root] {
        for name in names {
            let w = dir.join(name);
            if w.is_file() {
                return w.to_string_lossy().to_string();
            }
        }
    }
    "gradle".to_string()
}

// ---------------- 路径与安全 ----------------

/// 相对路径 → 工作区内绝对路径；含 `..` 逃逸或越界直接拒绝
fn normalize_inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            _ => return Err(format!("非法路径：{}", rel)),
        }
    }
    Ok(out)
}

/// 绝对路径 → 工作区相对路径（`/` 分隔，根返回空串）
fn rel_of(root: &Path, abs: &Path) -> String {
    abs.strip_prefix(root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

fn join_rel(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_string()
    } else {
        format!("{}/{}", rel, name)
    }
}

fn dir_name(dir: &Path) -> String {
    dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// 单 token 安全字符（script 名 / 模块名等不含空白与 shell 元字符）
fn safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '+' | '@' | '#')
        })
}

/// 目标参数字符白名单：字母数字与常用构建参数符号。
/// 拒绝 cmd 元字符（& | < > ^ ( ) % ! " ' ;）与换行 —— 命令经 cmd /C 拼接执行，
/// 这些字符任一进串就是命令注入。
fn safe_args(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 400
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, ' ' | '-' | '_' | '.' | ':' | '=' | '/' | ',' | '+' | '@' | '*' | '[' | ']')
        })
}

/// 控制台展示命令：带空格的段加引号（可直接粘回终端手敲）
fn display_command(exe: &str, args: &[String]) -> String {
    let mut parts = vec![quote_display(exe)];
    parts.extend(args.iter().map(|a| quote_display(a)));
    parts.join(" ")
}

fn quote_display(s: &str) -> String {
    if s.contains(' ') {
        format!("\"{}\"", s)
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_args_rejects_shell_metachars() {
        assert!(safe_args("install -DskipTests"));
        assert!(safe_args("dependency:tree -pl a,b"));
        assert!(safe_args(":module:build --stacktrace"));
        assert!(!safe_args("install & del /f"));
        assert!(!safe_args("run | more"));
        assert!(!safe_args("a && b"));
        assert!(!safe_args("x > out.txt"));
        assert!(!safe_args("echo %PATH%"));
        assert!(!safe_args("a\"b"));
        assert!(!safe_args(""));
    }

    #[test]
    fn safe_token_single_word_only() {
        assert!(safe_token("dev"));
        assert!(safe_token("build:prod"));
        assert!(!safe_token("run dev"));
        assert!(!safe_token("a&b"));
        assert!(!safe_token(""));
    }

    #[test]
    fn normalize_inside_blocks_escape() {
        let root = Path::new("E:/ws");
        assert_eq!(normalize_inside(root, "a/b").unwrap(), root.join("a").join("b"));
        assert_eq!(normalize_inside(root, "").unwrap(), root.to_path_buf());
        assert!(normalize_inside(root, "../x").is_err());
        assert!(normalize_inside(root, "a/../..").is_err());
    }

    #[test]
    fn rel_of_and_join_rel() {
        let root = Path::new("E:/ws");
        assert_eq!(rel_of(root, &root.join("code").join("m")), "code/m");
        assert_eq!(rel_of(root, root), "");
        assert_eq!(join_rel("", "pom.xml"), "pom.xml");
        assert_eq!(join_rel("code/m", "pom.xml"), "code/m/pom.xml");
    }

    #[test]
    fn display_quotes_spaced_segments() {
        let exe = r"C:\maven home\bin\mvn.cmd".to_string();
        let args = vec!["-f".to_string(), "a b/pom.xml".to_string(), "install".to_string()];
        assert_eq!(
            display_command(&exe, &args),
            "\"C:\\maven home\\bin\\mvn.cmd\" -f \"a b/pom.xml\" install"
        );
    }

    #[test]
    fn sync_dir_newer_copies_changed_and_skips_protected() {
        let base = std::env::temp_dir().join(format!("easyide-hotsync-{}", uuid::Uuid::new_v4()));
        let src = base.join("src");
        let dst = base.join("dst");
        std::fs::create_dir_all(src.join("js")).unwrap();
        std::fs::create_dir_all(src.join("WEB-INF/lib")).unwrap();
        std::fs::write(src.join("js/app.js"), "console.log(1);").unwrap();
        std::fs::write(src.join("WEB-INF/lib/a.jar"), "jar").unwrap();

        let n1 = sync_dir_newer(&src, &dst, &["WEB-INF/lib"], "");
        assert_eq!(n1, 1);
        assert!(dst.join("js/app.js").is_file());
        assert!(!dst.join("WEB-INF/lib/a.jar").exists());

        // 未变更再次同步应拷贝 0 个文件
        let n2 = sync_dir_newer(&src, &dst, &["WEB-INF/lib"], "");
        assert_eq!(n2, 0);

        std::fs::remove_dir_all(&base).ok();
    }
}
