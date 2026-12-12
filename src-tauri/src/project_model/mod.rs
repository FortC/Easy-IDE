//! 项目模型探测（V2-P0，见《改造报告与方案V2.md》4.1）：
//! 打开工作区时探测项目类型/模块/任务槽，供配方卡预填与指纹文件选择。
//! 限制目录深度、条目数与文件大小，按工作区快照生成模块任务。

use regex::Regex;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

#[derive(serde::Serialize, Clone, Debug, Default)]
pub struct ProjectModule {
    pub name: String,
    /// 相对根目录的模块路径（根模块为 ""）
    pub path: String,
    /// maven-spring-boot | maven | gradle | node | cargo | go | python | cmake | make
    pub kind: String,
    pub entry: String,
    pub port: u16,
    pub framework: String,
    pub local_packages: Vec<String>,
    pub role: String,
}

#[derive(serde::Serialize, Clone, Debug, Default)]
pub struct ProjectTask {
    /// run | build | test | deps | clean（debug 由 run 的调试变体承担）
    pub action: String,
    pub module: String,
    pub kind: String,
    /// 探测建议命令（空 = 无法确定，交给 AI 推理）
    pub suggest: String,
}

#[derive(serde::Serialize, Clone, Debug, Default)]
pub struct ProjectModel {
    /// maven-single | maven-multi | gradle | npm | pnpm | yarn | pip | poetry | uv | cargo | go | cmake | mixed | unknown
    pub r#type: String,
    pub languages: Vec<String>,
    pub modules: Vec<ProjectModule>,
    pub tasks: Vec<ProjectTask>,
    /// 指纹文件（构建文件相对路径），配方强指纹从这里取
    pub fingerprint_files: Vec<String>,
    /// 动作 → 首选建议命令（无建议的动作不出现）
    pub suggests: HashMap<String, String>,
    pub detected_at: String,
    pub truncated: bool,
}

impl ProjectModel {
    /// 该动作的首选建议命令（第一个非空 suggest）
    pub fn best_suggest(&self, action: &str) -> String {
        self.tasks
            .iter()
            .find(|t| t.action == action && !t.suggest.is_empty())
            .map(|t| t.suggest.clone())
            .unwrap_or_default()
    }
}

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".git",
    ".svn",
    ".easyide",
    ".idea",
    ".vscode",
    "vendor",
    "venv",
    ".venv",
    "__pycache__",
    "out",
    "bin",
    "obj",
];

const BUILD_FILES: &[&str] = &[
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "package.json",
    "Cargo.toml",
    "go.mod",
    "go.work",
    "pnpm-workspace.yaml",
    "uv.lock",
    "poetry.lock",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "CMakeLists.txt",
    "Makefile",
];

/// 探测项目模型
pub fn detect(root: &Path) -> ProjectModel {
    let mut model = ProjectModel {
        detected_at: chrono::Local::now().to_rfc3339(),
        ..Default::default()
    };

    let mut modules = scan_workspace(root, &mut model);
    modules.sort_by(|a, b| a.path.cmp(&b.path));
    model.r#type = classify_type(root, &modules);

    // 只暴露当前工作区中能匹配到包名的依赖。
    let names: HashSet<String> = modules
        .iter()
        .filter(|m| m.kind == "node" && !m.entry.is_empty())
        .map(|m| m.entry.clone())
        .collect();
    for m in &mut modules {
        m.local_packages
            .retain(|name| names.contains(name) && name != &m.entry);
        let dir = if m.path.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&m.path)
        };
        model.tasks.extend(tasks_for(m, &dir, root));
    }

    // 动作 → 建议命令映射（配方卡预填用）
    for action in ["run", "build", "test", "deps", "clean"] {
        let s = model.best_suggest(action);
        if !s.is_empty() {
            model.suggests.insert(action.to_string(), s);
        }
    }
    model.modules = modules;
    model
}

