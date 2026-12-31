//! Persistent local Spanish synthesizer. Its ONNX runtime is isolated from Canary's.
use std::{
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{mpsc, Mutex},
    time::Duration,
};

pub(crate) const NAME: &str = "Ada F1";

fn executable() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.with_file_name("eva-voice.exe");
    let models = path.parent()?.join("models/supertonic-3");
    (path.is_file() && models.join("onnx/vocoder.onnx").is_file() && models.join("voice_styles/F1.json").is_file())
        .then_some(path)
}

pub(crate) fn available() -> bool {
    executable().is_some()
}
pub(crate) fn style(name: &str) -> Option<&str> {
    name.strip_prefix("Ada ").filter(|s| matches!(*s, "F1" | "F2" | "F3" | "F4" | "F5"))
}

struct Engine {
    child: Child,
    replies: mpsc::Receiver<Vec<u8>>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Engine {
    fn start() -> io::Result<Self> {
        let exe = executable().ok_or_else(|| io::Error::other("Falta eva-voice"))?;
        let mut child = Command::new(exe)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdout.take().ok_or_else(|| io::Error::other("Sin salida de voz"))?;
        let (send, replies) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut size = [0; 4];
            while pipe.read_exact(&mut size).is_ok() {
                let n = u32::from_le_bytes(size) as usize;
                if n > 16_000_000 {
                    break;
                }
                let mut wav = vec![0; n];
                if pipe.read_exact(&mut wav).is_err() || send.send(wav).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, replies })
    }

    fn render(&mut self, text: &str, style: &str) -> io::Result<Vec<u8>> {
        let input = self.child.stdin.as_mut().ok_or_else(|| io::Error::other("Sin entrada de voz"))?;
        writeln!(input, "{}", serde_json::json!([style, text]))?;
        input.flush()?;
        let bytes = self.replies.recv_timeout(Duration::from_secs(14)).map_err(io::Error::other)?;
        if bytes.len() < 44 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WAVE" {
            return Err(io::Error::other("Audio no válido"));
        }
        Ok(bytes)
    }
}

pub(crate) fn synthesize(text: &str, style: &str) -> io::Result<Vec<u8>> {
    static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
    let mut slot = ENGINE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_none() {
        *slot = Some(Engine::start()?);
    }
    let result = slot.as_mut().ok_or_else(|| io::Error::other("Sin motor"))?.render(text, style);
    if result.is_err() {
        *slot = None;
    }
    result
}
