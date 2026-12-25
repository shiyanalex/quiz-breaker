use crate::prompts;
use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use trivia_auth::Secrets;
use trivia_core::{AppConfig, ModelSlot, ParsedQuestion, ProviderId};

const FAST_MAX_TOKENS: u64 = 64;
const REASONING_MAX_TOKENS: u64 = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRouterCatalogEntry {
    pub id: String,
    pub label: String,
    pub supports_vision: bool,
    pub is_free: bool,
}

static MANDATORY_REASONING_MODELS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static OPENROUTER_CATALOG: OnceLock<Mutex<Vec<OpenRouterCatalogEntry>>> = OnceLock::new();

pub fn is_mandatory_reasoning(model: &str) -> bool {
    MANDATORY_REASONING_MODELS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .map(|set| set.contains(model))
        .unwrap_or(false)
}

fn mark_mandatory_reasoning(model: &str) {
    if let Ok(mut set) = MANDATORY_REASONING_MODELS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
    {
        set.insert(model.to_string());
    }
}

pub fn cached_openrouter_catalog() -> Vec<OpenRouterCatalogEntry> {
    OPENROUTER_CATALOG
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default()
}

fn is_word_boundary(prev: Option<char>) -> bool {
    prev.is_none_or(|c| matches!(c, '/' | '-' | '_' | ':' | '.' | ' '))
}

fn score_token(token: &str, hay: &str) -> Option<i32> {
    if let Some(pos) = hay.find(token) {
        let prev = hay[..pos].chars().next_back();
        let boundary_bonus = if is_word_boundary(prev) { 40 } else { 0 };
        return Some(200 - (pos as i32).min(120) + boundary_bonus);
    }

    let mut t_iter = token.chars().peekable();
    let mut prev_char: Option<char> = None;
    let mut score: i32 = 0;
    let mut consecutive = false;
    let mut started = false;

    for hc in hay.chars() {
        if t_iter.peek() == Some(&hc) {
            score += 5;
            if consecutive {
                score += 18;
            }
            if is_word_boundary(prev_char) {
                score += 14;
            }
            consecutive = true;
            started = true;
            t_iter.next();
            if t_iter.peek().is_none() {
                return Some(score);
            }
        } else {
            if started {
                score -= 1;
            }
            consecutive = false;
        }
        prev_char = Some(hc);
    }

    None
}

pub fn fuzzy_match_score(query: &str, id: &str, label: &str) -> Option<i32> {
    let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let id_low = id.to_lowercase();
    let label_low = label.to_lowercase();

    let mut total: i32 = 0;
    for tok in &tokens {
        let best = score_token(tok, &id_low)
            .into_iter()
            .chain(score_token(tok, &label_low))
            .max()?;
        total += best;
    }
    total -= (id.len() as i32) / 8;
    Some(total)
}

pub fn search_openrouter_catalog(
    catalog: &[OpenRouterCatalogEntry],
    query: &str,
    free_only: bool,
    limit: usize,
) -> Vec<OpenRouterCatalogEntry> {
    let filtered = catalog.iter().filter(|e| !free_only || e.is_free);
    if query.trim().is_empty() {
        return filtered.take(limit).cloned().collect();
    }

    let mut scored: Vec<(i32, &OpenRouterCatalogEntry)> = filtered
        .filter_map(|e| fuzzy_match_score(query, &e.id, &e.label).map(|s| (s, e)))
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.is_free.cmp(&a.1.is_free))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, e)| e.clone())
        .collect()
}

pub fn normalize_proxy_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    if trimmed.contains("://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("http://{trimmed}"))
    }
}

pub fn build_http_client_with_proxy(proxy_url: Option<&str>) -> Result<Client> {
    let mut builder = Client::builder()
        .user_agent("quizbreaker/0.1")
        .pool_max_idle_per_host(8)
        .pool_idle_timeout(Duration::from_secs(20))
        .http2_adaptive_window(true)
        .tcp_nodelay(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30));

    if let Some(raw) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized =
            normalize_proxy_url(raw).ok_or_else(|| anyhow!("Invalid proxy URL"))?;
        let lower = normalized.to_ascii_lowercase();
        let valid_scheme = ["http://", "https://", "socks4://", "socks4a://", "socks5://", "socks5h://"]
            .iter()
            .find(|s| lower.starts_with(*s));
        let Some(scheme) = valid_scheme else {
            return Err(anyhow!("Unsupported proxy scheme (use http:// or socks5://)"));
        };
        let rest = &normalized[scheme.len()..];
        let authority = rest.split('/').next().unwrap_or("");
        let host_port = authority.rsplit('@').next().unwrap_or("");
        if host_port.is_empty() || host_port.starts_with(':') {
            return Err(anyhow!("Invalid proxy host"));
        }
        let proxy = reqwest::Proxy::all(&normalized)
            .context("Invalid proxy URL")?
            .no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1"));
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .context("failed to build HTTP/2 reqwest client")
}

pub fn build_http_client() -> Result<Client> {
    build_http_client_with_proxy(None)
}

