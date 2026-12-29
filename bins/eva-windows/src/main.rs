//! Local speech worker. One JSON response per line, no persistent audio or transcript logs.
mod tasks;
use eva_audio::{AudioSource, CanarySpeechToText, CaptureHandle, MicrophoneSource, SpeechToText};
use eva_config::{models, support_dir, ActionKind, CommandAction, Config, Origin, Policy};
use eva_intent::{AppEntry, AppIndex, Intent, InterpretResult};
use eva_text::{Dictionary, RuleOnlyFormatter};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 16000 * 300;

fn model_path(cfg: &Config) -> Result<PathBuf> {
    let bundled = std::env::current_exe()?.parent().ok_or("Ruta de EVA01 desconocida")?.to_owned();
    for base in [support_dir(), bundled] {
        if let models::ModelChoice::Canary(path) = models::discover(cfg, &base, &|k| std::env::var(k).ok()) {
            return Ok(path);
        }
    }
    Err("Falta Canary. Ejecuta build-windows.ps1 con -InstallModel.".into())
}

fn verify(path: &std::path::Path) -> Result<()> {
    let spec = models::MODELS.iter().find(|s| s.is_installed(path)).ok_or("Modelo incompleto o de otra versión")?;
    for file in spec.files {
        let mut hash = Sha256::new();
        io::copy(&mut fs::File::open(path.join(file.name))?, &mut hash)?;
        if format!("{:x}", hash.finalize()) != file.sha256 {
            return Err(format!("SHA-256 incorrecto en {}", file.name).into());
        }
    }
    Ok(())
}

fn error(msg: impl ToString) -> Value {
    json!({"kind":"error","text":msg.to_string()})
}

fn route(cfg: &Config, apps: &AppIndex, raw: &str) -> Value {
    route_for(cfg, apps, raw, "")
}
fn route_for(cfg: &Config, apps: &AppIndex, raw: &str, process: &str) -> Value {
    let phrases: Vec<_> = cfg.commands.iter().flat_map(|c| c.phrases()).collect();
    let action = eva_intent::interpret_with(raw, &cfg.wake_word.0, apps, &phrases);
    let (kind, mut response) = match action {
        InterpretResult::Dictation => {
            let words = fs::read_to_string(support_dir().join("dictionary.txt")).unwrap_or_default();
            let dict = Dictionary::new(words.lines().map(str::trim).filter(|w| !w.is_empty()));
            let style = cfg
                .styles
                .apps
                .iter()
                .find(|a| a.bundle_id.eq_ignore_ascii_case(process))
                .and_then(|a| eva_text::Style::from_name(&a.style))
                .unwrap_or_else(|| match process.to_ascii_lowercase().as_str() {
                    "slack" | "discord" | "whatsapp" | "telegram" | "ms-teams" => eva_text::Style::Casual,
                    "winword" | "outlook" => eva_text::Style::Formal,
                    "windowsterminal" | "cmd" | "pwsh" | "powershell" => eva_text::Style::Terminal,
                    _ => eva_text::Style::Default,
                });
            let text = eva_text::clean_styled(raw, &dict, &RuleOnlyFormatter, style).formatted;
            return json!({"kind":"insert","text":text});
        }
        InterpretResult::Command(cmd) => match cmd {
            Intent::OpenApp { app } => (ActionKind::OpenApp, json!({"kind":"open","text":app})),
            Intent::CloseApp { app } => (ActionKind::CloseApp, json!({"kind":"close","text":app})),
            Intent::WebSearch { query } => (ActionKind::WebSearch, json!({"kind":"search","text":query})),
            Intent::OpenUrl { url } => (ActionKind::OpenUrl, json!({"kind":"url","text":url})),
            Intent::SearchInSite { url, .. } => (ActionKind::WebSearch, json!({"kind":"url","text":url})),
            Intent::Media { step } => (ActionKind::Media, json!({"kind":"media","text":step})),
            Intent::EditSelection { instruction } => {
                (ActionKind::EditSelection, json!({"kind":"edit","text":instruction}))
            }
            Intent::AgentTask { prompt, provider } => {
                let provider = provider.or_else(|| cfg.agents.priority.first().cloned());
                (ActionKind::AgentTask, json!({"kind":"agent","text":prompt,"provider":provider}))
            }
            Intent::Custom { phrase } => {
                match cfg.commands.iter().find(|c| c.phrases().any(|p| p == phrase)).and_then(|c| c.action().ok()) {
                    Some(CommandAction::Insert(text)) => (ActionKind::InsertText, json!({"kind":"insert","text":text})),
                    _ => return error("Solo se admiten órdenes personalizadas de inserción."),
                }
            }
            Intent::Blocked { .. } => return error("Orden bloqueada por seguridad."),
            Intent::AppNotFound { .. } => return error("No encontré esa aplicación en el menú Inicio."),
            _ => return error("Orden no disponible en Windows."),
        },
    };
    let policy = cfg.gateway.policy(Origin::Voice, kind);
    if policy == Policy::Block {
        return error("Acción bloqueada en config.toml");
    }
    response["confirm"] = json!(
        policy == Policy::Confirm
            || matches!(kind, ActionKind::CloseApp | ActionKind::OpenApp | ActionKind::OpenUrl | ActionKind::AgentTask)
    );
    response
}

