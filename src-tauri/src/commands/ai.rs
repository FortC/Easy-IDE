//! AI 命令：OpenAI 兼容接口（含各类中转站）与 Anthropic 官方接口。
//! 仅在用户显式配置 API Key 后可用；请求由 Rust 发出，Key 不经过前端页面。

use crate::config;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::AppHandle;

/// 复用连接池的共享长超时 HTTP 客户端（AI 对话与 SSE 流式共用，避免每次请求重建 TLS/DNS/连接池）
pub(crate) fn http_client_long() -> Result<&'static reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(300))
                .connect_timeout(Duration::from_secs(15))
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(4)
                .build()
                .map_err(|e| format!("HTTP 客户端创建失败：{}", e))
        })
        .as_ref()
        .map_err(|e| e.clone())
}

/// 复用连接池的短超时 HTTP 客户端（行内代码预测与模型列表探测，降低首包握手延迟）
pub(crate) fn http_client_fast() -> Result<&'static reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(14))
                .connect_timeout(Duration::from_secs(8))
                .pool_idle_timeout(Duration::from_secs(60))
                .pool_max_idle_per_host(4)
                .build()
                .map_err(|e| format!("HTTP 客户端创建失败：{}", e))
        })
        .as_ref()
        .map_err(|e| e.clone())
}

/// 统一对话入口：system + user → 返回模型文本回复
#[tauri::command]
pub async fn ai_chat(
    app: AppHandle,
    prompt: String,
    system: Option<String>,
) -> Result<String, String> {
    let settings = config::load_settings(&app);
    if !settings.local_llm_enabled && settings.ai_api_key.trim().is_empty() {
        return Err("未配置 AI API Key，请到 设置 → AI 中填写（或启用本地模型）".into());
    }
    let prompt = truncate(prompt, 60_000);
    tauri::async_runtime::spawn_blocking(move || chat_blocking(&settings, &prompt, system.as_deref()))
        .await
        .map_err(|e| format!("AI 线程异常：{}", e))?
}

fn truncate(s: String, max: usize) -> String {
    if s.chars().count() <= max {
        return s;
    }
    let t: String = s.chars().take(max).collect();
    format!("{}\n…（内容过长已截断）", t)
}

