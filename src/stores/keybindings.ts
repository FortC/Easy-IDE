import { defineStore } from "pinia";
import { useSettingsStore } from "./settings";
import { t } from "../i18n";

/** 可配置的全局动作（id 与 App.vue 分发表对应） */
export interface KbAction {
  id: string;
  label: () => string;
  def: string;
}

export const KB_ACTIONS: KbAction[] = [
  { id: "fileSearch", label: () => t("sp.file"), def: "Ctrl+P" },
  { id: "classSearch", label: () => t("sp.class"), def: "Ctrl+N" },
  { id: "symbolSearch", label: () => t("sp.symbol"), def: "Ctrl+Shift+Alt+N" },
  { id: "contentSearch", label: () => t("sp.content"), def: "Ctrl+Shift+F" },
  { id: "gotoLine", label: () => t("sc.gotoLine"), def: "Ctrl+Alt+G" },
  { id: "locateFile", label: () => t("sc.locateFile"), def: "Alt+F1" },
  { id: "fileStructure", label: () => t("sc.fileStructure"), def: "Ctrl+F12" },
  { id: "toggleProject", label: () => t("sc.toggleProject"), def: "Alt+1" },
  { id: "toggleVcs", label: () => t("sc.toggleVcs"), def: "Alt+9" },
  { id: "toggleTerminal", label: () => t("sc.toggleTerminal"), def: "Alt+F12" },
  { id: "runCurrent", label: () => t("sc.runCurrent"), def: "Shift+F10" },
  { id: "debugCurrent", label: () => t("sc.debugCurrent"), def: "Shift+F9" },
  { id: "buildProject", label: () => t("sc.buildProject"), def: "Ctrl+F9" },
  { id: "newNote", label: () => t("sc.newNote"), def: "Ctrl+Alt+N" },
  { id: "daily", label: () => t("sc.daily"), def: "Ctrl+Shift+D" },
  { id: "cycleMode", label: () => t("sc.cycleMode"), def: "Ctrl+E" },
  { id: "graph", label: () => t("sc.graph"), def: "Ctrl+G" },
  { id: "settings", label: () => t("sc.settings"), def: "Ctrl+," },
  { id: "save", label: () => t("sc.save"), def: "Ctrl+S" },
  { id: "nextTab", label: () => t("sc.nextTab"), def: "Ctrl+Tab" },
  { id: "prevTab", label: () => t("sc.prevTab"), def: "Ctrl+Shift+Tab" },
  { id: "closeTab", label: () => t("tab.close"), def: "Ctrl+W" },
  { id: "reopenTab", label: () => "恢复刚关闭的标签", def: "Ctrl+Shift+T" },
  { id: "lastEdit", label: () => "跳转上次编辑位置", def: "Ctrl+Shift+Backspace" },
  { id: "navBack", label: () => "导航后退", def: "Ctrl+Alt+ArrowLeft" },
  { id: "navForward", label: () => "导航前进", def: "Ctrl+Alt+ArrowRight" },
  { id: "toggleBookmark", label: () => "切换当前行书签", def: "F11" },
  { id: "bookmarks", label: () => "书签列表", def: "Shift+F11" },
  { id: "copyRef", label: () => "复制符号/行引用", def: "Ctrl+Alt+Shift+C" },
];

/**
 * 开箱即用的 IDEA 兼容别名表：当用户未把对应键序列显式绑定给其它动作时，自动生效。
 * 既保留 EasyIDE 默认键位（如 Ctrl+P / Ctrl+, / Ctrl+W），又让 IDEA 习惯（Ctrl+Shift+N / Ctrl+Alt+S / Ctrl+F4 / Alt+←/→）直接可用。
 */
export const IDEA_BUILTIN_ALIASES: Record<string, string> = {
  "ctrl+shift+n": "fileSearch",
  "ctrl+alt+s": "settings",
  "ctrl+f4": "closeTab",
  "alt+arrowleft": "prevTab",
  "alt+arrowright": "nextTab",
};

