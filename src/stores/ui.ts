import { defineStore } from "pinia";
import type { LeftTab, MainView, RightTab, WorkContext } from "../types";
import { isMarkdown } from "../lib/filetypes";
import { useEditorStore } from "./editor";
import { useConsoleStore } from "./console";
import { t } from "../i18n";

/** 右栏 tab 的显示名（随语境切换，见 rightTabs getter） */
const RIGHT_TAB_LABELS: Record<RightTab, () => string> = {
  ai: () => t("ws.ai"),
  maven: () => t("ws.maven"),
  outline: () => t("ws.outline"),
  backlinks: () => t("ws.backlinks"),
  props: () => t("ws.props"),
  refs: () => t("ws.refs"),
  memory: () => t("ws.memory"),
};

export type ToastKind = "info" | "error" | "success" | "warning";

export interface OperationReport {
  title: string;
  summary: string;
  kind: ToastKind;
  command?: string;
  output?: string;
  files?: { status: string; path: string }[];
  revision?: string;
  durationMs?: number;
}

export interface ToastItem {
  id: number;
  msg: string;
  kind: ToastKind;
  detail?: OperationReport;
  ms: number;
}

const toastTimers = new Map<number, number>();
let toastSeq = 0;

/** 左栏属于笔记语境的面板 */
const NOTE_PANELS: LeftTab[] = ["notes", "jots", "tags", "docs"];

