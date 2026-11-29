//! 符号提取器：按扩展名走 Java / JS-TS / Vue / Python / Kotlin / Rust / Go 的行级正则提取。
//! 采用零重依赖的行级解析（够快、低占用），覆盖类/接口/枚举/注解/方法/构造器/字段与对象声明。

use super::model::Symbol;
use regex::Regex;
use std::sync::OnceLock;

/// 提取器支持的代码语言（按扩展名判定，返回语言标识）
pub fn lang_of(path: &str) -> Option<&'static str> {
    let lower = path.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    // 点开头的配置文件（.gitignore 等）rsplit 出来的不是扩展名，直接排除
    if path
        .rsplit('/')
        .next()
        .map(|n| n.starts_with('.') && !n[1..].contains('.'))
        .unwrap_or(false)
    {
        return None;
    }
    match ext {
        "java" => Some("java"),
        "js" | "mjs" | "cjs" | "jsx" => Some("js"),
        "ts" | "tsx" | "mts" | "cts" => Some("ts"),
        "vue" => Some("vue"),
        "py" | "pyw" => Some("py"),
        "kt" | "kts" => Some("kt"),
        "rs" => Some("rs"),
        "go" => Some("go"),
        _ => None,
    }
}

fn re_java_type() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|abstract|sealed|non-sealed|strictfp)\s+)*(class|@?interface|enum|record)\s+([A-Za-z_$][\w$]*)",
        )
        .unwrap()
    })
}

fn re_java_method() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|synchronized|abstract|native|default|strictfp)\s+)*(?:<[^>=]+>\s*)?[\w$.\[\]<>,? ]+?\s+([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*(?:throws\s+[\w$., ]+)?[;{]",
        )
        .unwrap()
    })
}

fn re_java_ctor() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected)\s+)?([A-Z][A-Za-z0-9_$]*)\s*\([^)]*\)\s*(?:throws\s+[\w$., ]+)?\{",
        )
        .unwrap()
    })
}

fn re_java_field() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|transient|volatile)\s+)*(?:[A-Za-z_$][\w$.]*(?:\s*<[^;=()]+>)?(?:\[\])*)\s+([A-Za-z_$][\w$]*)\s*(?:=|;)",
        )
        .unwrap()
    })
}

fn re_js_class() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+([A-Za-z_$][\w$]*)")
            .unwrap()
    })
}

fn re_js_interface() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*(?:export\s+)?(?:declare\s+)?(?:interface|type)\s+([A-Za-z_$][\w$]*)")
            .unwrap()
    })
}

fn re_js_function() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)",
        )
        .unwrap()
    })
}

fn re_js_arrow() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[A-Za-z_$][\w$]*\s*=>)",
        )
        .unwrap()
    })
}

fn re_js_top_var() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=").unwrap()
    })
}

fn re_js_method() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s+(?:(?:public|private|protected|static|readonly|async|get|set|override|abstract)\s+)*([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*(?::\s*[^{]+)?\{",
        )
        .unwrap()
    })
}

fn re_ts_prop() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s{2,}(?:(?:public|private|protected)\s+)+(?:readonly\s+)?(?:static\s+)?([A-Za-z_$][\w$]*)\s*[?!]?\s*(?::[^=;]+)?=",
        )
        .unwrap()
    })
}

fn re_py_class() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(\s*)class\s+([A-Za-z_]\w*)").unwrap())
}

fn re_py_def() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(\s*)(?:async\s+)?def\s+([A-Za-z_]\w*)").unwrap())
}

fn re_kt_type() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:(?:public|private|protected|internal|abstract|open|final|sealed|data|inner|enum|value|annotation)\s+)*(class|interface|object)\s+([A-Za-z_]\w*)",
        )
        .unwrap()
    })
}

fn re_kt_fun() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:(?:public|private|protected|internal|override|suspend|inline|infix|operator|tailrec|open|abstract|final)\s+)*fun\s+(?:<[^>]+>\s+)?(?:[A-Za-z_][\w.<>?]*\.)?([A-Za-z_]\w*)\s*\(",
        )
        .unwrap()
    })
}

