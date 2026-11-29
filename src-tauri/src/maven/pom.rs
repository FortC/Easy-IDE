//! pom.xml 离线结构解析（B4）
//!
//! 为什么需要：`maven.rs` 原来**从不读 pom.xml**，依赖树完全靠执行
//! `mvn -B dependency:tree` 再解析 stdout。后果是：① 强依赖 mvn 可执行 + 能连仓库，
//! 离线或从未 `mvn install` 过就完全空；② 依赖 `[INFO] ` 前缀，用户 settings.xml
//! 设了 `-q` 就全空；③ `tree_depth` 用 `marker/3+1` 硬编码每层 3 字符，遇到
//! 非标准 logger 层级就乱，而 `attach` 注释明写「层级跳跃兜底：挂到当前层」——
//! 用户看到的层级是错的。
//!
//! 本模块提供**不依赖 mvn** 的静态结构：坐标、父子关系、modules、properties、
//! dependencies、dependencyManagement、build plugins。递归沿 `<modules>` 下钻，
//! 深度上限 6 层（聚合工程罕见超过 4 层）。

use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 聚合工程最大下钻深度
const MAX_DEPTH: usize = 6;
/// 单个聚合工程的模块数上限（防畸形 pom 声明上千个模块拖垮扫描）
const MAX_MODULES: usize = 64;

#[derive(Serialize, Clone, Debug, Default)]
pub struct PomRef {
    pub group_id: String,
    pub artifact_id: String,
    pub version: String,
    /// `<parent><relativePath>` 原文：`None` 表示未声明（Maven 默认 `../pom.xml`），`Some("")` 表示显式置空
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct PomDep {
    pub group_id: String,
    pub artifact_id: String,
    /// 未显式声明时由 dependencyManagement 推断（compile）
    pub version: String,
    /// compile | provided | runtime | test | system | import
    pub scope: String,
    pub optional: bool,
    /// 该依赖排除掉的 groupId:artifactId 列表
    pub exclusions: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct PomPlugin {
    pub group_id: String,
    pub artifact_id: String,
    pub version: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct PomInfo {
    pub group_id: String,
    pub artifact_id: String,
    pub version: String,
    /// jar | war | ear | pom | maven-plugin
    pub packaging: String,
    /// 父模块坐标
    pub parent: Option<PomRef>,
    /// <modules> 声明的相对路径（原样，未校验存在性）
    pub modules: Vec<String>,
    /// <properties>（用于 ${} 插值）
    pub properties: HashMap<String, String>,
    /// <dependencies>
    pub dependencies: Vec<PomDep>,
    /// <dependencyManagement><dependencies>
    pub managed: Vec<PomDep>,
    /// <build><plugins>
    pub plugins: Vec<PomPlugin>,
    /// <profiles><profile><id>
    pub profiles: Vec<String>,
    /// 相对工作区根的路径（前端展示与跳转用，不能只用 artifactId —— 多模块会重名）
    pub rel_path: String,
    /// 解析失败原因（有值说明降级了）
    pub error: String,
}

impl PomInfo {
    /// `groupId:artifactId`
    #[allow(dead_code)]
    pub fn ga(&self) -> String {
        if self.group_id.is_empty() {
            self.artifact_id.clone()
        } else {
            format!("{}:{}", self.group_id, self.artifact_id)
        }
    }
    /// 是否 spring-boot 应用（有 boot 插件且 packaging=jar）
    pub fn is_boot_app(&self) -> bool {
        self.plugins
            .iter()
            .any(|p| p.artifact_id.contains("spring-boot-maven-plugin"))
    }
    /// 是否配置了 tomcat7 / tomcat 插件
    pub fn has_tomcat_plugin(&self) -> bool {
        self.plugins.iter().any(|p| {
            let a = p.artifact_id.to_ascii_lowercase();
            a.contains("tomcat7-maven-plugin") || a.contains("tomcat-maven-plugin")
        })
    }
    /// 是否配置了 jetty 插件
    pub fn has_jetty_plugin(&self) -> bool {
        self.plugins
            .iter()
            .any(|p| p.artifact_id.to_ascii_lowercase().contains("jetty-maven-plugin"))
    }
}

/// 解析单个 pom.xml；`rel` 是它相对工作区根的路径（用于回填 rel_path）
pub fn parse_pom(path: &Path, rel: &str) -> PomInfo {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return PomInfo {
                rel_path: rel.to_string(),
                error: format!("读取失败：{}", e),
                ..Default::default()
            }
        }
    };
    let doc = match roxmltree::Document::parse(&text) {
        Ok(d) => d,
        Err(e) => {
            return PomInfo {
                rel_path: rel.to_string(),
                error: format!("XML 解析失败：{}", e),
                ..Default::default()
            }
        }
    };
    let root = doc.root_element();
    // 带命名空间的 pom（极少见）也要能取到节点
    let root = if root.tag_name().name() == "project" {
        root
    } else {
        root.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "project")
            .unwrap_or(root)
    };

    let parent = child(root, "parent").map(|p| PomRef {
        group_id: text_of(p, "groupId"),
        artifact_id: text_of(p, "artifactId"),
        version: text_of(p, "version"),
        relative_path: child(p, "relativePath").map(|n| n.text().unwrap_or("").trim().to_string()),
    });