fn format_reqwest_error(stage: &str, err: &reqwest::Error) -> anyhow::Error {
    let mut parts = vec![err.to_string()];
    let mut cur = std::error::Error::source(err);
    while let Some(src) = cur {
        let s = src.to_string();
        if parts.last().is_none_or(|prev| prev != &s) {
            parts.push(s);
        }
        cur = src.source();
    }
    let chain = parts.join(": ");
    if err.is_timeout() {
        anyhow!("Timeout ({stage}): {chain}")
    } else if err.is_connect() {
        anyhow!("Connection failed ({stage}): {chain}")
    } else if err.is_body() || err.is_decode() {
        anyhow!("Stream error ({stage}): {chain}")
    } else {
        anyhow!("{stage}: {chain}")
    }
}

fn extract_sse_error(payload: &str) -> Option<String> {
    let val: Value = serde_json::from_str(payload).ok()?;
    let err = val.get("error")?;
    if let Some(msg) = err.as_str() {
        return Some(msg.to_string());
    }
    let msg = err
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown API error");
    let code = err.get("code").and_then(|v| {
        v.as_i64()
            .map(|n| n.to_string())
            .or_else(|| v.as_str().map(str::to_string))
    });
    let raw = err.pointer("/metadata/raw").and_then(|v| v.as_str());
    let mut out = match code {
        Some(c) => format!("{c} {msg}"),
        None => msg.to_string(),
    };
    if let Some(r) = raw {
        let short: String = r.chars().take(160).collect();
        out.push_str(&format!(" ({short})"));
    }
    Some(out)
}

/// Lightweight pings to warm TLS/HTTP2 pools before the first trivia question.
pub async fn warm_up_connections(client: &Client, config: &AppConfig, secrets: &Secrets) {
    let mut urls: Vec<String> = Vec::new();
    if secrets.get(ProviderId::OpenRouter).is_some() {
        urls.push("https://openrouter.ai/api/v1/models".to_string());
    }
    if secrets.get(ProviderId::Groq).is_some() {
        urls.push("https://api.groq.com".to_string());
    }
    if secrets.get(ProviderId::Gemini).is_some() {
        urls.push("https://generativelanguage.googleapis.com".to_string());
    }
    if config.custom_provider.is_configured() {
        let base = config.custom_provider.base_url.trim();
        if !base.is_empty() {
            urls.push(base.to_string());
        }
    }

    let handles: Vec<_> = urls
        .into_iter()
        .map(|u| {
            let c = client.clone();
            tokio::spawn(async move {
                let _ = c.head(&u).timeout(Duration::from_secs(3)).send().await;
            })
        })
        .collect();
    for h in handles {
        let _ = h.await;
    }
}

/// Extracts complete `data: ...` payloads from an incremental SSE buffer.
pub fn drain_sse_events(buffer: &mut String) -> Vec<String> {
    let mut events = Vec::new();
    while let Some(pos) = buffer.find('\n') {
        let line = buffer[..pos].trim_end_matches('\r').to_string();
        buffer.drain(..=pos);
        if let Some(rest) = line.strip_prefix("data:") {
            let payload = rest.trim();
            if !payload.is_empty() && payload != "[DONE]" {
                events.push(payload.to_string());
            }
        }
    }
    events
}

#[derive(Debug, Default, PartialEq, Eq)]
struct OpenAiEvent {
    content: Option<String>,
    has_reasoning: bool,
    finish_reason: Option<String>,
}

#[derive(Debug, Default)]
struct SseOutcome {
    text: String,
    saw_reasoning: bool,
    finish_reason: Option<String>,
}