/// 广度优先，同一遍目录枚举收集构建文件、语言和服务入口。
/// 先处理浅层目录，仓库很大时明确通知界面扫描已截断。
fn scan_workspace(root: &Path, model: &mut ProjectModel) -> Vec<ProjectModule> {
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    let mut visited = HashSet::new();
    let mut modules = Vec::new();
    let mut languages = HashMap::new();
    let mut entries_left = 30_000usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if visited.len() >= 1500 || entries_left == 0 || modules.len() >= 256 {
            model.truncated = true;
            break;
        }
        if !visited.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files = HashSet::new();
        let mut children = Vec::new();
        for entry in entries.flatten() {
            if entries_left == 0 {
                model.truncated = true;
                break;
            }
            entries_left -= 1;
            let Ok(ty) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if ty.is_dir() {
                if name.starts_with('.') || SKIP_DIRS.contains(&name.to_ascii_lowercase().as_str())
                {
                    continue;
                }
                if depth < 6 {
                    children.push(entry.path());
                }
            } else if ty.is_file() {
                if BUILD_FILES.contains(&name.as_str()) {
                    model.fingerprint_files.push(path_rel(root, &entry.path()));
                }
                if let Some((_, ext)) = name.rsplit_once('.') {
                    if let Some(lang) = extension_language(ext) {
                        *languages.entry(lang).or_insert(0usize) += 1;
                    }
                }
                files.insert(name);
            }
        }
        children.sort();
        queue.extend(children.into_iter().map(|child| (child, depth + 1)));
        let has = |file: &str| files.contains(file);
        // 显式 Maven 子模块也可位于更深的目录，禁止越过工作区。
        if has("pom.xml") {
            if let Some(pom) = read(dir.join("pom.xml")) {
                static MODULE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
                let re =
                    MODULE.get_or_init(|| Regex::new(r"<module>\s*([^<]+?)\s*</module>").unwrap());
                for cap in re.captures_iter(&pom).take(256) {
                    if let Ok(child) = crate::state::safe_join(&dir, cap[1].trim()) {
                        if depth < 16
                            && child.join("pom.xml").is_file()
                            && !visited.contains(&child)
                        {
                            queue.push_front((child, depth + 1));
                        }
                    }
                }
            }
        }
        let path = path_rel(root, &dir);
        let go_entry = has("main.go")
            && read(dir.join("main.go"))
                .is_some_and(|src| src.lines().any(|line| line.trim() == "package main"));
        let python_parent = dir
            .parent()
            .filter(|parent| parent.starts_with(root))
            .is_some_and(|parent| {
                dir.ends_with("app")
                    && has("main.py")
                    && modules.iter().any(|m: &ProjectModule| {
                        m.kind == "python"
                            && m.path == path_rel(root, parent)
                            && m.entry == "app/main.py"
                    })
            });
        let markers = [
            ("maven", has("pom.xml")),
            ("gradle", has("build.gradle") || has("build.gradle.kts")),
            ("node", has("package.json")),
            ("cargo", has("Cargo.toml")),
            ("go", has("go.mod") || go_entry),
            (
                "python",
                has("pyproject.toml")
                    || has("requirements.txt")
                    || has("setup.py")
                    || has("manage.py")
                    || (has("main.py") && !python_parent)
                    || has("app.py"),
            ),
            ("cmake", has("CMakeLists.txt")),
            ("make", has("Makefile") && !has("CMakeLists.txt")),
        ];
        for (kind, present) in markers {
            if !present {
                continue;
            }
            let mut module = ProjectModule {
                name: dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path: path.clone(),
                kind: kind.into(),
                role: "module".into(),
                ..Default::default()
            };
            if kind == "go" && go_entry {
                module.entry = "main.go".into();
                module.role = "service".into();
            }
            enrich_module(&dir, &mut module);
            modules.push(module);
        }
    }
    let mut counts: Vec<_> = languages.into_iter().collect();
    counts.sort_by_key(|(lang, count)| (std::cmp::Reverse(*count), *lang));
    model.languages = counts
        .into_iter()
        .take(8)
        .map(|(lang, _)| lang.to_string())
        .collect();
    model.fingerprint_files.sort();
    modules
}

fn classify_type(root: &Path, modules: &[ProjectModule]) -> String {
    let mut kinds: Vec<_> = modules
        .iter()
        .map(|m| match m.kind.as_str() {
            "maven-spring-boot" => "maven",
            other => other,
        })
        .collect();
    kinds.sort();
    kinds.dedup();
    if kinds.is_empty() {
        return "unknown".into();
    }
    if kinds.len() > 1 {
        return "mixed".into();
    }
    match kinds[0] {
        "maven" => {
            let multi = modules
                .iter()
                .filter(|m| m.kind.starts_with("maven"))
                .count()
                > 1
                || read(root.join("pom.xml"))
                    .map(|t| t.contains("<modules>"))
                    .unwrap_or(false);
            if multi {
                "maven-multi".into()
            } else {
                "maven-single".into()
            }
        }
        "node" => node_manager(root, root).into(),
        "python" => {
            if root.join("poetry.lock").is_file() {
                "poetry".into()
            } else if root.join("uv.lock").is_file() {
                "uv".into()
            } else {
                "pip".into()
            }
        }
        other => other.to_string(),
    }
}

