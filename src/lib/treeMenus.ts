import { invoke } from "@tauri-apps/api/core";
import type { DropItem } from "../components/common/DropdownMenu.vue";
import type { BuildTarget, FsEntry } from "../types";
import { api } from "../ipc/tauri";
import { useConsoleStore } from "../stores/console";
import { useEditorStore } from "../stores/editor";
import { useNotesIndexStore } from "../stores/notesIndex";
import { useUiStore } from "../stores/ui";
import { useVaultStore } from "../stores/vault";
import { t, tf } from "../i18n";

export function buildKindLabel(b: BuildTarget): string {
  return b.kind === "maven" ? "Maven" : b.kind === "gradle" ? "Gradle" : b.pm || "npm";
}

export function buildTargetsMenuItems(builds: BuildTarget[]): DropItem[] {
  const items: DropItem[] = builds.map((b, i) => ({
    key: `build-target:${i}`,
    label: `${buildKindLabel(b)} · ${b.name || t("bcmd.rootName")}`,
    icon: b.kind === "npm" ? "zap" : "package",
    hint: b.kind === "npm" ? b.pm : b.kind,
  }));
  items.push({ key: "sep-b", label: "", separator: true });
  items.push({ key: "build-back", label: t("bcmd.back"), icon: "chevrons-left" });
  return items;
}

export function buildRootMenuItems(ctx: {
  entry: FsEntry | null;
  builds: BuildTarget[];
  vcsKind: string;
  vcsBranch: string;
  multiCount: number;
  multiSelected: Record<string, true>;
}): DropItem[] {
  const e = ctx.entry;
  const newItems: DropItem[] = [
    { key: "new-file", label: t("fe.newFile"), icon: "file-plus" },
    { key: "new-folder", label: t("fe.newFolder"), icon: "folder-plus" },
  ];
  const pathOps: DropItem[] = [
    { key: "reveal", label: t("fe.reveal"), icon: "folder-open" },
    { key: "copy-rel", label: t("fe.copyRel"), icon: "copy" },
    { key: "copy-abs", label: t("fe.copyAbs"), icon: "link" },
  ];
  const vcsItems: DropItem[] =
    ctx.vcsKind !== "none"
      ? [
          { key: "sep-v", label: "", separator: true },
          {
            key: "vcs-menu",
            label: ctx.vcsKind === "svn" ? "SVN 版本控制" : "Git 版本控制",
            icon: "git-branch",
            hint: ctx.vcsBranch || ctx.vcsKind.toUpperCase(),
            hasSubmenu: true,
          },
        ]
      : [];
  const buildItems: DropItem[] = ctx.builds.length
    ? [
        { key: "sep-b", label: "", separator: true },
        {
          key: "build-menu",
          label: t("bcmd.menu"),
          icon: "hammer",
          hint: [...new Set(ctx.builds.map(buildKindLabel))].join(" · "),
          hasSubmenu: true,
        },
      ]
    : [];
  const batchItem: DropItem[] =
    ctx.multiCount > 1
      ? [
          {
            key: "batchDelete",
            label: t("fe.batchDelete").replace("{}", String(ctx.multiCount)),
            icon: "trash-2",
            danger: true,
          },
        ]
      : [];
  const pkgBatchItems: DropItem[] = e
    ? [
        { key: "sep-pkg", label: "", separator: true },
        {
          key: "pkg-add",
          label:
            ctx.multiCount > 1 && ctx.multiSelected[e.path]
              ? `将已选 ${ctx.multiCount} 项加入打包批次`
              : "加入打包批次",
          icon: "archive",
        },
        { key: "pkg-open", label: "管理打包批次 / 生成增量包…", icon: "package" },
      ]
    : [];
  const aiCtxItem: DropItem[] = e
    ? [
        {
          key: "ai-add",
          label:
            ctx.multiCount > 1 && ctx.multiSelected[e.path]
              ? `将已选 ${ctx.multiCount} 项加入 AI 对话`
              : "加入 AI 对话上下文",
          icon: "zap",
          hint: "@引用",
        },
        { key: "sep-ai", label: "", separator: true },
      ]
    : [];
  if (!e) {
    return [
      ...newItems,
      { key: "sep-p", label: "", separator: true },
      { key: "reveal", label: t("fe.reveal"), icon: "folder-open" },
      { key: "copy-abs", label: t("fe.copyAbs"), icon: "link" },
      { key: "sep-i", label: "", separator: true },
      { key: "paste-files", label: "粘贴剪贴板文件 (Ctrl+V)", icon: "copy" },
      { key: "import", label: t("fe.import"), icon: "download" },
      ...vcsItems,
      ...buildItems,
    ];
  }
  if (e.is_dir) {
    return [
      ...aiCtxItem,
      ...newItems,
      { key: "rename", label: t("fe.rename"), icon: "pencil" },
      { key: "sep-p", label: "", separator: true },
      { key: "open-new-win", label: "在独立新窗口中打开此目录", icon: "external-link" },
      ...pathOps,
      { key: "sep-i", label: "", separator: true },
      { key: "paste-files", label: "粘贴剪贴板文件 (Ctrl+V)", icon: "copy" },
      { key: "import", label: t("fe.import"), icon: "download" },
      ...vcsItems,
      ...buildItems,
      ...pkgBatchItems,
      { key: "sep", label: "", separator: true },
      ...(batchItem.length ? batchItem : [{ key: "delete", label: t("fe.delete"), icon: "trash-2", danger: true }]),
    ];
  }
  return [
    ...aiCtxItem,
    { key: "rename", label: t("fe.rename"), icon: "pencil" },
    { key: "duplicate", label: t("fe.duplicate"), icon: "copy" },
    { key: "paste-files", label: "粘贴剪贴板文件到所在目录 (Ctrl+V)", icon: "copy" },
    { key: "sep-p", label: "", separator: true },
    ...pathOps,
    ...vcsItems,
    ...buildItems,
    ...pkgBatchItems,
    { key: "sep", label: "", separator: true },
    ...(batchItem.length ? batchItem : [{ key: "delete", label: t("fe.delete"), icon: "trash-2", danger: true }]),
  ];
}