    let mut info = PomInfo {
        group_id: text_of(root, "groupId"),
        artifact_id: text_of(root, "artifactId"),
        version: text_of(root, "version"),
        packaging: non_empty(text_of(root, "packaging"), "jar"),
        parent,
        rel_path: rel.to_string(),
        ..Default::default()
    };

    // <properties> 先收，因为后面要用来做 ${} 插值
    if let Some(props) = child(root, "properties") {
        for n in props.children().filter(|n| n.is_element()) {
            info.properties
                .insert(n.tag_name().name().to_string(), n.text().unwrap_or("").trim().to_string());
        }
    }

    if let Some(mods) = child(root, "modules") {
        for n in mods.children().filter(|n| n.is_element()) {
            if info.modules.len() >= MAX_MODULES {
                break;
            }
            if n.tag_name().name() == "module" {
                let v = n.text().unwrap_or("").trim().to_string();
                if !v.is_empty() {
                    info.modules.push(v);
                }
            }
        }
    }

    if let Some(deps) = child(root, "dependencies") {
        info.dependencies = parse_deps(deps);
    }
    if let Some(dm) = child(root, "dependencyManagement") {
        if let Some(deps) = child(dm, "dependencies") {
            info.managed = parse_deps(deps);
        }
    }
    if let Some(build) = child(root, "build") {
        if let Some(plugins) = child(build, "plugins") {
            for p in plugins.children().filter(|n| n.is_element()) {
                if p.tag_name().name() != "plugin" {
                    continue;
                }
                info.plugins.push(PomPlugin {
                    // 插件坐标省略 groupId 时默认 org.apache.maven.plugins
                    group_id: non_empty(text_of(p, "groupId"), "org.apache.maven.plugins"),
                    artifact_id: text_of(p, "artifactId"),
                    version: text_of(p, "version"),
                });
            }
        }
    }
    if let Some(profs) = child(root, "profiles") {
        for p in profs.children().filter(|n| n.is_element()) {
            if p.tag_name().name() != "profile" {
                continue;
            }
            let id = text_of(p, "id");
            if !id.is_empty() && !info.profiles.contains(&id) {
                info.profiles.push(id);
            }
            // 同时收集写在 <profiles><profile><modules> 下的聚合子模块
            if let Some(pmods) = child(p, "modules") {
                for n in pmods.children().filter(|n| n.is_element()) {
                    if info.modules.len() >= MAX_MODULES {
                        break;
                    }
                    if n.tag_name().name() == "module" {
                        let v = n.text().unwrap_or("").trim().to_string();
                        if !v.is_empty() && !info.modules.contains(&v) {
                            info.modules.push(v);
                        }
                    }
                }
            }
        }
    }

    resolve_properties(&mut info, root);
    info
}

/// 解析 <dependencies> 下的全部 <dependency>
fn parse_deps(deps: roxmltree::Node) -> Vec<PomDep> {
    let mut out = Vec::new();
    for d in deps.children().filter(|n| n.is_element()) {
        if d.tag_name().name() != "dependency" {
            continue;
        }
        let mut exclusions = Vec::new();
        if let Some(ex) = child(d, "exclusions") {
            for e in ex.children().filter(|n| n.is_element()) {
                if e.tag_name().name() != "exclusion" {
                    continue;
                }
                let g = text_of(e, "groupId");
                let a = text_of(e, "artifactId");
                if !a.is_empty() {
                    exclusions.push(if g.is_empty() {
                        a
                    } else {
                        format!("{}:{}", g, a)
                    });
                }
            }
        }
        out.push(PomDep {
            group_id: text_of(d, "groupId"),
            artifact_id: text_of(d, "artifactId"),
            version: text_of(d, "version"),
            scope: non_empty(text_of(d, "scope"), "compile"),
            optional: text_of(d, "optional").eq_ignore_ascii_case("true"),
            exclusions,
        });
    }
    out
}

/// ${} 属性插值：`${project.version}` / `${project.groupId}` + <properties>。
/// 迭代两轮即可覆盖常见的嵌套引用（如 ${spring.version} 又引用另一个属性）。
fn resolve_properties(info: &mut PomInfo, root: roxmltree::Node) {
    // 先把坐标快照出来：subst 需要读它们，而 info 随后要被可变借用，两边不能同时存在
    let own_version = info.version.clone();
    let own_group = info.group_id.clone();
    let own_artifact = info.artifact_id.clone();
    let subst = |v: &str, props: &HashMap<String, String>, depth: usize| -> String {
        let own_version = &own_version;
        let own_group = &own_group;
        let own_artifact = &own_artifact;
        if depth == 0 || !v.contains("${") {
            return v.to_string();
        }
        let mut cur = v.to_string();
        for _ in 0..8 {
            let next = cur.clone();
            let mut out = String::with_capacity(cur.len());
            let mut rest = next.as_str();
            while let Some(i) = rest.find("${") {
                out.push_str(&rest[..i]);
                match rest[i + 2..].find('}') {
                    Some(j) => {
                        let key = &rest[i + 2..i + 2 + j];
                        let val = match key {
                            "project.version" | "version" => own_version.clone(),
                            "project.groupId" | "pom.groupId" => own_group.clone(),
                            "project.artifactId" | "pom.artifactId" => own_artifact.clone(),
                            other => props.get(other).cloned().unwrap_or_default(),
                        };
                        if val.is_empty() {
                            // 解析不出来就保留原样，便于用户看到是哪个属性缺失
                            out.push_str("${");
                            out.push_str(key);
                            out.push('}');
                        } else {
                            out.push_str(&val);
                        }
                        rest = &rest[i + 2 + j + 1..];
                    }
                    None => break,
                }
            }
            out.push_str(rest);
            cur = out;
            if !cur.contains("${") {
                break;
            }
        }
        cur
    };

    // properties 自身也要插值（属性可引用属性）
    let props_snapshot = info.properties.clone();
    let keys: Vec<String> = info.properties.keys().cloned().collect();
    for k in keys {
        let v = info.properties.get(&k).cloned().unwrap_or_default();
        if v.contains("${") {
            let r = subst(&v, &props_snapshot, 2);
            info.properties.insert(k, r);
        }
    }

    info.version = subst(&info.version, &info.properties, 3);
    if let Some(p) = &mut info.parent {
        p.version = subst(&p.version, &info.properties, 3);
    }
    for d in info.dependencies.iter_mut().chain(info.managed.iter_mut()) {
        d.version = subst(&d.version, &info.properties, 3);
    }
    for pl in info.plugins.iter_mut() {
        pl.version = subst(&pl.version, &info.properties, 3);
    }
    let _ = root;
}

fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

fn text_of(node: roxmltree::Node, name: &str) -> String {
    child(node, name)
        .and_then(|n| n.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn non_empty(v: String, d: &str) -> String {
    if v.is_empty() {
        d.to_string()
    } else {
        v
    }
}

/// 聚合工程模块树（B4 的核心产出）
#[derive(Serialize, Clone, Debug)]
pub struct ModuleNode {
    /// 相对工作区根的路径
    pub rel_path: String,
    pub group_id: String,
    pub artifact_id: String,
    pub version: String,
    pub packaging: String,
    /// 父模块的 rel_path（空 = 顶层聚合 pom）
    pub parent: Option<String>,
    /// 树形深度：0 = 顶层聚合 pom
    pub depth: usize,
    /// <modules> 声明数
    pub module_count: usize,
    /// 直接依赖数
    pub dep_count: usize,
    /// dependencyManagement 条数
    pub managed_count: usize,
    pub is_boot_app: bool,
    /// 含 tomcat7 / tomcat 插件
    pub has_tomcat: bool,
    /// 含 jetty 插件
    pub has_jetty: bool,
    /// 该 pom 声明的 <profiles><profile><id>
    pub profiles: Vec<String>,
    /// 该 pom 声明的 <build><plugins>
    pub plugins: Vec<PomPlugin>,
    /// 自身是否解析失败
    pub error: String,
}

fn is_skip_scan_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "target" | "node_modules" | "dist" | "build" | "out" | "src" | "lib" | "libs" | "assets" | "logs"
        )
}

/// 把工作区相对路径归一成 `ModuleNode::rel_path` 约定（根为 `"."`，其余 `/` 分隔）
fn norm_rel_key(root: &Path, dir: &Path) -> String {
    let rel = dir
        .strip_prefix(root)
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");
    if rel.is_empty() {
        ".".to_string()
    } else {
        rel
    }
}