fn node_manager(dir: &Path, root: &Path) -> &'static str {
    for parent in dir.ancestors() {
        if parent.join("pnpm-lock.yaml").is_file() || parent.join("pnpm-workspace.yaml").is_file() {
            return "pnpm";
        }
        if parent.join("yarn.lock").is_file() {
            return "yarn";
        }
        if parent.join("package-lock.json").is_file() {
            return "npm";
        }
        if let Some(pkg) = package_json(parent) {
            let manager = pkg["packageManager"]
                .as_str()
                .unwrap_or_default()
                .split('@')
                .next();
            match manager {
                Some("pnpm") => return "pnpm",
                Some("yarn") => return "yarn",
                Some("npm") => return "npm",
                _ => {}
            }
        }
        if parent == root {
            break;
        }
    }
    "npm"
}

fn package_json(dir: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&read(dir.join("package.json"))?).ok()
}

fn path_rel(root: &Path, full: &Path) -> String {
    full.strip_prefix(root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// 模块补充信息：spring-boot 标记 / 入口（package.json name / scripts）
fn enrich_module(dir: &Path, m: &mut ProjectModule) {
    match m.kind.as_str() {
        "maven" => {
            if let Some(text) = read(dir.join("pom.xml")) {
                if text.contains("spring-boot-maven-plugin") {
                    m.kind = "maven-spring-boot".into();
                    m.framework = "Spring Boot".into();
                    m.role = "service".into();
                    m.port = spring_port(dir);
                }
                if let Ok(re) = Regex::new(r"(?s)<artifactId>\s*([^<]+?)\s*</artifactId>") {
                    if let Some(cap) = re.captures(&text) {
                        m.entry = cap[1].trim().to_string();
                    }
                }
            }
        }
        "node" => {
            let Some(pkg) = package_json(dir) else { return };
            m.entry = pkg["name"].as_str().unwrap_or_default().into();
            for key in [
                "dependencies",
                "devDependencies",
                "peerDependencies",
                "optionalDependencies",
            ] {
                if let Some(deps) = pkg[key].as_object() {
                    m.local_packages.extend(deps.keys().cloned());
                }
            }
            m.local_packages.sort();
            m.local_packages.dedup();
            let depends = |name: &str| {
                ["dependencies", "devDependencies", "peerDependencies"]
                    .iter()
                    .any(|key| pkg[*key].get(name).is_some())
            };
            m.framework = [
                ("next", "Next.js · React"),
                ("nuxt", "Nuxt · Vue"),
                ("vue", "Vue"),
                ("react", "React"),
                ("@nestjs/core", "NestJS"),
                ("express", "Express"),
                ("fastify", "Fastify"),
            ]
            .into_iter()
            .find(|(dep, _)| depends(dep))
            .map(|(_, framework)| framework)
            .unwrap_or("Node.js")
            .into();
            let script = ["dev", "start", "serve"]
                .into_iter()
                .find_map(|name| pkg["scripts"][name].as_str());
            if pkg.get("exports").is_some()
                || pkg.get("peerDependencies").is_some()
                || (script.is_none() && pkg.get("main").is_some())
            {
                m.role = "library".into();
            } else if script.is_some() {
                m.role = if depends("vue")
                    || depends("react")
                    || depends("vite")
                    || depends("next")
                    || depends("nuxt")
                {
                    "web"
                } else {
                    "service"
                }
                .into();
            }
            if let Some(command) = script {
                static PORT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
                m.port = PORT
                    .get_or_init(|| {
                        Regex::new(r"(?:^|\s)(?:--port[= ]+|-p\s+|PORT=)(\d{1,5})(?:\s|$)").unwrap()
                    })
                    .captures(command)
                    .and_then(|cap| cap[1].parse().ok())
                    .unwrap_or(0);
            }
        }
        "python" => {
            m.entry = [
                "manage.py",
                "main.py",
                "app.py",
                "__main__.py",
                "app/main.py",
            ]
            .into_iter()
            .find(|name| crate::state::safe_join(dir, name).is_ok_and(|path| path.is_file()))
            .unwrap_or_default()
            .into();
            if m.entry == "manage.py" {
                m.framework = "Django".into();
            } else if let Some(src) = read(dir.join(&m.entry)) {
                for framework in ["FastAPI", "Flask"] {
                    if src
                        .lines()
                        .filter_map(|line| line.trim().split_once('='))
                        .any(|(var, expr)| {
                            var.trim() == "app" && expr.trim().starts_with(&format!("{framework}("))
                        })
                    {
                        m.framework = framework.into();
                        break;
                    }
                }
            }
            if !m.framework.is_empty() {
                m.role = "service".into();
            }
        }
        _ => {}
    }
}

fn spring_port(dir: &Path) -> u16 {
    let config = dir.join("src/main/resources");
    for file in [
        "application.properties",
        "application.yml",
        "application.yaml",
    ] {
        let Some(text) = read(config.join(file)) else {
            continue;
        };
        let mut server = false;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default().trim_end();
            if line.is_empty() {
                continue;
            }
            if line == "---" {
                break;
            }
            if !line.starts_with(char::is_whitespace) {
                server = line == "server:";
            }
            if let Some((key, value)) = line.split_once([':', '=']) {
                if key.trim() == "server.port" || (server && key.trim() == "port") {
                    return value
                        .trim()
                        .trim_matches(['"', '\''])
                        .parse()
                        .unwrap_or_default();
                }
            }
        }
    }
    0
}

fn python_command(dir: &Path) -> &'static str {
    if cfg!(windows) && dir.join(".venv/Scripts/python.exe").is_file() {
        r".venv\Scripts\python.exe"
    } else if !cfg!(windows) && dir.join(".venv/bin/python").is_file() {
        ".venv/bin/python"
    } else if dir.join("uv.lock").is_file() {
        "uv run python"
    } else if dir.join("poetry.lock").is_file() {
        "poetry run python"
    } else if cfg!(windows) {
        "python"
    } else {
        "python3"
    }
}

