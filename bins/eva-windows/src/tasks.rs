use super::*;
use eva_text::{Formatter, OpenAiCompatibleFormatter};
use std::process::{Command, Stdio};

pub fn rewrite(text: &str, instruction: &str) -> Result<String> {
    if text.trim().is_empty() || text.len() > 24000 || instruction.trim().is_empty() {
        return Err("Selecciona entre 1 y 24000 bytes de texto.".into());
    }
    let model = std::env::var("EVA_OLLAMA_MODEL").unwrap_or_else(|_| "qwen2.5:7b".into());
    let client = OpenAiCompatibleFormatter::new("http://127.0.0.1:11434/v1", "ollama", &model, &["edit".into()])
        .with_timeout(std::time::Duration::from_secs(120));
    Ok(client.rewrite(text, instruction)?)
}

pub fn agent(cfg: &Config, input: &Value) -> Result<Value> {
    let provider = input["provider"].as_str().ok_or("Falta agente")?;
    let prompt = input["text"].as_str().filter(|p| !p.trim().is_empty()).ok_or("Falta tarea")?;
    let project = PathBuf::from(input["project"].as_str().ok_or("Falta proyecto")?);
    if !project.is_absolute() || !project.join(".git").exists() {
        return Err("Elige la raíz de un repositorio Git.".into());
    }
    let mut cmd = match provider {
        "codex" => {
            let mut c = Command::new(std::env::var_os("EVA_CODEX").unwrap_or_else(|| "codex.exe".into()));
            c.args(["exec", "--sandbox", "workspace-write", "--color", "never", "-"]);
            c
        }
        "claude_code" => {
            let mut c = Command::new("claude.exe");
            c.args(["-p", "--permission-mode", "default"]);
            c
        }
        _ => return Err("Agente desconocido".into()),
    };
    let dir = if cfg.agents.worktree {
        let id = format!(
            "{:x}-{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis(),
            std::process::id()
        );
        let dir = support_dir().join("worktrees").join(&id);
        let result = Command::new("git.exe")
            .current_dir(&project)
            .args(["worktree", "add", "-b", &format!("eva/{id}")])
            .arg(&dir)
            .arg("HEAD")
            .output()?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).to_string().into());
        }
        dir
    } else {
        project
    };
    let mut child = cmd
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar {provider} en {}: {e}", dir.display()))?;
    child.stdin.take().ok_or("Sin canal al agente")?.write_all(prompt.as_bytes())?;
    let output = child.wait_with_output()?;
    let answer = if output.status.success() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        format!("Error de {provider}: {}", message.lines().last().unwrap_or("revisa la sesión"))
    };
    Ok(json!({"kind":"result","text":format!("{}\n\n{}",dir.display(),answer)}))
}

pub fn request(cfg: &Config, mode: &str) -> Result<Value> {
    let input: Value = serde_json::from_reader(io::stdin().lock())?;
    let (origin, kind) = match mode {
        "edit" => (Origin::Voice, ActionKind::EditSelection),
        "agent" => (Origin::Voice, ActionKind::AgentTask),
        "mcp-edit" => (Origin::Agent, ActionKind::EditSelection),
        "mcp-insert" => (Origin::Agent, ActionKind::InsertText),
        "mcp-read" => (Origin::Agent, ActionKind::ReadSelection),
        "mcp-open" => (Origin::Agent, ActionKind::OpenApp),
        _ => return Err("Modo desconocido".into()),
    };
    if cfg.gateway.policy(origin, kind) == Policy::Block {
        return Err("Acción bloqueada por config.toml".into());
    }
    match kind {
        ActionKind::AgentTask => agent(cfg, &input),
        ActionKind::EditSelection => Ok(
            json!({"kind":"result","text":rewrite(input["text"].as_str().unwrap_or_default(),input["instruction"].as_str().unwrap_or_default())?}),
        ),
        _ => Ok(json!({"kind":"allowed"})),
    }
}