pub(crate) fn chat_blocking(
    settings: &config::AppSettings,
    prompt: &str,
    system: Option<&str>,
) -> Result<String, String> {
    let client = http_client_long()?;

    let (base, model, api_key, anthropic) = if settings.local_llm_enabled {
        let lb = if settings.local_llm_base.trim().is_empty() {
            "http://localhost:11434/v1".to_string()
        } else {
            settings.local_llm_base.trim().trim_end_matches('/').to_string()
        };
        let lm = if settings.local_llm_model.trim().is_empty() {
            "qwen2.5-coder:7b".to_string()
        } else {
            settings.local_llm_model.trim().to_string()
        };
        (lb, lm, "local".to_string(), false)
    } else {
        (
            settings.ai_base_url.trim().trim_end_matches('/').to_string(),
            settings.ai_model.clone(),
            settings.ai_api_key.clone(),
            settings.ai_provider == "anthropic",
        )
    };

    if anthropic {
        // Anthropic Messages API（兼容 /v1、/v4 等版本后缀，不重复拼接）
        let url = api_endpoint(&base, "messages");
        let mut body = json!({
            "model": model,
            "max_tokens": 4096,
            "messages": [{ "role": "user", "content": prompt }],
        });
        if let Some(sys) = system {
            body["system"] = json!(sys);
        }
        let resp = client
            .post(&url)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .map_err(|e| format!("请求失败：{}", e))?;
        to_text(resp, |v| {
            v.get("content")?
                .as_array()?
                .iter()
                .filter_map(|p| {
                    if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                        p.get("text").and_then(|t| t.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("")
                .into()
        })
    } else {
        // OpenAI 兼容 chat/completions（兼容 /v1、智谱 /v4 等版本路径与本地 Ollama/llama.cpp）
        let url = api_endpoint(&base, "chat/completions");
        let mut messages = vec![];
        if let Some(sys) = system {
            messages.push(json!({ "role": "system", "content": sys }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));
        let body = json!({ "model": model, "messages": messages, "stream": false });
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&body)
            .send()
            .map_err(|e| format!("请求失败：{}", e))?;
        to_text(resp, |v| {
            let msg = v.get("choices")?.get(0)?.get("message")?;
            let text = msg.get("content").and_then(|c| c.as_str()).unwrap_or("");
            if !text.is_empty() {
                Some(text.to_string())
            } else {
                msg.get("reasoning_content")
                    .or_else(|| msg.get("reasoning"))
                    .and_then(|c| c.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            }
        })
    }
}

/// 拼接 OpenAI / Anthropic 接口完整端点：
/// - 若 base 已以目标后缀结尾（如 `/chat/completions`），直接返回
/// - 若 base 末段已带版本号（如 `/v1`、智谱 `/v4`、`/v1beta`），直接追加 `/{suffix}`，不再错拼 `/v1`
/// - 否则自动补全 `/v1/{suffix}`
pub(crate) fn api_endpoint(base_url: &str, suffix: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let suf = suffix.trim_start_matches('/');
    if base.is_empty() {
        return format!("/v1/{}", suf);
    }
    if base
        .to_ascii_lowercase()
        .ends_with(&format!("/{}", suf.to_ascii_lowercase()))
    {
        return base.to_string();
    }
    let last = base.rsplit('/').next().unwrap_or("");
    let is_ver = last
        .strip_prefix('v')
        .or_else(|| last.strip_prefix('V'))
        .is_some_and(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()));
    if is_ver {
        format!("{}/{}", base, suf)
    } else {
        format!("{}/v1/{}", base, suf)
    }
}

/// 解析响应：先看 HTTP 错误体，再按各家结构取文本（按字符边界预览，杜绝中文 UTF-8 字节切片 panic）
fn to_text(
    resp: reqwest::blocking::Response,
    pick: impl Fn(&Value) -> Option<String>,
) -> Result<String, String> {
    let status = resp.status();
    let text = resp
        .text()
        .map_err(|e| format!("读取响应失败：{}", e))?;
    let preview: String = text.chars().take(300).collect();
    let v: Value = serde_json::from_str(&text)
        .map_err(|_| anyhow!("响应不是 JSON：{}", preview))
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        let msg = v
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .or_else(|| v.get("message").and_then(|m| m.as_str()))
            .unwrap_or("未知错误");
        return Err(format!("AI 服务返回 {}：{}", status.as_u16(), msg));
    }
    pick(&v).ok_or_else(|| format!("无法解析 AI 响应：{}", preview))
}

// ---------------- AI 行内代码预测（Ghost Text） ----------------

/// 人工改代码时的行内代码预测：基于光标前后文（FIM）生成简短续写片段。
/// 未配置 AI 时返回空串（不报错，静默跳过）；短超时（12s）避免拖慢响应。
#[tauri::command]
pub async fn ai_code_predict(
    app: AppHandle,
    file_path: String,
    prefix: String,
    suffix: String,
    language: Option<String>,
) -> Result<String, String> {
    let settings = config::load_settings(&app);
    if !settings.ai_code_predict {
        return Ok(String::new());
    }
    if !settings.local_llm_enabled && settings.ai_api_key.trim().is_empty() {
        return Ok(String::new());
    }
    tauri::async_runtime::spawn_blocking(move || {
        predict_blocking(&settings, &file_path, &prefix, &suffix, language.as_deref().unwrap_or(""))
    })
    .await
    .map_err(|e| format!("代码预测线程异常：{}", e))?
}

fn predict_blocking(
    settings: &config::AppSettings,
    file_path: &str,
    prefix: &str,
    suffix: &str,
    language: &str,
) -> Result<String, String> {
    let client = http_client_fast()?;

    let (base, model, api_key, anthropic) = if settings.local_llm_enabled {
        let lb = if settings.local_llm_base.trim().is_empty() {
            "http://localhost:11434/v1".to_string()
        } else {
            settings.local_llm_base.trim().trim_end_matches('/').to_string()
        };
        let lm = if settings.local_llm_model.trim().is_empty() {
            "qwen2.5-coder:7b".to_string()
        } else {
            settings.local_llm_model.trim().to_string()
        };
        (lb, lm, "local".to_string(), false)
    } else {
        (
            settings.ai_base_url.trim().trim_end_matches('/').to_string(),
            settings.ai_model.clone(),
            settings.ai_api_key.clone(),
            settings.ai_provider == "anthropic",
        )
    };

    // 截断前后文，控制低 token 延迟（保留前缀尾部 3000 字符 + 后缀头部 1000 字符）
    let pref_chars: Vec<char> = prefix.chars().collect();
    let pref_slice: String = if pref_chars.len() > 3000 {
        pref_chars[pref_chars.len() - 3000..].iter().collect()
    } else {
        prefix.to_string()
    };
    let suff_slice: String = suffix.chars().take(1000).collect();

    let system = "You are an inline code completion engine (Fill-In-the-Middle). \
Output ONLY the exact raw code to insert at <CURSOR>. \
No markdown code fences, no explanations, no repeating text already before <CURSOR>. \
Keep it concise (1 to 5 lines). If no confident completion applies, output nothing.";
    let lang_hint = if language.is_empty() { "code" } else { language };
    let user_prompt = format!(
        "File: {} ({})\n<PREFIX>{}</PREFIX><SUFFIX>{}</SUFFIX>\nInsert code at <CURSOR>:",
        file_path, lang_hint, pref_slice, suff_slice
    );

    let raw = if anthropic {
        let url = api_endpoint(&base, "messages");
        let body = json!({
            "model": model,
            "max_tokens": 160,
            "temperature": 0.1,
            "system": system,
            "messages": [{ "role": "user", "content": user_prompt }],
        });
        let resp = client
            .post(&url)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .map_err(|e| format!("预测请求失败：{}", e))?;
        to_text(resp, |v| {
            v.get("content")?
                .as_array()?
                .iter()
                .filter_map(|p| {
                    if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                        p.get("text").and_then(|t| t.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("")
                .into()
        })?
    } else {
        let url = api_endpoint(&base, "chat/completions");
        let body = json!({
            "model": model,
            "max_tokens": 160,
            "temperature": 0.1,
            "stream": false,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user_prompt }
            ],
        });
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&body)
            .send()
            .map_err(|e| format!("预测请求失败：{}", e))?;
        to_text(resp, |v| {
            v.get("choices")?
                .get(0)?
                .get("message")?
                .get("content")?
                .as_str()?
                .to_string()
                .into()
        })?
    };

    Ok(clean_prediction(&raw, &pref_slice))
}

/// 清理模型可能顺带吐出的 markdown 围栏、当前行重复前缀，并限制行数避免遮挡视线
pub(crate) fn clean_prediction(raw: &str, prefix: &str) -> String {
    let mut s = raw.replace("\r\n", "\n");
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // 剥离模型误加的 ```lang ... ``` 围栏
    if trimmed.starts_with("```") {
        let mut lines = trimmed.lines();
        lines.next(); // 跳过 ```lang
        let mut collected: Vec<&str> = lines.collect();
        if collected.last().is_some_and(|l| l.trim().starts_with("```")) {
            collected.pop();
        }
        s = collected.join("\n");
    }
    // 去掉开头多余的 <CURSOR> 占位符
    if let Some(rest) = s.strip_prefix("<CURSOR>") {
        s = rest.to_string();
    }
    // 若模型把当前光标所在行已经写好的前缀重复了一遍，自动剥除重叠部分
    let cur_line = prefix.rsplit('\n').next().unwrap_or("");
    if !cur_line.trim().is_empty() {
        if let Some(rest) = s.strip_prefix(cur_line) {
            s = rest.to_string();
        }
    }
    // 最多保留 6 行 & 400 字符，避免长段幽灵文字影响阅读
    let lines: Vec<&str> = s.lines().take(6).collect();
    let mut out = lines.join("\n");
    if out.chars().count() > 400 {
        out = out.chars().take(400).collect();
    }
    if out.trim().is_empty() {
        String::new()
    } else {
        out
    }
}

// ---------------- OA 接口快配辅助：模型列表拉取 + 环境变量读取 + 本机 AI CLI 探测 ----------------

/// 拉取 OpenAI / Anthropic 端点可用模型列表（在后台线程发请求，不阻塞 UI）
#[tauri::command]
pub async fn ai_list_models(
    provider: String,
    base_url: String,
    api_key: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || list_models_blocking(&provider, &base_url, &api_key))
        .await
        .map_err(|e| format!("拉取模型线程异常：{}", e))?
}

fn list_models_blocking(provider: &str, base_url: &str, api_key: &str) -> Result<Vec<String>, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("请先填写接口地址（Base URL）".into());
    }
    if api_key.trim().is_empty() {
        return Err("请先填写 API Key 再拉取模型列表".into());
    }
    let client = http_client_fast()?;

    let is_anthropic = provider.eq_ignore_ascii_case("anthropic");
    let url = api_endpoint(base, "models");
    let mut req = client.get(&url);
    if is_anthropic {
        req = req
            .header("x-api-key", api_key.trim())
            .header("anthropic-version", "2023-06-01");
    } else {
        req = req.header("Authorization", format!("Bearer {}", api_key.trim()));
    }
    let resp = req.send().map_err(|e| format!("请求失败：{}", e))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| format!("读取响应失败：{}", e))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|_| format!("端点返回非 JSON：{}", text.chars().take(200).collect::<String>()))?;
    if !status.is_success() {
        let msg = v
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .or_else(|| v.get("message").and_then(|m| m.as_str()))
            .unwrap_or("未知错误");
        return Err(format!("接口返回 {}：{}", status.as_u16(), msg));
    }
    let mut models: Vec<String> = v
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(|s| s.as_str()).map(str::to_string))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    if models.len() > 150 {
        models.truncate(150);
    }
    Ok(models)
}