fn re_rs_type() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(struct|enum|trait|type)\s+([A-Za-z_]\w*)")
            .unwrap()
    })
}

fn re_rs_fn() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:const\s+)?fn\s+([A-Za-z_]\w*)",
        )
        .unwrap()
    })
}

fn re_rs_const() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)\s+([A-Z_][A-Z0-9_]*)\s*:")
            .unwrap()
    })
}

fn re_go_type() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*type\s+([A-Za-z_]\w*)\s+(struct|interface)\b").unwrap()
    })
}

fn re_go_func() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^\s*func\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)\s*\(").unwrap()
    })
}

/// 语句关键字：行首命中则跳过（避免把 if/return 等误判为方法或字段定义）
fn is_statement_start(trimmed: &str) -> bool {
    let first = trimmed
        .split(|c: char| c.is_whitespace() || c == '(' || c == ';')
        .next()
        .unwrap_or("");
    matches!(
        first,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "new"
            | "throw"
            | "throws"
            | "else"
            | "do"
            | "try"
            | "assert"
            | "case"
            | "break"
            | "continue"
            | "delete"
            | "await"
            | "yield"
            | "function"
            | "package"
            | "import"
            | "super"
            | "this"
    )
}

/// 注释行（Javadoc / 行注释 / Python 注释）
fn is_comment_line(trimmed: &str, lang: &str) -> bool {
    if lang == "py" {
        return trimmed.starts_with('#');
    }
    trimmed.starts_with("//") || trimmed.starts_with('*') || trimmed.starts_with("/*")
}

/// 计算单行花括号净增量（跳过字符串/字符字面量与 // 行注释）
fn brace_delta(line: &str) -> i32 {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut delta = 0i32;
    let mut in_str: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'"' || b == b'\'' {
            in_str = Some(b);
        } else if b == b'{' {
            delta += 1;
        } else if b == b'}' {
            delta -= 1;
        }
        i += 1;
    }
    delta
}

fn sym(kind: &str, name: &str, line: usize, container: Option<&str>) -> Symbol {
    Symbol {
        kind: kind.to_string(),
        name: name.to_string(),
        line: line as u32,
        container: container.map(|c| c.to_string()),
    }
}

/// 提取一个文件的符号（lang_of 判定语言后调用）
pub fn extract(path: &str, content: &str) -> Vec<Symbol> {
    match lang_of(path) {
        Some("java") => extract_java(content),
        Some("js") | Some("ts") => extract_js_ts(content),
        Some("vue") => extract_vue(content),
        Some("py") => extract_python(content),
        Some("kt") => extract_kotlin(content),
        Some("rs") => extract_rust(content),
        Some("go") => extract_go(content),
        _ => vec![],
    }
}

