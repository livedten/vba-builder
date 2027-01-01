//! Optional text-only AI transports. No API credentials, tools or network access at startup.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

pub const MAX_CONTEXT: usize = 256 * 1024;
const MAX_RESPONSE: u64 = 2 * 1024 * 1024;
pub const MAX_TOKENS: u32 = 8192;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Provider {
    #[default]
    OpenAi,
    Gemini,
    Claude,
    DeepSeek,
    Grok,
    Mistral,
    Qwen,
    Groq,
    OpenRouter,
    Perplexity,
    Ollama,
    LmStudio,
    Compatible,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Protocol {
    Chat,
    OpenAi,
    Gemini,
    Claude,
}
impl Provider {
    pub const ALL: [Self; 13] = [
        Self::OpenAi,
        Self::Gemini,
        Self::Claude,
        Self::DeepSeek,
        Self::Grok,
        Self::Mistral,
        Self::Qwen,
        Self::Groq,
        Self::OpenRouter,
        Self::Perplexity,
        Self::Ollama,
        Self::LmStudio,
        Self::Compatible,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI GPT / ChatGPT",
            Self::Gemini => "Google Gemini API",
            Self::Claude => "Anthropic Claude",
            Self::DeepSeek => "DeepSeek",
            Self::Grok => "xAI Grok",
            Self::Mistral => "Mistral",
            Self::Qwen => "Alibaba Qwen (International)",
            Self::Groq => "Groq",
            Self::OpenRouter => "OpenRouter",
            Self::Perplexity => "Perplexity Orchestrator",
            Self::Ollama => "Ollama (local server)",
            Self::LmStudio => "LM Studio (local server)",
            Self::Compatible => "Custom OpenAI-compatible",
        }
    }
    pub fn base(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Claude => "https://api.anthropic.com/v1",
            Self::DeepSeek => "https://api.deepseek.com",
            Self::Grok => "https://api.x.ai/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Qwen => "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Perplexity => "https://api.perplexity.ai/orchestrator/v1",
            Self::Ollama => "http://127.0.0.1:11434/v1",
            Self::LmStudio => "http://127.0.0.1:1234/v1",
            Self::Compatible => "",
        }
    }
    pub fn model_hint(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-5-mini",
            Self::Gemini => "Exact Gemini model ID",
            Self::DeepSeek => "Exact DeepSeek model ID",
            Self::Mistral => "mistral-small-latest",
            Self::Qwen => "qwen-plus",
            Self::Perplexity => "Exact Orchestrator model ID",
            Self::Ollama => "qwen2.5-coder:7b",
            _ => "Exact model ID from your provider",
        }
    }
    pub fn custom_base(self) -> bool {
        matches!(self, Self::Compatible | Self::Ollama | Self::LmStudio)
    }
    fn protocol(self) -> Protocol {
        match self {
            Self::OpenAi => Protocol::OpenAi,
            Self::Gemini => Protocol::Gemini,
            Self::Claude => Protocol::Claude,
            _ => Protocol::Chat,
        }
    }
    pub fn key_required(self) -> bool {
        !matches!(self, Self::Ollama | Self::LmStudio | Self::Compatible)
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: String,
    pub content: String,
}

pub struct Settings {
    pub provider: Provider,
    pub base: String,
    pub model: String,
    pub key: String,
}

