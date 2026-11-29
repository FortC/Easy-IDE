/**
 * 编辑器 VCS 增强（全懒加载，零首屏体积）：
 * 1. 行级变更标记：按 Git / SVN diff 在修改/新增/删除行渲染背景色 + 左侧色条（仿 IDEA Gutter）
 * 2. 提交追溯（Annotate / Blame）：按需开启左侧提交记录槽，显示每行「版本号 · 作者 · 日期」，点击即可查看该次提交的完整日志与 Diff
 * 3. 单行提交快查：点击工具栏小按钮直接定位并弹出当前光标行对应的提交记录与 Diff
 */

import { invoke } from "@tauri-apps/api/core";
import { RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, GutterMarker, gutter, type DecorationSet } from "@codemirror/view";
import { api } from "../ipc/tauri";
import { useVaultStore } from "../stores/vault";
import { useUiStore } from "../stores/ui";

export interface LineChange {
  line: number;
  kind: "added" | "modified" | "deleted";
}

export interface BlameLine {
  line: number;
  rev: string;
  author: string;
  date: string;
  summary: string;
}

const addedLineDeco = Decoration.line({ class: "cm-vcs-added" });
const modifiedLineDeco = Decoration.line({ class: "cm-vcs-modified" });
const deletedLineDeco = Decoration.line({ class: "cm-vcs-deleted" });

const setLineChangesEffect = StateEffect.define<LineChange[]>();
const setBlameEffect = StateEffect.define<{ enabled: boolean; rows: BlameLine[] }>();

const vcsLineDecoField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    for (const e of tr.effects) {
      if (e.is(setLineChangesEffect)) {
        const builder = new RangeSetBuilder<Decoration>();
        const total = tr.state.doc.lines;
        const sorted = [...e.value].sort((a, b) => a.line - b.line);
        const seen = new Set<number>();
        for (const item of sorted) {
          if (item.line < 1 || item.line > total || seen.has(item.line)) continue;
          seen.add(item.line);
          const pos = tr.state.doc.line(item.line).from;
          const d =
            item.kind === "added"
              ? addedLineDeco
              : item.kind === "deleted"
                ? deletedLineDeco
                : modifiedLineDeco;
          builder.add(pos, pos, d);
        }
        return builder.finish();
      }
    }
    return tr.docChanged ? deco.map(tr.changes) : deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

interface BlameState {
  enabled: boolean;
  byLine: Map<number, BlameLine>;
}

const blameStateField = StateField.define<BlameState>({
  create: () => ({ enabled: false, byLine: new Map() }),
  update(val, tr) {
    for (const e of tr.effects) {
      if (e.is(setBlameEffect)) {
        const map = new Map<number, BlameLine>();
        for (const r of e.value.rows) map.set(r.line, r);
        return { enabled: e.value.enabled, byLine: map };
      }
    }
    return val;
  },
});

// 单文件 Blame 缓存（避免同文件重复执行 git/svn blame）
const blameCache = new Map<string, BlameLine[]>();

export function clearBlameCache(path?: string) {
  if (path) blameCache.delete(path);
  else blameCache.clear();
}

function shortDate(d: string): string {
  if (!d) return "";
  return d.length >= 10 ? d.slice(5, 10) : d;
}

class BlameGutterMarker extends GutterMarker {
  constructor(
    readonly row: BlameLine | null,
    readonly sameAsPrev: boolean,
  ) {
    super();
  }
  eq(other: BlameGutterMarker): boolean {
    return (
      this.sameAsPrev === other.sameAsPrev &&
      this.row?.rev === other.row?.rev &&
      this.row?.author === other.row?.author &&
      this.row?.line === other.row?.line
    );
  }
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-blame-cell";
    const r = this.row;
    if (!r) return el;
    if (!r.rev) {
      el.classList.add("is-local");
      el.textContent = "本地修改";
      el.title = `第 ${r.line} 行：本地未提交修改（点击查看当前文件 Diff）`;
    } else {
      if (this.sameAsPrev) el.classList.add("is-cont");
      const who = r.author.length > 8 ? r.author.slice(0, 8) : r.author;
      const dt = shortDate(r.date);
      el.textContent = `${r.rev} ${who}${dt ? " " + dt : ""}`;
      el.title = [
        `第 ${r.line} 行 · ${r.rev}`,
        `作者：${r.author || "未知"}${r.date ? "  日期：" + r.date : ""}`,
        r.summary ? `说明：${r.summary}` : "",
        "点击查看本次提交完整详情与 Diff",
      ]
        .filter(Boolean)
        .join("\n");
    }
    el.dataset.blameLine = String(r.line);
    el.dataset.blameRev = r.rev;
    return el;
  }
}