fn extract_java(content: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    // (类体所在深度, 类名, 是否已进入类体)
    let mut class_stack: Vec<(i32, String, bool)> = Vec::new();
    let mut depth: i32 = 0;

    for (i, raw) in content.lines().enumerate() {
        let trimmed = raw.trim_start();
        let delta = if trimmed.is_empty() || is_comment_line(trimmed, "java") {
            0
        } else {
            brace_delta(raw)
        };
        let depth_before = depth;
        depth = (depth + delta).max(0);
        // 标记延迟换行花括号（Allman 风格）已进入类体
        for frame in &mut class_stack {
            if !frame.2 && depth >= frame.0 {
                frame.2 = true;
            }
        }

        if trimmed.is_empty() || is_comment_line(trimmed, "java") {
            while let Some((d, _, entered)) = class_stack.last() {
                if *entered && depth < *d {
                    class_stack.pop();
                } else {
                    break;
                }
            }
            continue;
        }

        if let Some(caps) = re_java_type().captures(raw) {
            let raw_kind = &caps[1];
            let kind = if raw_kind == "@interface" {
                "interface"
            } else {
                raw_kind
            };
            let name = &caps[2];
            let parent = class_stack.last().map(|(_, n, _)| n.clone());
            out.push(sym(kind, name, i + 1, parent.as_deref()));
            let target_depth = if delta > 0 { depth } else { depth_before + 1 };
            let entered = depth >= target_depth;
            class_stack.push((target_depth, name.to_string(), entered));
            continue;
        }

        if !is_statement_start(trimmed) {
            let cur_class = class_stack.last().map(|(_, n, _)| n.as_str());
            let at_member_level = class_stack
                .last()
                .map(|(d, _, _)| depth_before == *d)
                .unwrap_or(false);

            if at_member_level {
                if let Some(caps) = re_java_ctor().captures(raw) {
                    let name = &caps[1];
                    if cur_class == Some(name) {
                        out.push(sym("method", name, i + 1, cur_class));
                        while let Some((d, _, entered)) = class_stack.last() {
                            if *entered && depth < *d {
                                class_stack.pop();
                            } else {
                                break;
                            }
                        }
                        continue;
                    }
                }
                if let Some(caps) = re_java_method().captures(raw) {
                    let name = &caps[1];
                    out.push(sym("method", name, i + 1, cur_class));
                } else if let Some(caps) = re_java_field().captures(raw) {
                    let name = &caps[1];
                    if !is_statement_start(name) {
                        out.push(sym("field", name, i + 1, cur_class));
                    }
                }
            }
        }

        while let Some((d, _, entered)) = class_stack.last() {
            if *entered && depth < *d {
                class_stack.pop();
            } else {
                break;
            }
        }
    }
    out
}

fn extract_js_ts(content: &str) -> Vec<Symbol> {
    extract_js_ts_with_offset(content.lines().enumerate())
}

fn extract_js_ts_with_offset<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut current_type: Option<String> = None;
    for (i, raw) in lines {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || is_comment_line(trimmed, "js") {
            continue;
        }
        if let Some(caps) = re_js_class().captures(raw) {
            let name = &caps[1];
            current_type = Some(name.to_string());
            out.push(sym("class", name, i + 1, None));
            continue;
        }
        if let Some(caps) = re_js_interface().captures(raw) {
            let name = &caps[1];
            current_type = Some(name.to_string());
            out.push(sym("interface", name, i + 1, None));
            continue;
        }
        if let Some(caps) = re_js_function().captures(raw) {
            out.push(sym("function", &caps[1], i + 1, None));
            continue;
        }
        if let Some(caps) = re_js_arrow().captures(raw) {
            out.push(sym("function", &caps[1], i + 1, None));
            continue;
        }
        if let Some(caps) = re_js_top_var().captures(raw) {
            out.push(sym("field", &caps[1], i + 1, None));
            continue;
        }
        if is_statement_start(trimmed) {
            continue;
        }
        if let Some(caps) = re_js_method().captures(raw) {
            let name = &caps[1];
            out.push(sym("method", name, i + 1, current_type.as_deref()));
            continue;
        }
        if let Some(caps) = re_ts_prop().captures(raw) {
            out.push(sym("field", &caps[1], i + 1, current_type.as_deref()));
        }
    }
    out
}

fn extract_vue(content: &str) -> Vec<Symbol> {
    let mut in_script = false;
    let mut script_lines: Vec<(usize, &str)> = Vec::new();
    for (i, raw) in content.lines().enumerate() {
        let lower = raw.trim().to_ascii_lowercase();
        if !in_script {
            if lower.starts_with("<script") && !lower.contains("</script>") {
                in_script = true;
            }
            continue;
        }
        if lower.starts_with("</script") {
            in_script = false;
            continue;
        }
        script_lines.push((i, raw));
    }
    extract_js_ts_with_offset(script_lines.into_iter())
}

