//! Local Spanish TTS. Keep ONNX sessions resident across requests.
//! One JSON pair [preset, text] in, length-prefixed PCM WAV out.
use anyhow::{ensure, Result};
use std::io::{self, BufRead, Cursor, Write};
use supertonic3_tts::TtsEngine;

async fn render(engine: &TtsEngine, request: &str) -> Result<Vec<u8>> {
    let (voice, text): (String, String) = serde_json::from_str(request)?;
    ensure!(matches!(voice.as_str(), "F1" | "F2" | "F3" | "F4" | "F5"));
    ensure!(!text.trim().is_empty() && text.chars().count() <= 1000);
    let audio = engine.synthesize_with_options(&text, Some(&voice), 1.0, 1.0, Some("es"), Some(5)).await?;
    let rate = engine.sample_rate().await as u32;
    ensure!(audio.len() > rate as usize / 10 && audio.len() < rate as usize * 150);
    let mut wav = Cursor::new(Vec::new());
    let mut encoder = hound::WavWriter::new(
        &mut wav,
        hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int },
    )?;
    for sample in audio {
        encoder.write_sample((sample.clamp(-1., 1.) * 32767.) as i16)?;
    }
    encoder.finalize()?;
    Ok(wav.into_inner())
}
#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    // Share CPU capacity across the four ONNX sessions and sleep between requests.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    let pool = ort::environment::GlobalThreadPoolOptions::default()
        .with_intra_threads(threads)?
        .with_inter_threads(1)?
        .with_spin_control(false)?;
    ort::init().with_global_thread_pool(pool).commit();
    let base = std::env::current_exe()?.with_file_name("models").join("supertonic-3");
    let engine = TtsEngine::new(base.join("onnx"), base, false).await?;
    // Keep short, repeated confirmations in memory only. Bound the PCM cache to 4 MiB.
    let mut recent = std::collections::VecDeque::<(String, Vec<u8>)>::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let wav = if let Some(i) = recent.iter().position(|(key, _)| key == &line) {
            recent.remove(i).unwrap().1
        } else {
            render(&engine, &line).await.unwrap_or_default()
        };
        let mut out = io::stdout().lock();
        out.write_all(&(wav.len() as u32).to_le_bytes())?;
        out.write_all(&wav)?;
        out.flush()?;
        if !wav.is_empty() && wav.len() <= 512 * 1024 && line.len() <= 256 {
            if recent.len() == 8 {
                recent.pop_front();
            }
            recent.push_back((line, wav));
        }
    }
    Ok(())
}
