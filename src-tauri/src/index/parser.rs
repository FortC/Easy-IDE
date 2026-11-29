//! md 文本解析：frontmatter / 标题 / 标签 / wikilink / 块 id。
//! 只读不写：解析结果供索引层使用，绝不改动原始文本。

use super::model::{BlockId, Heading, NoteLink};
use regex::Regex;
use std::sync::LazyLock;

static RE_WIKILINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\[\[([^\[\]]+?)\]\]").unwrap());
static RE_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^ {0,3}(#{1,6})[ \t]+(\S.*?)[ \t]*$").unwrap());
// 标签：# 前必须是行首、空白、常见中英文分隔符或左括号（严禁紧贴 CSS/HTML/URL 的 : = " ' / . ;）
static RE_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)(^|[\s\u{3000}，。；、（）【】《》「」『』(\[{-])#([\p{L}\p{N}_][\p{L}\p{N}_/-]*)")
        .unwrap()
});
static RE_BLOCK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\^([A-Za-z0-9-]+)\s*$").unwrap());
static RE_INLINE_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`+[^`\n]*`+").unwrap());
static RE_MD_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[[^\]\[]*\]\([^)\n]*\)").unwrap());
static RE_STYLE_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<style\b[^>]*>[\s\S]*?</style\s*>").unwrap());
static RE_SCRIPT_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>[\s\S]*?</script\s*>").unwrap());
static RE_HTML_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--[\s\S]*?-->").unwrap());
static RE_HTML_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"</?[A-Za-z][A-Za-z0-9-]*(?:\s+[^<>\n]*?)?/?>").unwrap());
static RE_BARE_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https?://[^\s<>)\]]+").unwrap());
static RE_MATH_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\$\$[\s\S]*?\$\$").unwrap());
static RE_MATH_INLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$[^$\n]+\$").unwrap());

/// 超过此大小（字节）的文件不解析正文，仅入索引骨架，防止 pathological 文件拖慢扫描
const MAX_PARSE_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct ParsedNote {
    pub aliases: Vec<String>,
    pub yaml_tags: Vec<String>,
    pub body_tags: Vec<String>,
    pub headings: Vec<Heading>,
    pub links: Vec<NoteLink>,
    pub block_ids: Vec<BlockId>,
}

/// 拆出 frontmatter：返回 (yaml 文本, 正文, 正文起始行号)
pub fn split_frontmatter(text: &str) -> (Option<&str>, &str, usize) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let after = match t.strip_prefix("---\n") {
        Some(a) => a,
        None => {
            // 兼容 "---\r\n"
            match t.strip_prefix("---\r\n") {
                Some(a) => a,
                None => return (None, t, 0),
            }
        }
    };
    // 找结束分隔线：行首 "---"（后跟换行或结尾）
    let mut pos = 0usize;
    for line in after.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            let yaml = &after[..pos];
            let body = &after[pos + line.len()..];
            let body_line = yaml.matches('\n').count() + 2; // 开始线 + 结束线
            return (Some(yaml), body, body_line);
        }
        pos += line.len();
    }
    (None, t, 0) // 没有闭合的 frontmatter，当作普通正文
}

fn yaml_strings(v: &serde_yaml::Value) -> Vec<String> {
    match v {
        serde_yaml::Value::String(s) => vec![s.trim().to_string()],
        serde_yaml::Value::Number(n) => vec![n.to_string()],
        serde_yaml::Value::Sequence(seq) => seq
            .iter()
            .filter_map(|x| match x {
                serde_yaml::Value::String(s) => Some(s.trim().to_string()),
                serde_yaml::Value::Number(n) => Some(n.to_string()),
                serde_yaml::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

fn line_of(text: &str, byte_offset: usize) -> usize {
    text[..byte_offset.min(text.len())].matches('\n').count()
}

/// 解析一篇笔记的完整索引信息
pub fn parse_note(text: &str) -> ParsedNote {
    let mut out = ParsedNote::default();
    let (yaml, body, body_start_line) = split_frontmatter(text);

    // ---- frontmatter ----
    if let Some(yaml_str) = yaml {
        if let Ok(v) = serde_yaml::from_str::<serde_yaml::Value>(yaml_str) {
            if let Some(v) = v.get("aliases").or_else(|| v.get("alias")) {
                out.aliases = yaml_strings(v);
            }
            if let Some(v) = v.get("tags").or_else(|| v.get("tag")) {
                // yaml 里 tags 若是逗号分隔字符串，拆开并去掉可能手写的前导 #
                out.yaml_tags = yaml_strings(v)
                    .into_iter()
                    .flat_map(|s| {
                        s.split(',')
                            .map(|x| x.trim().trim_start_matches('#').trim_end_matches('/').to_string())
                            .collect::<Vec<_>>()
                    })
                    .filter(|s| !s.is_empty())
                    .collect();
            }
        }
    }

    // 先掩码围栏代码块（保留行数），避免代码块里的 `# 注释` 进大纲、`[[0]]` 进反链
    let no_fence = mask_fenced_blocks(body);
    let no_code = replace_preserving_newlines(&no_fence, &RE_INLINE_CODE);

    // ---- wikilinks（跳过围栏代码块与行内代码，避免代码下标 `a[[0]]` 误建双链）----
    for cap in RE_WIKILINK.captures_iter(&no_code) {
        let whole = cap.get(0).unwrap();
        let embed = &cap[1] == "!";
        let inner = cap[2].trim();
        let (target_part, alias) = match inner.split_once('|') {
            Some((t, a)) => (t.trim(), Some(a.trim().to_string())),
            None => (inner, None),
        };
        let (target, subpath) = match target_part.split_once('#') {
            Some((t, s)) if !s.is_empty() => (t.trim().to_string(), Some(s.to_string())),
            Some((t, _)) => (t.trim().to_string(), None),
            None => (target_part.to_string(), None),
        };
        out.links.push(NoteLink {
            raw: whole.as_str().to_string(),
            target,
            subpath,
            alias,
            embed,
            line: line_of(&no_code, whole.start()) + body_start_line,
        });
    }

    // ---- 标题（跳过围栏代码块，避免 shell/python `# 注释` 污染大纲）----
    for cap in RE_HEADING.captures_iter(&no_fence) {
        let whole = cap.get(0).unwrap();
        out.headings.push(Heading {
            level: cap[1].len() as u8,
            text: cap[2].trim().trim_end_matches('#').trim().to_string(),
            line: line_of(&no_fence, whole.start()) + body_start_line,
        });
    }

    // ---- 块 id（行尾 ^id，逐行扫描更快，跳过代码块）----
    for (i, line) in no_fence.lines().enumerate() {
        if let Some(cap) = RE_BLOCK_ID.captures(line) {
            out.block_ids.push(BlockId {
                id: cap[1].to_string(),
                line: i + body_start_line,
            });
        }
    }

    // ---- 正文标签：掩码代码/HTML/CSS/URL/公式/链接并过滤色值与代码噪音 ----
    let masked = mask_code_and_links_from_no_fence(&no_fence);
    for cap in RE_TAG.captures_iter(&masked) {
        let m = cap.get(2).unwrap();
        let tag = m.as_str().trim_end_matches('/').to_string();
        if tag.is_empty() || is_noise_tag(&tag, &masked, m.end()) {
            continue;
        }
        if !out.body_tags.contains(&tag) {
            out.body_tags.push(tag);
        }
    }

    out
}