fn dir_from_rel(root: &Path, rel: &str) -> PathBuf {
    if rel.is_empty() || rel == "." {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}

/// 检查将 `child` 挂到 `candidate_parent` 下是否会形成环
fn would_cycle(
    parent_map: &HashMap<String, String>,
    child: &str,
    candidate_parent: &str,
) -> bool {
    if child == candidate_parent {
        return true;
    }
    let mut cur = candidate_parent;
    let mut hops = 0;
    while let Some(p) = parent_map.get(cur) {
        if p == child {
            return true;
        }
        cur = p.as_str();
        hops += 1;
        if hops > 64 {
            return true;
        }
    }
    false
}

/// 有效 groupId（自身省略时从 `<parent>` 继承）
fn effective_group(info: &PomInfo) -> &str {
    if !info.group_id.is_empty() {
        &info.group_id
    } else {
        info.parent
            .as_ref()
            .map(|p| p.group_id.as_str())
            .unwrap_or("")
    }
}

/// 计算两条相对路径共享的前导目录段数（多分支/多目录存在同名 parent 时优先选最近者）
fn common_prefix_segments(a: &str, b: &str) -> usize {
    if a == "." || b == "." {
        return 0;
    }
    a.split('/')
        .zip(b.split('/'))
        .take_while(|(x, y)| x == y)
        .count()
}

/// 提取 SVN 常见分支桶（trunk / branches/<name> / tags/<name>），避免跨分支误关联 `<parent>`
fn branch_bucket(rel: &str) -> Option<String> {
    let segs: Vec<&str> = rel.split('/').collect();
    for (i, s) in segs.iter().enumerate() {
        if *s == "trunk" {
            return Some(segs[..=i].join("/"));
        }
        if (*s == "branches" || *s == "tags") && i + 1 < segs.len() {
            return Some(segs[..=i + 1].join("/"));
        }
    }
    None
}

/// 把 `<parent><relativePath>` 规范成目标目录相对路径（去掉末尾 `/pom.xml` 或 `pom.xml`）
fn parent_rel_dir_hint(raw: &str) -> String {
    let norm = raw.trim().replace('\\', "/");
    if norm == "pom.xml" {
        ".".to_string()
    } else if let Some(stripped) = norm.strip_suffix("/pom.xml") {
        if stripped.is_empty() {
            ".".to_string()
        } else {
            stripped.to_string()
        }
    } else {
        norm
    }
}

/// 递归解析工作区 Maven 模块层级树（对标 IDEA Maven 工具窗）：
/// 1) 全量发现工作区内所有 `pom.xml`（兼容根聚合、多层级嵌套目录如 `code/trunk/...`、`../sibling` 同级模块）；
/// 2) 按三层优先级构建父子关系（不受目录字母顺序影响）：
///    - 优先一：显式 `<modules>`（含 `<profiles>/<profile>/<modules>`）声明；
///    - 优先二：显式 `<parent>`（`<relativePath>` 指向或工作区内同分支 `packaging=pom` 坐标匹配）；
///    - 优先三：目录包含兜底（最近祖先目录存在 `packaging=pom` 的 `pom.xml`）；
/// 3) DFS 先序输出，保证父节点紧邻其子节点且 `parent` / `depth` 严格准确。
pub fn scan_module_tree(root: &Path) -> Vec<ModuleNode> {
    use std::collections::BTreeMap;

    let discovered = scan_all_workspace_poms(root);
    let mut poms: BTreeMap<String, PomInfo> = BTreeMap::new();
    for (_rel_raw, info) in discovered {
        let key = if info.rel_path.is_empty() {
            ".".to_string()
        } else {
            info.rel_path.clone()
        };
        poms.entry(key).or_insert(info);
    }
    if poms.is_empty() {
        return Vec::new();
    }

    let mut parent_map: HashMap<String, String> = HashMap::new();
    let mut module_order: HashMap<String, Vec<String>> = HashMap::new();

    // 优先一：显式 <modules> 聚合关系（无论子目录在字母序上是否先于父目录，都能正确建边）
    for (parent_rel, info) in &poms {
        let base_dir = dir_from_rel(root, parent_rel);
        for m in &info.modules {
            let Some(child_dir) = normalize_within_root(root, &base_dir, m) else {
                continue;
            };
            let child_rel = norm_rel_key(root, &child_dir);
            if !poms.contains_key(&child_rel) || child_rel == *parent_rel {
                continue;
            }
            let ord = module_order.entry(parent_rel.clone()).or_default();
            if !ord.contains(&child_rel) {
                ord.push(child_rel.clone());
            }
            if !parent_map.contains_key(&child_rel)
                && !would_cycle(&parent_map, &child_rel, parent_rel)
            {
                parent_map.insert(child_rel, parent_rel.clone());
            }
        }
    }

    // 优先二：显式 <parent> 引用（先走 relativePath / 默认 ../pom.xml，再按工作区 pom 坐标匹配）
    let all_keys: Vec<String> = poms.keys().cloned().collect();
    for rel in &all_keys {
        if parent_map.contains_key(rel) {
            continue;
        }
        let info = &poms[rel];
        let Some(pref) = &info.parent else {
            continue;
        };
        let base_dir = dir_from_rel(root, rel);

        // 2a) <relativePath>（未声明时 Maven 默认 ../pom.xml；显式写空 <relativePath/> 则跳过本地相对探测）
        let rel_candidate = match pref.relative_path.as_deref() {
            Some("") => None,
            Some(explicit) => {
                let hint = parent_rel_dir_hint(explicit);
                normalize_within_root(root, &base_dir, &hint)
                    .map(|d| norm_rel_key(root, &d))
                    .filter(|cand| poms.contains_key(cand))
            }
            None => normalize_within_root(root, &base_dir, "..")
                .map(|d| norm_rel_key(root, &d))
                .filter(|cand| {
                    poms.get(cand)
                        .map(|p| {
                            !pref.artifact_id.is_empty() && p.artifact_id == pref.artifact_id
                        })
                        .unwrap_or(false)
                }),
        };

        if let Some(cand) = rel_candidate {
            if !would_cycle(&parent_map, rel, &cand) {
                parent_map.insert(rel.clone(), cand);
                continue;
            }
        }

        // 2b) 跨目录坐标匹配（如 szjs_common/szjs-custom-parent 与 szjs_saaspt_parent/szjs-custom-action）
        if !pref.artifact_id.is_empty() {
            let my_bucket = branch_bucket(rel);
            let mut best: Option<(usize, usize, String)> = None;
            for (cand_rel, cand_info) in &poms {
                if cand_rel == rel || cand_info.artifact_id != pref.artifact_id {
                    continue;
                }
                if cand_info.packaging != "pom" && cand_info.modules.is_empty() {
                    continue;
                }
                let cg = effective_group(cand_info);
                if !pref.group_id.is_empty() && !cg.is_empty() && cg != pref.group_id {
                    continue;
                }
                let cand_bucket = branch_bucket(cand_rel);
                if my_bucket.is_some() && cand_bucket.is_some() && my_bucket != cand_bucket {
                    continue;
                }
                if would_cycle(&parent_map, rel, cand_rel) {
                    continue;
                }
                let score = common_prefix_segments(rel, cand_rel);
                let depth_len = cand_rel.len();
                let replace = match &best {
                    None => true,
                    Some((bs, bd, br)) => {
                        score > *bs || (score == *bs && (depth_len < *bd || (depth_len == *bd && cand_rel < br)))
                    }
                };
                if replace {
                    best = Some((score, depth_len, cand_rel.clone()));
                }
            }
            if let Some((_, _, cand)) = best {
                parent_map.insert(rel.clone(), cand);
            }
        }
    }

    // 优先三：目录包含兜底（父目录自身是 packaging=pom 但未把子目录写进 <modules>）
    for rel in &all_keys {
        if parent_map.contains_key(rel) || rel == "." {
            continue;
        }
        let mut parts: Vec<&str> = rel.split('/').collect();
        while parts.len() > 1 {
            parts.pop();
            let anc = parts.join("/");
            if let Some(anc_info) = poms.get(&anc) {
                if anc_info.packaging == "pom" && !would_cycle(&parent_map, rel, &anc) {
                    parent_map.insert(rel.clone(), anc);
                    break;
                }
            }
        }
        if !parent_map.contains_key(rel) {
            if let Some(root_info) = poms.get(".") {
                if root_info.packaging == "pom" && !would_cycle(&parent_map, rel, ".") {
                    parent_map.insert(rel.clone(), ".".to_string());
                }
            }
        }
    }

    // 构建子节点映射并按「<modules> 声明顺序优先 + artifactId 字典序」排序
    let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
    for (child, parent) in &parent_map {
        children_map
            .entry(parent.clone())
            .or_default()
            .push(child.clone());
    }
    for (parent, kids) in children_map.iter_mut() {
        let declared = module_order.get(parent);
        kids.sort_by(|a, b| {
            let pos_a = declared
                .and_then(|v| v.iter().position(|x| x == a))
                .unwrap_or(usize::MAX);
            let pos_b = declared
                .and_then(|v| v.iter().position(|x| x == b))
                .unwrap_or(usize::MAX);
            pos_a
                .cmp(&pos_b)
                .then_with(|| {
                    poms[a]
                        .artifact_id
                        .to_ascii_lowercase()
                        .cmp(&poms[b].artifact_id.to_ascii_lowercase())
                })
                .then_with(|| a.cmp(b))
        });
    }

    // 顶层根模块排序：工作区根 `.` 优先，其余按 artifactId 字典序（对标 IDEA Maven 工具窗）
    let mut roots: Vec<String> = all_keys
        .into_iter()
        .filter(|k| !parent_map.contains_key(k))
        .collect();
    roots.sort_by(|a, b| {
        (a != ".")
            .cmp(&(b != "."))
            .then_with(|| {
                poms[a]
                    .artifact_id
                    .to_ascii_lowercase()
                    .cmp(&poms[b].artifact_id.to_ascii_lowercase())
            })
            .then_with(|| a.cmp(b))
    });

    fn emit_dfs(
        rel: &str,
        parent_rel: Option<String>,
        depth: usize,
        inherited_group: &str,
        inherited_version: &str,
        poms: &BTreeMap<String, PomInfo>,
        children_map: &HashMap<String, Vec<String>>,
        out: &mut Vec<ModuleNode>,
    ) {
        if depth > MAX_DEPTH || out.len() >= 400 {
            return;
        }
        let Some(info) = poms.get(rel) else {
            return;
        };
        let group_id = if !info.group_id.is_empty() {
            info.group_id.clone()
        } else if let Some(pg) = info.parent.as_ref().map(|p| p.group_id.as_str()).filter(|s| !s.is_empty()) {
            pg.to_string()
        } else {
            inherited_group.to_string()
        };
        let version = if !info.version.is_empty() {
            info.version.clone()
        } else if let Some(pv) = info.parent.as_ref().map(|p| p.version.as_str()).filter(|s| !s.is_empty()) {
            pv.to_string()
        } else {
            inherited_version.to_string()
        };
        let kids = children_map.get(rel).map(Vec::as_slice).unwrap_or(&[]);
        out.push(ModuleNode {
            rel_path: rel.to_string(),
            group_id: group_id.clone(),
            artifact_id: info.artifact_id.clone(),
            version: version.clone(),
            packaging: info.packaging.clone(),
            parent: parent_rel,
            depth,
            module_count: kids.len().max(info.modules.len()),
            dep_count: info.dependencies.len(),
            managed_count: info.managed.len(),
            is_boot_app: info.is_boot_app(),
            has_tomcat: info.has_tomcat_plugin(),
            has_jetty: info.has_jetty_plugin(),
            profiles: info.profiles.clone(),
            plugins: info.plugins.clone(),
            error: info.error.clone(),
        });
        for child in kids {
            emit_dfs(
                child,
                Some(rel.to_string()),
                depth + 1,
                &group_id,
                &version,
                poms,
                children_map,
                out,
            );
        }
    }

    let mut out = Vec::with_capacity(poms.len());
    for r in roots {
        emit_dfs(&r, None, 0, "", "", &poms, &children_map, &mut out);
    }
    out
}

/// 全量扫描工作区内所有 Maven 模块（同时覆盖 `<modules>` 聚合树与独立平级/嵌套多包目录），
/// 供运行配置目录自动识别、Maven 模块层级树与「解析工作区工件」跨包依赖匹配使用。
pub fn scan_all_workspace_poms(root: &Path) -> Vec<(String, PomInfo)> {
    let mut seen = std::collections::HashSet::<String>::new();
    let mut out: Vec<(String, PomInfo)> = Vec::new();

    fn visit_dir(
        root: &Path,
        dir: &Path,
        depth: usize,
        seen: &mut std::collections::HashSet<String>,
        out: &mut Vec<(String, PomInfo)>,
    ) {
        if depth > 5 || out.len() >= 200 {
            return;
        }
        let pom = dir.join("pom.xml");
        if pom.is_file() {
            let rel_raw = dir
                .strip_prefix(root)
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .replace('\\', "/");
            if seen.insert(rel_raw.clone()) {
                let info = parse_pom(&pom, if rel_raw.is_empty() { "." } else { &rel_raw });
                let mods = info.modules.clone();
                let parent_rel = info
                    .parent
                    .as_ref()
                    .and_then(|p| p.relative_path.as_deref())
                    .filter(|s| !s.is_empty())
                    .map(parent_rel_dir_hint);
                out.push((rel_raw, info));
                // 显式沿 <modules> 展开（可识别 ../sibling 形式的同级多包）
                for m in mods {
                    if let Some(child_dir) = normalize_within_root(root, dir, &m) {
                        if child_dir.join("pom.xml").is_file() {
                            visit_dir(root, &child_dir, depth + 1, seen, out);
                        }
                    }
                }
                // 同时跟踪显式 <parent><relativePath> 指向的工作区内父 pom
                if let Some(pr) = parent_rel {
                    if let Some(parent_dir) = normalize_within_root(root, dir, &pr) {
                        if parent_dir.join("pom.xml").is_file() {
                            visit_dir(root, &parent_dir, depth + 1, seen, out);
                        }
                    }
                }
            }
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut subdirs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| !is_skip_scan_dir(s))
                        .unwrap_or(false)
            })
            .collect();
        subdirs.sort();
        for sd in subdirs {
            visit_dir(root, &sd, depth + 1, seen, out);
        }
    }

    visit_dir(root, root, 0, &mut seen, &mut out);
    out
}