struct Request {
    url: String,
    body: Value,
    headers: Vec<(&'static str, String)>,
    local: bool,
}

// No credentials, query strings, fragments, redirects or non-loopback cleartext.
// HTTP authority is parsed by the same library used to send the request.
fn validate_base(base: &str) -> Result<bool, String> {
    let uri: ureq::http::Uri = base.parse().map_err(|_| "Invalid API base URL")?;
    let host = uri.host().ok_or("API base URL needs a host")?;
    let local = matches!(host, "127.0.0.1" | "[::1]" | "localhost");
    if uri.authority().is_none_or(|a| a.as_str().contains('@'))
        || uri.query().is_some()
        || base.contains(['#', '\\', '%'])
        || !(uri.scheme_str() == Some("https") || local && uri.scheme_str() == Some("http"))
    {
        return Err(
            "Use HTTPS, or HTTP on loopback only; no credentials, query or fragment in URL".into(),
        );
    }
    Ok(local)
}

fn endpoint_and_key(settings: &Settings) -> Result<(&str, bool), String> {
    let p = settings.provider;
    let base = if p.custom_base() {
        settings.base.trim_end_matches('/')
    } else {
        p.base()
    };
    let local = validate_base(base)?;
    if matches!(p, Provider::Ollama | Provider::LmStudio) && !local {
        return Err("Local server must use a loopback address".into());
    }
    if (p.key_required() && settings.key.is_empty())
        || settings.key.len() > 4096
        || !settings.key.bytes().all(|c| c.is_ascii_graphic())
    {
        return Err("Enter a valid API key".into());
    }
    Ok((base, local))
}
fn valid_model(p: Provider, id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
        && !id.contains("..")
        && (p != Provider::Gemini || !id.contains(['/', ':']))
        && (p != Provider::Ollama || !id.to_ascii_lowercase().contains("cloud"))
}
fn prepare(settings: &Settings, system: &str, messages: &[Message]) -> Result<Request, String> {
    let p = settings.provider;
    let (base, local) = endpoint_and_key(settings)?;
    if !valid_model(p, &settings.model) {
        return Err(
            "Enter a valid exact model ID (local Ollama does not accept cloud model IDs)".into(),
        );
    }
    if messages.is_empty()
        || messages.len() > 21
        || messages.last().is_none_or(|m| m.role != "user")
        || messages
            .iter()
            .any(|m| !matches!(m.role.as_str(), "user" | "assistant"))
        || messages
            .iter()
            .map(|m| m.content.len())
            .sum::<usize>()
            .saturating_add(system.len())
            > MAX_CONTEXT
    {
        return Err("Chat context exceeds limits or contains unsupported roles".into());
    }
    let mut headers = Vec::new();
    let (url, body) = match p.protocol() {
        Protocol::Gemini => {
            headers.push(("x-goog-api-key", settings.key.clone()));
            let contents: Vec<_> = messages.iter().map(|m| json!({"role": if m.role == "assistant" { "model" } else { "user" }, "parts":[{"text":m.content}]})).collect();
            (
                format!("{base}/models/{}:generateContent", settings.model),
                json!({"systemInstruction":{"parts":[{"text":system}]},"contents":contents,"generationConfig":{"maxOutputTokens":MAX_TOKENS}}),
            )
        }
        Protocol::Claude => {
            headers.push(("x-api-key", settings.key.clone()));
            headers.push(("anthropic-version", "2023-06-01".into()));
            (
                format!("{base}/messages"),
                json!({"model":settings.model,"system":system,"messages":messages,"max_tokens":MAX_TOKENS}),
            )
        }
        protocol => {
            if !settings.key.is_empty() {
                headers.push(("Authorization", format!("Bearer {}", settings.key)));
            }
            let mut turns = vec![Message {
                role: "system".into(),
                content: system.into(),
            }];
            turns.extend_from_slice(messages);
            let mut body = json!({"model":settings.model,"messages":turns,"stream":false});
            if protocol == Protocol::OpenAi {
                body["max_completion_tokens"] = json!(MAX_TOKENS);
                body["store"] = json!(false);
            } else {
                body["max_tokens"] = json!(MAX_TOKENS);
            }
            (format!("{base}/chat/completions"), body)
        }
    };
    Ok(Request {
        url,
        body,
        headers,
        local,
    })
}

fn extract(provider: Provider, response: &Value) -> Result<String, String> {
    let mut parts = Vec::new();
    match provider.protocol() {
        Protocol::Gemini => {
            if let Some(items) = response
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
            {
                for part in items {
                    if part.get("thought").and_then(Value::as_bool) != Some(true)
                        && let Some(s) = part.get("text").and_then(Value::as_str)
                    {
                        parts.push(s);
                    }
                }
            }
        }
        Protocol::Claude => {
            if let Some(items) = response.get("content").and_then(Value::as_array) {
                for part in items {
                    if part.get("type").and_then(Value::as_str) == Some("text")
                        && let Some(s) = part.get("text").and_then(Value::as_str)
                    {
                        parts.push(s);
                    }
                }
            }
        }
        _ => {
            if let Some(s) = response
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
            {
                parts.push(s);
            }
        }
    }
    let text = parts.join("\n");
    if text.trim().is_empty() {
        Err("Provider returned no text (blocked, unsupported model, or incomplete response)".into())
    } else {
        Ok(text)
    }
}

fn agent(local: bool, timeout: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout)))
        .max_redirects(0)
        .max_redirects_will_error(true)
        .https_only(!local);
    let config = if local { config.proxy(None) } else { config };
    config.build().into()
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub models: Vec<String>,
    pub partial: bool,
}
fn catalog_from_json(provider: Provider, body: &Value) -> Result<Catalog, String> {
    let rows = body
        .get(if provider == Provider::Gemini {
            "models"
        } else {
            "data"
        })
        .and_then(Value::as_array)
        .ok_or("Unsupported model catalog response")?;
    let mut ids = std::collections::BTreeSet::new();
    for row in rows {
        let id = if provider == Provider::Gemini {
            let can_generate = row
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| {
                    methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
                });
            if !can_generate {
                continue;
            }
            row.get("name")
                .and_then(Value::as_str)
                .and_then(|v| v.strip_prefix("models/"))
        } else {
            row.get("id").and_then(Value::as_str)
        };
        if let Some(id) = id.filter(|id| valid_model(provider, id)) {
            ids.insert(id.to_string());
        }
    }
    let partial = ids.len() > 1000
        || body.get("has_more").and_then(Value::as_bool) == Some(true)
        || body
            .get("nextPageToken")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty());
    Ok(Catalog {
        models: ids.into_iter().take(1000).collect(),
        partial,
    })
}