#[derive(serde::Serialize, Clone, Debug, Default)]
pub struct AiEnvHints {
    pub openai_key: String,
    pub openai_base: String,
    pub anthropic_key: String,
    pub anthropic_base: String,
    pub deepseek_key: String,
}

/// 读取本机常用 AI 环境变量（仅本地表单自动填充，不外传）
#[tauri::command]
pub fn ai_env_hints() -> AiEnvHints {
    let get = |k: &str| std::env::var(k).unwrap_or_default().trim().to_string();
    let anthropic_key = {
        let k = get("ANTHROPIC_API_KEY");
        if !k.is_empty() {
            k
        } else {
            get("ANTHROPIC_AUTH_TOKEN")
        }
    };
    AiEnvHints {
        openai_key: get("OPENAI_API_KEY"),
        openai_base: get("OPENAI_BASE_URL"),
        anthropic_key,
        anthropic_base: get("ANTHROPIC_BASE_URL"),
        deepseek_key: get("DEEPSEEK_API_KEY"),
    }
}

// ---------------- CC Switch / 本机 AI 配置探测与一键导入 ----------------

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ImportedAiProfile {
    pub id: String,
    pub name: String,
    /// "openai" | "anthropic"
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// 来源标签：如 "CC Switch · claude" / "CC Switch · pi" / "Claude Code" / "Pi Agent" / "Codex"
    pub source: String,
    /// 是否为来源工具当前激活配置
    pub is_current: bool,
    /// 候选模型列表（如有）
    pub models: Vec<String>,
}

/// 剥离 Claude Code 专用的上下文窗口后缀（如 `glm-5.3[1M]` → `glm-5.3`）
fn strip_model_ctx_suffix(raw: &str) -> String {
    let t = raw.trim();
    if let Some(idx) = t.rfind('[') {
        if t.ends_with(']') && idx > 0 {
            let inner = &t[idx + 1..t.len() - 1];
            let valid_ctx = !inner.is_empty()
                && inner
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, 'k' | 'K' | 'm' | 'M'));
            if valid_ctx {
                return t[..idx].trim().to_string();
            }
        }
    }
    t.to_string()
}

fn non_empty_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = v.get(*k).and_then(|x| x.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// 从简单的 TOML 文本里提取 `key = "val"` 或 `key = 'val'`（不依赖重型 toml crate）
fn extract_toml_string(toml: &str, key: &str) -> Option<String> {
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        let Some((lhs, rhs)) = trimmed.split_once('=') else {
            continue;
        };
        if lhs.trim() != key {
            continue;
        }
        let val = rhs.split('#').next().unwrap_or("").trim();
        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            let inner = val[1..val.len() - 1].trim();
            if !inner.is_empty() {
                return Some(inner.to_string());
            }
        }
    }
    None
}

