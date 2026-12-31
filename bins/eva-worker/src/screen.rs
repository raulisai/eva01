//! "Adán, ¿qué hay en la pantalla?", "Adán, usa la pantalla y…": hands the
//! request to `eva-pilot`, a program of its own beside this one, and stands
//! between it and the person — its steps on the island, its questions through
//! the same confirmations as everything else (a click or a key, never the
//! voice), and "para" said out loud passed on while it works.
//!
//! It is a separate process so that ending it ends everything it was doing,
//! and it only uses a model on this computer: when that fails, it says so.
//! Nothing about the screen is ever handed to an agent instead.

use crate::context::WorkerContext;
use eva_config::{ActionKind, Origin};
use eva_gateway::{Action, Confirmer, Verdict};
use eva_intent::screen::{says_stop, ScreenUse};
use eva_ipc::{WorkerState, WorkerToShell};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;
use uuid::Uuid;

/// What is asked when the request is only "mira la pantalla".
const DESCRIBE: &str = "¿Qué se ve en esta ventana? Resúmelo.";
/// How long a program that was told to stop has to do it before it is ended.
const GOODBYE: Duration = Duration::from_millis(1_500);

/// Beside this program, as the installer leaves it.
fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "eva-pilot.exe" } else { "eva-pilot" };
    std::env::current_exe().ok().map(|exe| exe.with_file_name(name)).filter(|path| path.is_file())
}

fn verb(how: ScreenUse) -> &'static str {
    match how {
        ScreenUse::Look => "mirar",
        ScreenUse::Guide => "guiar",
        ScreenUse::Rehearse => "ensayar",
        ScreenUse::Act => "hacer",
    }
}

/// Whether a request to look says nothing more than that.
fn only_look(request: &str) -> bool {
    eva_intent::intent::normalize_phrase(request).split(' ').count() <= 3
}

/// Runs a request about the screen from start to end.
pub async fn run(ctx: &Arc<WorkerContext>, id: Uuid, how: ScreenUse, request: &str, intent_json: Value) {
    let settings = &ctx.config.screen;
    if !settings.enabled {
        return ctx.events.fail(id, "ver y usar la pantalla está apagado en la configuración ([screen] enabled)");
    }
    let Some(program) = program() else {
        return ctx.events.fail(id, "falta eva-pilot junto a EVA01; vuelve a instalar para ver y usar la pantalla");
    };
    let ticket = if how == ScreenUse::Act {
        let action = Action::new(ActionKind::ClickUi, Origin::Voice, request).with_intent(intent_json);
        match ctx.gateway.authorize(&action).await {
            Verdict::Allowed(ticket) => Some(ticket),
            Verdict::Refused { reason } => return ctx.events.fail(id, reason),
        }
    } else {
        None
    };
    ctx.events.state(id, if how == ScreenUse::Act { WorkerState::Executing } else { WorkerState::Thinking });

    let said = if how == ScreenUse::Look && only_look(request) { DESCRIBE } else { request };
    let mut command = tokio::process::Command::new(program);
    command.arg(verb(how)).arg(said).args(["--eventos", "--url", &ctx.config.resolver.base_url]);
    command.args(["--modelo", &settings.model]);
    if how == ScreenUse::Look && !settings.vision_model.is_empty() {
        command.args(["--vision", &settings.vision_model]);
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // no console window
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return ctx.events.fail(id, format!("no se pudo iniciar eva-pilot: {e}")),
    };
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return ctx.events.fail(id, "no se pudo hablar con eva-pilot");
    };

    // Listed and cancelled like any other task: the tray, «Cancelar tareas».
    let cancelled = ctx.tasks.register(id, "eva", request);
    let ear = (how == ScreenUse::Act && settings.voice_stop).then(|| listen_for_stop(ctx)).flatten();
    let ending = follow(ctx, id, BufReader::new(output), input, cancelled, ear).await;
    ctx.tasks.finish(id);
    if tokio::time::timeout(GOODBYE, child.wait()).await.is_err() {
        let _ = child.kill().await;
    }

    if let Some(ticket) = ticket {
        ctx.gateway.record_result(&ticket, &format!("pantalla: {} ({} pasos)", ending.text, ending.steps));
    }
    let text = eva_text::answerer::speakable(&ending.text).unwrap_or(ending.text);
    if ending.ok {
        ctx.events.emit(WorkerToShell::Reply { request_id: id, text: text.clone() });
        if ctx.config.conversation.speak_replies && ctx.conversation.heard(id).is_some() {
            crate::conversation::say(ctx, &text, ctx.config.conversation.listen_after_reply).await;
        }
        ctx.events.state(id, WorkerState::Done(true));
    } else {
        ctx.events.fail(id, text);
    }
}