/// 替换正则命中区域为等长空格，同时完整保留其中的 `\n`（确保后续行号计算完全不变）
fn replace_preserving_newlines(input: &str, re: &Regex) -> String {
    re.replace_all(input, |caps: &regex::Captures| {
        caps.get(0)
            .unwrap()
            .as_str()
            .chars()
            .map(|c| if c == '\n' { '\n' } else { ' ' })
            .collect::<String>()
    })
    .into_owned()
}

/// 掩码围栏代码块（支持 ``` / ~~~ 及引用块内 `> ``` `，保留行数）
fn mask_fenced_blocks(body: &str) -> String {
    let mut fenced: Vec<&str> = Vec::new();
    let mut in_fence = false;
    let mut fence_char: u8 = 0;
    let mut fence_len: usize = 0;
    for line in body.lines() {
        // 兼容引用块内的围栏（如 `> ```css`）
        let trimmed = line.trim_start_matches(|c: char| c == ' ' || c == '\t' || c == '>');
        let bytes = trimmed.as_bytes();
        let ch = bytes.first().copied().unwrap_or(0);
        if ch == b'`' || ch == b'~' {
            let run = bytes.iter().take_while(|&&b| b == ch).count();
            if run >= 3 {
                if !in_fence {
                    in_fence = true;
                    fence_char = ch;
                    fence_len = run;
                    fenced.push("");
                    continue;
                } else if ch == fence_char
                    && run >= fence_len
                    && trimmed[run..].trim().is_empty()
                {
                    in_fence = false;
                    fenced.push("");
                    continue;
                }
            }
        }
        if in_fence {
            fenced.push("");
        } else {
            fenced.push(line);
        }
    }
    fenced.join("\n")
}