fn extract_python(content: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    // (缩进, 类名) 栈：def 的容器 = 缩进更小的最近 class
    let mut class_stack: Vec<(usize, String)> = Vec::new();
    for (i, raw) in content.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || is_comment_line(trimmed, "py") {
            continue;
        }
        if let Some(caps) = re_py_class().captures(raw) {
            let indent = caps[1].len();
            let name = &caps[2];
            while let Some((top, _)) = class_stack.last() {
                if *top >= indent {
                    class_stack.pop();
                } else {
                    break;
                }
            }
            class_stack.push((indent, name.to_string()));
            out.push(sym("class", name, i + 1, None));
            continue;
        }
        if let Some(caps) = re_py_def().captures(raw) {
            let indent = caps[1].len();
            while let Some((top, _)) = class_stack.last() {
                if *top >= indent {
                    class_stack.pop();
                } else {
                    break;
                }
            }
            let container = class_stack.last().map(|(_, n)| n.clone());
            out.push(sym("function", &caps[2], i + 1, container.as_deref()));
        }
    }
    out
}

fn extract_kotlin(content: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for (i, raw) in content.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || is_comment_line(trimmed, "kt") {
            continue;
        }
        if let Some(caps) = re_kt_type().captures(raw) {
            let kind = if &caps[1] == "object" { "class" } else { &caps[1] };
            current = Some(caps[2].to_string());
            out.push(sym(kind, &caps[2], i + 1, None));
            continue;
        }
        if let Some(caps) = re_kt_fun().captures(raw) {
            let container = if raw.starts_with(' ') || raw.starts_with('\t') {
                current.as_deref()
            } else {
                None
            };
            out.push(sym("function", &caps[1], i + 1, container));
        }
    }
    out
}

fn extract_rust(content: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for (i, raw) in content.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || is_comment_line(trimmed, "rs") {
            continue;
        }
        if let Some(caps) = re_rs_type().captures(raw) {
            let kind = match &caps[1] {
                "struct" => "class",
                "trait" | "type" => "interface",
                "enum" => "enum",
                _ => "class",
            };
            out.push(sym(kind, &caps[2], i + 1, None));
            continue;
        }
        if let Some(caps) = re_rs_fn().captures(raw) {
            out.push(sym("function", &caps[1], i + 1, None));
            continue;
        }
        if let Some(caps) = re_rs_const().captures(raw) {
            out.push(sym("field", &caps[1], i + 1, None));
        }
    }
    out
}