// Retain quiet syllables after louder words. Split on sustained pauses, never
// treat a pause as the end of a recording. Use the same path for WAV tests.
fn recognize(model: &dyn SpeechToText, samples: &[f32]) -> Result<String> {
    let mut audio = samples.to_vec();
    let mut levels: Vec<f32> = audio.chunks(320).map(rms).collect();
    levels.sort_by(f32::total_cmp);
    let high = levels.get(levels.len() * 95 / 100).copied().unwrap_or_default();
    if high < 0.0015 {
        return Err("No se detectó voz. Revisa el nivel del micrófono.".into());
    }
    let gain = (0.08 / high).clamp(1.0, 10.0);
    for x in &mut audio {
        *x = (*x * gain).clamp(-1., 1.)
    }
    if !eva_audio::speech::has_speech(&audio) {
        return Err("No se detectó voz.".into());
    }
    let mut start = 0;
    let mut quiet = 0;
    let mut texts = vec![];
    let mut append = |part: &[f32]| -> Result<()> {
        if !eva_audio::speech::has_speech(part) {
            return Ok(());
        }
        let mut text = model.transcribe(part)?.text;
        // A single token for several seconds of voiced frames is suspect.
        if text.split_whitespace().count() <= 1 && part.chunks(320).filter(|b| rms(b) > 0.02).count() > 100 {
            let mid = part.len() / 2;
            let split = (mid - 6400..mid + 6400)
                .step_by(320)
                .min_by(|a, b| rms(&part[*a..*a + 320]).total_cmp(&rms(&part[*b..*b + 320])))
                .unwrap_or(mid);
            let candidate =
                format!("{} {}", model.transcribe(&part[..split])?.text, model.transcribe(&part[split..])?.text);
            if candidate.split_whitespace().count() > 1 {
                text = candidate;
            }
        }
        if !text.trim().is_empty() {
            texts.push(text.trim().to_owned());
        }
        Ok(())
    };
    for (i, chunk) in audio.chunks_exact(320).enumerate() {
        if rms(chunk) < 0.009 {
            quiet += 1;
        } else {
            if quiet >= 28 && i * 320 - start >= 24000 {
                let cut = (i - quiet / 2) * 320;
                append(&audio[start..cut])?;
                start = cut;
            }
            quiet = 0;
        }
    }
    append(&audio[start..])?;
    if texts.is_empty() {
        return Err("No entendí el audio.".into());
    }
    Ok(texts.join(" "))
}
fn rms(b: &[f32]) -> f32 {
    (b.iter().map(|x| x * x).sum::<f32>() / b.len().max(1) as f32).sqrt()
}

