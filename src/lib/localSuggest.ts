/**
 * B7 · A 档：本地智能代码联想引擎（零重依赖、零模型、不联网、按需动态加载）。
 *
 * 三层融合：
 *  1. 语言词法与上下文引擎（langSuggest.ts）：关键字、标准库类型、注解（@）、点号成员（.）、
 *     IDEA/VSCode 常用代码模板（sout/psvm/fori/ifn/clg/dep…）与当前缓冲区局部变量/import；
 *  2. 同文件已索引符号（code_index::file_symbols，2s TTL 缓存）；
 *  3. 全工作区符号索引（code_index::symbol_search，前缀 ≥2 字符或手动 Ctrl+Space 触发，减少冗余 IPC）。
 */

import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";
import { api } from "../ipc/tauri";
import type { CodeSymbol } from "../types";
import { collectLocalLanguageOptions, matchScore } from "./langSuggest";

/** 最终展示上限：兼顾丰富度与渲染性能 */
const MAX_TOTAL_OPTIONS = 32;
/** 符号索引请求结果上限 */
const MAX_INDEX_SUGGEST = 18;
/** 缓存有效期：符号索引在连续打字窗口内稳定，3s 足够且减少跨 IPC 频率 */
const CACHE_TTL = 3000;

export interface LocalSuggestion {
  label: string;
  kind: string;
  detail: string;
  bucket: number;
}

const fileSymbolCache = new Map<string, { at: number; symbols: CodeSymbol[] }>();
const queryCache = new Map<string, { at: number; hits: Awaited<ReturnType<typeof api.codeSymbolSearch>> }>();

function fresh<T>(e: { at: number } | undefined): e is { at: number } & T {
  return !!e && Date.now() - e.at < CACHE_TTL;
}

const KIND_LABEL: Record<string, string> = {
  class: "类",
  interface: "接口",
  enum: "枚举",
  record: "记录",
  function: "函数",
  method: "方法",
  field: "字段",
  property: "属性",
  variable: "变量",
  constant: "常量",
  struct: "结构体",
  trait: "trait",
  fn: "函数",
};

function cmTypeOf(kind: string): Completion["type"] {
  switch (kind) {
    case "class":
    case "struct":
    case "record":
      return "class";
    case "interface":
    case "trait":
      return "interface";
    case "enum":
      return "enum";
    case "method":
      return "method";
    case "function":
    case "fn":
      return "function";
    case "field":
    case "property":
      return "property";
    case "constant":
      return "constant";
    default:
      return "variable";
  }
}

function describe(s: CodeSymbol): string {
  const kind = KIND_LABEL[s.kind] || s.kind || "符号";
  return s.container ? `${s.container} · ${kind}` : kind;
}

function shortFile(path: string): string {
  return path.replace(/\\/g, "/").split("/").pop() || path;
}

async function fileSymbols(path: string): Promise<CodeSymbol[]> {
  if (!path) return [];
  const hit = fileSymbolCache.get(path);
  if (fresh(hit)) return hit.symbols;
  try {
    const symbols = await api.codeFileSymbols(path);
    fileSymbolCache.set(path, { at: Date.now(), symbols });
    return symbols;
  } catch {
    return [];
  }
}

async function searchAll(q: string) {
  const key = q.toLowerCase();
  const hit = queryCache.get(key);
  if (fresh(hit)) return hit.hits;
  try {
    const hits = await api.codeSymbolSearch(q, null, MAX_INDEX_SUGGEST * 2);
    if (queryCache.size >= 80) {
      const oldest = queryCache.keys().next().value;
      if (oldest !== undefined) queryCache.delete(oldest);
    }
    queryCache.set(key, { at: Date.now(), hits });
    return hits;
  } catch {
    return [];
  }
}

