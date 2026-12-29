//! Music and sound on Windows. Any player that shows up in the system's own
//! media controls (Spotify, the browser, Apple Music, VLC…) can be paused and
//! resumed from there, which is more than AppleScript reaches on a Mac; the
//! rest is silenced by muting the output.

use super::com;
use crate::duck::Ducked;
use crate::error::MacosError;
use crate::media::{target_of, MediaCommand, Target};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

fn sessions() -> Vec<Session> {
    com();
    let all =
        || -> Result<Vec<Session>> { Ok(SessionManager::RequestAsync()?.join()?.GetSessions()?.into_iter().collect()) };
    all().unwrap_or_default()
}

fn status(session: &Session) -> Option<PlaybackStatus> {
    session.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).ok()
}

fn id(session: &Session) -> String {
    session.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default()
}

/// Pauses every player that is playing; the ids of the ones that did.
pub(crate) fn pause_playing() -> Vec<String> {
    let mut paused = Vec::new();
    for session in sessions() {
        if status(&session) != Some(PlaybackStatus::Playing) {
            continue;
        }
        let done = session.TryPauseAsync().and_then(|asked| asked.join()).unwrap_or(false);
        let name = id(&session);
        if done && !name.is_empty() && !paused.contains(&name) {
            paused.push(name);
        }
    }
    paused
}

fn output() -> Result<IAudioEndpointVolume> {
    com();
    // SAFETY: plain COM calls; every returned interface is owned and released.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

/// Mutes the output. `Some(volume)` if there was something to silence.
/// Muting instead of lowering the volume leaves the user's level untouched.
pub(crate) fn silence_output() -> Option<u8> {
    let output = output().ok()?;
    // SAFETY: plain calls on a live interface.
    unsafe {
        let volume = (output.GetMasterVolumeLevelScalar().ok()? * 100.0).round().clamp(0.0, 100.0) as u8;
        if volume == 0 || output.GetMute().ok()?.as_bool() {
            return None;
        }
        output.SetMute(true, std::ptr::null()).ok()?;
        Some(volume)
    }
}

/// Puts back what was paused and silenced, unless the user changed it since.
pub(crate) fn restore_now(ducked: &Ducked) {
    if ducked.volume.is_some() {
        if let Ok(output) = output() {
            // SAFETY: a plain call on a live interface. The output may be
            // another device by now; unmuting it then is what the user hears.
            unsafe {
                let _ = output.SetMute(false, std::ptr::null());
            }
        }
    }
    if ducked.paused.is_empty() {
        return;
    }
    for session in sessions() {
        if ducked.paused.contains(&id(&session)) && status(&session) == Some(PlaybackStatus::Paused) {
            let _ = session.TryPlayAsync().and_then(|asked| asked.join());
        }
    }
}

/// The player to drive: Spotify if it is there, else the one Windows itself
/// would send the keyboard's media keys to.
fn player() -> Option<Session> {
    let all = sessions();
    all.iter().find(|s| id(s).to_lowercase().contains("spotify")).cloned().or_else(|| {
        let current = SessionManager::RequestAsync().ok()?.join().ok()?.GetCurrentSession().ok();
        current.or_else(|| all.into_iter().next())
    })
}

fn failed(why: &str) -> MacosError {
    MacosError::MediaFailed(why.to_string())
}

/// Opens a Spotify link and starts it. The link alone plays a song; an album
/// or a playlist only opens, so its own play button is pressed.
fn play_spotify(uri: &str) -> std::result::Result<(), MacosError> {
    let playing = |session: &Session| {
        session
            .TryGetMediaPropertiesAsync()
            .and_then(|asked| asked.join())
            .and_then(|now| now.Title())
            .map(|title| title.to_string())
            .unwrap_or_default()
    };
    let spotify = || sessions().into_iter().find(|s| id(s).to_lowercase().contains("spotify"));
    let before = spotify().filter(|s| status(s) == Some(PlaybackStatus::Playing)).map(|s| playing(&s));
    crate::workspace::open_registered(uri).map_err(|_| failed("Spotify no está instalado en este equipo"))?;

    let started = Instant::now();
    let mut pressed = false;
    while started.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(400));
        if let Some(session) = spotify().filter(|s| status(s) == Some(PlaybackStatus::Playing)) {
            if before.as_ref() != Some(&playing(&session)) {
                return Ok(());
            }
        }
        if !pressed && started.elapsed() > Duration::from_millis(2_000) {
            pressed = super::uia::press_play_of_spotify();
        }
    }
    Err(failed("abrí el enlace en Spotify, pero no empezó a sonar; dale a reproducir ahí"))
}

/// Does `command`.
///
/// # Errors
/// [`MacosError::MediaFailed`] when the target is not something playable, no
/// player is open, or the player refuses.
pub fn run(command: &MediaCommand) -> std::result::Result<(), MacosError> {
    if let MediaCommand::Play(Some(text)) = command {
        return match target_of(text)? {
            Target::Spotify(uri) => play_spotify(&uri),
            // Apple Music for Windows cannot be told what to play.
            Target::Playlist(name) => Err(failed(&format!(
                "en Windows no se puede reproducir «{name}» por su nombre: usa el enlace de la playlist en Spotify"
            ))),
        };
    }
    let player = player().ok_or_else(|| failed("no hay ningún reproductor abierto"))?;
    let asked = match command {
        MediaCommand::Play(_) => player.TryPlayAsync(),
        MediaCommand::Pause => player.TryPauseAsync(),
        MediaCommand::Next => player.TrySkipNextAsync(),
        MediaCommand::Previous => player.TrySkipPreviousAsync(),
    };
    match asked.and_then(|asked| asked.join()) {
        Ok(true) => Ok(()),
        Ok(false) => Err(failed("el reproductor no aceptó la orden")),
        Err(e) => Err(failed(&format!("el reproductor no respondió: {}", e.message()))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    #[ignore = "mutes and unmutes the real output — run by hand"]
    fn the_output_is_muted_and_comes_back() {
        let volume = silence_output().expect("something to silence");
        // SAFETY: plain queries on a live interface.
        assert!(unsafe { output().unwrap().GetMute().unwrap().as_bool() });
        restore_now(&Ducked { paused: vec![], volume: Some(volume) });
        // SAFETY: as above.
        assert!(!unsafe { output().unwrap().GetMute().unwrap().as_bool() });
    }
}