export async function openDirInNewWindow(root: string, relPath: string, name: string): Promise<void> {
  const ui = useUiStore();
  const sep = root.includes("\\") ? "\\" : "/";
  const abs = `${root.replace(/[\\/]+$/, "")}${sep}${relPath.replace(/\//g, sep)}`;
  try {
    await invoke("open_in_new_window", { path: abs });
    ui.notify(`已在独立新窗口中打开「${name}」`, "success");
  } catch (err) {
    ui.notify(String(err), "error");
  }
}

export function buildGoalMenuItems(b: BuildTarget): DropItem[] {
  const pm = b.pm === "pnpm" ? "pnpm" : b.pm === "yarn" ? "yarn" : "npm";
  const prefix = b.dir
    ? pm === "yarn"
      ? `yarn --cwd ${b.dir}`
      : pm === "pnpm"
        ? `pnpm --dir ${b.dir}`
        : `npm --prefix ${b.dir}`
    : pm;
  let goals: { args: string; label: string; hint: string }[];
  if (b.kind === "maven") {
    const f = `mvn -f ${b.file}`;
    goals = [
      { args: "compile", label: t("bcmd.compile"), hint: `${f} compile` },
      { args: "test", label: t("bcmd.test"), hint: `${f} test` },
      { args: "package", label: t("bcmd.package"), hint: `${f} package` },
      { args: "install -DskipTests", label: t("bcmd.installSkip"), hint: `${f} install -DskipTests` },
      { args: "install", label: t("bcmd.install"), hint: `${f} install` },
      { args: "clean", label: t("bcmd.clean"), hint: `${f} clean` },
      { args: "dependency:tree", label: t("bcmd.depTree"), hint: `${f} dependency:tree` },
    ];
  } else if (b.kind === "gradle") {
    const g = b.dir ? `gradle -p ${b.dir}` : "gradle";
    goals = [
      { args: "build", label: t("bcmd.build"), hint: `${g} build` },
      { args: "test", label: t("bcmd.test"), hint: `${g} test` },
      { args: "assemble", label: t("bcmd.assemble"), hint: `${g} assemble` },
      { args: "run", label: t("bcmd.run"), hint: `${g} run` },
      { args: "clean", label: t("bcmd.clean"), hint: `${g} clean` },
      { args: "dependencies", label: t("bcmd.deps"), hint: `${g} dependencies` },
    ];
  } else {
    const scripts = b.scripts.length ? b.scripts : ["build", "test"];
    goals = scripts.map((s) => ({ args: s, label: s, hint: `${prefix} run ${s}` }));
  }
  const items: DropItem[] = goals.map((g) => ({
    key: `build-goal:${g.args}`,
    label: g.label,
    icon: "play",
    hint: g.hint,
  }));
  items.push({ key: "sep-c", label: "", separator: true });
  items.push({ key: "build-custom", label: t("bcmd.custom"), icon: "terminal" });
  items.push({ key: "sep-b", label: "", separator: true });
  items.push({ key: "build-back", label: t("bcmd.back"), icon: "chevrons-left" });
  return items;
}

