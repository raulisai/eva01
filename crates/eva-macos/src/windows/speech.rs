//! Speaking aloud with the voices of Windows — what `say` is on a Mac.

use crate::error::MacosError;
use crate::voices::Voice;
use std::sync::Mutex;
use windows::core::{HSTRING, PCWSTR};
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender};
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

fn failed(e: windows::core::Error) -> MacosError {
    MacosError::MediaFailed(format!("Windows no pudo hablar: {}", e.message()))
}

/// The voices installed on this PC.
pub fn installed() -> Vec<Voice> {
    let mut voices = system_voices();
    if super::neural::available() {
        for id in (1..=5).rev() {
            voices.push(Voice { name: format!("Ada F{id}"), locale: "es".into() });
        }
    }
    voices
}

fn system_voices() -> Vec<Voice> {
    super::com();
    let Ok(voices) = SpeechSynthesizer::AllVoices() else { return Vec::new() };
    // Of two equally good voices the last one wins: Eva is she.
    let mut voices: Vec<_> = voices.into_iter().collect();
    voices.sort_by_key(|voice| voice.Gender().is_ok_and(|gender| gender == VoiceGender::Female));
    voices
        .into_iter()
        .filter_map(|voice| {
            Some(Voice {
                name: voice.DisplayName().ok()?.to_string(),
                locale: voice.Language().ok()?.to_string().replace('-', "_"),
            })
        })
        .collect()
}

/// `text` said by `voice`, as the bytes of a WAV file. A voice that is not
/// installed gives way to the one Windows is set to.
///
/// # Errors
/// [`MacosError::MediaFailed`] if there is no voice at all or it refused.
pub fn synthesize(text: &str, voice: &str) -> Result<Vec<u8>, MacosError> {
    super::com();
    let fallback;
    let voice = if let Some(style) = super::neural::style(voice) {
        match super::neural::synthesize(text, style) {
            Ok(wav) => return Ok(wav),
            Err(error) => tracing::warn!(%error,"voz neuronal no disponible, se usará la voz de Windows"),
        }
        fallback = crate::voices::best_spanish(&system_voices()).map(|v| v.name.clone()).unwrap_or_default();
        &fallback
    } else {
        voice
    };
    let synthesizer = SpeechSynthesizer::new().map_err(failed)?;
    let wanted = SpeechSynthesizer::AllVoices()
        .map_err(failed)?
        .into_iter()
        .find(|v| v.DisplayName().is_ok_and(|name| name.to_string().eq_ignore_ascii_case(voice)));
    if let Some(wanted) = wanted {
        synthesizer.SetVoice(&wanted).map_err(failed)?;
    }
    let read = || -> windows::core::Result<Vec<u8>> {
        let stream = synthesizer.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    read().map_err(failed)
}

/// Says `text` and returns once it has been said. Two at once take turns.
///
/// # Errors
/// As [`synthesize`], or if there is nowhere to play it.
pub fn speak_and_wait(text: &str, voice: &str) -> Result<(), MacosError> {
    static SPEAKING: Mutex<()> = Mutex::new(());
    if text.trim().is_empty() {
        return Ok(());
    }
    let wav = synthesize(text, voice)?;
    let _turn = SPEAKING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: with SND_MEMORY the "name" is a pointer to a whole WAV file,
    // which `wav` keeps alive for this synchronous call.
    let played =
        unsafe { PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) }.as_bool();
    if played {
        Ok(())
    } else {
        Err(MacosError::MediaFailed("no hay por dónde reproducir la voz".to_string()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the voices of a real Windows — run by hand"]
    fn a_spanish_voice_turns_text_into_a_wav_file() {
        let voice = crate::voices::resolve("auto");
        let wav = synthesize("Hola, soy Eva.", &voice).unwrap();
        println!("{voice}: {} bytes; {:?}", wav.len(), installed());
        assert!(wav.starts_with(b"RIFF") && wav.len() > 10_000);
    }
}