/// 任务槽 + 建议命令（只有把握十足才给 suggest，其余留空给 AI）
fn tasks_for(m: &ProjectModule, dir: &Path, root: &Path) -> Vec<ProjectTask> {
    let mut out = Vec::new();
    let mut push = |action: &str, suggest: &str| {
        out.push(ProjectTask {
            action: action.into(),
            module: m.path.clone(),
            kind: m.kind.clone(),
            suggest: suggest.into(),
        })
    };
    match m.kind.as_str() {
        "maven-spring-boot" => {
            push("run", "mvn spring-boot:run");
            push("build", "mvn package -DskipTests");
            push("test", "mvn test");
            push("deps", "mvn dependency:resolve");
            push("clean", "mvn clean");
        }
        "maven" => {
            push("run", "");
            push("build", "mvn package -DskipTests");
            push("test", "mvn test");
            push("deps", "mvn dependency:resolve");
            push("clean", "mvn clean");
        }
        "gradle" => {
            let gw = gradle_wrapper(dir);
            push("run", "");
            push("build", &format!("{} build -x test", gw));
            push("test", &format!("{} test", gw));
            push("deps", &format!("{} dependencies", gw));
            push("clean", &format!("{} clean", gw));
        }
        "node" => {
            for (action, suggest) in node_tasks(dir, root) {
                push(&action, &suggest);
            }
        }
        "cargo" => {
            push("run", "cargo run");
            push("build", "cargo build");
            push("test", "cargo test");
            push("deps", "cargo fetch");
            push("clean", "cargo clean");
        }
        "go" => {
            if !m.entry.is_empty() {
                let command = if dir
                    .ancestors()
                    .take_while(|parent| parent.starts_with(root))
                    .any(|parent| parent.join("go.mod").is_file())
                {
                    "go run ."
                } else {
                    "go run main.go"
                };
                push("run", command);
                if command == "go run main.go" {
                    push("build", "go build main.go");
                    return out;
                }
            }
            push("check", "go vet ./...");
            push("build", "go build ./...");
            push("test", "go test ./...");
            push("deps", "go mod download");
            push("clean", "");
        }
        "python" => {
            let python = python_command(dir);
            let entry = m.entry.trim_end_matches(".py").replace('/', ".");
            let command = match m.framework.as_str() {
                "Django" => "manage.py runserver".into(),
                "FastAPI" => format!("-m uvicorn {entry}:app --reload"),
                "Flask" => format!("-m flask --app {entry}:app run"),
                _ if m.entry == "app/main.py" => "-m app.main".into(),
                _ => m.entry.clone(),
            };
            if !command.is_empty() {
                push("run", &format!("{python} {command}"));
                push("check", &format!("{python} -m py_compile {}", m.entry));
            }
            push("test", &format!("{python} -m pytest"));
            if dir.join("uv.lock").is_file() {
                push("deps", "uv sync");
            } else if dir.join("poetry.lock").is_file() {
                push("deps", "poetry install");
            } else if dir.join("requirements.txt").is_file() {
                push(
                    "deps",
                    &format!("{python} -m pip install -r requirements.txt"),
                );
            }
        }
        _ => {}
    }
    out
}

