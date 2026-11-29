/**
 * 仿 IntelliJ IDEA 级代码跳转引擎（按需懒加载，零首屏 JS 占用）：
 * 1. Import 路径与 Java import 全限定名直跳（含静态成员）
 * 2. 对象成员访问 receiver.member / this.x / super.m / Class::m（自动推断接收者声明类型）
 * 3. 当前编辑文档实时声明解析（类/方法/字段/对象/参数/局部变量，未保存也能跳）：
 *    - 在使用处 Alt/Ctrl+点击 对象或变量 → 跳到其声明行；
 *    - 在声明行本身 Alt/Ctrl+点击 对象名 → 自动跳到其所属类型定义！
 * 4. 跨工作区符号检索（结合 import 全限定名、同包/同目录路径加权消歧）
 * 5. 文件名兜底（Vue 组件 / 新建未索引文件 / 资源文件）
 * 6. 轻量级导航历史栈（Alt+← / Alt+→ 与编辑器顶栏后退/前进按钮）
 */
import { api } from "../ipc/tauri";
import type { CodeFileHit, SymbolHit } from "../types";

const RE_IDENT = /^[\p{L}_$][\p{L}\p{N}_$]*$/u;

const KIND_RANK: Record<string, number> = {
  class: 0,
  interface: 0,
  enum: 0,
  record: 0,
  method: 1,
  function: 1,
  field: 2,
  variable: 3,
  param: 3,
  file: 4,
};

const MAX_CANDIDATES = 40;
const MAX_PICK = 14;

/** 常见关键字与基本类型（不作为声明类型或变量名误判） */
const KEYWORDS = new Set([
  "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue",
  "return", "throw", "throws", "try", "catch", "finally", "new", "class", "interface",
  "enum", "record", "extends", "implements", "import", "package", "public", "private",
  "protected", "static", "final", "abstract", "synchronized", "volatile", "transient",
  "native", "void", "boolean", "byte", "short", "int", "long", "float", "double", "char",
  "true", "false", "null", "this", "super", "instanceof", "const", "let", "var", "function",
  "async", "await", "export", "from", "as", "type", "typeof", "keyof", "readonly", "in",
  "of", "def", "self", "None", "True", "False", "and", "or", "not", "pass", "yield", "fn",
  "pub", "struct", "trait", "impl", "mut", "ref", "match", "use", "mod",
]);

export interface GotoContext {
  docText: string;
  lineText: string;
  /** 1 基行号 */
  lineNo: number;
  /** 0 基列号 */
  col: number;
}

export interface GotoTarget {
  path: string;
  /** 1 基行号，与后端 SymbolHit 一致 */
  line: number;
  kind: string;
  /** 所属外层类型/函数/说明，用于选择器里区分同名成员 */
  container: string | null;
  name: string;
}

interface LocalDecl {
  name: string;
  line: number;
  kind: "class" | "interface" | "enum" | "record" | "method" | "function" | "field" | "variable" | "param";
  container: string | null;
  declaredType: string | null;
}

interface DocAnalysis {
  packagePath: string;
  /** 简名 -> 相对路径后缀（如 UserService -> com/foo/UserService）或 JS/TS 原始 specifier */
  imports: Map<string, string>;
  wildcardPkgs: string[];
  enclosingClass: string | null;
  superClass: string | null;
  decls: LocalDecl[];
}

export function wordAtPos(text: string, pos: number): string | null {
  const span = wordSpanAtPos(text, pos);
  return span ? span.word : null;
}

export function wordSpanAtPos(
  text: string,
  pos: number,
): { word: string; start: number; end: number } | null {
  if (pos < 0 || pos > text.length) return null;
  const isIdent = (ch: string) => /[\p{L}\p{N}_$]/u.test(ch);
  let p = Math.min(pos, text.length - 1);
  if (p < 0) return null;
  if (!isIdent(text[p]) && isIdent(text[p - 1] ?? "")) p -= 1;
  if (!isIdent(text[p])) return null;
  let start = p;
  while (start > 0 && isIdent(text[start - 1])) start -= 1;
  let end = p + 1;
  while (end < text.length && isIdent(text[end])) end += 1;
  const word = text.slice(start, end);
  return word && RE_IDENT.test(word) ? { word, start, end } : null;
}

function fromHit(h: SymbolHit): GotoTarget {
  return { path: h.path, line: h.line, kind: h.kind, container: h.container, name: h.name };
}

function dedupeKey(t: GotoTarget): string {
  return `${t.path}::${t.line}::${t.name}`;
}

