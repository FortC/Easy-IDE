import { api } from "../ipc/tauri";
import { useEditorStore } from "../stores/editor";
import { useVaultStore } from "../stores/vault";
import { useUiStore, type OperationReport } from "../stores/ui";

export interface VcsExecResponse {
  command: string;
  output: string;
  summary: string;
  files: { status: string; path: string }[];
  file_count: number;
  conflicts: number;
  revision?: string;
  duration_ms: number;
}

const ACTION_LABELS: Record<string, string> = {
  update: "SVN 更新",
  update_all: "SVN 更新整个仓库",
  update_rev: "SVN 切换版本",
  pull: "Git 拉取",
  pull_rebase: "Git Rebase 拉取",
  push: "Git 推送",
  fetch: "Git 抓取",
  add: "加入版本控制",
  unstage: "取消暂存",
  commit: "提交更改",
  commit_push: "提交并推送",
  commit_amend: "追加提交",
  commit_amend_push: "追加提交并推送",
  revert: "回滚还原",
  cleanup: "SVN 清理锁",
  stash: "暂存更改 (Stash)",
  stash_pop: "恢复暂存 (Stash Pop)",
  checkout: "切换分支",
  create_branch: "新建并切换分支",
  merge: "合并分支",
  delete_branch: "删除分支",
  switch: "SVN 切换分支",
  ignore: "加入忽略列表",
  lock: "SVN 锁定文件",
  unlock: "SVN 解锁文件",
  delete_keep_local: "移出 SVN 控制",
  resolve_mine: "冲突解决（保留本地）",
  resolve_theirs: "冲突解决（采用远端）",
};

/** 构造可供通知条与操作明细弹窗共用的结构化执行报告 */
export function buildVcsReport(label: string, res: VcsExecResponse): OperationReport {
  const kind = res.conflicts > 0 ? "warning" : "success";
  const summary =
    res.summary ||
    res.output.split("\n").find((l) => l.trim()) ||
    `${label}已完成`;
  return {
    title: label,
    summary,
    kind,
    command: res.command,
    output: res.output,
    files: res.files,
    revision: res.revision,
    durationMs: res.duration_ms,
  };
}

export function buildVcsErrorReport(label: string, err: unknown): OperationReport {
  const raw = String(err).replace(/^Error:\s*/i, "").trim();
  const first = raw.split("\n").find((l) => l.trim()) || "命令执行异常";
  return {
    title: `${label}失败`,
    summary: first,
    kind: "error",
    output: raw,
  };
}

/** 统一推送成功/冲突通知（带点击查看文件明细与完整日志） */
export function notifyVcsSuccess(label: string, res: VcsExecResponse): OperationReport {
  const ui = useUiStore();
  const rep = buildVcsReport(label, res);
  const hasDetail = (res.files && res.files.length > 0) || !!res.output.trim();
  ui.notify(rep.summary, rep.kind, { detail: hasDetail ? rep : undefined });
  window.dispatchEvent(new Event("emd-vcs-refreshed"));
  return rep;
}

/** 统一推送失败通知（附完整 stderr 便于排查认证/冲突/锁问题） */
export function notifyVcsError(label: string, err: unknown): OperationReport {
  const ui = useUiStore();
  const rep = buildVcsErrorReport(label, err);
  const brief = rep.summary.length > 90 ? rep.summary.slice(0, 90) + "…" : rep.summary;
  ui.notify(`${label}失败：${brief}`, "error", { detail: rep });
  return rep;
}

/** 磁盘内容因更新/回滚/切分支变化后，同步刷新编辑器中已打开的相关标签 */
export async function reloadOpenTabsAfterVcs(paths: string[], forceAll = false) {
  const editor = useEditorStore();
  const targets = editor.tabs.filter((tab) => {
    const d = editor.docs[tab];
    if (!d || d.unloaded) return false;
    if (forceAll) return !editor.tabDirty(tab);
    return paths.some((p) => {
      const norm = p.replace(/\\/g, "/").replace(/\/+$/, "");
      return tab === norm || tab.startsWith(norm + "/");
    });
  });
  for (const tab of targets) {
    try {
      const content = await api.readTextFile(tab);
      editor.reloadDoc(tab, content);
    } catch {
      /* 文件可能已不存在，忽略 */
    }
  }
}

/** 左侧目录树右键快捷触发 VCS 命令（懒加载模块，不增加首屏体积） */
export async function runTreeVcsAction(
  action: string,
  paths: string[],
  opts?: { message?: string; confirmText?: string },
): Promise<boolean> {
  const vault = useVaultStore();
  const ui = useUiStore();
  const confirmText =
    opts?.confirmText ??
    (action === "revert"
      ? `确定回滚「${paths.length ? paths.join("、") : "当前选区"}」？未提交的本地修改将被丢弃！`
      : undefined);
  if (confirmText && !(await ui.confirm(confirmText, { title: "确认回滚", danger: true }))) return false;

  const msg = (opts?.message ?? "").trim();
  if ((action === "commit" || action === "commit_push") && !msg) {
    ui.notify("请先填写提交说明", "error");
    return false;
  }

  const label = ACTION_LABELS[action] ?? action;
  const scopeHint = paths.length > 0 ? `（${paths.length} 项）` : "";
  ui.busyTask = `正在执行 ${label}${scopeHint}…`;
  try {
    const res = await api.vcsExecAction(
      action,
      paths,
      msg || null,
      null,
      vault.vcsPreferred || null,
    );
    await vault.refreshVcs();
    if (["update", "update_all", "pull", "revert", "stash", "stash_pop", "checkout"].includes(action)) {
      await vault.refreshTree();
      await reloadOpenTabsAfterVcs(paths, paths.length === 0 || action !== "revert");
    }
    notifyVcsSuccess(label, res);
    return true;
  } catch (err) {
    notifyVcsError(label, err);
    return false;
  } finally {
    ui.busyTask = "";
  }
}