export function vcsSubMenuItems(isSvn: boolean, isFile = false, hasTarget = true): DropItem[] {
  const items: DropItem[] = isSvn
    ? [
        { key: "vcs:update", label: hasTarget ? "更新当前项 (SVN Update)" : "更新项目 (SVN Update)", icon: "download" },
        ...(hasTarget ? [{ key: "vcs:update_all", label: "更新整个仓库 (Update All)", icon: "refresh-cw" }] : []),
        { key: "vcs:commit", label: "提交更改 (SVN Commit)…", icon: "check" },
        { key: "vcs:revert", label: "回滚 / 还原 (SVN Revert)", icon: "refresh-cw", danger: true },
        ...(isFile ? [{ key: "vcs:diff", label: "查看变更差异 (Diff)", icon: "file-diff" }] : []),
        { key: "vcs:add", label: "加入版本控制 (SVN Add)", icon: "plus" },
        { key: "vcs:cleanup", label: "清理锁 (SVN Cleanup)", icon: "wrench" },
      ]
    : [
        { key: "vcs:pull", label: "拉取更新 (Git Pull)", icon: "download" },
        { key: "vcs:commit", label: "提交更改 (Git Commit)…", icon: "check" },
        { key: "vcs:commit_push", label: "提交并推送 (Commit & Push)…", icon: "rocket" },
        { key: "vcs:push", label: "推送到远端 (Git Push)", icon: "rocket" },
        { key: "vcs:revert", label: "回滚 / 还原 (Git Revert)", icon: "refresh-cw", danger: true },
        ...(isFile ? [{ key: "vcs:diff", label: "查看变更差异 (Diff)", icon: "file-diff" }] : []),
        { key: "vcs:add", label: "暂存 / 加入 (Git Add)", icon: "plus" },
        { key: "vcs:stash", label: "暂存工作区 (Git Stash)", icon: "archive" },
        { key: "vcs:stash_pop", label: "恢复暂存 (Stash Pop)", icon: "external-link" },
      ];
  items.push({ key: "sep-v", label: "", separator: true });
  items.push({ key: "vcs:panel", label: "打开版本控制面板", icon: "git-branch" });
  items.push({ key: "build-back", label: t("bcmd.back"), icon: "chevrons-left" });
  return items;
}

export async function execTreeBuildGoal(b: BuildTarget, goal: string, custom: boolean): Promise<void> {
  const consoleStore = useConsoleStore();
  const ui = useUiStore();
  try {
    const r = await api.buildGoalRun({ kind: b.kind, dir: b.dir, goal, custom });
    consoleStore.trackSpawned(r.id, r.command, {
      action: `build:${b.kind}:${b.dir}:${goal}`,
      label: `${buildKindLabel(b)}${b.name ? " · " + b.name : ""}`,
    });
    ui.consoleTab = "output";
    ui.consoleVisible = true;
  } catch (err) {
    ui.notify(`${t("bcmd.fail")}: ${err}`, "error");
  }
}