/// How the program said it ended.
struct Ending {
    ok: bool,
    text: String,
    steps: usize,
}

/// Follows what the program says until it ends, answering its questions and
/// passing on a stop from the tray (`cancelled`) or from the voice (`ear`).
async fn follow(
    ctx: &Arc<WorkerContext>,
    id: Uuid,
    output: impl AsyncBufRead + Unpin,
    mut input: impl AsyncWrite + Unpin,
    mut cancelled: oneshot::Receiver<()>,
    ear: Option<Ear>,
) -> Ending {
    let mut lines = output.lines();
    let (heard, _ear) = match ear {
        Some(ear) => (Some(ear.heard), Some(ear.guard)),
        None => (None, None),
    };
    let mut heard = std::pin::pin!(async move {
        let stopped = match heard {
            Some(heard) => heard.await.is_ok(),
            None => false,
        };
        if !stopped {
            std::future::pending::<()>().await;
        }
    });
    let (mut told_to_stop, mut asking) = (false, None::<tokio::task::JoinHandle<bool>>);
    loop {
        let answer = async {
            match asking.as_mut() {
                Some(question) => question.await.unwrap_or(false),
                None => std::future::pending().await,
            }
        };
        let send = tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else {
                    return Ending { ok: false, text: "eva-pilot se cerró antes de terminar".into(), steps: 0 };
                };
                let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
                let text = |key: &str| event[key].as_str().unwrap_or_default().to_string();
                match event["tipo"].as_str() {
                    Some("paso") => ctx.events.notice(id, text("texto")),
                    Some("confirmar") => {
                        let (broker, question) = (Arc::clone(&ctx.broker), text("pregunta"));
                        let why = format!("Te lo pregunto porque {}", text("porque"));
                        let time = Duration::from_secs(ctx.config.gateway.confirm_timeout_secs());
                        asking = Some(tokio::spawn(async move { broker.confirm(&question, &why, time).await }));
                    }
                    Some("fin") => {
                        let steps = event["pasos"].as_array().map_or(0, Vec::len);
                        return Ending { ok: event["ok"] == true, text: text("texto"), steps };
                    }
                    _ => {}
                }
                continue;
            }
            yes = answer => {
                asking = None;
                json!({ "confirmar": yes })
            }
            _ = &mut cancelled, if !told_to_stop => {
                told_to_stop = true;
                json!({ "parar": true })
            }
            () = &mut heard, if !told_to_stop => {
                told_to_stop = true;
                json!({ "parar": true })
            }
        };
        // If it is gone, the next read says so.
        let _ = input.write_all(format!("{send}\n").as_bytes()).await;
        let _ = input.flush().await;
    }
}

/// Listening for "para" while the screen is being used.
struct Ear {
    heard: oneshot::Receiver<()>,
    guard: EarGuard,
}

/// Closes the microphone when dropped.
struct EarGuard(Arc<Mutex<Option<Box<dyn eva_audio::CaptureHandle>>>>);

impl Drop for EarGuard {
    fn drop(&mut self) {
        if let Some(capture) = self.0.lock().ok().and_then(|mut slot| slot.take()) {
            capture.stop();
        }
    }
}

const RATE: usize = 16_000;

/// Opens the microphone and transcribes, here, each short thing said, until
/// one of them is a stop. `None` without a speech model or a microphone: Esc,
/// the mouse and the keyboard still stop her.
fn listen_for_stop(ctx: &Arc<WorkerContext>) -> Option<Ear> {
    let audio = ctx.audio.as_ref()?;
    let (source, stt) = (Arc::clone(&audio.source), Arc::clone(&audio.stt));
    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let into = Arc::clone(&buffer);
    let capture = source
        .start(
            512,
            Box::new(move |chunk| {
                if let Ok(mut buffer) = into.lock() {
                    buffer.extend(chunk);
                }
            }),
        )
        .map_err(|e| tracing::warn!("sin micrófono para oír «para»: {e}"))
        .ok()?;
    let slot = Arc::new(Mutex::new(Some(capture)));
    let (tell, heard) = oneshot::channel();
    let open = Arc::clone(&slot);
    std::thread::spawn(move || {
        while open.lock().is_ok_and(|slot| slot.is_some()) {
            std::thread::sleep(Duration::from_millis(150));
            let Some(said) = buffer.lock().ok().and_then(|mut b| finished_phrase(&mut b)) else { continue };
            let text = stt.transcribe(&said).map(|t| t.text).unwrap_or_default();
            if says_stop(&text) {
                tracing::info!("oído un alto mientras EVA usaba la pantalla");
                let _ = tell.send(());
                return;
            }
        }
    });
    Some(Ear { heard, guard: EarGuard(slot) })
}