function dedupeTargets(list: GotoTarget[]): GotoTarget[] {
  const seen = new Set<string>();
  return list.filter((t) => {
    const k = dedupeKey(t);
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

function dirOf(path: string): string {
  const norm = path.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  return idx >= 0 ? norm.slice(0, idx) : "";
}

function extOf(path: string): string {
  const i = path.lastIndexOf(".");
  return i >= 0 ? path.slice(i + 1).toLowerCase() : "";
}

/** 归一化相对路径，把 `./` 与 `../` 解析成相对于工作区根的路径 */
function resolveRelModulePath(currentPath: string, spec: string): string {
  const clean = spec.trim().replace(/\\/g, "/");
  if (clean.startsWith("@/")) return `src/${clean.slice(2)}`;
  if (!clean.startsWith(".")) return clean;
  const baseParts = dirOf(currentPath).split("/").filter(Boolean);
  for (const seg of clean.split("/")) {
    if (!seg || seg === ".") continue;
    if (seg === "..") baseParts.pop();
    else baseParts.push(seg);
  }
  return baseParts.join("/");
}

/** 提取泛型或数组中的核心类型名，如 List<UserDTO> -> UserDTO 或 Map<String, Order> -> Order */
function unwrapPrimaryType(rawType: string): string | null {
  const cleaned = rawType.replace(/\[\]/g, "").trim();
  if (!cleaned) return null;
  // 若本身是基础集合，优先看最内层自定义泛型类型
  const generic = /<\s*(?:[A-Za-z_][\w$.]*\s*,\s*)?([A-Z][A-Za-z0-9_$]*)/.exec(cleaned);
  const outer = /^([A-Za-z_$][\w$.]*)/.exec(cleaned)?.[1]?.split(".").pop() ?? "";
  if (
    generic &&
    ["List", "Set", "Collection", "Optional", "Map", "ResponseEntity", "Result", "Page", "Array", "Promise", "Ref", "ComputedRef"].includes(outer)
  ) {
    return generic[1];
  }
  if (!outer || KEYWORDS.has(outer)) return null;
  return outer;
}

/** 扫描当前文档（实时未保存内容），解析包、导入、父类、类/方法/字段/参数/局部变量与对象类型 */
function analyzeDocument(docText: string, path: string, cursorLineNo: number): DocAnalysis {
  const ext = extOf(path);
  const isJavaLike = ext === "java" || ext === "kt" || ext === "kts";
  const isJsLike = ["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "vue"].includes(ext);
  const isPy = ext === "py" || ext === "pyw";

  let packagePath = "";
  const imports = new Map<string, string>();
  const wildcardPkgs: string[] = [];
  const decls: LocalDecl[] = [];
  let enclosingClass: string | null = null;
  let superClass: string | null = null;

  const lines = docText.split(/\r?\n/);

  for (let i = 0; i < lines.length; i++) {
    const lineNo = i + 1;
    const raw = lines[i];
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith("//") || trimmed.startsWith("*") || trimmed.startsWith("/*")) {
      continue;
    }

    if (isJavaLike) {
      if (!packagePath) {
        const pm = /^package\s+([\w.]+)\s*;?/.exec(trimmed);
        if (pm) {
          packagePath = pm[1].replace(/\./g, "/");
          continue;
        }
      }
      const im = /^import\s+(?:static\s+)?([\w.]+)(?:\.(\*|[A-Za-z_$][\w$]*))?\s*;?/.exec(trimmed);
      if (im) {
        const fqn = im[2] ? `${im[1]}.${im[2]}` : im[1];
        if (im[2] === "*") {
          wildcardPkgs.push(im[1].replace(/\./g, "/"));
        } else {
          const shortName = fqn.split(".").pop()!;
          imports.set(shortName, fqn.replace(/\./g, "/"));
        }
        continue;
      }

      // 类型声明（含 extends / implements）
      const tm =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|abstract|sealed|non-sealed|data|open)\s+)*(class|@?interface|enum|record)\s+([A-Za-z_$][\w$]*)(?:<[^>]+>)?(?:\s+extends\s+([A-Za-z_$][\w$.]*))?/.exec(
          trimmed,
        );
      if (tm) {
        const kind = tm[1] === "@interface" ? "interface" : (tm[1] as LocalDecl["kind"]);
        const name = tm[2];
        decls.push({ name, line: lineNo, kind, container: null, declaredType: name });
        if (lineNo <= cursorLineNo || !enclosingClass) {
          enclosingClass = name;
          if (tm[3]) superClass = tm[3].split(".").pop() ?? null;
        }
        continue;
      }

      // 方法声明（含参数列表解析）
      const mm =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|synchronized|abstract|native|default)\s+)*(?:<[^>=]+>\s*)?([\w$.\[\]<>,? ]+?)\s+([A-Za-z_$][\w$]*)\s*\(([^)]*)\)\s*(?:throws\s+[\w$., ]+)?[;{]/.exec(
          trimmed,
        );
      if (mm && !KEYWORDS.has(mm[2])) {
        const retType = unwrapPrimaryType(mm[1]);
        decls.push({
          name: mm[2],
          line: lineNo,
          kind: "method",
          container: enclosingClass,
          declaredType: retType,
        });
        parseJavaParams(mm[3], lineNo, mm[2], decls);
        continue;
      }

      // 构造器参数解析
      if (enclosingClass) {
        const cm = new RegExp(
          `^(?:public|private|protected\\s+)?${enclosingClass}\\s*\\(([^)]*)\\)\\s*(?:throws\\s+[\\w$., ]+)?\\{`,
        ).exec(trimmed);
        if (cm) {
          decls.push({
            name: enclosingClass,
            line: lineNo,
            kind: "method",
            container: enclosingClass,
            declaredType: enclosingClass,
          });
          parseJavaParams(cm[1], lineNo, enclosingClass, decls);
          continue;
        }
      }

      // for (Type item : list) / catch (BizException ex)
      const forM = /^for\s*\(\s*(?:final\s+)?([A-Za-z_$][\w$.<>[\], ?]*)\s+([A-Za-z_$][\w$]*)\s*[:;]/.exec(
        trimmed,
      );
      if (forM && !KEYWORDS.has(forM[2])) {
        decls.push({
          name: forM[2],
          line: lineNo,
          kind: "variable",
          container: enclosingClass,
          declaredType: unwrapPrimaryType(forM[1]),
        });
        continue;
      }
      const catchM = /catch\s*\(\s*(?:final\s+)?([A-Za-z_$][\w$.| ]+)\s+([A-Za-z_$][\w$]*)\s*\)/.exec(
        trimmed,
      );
      if (catchM && !KEYWORDS.has(catchM[2])) {
        const firstType = catchM[1].split("|")[0].trim();
        decls.push({
          name: catchM[2],
          line: lineNo,
          kind: "variable",
          container: enclosingClass,
          declaredType: unwrapPrimaryType(firstType),
        });
        continue;
      }

      // 字段或局部变量声明：Type name = ...; / Type name; / var name = new Foo();
      const vm =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|transient|volatile)\s+)*([A-Za-z_$][\w$.]*(?:\s*<[^;=()]+>)?(?:\[\])*)\s+([A-Za-z_$][\w$]*)\s*(?:=\s*([^;]+))?;/.exec(
          trimmed,
        );
      if (vm && !KEYWORDS.has(vm[1]) && !KEYWORDS.has(vm[2])) {
        let dtype = vm[1] === "var" ? null : unwrapPrimaryType(vm[1]);
        if (!dtype && vm[3]) {
          const newM = /new\s+([A-Z][A-Za-z0-9_$]*)/.exec(vm[3]);
          if (newM) dtype = newM[1];
        }
        const isField = /^\s*(?:@|(?:public|private|protected|static|final)\s)/.test(raw) || raw.search(/\S/) <= 4;
        decls.push({
          name: vm[2],
          line: lineNo,
          kind: isField ? "field" : "variable",
          container: enclosingClass,
          declaredType: dtype,
        });
      }
    } else if (isJsLike) {
      // JS/TS/Vue import 映射
      const impDef = /^import\s+(?:type\s+)?([A-Za-z_$][\w$]*)\s+from\s+["']([^"']+)["']/.exec(trimmed);
      if (impDef) {
        imports.set(impDef[1], impDef[2]);
      }
      const impNamed = /^import\s+(?:type\s+)?(?:\*\s+as\s+([A-Za-z_$][\w$]*)|[^"']*\{([^}]+)\})\s+from\s+["']([^"']+)["']/.exec(
        trimmed,
      );
      if (impNamed) {
        if (impNamed[1]) imports.set(impNamed[1], impNamed[3]);
        if (impNamed[2]) {
          for (const part of impNamed[2].split(",")) {
            const p = part.trim().replace(/^type\s+/, "");
            if (!p) continue;
            const asParts = p.split(/\s+as\s+/);
            const localName = (asParts[1] ?? asParts[0]).trim();
            if (localName) imports.set(localName, `${impNamed[3]}::${asParts[0].trim()}`);
          }
        }
        continue;
      }

      const clsM = /^(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+([A-Za-z_$][\w$]*)(?:\s+extends\s+([A-Za-z_$][\w$]*))?/.exec(
        trimmed,
      );
      if (clsM) {
        decls.push({ name: clsM[1], line: lineNo, kind: "class", container: null, declaredType: clsM[1] });
        if (lineNo <= cursorLineNo || !enclosingClass) {
          enclosingClass = clsM[1];
          if (clsM[2]) superClass = clsM[2];
        }
        continue;
      }

      const intM = /^(?:export\s+)?(?:declare\s+)?(?:interface|type)\s+([A-Za-z_$][\w$]*)/.exec(trimmed);
      if (intM) {
        decls.push({ name: intM[1], line: lineNo, kind: "interface", container: null, declaredType: intM[1] });
        continue;
      }

      const fnM = /^(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)\s*\(([^)]*)\)/.exec(
        trimmed,
      );
      if (fnM) {
        decls.push({ name: fnM[1], line: lineNo, kind: "function", container: null, declaredType: null });
        parseTsParams(fnM[2], lineNo, fnM[1], decls);
        continue;
      }

      const varM = /^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::\s*([^=]+?))?\s*=\s*(.+)$/.exec(
        trimmed,
      );
      if (varM) {
        const name = varM[1];
        const rhs = varM[3].trim();
        const isArrow = /^(?:async\s+)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[A-Za-z_$][\w$]*\s*=>)/.test(rhs);
        let dtype: string | null = varM[2] ? unwrapPrimaryType(varM[2]) : null;
        if (!dtype) {
          const newM = /^new\s+([A-Z][A-Za-z0-9_$]*)/.exec(rhs);
          const refM = /^(?:ref|shallowRef|reactive|computed)\s*<\s*([A-Z][A-Za-z0-9_$]*)/.exec(rhs);
          const callM = /^([A-Za-z_$][\w$]*)\s*\(/.exec(rhs);
          if (newM) dtype = newM[1];
          else if (refM) dtype = refM[1];
          else if (callM) dtype = callM[1]; // 如 useUiStore() -> 交给 imports 定位
        }
        decls.push({
          name,
          line: lineNo,
          kind: isArrow ? "function" : "variable",
          container: enclosingClass,
          declaredType: dtype,
        });
        continue;
      }

      // 解构声明：const { a, b } = ...
      const destrM = /^(?:export\s+)?(?:const|let|var)\s*\{\s*([^}]+)\s*\}\s*=/.exec(trimmed);
      if (destrM) {
        for (const piece of destrM[1].split(",")) {
          const clean = piece.trim().split("=")[0].trim();
          const alias = clean.includes(":") ? clean.split(":")[1].trim() : clean;
          if (alias && RE_IDENT.test(alias) && !KEYWORDS.has(alias)) {
            decls.push({ name: alias, line: lineNo, kind: "variable", container: enclosingClass, declaredType: null });
          }
        }
      }
    } else if (isPy) {
      const clsM = /^class\s+([A-Za-z_]\w*)(?:\(([A-Za-z_][\w.]*)\))?/.exec(trimmed);
      if (clsM) {
        decls.push({ name: clsM[1], line: lineNo, kind: "class", container: null, declaredType: clsM[1] });
        if (lineNo <= cursorLineNo || !enclosingClass) {
          enclosingClass = clsM[1];
          if (clsM[2]) superClass = clsM[2].split(".").pop() ?? null;
        }
        continue;
      }
      const defM = /^(?:async\s+)?def\s+([A-Za-z_]\w*)\s*\(([^)]*)\)/.exec(trimmed);
      if (defM) {
        decls.push({ name: defM[1], line: lineNo, kind: "function", container: enclosingClass, declaredType: null });
        continue;
      }
      const asgM = /^([A-Za-z_]\w*)\s*(?::\s*([A-Za-z_][\w.\[\]]*))?\s*=\s*(.+)/.exec(trimmed);
      if (asgM && !KEYWORDS.has(asgM[1])) {
        const rhsCall = /^([A-Z][A-Za-z0-9_]*)\s*\(/.exec(asgM[3]);
        decls.push({
          name: asgM[1],
          line: lineNo,
          kind: "variable",
          container: enclosingClass,
          declaredType: asgM[2] ? unwrapPrimaryType(asgM[2]) : rhsCall?.[1] ?? null,
        });
      }
    }
  }

  return { packagePath, imports, wildcardPkgs, enclosingClass, superClass, decls };
}