/** 以下为目录树文件 CRUD / 批次 / 刷新懒加载实现（自带完整中文化成功与失败反馈，不占首屏包） */
export async function treeCreateFolder(parent: string | null, name: string): Promise<void> {
  const vault = useVaultStore();
  const ui = useUiStore();
  try {
    await api.createFolder(parent, name);
    await vault.refreshDir(parent || "");
    ui.notify(`已新建文件夹「${name}」`, "success");
  } catch (err) {
    ui.notify(`新建文件夹失败：${err}`, "error");
  }
}

export async function treeCreateFile(parent: string | null, name: string): Promise<void> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  const ui = useUiStore();
  const clean = name.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  if (!clean) return;
  const rel = parent ? `${parent}/${clean}` : clean;
  try {
    if (await api.pathExists(rel)) {
      ui.notify(`${t("fe.exists")}: ${rel}`, "error");
      return;
    }
    await api.writeTextFile(rel, "");
    await vault.refreshParents(rel);
    await editor.openNote(rel);
    ui.view = "editor";
    ui.notify(`已新建文件「${clean}」`, "success");
  } catch (err) {
    ui.notify(`新建文件失败：${err}`, "error");
  }
}

export async function treeRenameEntry(entry: FsEntry, name: string): Promise<void> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  const indexStore = useNotesIndexStore();
  const ui = useUiStore();
  try {
    const newPath = await api.renamePath(entry.path, name);
    editor.renamePath(entry.path, newPath);
    await vault.refreshParents(newPath);
    await indexStore.rebuild();
    ui.notify(`已重命名为「${name}」`, "success");
  } catch (err) {
    ui.notify(`重命名失败：${err}`, "error");
  }
}

export async function treeDeleteEntry(entry: FsEntry): Promise<void> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  const indexStore = useNotesIndexStore();
  const ui = useUiStore();
  if (!(await ui.confirm(`${tf("fe.confirmDel", { name: entry.name })}`, { title: t("fe.delete"), danger: true }))) {
    return;
  }
  try {
    await api.deletePath(entry.path);
    editor.removePath(entry.path);
    await vault.refreshParents(entry.path);
    await indexStore.rebuild();
    ui.notify(`已将「${entry.name}」移入回收站`, "success");
  } catch (err) {
    ui.notify(`删除失败：${err}`, "error");
  }
}

export async function treeDuplicateFile(entry: FsEntry): Promise<void> {
  const vault = useVaultStore();
  const indexStore = useNotesIndexStore();
  const ui = useUiStore();
  try {
    await api.duplicateFile(entry.path);
    await vault.refreshParents(entry.path);
    await indexStore.rebuild();
    ui.notify(`已创建副本「${entry.name}」`, "success");
  } catch (err) {
    ui.notify(`复制副本失败：${err}`, "error");
  }
}

export async function treeBatchDelete(): Promise<void> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  const indexStore = useNotesIndexStore();
  const ui = useUiStore();
  if (vault.multiCount <= 0) return;
  const targets = vault.multiSelectedPaths;
  if (!(await ui.confirm(t("fe.batchDelete").replace("{}", String(targets.length)) + " ?", { title: t("fe.delete"), danger: true }))) {
    return;
  }
  try {
    await api.deleteFiles(targets);
    for (const p of targets) {
      editor.removePath(p);
      await vault.refreshParents(p);
    }
    vault.clearMultiSelect();
    await indexStore.rebuild();
    ui.notify(`已将 ${targets.length} 个文件移入回收站`, "success");
  } catch (err) {
    ui.notify(`批量删除失败：${err}`, "error");
  }
}

export async function treeEnqueuePkgBatch(targets: string[]): Promise<void> {
  if (!targets.length) return;
  const vault = useVaultStore();
  const ui = useUiStore();
  try {
    const { usePkgBatchStore } = await import("../stores/pkgBatch");
    const res = await usePkgBatchStore().addFiles(targets);
    vault.clearMultiSelect();
    ui.notify(`已加入批次「${res.batch.name}」（新增 ${res.added} 项，共 ${res.total} 项）`, "success");
  } catch (err) {
    ui.notify(`加入批次失败：${err}`, "error");
  }
}

export async function treeRefreshWithNotice(): Promise<void> {
  const vault = useVaultStore();
  const ui = useUiStore();
  await vault.refreshTree();
  ui.notify("项目目录树已刷新", "success");
}