fn parse_openai_event(json_str: &str) -> Option<OpenAiEvent> {
    let val: Value = serde_json::from_str(json_str).ok()?;
    let content = val
        .pointer("/choices/0/delta/content")
        .or_else(|| val.pointer("/choices/0/message/content"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let has_reasoning_str = |ptr: &str| {
        val.pointer(ptr)
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
    };
    let has_reasoning_details = val
        .pointer("/choices/0/delta/reasoning_details")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| !arr.is_empty());
    let has_reasoning = has_reasoning_str("/choices/0/delta/reasoning")
        || has_reasoning_str("/choices/0/delta/reasoning_content")
        || has_reasoning_details;
    let finish_reason = val
        .pointer("/choices/0/finish_reason")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(OpenAiEvent {
        content,
        has_reasoning,
        finish_reason,
    })
}

#[cfg(test)]
fn parse_openai_delta(json_str: &str) -> Option<String> {
    parse_openai_event(json_str).and_then(|e| e.content)
}

fn empty_outcome_error(outcome: &SseOutcome) -> anyhow::Error {
    if outcome.saw_reasoning && outcome.finish_reason.as_deref() == Some("length") {
        anyhow!("Empty answer: model hit token limit during reasoning")
    } else if outcome.saw_reasoning {
        anyhow!("Empty answer: model returned only reasoning, no final text")
    } else if outcome.finish_reason.as_deref() == Some("length") {
        anyhow!("Empty answer: token limit reached")
    } else {
        anyhow!("Empty response from model")
    }
}

async fn consume_openai_sse_stream<G>(
    resp: reqwest::Response,
    mut on_text: G,
) -> Result<SseOutcome>
where
    G: FnMut(&str),
{
    if !resp.status().is_success() {
        let st = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("{}", format_http_error(st, &body)));
    }

    let mut stream = resp.bytes_stream();
    let mut raw_buf = String::new();
    let mut raw_fallback = String::new();
    let mut saw_any_sse_event = false;
    let mut outcome = SseOutcome::default();

    let mut process_payload = |payload: &str| -> Result<()> {
        if let Some(api_err) = extract_sse_error(payload) {
            return Err(anyhow!("API error: {api_err}"));
        }
        if let Some(ev) = parse_openai_event(payload) {
            if ev.has_reasoning {
                outcome.saw_reasoning = true;
            }
            if ev.finish_reason.is_some() {
                outcome.finish_reason = ev.finish_reason;
            }
            if let Some(delta) = ev.content {
                outcome.text.push_str(&delta);
                on_text(&outcome.text);
            }
        }
        Ok(())
    };

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format_reqwest_error("stream read", &e))?;
        let chunk_str = String::from_utf8_lossy(&chunk);
        if !saw_any_sse_event && raw_fallback.len() < 65_536 {
            raw_fallback.push_str(&chunk_str);
        }
        raw_buf.push_str(&chunk_str);
        for payload in drain_sse_events(&mut raw_buf) {
            saw_any_sse_event = true;
            raw_fallback.clear();
            process_payload(&payload)?;
        }
    }

    if !raw_buf.trim().is_empty() {
        raw_buf.push('\n');
        for payload in drain_sse_events(&mut raw_buf) {
            saw_any_sse_event = true;
            raw_fallback.clear();
            process_payload(&payload)?;
        }
    }

    if !saw_any_sse_event {
        let trimmed = raw_fallback.trim();
        if trimmed.starts_with('{') {
            process_payload(trimmed)?;
        }
    }

    Ok(outcome)
}

fn parse_gemini_delta(json_str: &str) -> Option<String> {
    let val: Value = serde_json::from_str(json_str).ok()?;
    let parts = val.pointer("/candidates/0/content/parts")?.as_array()?;
    let mut out = String::new();
    for p in parts {
        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
            out.push_str(t);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn format_http_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        if let Some(err) = val.get("error") {
            let detail = err
                .pointer("/metadata/raw")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    err.get("message")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                })
                .or_else(|| err.as_str().filter(|s| !s.trim().is_empty()));
            if let Some(d) = detail {
                let short: String = d.chars().take(180).collect();
                return format!("HTTP {}: {short}", status.as_u16());
            }
        }
    }
    let short: String = body.chars().take(180).collect();
    format!("HTTP {status}: {short}")
}

async fn consume_sse_stream<F, G>(
    resp: reqwest::Response,
    mut extract: F,
    mut on_text: G,
) -> Result<String>
where
    F: FnMut(&str) -> Option<String>,
    G: FnMut(&str),
{
    if !resp.status().is_success() {
        let st = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("{}", format_http_error(st, &body)));
    }

    let mut stream = resp.bytes_stream();
    let mut raw_buf = String::new();
    let mut full = String::new();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format_reqwest_error("stream read", &e))?;
        raw_buf.push_str(&String::from_utf8_lossy(&chunk));
        for payload in drain_sse_events(&mut raw_buf) {
            if let Some(api_err) = extract_sse_error(&payload) {
                return Err(anyhow!("API error: {api_err}"));
            }
            if let Some(delta) = extract(&payload) {
                full.push_str(&delta);
                on_text(&full);
            }
        }
    }

    if !raw_buf.trim().is_empty() {
        raw_buf.push('\n');
        for payload in drain_sse_events(&mut raw_buf) {
            if let Some(api_err) = extract_sse_error(&payload) {
                return Err(anyhow!("API error: {api_err}"));
            }
            if let Some(delta) = extract(&payload) {
                full.push_str(&delta);
                on_text(&full);
            }
        }
    }

    Ok(full)
}

pub struct OpenAiCompatRequest<'a> {
    pub url: &'a str,
    pub api_key: Option<&'a str>,
    pub model: &'a str,
    pub parsed: &'a ParsedQuestion,
    pub search_context: Option<&'a str>,
    pub image_jpeg_base64: Option<&'a str>,
    pub extra_headers: &'a [(&'a str, &'a str)],
    pub disable_reasoning: bool,
}

