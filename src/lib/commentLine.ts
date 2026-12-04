// 纯文本级「整行注释」判定 —— 供搜索结果 / 引用查找等无语法树的场景给注释行做灰底区分。
// 编辑器内走语法树（见 editorThemes.ts 的注释着色插件），这里只做保守的行首判定，宁漏勿误。

const HASH_EXTS = new Set([
  "py", "sh", "bash", "zsh", "yml", "yaml", "properties", "ini", "conf", "cfg", "env",
  "toml", "rb", "pl", "ps1", "r", "mk", "gitignore", "dockerfile", "makefile", "txt",
]);
const DASH_EXTS = new Set(["sql", "lua", "hs"]);
const SEMI_EXTS = new Set(["ini", "cfg"]);
const SLASH_EXTS = new Set([
  "java", "js", "mjs", "cjs", "ts", "tsx", "jsx", "vue", "c", "h", "cc", "cpp", "hpp", "cs",
  "go", "rs", "kt", "kts", "swift", "scala", "php", "dart", "css", "scss", "less", "json5", "groovy", "gradle",
]);

function extOf(path: string): string {
  const name = path.replace(/\\/g, "/").split("/").pop() ?? "";
  const i = name.lastIndexOf(".");
  return (i >= 0 ? name.slice(i + 1) : name).toLowerCase();
}

/** 该文本行（去首尾空白后）是否整行都是注释 */
export function isCommentLine(text: string, path = ""): boolean {
  const s = text.trim();
  if (!s) return false;
  const ext = extOf(path);
  const known = path !== "";
  if (s.startsWith("<!--")) return true;
  if (s.startsWith("/*") || /^\*(?:\s|\/|$)/.test(s)) return !known || SLASH_EXTS.has(ext) || ext === "html" || ext === "xml";
  if (s.startsWith("//")) return !known || SLASH_EXTS.has(ext);
  if (s.startsWith("#")) return known ? HASH_EXTS.has(ext) : true;
  if (s.startsWith("--")) return known && DASH_EXTS.has(ext);
  if (s.startsWith(";")) return known && SEMI_EXTS.has(ext);
  return false;
}
