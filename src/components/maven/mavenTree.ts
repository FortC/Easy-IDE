import type { PomModuleNode } from "../../types";

export interface MavenTreeNode {
  kind: "module" | "folder";
  /** 唯一键：模块为 rel_path；目录分组为 `dir:${path}` */
  key: string;
  label: string;
  path: string;
  module?: PomModuleNode;
  children: MavenTreeNode[];
}

export interface QuickGoal {
  label: string;
  goal: string;
  desc: string;
  icon: string;
  featured?: boolean;
  bg?: boolean;
  readyPattern?: string;
}

export interface PluginItem {
  key: string;
  shortName: string;
  version: string;
  goals: { goal: string; bg?: boolean; readyPattern?: string }[];
}

/** 标准 9 阶段生命周期（对标 IDEA Maven 工具窗） */
export const LIFECYCLES = [
  { goal: "clean", desc: "清理 target" },
  { goal: "validate", desc: "校验工程" },
  { goal: "compile", desc: "编译源码" },
  { goal: "test", desc: "运行单测" },
  { goal: "package", desc: "打包工件" },
  { goal: "verify", desc: "集成验证" },
  { goal: "install", desc: "安装到本地仓" },
  { goal: "site", desc: "生成站点文档" },
  { goal: "deploy", desc: "发布远程仓库" },
] as const;

const KNOWN_PLUGIN_GOALS: Record<string, { goal: string; bg?: boolean; readyPattern?: string }[]> = {
  "spring-boot": [
    { goal: "spring-boot:run", bg: true, readyPattern: "Started\\s+\\S+\\s+in\\s+[0-9.]+\\s+seconds" },
    { goal: "spring-boot:repackage" },
    { goal: "spring-boot:build-info" },
  ],
  tomcat7: [
    { goal: "tomcat7:run", bg: true, readyPattern: "Starting ProtocolHandler|Server startup in" },
    { goal: "tomcat7:run-war", bg: true, readyPattern: "Starting ProtocolHandler|Server startup in" },
    { goal: "tomcat7:redeploy" },
  ],
  jetty: [{ goal: "jetty:run", bg: true, readyPattern: "Started Jetty Server" }],
  compiler: [{ goal: "compiler:compile" }, { goal: "compiler:testCompile" }],
  surefire: [{ goal: "surefire:test" }],
  war: [{ goal: "war:war" }, { goal: "war:exploded" }],
  jar: [{ goal: "jar:jar" }],
  resources: [{ goal: "resources:resources" }, { goal: "resources:testResources" }],
  dependency: [
    { goal: "dependency:tree" },
    { goal: "dependency:analyze" },
    { goal: "dependency:copy-dependencies" },
    { goal: "dependency:sources" },
  ],
  clean: [{ goal: "clean:clean" }],
  install: [{ goal: "install:install" }],
  deploy: [{ goal: "deploy:deploy" }],
  "mybatis-generator": [{ goal: "mybatis-generator:generate" }],
  assembly: [{ goal: "assembly:single" }],
  shade: [{ goal: "shade:shade" }],
  enforcer: [{ goal: "enforcer:enforce" }],
};

export function quickGoalsFor(m: PomModuleNode): QuickGoal[] {
  const list: QuickGoal[] = [];
  if (m.is_boot_app) {
    list.push({
      label: "spring-boot:run",
      goal: "spring-boot:run",
      desc: "启动 Spring Boot",
      icon: "rocket",
      featured: true,
      bg: true,
      readyPattern: "Started\\s+\\S+\\s+in\\s+[0-9.]+\\s+seconds",
    });
  }
  if (m.has_tomcat || m.packaging === "war") {
    list.push({
      label: "tomcat7:run",
      goal: "tomcat7:run",
      desc: "Tomcat 启动 Web",
      icon: "rocket",
      featured: true,
      bg: true,
      readyPattern: "Starting ProtocolHandler|Server startup in",
    });
  }
  if (m.has_jetty) {
    list.push({
      label: "jetty:run",
      goal: "jetty:run",
      desc: "Jetty 启动 Web",
      icon: "rocket",
      featured: true,
      bg: true,
      readyPattern: "Started Jetty Server",
    });
  }
  list.push(
    { label: "clean compile", goal: "clean compile", desc: "清理并编译", icon: "hammer" },
    { label: "clean package", goal: "clean package", desc: "清理并打包", icon: "package" },
    { label: "clean install", goal: "clean install", desc: "清理并安装", icon: "download" },
    {
      label: "极速 install",
      goal: "clean install -Dmaven.javadoc.skip=true -Dmaven.source.skip=true",
      desc: "跳过文档/源码",
      icon: "zap",
    },
    { label: "dependency:tree", goal: "dependency:tree", desc: "打印依赖树", icon: "layers" },
    { label: "dependency:analyze", goal: "dependency:analyze", desc: "分析冗余依赖", icon: "search" },
    { label: "dependency:sources", goal: "dependency:sources", desc: "下载源码包", icon: "book" },
    { label: "effective-pom", goal: "help:effective-pom", desc: "查看生效 POM", icon: "file-code" },
  );
  return list;
}

function pluginPrefixOf(artifactId: string): string {
  return artifactId
    .replace(/^maven-/, "")
    .replace(/-maven-plugin$/, "")
    .replace(/-plugin$/, "");
}