/// Explicit model discovery sends credentials to the chosen endpoint, never project code.
pub fn discover(settings: &Settings) -> Result<Catalog, String> {
    let (base, local) = endpoint_and_key(settings)?;
    let agent = agent(local, 30);
    let mut req = agent.get(format!("{base}/models"));
    match settings.provider {
        Provider::Gemini => {
            req = req.header("x-goog-api-key", &settings.key);
        }
        Provider::Claude => {
            req = req
                .header("x-api-key", &settings.key)
                .header("anthropic-version", "2023-06-01");
        }
        _ if !settings.key.is_empty() => {
            req = req.header("Authorization", format!("Bearer {}", settings.key));
        }
        _ => {}
    }
    let mut response = req.call().map_err(|e| match e {
        ureq::Error::StatusCode(code) => {
            format!("Model catalog HTTP {code}; enter a model ID manually if unsupported")
        }
        _ => "Model catalog request failed (connection, TLS, timeout or redirect)".into(),
    })?;
    if !response.status().is_success() {
        return Err(format!("Model catalog HTTP {}", response.status().as_u16()));
    }
    let body: Value = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_json()
        .map_err(|_| "Invalid or oversized model catalog")?;
    catalog_from_json(settings.provider, &body)
}

pub fn request(settings: &Settings, system: &str, messages: &[Message]) -> Result<String, String> {
    let request = prepare(settings, system, messages)?;
    let agent = agent(request.local, 120);
    let mut req = agent.post(&request.url);
    for (name, value) in request.headers {
        req = req.header(name, value);
    }
    // Never expose arbitrary provider error bodies or request headers in logs/UI.
    let mut response = req.send_json(&request.body).map_err(|e| match e {
        ureq::Error::StatusCode(code) => {
            format!("Provider HTTP {code}; check key, model, quota and endpoint")
        }
        _ => "AI request failed (connection, TLS, timeout or redirect)".into(),
    })?;
    if !response.status().is_success() {
        return Err(format!("Provider HTTP {}", response.status().as_u16()));
    }
    let body: Value = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_json()
        .map_err(|_| "Invalid or oversized AI response")?;
    extract(settings.provider, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_settings(provider: Provider) -> Settings {
        Settings {
            provider,
            base: if provider == Provider::Compatible {
                "http://127.0.0.1:1234/v1".into()
            } else {
                provider.base().into()
            },
            model: "example-model".into(),
            key: "test-key".into(),
        }
    }
    fn messages() -> Vec<Message> {
        vec![Message {
            role: "user".into(),
            content: "Проверка \"код\"".into(),
        }]
    }
    #[test]
    fn all_providers_prepare_expected_protocols() {
        for provider in Provider::ALL {
            let r = prepare(&test_settings(provider), "system", &messages()).unwrap();
            assert!(r.url.starts_with("https://") || r.local);
            assert!(r.body.to_string().contains("Проверка"));
            match provider {
                Provider::Gemini => {
                    assert!(r.url.ends_with(":generateContent"));
                    assert_eq!(r.headers[0].0, "x-goog-api-key");
                }
                Provider::Claude => {
                    assert!(r.url.ends_with("/messages"));
                    assert_eq!(r.headers[0].0, "x-api-key");
                }
                _ => {
                    assert!(r.url.ends_with("/chat/completions"));
                    assert_eq!(r.headers[0].0, "Authorization");
                }
            }
        }
        for base in [
            "http://example.org/v1",
            "https://x@y/v1",
            "https://x/v1?key=x",
            "https://x/v1#x",
            "http://127.0.0.1.evil/v1",
            "file:///tmp/x",
        ] {
            assert!(validate_base(base).is_err(), "{base}");
        }
        let mut s = test_settings(Provider::Gemini);
        s.model = "x/other".into();
        assert!(prepare(&s, "", &messages()).is_err());
        let mut s = test_settings(Provider::OpenAi);
        s.key.clear();
        assert!(prepare(&s, "", &messages()).is_err());
        let mut s = test_settings(Provider::Ollama);
        s.base = "https://other.example/v1".into();
        assert!(prepare(&s, "", &messages()).is_err());
    }
    #[test]
    fn catalog_filters_and_reports_pagination() {
        let c = catalog_from_json(
            Provider::Gemini,
            &json!({"models":[
            {"name":"models/example","supportedGenerationMethods":["generateContent"]},
            {"name":"models/embedding","supportedGenerationMethods":["embedContent"]},
            {"name":"models/example","supportedGenerationMethods":["generateContent"]},
            {"name":"models/invalid/path","supportedGenerationMethods":["generateContent"]}
        ],"nextPageToken":"next"}),
        )
        .unwrap();
        assert_eq!(c.models, ["example"]);
        assert!(c.partial);
        let c = catalog_from_json(
            Provider::Ollama,
            &json!({"data":[{"id":"local:7b"},{"id":"remote-cloud"},{"id":"bad id"}]}),
        )
        .unwrap();
        assert_eq!(c.models, ["local:7b"]);
        assert!(!c.partial);
        assert!(catalog_from_json(Provider::OpenAi, &json!({"bad":[]})).is_err());
    }
    #[test]
    fn mock_catalog_uses_get_without_project_context() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", server.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            let mut chunk = [0; 1024];
            while !data.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&chunk[..n]);
                assert!(data.len() < 8192);
            }
            let request = String::from_utf8(data).unwrap();
            assert!(request.starts_with("GET /v1/models "));
            assert!(request.ends_with("\r\n\r\n"));
            assert!(!request.contains("components"));
            let body = r#"{"data":[{"id":"model-b"},{"id":"model-a"},{"id":"model-a"}]}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let result = discover(&Settings {
            base,
            ..test_settings(Provider::Compatible)
        })
        .unwrap();
        assert_eq!(result.models, ["model-a", "model-b"]);
        thread.join().unwrap();
    }
    #[test]
    fn extract_only_text_not_tools_or_thought() {
        assert_eq!(
            extract(
                Provider::OpenAi,
                &json!({"choices":[{"message":{"content":"OK"}}]})
            )
            .unwrap(),
            "OK"
        );
        assert_eq!(extract(Provider::Gemini,&json!({"candidates":[{"content":{"parts":[{"text":"private","thought":true},{"text":"OK"}]}}]})).unwrap(),"OK");
        assert_eq!(
            extract(
                Provider::Claude,
                &json!({"content":[{"type":"tool_use"},{"type":"text","text":"OK"}]})
            )
            .unwrap(),
            "OK"
        );
        assert!(extract(Provider::Claude, &json!({"content":[{"type":"tool_use"}]})).is_err());
    }
    #[test]
    fn local_http_request_and_redirect_refusal() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        for redirect in [false, true] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}/v1", server.local_addr().unwrap());
            let thread = std::thread::spawn(move || {
                let (mut socket, _) = server.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut data = Vec::new();
                let mut chunk = [0; 4096];
                loop {
                    let n = socket.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..end]);
                        let length: usize = head
                            .lines()
                            .find_map(|s| {
                                s.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap())
                            })
                            .unwrap();
                        if data.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let text = String::from_utf8(data).unwrap();
                assert!(text.contains("POST /v1/chat/completions "));
                assert!(text.contains("Проверка"));
                if redirect {
                    socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://example.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    let body = r#"{"choices":[{"message":{"content":"OK"}}]}"#;
                    write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
                }
            });
            let settings = Settings {
                base,
                ..test_settings(Provider::Compatible)
            };
            let result = request(&settings, "system", &messages());
            if redirect {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap(), "OK");
            }
            thread.join().unwrap();
        }
    }
}