export const useUiStore = defineStore("ui", {
  state: () => ({
    view: "editor" as MainView,
    leftVisible: true,
    leftTab: "code" as LeftTab,
    rightVisible: true,
    /** 变更后由 rightTabs getter 保证其属于当前语境的集合 */
    rightTab: "ai" as RightTab,
    searchOpen: false,
    searchMode: "file" as "file" | "content" | "class" | "symbol",
    /** IDEA Ctrl+E 最近文件与工具窗口弹窗 */
    recentOpen: false,
    /** IDEA Ctrl+F12 弹出式文件结构速跳 */
    structureOpen: false,
    /** IDEA Shift+F11 工作区书签列表 */
    bookmarksOpen: false,
    settingsOpen: false,
    settingsTab: "general" as string,
    /** 新建笔记对话框 */
    newNoteOpen: false,
    newNoteFolder: null as string | null,
    /** 底部控制台 */
    consoleVisible: false,
    /** 控制台标签：输出 | 终端 | 问题（问题页签仅代码语境） */
    consoleTab: "output" as "output" | "terminal" | "problems",
    /** 待在集成终端执行的命令（供 AI CLI 等在 ConsolePanel 懒挂载前入队） */
    pendingTerminalCmd: "",
    /** 待在版本控制面板打开差异预览的文件路径 */
    pendingVcsDiffPath: "",
    /** 增量包对话框 */
    pkgOpen: false,
    pkgTab: "batch" as "batch" | "baseline",
    /** 当前打开的 canvas 文件（相对路径） */
    canvasPath: "",
    /** 当前打开的图谱："" = 全库引用图谱（自动），否则 .graph 相对路径 */
    graphPath: "",
    /** 图片预览（V3：图片不再走文本编辑链路） */
    imagePreview: "",
    /** 全局通知队列（最多并排显示 3 条，支持悬停暂停与查看操作明细） */
    toasts: [] as ToastItem[],
    /** 状态栏实时进行的后台任务提示（如「正在执行 SVN 更新…」） */
    busyTask: "" as string,
    /** 操作执行明细弹窗（点击 Toast「查看明细」或 VCS 结果卡触发，懒加载） */
    reportModal: null as OperationReport | null,
    /** 全局 Obsidian 风格输入/确认弹窗（替代浏览器原生 prompt/confirm） */
    dialog: null as {
      kind: "prompt" | "confirm";
      title: string;
      message?: string;
      placeholder?: string;
      initial?: string;
      danger?: boolean;
      confirmText?: string;
      resolve: (val: string | boolean | null) => void;
    } | null,
  }),
  getters: {
    /**
     * 语境判定（双语境产品的核心抽象）
     * 由「左栏面板 + 当前打开文件类型」双因子决定：
     * - 左栏在笔记类面板 → note
     * - 打开 .md 文件 → note
     * 其余（代码面板 / 打开代码文件）→ dev
     */
    context(state): WorkContext {
      if (NOTE_PANELS.includes(state.leftTab)) return "note";
      const editor = useEditorStore();
      if (editor.activePath && isMarkdown(editor.activePath)) return "note";
      return "dev";
    },

    /**
     * 右栏 tab 集随语境自适应
     * - dev：AI / 代码大纲 / 引用查找（符号级）/ AI 记忆
     * - note：AI / 大纲 / 反链（md 双向链接）/ 属性（frontmatter）
     * 图谱 / 日历是左侧大模块（活动栏入口 → 主区全幅视图），不占右栏 tab。
     * 两种语境结构对称（AI · 大纲 · 链接类 · 元信息类），切换语境肌肉记忆一致
     */
    rightTabs(): { key: RightTab; label: string }[] {
      const tabs: RightTab[] =
        this.context === "dev"
          ? ["ai", "maven", "outline", "refs", "memory"]
          : ["ai", "outline", "backlinks", "props"];
      return tabs.map((key) => ({ key, label: RIGHT_TAB_LABELS[key]() }));
    },

    /** 开发语境模块（代码/版本控制） */
    devModule(state): boolean {
      return state.leftTab === "code" || state.leftTab === "vcs";
    },
    /** RunBar 在代码语境、项目代码/版本控制模块（含查看项目内 .md 文档），或存在运行中进程时常驻可见 */
    showRunBar(state): boolean {
      if (this.context === "dev") return true;
      if (state.leftTab === "code" || state.leftTab === "vcs") return true;
      return useConsoleStore().running.length > 0;
    },
    /** 底部「问题」页签仅代码语境有意义 */
    showProblemTab(): boolean {
      return this.context === "dev";
    },
  },
  actions: {
    /** 弹出右下角通知条（可堆叠、悬停保活、可附带点击查看明细） */
    notify(
      msg: string,
      kind: ToastKind = "info",
      opts?: { detail?: OperationReport; duration?: number },
    ) {
      const id = ++toastSeq;
      const ms =
        opts?.duration ??
        (kind === "error"
          ? 7500
          : kind === "warning"
            ? 6500
            : kind === "success"
              ? opts?.detail
                ? 6000
                : 4200
              : 3200);
      this.toasts.push({ id, msg, kind, detail: opts?.detail, ms });
      while (this.toasts.length > 3) {
        const dropped = this.toasts.shift();
        if (dropped) this.clearToastTimer(dropped.id);
      }
      this.resumeToast(id);
    },
    clearToastTimer(id: number) {
      const tmr = toastTimers.get(id);
      if (tmr !== undefined && typeof window !== "undefined") {
        window.clearTimeout(tmr);
      }
      toastTimers.delete(id);
    },
    pauseToast(id: number) {
      this.clearToastTimer(id);
    },
    resumeToast(id: number) {
      if (typeof window === "undefined") return;
      const item = this.toasts.find((x) => x.id === id);
      if (!item) return;
      this.clearToastTimer(id);
      const tmr = window.setTimeout(() => this.dismissToast(id), item.ms);
      toastTimers.set(id, tmr);
    },
    dismissToast(id: number) {
      this.clearToastTimer(id);
      const idx = this.toasts.findIndex((x) => x.id === id);
      if (idx >= 0) this.toasts.splice(idx, 1);
    },
    openReport(rep: OperationReport, toastId?: number) {
      this.reportModal = rep;
      if (toastId !== undefined) this.dismissToast(toastId);
    },
    /** 全局 Obsidian 风格输入弹窗（替代原生 window.prompt） */
    prompt(
      title: string,
      opts?: { initial?: string; placeholder?: string; message?: string; confirmText?: string },
    ): Promise<string | null> {
      if (this.dialog) this.resolveDialog(this.dialog.kind === "prompt" ? null : false);
      return new Promise((resolve) => {
        this.dialog = {
          kind: "prompt",
          title,
          ...opts,
          resolve: (v) => resolve(typeof v === "string" ? v : null),
        };
      });
    },
    /** 全局 Obsidian 风格确认弹窗（替代原生 window.confirm） */
    confirm(
      message: string,
      opts?: { title?: string; danger?: boolean; confirmText?: string },
    ): Promise<boolean> {
      if (this.dialog) this.resolveDialog(this.dialog.kind === "prompt" ? null : false);
      return new Promise((resolve) => {
        this.dialog = {
          kind: "confirm",
          title: opts?.title || "确认操作",
          message,
          danger: opts?.danger,
          confirmText: opts?.confirmText,
          resolve: (v) => resolve(v === true),
        };
      });
    },
    resolveDialog(val: string | boolean | null) {
      const cur = this.dialog;
      this.dialog = null;
      cur?.resolve(val);
    },
    reset() {
      this.view = "editor";
      this.leftTab = "code";
      this.rightTab = "ai";
      this.searchOpen = false;
      this.settingsOpen = false;
      this.newNoteOpen = false;
      this.canvasPath = "";
      this.graphPath = "";
      this.imagePreview = "";
    },
    openSearch(mode: "file" | "content" | "class" | "symbol") {
      this.searchMode = mode;
      this.searchOpen = true;
    },
    openSettings(tab = "general") {
      this.settingsTab = tab;
      this.settingsOpen = true;
    },
    openPkg(tab: "batch" | "baseline" = "batch") {
      this.pkgTab = tab;
      this.pkgOpen = true;
    },
    openNewNote(folder: string | null = null) {
      this.newNoteFolder = folder;
      this.newNoteOpen = true;
    },
    /** 切换右栏 tab；不在当前语境集合内则回落 AI（保证「AI 永不为空」） */
    setRightTab(tab: RightTab) {
      this.rightTab = tab;
    },
    /**
     * 语境变化后校正当前 tab：不在新集合内则回落 AI。
     * 不重置 AI 会话，只切换上下文来源。
     */
    reconcileRightTab() {
      const valid = this.rightTabs.map((tab) => tab.key);
      if (!valid.includes(this.rightTab)) {
        this.rightTab = "ai";
      }
    },
  },
});