/// 解析 CC Switch `providers` 表中的单条记录（兼容 claude / codex / pi / hermes / opencode / gemini）
pub(crate) fn parse_cc_switch_provider_row(
    id: &str,
    app_type: &str,
    name: &str,
    settings_json: &str,
    meta_json: &str,
    is_current: bool,
) -> Option<ImportedAiProfile> {
    let cfg: Value = serde_json::from_str(settings_json).ok()?;
    let meta: Value = serde_json::from_str(meta_json).unwrap_or(Value::Null);
    let app_low = app_type.trim().to_ascii_lowercase();
    let display_name = if name.trim().is_empty() {
        id.trim().to_string()
    } else {
        name.trim().to_string()
    };

    let mut provider = String::new();
    let mut base_url = String::new();
    let mut api_key = String::new();
    let mut model = String::new();
    let mut models: Vec<String> = Vec::new();

    // 1) Claude / env 风格（settings_config.env）
    if let Some(env) = cfg.get("env").and_then(|e| e.as_object()) {
        let env_val = Value::Object(env.clone());
        let anth_key = non_empty_str(&env_val, &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]);
        let oai_key = non_empty_str(&env_val, &["OPENAI_API_KEY"]);
        if let Some(k) = anth_key {
            api_key = k.to_string();
            let api_fmt = meta
                .get("apiFormat")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            provider = if api_fmt.contains("openai") {
                "openai".into()
            } else {
                "anthropic".into()
            };
            base_url = non_empty_str(&env_val, &["ANTHROPIC_BASE_URL"])
                .unwrap_or("https://api.anthropic.com")
                .to_string();
            let raw_model = non_empty_str(
                &env_val,
                &[
                    "ANTHROPIC_MODEL",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                ],
            )
            .unwrap_or("claude-sonnet-4-20250514");
            model = strip_model_ctx_suffix(raw_model);
            for mk in [
                "ANTHROPIC_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
                "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            ] {
                if let Some(m) = env.get(mk).and_then(|x| x.as_str()) {
                    let clean = strip_model_ctx_suffix(m);
                    if !clean.is_empty() && !models.contains(&clean) {
                        models.push(clean);
                    }
                }
            }
        } else if let Some(k) = oai_key {
            api_key = k.to_string();
            provider = "openai".into();
            base_url = non_empty_str(&env_val, &["OPENAI_BASE_URL"])
                .unwrap_or("https://api.openai.com/v1")
                .to_string();
            model = non_empty_str(&env_val, &["OPENAI_MODEL"])
                .unwrap_or("gpt-4o")
                .to_string();
        }
    }

    // 2) Pi / Hermes / OpenCode 风格（顶层 apiKey / api_key / baseUrl / base_url / models）
    if api_key.is_empty() {
        if let Some(k) = non_empty_str(&cfg, &["apiKey", "api_key", "token"]) {
            api_key = k.to_string();
            let api_hint = non_empty_str(&cfg, &["api", "api_mode", "protocol", "provider"])
                .unwrap_or("")
                .to_ascii_lowercase();
            let b = non_empty_str(&cfg, &["baseUrl", "base_url", "endpoint"]).unwrap_or("");
            let is_anth = api_hint.contains("anthropic")
                || (api_hint.is_empty() && b.to_ascii_lowercase().contains("anthropic"));
            provider = if is_anth {
                "anthropic".into()
            } else {
                "openai".into()
            };
            base_url = if !b.is_empty() {
                b.to_string()
            } else if is_anth {
                "https://api.anthropic.com".into()
            } else {
                "https://api.openai.com/v1".into()
            };
            if let Some(arr) = cfg.get("models").and_then(|x| x.as_array()) {
                for item in arr {
                    let mid = item
                        .as_str()
                        .or_else(|| item.get("id").and_then(|x| x.as_str()))
                        .or_else(|| item.get("name").and_then(|x| x.as_str()));
                    if let Some(m) = mid {
                        let clean = strip_model_ctx_suffix(m);
                        if !clean.is_empty() && !models.contains(&clean) {
                            models.push(clean);
                        }
                    }
                }
            }
            let def_m = non_empty_str(&cfg, &["default_model", "defaultModel", "model"])
                .map(strip_model_ctx_suffix)
                .filter(|s| !s.is_empty());
            model = def_m
                .or_else(|| models.first().cloned())
                .unwrap_or_else(|| {
                    if is_anth {
                        "claude-sonnet-4-20250514".into()
                    } else {
                        "gpt-4o".into()
                    }
                });
        }
    }

    // 3) Codex 风格（settings_config.auth + settings_config.config TOML）
    if api_key.is_empty() && app_low == "codex" {
        let auth_obj = match cfg.get("auth") {
            Some(Value::Object(m)) => Some(Value::Object(m.clone())),
            Some(Value::String(s)) if s.trim().starts_with('{') => {
                serde_json::from_str::<Value>(s).ok()
            }
            _ => None,
        };
        if let Some(a) = auth_obj {
            if let Some(k) = non_empty_str(&a, &["OPENAI_API_KEY", "api_key", "apiKey"]) {
                api_key = k.to_string();
                provider = "openai".into();
                let toml_str = cfg.get("config").and_then(|x| x.as_str()).unwrap_or("");
                base_url = extract_toml_string(toml_str, "base_url")
                    .unwrap_or_else(|| "https://api.openai.com/v1".into());
                model = extract_toml_string(toml_str, "model").unwrap_or_else(|| "gpt-4o".into());
            }
        }
    }

    if api_key.trim().is_empty() {
        return None;
    }
    if model.is_empty() {
        model = if provider == "anthropic" {
            "claude-sonnet-4-20250514".into()
        } else {
            "gpt-4o".into()
        };
    }

    Some(ImportedAiProfile {
        id: format!("ccs-{}-{}", app_low, id.trim()),
        name: display_name,
        provider,
        base_url: base_url.trim_end_matches('/').to_string(),
        api_key,
        model,
        source: format!("CC Switch · {}", app_type.trim()),
        is_current,
        models,
    })
}