export function createVcsEditorExtension(getPath: () => string): Extension {
  const blameGutter = gutter({
    class: "cm-blame-gutter",
    lineMarker(view, line) {
      const st = view.state.field(blameStateField);
      if (!st.enabled) return null;
      const ln = view.state.doc.lineAt(line.from).number;
      const cur = st.byLine.get(ln) ?? null;
      const prev = ln > 1 ? st.byLine.get(ln - 1) ?? null : null;
      const same = !!cur && !!prev && !!cur.rev && cur.rev === prev.rev;
      return new BlameGutterMarker(cur, same);
    },
    domEventHandlers: {
      mousedown(view, line, event) {
        const st = view.state.field(blameStateField);
        if (!st.enabled) return false;
        const ln = view.state.doc.lineAt(line.from).number;
        const row = st.byLine.get(ln);
        if (!row) return false;
        event.preventDefault();
        event.stopPropagation();
        void openCommitInspect(getPath(), row);
        return true;
      },
    },
  });

  const theme = EditorView.theme({
    /* 仿 IDEA 修改行/新增行背景色 + 左侧色条 */
    ".cm-line.cm-vcs-added": {
      backgroundColor: "var(--vcs-line-added-bg)",
      boxShadow: "inset 3px 0 0 var(--vcs-added)",
    },
    ".cm-line.cm-vcs-modified": {
      backgroundColor: "var(--vcs-line-modified-bg)",
      boxShadow: "inset 3px 0 0 var(--vcs-modified)",
    },
    ".cm-line.cm-vcs-deleted": {
      boxShadow: "inset 0 -2px 0 var(--vcs-conflict)",
    },
    /* 提交追溯（Annotate / Blame）左侧槽 */
    ".cm-blame-gutter": {
      borderRight: "1px solid var(--code-border, var(--background-modifier-border))",
      background: "var(--background-secondary)",
      fontFamily: "var(--font-mono)",
      fontSize: "11px",
      userSelect: "none",
    },
    ".cm-blame-gutter .cm-gutterElement": {
      padding: "0 6px",
      display: "flex",
      alignItems: "center",
      cursor: "pointer",
      whiteSpace: "nowrap",
    },
    ".cm-blame-gutter .cm-gutterElement:hover": {
      background: "var(--background-modifier-hover)",
    },
    ".cm-blame-cell": {
      color: "var(--text-muted)",
      maxWidth: "178px",
      overflow: "hidden",
      textOverflow: "ellipsis",
    },
    ".cm-blame-cell.is-cont": {
      opacity: "0.48",
    },
    ".cm-blame-cell.is-local": {
      color: "var(--vcs-added)",
      fontWeight: "600",
    },
  });

  return [vcsLineDecoField, blameStateField, blameGutter, theme];
}

/** 加载并刷新当前文件的行级修改标记（Git / SVN 自动识别） */
export async function refreshVcsLineChanges(view: EditorView, path: string): Promise<void> {
  if (!path) return;
  const vault = useVaultStore();
  if (vault.vcsKind === "none") {
    view.dispatch({ effects: setLineChangesEffect.of([]) });
    return;
  }
  try {
    const changes = await invoke<LineChange[]>("vcs_file_line_changes", {
      path,
      kind: vault.vcsPreferred || null,
    });
    view.dispatch({ effects: setLineChangesEffect.of(changes) });
  } catch {
    view.dispatch({ effects: setLineChangesEffect.of([]) });
  }
}