function parseJavaParams(raw: string, lineNo: number, container: string, out: LocalDecl[]) {
  if (!raw.trim()) return;
  // 按顶层逗号切分（忽略泛型尖括号内的逗号）
  let depth = 0;
  let start = 0;
  const parts: string[] = [];
  for (let i = 0; i < raw.length; i++) {
    const ch = raw[i];
    if (ch === "<") depth++;
    else if (ch === ">") depth = Math.max(0, depth - 1);
    else if (ch === "," && depth === 0) {
      parts.push(raw.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(raw.slice(start));
  for (const part of parts) {
    const clean = part
      .replace(/@[\w.]+(?:\([^)]*\))?\s*/g, "")
      .replace(/\bfinal\s+/g, "")
      .trim();
    const m = /^([A-Za-z_$][\w$.<>[\], ?]*?)(?:\.\.\.)?\s+([A-Za-z_$][\w$]*)$/.exec(clean);
    if (m && !KEYWORDS.has(m[2])) {
      out.push({
        name: m[2],
        line: lineNo,
        kind: "param",
        container,
        declaredType: unwrapPrimaryType(m[1]),
      });
    }
  }
}

function parseTsParams(raw: string, lineNo: number, container: string, out: LocalDecl[]) {
  if (!raw.trim()) return;
  for (const part of raw.split(",")) {
    const m = /^\s*(?:\.\.\.)?([A-Za-z_$][\w$]*)\s*\??\s*(?::\s*([^=]+))?/.exec(part);
    if (m && !KEYWORDS.has(m[1])) {
      out.push({
        name: m[1],
        line: lineNo,
        kind: "param",
        container,
        declaredType: m[2] ? unwrapPrimaryType(m[2]) : null,
      });
    }
  }
}

/** 根据文件路径候选精确查找工作区文件 */
async function resolveFileByRelStem(relStem: string): Promise<string | null> {
  const clean = relStem.replace(/\\/g, "/").replace(/^\.\//, "");
  const lastSeg = clean.split("/").pop() || clean;
  if (!lastSeg) return null;
  let hits: CodeFileHit[];
  try {
    hits = await api.codeFileSearch(lastSeg, 40);
  } catch {
    return null;
  }
  if (!hits.length) return null;
  const exts = ["", ".ts", ".tsx", ".js", ".jsx", ".vue", ".java", ".kt", ".py", ".rs", ".go", "/index.ts", "/index.js", "/index.vue"];
  const candidates = exts.map((e) => (clean + e).toLowerCase());
  for (const h of hits) {
    const p = h.path.replace(/\\/g, "/").toLowerCase();
    for (const c of candidates) {
      if (p === c || p.endsWith("/" + c)) return h.path;
    }
  }
  return null;
}

/** 解析 import 语句行上的点击跳转 */
async function resolveImportLine(
  word: string,
  currentPath: string,
  ctx: GotoContext,
): Promise<GotoTarget[] | null> {
  const line = ctx.lineText.trim();

  // Java: import [static] com.foo.Bar[.member];
  const javaImp = /^import\s+(static\s+)?([\w.]+)\s*;/.exec(line);
  if (javaImp) {
    const isStatic = !!javaImp[1];
    const parts = javaImp[2].split(".");
    const last = parts[parts.length - 1];
    // 静态导入成员：import static com.foo.Bar.MY_CONST;
    if (isStatic && parts.length >= 2 && word === last) {
      const clsPath = parts.slice(0, -1).join("/");
      const file = await resolveFileByRelStem(clsPath);
      if (file) {
        try {
          const syms = await api.codeFileSymbols(file);
          const hit = syms.find((s) => s.name === word);
          if (hit) {
            return [{ path: file, line: hit.line, kind: hit.kind, container: hit.container, name: hit.name }];
          }
        } catch {
          /* fallback to file line 1 */
        }
        return [{ path: file, line: 1, kind: "file", container: null, name: word }];
      }
    }
    // 普通类导入或点击到包名里的类名
    const idx = parts.lastIndexOf(word);
    const targetParts = idx >= 0 ? parts.slice(0, idx + 1) : parts;
    const file = await resolveFileByRelStem(targetParts.join("/"));
    if (file) {
      try {
        const syms = await api.codeFileSymbols(file);
        const cls = syms.find((s) => s.name === targetParts[targetParts.length - 1]);
        if (cls) {
          return [{ path: file, line: cls.line, kind: cls.kind, container: cls.container, name: cls.name }];
        }
      } catch {
        /* fallback */
      }
      return [{ path: file, line: 1, kind: "class", container: null, name: targetParts[targetParts.length - 1] }];
    }
    return null;
  }

  // JS/TS/Vue: import ... from "./foo" 或 import("./foo")
  const jsSpec = /(?:from\s+|import\s*\(\s*)["']([^"']+)["']/.exec(ctx.lineText);
  if (jsSpec) {
    const spec = jsSpec[1];
    const specIdx = ctx.lineText.indexOf(spec);
    const onSpec = ctx.col >= specIdx && ctx.col <= specIdx + spec.length;
    const relTarget = resolveRelModulePath(currentPath, spec);
    const file = await resolveFileByRelStem(relTarget);
    if (file) {
      if (!onSpec && word && !KEYWORDS.has(word)) {
        try {
          const syms = await api.codeFileSymbols(file);
          const hit = syms.find((s) => s.name === word);
          if (hit) {
            return [{ path: file, line: hit.line, kind: hit.kind, container: hit.container, name: hit.name }];
          }
        } catch {
          /* fallback */
        }
      }
      return [{ path: file, line: 1, kind: "file", container: null, name: file.split("/").pop() ?? word }];
    }
  }

  return null;
}

/** 识别 `receiver.word` / `receiver?.word` / `Class::word` 的接收者标识符 */
function extractReceiverBefore(lineText: string, wordStart: number): string | null {
  const before = lineText.slice(0, wordStart);
  const m = /([A-Za-z_$][\w$]*)\s*(?:\?\.)?(?:\.|::)\s*$/.exec(before);
  return m ? m[1] : null;
}

/** 从当前文档声明中找到对 cursorLineNo 最相关的一条声明（优先距离光标最近且在光标之上） */
function pickBestLocalDecl(decls: LocalDecl[], name: string, cursorLineNo: number): LocalDecl | null {
  const matches = decls.filter((d) => d.name === name);
  if (!matches.length) return null;
  // 1. 优先位于光标行本身（用于“在声明行再点一次跳类型”判断）
  const onSame = matches.find((d) => d.line === cursorLineNo);
  if (onSame) return onSame;
  // 2. 光标之上的最近声明（局部变量/参数/字段）
  const above = matches.filter((d) => d.line < cursorLineNo);
  if (above.length) {
    return above.sort((a, b) => b.line - a.line)[0];
  }
  // 3. 光标之下的类字段或方法（Java 允许先用后声明）
  const classMembers = matches.filter((d) => d.kind === "field" || d.kind === "method" || d.kind === "class" || d.kind === "function");
  return classMembers[0] ?? matches[0];
}

/** 给全局符号命中打分排序（import 精确命中 > 接收者类型命中 > 同包/同目录 > 精确名 > 类型优先） */
function scoreTarget(
  t: GotoTarget,
  word: string,
  currentPath: string,
  analysis: DocAnalysis | null,
  preferredContainer: string | null,
): number {
  let score = 0;
  if (t.name === word) score += 200;
  const normPath = t.path.replace(/\\/g, "/");
  const normLower = normPath.toLowerCase();

  // 1. 接收者所属类精确命中（如 userService.findById -> UserService.findById）
  if (preferredContainer) {
    if (t.container === preferredContainer) score += 1200;
    const stem = normPath.split("/").pop()?.replace(/\.[^.]+$/, "") ?? "";
    if (stem === preferredContainer) score += 800;
    // 若该容器本身在 imports 里有明确包路径，进一步拉高分值
    const imp = analysis?.imports.get(preferredContainer);
    if (imp) {
      const impPath = imp.split("::")[0];
      if (normLower.includes(impPath.toLowerCase())) score += 900;
    }
  }

  // 2. 当前文件直接 import 了该符号
  const directImp = analysis?.imports.get(word);
  if (directImp) {
    const impSpec = directImp.split("::")[0];
    const resolved = impSpec.startsWith(".") || impSpec.startsWith("@/")
      ? resolveRelModulePath(currentPath, impSpec).toLowerCase()
      : impSpec.toLowerCase();
    if (normLower.includes(resolved)) score += 1500;
  }

  // 3. Java 通配符导入 / 同包 / 同目录
  if (analysis?.packagePath && normLower.includes(`/${analysis.packagePath.toLowerCase()}/`)) {
    score += 350;
  }
  if (analysis?.wildcardPkgs.some((pkg) => normLower.includes(`/${pkg.toLowerCase()}/`))) {
    score += 300;
  }
  if (currentPath && dirOf(currentPath) && dirOf(normPath) === dirOf(currentPath)) {
    score += 250;
  }
  if (currentPath && normPath === currentPath.replace(/\\/g, "/")) {
    score += 180;
  }

  // 4. 类型定义优先于方法，方法优先于字段
  score += Math.max(0, 40 - (KIND_RANK[t.kind] ?? 4) * 10);
  return score;
}

/** 解析工作区符号（含 import 精准定位 + 文件名兜底） */
async function resolveWorkspaceSymbol(
  word: string,
  currentPath: string,
  analysis: DocAnalysis | null,
  preferredContainer: string | null,
): Promise<GotoTarget[]> {
  // 若是 JS/TS 具名导入（如 `import { useUiStore } from "../stores/ui"`），优先直查目标文件！
  const directImp = analysis?.imports.get(word);
  if (directImp && !preferredContainer) {
    const [spec, origName] = directImp.split("::");
    const lookupName = origName || word;
    const relTarget =
      spec.startsWith(".") || spec.startsWith("@/")
        ? resolveRelModulePath(currentPath, spec)
        : spec;
    const impFile = await resolveFileByRelStem(relTarget);
    if (impFile) {
      try {
        const syms = await api.codeFileSymbols(impFile);
        const exact = syms.filter((s) => s.name === lookupName);
        if (exact.length) {
          return exact.map((s) => ({
            path: impFile,
            line: s.line,
            kind: s.kind,
            container: s.container,
            name: s.name,
          }));
        }
      } catch {
        /* 落回文件首行或全局搜索 */
      }
      // Java 类文件或 Vue 默认导出组件：直接落到该文件第 1 行
      if (!origName) {
        return [{ path: impFile, line: 1, kind: "class", container: null, name: word }];
      }
    }
  }

  // 全工作区符号检索
  let hits: SymbolHit[] = [];
  try {
    hits = await api.codeSymbolSearch(word, null, MAX_CANDIDATES);
  } catch {
    hits = [];
  }

  const exact = hits.filter((h) => h.name === word);
  const pool = exact.length ? exact : hits;
  let targets = dedupeTargets(pool.map(fromHit));

  if (targets.length) {
    targets.sort(
      (a, b) =>
        scoreTarget(b, word, currentPath, analysis, preferredContainer) -
          scoreTarget(a, word, currentPath, analysis, preferredContainer) ||
        a.path.localeCompare(b.path),
    );
    // 若最高分明显胜出（如唯一接收者类命中或唯一 import 精准命中），直接单点跳转不弹冗余菜单
    if (targets.length > 1) {
      const topScore = scoreTarget(targets[0], word, currentPath, analysis, preferredContainer);
      const secondScore = scoreTarget(targets[1], word, currentPath, analysis, preferredContainer);
      if (topScore >= 1000 && topScore - secondScore >= 500) {
        return [targets[0]];
      }
    }
    return targets.slice(0, MAX_PICK);
  }

  // 兜底：按精确文件名匹配（支持 Vue 组件 <SearchPalette />、新建未入索引的 Java/TS 文件）
  try {
    const files = await api.codeFileSearch(word, 25);
    const lowerWord = word.toLowerCase();
    const matchedFiles = files.filter((f) => {
      const stem = f.name.replace(/\.[^.]+$/, "");
      return stem === word || stem.toLowerCase() === lowerWord;
    });
    if (matchedFiles.length) {
      return matchedFiles.slice(0, MAX_PICK).map((f) => ({
        path: f.path,
        line: 1,
        kind: "file",
        container: dirOf(f.path) || null,
        name: f.name,
      }));
    }
  } catch {
    /* ignore */
  }

  return [];
}

/**
 * 解析跳转目标（兼容旧双参调用与带光标上下文的新三参调用）。
 */
export async function resolveDefinition(
  word: string,
  currentPath: string,
  ctx?: GotoContext,
): Promise<GotoTarget[]> {
  if (!word) return [];

  // 1. Import 语句行直跳
  if (ctx) {
    const impHits = await resolveImportLine(word, currentPath, ctx);
    if (impHits && impHits.length) return impHits;
  }

  const analysis = ctx ? analyzeDocument(ctx.docText, currentPath, ctx.lineNo) : null;

  // 2. 成员访问 receiver.word / this.x / super.m / Class::m
  if (ctx && analysis) {
    const span = wordSpanAtPos(ctx.lineText, ctx.col);
    const receiver = span ? extractReceiverBefore(ctx.lineText, span.start) : null;
    if (receiver) {
      if (receiver === "this") {
        const own = analysis.decls.filter(
          (d) => d.name === word && (d.kind === "field" || d.kind === "method" || d.kind === "function"),
        );
        if (own.length) {
          return own.map((d) => ({
            path: currentPath,
            line: d.line,
            kind: d.kind,
            container: d.container,
            name: d.name,
          }));
        }
        if (analysis.superClass) {
          const superHits = await resolveWorkspaceSymbol(word, currentPath, analysis, analysis.superClass);
          if (superHits.length) return superHits;
        }
      } else if (receiver === "super" && analysis.superClass) {
        const superHits = await resolveWorkspaceSymbol(word, currentPath, analysis, analysis.superClass);
        if (superHits.length) return superHits;
      } else {
        // 推断 receiver 的声明类型（支持对象字段、局部变量、参数、静态类名）
        let recvType: string | null = null;
        if (/^[A-Z]/.test(receiver) || analysis.imports.has(receiver)) {
          recvType = receiver;
        } else {
          const recvDecl = pickBestLocalDecl(analysis.decls, receiver, ctx.lineNo);
          recvType = recvDecl?.declaredType ?? null;
        }
        // JS/TS composable/store 模式：如 const ui = useUiStore() -> 去对应 store 文件查成员
        if (recvType && analysis.imports.has(recvType)) {
          const [spec] = analysis.imports.get(recvType)!.split("::");
          const relTarget =
            spec.startsWith(".") || spec.startsWith("@/")
              ? resolveRelModulePath(currentPath, spec)
              : spec;
          const storeFile = await resolveFileByRelStem(relTarget);
          if (storeFile) {
            try {
              const syms = await api.codeFileSymbols(storeFile);
              const hit = syms.find((s) => s.name === word);
              if (hit) {
                return [{ path: storeFile, line: hit.line, kind: hit.kind, container: hit.container, name: hit.name }];
              }
            } catch {
              /* fallback */
            }
          }
        }
        const memberHits = await resolveWorkspaceSymbol(word, currentPath, analysis, recvType);
        if (memberHits.length) return memberHits;
      }
    }
  }

  // 3. 当前文档实时声明（对象/字段/参数/局部变量/方法/类）
  if (ctx && analysis && currentPath) {
    const localDecl = pickBestLocalDecl(analysis.decls, word, ctx.lineNo);
    if (localDecl) {
      // 如果光标已经在声明行本身：对象/字段/参数支持二次点击直接跳到其所属类定义（仿 IDEA）
      if (localDecl.line === ctx.lineNo) {
        if (
          localDecl.declaredType &&
          localDecl.declaredType !== word &&
          !KEYWORDS.has(localDecl.declaredType)
        ) {
          const typeHits = await resolveWorkspaceSymbol(
            localDecl.declaredType,
            currentPath,
            analysis,
            null,
          );
          if (typeHits.length) return typeHits;
        }
        // 已是类/方法声明本身，不再无意义跳自己；继续查外部同名定义或原地提示
      } else {
        return [
          {
            path: currentPath,
            line: localDecl.line,
            kind: localDecl.kind,
            container: localDecl.declaredType ?? localDecl.container,
            name: localDecl.name,
          },
        ];
      }
    }
  } else if (currentPath) {
    // 兼容无 ctx 的旧调用路径
    try {
      const syms = await api.codeFileSymbols(currentPath);
      const local = syms
        .filter((s) => s.name === word)
        .map((s): GotoTarget => ({
          path: currentPath,
          line: s.line,
          kind: s.kind,
          container: s.container,
          name: s.name,
        }));
      if (local.length) return local.slice(0, MAX_PICK);
    } catch {
      /* ignore */
    }
  }

  // 4. 全局符号检索 + import 加权 + 文件名兜底
  return resolveWorkspaceSymbol(word, currentPath, analysis, null);
}

export function shouldPick(list: GotoTarget[]): boolean {
  return list.length > 1;
}

// ---------------- 轻量导航历史栈（Alt+← / Alt+→） ----------------

export interface NavLocation {
  path: string;
  /** 1 基行号 */
  line: number;
}

const MAX_NAV_HISTORY = 40;
const backStack: NavLocation[] = [];
const fwdStack: NavLocation[] = [];

function emitNavState() {
  window.dispatchEvent(
    new CustomEvent("emd-nav-state", {
      detail: { back: backStack.length, fwd: fwdStack.length },
    }),
  );
}

export function getNavCounts(): { back: number; fwd: number } {
  return { back: backStack.length, fwd: fwdStack.length };
}

/** 在跨位置跳转前记录当前锚点 */
export function recordNavLocation(path: string, line: number) {
  if (!path) return;
  const normLine = Math.max(1, Math.floor(line));
  const last = backStack[backStack.length - 1];
  if (last && last.path === path && Math.abs(last.line - normLine) <= 2) {
    return;
  }
  backStack.push({ path, line: normLine });
  if (backStack.length > MAX_NAV_HISTORY) backStack.shift();
  fwdStack.length = 0;
  emitNavState();
}

export function popNavBack(current: NavLocation | null): NavLocation | null {
  const target = backStack.pop();
  if (!target) return null;
  if (current && current.path) {
    fwdStack.push({ path: current.path, line: Math.max(1, Math.floor(current.line)) });
    if (fwdStack.length > MAX_NAV_HISTORY) fwdStack.shift();
  }
  emitNavState();
  return target;
}

export function popNavForward(current: NavLocation | null): NavLocation | null {
  const target = fwdStack.pop();
  if (!target) return null;
  if (current && current.path) {
    backStack.push({ path: current.path, line: Math.max(1, Math.floor(current.line)) });
    if (backStack.length > MAX_NAV_HISTORY) backStack.shift();
  }
  emitNavState();
  return target;
}