fn gradle_wrapper(dir: &Path) -> String {
    // Windows 下只认 gradlew.bat/.cmd（避免只有 Unix 脚本 gradlew 时直接执行失败）
    let has_wrapper = if cfg!(windows) {
        dir.join("gradlew.bat").is_file() || dir.join("gradlew.cmd").is_file()
    } else {
        dir.join("gradlew").is_file()
    };
    if has_wrapper {
        "gradlew".to_string()
    } else {
        "gradle".to_string()
    }
}

/// node 任务：包管理器前缀（按 lockfile）+ package.json scripts
fn node_tasks(dir: &Path, root: &Path) -> Vec<(String, String)> {
    let Some(pkg) = package_json(dir) else {
        return Vec::new();
    };
    let manager = node_manager(dir, root);
    let mut tasks = Vec::new();
    for (action, names) in [
        ("run", &["dev", "start", "serve"][..]),
        ("build", &["build"]),
        ("test", &["test"]),
        ("check", &["typecheck", "type-check", "check"]),
        ("lint", &["lint"]),
        ("preview", &["preview"]),
        ("storybook", &["storybook"]),
    ] {
        if let Some(name) = names.iter().find(|name| {
            pkg["scripts"][**name]
                .as_str()
                .is_some_and(|script| !script.trim().is_empty())
        }) {
            tasks.push((action.into(), format!("{manager} run {name}")));
        }
    }
    tasks.push(("deps".into(), format!("{manager} install")));
    tasks
}

fn extension_language(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "java" => "Java",
        "kt" => "Kotlin",
        "py" => "Python",
        "go" => "Go",
        "rs" => "Rust",
        "ts" => "TypeScript",
        "tsx" => "TypeScript",
        "js" => "JavaScript",
        "jsx" => "JavaScript",
        "vue" => "Vue",
        "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "xml" => "XML",
        "yml" => "YAML",
        "yaml" => "YAML",
        "json" => "JSON",
        "sql" => "SQL",
        "sh" => "Shell",
        "bat" => "Shell",
        "cs" => "C#",
        "cpp" => "C++",
        "c" => "C",
        "h" => "C/C++",
        "php" => "PHP",
        "rb" => "Ruby",
        "swift" => "Swift",
        "dart" => "Dart",
        _ => return None,
    })
}