async function fetchBlameRows(path: string, force = false): Promise<BlameLine[]> {
  if (!force && blameCache.has(path)) {
    return blameCache.get(path)!;
  }
  const vault = useVaultStore();
  const rows = await invoke<BlameLine[]>("vcs_blame", {
    path,
    kind: vault.vcsPreferred || null,
  });
  blameCache.set(path, rows);
  return rows;
}

/** 开启/关闭左侧行级提交追溯槽 */
export async function setEditorBlameVisible(
  view: EditorView,
  path: string,
  enabled: boolean,
): Promise<boolean> {
  const ui = useUiStore();
  if (!enabled || !path) {
    view.dispatch({ effects: setBlameEffect.of({ enabled: false, rows: [] }) });
    return false;
  }
  const vault = useVaultStore();
  if (vault.vcsKind === "none") {
    ui.notify("当前项目未检测到 Git / SVN 仓库", "info");
    return false;
  }
  ui.busyTask = "正在读取行级提交记录…";
  try {
    const rows = await fetchBlameRows(path);
    view.dispatch({ effects: setBlameEffect.of({ enabled: true, rows }) });
    ui.notify("已开启提交追溯：点击左侧任意行的版本号即可查看该次提交详情", "success");
    return true;
  } catch (e) {
    ui.notify(`读取提交追溯失败：${String(e)}`, "error");
    return false;
  } finally {
    ui.busyTask = "";
  }
}

/** 一键查看指定行（如当前光标所在行）是哪次提交修改的 */
export async function inspectLineCommit(path: string, lineNo: number): Promise<void> {
  const ui = useUiStore();
  const vault = useVaultStore();
  if (!path) return;
  if (vault.vcsKind === "none") {
    ui.notify("当前项目未检测到 Git / SVN 仓库", "info");
    return;
  }
  ui.busyTask = `正在追溯第 ${lineNo} 行提交记录…`;
  try {
    const rows = await fetchBlameRows(path);
    const hit = rows.find((r) => r.line === lineNo);
    if (!hit) {
      ui.notify(`第 ${lineNo} 行暂无版本库提交记录（可能是新建未提交文件）`, "info");
      return;
    }
    await openCommitInspect(path, hit);
  } catch (e) {
    ui.notify(`查询第 ${lineNo} 行提交记录失败：${String(e)}`, "error");
  } finally {
    ui.busyTask = "";
  }
}

async function openCommitInspect(path: string, row: BlameLine): Promise<void> {
  const ui = useUiStore();
  const vault = useVaultStore();
  const fileName = path.split("/").pop() || path;

  if (!row.rev) {
    // 本地未提交行 → 直接展示当前文件相对仓库的本地差异
    try {
      const diff = await api.vcsDiff(path, vault.vcsPreferred || null);
      ui.openReport({
        title: `${fileName}:${row.line} · 本地未提交修改`,
        summary: `第 ${row.line} 行为本地尚未提交的修改`,
        kind: "info",
        output: diff || "（无文本差异，可能是新建未跟踪文件）",
      });
    } catch (e) {
      ui.notify(`第 ${row.line} 行为本地未提交修改（${String(e)}）`, "info");
    }
    return;
  }

  ui.busyTask = `正在读取提交 ${row.rev} 详情…`;
  try {
    const res = await api.vcsExecAction(
      "show_commit",
      [],
      null,
      row.rev,
      vault.vcsPreferred || null,
    );
    const meta = [
      row.rev,
      row.author ? `作者：${row.author}` : "",
      row.date ? `日期：${row.date}` : "",
      row.summary || "",
    ]
      .filter(Boolean)
      .join(" · ");
    ui.openReport({
      title: `${fileName}:${row.line} 提交追溯`,
      summary: meta,
      kind: "success",
      revision: row.rev,
      command: res.command,
      output: res.output || "（该提交无文本差异）",
      durationMs: res.duration_ms,
    });
  } catch (e) {
    ui.notify(`读取提交 ${row.rev} 详情失败：${String(e)}`, "error");
  } finally {
    ui.busyTask = "";
  }
}
