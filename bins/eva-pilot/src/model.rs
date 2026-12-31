//! Talking to a model on this computer, and only on this computer.
//!
//! "The address is 127.0.0.1" is not enough to say that nothing leaves:
//! Ollama serves models of its cloud from that same address, and an HTTP
//! proxy in the environment would carry even a local request away. So the
//! address must be this machine's, no proxy and no redirect are followed, and
//! a model that Ollama says is remote is refused before anything is sent.

use serde_json::{json, Value};
use std::time::Duration;

/// Loading a model from disk for the first time can take most of a minute.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Why the model gave nothing.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ModelError {
    /// The address is not this computer's.
    #[error("«{0}» no es una dirección de este equipo; EVA solo usa modelos locales")]
    NotLocal(String),
    /// The model runs in somebody's cloud.
    #[error("el modelo «{0}» se ejecuta en la nube; EVA solo usa modelos locales")]
    Cloud(String),
    /// Nothing answers there.
    #[error("el modelo local no responde ({0}). ¿Está abierto Ollama?")]
    Silent(String),
    /// It is not installed.
    #[error("el modelo «{0}» no está instalado en este equipo")]
    Missing(String),
    /// It answered something unusable.
    #[error("el modelo contestó algo que no se entiende")]
    Garbled,
}

/// A model behind an OpenAI-compatible address of this computer.
#[derive(Debug, Clone)]
pub struct LocalModel {
    root: String,
    name: String,
    agent: ureq::Agent,
}

/// The `http://host:port` of an address, if the host is this computer.
fn local_root(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // «127.0.0.1@otro.com» goes to otro.com.
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.strip_prefix("[::1]") {
        Some(port) => ("[::1]", port),
        None => authority.find(':').map_or((authority, ""), |at| authority.split_at(at)),
    };
    let port_ok = port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok());
    // «localhost» is given as the number: a hosts file can point the name elsewhere.
    let host = match host {
        "localhost" | "127.0.0.1" => "127.0.0.1",
        "[::1]" => "[::1]",
        _ => return None,
    };
    port_ok.then(|| format!("http://{host}{port}"))
}

/// Whether Ollama's description of a model says it runs elsewhere.
fn is_remote(description: &Value) -> bool {
    ["remote_host", "remote_model"].iter().any(|key| description[*key].as_str().is_some_and(|v| !v.is_empty()))
}