fn read<P: AsRef<Path>>(p: P) -> Option<String> {
    use std::io::Read;
    let metadata = std::fs::symlink_metadata(&p).ok()?;
    if !metadata.is_file() || metadata.len() > 1024 * 1024 {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(p)
        .ok()?
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_project(tag: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("ez_proj_test_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn detect_npm_project() {
        let root = tmp_project("npm");
        std::fs::write(
            root.join("package.json"),
            r#"{"name":"demo","scripts":{"dev":"vite","build":"vite build","test":"vitest"}}"#,
        )
        .unwrap();
        std::fs::write(root.join("pnpm-lock.yaml"), "lockfileVersion: 9").unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src").join("main.ts"), "export {};").unwrap();

        let model = detect(&root);
        assert_eq!(model.r#type, "pnpm");
        assert_eq!(model.best_suggest("run"), "pnpm run dev");
        assert_eq!(model.best_suggest("build"), "pnpm run build");
        assert!(model
            .fingerprint_files
            .contains(&"package.json".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_spring_boot_single() {
        let root = tmp_project("spring");
        let pom = r#"<project><artifactId>demo-app</artifactId>
            <build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build>
            </project>"#;
        std::fs::write(root.join("pom.xml"), pom).unwrap();
        let model = detect(&root);
        assert_eq!(model.r#type, "maven-single");
        assert_eq!(model.best_suggest("run"), "mvn spring-boot:run");
        assert_eq!(model.best_suggest("deps"), "mvn dependency:resolve");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_maven_multi_and_mixed() {
        let root = tmp_project("multi");
        std::fs::write(
            root.join("pom.xml"),
            r#"<project><modules><module>server</module><module>common</module></modules></project>"#,
        )
        .unwrap();
        std::fs::create_dir_all(root.join("server")).unwrap();
        std::fs::write(root.join("server").join("pom.xml"), "<project/>").unwrap();
        std::fs::create_dir_all(root.join("common")).unwrap();
        std::fs::write(root.join("common").join("pom.xml"), "<project/>").unwrap();
        std::fs::write(root.join("package.json"), r#"{"name":"web"}"#).unwrap();

        let model = detect(&root);
        assert_eq!(model.r#type, "mixed"); // maven + node
        assert!(
            model.modules.len() >= 3,
            "根 + server + common，实际 {}",
            model.modules.len()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mixed_workspace_discovers_services_and_components() {
        let root = tmp_project("services");
        for (path, content) in [
            (
                "pom.xml",
                "<modules><module>backend</module><module>../outside</module></modules>",
            ),
            (
                "backend/pom.xml",
                "<artifactId>spring-boot-maven-plugin</artifactId>",
            ),
            (
                "backend/src/main/resources/application.yml",
                "server:\n  port: 8082",
            ),
            ("pnpm-workspace.yaml", "packages: ['packages/*']"),
            (
                "packages/ui/package.json",
                r#"{"name":"@demo/ui","peerDependencies":{"vue":"3"},"scripts":{"storybook":"storybook dev","build":"vite build"}}"#,
            ),
            (
                "apps/web/package.json",
                r#"{"dependencies":{"react":"19","@demo/ui":"workspace:*"},"scripts":{"dev":"vite --port 8082","lint":"eslint .","evil":"ignored"}}"#,
            ),
            ("services/orders/main.py", "app = FastAPI()"),
            ("services/orders/uv.lock", ""),
            ("services/payments/go.mod", "module payments"),
            (
                "services/payments/cmd/api/main.go",
                "package main\nfunc main() {}",
            ),
            ("node_modules/dependency/package.json", "{}"),
            (".venv/app.py", ""),
        ] {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, content).unwrap();
        }
        let model = detect(&root);
        let get = |path: &str| model.modules.iter().find(|m| m.path == path).unwrap();
        assert_eq!(get("packages/ui").role, "library");
        assert_eq!(get("packages/ui").framework, "Vue");
        assert_eq!(get("apps/web").framework, "React");
        assert_eq!(get("apps/web").port, 8082);
        assert_eq!(get("apps/web").local_packages, ["@demo/ui"]);
        assert_eq!(get("backend").port, 8082);
        assert_eq!(get("services/orders").role, "service");
        assert_eq!(model.r#type, "mixed");
        let has = |path: &str, cmd: &str| {
            model
                .tasks
                .iter()
                .any(|t| t.module == path && t.suggest == cmd)
        };
        assert!(has("packages/ui", "pnpm run storybook"));
        assert!(has("apps/web", "pnpm run lint"));
        assert!(has(
            "services/orders",
            "uv run python -m uvicorn main:app --reload"
        ));
        assert!(has("services/payments/cmd/api", "go run ."));
        assert!(!has("services/payments", "go run ."));
        assert!(!model.tasks.iter().any(|t| t.suggest.contains("evil")));
        assert_eq!(model.modules.len(), 7);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nested_python_service_uses_project_environment_once() {
        let root = tmp_project("python_nested");
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(root.join("pyproject.toml"), "[project]").unwrap();
        std::fs::write(root.join("uv.lock"), "").unwrap();
        std::fs::write(root.join("app/main.py"), "app = FastAPI()").unwrap();
        let model = detect(&root);
        assert_eq!(model.modules.len(), 1);
        assert_eq!(
            model.best_suggest("run"),
            "uv run python -m uvicorn app.main:app --reload"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn detect_unknown_empty_dir() {
        let root = tmp_project("empty");
        let model = detect(&root);
        assert_eq!(model.r#type, "unknown");
        let _ = std::fs::remove_dir_all(&root);
    }
}