export function pluginsFor(m: PomModuleNode): PluginItem[] {
  const raw = m.plugins ?? [];
  const seen = new Set<string>();
  const out: PluginItem[] = [];
  for (const p of raw) {
    if (!p.artifact_id || seen.has(p.artifact_id)) continue;
    seen.add(p.artifact_id);
    const shortName = pluginPrefixOf(p.artifact_id);
    const goals = KNOWN_PLUGIN_GOALS[shortName] ?? [{ goal: `${shortName}:help` }];
    out.push({
      key: p.artifact_id,
      shortName,
      version: p.version,
      goals,
    });
  }
  return out;
}

function parentDirSegments(relPath: string): string[] {
  if (!relPath || relPath === ".") return [];
  const parts = relPath.replace(/\\/g, "/").split("/").filter(Boolean);
  parts.pop();
  return parts;
}

function commonPrefix(lists: string[][]): string[] {
  if (!lists.length) return [];
  let len = lists[0].length;
  for (let i = 1; i < lists.length; i++) {
    len = Math.min(len, lists[i].length);
    for (let j = 0; j < len; j++) {
      if (lists[i][j] !== lists[0][j]) {
        len = j;
        break;
      }
    }
  }
  return lists[0].slice(0, len);
}

/**
 * 对没有共同父 pom.xml 的顶层模块按左侧目录结构归组：
 * 例如 `code/trunk/szjs_saaspt_parent/{action,api,service,util}` + `code/trunk/szjs_saaspt_web/EpointSAASPT`
 * → `EpointSAASPT`（顶层独立） + `szjs_saaspt_parent`（目录父分组，下挂 4 个子模块）。
 */
function groupByDirectory(nodes: MavenTreeNode[], stripPrefixLen: number): MavenTreeNode[] {
  if (nodes.length < 2) return nodes;
  const buckets = new Map<string, { fullDir: string; items: MavenTreeNode[] }>();
  const ungrouped: MavenTreeNode[] = [];

  for (const n of nodes) {
    const segs = parentDirSegments(n.path);
    if (segs.length <= stripPrefixLen) {
      ungrouped.push(n);
      continue;
    }
    const seg = segs[stripPrefixLen];
    const fullDir = segs.slice(0, stripPrefixLen + 1).join("/");
    let b = buckets.get(seg);
    if (!b) {
      b = { fullDir, items: [] };
      buckets.set(seg, b);
    }
    b.items.push(n);
  }

  const out: MavenTreeNode[] = [...ungrouped];
  for (const [seg, b] of buckets) {
    if (b.items.length >= 2) {
      out.push({
        kind: "folder",
        key: `dir:${b.fullDir}`,
        label: seg,
        path: b.fullDir,
        children: groupByDirectory(b.items, stripPrefixLen + 1),
      });
    } else {
      out.push(...b.items);
    }
  }

  out.sort((a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base" }));
  return out;
}

/** 将后端返回的平铺 DFS 列表重建为真正的递归父子模块树（兼容真实 parent pom 与纯目录分组） */
export function buildMavenTree(list: PomModuleNode[]): MavenTreeNode[] {
  if (!list.length) return [];
  const byPath = new Map<string, MavenTreeNode>();
  for (const m of list) {
    byPath.set(m.rel_path, {
      kind: "module",
      key: m.rel_path,
      label: m.artifact_id || m.rel_path,
      path: m.rel_path,
      module: m,
      children: [],
    });
  }

  const roots: MavenTreeNode[] = [];
  for (const m of list) {
    const node = byPath.get(m.rel_path)!;
    if (m.parent && byPath.has(m.parent) && m.parent !== m.rel_path) {
      byPath.get(m.parent)!.children.push(node);
    } else {
      roots.push(node);
    }
  }

  // 若存在多个顶层模块且都不是工作区根 "."，检查能否按左侧共有父目录（如 szjs_saaspt_parent）建立层级
  if (roots.length >= 2 && !roots.some((r) => r.path === ".")) {
    const dirLists = roots.map((r) => parentDirSegments(r.path));
    const prefix = commonPrefix(dirLists);
    const allSameDir = dirLists.every((d) => d.length === prefix.length);
    if (allSameDir && prefix.length > 0) {
      // 全部模块都在同一个非根子目录下（如仅打开 szjs_saaspt_parent/*），保留最后一级目录作父分组
      const folderPath = prefix.join("/");
      return [
        {
          kind: "folder",
          key: `dir:${folderPath}`,
          label: prefix[prefix.length - 1],
          path: folderPath,
          children: roots,
        },
      ];
    }
    return groupByDirectory(roots, prefix.length);
  }

  return roots;
}

/** 递归筛选：子节点命中时自动保留其父级链路 */
export function filterMavenTree(nodes: MavenTreeNode[], rawQuery: string): MavenTreeNode[] {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return nodes;
  const out: MavenTreeNode[] = [];
  for (const n of nodes) {
    const m = n.module;
    const selfHit =
      n.label.toLowerCase().includes(q) ||
      n.path.toLowerCase().includes(q) ||
      (m ? m.group_id.toLowerCase().includes(q) || m.artifact_id.toLowerCase().includes(q) : false);
    if (selfHit) {
      out.push(n);
      continue;
    }
    if (n.children.length) {
      const sub = filterMavenTree(n.children, q);
      if (sub.length) {
        out.push({ ...n, children: sub });
      }
    }
  }
  return out;
}

/** 统计节点下的真实模块数（供目录分组徽标展示） */
export function countModules(node: MavenTreeNode): number {
  let n = node.kind === "module" ? 1 : 0;
  for (const c of node.children) n += countModules(c);
  return n;
}