impl LocalModel {
    /// The model `name` at `url`.
    ///
    /// # Errors
    /// [`ModelError::NotLocal`] or [`ModelError::Cloud`] if using it would
    /// send anything out of this computer.
    pub fn new(url: &str, name: &str) -> Result<LocalModel, ModelError> {
        let root = local_root(url).ok_or_else(|| ModelError::NotLocal(url.to_string()))?;
        let tag = name.rsplit(':').next().unwrap_or(name);
        if tag == "cloud" || tag.ends_with("-cloud") {
            return Err(ModelError::Cloud(name.to_string()));
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .new_agent();
        Ok(LocalModel { root, name: name.to_string(), agent })
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Checks that the model is here and runs here. To be called before the
    /// first question; a server that is not Ollama has no such description
    /// and is taken at its (local) address.
    ///
    /// # Errors
    /// See [`ModelError`].
    pub fn check(&self) -> Result<(), ModelError> {
        let (status, reply) = self.post("/api/show", &json!({ "model": self.name }))?;
        if is_remote(&reply) {
            return Err(ModelError::Cloud(self.name.clone()));
        }
        // Ollama says 404 with an error in JSON; another server, 404 with none.
        if status == 404 && reply["error"].as_str().is_some_and(|e| e.contains("not found")) {
            return Err(ModelError::Missing(self.name.clone()));
        }
        Ok(())
    }

    fn post(&self, path: &str, body: &Value) -> Result<(u16, Value), ModelError> {
        let mut response = self
            .agent
            .post(&format!("{}{path}", self.root))
            .send_json(body)
            .map_err(|e| ModelError::Silent(e.to_string()))?;
        let status = response.status().as_u16();
        Ok((status, response.body_mut().read_json().unwrap_or(Value::Null)))
    }

    /// Asks something. With a `schema` the answer is JSON of that shape; with
    /// a `picture` (a PNG) the model must be one that sees. `examples` are
    /// questions already answered well, shown before this one.
    ///
    /// # Errors
    /// See [`ModelError`].
    pub fn ask(
        &self,
        system: &str,
        examples: &[(String, String)],
        user: &str,
        schema: Option<&Value>,
        picture: Option<&[u8]>,
        max_tokens: u32,
    ) -> Result<String, ModelError> {
        use base64::Engine;
        let content = match picture {
            None => json!(user),
            Some(png) => {
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                json!([
                    {"type": "text", "text": user},
                    {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{data}")}},
                ])
            }
        };
        let mut messages = vec![json!({"role": "system", "content": system})];
        for (asked, answered) in examples {
            messages.push(json!({"role": "user", "content": asked}));
            messages.push(json!({"role": "assistant", "content": answered}));
        }
        messages.push(json!({"role": "user", "content": content}));
        let mut body = json!({
            "model": self.name,
            "temperature": 0,
            "max_tokens": max_tokens,
            "messages": messages,
        });
        if let Some(schema) = schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {"name": "respuesta", "strict": true, "schema": schema},
            });
        }
        let (status, reply) = self.post("/v1/chat/completions", &body)?;
        if status != 200 {
            let why = reply.pointer("/error/message").and_then(Value::as_str).unwrap_or("sin detalle");
            return Err(ModelError::Silent(format!("{status}: {why}")));
        }
        reply
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .ok_or(ModelError::Garbled)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A server that answers every request with `status` and `body`.
    pub fn serve(status: u16, body: Value) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut seen = Vec::new();
                let mut chunk = [0; 4096];
                // Until the headers and the announced body are in.
                while let Ok(n @ 1..) = stream.read(&mut chunk) {
                    seen.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&seen).to_lowercase();
                    let Some((head, rest)) = text.split_once("\r\n\r\n") else { continue };
                    let size = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:")?.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if rest.len() >= size {
                        break;
                    }
                }
                let text = body.to_string();
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
            }
        });
        url
    }

    #[test]
    fn only_this_computer_is_accepted() {
        for good in ["http://127.0.0.1:11434/v1", "http://localhost:11434/v1", "http://[::1]:8080", "http://localhost"]
        {
            assert!(LocalModel::new(good, "m").is_ok(), "{good}");
        }
        for bad in [
            "https://api.openai.com/v1",
            "http://192.168.1.5:11434/v1",
            "http://127.0.0.1@evil.com/v1",
            "http://127.0.0.1:80@evil.com/",
            "http://localhost.evil.com",
            "http://127.0.0.1.evil.com:1/",
            "http://0.0.0.0:1",
            "",
        ] {
            assert!(matches!(LocalModel::new(bad, "m"), Err(ModelError::NotLocal(_))), "{bad}");
        }
    }

    #[test]
    fn a_cloud_model_served_from_this_computer_is_refused() {
        for name in ["gpt-oss:120b-cloud", "kimi-k2:cloud"] {
            assert!(matches!(LocalModel::new("http://127.0.0.1:1", name), Err(ModelError::Cloud(_))), "{name}");
        }
        let url = serve(200, json!({"remote_host": "https://ollama.com", "remote_model": "x"}));
        assert_eq!(LocalModel::new(&url, "mio").unwrap().check(), Err(ModelError::Cloud("mio".into())));
    }

    #[test]
    fn a_model_that_is_not_installed_is_told_from_a_server_that_is_off() {
        let url = serve(404, json!({"error": "model 'x' not found"}));
        assert_eq!(LocalModel::new(&url, "x").unwrap().check(), Err(ModelError::Missing("x".into())));
        assert!(matches!(LocalModel::new("http://127.0.0.1:9", "x").unwrap().check(), Err(ModelError::Silent(_))));
    }

    #[test]
    fn the_answer_comes_back_and_nothing_is_an_error() {
        let url = serve(200, json!({"choices": [{"message": {"content": " hola "}}]}));
        assert_eq!(LocalModel::new(&url, "m").unwrap().ask("s", &[], "u", None, None, 9), Ok("hola".into()));
        let url = serve(200, json!({"choices": []}));
        assert_eq!(LocalModel::new(&url, "m").unwrap().ask("s", &[], "u", None, None, 9), Err(ModelError::Garbled));
    }
}
