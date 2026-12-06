//! 代码索引引擎：工作区文本文件清单 + 符号索引 + 并行全文搜索。
//! 与 index::engine 相同的缓存策略：mtime/size 校验增量，缓存可随时删除重建。

use super::extract;
use super::model::{CodeFileEntry, CodeHit, FileSymbols, Symbol, SymbolHit, TextHit};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const CODE_CACHE_VERSION: u32 = 2;

/// 符号提取的文件大小上限（过大的生成文件不值得解析）
const MAX_SYMBOL_FILE_SIZE: u64 = 2 * 1024 * 1024;
/// 全文搜索的文件大小上限
const MAX_SEARCH_FILE_SIZE: u64 = 2 * 1024 * 1024;
/// 全文搜索默认结果上限
const DEFAULT_MAX_HITS: usize = 500;

/// 索引/搜索时跳过的目录（编译产物、依赖、版本库、应用私有目录）
pub fn is_excluded_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".svn" | ".easyide" | "node_modules" | "target" | "build" | "dist" | "out"
            | ".gradle" | "vendor" | "bower_components" | "__pycache__" | ".venv" | "venv"
            | ".next" | ".nuxt" | ".cache" | "cmake-build-debug" | "cmake-build-release"
            | "$RECYCLE.BIN" | "System Volume Information"
    )
}

/// 参与文件清单/全文搜索的文本扩展名（含 md；点开头的配置文件按文件名识别）
pub(crate) fn is_text_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    if let Some(stripped) = lower.strip_prefix('.') {
        // .gitignore / .env / .editorconfig 等：文件名本身以点开头
        if !stripped.contains('.') {
            return true;
        }
    }
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(
        ext,
        "md" | "markdown" | "java" | "xml" | "json" | "js" | "mjs" | "cjs" | "jsx" | "ts"
            | "tsx" | "mts" | "py" | "c" | "h" | "cpp" | "hpp" | "cc" | "cxx" | "html" | "htm"
            | "vue" | "svelte" | "css" | "scss" | "less" | "sql" | "yml" | "yaml" | "toml"
            | "properties" | "ini" | "conf" | "cfg" | "sh" | "bash" | "zsh" | "txt" | "log"
            | "gradle" | "kt" | "kts" | "rs" | "go" | "bat" | "cmd" | "csv"
    )
}

fn rel_path(root: &Path, full: &Path) -> String {
    full.strip_prefix(root)
        .unwrap_or(full)
        .to_string_lossy()
        .replace('\\', "/")
}

fn mtime_of(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Default, Clone)]
pub struct CodeIndexEngine {
    /// 工作区全部文本文件：rel path -> 条目（Ctrl+P 与全文搜索的候选集）
    pub files: BTreeMap<String, CodeFileEntry>,
    /// 代码文件符号：rel path -> 符号集合
    pub symbols: BTreeMap<String, FileSymbols>,
}

/// 锁外预解析结果：watcher 在锁外完成磁盘读与符号提取，仅以微秒级持锁写回内存表
pub enum PreparedCodeUpdate {
    Remove,
    Unchanged,
    Upsert {
        entry: CodeFileEntry,
        symbols: Option<FileSymbols>,
    },
}