/// 在已去围栏的正文上掩码会影响标签扫描的区域：
/// `<style>/<script>` 块、HTML 注释/标签、LaTeX 公式、裸 URL、行内代码、wikilink、md 链接
fn mask_code_and_links_from_no_fence(no_fence: &str) -> String {
    let mut s = no_fence.to_string();
    for re in [
        &*RE_STYLE_BLOCK,
        &*RE_SCRIPT_BLOCK,
        &*RE_HTML_COMMENT,
        &*RE_HTML_TAG,
        &*RE_MATH_BLOCK,
        &*RE_MATH_INLINE,
        &*RE_INLINE_CODE,
        &*RE_WIKILINK,
        &*RE_MD_LINK,
        &*RE_BARE_URL,
    ] {
        s = replace_preserving_newlines(&s, re);
    }
    s
}

/// 判定提取到的正文 `#tag` 是否为 CSS 色值 / CSS 选择器 / 预处理器指令 / 纯数字噪音
pub(crate) fn is_noise_tag(tag: &str, masked_body: &str, match_end: usize) -> bool {
    // 1) 纯数字（如 #2024、#123）
    if tag.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // 2) 常见 C/C++/C# 预处理器指令
    let low = tag.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "include"
            | "define"
            | "ifdef"
            | "ifndef"
            | "endif"
            | "elif"
            | "undef"
            | "pragma"
            | "region"
            | "endregion"
    ) {
        return true;
    }
    // 3) 后紧跟 CSS 选择器/属性语法字符（如 `#app {`、`#main:hover`、`#btn.active`、`#fff;`）
    let after = masked_body.get(match_end..).unwrap_or("");
    let next_ch = after.chars().next();
    let after_ws_ch = after.trim_start_matches([' ', '\t']).chars().next();
    if matches!(next_ch, Some('{' | '.' | '>' | '+' | '~')) || matches!(after_ws_ch, Some('{')) {
        return true;
    }
    // 4) CSS 十六进制颜色值（#fff / #333 / #1e1e1e / #8b6cef / #dcddde / #ffffff / #ff00aa88）
    if is_css_hex_color(&low, next_ch) {
        return true;
    }
    false
}

/// 精准识别 CSS 十六进制色值：
/// - 3/4/6/8 位纯十六进制且含数字（如 #1e1e1e、#8b6cef、#f6f6f6、#333、#0f0）→ 必为色值
/// - 6/8 位纯十六进制字母（如 #ffffff、#dcddde、#dbdbdc、#eeeeee）→ 除极少数真实英文词外一律判为色值
/// - 3/4 位纯十六进制同字母重复（#fff/#eee/#ddd/#ccc/#bbb/#aaa/#ffff）或紧跟 CSS 结束符 `;` / `,` / `)` → 色值
fn is_css_hex_color(low: &str, next_ch: Option<char>) -> bool {
    let len = low.len();
    if !matches!(len, 3 | 4 | 6 | 8) || !low.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let has_digit = low.bytes().any(|b| b.is_ascii_digit());
    if has_digit {
        return true;
    }
    if len == 6 || len == 8 {
        return !matches!(low, "facade" | "decade" | "beaded" | "accede" | "efface");
    }
    // 3/4 位纯字母 [a-f]：如 #fff/#eee/#ccc 或后接 CSS 标点 `;` `,` `)`
    let all_same = low.bytes().all(|b| b == low.as_bytes()[0]);
    all_same || matches!(next_ch, Some(';' | ',' | ')' | '}'))
}