pub async fn stream_openai_compatible<G>(
    client: &Client,
    req_cfg: OpenAiCompatRequest<'_>,
    mut on_text: G,
) -> Result<String>
where
    G: FnMut(&str),
{
    let sys = prompts::system_prompt();
    let user_txt = prompts::user_prompt(
        req_cfg.parsed,
        req_cfg.search_context,
        req_cfg.image_jpeg_base64.is_some(),
    );
    let user_content = match req_cfg.image_jpeg_base64 {
        Some(b64) => serde_json::json!([
            { "type": "text", "text": user_txt },
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{b64}") } }
        ]),
        None => Value::String(user_txt),
    };

    let known_mandatory = req_cfg.disable_reasoning && is_mandatory_reasoning(req_cfg.model);
    let mut body = serde_json::json!({
        "model": req_cfg.model,
        "stream": true,
        "temperature": 0.0,
        "max_tokens": if known_mandatory { REASONING_MAX_TOKENS } else { FAST_MAX_TOKENS },
        "messages": [
            { "role": "system", "content": sys },
            { "role": "user", "content": user_content }
        ]
    });

    if known_mandatory {
        body["reasoning"] = serde_json::json!({ "effort": "low" });
    } else if req_cfg.disable_reasoning {
        body["reasoning"] = serde_json::json!({ "enabled": false });
    }

    let send_once = |payload: &Value| {
        let mut req = client.post(req_cfg.url).json(payload);
        if let Some(key) = req_cfg.api_key.filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }
        for (k, v) in req_cfg.extra_headers {
            req = req.header(*k, *v);
        }
        req.send()
    };

    let send_with_retries = |stage: &'static str, payload: Value| async move {
        let mut resp = match send_once(&payload).await {
            Ok(r) => r,
            Err(err) if !err.is_timeout() && (err.is_connect() || err.is_request()) => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                send_once(&payload)
                    .await
                    .map_err(|e| format_reqwest_error(stage, &e))?
            }
            Err(err) => return Err(format_reqwest_error(stage, &err)),
        };
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            tokio::time::sleep(Duration::from_millis(650)).await;
            resp = match send_once(&payload).await {
                Ok(r) => r,
                Err(err) if !err.is_timeout() && (err.is_connect() || err.is_request()) => {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    send_once(&payload)
                        .await
                        .map_err(|e| format_reqwest_error(stage, &e))?
                }
                Err(err) => return Err(format_reqwest_error(stage, &err)),
            };
        }
        Ok(resp)
    };

    let send_mandatory_fallback = |mut payload: Value| async move {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("max_tokens".to_string(), Value::from(REASONING_MAX_TOKENS));
            obj.insert(
                "reasoning".to_string(),
                serde_json::json!({ "effort": "low" }),
            );
        }
        let resp = send_with_retries("HTTP reasoning retry", payload.clone()).await?;
        if resp.status() == reqwest::StatusCode::BAD_REQUEST {
            if let Some(obj) = payload.as_object_mut() {
                obj.remove("reasoning");
                obj.insert("max_tokens".to_string(), Value::from(REASONING_MAX_TOKENS));
            }
            return send_with_retries("HTTP retry", payload).await;
        }
        Ok(resp)
    };

    let mut resp = send_with_retries("HTTP request", body.clone()).await?;
    if req_cfg.disable_reasoning && resp.status() == reqwest::StatusCode::BAD_REQUEST {
        if !known_mandatory {
            mark_mandatory_reasoning(req_cfg.model);
            resp = send_mandatory_fallback(body.clone()).await?;
        } else {
            if let Some(obj) = body.as_object_mut() {
                obj.remove("reasoning");
                obj.insert("max_tokens".to_string(), Value::from(REASONING_MAX_TOKENS));
            }
            resp = send_with_retries("HTTP retry", body.clone()).await?;
        }
    }

    let mut outcome = consume_openai_sse_stream(resp, &mut on_text).await?;
    if outcome.text.trim().is_empty()
        && req_cfg.disable_reasoning
        && !known_mandatory
        && (outcome.saw_reasoning || outcome.finish_reason.as_deref() == Some("length"))
    {
        mark_mandatory_reasoning(req_cfg.model);
        let retry_resp = send_mandatory_fallback(body).await?;
        outcome = consume_openai_sse_stream(retry_resp, &mut on_text).await?;
    }

    if outcome.text.trim().is_empty() {
        return Err(empty_outcome_error(&outcome));
    }

    Ok(outcome.text)
}

pub async fn stream_gemini<G>(
    client: &Client,
    api_key: &str,
    slot: &ModelSlot,
    parsed: &ParsedQuestion,
    image_jpeg_base64: Option<&str>,
    on_text: G,
) -> Result<String>
where
    G: FnMut(&str),
{
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
        slot.model, api_key
    );

    let sys = prompts::system_prompt();
    let user_txt = prompts::user_prompt(parsed, None, image_jpeg_base64.is_some());
    let mut parts = vec![serde_json::json!({ "text": user_txt })];
    if let Some(b64) = image_jpeg_base64 {
        parts.push(serde_json::json!({
            "inline_data": {
                "mime_type": "image/jpeg",
                "data": b64
            }
        }));
    }

    let mut body = serde_json::json!({
        "system_instruction": { "parts": [{ "text": sys }] },
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": {
            "temperature": 0.0,
            "maxOutputTokens": FAST_MAX_TOKENS
        }
    });

    if slot.use_web_search {
        body["tools"] = serde_json::json!([{ "google_search": {} }]);
    }

    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format_reqwest_error("Gemini request", &e))?;
    let text = consume_sse_stream(resp, parse_gemini_delta, on_text).await?;
    if text.trim().is_empty() {
        return Err(anyhow!("Empty response from model"));
    }
    Ok(text)
}