/// 锁外准备单个代码文件的更新数据（避免在持有全局 VaultContext 锁时做磁盘 IO 与正则解析）
pub fn prepare_file_update(
    root: &Path,
    rel: &str,
    prev: Option<(u64, u64)>,
) -> PreparedCodeUpdate {
    let full = root.join(rel);
    if !full.exists() {
        return PreparedCodeUpdate::Remove;
    }
    let name = full
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| rel.to_string());
    if !is_text_file(&name) {
        return PreparedCodeUpdate::Unchanged;
    }
    let Ok(meta) = std::fs::metadata(&full) else {
        return PreparedCodeUpdate::Remove;
    };
    let mtime = mtime_of(&meta);
    let size = meta.len();
    if prev == Some((mtime, size)) {
        return PreparedCodeUpdate::Unchanged;
    }
    let symbols = if extract::lang_of(rel).is_some() && size <= MAX_SYMBOL_FILE_SIZE {
        std::fs::read_to_string(&full).ok().map(|text| FileSymbols {
            path: rel.to_string(),
            mtime,
            size,
            symbols: extract::extract(rel, &text),
        })
    } else {
        None
    };
    PreparedCodeUpdate::Upsert {
        entry: CodeFileEntry { name, mtime, size },
        symbols,
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CodeCacheFile {
    version: u32,
    files: Vec<(String, CodeFileEntry)>,
    symbols: Vec<FileSymbols>,
}

fn walk_files(root: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !is_excluded_dir(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
}

impl CodeIndexEngine {
    /// 全量扫描（无缓存时的冷启动路径；当前主路径为 refresh_against_disk，保留为工具 API）
    #[allow(dead_code)]
    pub fn scan(root: &Path) -> Result<Self> {
        let mut engine = CodeIndexEngine::default();
        for entry in walk_files(root) {
            let rel = rel_path(root, entry.path());
            engine.upsert_file(&rel, entry.path(), entry.metadata().ok());
        }
        Ok(engine)
    }

    /// 打开工作区时的增量校验：缓存命中且 mtime/size 一致则跳过解析；
    /// 脏文件超过阈值时自动启用多核并行读盘与符号提取，显著加速大仓冷启动与分支切换。
    pub fn refresh_against_disk(&mut self, root: &Path) {
        let mut disk_files = std::collections::HashSet::new();
        let mut need_symbols: Vec<(String, std::path::PathBuf, u64, u64)> = Vec::new();

        for entry in walk_files(root) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_text_file(&name) {
                continue;
            }
            let rel = rel_path(root, entry.path());
            disk_files.insert(rel.clone());
            let meta = entry.metadata().ok();
            let (mtime, size) = meta
                .as_ref()
                .map(|m| (mtime_of(m), m.len()))
                .unwrap_or((0, 0));
            let unchanged = self.files.get(&rel).map(|f| f.mtime == mtime && f.size == size);
            let sym_unchanged = self.symbols.get(&rel).map(|f| f.mtime == mtime && f.size == size);
            if unchanged != Some(true) {
                self.files.insert(rel.clone(), CodeFileEntry { name, mtime, size });
                if extract::lang_of(&rel).is_some() && size <= MAX_SYMBOL_FILE_SIZE {
                    need_symbols.push((rel, entry.path().to_path_buf(), mtime, size));
                } else {
                    self.symbols.remove(&rel);
                }
            } else if sym_unchanged != Some(true) && extract::lang_of(&rel).is_some() && size <= MAX_SYMBOL_FILE_SIZE {
                // 文件清单没变但符号缺失/过期（例如缓存版本升级）
                need_symbols.push((rel, entry.path().to_path_buf(), mtime, size));
            }
        }
        self.files.retain(|k, _| disk_files.contains(k));
        self.symbols.retain(|k, _| disk_files.contains(k));

        if need_symbols.is_empty() {
            return;
        }
        if need_symbols.len() <= 32 {
            for (rel, full, mtime, size) in need_symbols {
                if let Ok(text) = std::fs::read_to_string(&full) {
                    let syms = extract::extract(&rel, &text);
                    self.symbols.insert(
                        rel.clone(),
                        FileSymbols {
                            path: rel,
                            mtime,
                            size,
                            symbols: syms,
                        },
                    );
                }
            }
            return;
        }
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(need_symbols.len());
        let extracted: Vec<FileSymbols> = std::thread::scope(|s| {
            let jobs = &need_symbols;
            let handles: Vec<_> = (0..threads)
                .map(|tid| {
                    s.spawn(move || -> Vec<FileSymbols> {
                        let mut local = Vec::new();
                        for i in (tid..jobs.len()).step_by(threads) {
                            let (ref rel, ref full, mtime, size) = jobs[i];
                            if let Ok(text) = std::fs::read_to_string(full) {
                                let syms = extract::extract(rel, &text);
                                local.push(FileSymbols {
                                    path: rel.clone(),
                                    mtime,
                                    size,
                                    symbols: syms,
                                });
                            }
                        }
                        local
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for fs in extracted {
            self.symbols.insert(fs.path.clone(), fs);
        }
    }

    /// 读取并索引单个文件（清单 + 符号）；文件不可读则仅记录清单
    fn upsert_file(&mut self, rel: &str, full: &Path, meta: Option<std::fs::Metadata>) {
        let meta = match meta.or_else(|| std::fs::metadata(full).ok()) {
            Some(m) => m,
            None => {
                self.files.remove(rel);
                self.symbols.remove(rel);
                return;
            }
        };
        let name = full
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| rel.to_string());
        let mtime = mtime_of(&meta);
        let size = meta.len();
        self.files.insert(
            rel.to_string(),
            CodeFileEntry {
                name,
                mtime,
                size,
            },
        );
        if extract::lang_of(rel).is_some() && size <= MAX_SYMBOL_FILE_SIZE {
            if let Ok(text) = std::fs::read_to_string(full) {
                let syms = extract::extract(rel, &text);
                self.symbols.insert(
                    rel.to_string(),
                    FileSymbols {
                        path: rel.to_string(),
                        mtime,
                        size,
                        symbols: syms,
                    },
                );
            }
        }
    }

    /// 将锁外预解析结果写回内存索引；返回是否产生了实质变更
    pub fn apply_prepared_update(&mut self, rel: &str, update: PreparedCodeUpdate) -> bool {
        match update {
            PreparedCodeUpdate::Remove => {
                self.files.remove(rel).is_some() | self.symbols.remove(rel).is_some()
            }
            PreparedCodeUpdate::Unchanged => false,
            PreparedCodeUpdate::Upsert { entry, symbols } => {
                self.files.insert(rel.to_string(), entry);
                if let Some(fs) = symbols {
                    self.symbols.insert(rel.to_string(), fs);
                } else {
                    self.symbols.remove(rel);
                }
                true
            }
        }
    }

    /// 单文件更新（监听器触发）：返回是否有变化
    #[allow(dead_code)]
    pub fn update_file(&mut self, root: &Path, rel: &str) -> bool {
        let prev = self.files.get(rel).map(|f| (f.mtime, f.size));
        let prep = prepare_file_update(root, rel, prev);
        self.apply_prepared_update(rel, prep)
    }

    /// 该路径是否归代码索引管（watcher 分流用）
    pub fn is_trackable(&self, rel: &str) -> bool {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        is_text_file(name)
    }

    pub fn save_cache(&self, cache_path: &Path) {
        let cache = CodeCacheFile {
            version: CODE_CACHE_VERSION,
            files: self.files.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            symbols: self.symbols.values().cloned().collect(),
        };
        if let Ok(json) = serde_json::to_string(&cache) {
            crate::config::atomic_write(cache_path, json.as_bytes());
        }
    }

    pub fn load_cache(cache_path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(cache_path).ok()?;
        let cache: CodeCacheFile = serde_json::from_str(&text).ok()?;
        if cache.version != CODE_CACHE_VERSION {
            return None;
        }
        Some(CodeIndexEngine {
            files: cache.files.into_iter().collect(),
            symbols: cache
                .symbols
                .into_iter()
                .map(|f| (f.path.clone(), f))
                .collect(),
        })
    }

    pub fn cache_path(config_dir: &Path, vault_root: &Path) -> std::path::PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(vault_root.to_string_lossy().as_bytes());
        let hash = format!("{:x}", hasher.finalize());
        config_dir.join("cache").join("code-index").join(format!("{}.json", &hash[..24]))
    }

    /// 符号检索：名称匹配（大小写不敏感），前缀 > 词边界 > 包含；可按 kind 过滤
    pub fn search_symbols(
        &self,
        query: &str,
        kinds: Option<&[String]>,
        limit: usize,
    ) -> Vec<SymbolHit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        let mut hits: Vec<(u32, SymbolHit)> = Vec::new();
        for (path, fs) in &self.symbols {
            for s in &fs.symbols {
                if let Some(ks) = kinds {
                    if !ks.iter().any(|k| k == &s.kind) {
                        continue;
                    }
                }
                let name_lower = s.name.to_lowercase();
                // rank 越小越靠前；模糊命中统一落在 1000 段，与精确命中分层
                let rank = if name_lower.starts_with(&q) {
                    0
                } else if word_boundary_contains(&s.name, &name_lower, &q) {
                    1
                } else if name_lower.contains(&q) {
                    2
                } else {
                    match fuzzy_score(&name_lower, &q) {
                        Some(sc) => 1000 + sc,
                        None => continue,
                    }
                };
                hits.push((
                    rank,
                    SymbolHit {
                        kind: s.kind.clone(),
                        name: s.name.clone(),
                        line: s.line,
                        container: s.container.clone(),
                        path: path.clone(),
                    },
                ));
            }
        }
        hits.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.name.len().cmp(&b.1.name.len()))
                .then(a.1.path.cmp(&b.1.path))
        });
        hits.into_iter().take(limit).map(|(_, h)| h).collect()
    }

    /// 文件名检索：名称优先（前缀 > 包含），路径包含兜底
    pub fn search_files(&self, query: &str, limit: usize) -> Vec<CodeHit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        let mut hits: Vec<(u32, CodeHit)> = Vec::new();
        for (path, entry) in &self.files {
            let name_lower = entry.name.to_lowercase();
            let stem_lower = name_lower.split('.').next().unwrap_or(&name_lower);
            let path_lower = path.to_lowercase();
            // rank 越小越靠前；模糊命中统一落在 1000 段，与精确命中分层
            let rank = if stem_lower.starts_with(&q) {
                0
            } else if name_lower.contains(&q) {
                1
            } else if path_lower.contains(&q) {
                2
            } else if let Some(sc) = fuzzy_score(stem_lower, &q) {
                1000 + sc
            } else {
                continue;
            };
            hits.push((
                rank,
                CodeHit {
                    path: path.clone(),
                    name: entry.name.clone(),
                },
            ));
        }
        hits.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.name.len().cmp(&b.1.name.len()))
                .then(a.1.path.cmp(&b.1.path))
        });
        hits.into_iter().take(limit).map(|(_, h)| h).collect()
    }

    /// 单文件符号（大纲面板）
    pub fn file_symbols(&self, path: &str) -> Vec<Symbol> {
        self.symbols
            .get(path)
            .map(|f| f.symbols.clone())
            .unwrap_or_default()
    }

    /// 全文搜索的候选文件（≤ 上限大小）
    pub fn search_candidates(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|(_, e)| e.size <= MAX_SEARCH_FILE_SIZE)
            .map(|(k, _)| k.clone())
            .collect()
    }
}