/// 通过 Windows 系统内置 `winsqlite3.dll` 只读执行单条 SQL 查询（零外部 crate / 零二进制膨胀 / 原生 WAL 兼容）。
#[cfg(windows)]
fn query_sqlite_provider_rows(
    db_path: &str,
    sql: &str,
) -> Option<Vec<(String, String, String, String, String, bool)>> {
    use std::ffi::{c_char, c_int, c_uchar, c_void, CString};

    type FnOpenV2 = unsafe extern "C" fn(
        *const c_char,
        *mut *mut c_void,
        c_int,
        *const c_char,
    ) -> c_int;
    type FnPrepareV2 = unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        c_int,
        *mut *mut c_void,
        *mut *const c_char,
    ) -> c_int;
    type FnStep = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnColText = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_uchar;
    type FnColBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
    type FnColInt64 = unsafe extern "C" fn(*mut c_void, c_int) -> i64;
    type FnFinalize = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnClose = unsafe extern "C" fn(*mut c_void) -> c_int;

    extern "system" {
        fn LoadLibraryA(name: *const c_char) -> isize;
        fn GetProcAddress(module: isize, proc_name: *const c_char) -> *const c_void;
    }

    struct Api {
        open_v2: FnOpenV2,
        prepare_v2: FnPrepareV2,
        step: FnStep,
        col_text: FnColText,
        col_bytes: FnColBytes,
        col_int64: FnColInt64,
        finalize: FnFinalize,
        close: FnClose,
    }

    static SQLITE_API: OnceLock<Option<Api>> = OnceLock::new();
    let api = SQLITE_API
        .get_or_init(|| unsafe {
            let lib_name = CString::new("winsqlite3.dll").ok()?;
            let h = LoadLibraryA(lib_name.as_ptr());
            if h == 0 {
                return None;
            }
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let cname = CString::new($name).ok()?;
                    let p = GetProcAddress(h, cname.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*const c_void, $ty>(p)
                }};
            }
            Some(Api {
                open_v2: sym!("sqlite3_open_v2", FnOpenV2),
                prepare_v2: sym!("sqlite3_prepare_v2", FnPrepareV2),
                step: sym!("sqlite3_step", FnStep),
                col_text: sym!("sqlite3_column_text", FnColText),
                col_bytes: sym!("sqlite3_column_bytes", FnColBytes),
                col_int64: sym!("sqlite3_column_int64", FnColInt64),
                finalize: sym!("sqlite3_finalize", FnFinalize),
                close: sym!("sqlite3_close", FnClose),
            })
        })
        .as_ref()?;

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
    const SQLITE_OPEN_NOMUTEX: c_int = 0x0000_8000;

    let c_path = CString::new(db_path).ok()?;
    let c_sql = CString::new(sql).ok()?;
    let mut db: *mut c_void = std::ptr::null_mut();
    let rc = unsafe {
        (api.open_v2)(
            c_path.as_ptr(),
            &mut db,
            SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX,
            std::ptr::null(),
        )
    };
    if rc != SQLITE_OK || db.is_null() {
        if !db.is_null() {
            unsafe { (api.close)(db) };
        }
        return None;
    }

    struct DbGuard {
        db: *mut c_void,
        close: FnClose,
    }
    impl Drop for DbGuard {
        fn drop(&mut self) {
            unsafe { (self.close)(self.db) };
        }
    }
    let _db_guard = DbGuard { db, close: api.close };

    let mut stmt: *mut c_void = std::ptr::null_mut();
    let rc = unsafe {
        (api.prepare_v2)(db, c_sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
    };
    if rc != SQLITE_OK || stmt.is_null() {
        return None;
    }

    struct StmtGuard {
        stmt: *mut c_void,
        finalize: FnFinalize,
    }
    impl Drop for StmtGuard {
        fn drop(&mut self) {
            unsafe { (self.finalize)(self.stmt) };
        }
    }
    let _stmt_guard = StmtGuard {
        stmt,
        finalize: api.finalize,
    };

    let read_str = |col: c_int| -> String {
        unsafe {
            let ptr = (api.col_text)(stmt, col);
            if ptr.is_null() {
                return String::new();
            }
            let len = (api.col_bytes)(stmt, col).max(0) as usize;
            let bytes = std::slice::from_raw_parts(ptr, len);
            String::from_utf8_lossy(bytes).into_owned()
        }
    };

    let mut rows = Vec::new();
    while unsafe { (api.step)(stmt) } == SQLITE_ROW {
        let id = read_str(0);
        let app_type = read_str(1);
        let name = read_str(2);
        let settings_config = read_str(3);
        let meta = read_str(4);
        let is_current = unsafe { (api.col_int64)(stmt, 5) } != 0;
        rows.push((id, app_type, name, settings_config, meta, is_current));
    }
    Some(rows)
}

#[cfg(not(windows))]
fn query_sqlite_provider_rows(
    _db_path: &str,
    _sql: &str,
) -> Option<Vec<(String, String, String, String, String, bool)>> {
    None
}

fn read_cc_switch_db(db_path: &std::path::Path) -> Vec<ImportedAiProfile> {
    if !db_path.is_file() {
        return Vec::new();
    }
    let sql = "SELECT id, app_type, name, settings_config, COALESCE(meta, '{}'), COALESCE(is_current, 0) \
               FROM providers ORDER BY is_current DESC, COALESCE(sort_index, 999999) ASC, created_at ASC";
    let Some(rows) = query_sqlite_provider_rows(&db_path.to_string_lossy(), sql) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, app_type, name, settings_config, meta, is_current) in rows {
        if let Some(prof) =
            parse_cc_switch_provider_row(&id, &app_type, &name, &settings_config, &meta, is_current)
        {
            out.push(prof);
        }
    }
    out
}

/// 兼容旧版 CC Switch `config.json` 与 Pi Agent `models.json` / Claude `settings.json`
pub(crate) fn parse_local_json_config(
    raw: &str,
    source_hint: &str,
) -> Vec<ImportedAiProfile> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    // A) Pi Agent models.json / 通用 { "providers": { "<id>": { api, baseUrl, apiKey, models } } }
    if let Some(map) = v.get("providers").and_then(|x| x.as_object()) {
        for (pid, pval) in map {
            let pname = pval
                .get("name")
                .and_then(|x| x.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(pid);
            let s_json = pval.to_string();
            if let Some(mut prof) =
                parse_cc_switch_provider_row(pid, "pi", pname, &s_json, "{}", false)
            {
                prof.id = format!("local-{}-{}", source_hint.to_ascii_lowercase().replace(' ', "-"), pid);
                prof.source = source_hint.to_string();
                out.push(prof);
            }
        }
    }

    // B) 旧版 CC Switch config.json：{ claude: { providers: {...}, current: "..." }, codex: {...} }
    for app_key in ["claude", "codex", "gemini", "opencode", "pi"] {
        if let Some(section) = v.get(app_key) {
            let cur_id = section
                .get("current")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if let Some(pmap) = section.get("providers").and_then(|x| x.as_object()) {
                for (pid, pval) in pmap {
                    let pname = pval
                        .get("name")
                        .and_then(|x| x.as_str())
                        .unwrap_or(pid);
                    let cfg_str = pval
                        .get("settingsConfig")
                        .or_else(|| pval.get("settings_config"))
                        .map(|x| x.to_string())
                        .unwrap_or_else(|| pval.to_string());
                    let meta_str = pval
                        .get("meta")
                        .map(|x| x.to_string())
                        .unwrap_or_else(|| "{}".into());
                    if let Some(prof) = parse_cc_switch_provider_row(
                        pid,
                        app_key,
                        pname,
                        &cfg_str,
                        &meta_str,
                        pid == cur_id,
                    ) {
                        out.push(prof);
                    }
                }
            }
        }
    }

    // C) Claude Code `~/.claude/settings.json`：{ "env": { "ANTHROPIC_BASE_URL": ..., "ANTHROPIC_AUTH_TOKEN": ... } }
    if out.is_empty() && v.get("env").and_then(|x| x.as_object()).is_some() {
        if let Some(mut prof) =
            parse_cc_switch_provider_row("live", "claude", "Claude Code 当前配置", raw, "{}", true)
        {
            prof.id = "local-claude-settings".into();
            prof.source = source_hint.to_string();
            out.push(prof);
        }
    }

    out
}