pub fn parse_openrouter_catalog_json(body: &str) -> Result<Vec<OpenRouterCatalogEntry>> {
    let val: Value = serde_json::from_str(body).context("invalid OpenRouter models JSON")?;
    let data = val
        .get("data")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("OpenRouter models response missing data array"))?;

    let mut entries = Vec::with_capacity(data.len());
    for item in data {
        let Some(model_id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if model_id.starts_with('~') || model_id == "openrouter/free" {
            continue;
        }
        let supports_vision = item
            .pointer("/architecture/input_modalities")
            .and_then(|v| v.as_array())
            .is_some_and(|mods| mods.iter().any(|m| m.as_str() == Some("image")));

        let raw_name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(model_id)
            .trim();
        let label = strip_trailing_free_tag(raw_name);
        let is_free = trivia_core::is_openrouter_free_model(model_id);

        entries.push(OpenRouterCatalogEntry {
            id: model_id.to_string(),
            label,
            supports_vision,
            is_free,
        });
    }

    entries.sort_by(|a, b| {
        let prio = |e: &OpenRouterCatalogEntry| match (e.is_free, e.id.starts_with("nvidia/")) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        };
        prio(a).cmp(&prio(b)).then_with(|| a.id.cmp(&b.id))
    });

    if let Ok(mut cache) = OPENROUTER_CATALOG
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
    {
        *cache = entries.clone();
    }

    Ok(entries)
}

fn strip_trailing_free_tag(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.len() >= 6 && trimmed[trimmed.len() - 6..].eq_ignore_ascii_case("(free)") {
        trimmed[..trimmed.len() - 6].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

pub async fn fetch_openrouter_catalog(client: &Client) -> Result<Vec<OpenRouterCatalogEntry>> {
    let resp = client
        .get("https://openrouter.ai/api/v1/models")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format_reqwest_error("OpenRouter models", &e))?;
    if !resp.status().is_success() {
        let st = resp.status();
        return Err(anyhow!("HTTP {st}"));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| format_reqwest_error("OpenRouter models body", &e))?;
    parse_openrouter_catalog_json(&body)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub latency_ms: u64,
    pub mandatory_reasoning: bool,
}

fn response_has_reasoning_only(text: &str) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let content_empty = val
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .is_none_or(|s| s.trim().is_empty());
    let has_reasoning = ["/choices/0/message/reasoning", "/choices/0/message/reasoning_content"]
        .iter()
        .any(|ptr| {
            val.pointer(ptr)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
        });
    content_empty && has_reasoning
}