/// 词边界包含：query 出现在 camelHump 或 _/$ 分词边界之后（如 "service" 命中 "UserService"）。
/// 按字符粒度比对并推进游标，杜绝中文/UTF-8 多字节标识符在字节切片时触发 char boundary panic。
fn word_boundary_contains(name: &str, name_lower: &str, q: &str) -> bool {
    if q.is_empty() {
        return false;
    }
    let orig_chars: Vec<char> = name.chars().collect();
    let mut start = 0;
    while let Some(pos) = name_lower[start..].find(q) {
        let at = start + pos;
        let char_idx = name_lower[..at].chars().count();
        let boundary_before = char_idx == 0
            || matches!(orig_chars.get(char_idx.wrapping_sub(1)), Some('_' | '$'))
            || (orig_chars
                .get(char_idx.wrapping_sub(1))
                .is_some_and(|c| c.is_lowercase() || c.is_ascii_digit())
                && orig_chars.get(char_idx).is_some_and(|c| c.is_uppercase()));
        if boundary_before {
            return true;
        }
        let step = name_lower[at..].chars().next().map_or(1, char::len_utf8);
        start = at + step;
    }
    false
}

/// 模糊匹配打分（子序列），命中返回 Some(分数)，越小越靠前。
/// 支持两种直觉：
///   - 连续片段优先：`gt` 命中 `getTitle` 优于命中 `g`…`a`…`t` 的长名
///   - 首字母优先：`gt` 命中 `getTitle` 的 g+t（驼峰缩写）优于中间的 t+g
///
/// 分数按「跳字符号数 + 首字符惩罚 + 总跨度惩罚」合成，无外部依赖。
fn fuzzy_score(name_lower: &str, q: &str) -> Option<u32> {
    if q.is_empty() || q.len() > name_lower.len() {
        return None;
    }
    let chars: Vec<char> = name_lower.chars().collect();
    let needle: Vec<char> = q.chars().collect();

    // 贪心匹配：每一步都优先取「词首」（前一个字符是分隔符或大小写边界），
    // 其次取紧邻位置，这样 getTitle 能被 gt 以最短跨度命中。
    let mut score: u32 = 0;
    let mut qi = 0usize;
    let mut last_hit: Option<usize> = None;
    for (i, c) in chars.iter().enumerate() {
        if c != &needle[qi] {
            continue;
        }
        // 跳跃惩罚：与上一次命中距离越远扣得越狠
        if let Some(prev) = last_hit {
            let gap = (i - prev - 1) as u32;
            score += gap * gap;
        } else if i > 0 {
            // 首字符没落在开头需要付出代价
            score += i as u32;
        }
        // 词首不加罚，中间命中加一点，偏好驼峰/分隔符词首
        if i > 0 {
            let prev = chars[i - 1];
            if !(prev == '_' || prev == '.' || prev == '-' || prev == '/') {
                score += 1;
            }
        }
        last_hit = Some(i);
        qi += 1;
        if qi == needle.len() {
            // 全局跨度惩罚：命中散落在超长名字里多半不是用户想要的
            let span = i + 1;
            score += (span as u32) / 8;
            return Some(score);
        }
    }
    None
}