fn scan_local_ai_configs(custom_path: Option<&str>) -> Vec<ImportedAiProfile> {
    let mut out: Vec<ImportedAiProfile> = Vec::new();

    // 若用户显式指定了某个 .db 或 .json 配置文件，优先只解析该文件
    if let Some(raw_p) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = std::path::PathBuf::from(raw_p);
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "db" || ext == "sqlite" || ext == "sqlite3" {
            return read_cc_switch_db(&p);
        }
        if let Ok(text) = std::fs::read_to_string(&p) {
            return parse_local_json_config(&text, "本地文件");
        }
        return Vec::new();
    }

    let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
    else {
        return out;
    };

    // 1) CC Switch（SQLite 主库 + 旧版 config.json + Windows APPDATA 兜底）
    let mut ccs_dbs = vec![home.join(".cc-switch").join("cc-switch.db")];
    if let Ok(appdata) = std::env::var("APPDATA") {
        ccs_dbs.push(
            std::path::PathBuf::from(&appdata)
                .join("cc-switch")
                .join("cc-switch.db"),
        );
        ccs_dbs.push(
            std::path::PathBuf::from(&appdata)
                .join("com.ccswitch.desktop")
                .join("cc-switch.db"),
        );
    }
    for db in ccs_dbs {
        if db.is_file() {
            out.extend(read_cc_switch_db(&db));
            break;
        }
    }
    let ccs_json = home.join(".cc-switch").join("config.json");
    if out.is_empty() && ccs_json.is_file() {
        if let Ok(text) = std::fs::read_to_string(&ccs_json) {
            out.extend(parse_local_json_config(&text, "CC Switch"));
        }
    }

    // 2) Claude Code 实时配置（~/.claude/settings.json）
    let claude_settings = home.join(".claude").join("settings.json");
    if claude_settings.is_file() {
        if let Ok(text) = std::fs::read_to_string(&claude_settings) {
            out.extend(parse_local_json_config(&text, "Claude Code"));
        }
    }

    // 3) Pi Agent 配置（~/.pi/agent/models.json）
    let pi_models = home.join(".pi").join("agent").join("models.json");
    if pi_models.is_file() {
        if let Ok(text) = std::fs::read_to_string(&pi_models) {
            out.extend(parse_local_json_config(&text, "Pi Agent"));
        }
    }

    // 4) Codex CLI 配置（~/.codex/auth.json + config.toml）
    let codex_auth = home.join(".codex").join("auth.json");
    if codex_auth.is_file() {
        if let Ok(auth_text) = std::fs::read_to_string(&codex_auth) {
            if let Ok(v) = serde_json::from_str::<Value>(&auth_text) {
                if let Some(k) = non_empty_str(&v, &["OPENAI_API_KEY", "api_key"]) {
                    let toml_text = std::fs::read_to_string(home.join(".codex").join("config.toml"))
                        .unwrap_or_default();
                    let base = extract_toml_string(&toml_text, "base_url")
                        .unwrap_or_else(|| "https://api.openai.com/v1".into());
                    let model = extract_toml_string(&toml_text, "model")
                        .unwrap_or_else(|| "gpt-4o".into());
                    out.push(ImportedAiProfile {
                        id: "local-codex-auth".into(),
                        name: "Codex 当前配置".into(),
                        provider: "openai".into(),
                        base_url: base.trim_end_matches('/').to_string(),
                        api_key: k.to_string(),
                        model,
                        source: "Codex".into(),
                        is_current: true,
                        models: Vec::new(),
                    });
                }
            }
        }
    }

    // 去重：相同 协议 + Base URL + API Key + 模型 只保留第一条（CC Switch 优先）
    let mut seen = std::collections::HashSet::<String>::new();
    out.retain(|p| {
        let key = format!(
            "{}|{}|{}|{}",
            p.provider.to_ascii_lowercase(),
            p.base_url.trim_end_matches('/').to_ascii_lowercase(),
            p.api_key,
            p.model.to_ascii_lowercase()
        );
        seen.insert(key)
    });
    out
}

/// 扫描本机 CC Switch（cc-switch.db / config.json）、Claude Code、Pi Agent、Codex 等本地 AI 配置
#[tauri::command]
pub async fn ai_import_local_configs(
    custom_path: Option<String>,
) -> Result<Vec<ImportedAiProfile>, String> {
    tauri::async_runtime::spawn_blocking(move || scan_local_ai_configs(custom_path.as_deref()))
        .await
        .map_err(|e| format!("读取本地 AI 配置异常：{}", e))
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct AiCliStatus {
    pub acp: bool,
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: String,
    pub task_template: String,
    pub found: bool,
    pub path: String,
    pub install_hint: String,
    pub custom: bool,
}

/// 扫描本机已安装的 AI CLI（Claude Code / Codex / Gemini CLI / OpenCode / Aider + 自定义 CLI）
#[tauri::command]
pub async fn ai_cli_detect(app: AppHandle) -> Result<Vec<AiCliStatus>, String> {
    let bg_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let settings = config::load_settings(&bg_app);
        detect_ai_clis(&settings.ai_custom_clis, &settings.ai_cli_templates)
    })
    .await
    .map_err(|e| format!("CLI 探测线程异常：{}", e))
}