/// Takes out of `buffer` something said and finished, or two seconds of
/// talking that goes on. What was silence is dropped.
fn finished_phrase(buffer: &mut Vec<f32>) -> Option<Vec<f32>> {
    const TAIL: usize = RATE / 4;
    if buffer.len() < TAIL * 2 {
        return None;
    }
    if !eva_audio::speech::has_speech(buffer) {
        // Keep the last moment: a word may be starting.
        let old = buffer.len().saturating_sub(RATE / 2);
        buffer.drain(..old);
        return None;
    }
    let quiet = !eva_audio::speech::has_speech(&buffer[buffer.len() - TAIL..]);
    (quiet || buffer.len() >= RATE * 2).then(|| std::mem::take(buffer))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;
    use crate::testkit::Rig;
    use tokio::io::{duplex, split, DuplexStream};

    /// The program's side of the conversation.
    struct Program {
        out: tokio::io::WriteHalf<DuplexStream>,
        said: tokio::io::Lines<BufReader<tokio::io::ReadHalf<DuplexStream>>>,
    }

    impl Program {
        async fn say(&mut self, value: Value) {
            self.out.write_all(format!("{value}\n").as_bytes()).await.unwrap();
        }
        async fn told(&mut self) -> Value {
            let line = tokio::time::timeout(Duration::from_secs(5), self.said.next_line()).await;
            serde_json::from_str(&line.expect("told something").unwrap().unwrap()).unwrap()
        }
    }

    fn started(ctx: &Arc<WorkerContext>, id: Uuid) -> (Program, tokio::task::JoinHandle<Ending>) {
        let (ours, theirs) = duplex(4096);
        let (read, write) = split(ours);
        let (their_read, out) = split(theirs);
        let cancelled = ctx.tasks.register(id, "eva", "x");
        let ctx = Arc::clone(ctx);
        let following =
            tokio::spawn(async move { follow(&ctx, id, BufReader::new(read), write, cancelled, None).await });
        (Program { out, said: BufReader::new(their_read).lines() }, following)
    }

    #[tokio::test]
    async fn a_question_reaches_the_person_and_the_answer_the_program() {
        for yes in [true, false] {
            let mut rig = Rig::new();
            let (mut program, following) = started(&rig.ctx, Uuid::new_v4());
            program.say(json!({"tipo": "paso", "texto": "Clic en «Enviar»"})).await;
            program.say(json!({"tipo": "confirmar", "pregunta": "Clic en «Enviar»", "porque": "envía"})).await;
            let seen = rig.answer_next_confirmation(yes).await;
            assert!(seen
                .iter()
                .any(|e| matches!(e, WorkerToShell::Notice { message, .. } if message.contains("Enviar"))));
            assert_eq!(program.told().await, json!({"confirmar": yes}));
            program.say(json!({"tipo": "fin", "ok": yes, "texto": "ya", "pasos": ["a"]})).await;
            let ending = following.await.unwrap();
            assert_eq!((ending.ok, ending.text.as_str(), ending.steps), (yes, "ya", 1));
        }
    }

    #[tokio::test]
    async fn cancelling_from_the_tray_tells_the_program_to_stop() {
        let rig = Rig::new();
        let id = Uuid::new_v4();
        let (mut program, following) = started(&rig.ctx, id);
        assert!(rig.ctx.tasks.cancel(id));
        assert_eq!(program.told().await, json!({"parar": true}));
        program.say(json!({"tipo": "fin", "ok": false, "texto": "Me detuve", "pasos": []})).await;
        assert!(!following.await.unwrap().ok);
    }

    #[tokio::test]
    async fn a_program_that_dies_is_a_failure_not_a_wait_for_ever() {
        let rig = Rig::new();
        let (program, following) = started(&rig.ctx, Uuid::new_v4());
        drop(program);
        assert!(!following.await.unwrap().ok);
    }

    #[test]
    fn a_word_is_taken_once_it_is_over_and_silence_never() {
        let voice = |n: usize| (0..n).map(|i| (i as f32 * 0.2).sin() * 0.2).collect::<Vec<f32>>();
        let mut buffer = vec![0.0; RATE];
        assert!(finished_phrase(&mut buffer).is_none() && buffer.len() == RATE / 2);
        buffer.extend(voice(RATE / 2));
        assert!(finished_phrase(&mut buffer).is_none(), "still talking");
        buffer.extend(vec![0.0; RATE / 3]);
        assert!(finished_phrase(&mut buffer).is_some() && buffer.is_empty());
    }
}