/// 判断是否应该跳过（体积过大）
pub fn too_large(size: u64) -> bool {
    size > MAX_PARSE_SIZE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_basic() {
        let text = "---\ntitle: hi\naliases: [a, b]\ntags:\n  - x/y\n  - z\n---\n# Head\nbody";
        let (yaml, body, line) = split_frontmatter(text);
        let yaml = yaml.unwrap();
        assert!(yaml.contains("aliases"));
        assert!(body.starts_with("# Head"));
        assert_eq!(line, 7);
        let p = parse_note(text);
        assert_eq!(p.aliases, vec!["a", "b"]);
        assert_eq!(p.yaml_tags, vec!["x/y", "z"]);
    }

    #[test]
    fn frontmatter_string_tags() {
        let text = "---\ntags: a, b/c\n---\nhello";
        let p = parse_note(text);
        assert_eq!(p.yaml_tags, vec!["a", "b/c"]);
    }

    #[test]
    fn wikilinks_variants() {
        let text = "# t\n[[Note A]] [[B|别名]] [[C#标题]] [[D#^abc1]] ![[E]] ![[img.png]] [[#同文件标题]]";
        let p = parse_note(text);
        assert_eq!(p.links.len(), 7);
        assert_eq!(p.links[0].target, "Note A");
        assert!(!p.links[0].embed);
        assert_eq!(p.links[1].alias.as_deref(), Some("别名"));
        assert_eq!(p.links[2].subpath.as_deref(), Some("标题"));
        assert_eq!(p.links[3].subpath.as_deref(), Some("^abc1"));
        assert!(p.links[4].embed);
        assert!(p.links[5].embed);
        assert_eq!(p.links[6].target, "");
    }

    #[test]
    fn tags_from_body_only() {
        let text = "正文 #foo/bar 标签\n#顶级\n`代码 #fake`\n```\n块 #notag\n```\n[[a#head]] [x](u#f) C# 不算\n#2024 数字不算";
        let p = parse_note(text);
        assert!(p.body_tags.contains(&"foo/bar".to_string()));
        assert!(p.body_tags.contains(&"顶级".to_string()));
        assert!(!p.body_tags.contains(&"fake".to_string()));
        assert!(!p.body_tags.contains(&"notag".to_string()));
        assert!(!p.body_tags.contains(&"head".to_string()));
        assert!(!p.body_tags.contains(&"2024".to_string()));
    }

    #[test]
    fn headings_and_block_ids() {
        let text = "---\nk: v\n---\n# 一\n## 二\n内容 ^blk01\n";
        let p = parse_note(text);
        assert_eq!(p.headings.len(), 2);
        assert_eq!(p.headings[0].text, "一");
        assert_eq!(p.headings[0].line, 3);
        assert_eq!(p.block_ids[0].id, "blk01");
    }

    #[test]
    fn no_frontmatter() {
        let (yaml, _, _) = split_frontmatter("# just body");
        assert!(yaml.is_none());
    }

    #[test]
    fn filters_css_colors_html_urls_and_code_noise() {
        let text = r##"---
tags: ["#显式标签", java/spring]
---
正文 #架构设计 （#性能）
暗色：--background-primary:#1e1e1e / #8b6cef / #ffffff / #dcddde / #dbdbdc / #f6f6f6 / #333 / #fff / #ff00aa88
<style>
#app { color: #123456; }
#sidebar-main { background: #fafafa; }
</style>
<span style="color: #8b6cef">文本</span>
<a href="#section-1">跳锚点</a>
<!-- #注释标签 -->
参考 https://example.com/docs/#quick-start 与 http://localhost:8080/#debug
#main-box { display: flex; }
#include <stdio.h>
#define MAX 10
$$ #mathTag $$
```bash
# 这是脚本注释不是大纲标题
echo [[假双链]] #假标签
```
> ```css
> #quote-css { color: #abcdef; }
> ```
"##;
        let p = parse_note(text);
        assert_eq!(p.yaml_tags, vec!["显式标签", "java/spring"]);
        assert_eq!(p.body_tags, vec!["架构设计", "性能"]);
        assert!(p.headings.is_empty(), "code comment leaked into headings: {:?}", p.headings);
        assert!(p.links.is_empty(), "code wikilink leaked into links: {:?}", p.links);
    }
}