struct Recording {
    stream: Box<dyn CaptureHandle>,
    audio: Arc<Mutex<Vec<f32>>>,
}
impl Recording {
    fn start() -> Result<Self> {
        let audio = Arc::new(Mutex::new(Vec::<f32>::new()));
        let sink = audio.clone();
        let stream = MicrophoneSource.start(
            320,
            Box::new(move |chunk| {
                if let Ok(mut buf) = sink.lock() {
                    if buf.len() + chunk.len() <= LIMIT {
                        buf.extend(chunk);
                    }
                }
            }),
        )?;
        Ok(Self { stream, audio })
    }
    fn finish(self, model: &CanarySpeechToText) -> Result<String> {
        self.stream.stop();
        let buf = self.audio.lock().map_err(|_| "Error de captura")?;
        recognize(model, &buf)
    }
}
fn emit(msg: Value) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{msg}")?;
    out.flush()?;
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("manifest") {
        let spec = models::find(args.get(2).ok_or("Falta modelo")?).ok_or("Modelo desconocido")?;
        return emit(json!(spec
            .files
            .iter()
            .map(|f| json!({"name":f.name,"url":f.url,"sha256":f.sha256}))
            .collect::<Vec<_>>()));
    }
    let loaded = Config::load();
    if !loaded.warnings.is_empty() {
        return Err(loaded.warnings.join(" ").into());
    }
    let cfg = loaded.config;
    if let Some(mode) = args.get(1).map(String::as_str) {
        if mode == "edit" || mode == "agent" || mode.starts_with("mcp-") {
            return emit(tasks::request(&cfg, mode)?);
        }
        if mode == "route" {
            return emit(route(&cfg, &AppIndex::new(vec![]), args.get(2).ok_or("Falta texto")?));
        }
    }
    let path = model_path(&cfg)?;
    if args.get(1).map(String::as_str) == Some("doctor") {
        println!("Modelo: {}", path.display());
        verify(&path)?;
        CanarySpeechToText::load(&path, &cfg.stt.language)?;
        println!("Canary y hashes correctos. Entrada: {:?}", MicrophoneSource::default_input()?);
        return Ok(());
    }
    let model = CanarySpeechToText::load(&path, &cfg.stt.language)?
        .with_padding(eva_audio::transcribe::Padding::from_name(&cfg.stt.padding).unwrap_or_default());
    if args.get(1).map(String::as_str) == Some("wav") {
        let mut reader = hound::WavReader::open(args.get(2).ok_or("Falta ruta WAV")?)?;
        let spec = reader.spec();
        if spec.channels != 1
            || spec.sample_rate != 16000
            || spec.bits_per_sample != 16
            || reader.len() as usize > LIMIT
        {
            return Err("Usa WAV mono PCM16 a 16 kHz, de hasta 5 minutos.".into());
        }
        let samples = reader
            .samples::<i16>()
            .map(|s| s.map(|x| x as f32 / 32768.0))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let raw = recognize(&model, &samples)?;
        return emit(json!({"raw":raw, "result":route(&cfg,&AppIndex::new(Vec::new()),&raw)}));
    }
    let mut lines = io::stdin().lock().lines();
    let names: Vec<String> = serde_json::from_str(&lines.next().ok_or("Falta índice de aplicaciones")??)?;
    let apps = AppIndex::new(names.into_iter().map(AppEntry::new).collect());
    let mut recording = None;
    let mut process = String::new();
    emit(
        json!({"kind":"ready","save":cfg.history.save_transcripts,"days":cfg.history.keep_days,"model":path.file_name().unwrap_or_default().to_string_lossy(),"device":MicrophoneSource::default_input().ok().map(|d|d.name)}),
    )?;
    for line in lines {
        let response = match line?.as_str() {
            cmd if recording.is_none() && (cmd == "start" || cmd.starts_with("start ")) => match Recording::start() {
                Ok(r) => {
                    process = cmd.strip_prefix("start ").unwrap_or("").to_owned();
                    recording = Some(r);
                    json!({"kind":"listening"})
                }
                Err(e) => error(e),
            },
            "level" => {
                if let Some(rec) = &recording {
                    let b = rec.audio.lock().map_err(|_| "Error de captura")?;
                    json!({"kind":"level","level":(rms(&b[b.len().saturating_sub(1600)..])*1200.).min(100.) as u32,"millis":b.len()/16})
                } else {
                    continue;
                }
            }
            "stop" => match recording.take() {
                Some(r) => match r.finish(&model) {
                    Ok(s) => {
                        let mut msg = route_for(&cfg, &apps, &s, &process);
                        if msg["kind"] == "insert" && msg.get("confirm").is_none() {
                            msg["raw"] = json!(s);
                        }
                        msg
                    }
                    Err(e) => error(e),
                },
                None => continue,
            },
            "cancel" => {
                recording = None;
                json!({"kind":"ready"})
            }
            "quit" => break,
            _ => error("Estado de grabación inválido."),
        };
        emit(response)?;
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        let _ = emit(error(e));
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovers_when_a_long_clip_returns_one_word() {
        let model =
            eva_audio::transcribe::mock::SequenceTranscript::new(&["hola", "hola a todos", "seguimos hablando"]);
        assert_eq!(recognize(&model, &vec![0.009; 64000]).unwrap(), "hola a todos seguimos hablando");
    }
    #[test]
    fn speech_after_a_pause_is_not_lost() {
        let model = eva_audio::transcribe::mock::SequenceTranscript::new(&["una frase", "y otra"]);
        let audio = [vec![0.08; 32000], vec![0.; 16000], vec![0.04; 32000]].concat();
        assert_eq!(recognize(&model, &audio).unwrap(), "una frase y otra");
    }
    #[test]
    fn edits_and_agent_requests_are_routed_and_can_be_blocked() {
        let apps = AppIndex::new(vec![]);
        let mut cfg = Config::default();
        assert_eq!(route(&cfg, &apps, "Adán, hazlo más formal")["kind"], "edit");
        let task = route(&cfg, &apps, "Adán, usa Codex para agregar tests");
        assert_eq!(task["provider"], "codex");
        assert_eq!(task["confirm"], true);
        cfg.gateway.voice.insert(ActionKind::AgentTask, Policy::Block);
        assert_eq!(route(&cfg, &apps, "Adán, usa Codex para agregar tests")["kind"], "error");
    }
    #[test]
    fn commands_require_a_wake_word_and_respect_policy() {
        let apps = AppIndex::new(vec![AppEntry::new("Calculadora")]);
        let mut cfg = Config::default();
        assert_eq!(route(&cfg, &apps, "abre calculadora")["kind"], "insert");
        assert_eq!(route(&cfg, &apps, "Adán, abre calculadora")["kind"], "open");
        assert_eq!(route(&cfg, &apps, "Adán, abre calculadora")["confirm"], true);
        cfg.gateway.voice.insert(ActionKind::OpenApp, Policy::Block);
        assert_eq!(route(&cfg, &apps, "Adán, abre calculadora")["kind"], "error");
        assert_eq!(route(&cfg, &apps, "Adán, busca el clima")["kind"], "search");
        assert_eq!(route(&cfg, &apps, "Adán, borra mis archivos")["kind"], "error");
    }
}