fn extract_go(content: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for (i, raw) in content.lines().enumerate() {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || is_comment_line(trimmed, "go") {
            continue;
        }
        if let Some(caps) = re_go_type().captures(raw) {
            let kind = if &caps[2] == "interface" {
                "interface"
            } else {
                "class"
            };
            out.push(sym(kind, &caps[1], i + 1, None));
            continue;
        }
        if let Some(caps) = re_go_func().captures(raw) {
            out.push(sym("function", &caps[1], i + 1, None));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_extraction() {
        let src = r#"package com.demo;

import java.util.List;

/**
 * 用户服务
 */
public class UserService extends BaseService implements AutoCloseable {
    private final UserRepository repo;
    public static int COUNT = 0;

    public UserService(UserRepository repo) {
        this.repo = repo;
    }

    @Override
    public void close() {
        String localTmp = "ignored";
    }

    public List<User> findUsers(String keyword) {
        return repo.find(keyword);
    }

    private static class Inner {
        private String tag;
        void run() { }
    }
}

public @interface AuditLog {
    String value() default "";
}
"#;
        let syms = extract_java(src);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"UserService"));
        assert!(names.contains(&"repo"));
        assert!(names.contains(&"COUNT"));
        assert!(names.contains(&"Inner"));
        assert!(names.contains(&"tag"));
        assert!(names.contains(&"close"));
        assert!(names.contains(&"findUsers"));
        assert!(names.contains(&"run"));
        assert!(names.contains(&"AuditLog"));
        // 方法体内部局部变量与语句行不误判为类字段
        assert!(!names.contains(&"localTmp"));
        assert!(!names.contains(&"if"));
        assert!(!names.contains(&"return"));

        let us = syms.iter().find(|s| s.name == "UserService" && s.kind == "class").unwrap();
        assert_eq!(us.line, 8);
        let repo = syms.iter().find(|s| s.name == "repo").unwrap();
        assert_eq!(repo.kind, "field");
        assert_eq!(repo.container.as_deref(), Some("UserService"));
        let fu = syms.iter().find(|s| s.name == "findUsers").unwrap();
        assert_eq!(fu.kind, "method");
        assert_eq!(fu.container.as_deref(), Some("UserService"));
        let run = syms.iter().find(|s| s.name == "run").unwrap();
        assert_eq!(run.container.as_deref(), Some("Inner"));
        let anno = syms.iter().find(|s| s.name == "AuditLog").unwrap();
        assert_eq!(anno.kind, "interface");
    }

    #[test]
    fn js_ts_and_vue_extraction() {
        let src = r#"import { foo } from "./a";

export const APP_CONFIG = { debug: true };

export class UserMapper {
    private cache: Map<string, number> = new Map();
    public find(id: string): User | null {
        return null;
    }
}

export interface Options {
    debug: boolean;
}

export function main(): void {
    const helper = (x: number) => x + 1;
    for (let i = 0; i < 3; i++) { foo(i); }
}

export type Result = { ok: boolean };

const arrow = async (a: string) => a;
"#;
        let syms = extract_js_ts(src);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"APP_CONFIG"));
        assert!(names.contains(&"UserMapper"));
        assert!(names.contains(&"Options"));
        assert!(names.contains(&"Result"));
        assert!(names.contains(&"main"));
        assert!(names.contains(&"find"));
        assert!(names.contains(&"arrow"));
        assert!(names.contains(&"cache"));
        assert!(!names.contains(&"foo"));
        let find = syms.iter().find(|s| s.name == "find").unwrap();
        assert_eq!(find.container.as_deref(), Some("UserMapper"));
        let cache = syms.iter().find(|s| s.name == "cache").unwrap();
        assert_eq!(cache.kind, "field");

        let vue = "<template>\n  <div />\n</template>\n<script setup lang=\"ts\">\nconst count = ref(0);\nfunction submitForm() {}\n</script>\n";
        let vsyms = extract("src/App.vue", vue);
        let sf = vsyms.iter().find(|s| s.name == "submitForm").unwrap();
        assert_eq!(sf.kind, "function");
        assert_eq!(sf.line, 6);
        let cnt = vsyms.iter().find(|s| s.name == "count").unwrap();
        assert_eq!(cnt.kind, "field");
        assert_eq!(cnt.line, 5);
    }

    #[test]
    fn python_extraction() {
        let src = r#"import os

class Service:
    def __init__(self):
        self.x = 1

    async def run(self, name: str) -> None:
        def inner():
            pass
        return name

def top_level(a, b):
    return a + b
"#;
        let syms = extract_python(src);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Service"));
        assert!(names.contains(&"__init__"));
        assert!(names.contains(&"run"));
        assert!(names.contains(&"inner"));
        assert!(names.contains(&"top_level"));
        let run = syms.iter().find(|s| s.name == "run").unwrap();
        assert_eq!(run.container.as_deref(), Some("Service"));
        let tl = syms.iter().find(|s| s.name == "top_level").unwrap();
        assert!(tl.container.is_none());
    }

    #[test]
    fn lang_detect() {
        assert_eq!(lang_of("src/main/java/A.java"), Some("java"));
        assert_eq!(lang_of("a/b/c.tsx"), Some("ts"));
        assert_eq!(lang_of("src/App.vue"), Some("vue"));
        assert_eq!(lang_of("src/main.rs"), Some("rs"));
        assert_eq!(lang_of("x.py"), Some("py"));
        assert_eq!(lang_of(".gitignore"), None);
        assert_eq!(lang_of("pom.xml"), None);
    }
}
