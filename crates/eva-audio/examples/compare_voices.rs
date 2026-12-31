//! Transcribe several WAVs with one Canary session, resampling each to 16 kHz.
//! Usage: cargo run -p eva-audio --example compare_voices -- MODEL_DIR A.wav B.wav
use eva_audio::{wav::read_as_16k, CanarySpeechToText, SpeechToText};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let model = CanarySpeechToText::load(&args.next().ok_or("Falta el directorio de Canary")?, "es")?;
    for path in args {
        let audio = read_as_16k(&std::fs::read(&path)?)?;
        let text = model.transcribe(&audio)?.text;
        println!("{}   {text}", path.display());
    }
    Ok(())
}