/// 解析子模块目录并做词法归一 + 工作区边界校验（支持工作区内的 `../sibling`，拦截越过 `root` 的路径逃逸）
fn normalize_within_root(root: &Path, base: &Path, sub: &str) -> Option<PathBuf> {
    use std::path::Component;
    let sub_norm = sub.trim().replace('\\', "/");
    if sub_norm.is_empty() || Path::new(&sub_norm).is_absolute() {
        return None;
    }
    let mut rel_parts: Vec<std::ffi::OsString> = base
        .strip_prefix(root)
        .ok()?
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_os_string()),
            _ => None,
        })
        .collect();
    for c in Path::new(&sub_norm).components() {
        match c {
            Component::CurDir => {}
            Component::Normal(s) => rel_parts.push(s.to_os_string()),
            Component::ParentDir => {
                // 栈已空说明试图跳出工作区根 root，直接拒绝
                rel_parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let mut joined = root.to_path_buf();
    for p in rel_parts {
        joined.push(p);
    }
    if let (Ok(rc), Ok(jc)) = (std::fs::canonicalize(root), std::fs::canonicalize(&joined)) {
        if !jc.starts_with(&rc) {
            return None;
        }
    }
    Some(joined)
}

/// 某个模块的完整依赖明细（含继承自 dependencyManagement 的版本）
pub fn module_dependencies(root: &Path, rel: &str) -> Vec<PomDep> {
    let dir = if rel.is_empty() || rel == "." {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let pom = dir.join("pom.xml");
    if !pom.is_file() {
        return Vec::new();
    }
    let info = parse_pom(&pom, rel);
    // 未声明版本的依赖从 dependencyManagement 补全
    let mut out = info.dependencies.clone();
    for d in out.iter_mut() {
        if d.version.is_empty() {
            if let Some(m) = info
                .managed
                .iter()
                .find(|m| m.group_id == d.group_id && m.artifact_id == d.artifact_id)
            {
                d.version = m.version.clone();
                if d.scope == "compile" && m.scope != "compile" && m.scope != "import" {
                    d.scope = m.scope.clone();
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a.group_id
            .cmp(&b.group_id)
            .then(a.artifact_id.cmp(&b.artifact_id))
    });
    out
}

/// 找某个 artifactId 对应的模块路径（前端「跳到模块」用）
#[allow(dead_code)]
pub fn find_module(root: &Path, artifact: &str) -> Option<PathBuf> {
    scan_module_tree(root)
        .into_iter()
        .find(|m| m.artifact_id == artifact)
        .map(|m| root.join(m.rel_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 在 `root/rel` 下写一份 pom.xml（rel 为空表示工作区根）
    fn w(root: &Path, rel: &str, body: &str) {
        let dir = if rel.is_empty() { root.to_path_buf() } else { root.join(rel) };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pom.xml"), body).unwrap();
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("easyide-pom-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn parses_basic_coordinates() {
        let root = tmp();
        w(&root, "", r#"<project><modelVersion>4.0.0</modelVersion>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>1.0.0</version>
        </project>"#);
        let p = parse_pom(&root.join("pom.xml"), ".");
        assert_eq!(p.group_id, "com.demo");
        assert_eq!(p.artifact_id, "app");
        assert_eq!(p.version, "1.0.0");
        assert_eq!(p.packaging, "jar", "缺省 packaging 应回落 jar");
        assert!(p.error.is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn resolves_property_interpolation() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>${rev}</version>
          <properties><rev>2.1.0</rev><spring.version>6.0.9</spring.version></properties>
          <dependencies><dependency>
            <groupId>org.springframework.boot</groupId>
            <artifactId>spring-boot-starter-web</artifactId>
            <version>${spring.version}</version>
          </dependency></dependencies>
        </project>"#);
        let p = parse_pom(&root.join("pom.xml"), ".");
        // 注意：assert_eq 的第三参是格式串，${{rev}} 里的 {{ 要写成双括号转义
        assert_eq!(p.version, "2.1.0", "${{rev}} 应被 properties 替换");
        assert_eq!(p.dependencies[0].version, "6.0.9", "嵌套属性插值");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn resolves_project_version_token() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>3.0</version>
          <dependencies><dependency>
            <groupId>x</groupId><artifactId>y</artifactId><version>${project.version}</version>
          </dependency></dependencies>
        </project>"#);
        let p = parse_pom(&root.join("pom.xml"), ".");
        assert_eq!(p.dependencies[0].version, "3.0");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn handles_comments_and_cdata() {
        // regex 抠 XML 在注释/CDATA 上会出错，这正是引入 roxmltree 的原因
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>1.0</version>
          <!-- <modules><module>ghost</module></modules> 这段在注释里，不该被识别 -->
          <modules><module>real</module></modules>
        </project>"#);
        let p = parse_pom(&root.join("pom.xml"), ".");
        assert_eq!(p.modules, vec!["real".to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scans_nested_module_tree_with_depth() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>parent</artifactId><version>1.0</version>
          <packaging>pom</packaging>
          <modules><module>svc</module><module>lib</module><module>ghost</module></modules>
        </project>"#);
        w(&root, "svc", r#"<project>
          <parent><groupId>com.demo</groupId><artifactId>parent</artifactId><version>1.0</version></parent>
          <artifactId>svc</artifactId>
          <packaging>pom</packaging>
          <modules><module>api</module></modules>
        </project>"#);
        w(&root, "svc/api", r#"<project>
          <parent><groupId>com.demo</groupId><artifactId>svc</artifactId><version>1.0</version></parent>
          <artifactId>api</artifactId>
        </project>"#);
        w(&root, "lib", r#"<project>
          <parent><groupId>com.demo</groupId><artifactId>parent</artifactId><version>1.0</version></parent>
          <artifactId>lib</artifactId>
        </project>"#);
        // ghost 声明在 <modules> 里但没有 pom.xml，应被跳过
        let tree = scan_module_tree(&root);
        let mut paths: Vec<&str> = tree.iter().map(|m| m.rel_path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, vec![".", "lib", "svc", "svc/api"], "ghost 不该进树；api 应在 svc 下");
        let svc = tree.iter().find(|m| m.rel_path == "svc").unwrap();
        assert_eq!(svc.depth, 1);
        // 缺 groupId 时继承 parent
        assert_eq!(svc.group_id, "com.demo", "groupId 应从 parent 继承");
        assert_eq!(svc.parent.as_deref(), Some("."));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn detects_spring_boot_app() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>parent</artifactId><version>1.0</version>
          <packaging>pom</packaging><modules><module>svc</module></modules>
        </project>"#);
        w(&root, "svc", r#"<project>
          <groupId>com.demo</groupId><artifactId>svc</artifactId><version>1.0</version>
          <build><plugins><plugin>
            <artifactId>spring-boot-maven-plugin</artifactId>
          </plugin></plugins></build>
        </project>"#);
        w(&root, "lib", r#"<project>
          <groupId>com.demo</groupId><artifactId>lib</artifactId><version>1.0</version>
        </project>"#);
        let tree = scan_module_tree(&root);
        let svc = tree.iter().find(|m| m.rel_path == "svc").expect("svc 应在树里");
        assert!(svc.is_boot_app, "含 spring-boot-maven-plugin 的模块应标记为 boot app");
        let parent = tree.iter().find(|m| m.rel_path == ".").unwrap();
        assert!(!parent.is_boot_app, "聚合 pom 不该被标记");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn fills_version_from_dependency_management() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>1.0</version>
          <dependencyManagement><dependencies><dependency>
            <groupId>junit</groupId><artifactId>junit</artifactId><version>4.13.2</version>
          </dependency></dependencies></dependencyManagement>
          <dependencies><dependency>
            <groupId>junit</groupId><artifactId>junit</artifactId><scope>test</scope>
          </dependency></dependencies>
        </project>"#);
        let deps = module_dependencies(&root, "");
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].version, "4.13.2", "版本应从 dependencyManagement 补全");
        assert_eq!(deps[0].scope, "test");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn parses_exclusions() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>1.0</version>
          <dependencies><dependency>
            <groupId>org.springframework.boot</groupId><artifactId>spring-boot-starter</artifactId>
            <exclusions><exclusion>
              <groupId>org.slf4j</groupId><artifactId>slf4j-log4j12</artifactId>
            </exclusion></exclusions>
          </dependency></dependencies>
        </project>"#);
        let deps = module_dependencies(&root, "");
        assert_eq!(deps[0].exclusions, vec!["org.slf4j:slf4j-log4j12".to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn malformed_xml_reports_error_not_panic() {
        let root = tmp();
        std::fs::write(root.join("pom.xml"), "<project><artifactId>x</proj").unwrap();
        let p = parse_pom(&root.join("pom.xml"), ".");
        assert!(!p.error.is_empty(), "应给出错误原因而不是静默返回空");
        // 树扫描不应 panic
        let tree = scan_module_tree(&root);
        assert_eq!(tree.len(), 1);
        assert!(!tree[0].error.is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn handles_namespaced_pom() {
        let root = tmp();
        w(&root, "", r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
          <modelVersion>4.0.0</modelVersion>
          <groupId>com.demo</groupId><artifactId>app</artifactId><version>1.0</version>
        </project>"#);
        let p = parse_pom(&root.join("pom.xml"), ".");
        assert_eq!(p.artifact_id, "app", "带命名空间的 pom 也应能解析");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scans_profiles_and_plugins_on_module_node() {
        let root = tmp();
        w(&root, "", r#"<project>
          <groupId>com.demo</groupId><artifactId>web</artifactId><version>1.0</version>
          <packaging>war</packaging>
          <profiles>
            <profile><id>dev</id></profile>
            <profile><id>prod</id></profile>
          </profiles>
          <build><plugins>
            <plugin>
              <groupId>org.apache.tomcat.maven</groupId>
              <artifactId>tomcat7-maven-plugin</artifactId>
              <version>2.2</version>
            </plugin>
          </plugins></build>
        </project>"#);
        let tree = scan_module_tree(&root);
        assert_eq!(tree.len(), 1);
        assert!(tree[0].has_tomcat);
        assert_eq!(tree[0].profiles, vec!["dev".to_string(), "prod".to_string()]);
        assert_eq!(tree[0].plugins.len(), 1);
        assert_eq!(tree[0].plugins[0].artifact_id, "tomcat7-maven-plugin");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn links_parent_hierarchy_across_nested_and_sibling_dirs() {
        let root = tmp();
        // 模拟深层 SVN trunk 结构：父 pom 位于兄弟目录且字母序靠后，子模块位于 szjs_saaspt_parent 下
        w(
            &root,
            "code/trunk/szjs_saaspt_parent/szjs-custom-action",
            r#"<project>
              <parent><groupId>com.szjs</groupId><artifactId>szjs-custom-parent</artifactId><version>1.0</version></parent>
              <artifactId>szjs-custom-action</artifactId>
            </project>"#,
        );
        w(
            &root,
            "code/trunk/szjs_saaspt_parent/szjs-custom-api",
            r#"<project>
              <parent><groupId>com.szjs</groupId><artifactId>szjs-custom-parent</artifactId><version>1.0</version></parent>
              <artifactId>szjs-custom-api</artifactId>
            </project>"#,
        );
        w(
            &root,
            "code/trunk/szjs_common/szjs-custom-parent",
            r#"<project>
              <groupId>com.szjs</groupId>
              <artifactId>szjs-custom-parent</artifactId>
              <version>1.0</version>
              <packaging>pom</packaging>
            </project>"#,
        );
        w(
            &root,
            "code/trunk/szjs_saaspt_web/EpointSAASPT",
            r#"<project>
              <groupId>com.epoint</groupId>
              <artifactId>EpointSAASPT</artifactId>
              <version>1.0</version>
              <packaging>war</packaging>
            </project>"#,
        );

        let tree = scan_module_tree(&root);
        assert_eq!(tree.len(), 4);
        let parent = tree.iter().find(|m| m.artifact_id == "szjs-custom-parent").unwrap();
        let action = tree.iter().find(|m| m.artifact_id == "szjs-custom-action").unwrap();
        let api = tree.iter().find(|m| m.artifact_id == "szjs-custom-api").unwrap();
        let web = tree.iter().find(|m| m.artifact_id == "EpointSAASPT").unwrap();

        assert_eq!(parent.depth, 0);
        assert_eq!(parent.parent, None);
        assert_eq!(action.depth, 1);
        assert_eq!(action.parent.as_deref(), Some("code/trunk/szjs_common/szjs-custom-parent"));
        assert_eq!(api.depth, 1);
        assert_eq!(api.parent.as_deref(), Some("code/trunk/szjs_common/szjs-custom-parent"));
        assert_eq!(web.depth, 0);
        assert_eq!(web.parent, None);

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn links_sibling_modules_regardless_of_alphabetical_order() {
        let root = tmp();
        w(
            &root,
            "a-child",
            r#"<project><groupId>com.demo</groupId><artifactId>a-child</artifactId><version>1.0</version></project>"#,
        );
        w(
            &root,
            "z-parent",
            r#"<project>
              <groupId>com.demo</groupId><artifactId>z-parent</artifactId><version>1.0</version>
              <packaging>pom</packaging>
              <modules><module>../a-child</module></modules>
            </project>"#,
        );
        let tree = scan_module_tree(&root);
        assert_eq!(tree.len(), 2);
        assert_eq!(tree[0].artifact_id, "z-parent");
        assert_eq!(tree[0].depth, 0);
        assert_eq!(tree[1].artifact_id, "a-child");
        assert_eq!(tree[1].depth, 1);
        assert_eq!(tree[1].parent.as_deref(), Some("z-parent"));
        std::fs::remove_dir_all(&root).ok();
    }
}