/// Sends a lightweight non-streaming ping for any supported model slot.
pub async fn probe_model_slot(
    client: &Client,
    slot: &ModelSlot,
    config: &AppConfig,
    secrets: &Secrets,
) -> Result<ProbeOutcome> {
    let started = std::time::Instant::now();
    match slot.provider {
        ProviderId::OpenRouter => {
            let api_key = secrets
                .get(ProviderId::OpenRouter)
                .ok_or_else(|| anyhow!("No OpenRouter key"))?;
            let url = "https://openrouter.ai/api/v1/chat/completions";
            let mut body = serde_json::json!({
                "model": slot.model,
                "stream": false,
                "temperature": 0.0,
                "max_tokens": 4,
                "reasoning": { "enabled": false },
                "messages": [{ "role": "user", "content": "Say OK" }]
            });
            let mut mandatory_reasoning = is_mandatory_reasoning(&slot.model);

            let send_once = |payload: &Value| {
                client
                    .post(url)
                    .bearer_auth(api_key)
                    .header("X-Title", "QuizBreaker")
                    .timeout(Duration::from_secs(12))
                    .json(payload)
                    .send()
            };

            let mut resp = send_once(&body)
                .await
                .map_err(|e| format_reqwest_error("probe", &e))?;
            if resp.status() == reqwest::StatusCode::BAD_REQUEST {
                mandatory_reasoning = true;
                mark_mandatory_reasoning(&slot.model);
                if let Some(obj) = body.as_object_mut() {
                    obj.insert("max_tokens".to_string(), Value::from(32));
                    obj.insert(
                        "reasoning".to_string(),
                        serde_json::json!({ "effort": "low" }),
                    );
                }
                resp = send_once(&body)
                    .await
                    .map_err(|e| format_reqwest_error("probe retry", &e))?;
                if resp.status() == reqwest::StatusCode::BAD_REQUEST {
                    if let Some(obj) = body.as_object_mut() {
                        obj.remove("reasoning");
                        obj.insert("max_tokens".to_string(), Value::from(32));
                    }
                    resp = send_once(&body)
                        .await
                        .map_err(|e| format_reqwest_error("probe retry", &e))?;
                }
            }

            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status().as_u16()));
            }
            let text = resp
                .text()
                .await
                .map_err(|e| format_reqwest_error("probe body", &e))?;
            if let Some(api_err) = extract_sse_error(&text) {
                return Err(anyhow!("API: {api_err}"));
            }
            if response_has_reasoning_only(&text) {
                mandatory_reasoning = true;
                mark_mandatory_reasoning(&slot.model);
            }
            Ok(ProbeOutcome {
                latency_ms: started.elapsed().as_millis() as u64,
                mandatory_reasoning,
            })
        }
        ProviderId::Gemini => {
            let api_key = secrets
                .get(ProviderId::Gemini)
                .ok_or_else(|| anyhow!("No Gemini key"))?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                slot.model, api_key
            );
            let body = serde_json::json!({
                "contents": [{ "role": "user", "parts": [{ "text": "Say OK" }] }],
                "generationConfig": { "temperature": 0.0, "maxOutputTokens": 4 }
            });
            let resp = client
                .post(&url)
                .timeout(Duration::from_secs(12))
                .json(&body)
                .send()
                .await
                .map_err(|e| format_reqwest_error("probe", &e))?;
            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status().as_u16()));
            }
            Ok(ProbeOutcome {
                latency_ms: started.elapsed().as_millis() as u64,
                mandatory_reasoning: false,
            })
        }
        ProviderId::Groq => {
            let api_key = secrets
                .get(ProviderId::Groq)
                .ok_or_else(|| anyhow!("No Groq key"))?;
            let body = serde_json::json!({
                "model": slot.model,
                "stream": false,
                "temperature": 0.0,
                "max_tokens": 4,
                "messages": [{ "role": "user", "content": "Say OK" }]
            });
            let resp = client
                .post("https://api.groq.com/openai/v1/chat/completions")
                .bearer_auth(api_key)
                .timeout(Duration::from_secs(12))
                .json(&body)
                .send()
                .await
                .map_err(|e| format_reqwest_error("probe", &e))?;
            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status().as_u16()));
            }
            let text = resp
                .text()
                .await
                .map_err(|e| format_reqwest_error("probe body", &e))?;
            if let Some(api_err) = extract_sse_error(&text) {
                return Err(anyhow!("API: {api_err}"));
            }
            Ok(ProbeOutcome {
                latency_ms: started.elapsed().as_millis() as u64,
                mandatory_reasoning: false,
            })
        }
        ProviderId::Custom => {
            if !config.custom_provider.is_configured() {
                return Err(anyhow!("Custom provider not configured"));
            }
            let url = config.custom_provider.chat_completions_url();
            let body = serde_json::json!({
                "model": config.custom_provider.model.trim(),
                "stream": false,
                "temperature": 0.0,
                "max_tokens": 4,
                "messages": [{ "role": "user", "content": "Say OK" }]
            });
            let mut req = client
                .post(&url)
                .timeout(Duration::from_secs(12))
                .json(&body);
            if let Some(api_key) = secrets.get(ProviderId::Custom) {
                req = req.bearer_auth(api_key);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format_reqwest_error("probe", &e))?;
            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status().as_u16()));
            }
            let text = resp
                .text()
                .await
                .map_err(|e| format_reqwest_error("probe body", &e))?;
            if let Some(api_err) = extract_sse_error(&text) {
                return Err(anyhow!("API: {api_err}"));
            }
            Ok(ProbeOutcome {
                latency_ms: started.elapsed().as_millis() as u64,
                mandatory_reasoning: false,
            })
        }
        ProviderId::Legacy => Err(anyhow!("Unsupported provider")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drains_partial_sse_chunks() {
        let mut buf = String::new();
        buf.push_str("data: {\"choices\":[{\"delta\":{\"content\":\"B\"}}]}\n");
        buf.push_str("data: {\"choices\":[{\"del");
        let e1 = drain_sse_events(&mut buf);
        assert_eq!(e1.len(), 1);
        assert_eq!(parse_openai_delta(&e1[0]).as_deref(), Some("B"));

        buf.push_str("ta\":{\"content\":\"\\nParis\"}}]}\n\ndata: [DONE]\n");
        let e2 = drain_sse_events(&mut buf);
        assert_eq!(e2.len(), 1);
        assert_eq!(parse_openai_delta(&e2[0]).as_deref(), Some("\nParis"));
    }

    #[test]
    fn parses_openai_events_with_reasoning_and_fallbacks() {
        let delta = r#"{"choices":[{"delta":{"content":"Париж"},"finish_reason":null}]}"#;
        assert_eq!(
            parse_openai_event(delta),
            Some(OpenAiEvent {
                content: Some("Париж".to_string()),
                has_reasoning: false,
                finish_reason: None,
            })
        );

        let empty_content = r#"{"choices":[{"delta":{"content":""},"finish_reason":"stop"}]}"#;
        assert_eq!(
            parse_openai_event(empty_content),
            Some(OpenAiEvent {
                content: None,
                has_reasoning: false,
                finish_reason: Some("stop".to_string()),
            })
        );

        let reasoning = r#"{"choices":[{"delta":{"reasoning":"thinking..."},"finish_reason":null}]}"#;
        assert_eq!(
            parse_openai_event(reasoning),
            Some(OpenAiEvent {
                content: None,
                has_reasoning: true,
                finish_reason: None,
            })
        );

        let reasoning_content =
            r#"{"choices":[{"delta":{"reasoning_content":"step 1"},"finish_reason":null}]}"#;
        assert!(parse_openai_event(reasoning_content).unwrap().has_reasoning);

        let reasoning_details = r#"{"choices":[{"delta":{"reasoning_details":[{"text":"abc"}]},"finish_reason":"length"}]}"#;
        assert_eq!(
            parse_openai_event(reasoning_details),
            Some(OpenAiEvent {
                content: None,
                has_reasoning: true,
                finish_reason: Some("length".to_string()),
            })
        );

        let non_stream = r#"{"choices":[{"message":{"content":"B) Париж"},"finish_reason":"stop"}]}"#;
        assert_eq!(
            parse_openai_event(non_stream),
            Some(OpenAiEvent {
                content: Some("B) Париж".to_string()),
                has_reasoning: false,
                finish_reason: Some("stop".to_string()),
            })
        );
    }

    #[test]
    fn empty_outcome_errors_describe_cause() {
        let r_len = SseOutcome {
            text: String::new(),
            saw_reasoning: true,
            finish_reason: Some("length".to_string()),
        };
        assert_eq!(
            empty_outcome_error(&r_len).to_string(),
            "Empty answer: model hit token limit during reasoning"
        );

        let r_only = SseOutcome {
            text: String::new(),
            saw_reasoning: true,
            finish_reason: Some("stop".to_string()),
        };
        assert_eq!(
            empty_outcome_error(&r_only).to_string(),
            "Empty answer: model returned only reasoning, no final text"
        );

        let len_only = SseOutcome {
            text: String::new(),
            saw_reasoning: false,
            finish_reason: Some("length".to_string()),
        };
        assert_eq!(
            empty_outcome_error(&len_only).to_string(),
            "Empty answer: token limit reached"
        );

        let empty = SseOutcome::default();
        assert_eq!(
            empty_outcome_error(&empty).to_string(),
            "Empty response from model"
        );
    }

    #[test]
    fn normalizes_and_validates_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("  http://127.0.0.1:2080  ").as_deref(),
            Some("http://127.0.0.1:2080")
        );
        assert_eq!(
            normalize_proxy_url("127.0.0.1:2080").as_deref(),
            Some("http://127.0.0.1:2080")
        );
        assert_eq!(
            normalize_proxy_url("socks5://127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(normalize_proxy_url("   "), None);
        assert_eq!(normalize_proxy_url("http://127.0.0.1 2080"), None);

        assert!(build_http_client_with_proxy(None).is_ok());
        assert!(build_http_client_with_proxy(Some("")).is_ok());
        assert!(build_http_client_with_proxy(Some("http://127.0.0.1:2080")).is_ok());
        assert!(build_http_client_with_proxy(Some("127.0.0.1:2080")).is_ok());
        assert!(build_http_client_with_proxy(Some("socks5://127.0.0.1:1080")).is_ok());
        assert!(build_http_client_with_proxy(Some("http://")).is_err());
        assert!(build_http_client_with_proxy(Some("http://:2080")).is_err());
        assert!(build_http_client_with_proxy(Some("ftp://127.0.0.1:21")).is_err());
        assert!(build_http_client_with_proxy(Some("http://127.0.0.1 2080")).is_err());
    }

    #[test]
    fn caches_mandatory_reasoning_models() {
        let model = "test/mandatory-reasoning-unit:free";
        assert!(!is_mandatory_reasoning(model));
        mark_mandatory_reasoning(model);
        assert!(is_mandatory_reasoning(model));
    }

    #[test]
    fn parses_gemini_deltas() {
        let g = r#"{"candidates":[{"content":{"parts":[{"text":"C"}]}}]}"#;
        assert_eq!(parse_gemini_delta(g).as_deref(), Some("C"));
    }

    #[test]
    fn parses_full_openrouter_catalog_and_filters_router_and_aliases() {
        let json = r#"{
            "data": [
                {
                    "id": "z-ai/glm-5.3:free",
                    "name": "Z.ai: GLM 5.3 (free)",
                    "architecture": { "input_modalities": ["text"] }
                },
                {
                    "id": "~z-ai/glm-latest:free",
                    "name": "Z.ai: GLM Latest (free)",
                    "architecture": { "input_modalities": ["text"] }
                },
                {
                    "id": "openai/gpt-4.1-mini",
                    "name": "OpenAI: GPT-4.1 Mini",
                    "architecture": { "input_modalities": ["text", "image"] }
                },
                {
                    "id": "nvidia/nemotron-3.5-super-vl:free",
                    "name": "NVIDIA: Nemotron 3.5 Super VL (Free)",
                    "architecture": { "input_modalities": ["text", "image"] }
                },
                {
                    "id": "openrouter/free",
                    "name": "Free Models Router",
                    "architecture": { "input_modalities": ["text", "image"] }
                }
            ]
        }"#;

        let parsed = parse_openrouter_catalog_json(json).unwrap();
        let ids: Vec<_> = parsed.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "nvidia/nemotron-3.5-super-vl:free",
                "z-ai/glm-5.3:free",
                "openai/gpt-4.1-mini",
            ]
        );
        assert!(parsed[0].is_free && parsed[0].supports_vision);
        assert!(parsed[1].is_free && !parsed[1].supports_vision);
        assert!(!parsed[2].is_free && parsed[2].supports_vision);
        assert_eq!(parsed[0].label, "NVIDIA: Nemotron 3.5 Super VL");
        assert_eq!(parsed[1].label, "Z.ai: GLM 5.3");
        assert_eq!(parsed[2].label, "OpenAI: GPT-4.1 Mini");
    }

    #[test]
    fn fuzzy_search_matches_fzf_style_queries_and_ranks_best_first() {
        let catalog = vec![
            OpenRouterCatalogEntry {
                id: "google/gemini-2.5-flash-lite".to_string(),
                label: "Google: Gemini 2.5 Flash-Lite".to_string(),
                supports_vision: true,
                is_free: false,
            },
            OpenRouterCatalogEntry {
                id: "google/gemma-4-31b-it:free".to_string(),
                label: "Google: Gemma 4 31B".to_string(),
                supports_vision: true,
                is_free: true,
            },
            OpenRouterCatalogEntry {
                id: "openai/gpt-4.1-mini".to_string(),
                label: "OpenAI: GPT-4.1 Mini".to_string(),
                supports_vision: true,
                is_free: false,
            },
            OpenRouterCatalogEntry {
                id: "nvidia/nemotron-3.5-super-vl:free".to_string(),
                label: "NVIDIA: Nemotron 3.5 Super VL".to_string(),
                supports_vision: true,
                is_free: true,
            },
        ];

        let gem = search_openrouter_catalog(&catalog, "gem fl", false, 10);
        assert_eq!(gem.first().map(|e| e.id.as_str()), Some("google/gemini-2.5-flash-lite"));

        let gpt = search_openrouter_catalog(&catalog, "gpt 4.1", false, 10);
        assert_eq!(gpt.first().map(|e| e.id.as_str()), Some("openai/gpt-4.1-mini"));

        let nem = search_openrouter_catalog(&catalog, "nem vl", true, 10);
        assert_eq!(nem.first().map(|e| e.id.as_str()), Some("nvidia/nemotron-3.5-super-vl:free"));

        assert!(search_openrouter_catalog(&catalog, "gpt 4.1", true, 10).is_empty());
        assert!(search_openrouter_catalog(&catalog, "zzzz-nonexistent", false, 10).is_empty());
    }

    #[test]
    fn extracts_mid_stream_sse_error() {
        let ok_chunk = r#"{"choices":[{"delta":{"content":"Paris"}}]}"#;
        assert!(extract_sse_error(ok_chunk).is_none());

        let err_chunk = r#"{"error":{"code":429,"message":"Provider returned error","metadata":{"raw":"rate-limited upstream"}}}"#;
        let msg = extract_sse_error(err_chunk).unwrap();
        assert!(msg.contains("429"));
        assert!(msg.contains("Provider returned error"));
        assert!(msg.contains("rate-limited upstream"));
    }

    #[test]
    fn formats_openrouter_429_and_upstream_errors() {
        let quota_body = r#"{"error":{"message":"Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day"}}"#;
        let quota_err = format_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS, quota_body);
        assert_eq!(
            quota_err,
            "HTTP 429: Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day"
        );

        let upstream_body = r#"{"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"z-ai/glm-5.3:free is temporarily rate-limited upstream. Please retry shortly"}}}"#;
        let upstream_err = format_http_error(reqwest::StatusCode::TOO_MANY_REQUESTS, upstream_body);
        assert_eq!(
            upstream_err,
            "HTTP 429: z-ai/glm-5.3:free is temporarily rate-limited upstream. Please retry shortly"
        );
    }

    #[tokio::test]
    #[ignore = "live network check against OpenRouter edge"]
    async fn openrouter_reaches_api_not_waf() {
        let client = build_http_client().unwrap();
        let resp = client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .bearer_auth("sk-or-dummy")
            .header("X-Title", "QuizBreaker")
            .json(&serde_json::json!({
                "model": "nvidia/nemotron-3.5-lightning:free",
                "messages": [{"role": "user", "content": "hi"}]
            }))
            .send()
            .await
            .expect("request failed");
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        println!("OpenRouter status={status} body={body}");
        assert_ne!(
            status.as_u16(),
            403,
            "blocked by edge security policy: {body}"
        );
    }
}