/// 零分配 ASCII 大小写不敏感子串判定（needle_lower 必须已全部小写且为纯 ASCII）。
/// 先按首字节双大小写快速扫描再比对剩余字节，避免每行 `to_lowercase()` 的海量堆分配。
pub(crate) fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let nlen = needle_lower.len();
    if nlen == 0 {
        return true;
    }
    if haystack.len() < nlen {
        return false;
    }
    let first_lo = needle_lower[0];
    let first_hi = first_lo.to_ascii_uppercase();
    let end = haystack.len() - nlen;
    let mut i = 0;
    while i <= end {
        let b = haystack[i];
        if (b == first_lo || b == first_hi)
            && haystack[i..i + nlen].eq_ignore_ascii_case(needle_lower)
        {
            return true;
        }
        i += 1;
    }
    false
}

/// 零分配精确字节子串判定，用于整文件快速预筛选跳过不命中文件
#[inline]
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    let nlen = needle.len();
    if nlen == 0 {
        return true;
    }
    if haystack.len() < nlen {
        return false;
    }
    let first = needle[0];
    let end = haystack.len() - nlen;
    let mut i = 0;
    while i <= end {
        if haystack[i] == first && &haystack[i..i + nlen] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// 并行全文搜索：候选文件跨线程分片 + 整文件字节预筛 + 零分配 ASCII 不区分大小写匹配
pub fn parallel_text_search(
    root: &Path,
    candidates: &[String],
    query: &str,
    case_sensitive: bool,
    max_hits: usize,
) -> Vec<TextHit> {
    if candidates.is_empty() || query.is_empty() {
        return vec![];
    }
    let max_hits = if max_hits == 0 { DEFAULT_MAX_HITS } else { max_hits };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(candidates.len());
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let ascii_ci = !case_sensitive && needle.is_ascii();
    // 纯 CJK / 符号等大小写无变化的非 ASCII 查询同样可走零分配字节预筛
    let caseless_same = !case_sensitive && !ascii_ci && query.chars().all(|c| !c.is_alphabetic() || (!c.is_uppercase() && !c.is_lowercase()));
    let total = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    // 闭包按引用共享（&AtomicUsize 是 Copy，可被多个线程闭包捕获）
    let total = &total;
    let stop = &stop;

    // 跨步分片：文件列表按路径排序，跨步取数比连续切块负载更均衡
    let mut all: Vec<TextHit> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|tid| {
                let files: Vec<&String> = candidates
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| i % threads == tid)
                    .map(|(_, f)| f)
                    .collect();
                let root = root.to_path_buf();
                let needle = needle.clone();
                s.spawn(move || -> Vec<TextHit> {
                    let mut out = Vec::new();
                    let needle_bytes = needle.as_bytes();
                    for rel in files {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let full = root.join(rel);
                        let Ok(bytes) = std::fs::read(&full) else { continue };
                        // 整文件快速字节预筛：99% 不命中的文件无需 UTF-8 转换与逐行切分
                        if case_sensitive || caseless_same {
                            if !contains_bytes(&bytes, needle_bytes) {
                                continue;
                            }
                        } else if ascii_ci {
                            if !contains_ascii_ci(&bytes, needle_bytes) {
                                continue;
                            }
                        }
                        let text = String::from_utf8_lossy(&bytes);
                        if !case_sensitive && !ascii_ci && !caseless_same && !text.to_lowercase().contains(&needle) {
                            continue;
                        }
                        for (i, line) in text.lines().enumerate() {
                            let hit = if case_sensitive || caseless_same {
                                line.contains(&needle)
                            } else if ascii_ci {
                                contains_ascii_ci(line.as_bytes(), needle_bytes)
                            } else {
                                line.to_lowercase().contains(&needle)
                            };
                            if hit {
                                let trimmed = line.trim();
                                let text_out: String = if trimmed.chars().count() > 200 {
                                    trimmed.chars().take(200).collect()
                                } else {
                                    trimmed.to_string()
                                };
                                out.push(TextHit {
                                    path: rel.to_string(),
                                    line_no: (i + 1) as u32,
                                    text: text_out,
                                });
                                if total.fetch_add(1, Ordering::Relaxed) + 1 >= max_hits {
                                    stop.store(true, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    out
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    all.sort_by(|a, b| a.path.cmp(&b.path).then(a.line_no.cmp(&b.line_no)));
    all.truncate(max_hits);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_score_matches_subsequence() {
        // 驼峰缩写：gt 应能命中 getTitle
        assert!(fuzzy_score("gettitle", "gt").is_some());
        // 普通子序列
        assert!(fuzzy_score("searchpalette", "sp").is_some());
        // 非子序列不应命中
        assert!(fuzzy_score("gettitle", "tz").is_none());
        // 空查询与超长查询
        assert!(fuzzy_score("abc", "").is_none());
        assert!(fuzzy_score("ab", "abc").is_none());
    }

    #[test]
    fn fuzzy_score_prefers_tight_match() {
        // 同为子序列，散落的命中分数必须高于紧凑命中
        let tight = fuzzy_score("gt", "gt").unwrap();
        let loose = fuzzy_score("gxxxxxxxxxxt", "gt").unwrap();
        assert!(tight < loose, "tight={tight} loose={loose}");
        // 开头命中的分数必须小于从中间开始命中
        let at_start = fuzzy_score("gettitle", "get").unwrap();
        let at_middle = fuzzy_score("agetitle", "get").unwrap();
        assert!(at_start < at_middle, "start={at_start} middle={at_middle}");
    }

    #[test]
    fn word_boundary_handles_multibyte_cjk_without_panic() {
        assert!(!word_boundary_contains("用户服务", "用户服务", "户"));
        assert!(word_boundary_contains("用户_服务", "用户_服务", "服务"));
        assert!(word_boundary_contains("UserService", "userservice", "service"));
    }

    #[test]
    fn fuzzy_rank_layering() {
        // 模糊分统一落在 1000 段，确保与精确命中（0/1/2）分层排序时永远靠后
        let fuzzy: u32 = 1000 + fuzzy_score("codebase", "cde").unwrap();
        assert!(0_u32 < fuzzy);
    }

    /// 临时目录里搭一个迷你项目，跑通 扫描→排除→符号检索→文件检索→全文搜索 全链路
    #[test]
    fn scan_search_full_chain() {
        let root = std::env::temp_dir().join(format!("easyide-idx-{}", uuid::Uuid::new_v4()));
        let src = root.join("src").join("main");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(
            src.join("UserService.java"),
            "package com.demo;
public class UserService {
    public void resetAll() { }
}
",
        )
        .unwrap();
        std::fs::write(src.join("helper.ts"), "export const calc = (a: number) => a * 2;
").unwrap();
        // 应被排除的目录
        std::fs::write(root.join("node_modules").join("skip.js"), "class ShouldNotAppear {}
").unwrap();
        // 全文搜索目标（含中文）
        std::fs::write(src.join("notes.md"), "这里有一个独特的锚点词长颈鹿
").unwrap();

        let mut engine = CodeIndexEngine::scan(&root).unwrap();

        // 文件清单：包含目标文件，排除 node_modules
        assert!(engine.files.contains_key("src/main/UserService.java"));
        assert!(engine.files.contains_key("src/main/helper.ts"));
        assert!(engine.files.contains_key("src/main/notes.md"));
        assert!(!engine.files.contains_key("node_modules/skip.js"));

        // 符号：类与方法
        let hits = engine.search_symbols("userservice", None, 10);
        assert!(hits.iter().any(|h| h.name == "UserService" && h.kind == "class"));
        let hits = engine.search_symbols("resetall", None, 10);
        assert!(hits.iter().any(|h| h.name == "resetAll" && h.kind == "method"));
        let hits = engine.search_symbols("shouldnotappear", None, 10);
        assert!(hits.is_empty(), "排除目录内的符号不应出现");

        // 驼峰词边界：calc 命中
        let hits = engine.search_symbols("calc", None, 10);
        assert!(hits.iter().any(|h| h.name == "calc"));

        // 文件检索
        let hits = engine.search_files("userservice", 10);
        assert!(hits.iter().any(|h| h.path == "src/main/UserService.java"));
        let hits = engine.search_files("skip", 10);
        assert!(hits.is_empty());

        // 全文搜索（并行线程池：中文 + ASCII 大小写不敏感 + 大小写敏感）
        let candidates = engine.search_candidates();
        let hits = parallel_text_search(&root, &candidates, "长颈鹿", false, 100);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "src/main/notes.md");
        assert_eq!(hits[0].line_no, 1);

        let ci_hits = parallel_text_search(&root, &candidates, "RESETALL", false, 100);
        assert_eq!(ci_hits.len(), 1);
        assert_eq!(ci_hits[0].path, "src/main/UserService.java");

        let cs_miss = parallel_text_search(&root, &candidates, "RESETALL", true, 100);
        assert!(cs_miss.is_empty());

        assert!(contains_ascii_ci(b"Hello UserService!", b"userservice"));
        assert!(!contains_ascii_ci(b"Hello World", b"userservice"));

        // 缓存 round-trip
        let cache = root.join("cache.json");
        engine.save_cache(&cache);
        let loaded = CodeIndexEngine::load_cache(&cache).unwrap();
        assert_eq!(loaded.files.len(), engine.files.len());
        assert!(loaded.symbols.contains_key("src/main/UserService.java"));

        // 增量更新：改一个文件 → 只该文件重解析；删除 → 移除
        std::fs::write(src.join("helper.ts"), "export function compute() { return 1; }
").unwrap();
        assert!(engine.update_file(&root, "src/main/helper.ts"));
        assert!(!engine.update_file(&root, "src/main/helper.ts"), "无变化不应触发");
        std::fs::remove_file(src.join("helper.ts")).unwrap();
        assert!(engine.update_file(&root, "src/main/helper.ts"));
        let fresh = CodeIndexEngine::scan(&root).unwrap();
        assert!(!fresh.files.contains_key("src/main/helper.ts"));

        std::fs::remove_dir_all(&root).ok();
    }

    /// 性能基准：10k 文件（8000 java + 2000 md/其它）全量索引耗时。
    /// 显式运行：cargo test --release perf_index_10k -- --ignored --nocapture
    #[test]
    #[ignore]
    fn perf_index_10k() {
        let root = std::env::temp_dir().join(format!("easyide-perf-{}", uuid::Uuid::new_v4()));
        let t_setup = std::time::Instant::now();
        let mut contents: Vec<String> = Vec::new();
        for i in 0..8000 {
            let dir = root.join("src").join(format!("pkg{}", i % 50));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("Class{}.java", i));
            std::fs::write(
                &path,
                format!(
                    "package pkg{};
public class Class{} {{
    private int value = {};
    public int getValue() {{ return value; }}
    public void setValue(int v) {{ this.value = v; }}
}}
",
                    i % 50, i, i
                ),
            )
            .unwrap();
            contents.push(path.to_string_lossy().to_string());
        }
        for i in 0..2000 {
            let dir = root.join("docs").join(format!("d{}", i % 20));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("note{}.md", i)), format!("# 笔记 {}

内容示例 {}
", i, i)).unwrap();
        }
        println!("[perf] 造数 10000 文件耗时: {:?}", t_setup.elapsed());

        let t0 = std::time::Instant::now();
        let mut engine = CodeIndexEngine::default();
        engine.refresh_against_disk(&root);
        let scan = t0.elapsed();
        println!("[perf] 全量索引耗时: {:?}（预算 <3s）", scan);
        let sym_total: usize = engine.symbols.values().map(|f| f.symbols.len()).sum();
        println!("[perf] 文件清单: {}，符号文件: {}，符号总数: {}", engine.files.len(), engine.symbols.len(), sym_total);
        assert!(engine.files.len() >= 10_000, "文件数不足");
        assert!(sym_total >= 8000 * 3, "符号数不足（每类应含 class+2 方法）");

        let t1 = std::time::Instant::now();
        engine.save_cache(&root.join("cache.json"));
        println!("[perf] 缓存写入耗时: {:?}", t1.elapsed());

        let t2 = std::time::Instant::now();
        let loaded = CodeIndexEngine::load_cache(&root.join("cache.json")).unwrap();
        println!("[perf] 缓存加载耗时: {:?}（文件 {}）", t2.elapsed(), loaded.files.len());

        let t3 = std::time::Instant::now();
        let hits = engine.search_symbols("getvalue", None, 20);
        println!("[perf] 符号搜索耗时: {:?}（命中 {}）", t3.elapsed(), hits.len());

        let cands = engine.search_candidates();
        let t4 = std::time::Instant::now();
        let thits = parallel_text_search(&root, &cands, "内容示例 1999", false, 100);
        println!("[perf] 全文搜索耗时: {:?}（命中 {}，候选 {} 文件，预算 <300ms）", t4.elapsed(), thits.len(), cands.len());

        std::fs::remove_dir_all(&root).ok();
    }
}
