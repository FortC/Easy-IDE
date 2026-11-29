/**
 * AI 快捷动作定义（语境化；重提示词模板在 lib/actionPrompts.ts 按需懒加载）
 */
import type { WorkContext } from "../types";

export type DevAction = "run" | "debug" | "build" | "deps" | "fix" | "explain" | "test";
export type NoteAction = "summarize" | "continue" | "autotag" | "toJot" | "outline";

export interface ActionDef {
  key: DevAction | NoteAction;
  icon: string;
  label: string;
  title: string;
}

/** 可沉淀配方的动作（纯对话场景不沉淀） */
export const RECIPE_ACTIONS: DevAction[] = ["run", "debug", "build", "deps", "test"];

/** 代码语境动作 */
export const DEV_ACTIONS: ActionDef[] = [
  { key: "run", icon: "play", label: "rb2.run", title: "rb2.runTitle" },
  { key: "debug", icon: "bug", label: "rb2.debug", title: "rb2.debugTitle" },
  { key: "build", icon: "hammer", label: "rb2.build", title: "rb2.buildTitle" },
  { key: "deps", icon: "package", label: "rb2.deps", title: "rb2.depsTitle" },
  { key: "fix", icon: "wrench", label: "rb2.fix", title: "rb2.fixTitle" },
  { key: "explain", icon: "book", label: "rb2.explain", title: "rb2.explainTitle" },
  { key: "test", icon: "check-square", label: "rb2.test", title: "rb2.testTitle" },
];

/** 笔记语境动作 */
export const NOTE_ACTIONS: ActionDef[] = [
  { key: "summarize", icon: "list-ordered", label: "na.summarize", title: "na.summarizeTitle" },
  { key: "continue", icon: "pencil", label: "na.continue", title: "na.continueTitle" },
  { key: "autotag", icon: "tag", label: "na.autotag", title: "na.autotagTitle" },
  { key: "toJot", icon: "clock", label: "na.toJot", title: "na.toJotTitle" },
  { key: "outline", icon: "list-ordered", label: "na.outline", title: "na.outlineTitle" },
];

/** 按语境取动作集 */
export function actionsOf(ctx: WorkContext): ActionDef[] {
  return ctx === "dev" ? DEV_ACTIONS : NOTE_ACTIONS;
}