/** 保留旧 API 兼容：仅查工作区符号索引 */
export async function suggestSymbols(
  prefix: string,
  currentPath: string,
): Promise<LocalSuggestion[]> {
  const q = prefix.trim();
  if (!q) return [];
  const local = await fileSymbols(currentPath);
  const out: LocalSuggestion[] = [];
  const seen = new Set<string>();
  const push = (label: string, kind: string, detail: string, bucket: number) => {
    if (!label || seen.has(label)) return;
    seen.add(label);
    out.push({ label, kind, detail, bucket });
  };
  for (const s of local) {
    const sc = matchScore(s.name, q);
    if (sc === null) continue;
    push(s.name, s.kind || "symbol", describe(s), s.name === q ? 5 : sc);
  }
  if (out.length < MAX_INDEX_SUGGEST && q.length >= 2) {
    for (const h of await searchAll(q)) {
      if (out.length >= MAX_INDEX_SUGGEST) break;
      const sc = matchScore(h.name, q) ?? 4;
      push(h.name, h.kind || "symbol", `${h.container || shortFile(h.path)} · ${KIND_LABEL[h.kind] || h.kind || "符号"}`, sc + 2);
    }
  }
  out.sort((a, b) => a.bucket - b.bucket || a.label.length - b.label.length || a.label.localeCompare(b.label));
  return out.slice(0, MAX_INDEX_SUGGEST);
}

/**
 * 统一智能补全入口（供 SourceEditor 异步挂载）。
 * 合并语言语法/模板/成员/当前缓冲区变量 + 工作区符号索引，并按光标上下文智能排序。
 */
export async function buildSmartCompletions(
  ctx: CompletionContext,
  currentPath: string,
  isStale: () => boolean,
): Promise<CompletionResult | null> {
  const local = collectLocalLanguageOptions(ctx, currentPath);
  if (!local) return null;

  // @ 注解或已精确命中的 `.` 成员直接零 IPC 返回，毫秒级响应
  if (local.annoMode || local.dotMode) {
    return {
      from: local.from,
      options: local.options.slice(0, MAX_TOTAL_OPTIONS),
      validFor: local.annoMode ? /^@[A-Za-z0-9_]*$/ : /^[A-Za-z0-9_$]*$/,
    };
  }

  const prefix = local.prefix;
  const merged = new Map<string, Completion>();
  for (const opt of local.options) {
    merged.set(opt.label, opt);
  }

  // 合并同文件符号索引
  const fileSyms = await fileSymbols(currentPath);
  if (isStale()) return null;
  for (const s of fileSyms) {
    const sc = matchScore(s.name, prefix);
    if (sc === null || s.name === prefix) continue;
    const isType = s.kind === "class" || s.kind === "interface" || s.kind === "enum" || s.kind === "record";
    const boost = (4 - sc) * 16 + (local.expectsType ? (isType ? 34 : -6) : 14);
    const prev = merged.get(s.name);
    if (!prev || (prev.boost ?? 0) < boost) {
      merged.set(s.name, {
        label: s.name,
        type: cmTypeOf(s.kind),
        detail: describe(s),
        boost,
      });
    }
  }

  // 全工作区符号补足（2 字符起或手动 Ctrl+Space 才跨 IPC 查询，避免敲单字母打爆后端）
  if (prefix.length >= 2 || ctx.explicit) {
    const wsHits = await searchAll(prefix);
    if (isStale()) return null;
    for (const h of wsHits) {
      if (h.name === prefix) continue;
      const sc = matchScore(h.name, prefix);
      if (sc === null) continue;
      const isType = h.kind === "class" || h.kind === "interface" || h.kind === "enum" || h.kind === "record";
      const boost = (4 - sc) * 15 + (local.expectsType ? (isType ? 30 : -10) : 6);
      const prev = merged.get(h.name);
      if (!prev || (prev.boost ?? 0) < boost) {
        merged.set(h.name, {
          label: h.name,
          type: cmTypeOf(h.kind),
          detail: `${h.container || shortFile(h.path)} · ${KIND_LABEL[h.kind] || h.kind || "符号"}`,
          boost,
        });
      }
    }
  }

  const options = [...merged.values()]
    .sort((a, b) => (b.boost ?? 0) - (a.boost ?? 0) || a.label.length - b.label.length || a.label.localeCompare(b.label))
    .slice(0, MAX_TOTAL_OPTIONS);

  if (options.length === 0) return null;
  return {
    from: local.from,
    options,
    validFor: /^[\p{L}\p{N}_$-]*$/u,
  };
}

/** 索引刷新 / 切换工作区后调用，避免展示已删除的符号 */
export function invalidateLocalSuggest(): void {
  fileSymbolCache.clear();
  queryCache.clear();
}