/// 在 PATH 与常见全局工具目录中快速查找 CLI 可执行文件（不 spawn 子进程，毫秒级完成）
fn find_cli_on_system(bin: &str) -> Option<String> {
    let bin = bin.trim();
    if bin.is_empty() {
        return None;
    }
    let p = std::path::Path::new(bin);
    if p.is_absolute() && p.is_file() {
        return Some(bin.to_string());
    }
    // 构建搜索目录：当前 PATH + 常见 npm / pip / cargo / local 全局目录
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(path_var) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(std::path::PathBuf::from(&appdata).join("npm"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let prof = std::path::PathBuf::from(&profile);
            dirs.push(prof.join(".local").join("bin"));
            dirs.push(prof.join(".cargo").join("bin"));
            dirs.push(prof.join(".bun").join("bin"));
        }
        let exts = ["cmd", "exe", "bat"];
        let has_ext = p.extension().is_some();
        for d in dirs {
            if has_ext {
                let cand = d.join(bin);
                if cand.is_file() {
                    return Some(cand.to_string_lossy().to_string());
                }
            } else {
                for ext in exts {
                    let cand = d.join(format!("{}.{}", bin, ext));
                    if cand.is_file() {
                        return Some(cand.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = std::path::PathBuf::from(&home);
            dirs.push(h.join(".local").join("bin"));
            dirs.push(h.join(".npm-global").join("bin"));
            dirs.push(h.join(".cargo").join("bin"));
        }
        for d in dirs {
            let cand = d.join(bin);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

pub(crate) fn detect_ai_clis(
    custom: &[config::AiCliItem],
    template_overrides: &std::collections::HashMap<String, String>,
) -> Vec<AiCliStatus> {
    // (id, 显示名, 命令, 安装提示, 默认非交互团队调度模板)
    let builtins: &[(&str, &str, &str, &str, &str)] = &[
        ("claude", "Claude Code", "claude", "npm i -g @anthropic-ai/claude-code", "claude -p --tools \"\""),
        ("codex", "Codex CLI", "codex", "npm i -g @openai/codex", "codex exec --sandbox read-only -"),
        ("gemini", "Gemini CLI", "gemini", "npm i -g @google/gemini-cli", "gemini --approval-mode plan -p \"\""),
        ("opencode", "OpenCode", "opencode", "npm i -g opencode-ai", "opencode run --agent plan"),
        ("aider", "Aider", "aider", "pip install aider-chat", "aider --chat-mode ask --message-file {prompt_file} --no-auto-commits"),
    ];
    let mut out: Vec<AiCliStatus> = Vec::with_capacity(builtins.len() + custom.len());
    for (id, name, cmd, hint, default_tpl) in builtins {
        let hit = find_cli_on_system(cmd);
        let tpl = template_overrides
            .get(*id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(*default_tpl)
            .to_string();
        out.push(AiCliStatus {
            id: (*id).into(),
            name: (*name).into(),
            command: (*cmd).into(),
            args: String::new(),
            task_template: tpl,
            found: hit.is_some(),
            path: hit.unwrap_or_default(),
            install_hint: (*hint).into(),
            acp: false,
            custom: false,
        });
    }
    // ACP 和普通非交互 CLI 入口分开探测，只有已安装的适配器出现在列表。
    for (id, name, bin, args) in [
        ("opencode-acp", "OpenCode", "opencode", "acp"),
        ("codex-acp", "Codex", "codex-acp", ""),
        ("claude-agent-acp", "Claude Agent", "claude-agent-acp", ""),
    ] {
        let Some(path) = find_cli_on_system(bin) else { continue };
        let template = template_overrides.get(id).filter(|s| !s.trim().is_empty())
            .cloned().unwrap_or_else(|| format!("{} {}", bin, args).trim().to_owned());
        out.push(AiCliStatus {
            id: id.into(), name: name.into(), command: bin.into(), args: args.into(),
            path, found: true, task_template: template, install_hint: String::new(),
            acp: true, custom: false,
        });
    }
    for item in custom {
        let cmd_str = item.command.trim();
        if cmd_str.is_empty() {
            continue;
        }
        let tokens = super::team::split_cmd_tokens(cmd_str);
        let bin = if std::path::Path::new(cmd_str).is_file() {
            cmd_str
        } else {
            tokens.first().map(String::as_str).unwrap_or(cmd_str)
        };
        let hit = find_cli_on_system(bin);
        let executable = if bin == cmd_str && bin.contains(' ') {
            format!("\"{}\"", bin)
        } else {
            cmd_str.to_string()
        };
        let tpl = if !item.task_template.trim().is_empty() {
            item.task_template.trim().to_string()
        } else if !item.args.trim().is_empty() {
            format!("{} {}", executable, item.args.trim())
        } else {
            executable
        };
        out.push(AiCliStatus {
            id: if item.id.is_empty() {
                format!("custom-{}", bin)
            } else {
                item.id.clone()
            },
            name: if item.name.trim().is_empty() {
                bin.to_string()
            } else {
                item.name.trim().to_string()
            },
            command: cmd_str.to_string(),
            args: item.args.trim().to_string(),
            task_template: tpl,
            found: hit.is_some(),
            path: hit.unwrap_or_default(),
            install_hint: String::new(),
            acp: item.acp,
            custom: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_ai_clis_includes_builtins_and_custom() {
        let custom = vec![config::AiCliItem {
            acp: false,
            id: "my-cli".into(),
            name: "My AI".into(),
            command: "nonexistent-ai-cli-xyz".into(),
            args: "--chat".into(),
            task_template: "nonexistent-ai-cli-xyz -p {prompt}".into(),
        }];
        let overrides = std::collections::HashMap::new();
        let list = detect_ai_clis(&custom, &overrides);
        assert!(list.iter().any(|c| c.id == "claude" && !c.custom && c.task_template == "claude -p --tools \"\""));
        assert!(list.iter().any(|c| c.id == "codex" && !c.custom && c.task_template == "codex exec --sandbox read-only -"));
        assert!(list.iter().any(|c| c.id == "gemini" && !c.custom));
        assert!(list.iter().any(|c| c.id == "aider" && c.task_template.contains("--chat-mode ask") && !c.task_template.contains("--yes")));
        let mine = list.iter().find(|c| c.id == "my-cli").unwrap();
        assert!(mine.custom);
        assert!(!mine.found);
        assert_eq!(mine.args, "--chat");
        assert_eq!(mine.task_template, "nonexistent-ai-cli-xyz -p {prompt}");
    }

    #[test]
    fn list_models_validates_inputs_before_network() {
        assert!(list_models_blocking("openai", "", "sk-1").is_err());
        assert!(list_models_blocking("anthropic", "https://api.anthropic.com", "").is_err());
    }

    #[test]
    fn clean_prediction_strips_fences_and_overlap() {
        let out = clean_prediction("```java\nreturn user.getName();\n```", "    ");
        assert_eq!(out, "return user.getName();");
        let out2 = clean_prediction("    System.out.println(x);", "    System.out.");
        assert_eq!(out2, "println(x);");
        let out3 = clean_prediction("a\nb\nc\nd\ne\nf\ng\nh", "");
        assert_eq!(out3.lines().count(), 6);
    }

    #[test]
    fn parses_cc_switch_claude_pi_hermes_and_codex_providers() {
        let claude = parse_cc_switch_provider_row(
            "1",
            "claude",
            "Zhipu GLM",
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://open.bigmodel.cn/api/anthropic","ANTHROPIC_AUTH_TOKEN":"tok-1","ANTHROPIC_MODEL":"glm-5.3[1M]"}}"#,
            r#"{"apiFormat":"anthropic"}"#,
            true,
        )
        .unwrap();
        assert_eq!(claude.provider, "anthropic");
        assert_eq!(claude.base_url, "https://open.bigmodel.cn/api/anthropic");
        assert_eq!(claude.api_key, "tok-1");
        assert_eq!(claude.model, "glm-5.3");
        assert!(claude.is_current);

        let pi = parse_cc_switch_provider_row(
            "zhipu",
            "pi",
            "智谱 GLM",
            r#"{"api":"openai-completions","baseUrl":"https://open.bigmodel.cn/api/paas/v4","apiKey":"tok-2","models":[{"id":"glm-5.3"},{"id":"glm-5.3-flash"}]}"#,
            "{}",
            false,
        )
        .unwrap();
        assert_eq!(pi.provider, "openai");
        assert_eq!(pi.model, "glm-5.3");
        assert_eq!(pi.models.len(), 2);

        let hermes = parse_cc_switch_provider_row(
            "h1",
            "hermes",
            "Hermes GLM",
            r#"{"base_url":"https://open.bigmodel.cn/api/anthropic","api_key":"tok-3","api_mode":"anthropic_messages","default_model":"glm-5.3-flash"}"#,
            "{}",
            false,
        )
        .unwrap();
        assert_eq!(hermes.provider, "anthropic");
        assert_eq!(hermes.model, "glm-5.3-flash");

        let codex = parse_cc_switch_provider_row(
            "c1",
            "codex",
            "Codex Custom",
            r#"{"auth":{"OPENAI_API_KEY":"sk-codex"},"config":"model = \"gpt-5\"\nbase_url = \"https://relay.example/v1\"\n"}"#,
            "{}",
            false,
        )
        .unwrap();
        assert_eq!(codex.provider, "openai");
        assert_eq!(codex.base_url, "https://relay.example/v1");
        assert_eq!(codex.model, "gpt-5");

        // 空 Key 的占位官方行应被忽略
        assert!(parse_cc_switch_provider_row(
            "empty",
            "claude",
            "Official",
            r#"{"env":{}}"#,
            "{}",
            false,
        )
        .is_none());
    }

    #[test]
    fn parses_pi_models_and_claude_settings_json() {
        let pi_json = r#"{"providers":{"hl":{"api":"anthropic-messages","baseUrl":"https://api.example.com","apiKey":"k1","models":[{"id":"claude-opus-5-5"}]}}}"#;
        let list = parse_local_json_config(pi_json, "Pi Agent");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].provider, "anthropic");
        assert_eq!(list[0].model, "claude-opus-5-5");

        let claude_json = r#"{"env":{"ANTHROPIC_BASE_URL":"https://relay.example.com","ANTHROPIC_AUTH_TOKEN":"k2"}}"#;
        let list2 = parse_local_json_config(claude_json, "Claude Code");
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].base_url, "https://relay.example.com");
        assert_eq!(list2[0].api_key, "k2");
    }

    #[cfg(windows)]
    #[test]
    fn winsqlite3_readonly_query_executes_cleanly() {
        let rows = query_sqlite_provider_rows(
            ":memory:",
            "SELECT 'p1', 'claude', '测试站', '{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"k\"}}', '{}', 1",
        )
        .expect("Windows 内置 winsqlite3.dll 应可用");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "p1");
        assert_eq!(rows[0].2, "测试站");
        assert!(rows[0].5);
    }

    #[test]
    fn api_endpoint_respects_versioned_paths() {
        assert_eq!(
            api_endpoint("https://api.openai.com/v1", "chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            api_endpoint("https://open.bigmodel.cn/api/paas/v4/", "chat/completions"),
            "https://open.bigmodel.cn/api/paas/v4/chat/completions"
        );
        assert_eq!(
            api_endpoint("https://open.bigmodel.cn/api/anthropic", "messages"),
            "https://open.bigmodel.cn/api/anthropic/v1/messages"
        );
        assert_eq!(
            api_endpoint("https://api.deepseek.com", "models"),
            "https://api.deepseek.com/v1/models"
        );
        assert_eq!(
            api_endpoint("https://relay.example.com/v1beta/chat/completions", "chat/completions"),
            "https://relay.example.com/v1beta/chat/completions"
        );
    }
}