/**
 * CodeMirror 编辑器高频键位保留集合。编辑器聚焦时优先交给编辑器自身（如 IDEA 的 Ctrl+D 复制行 / Ctrl+Y 删除行 / Ctrl+F 查找 / Ctrl+R 替换）。
 * 见 App.vue 的 onKeydown 守卫。
 */
export const CM_RESERVED_SEQS = new Set(["ctrl+d", "ctrl+y", "ctrl+f", "ctrl+r"]);

/** 键序列规范化："ctrl+shift+alt+n" 形式（小写、顺序固定） */
export function normalizeSeq(seq: string): string {
  const parts = seq
    .split("+")
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean);
  const mods = ["ctrl", "shift", "alt"].filter((m) => parts.includes(m));
  const main = parts.filter((p) => !["ctrl", "shift", "alt"].includes(p));
  return [...mods, ...main].join("+");
}

/** 从键盘事件构造规范化序列 */
export function seqFromEvent(e: KeyboardEvent): string | null {
  const key = e.key;
  // 纯修饰键不构成序列
  if (["Control", "Shift", "Alt", "Meta"].includes(key)) return null;
  let main: string;
  if (key === "Tab") main = "tab";
  else if (key.length === 1) main = key.toLowerCase();
  else main = key.toLowerCase();
  const mods: string[] = [];
  if (e.ctrlKey || e.metaKey) mods.push("ctrl");
  if (e.shiftKey) mods.push("shift");
  if (e.altKey) mods.push("alt");
  return [...mods, main].join("+");
}

export const useKeybindingsStore = defineStore("keybindings", {
  state: () => ({
    /** action id → 生效键序列（默认 + 用户覆盖合并） */
    bindings: {} as Record<string, string>,
  }),
  getters: {
    /** 反查表：序列 → action id（用户/默认主绑定优先，未占用的键位回落 IDEA 兼容别名） */
    reverse(): Record<string, string> {
      const out: Record<string, string> = {};
      for (const a of KB_ACTIONS) {
        const seq = this.bindings[a.id];
        if (seq) out[seq] = a.id;
      }
      for (const [aliasSeq, actionId] of Object.entries(IDEA_BUILTIN_ALIASES)) {
        if (!out[aliasSeq]) out[aliasSeq] = actionId;
      }
      return out;
    },
  },
  actions: {
    init() {
      const custom = useSettingsStore().data.keybindings ?? {};
      const merged: Record<string, string> = {};
      for (const a of KB_ACTIONS) {
        merged[a.id] = custom[a.id] ? normalizeSeq(custom[a.id]) : normalizeSeq(a.def);
      }
      this.bindings = merged;
    },
    async setBinding(id: string, seq: string) {
      const settings = useSettingsStore();
      settings.data.keybindings = { ...settings.data.keybindings, [id]: seq };
      await settings.persist();
      this.init();
    },
    async applyPreset(preset: Record<string, string>) {
      const settings = useSettingsStore();
      const next: Record<string, string> = {};
      for (const [id, seq] of Object.entries(preset)) {
        next[id] = normalizeSeq(seq);
      }
      settings.data.keybindings = next;
      await settings.persist();
      this.init();
    },
    async resetBinding(id: string) {
      const settings = useSettingsStore();
      if (settings.data.keybindings) delete settings.data.keybindings[id];
      await settings.persist();
      this.init();
    },
    async resetAll() {
      const settings = useSettingsStore();
      settings.data.keybindings = {};
      await settings.persist();
      this.init();
    },
    /** 冲突检测：同一序列被多个动作占用 */
    conflicts(): Record<string, true> {
      const seen = new Map<string, number>();
      for (const a of KB_ACTIONS) {
        const seq = this.bindings[a.id];
        if (seq) seen.set(seq, (seen.get(seq) ?? 0) + 1);
      }
      const out: Record<string, true> = {};
      for (const a of KB_ACTIONS) {
        const seq = this.bindings[a.id];
        if (seq && (seen.get(seq) ?? 0) > 1) out[a.id] = true;
      }
      return out;
    },
  },
});
