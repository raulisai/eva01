//! System notifications, under EVA01's own name.
//!
//! Windows only shows a toast from a program it can name: an installed one
//! has a Start-menu shortcut, but any program can register its name and icon
//! for the current user, which is what this does, once per process.

use crate::error::MacosError;
use std::sync::Once;
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

/// The identity notifications go out under.
pub const BUNDLE_ID: &str = "dev.eva01.app";

fn register() {
    let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{BUNDLE_ID}"));
    let set = |name: &str, value: &str| {
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated UTF-16 string and its real size in bytes.
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                &HSTRING::from(name),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                std::mem::size_of_val(value.as_slice()) as u32,
            )
        };
        if result.is_err() {
            tracing::debug!("identidad de notificaciones no fijada: {result:?}");
        }
    };
    set("DisplayName", "EVA01");
    let icon = std::env::current_exe().map(|exe| exe.with_file_name("EVA01.ico")).ok().filter(|p| p.is_file());
    if let Some(icon) = icon {
        set("IconUri", &icon.to_string_lossy());
    }
}

/// `text` as it goes inside an XML element.
fn escaped(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// Shows a notification. Synchronous: call it off any thread that must stay
/// responsive.
///
/// # Errors
/// [`MacosError::NotificationFailed`] if Windows refused it.
pub fn show(title: &str, body: &str) -> Result<(), MacosError> {
    static IDENTITY: Once = Once::new();
    IDENTITY.call_once(register);
    crate::windows::com();
    let send = || -> windows::core::Result<()> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(format!(
            "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
            escaped(title),
            escaped(body)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(BUNDLE_ID))?.Show(&toast)
    };
    send().map_err(|e| MacosError::NotificationFailed(e.message()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn what_a_task_says_cannot_break_out_of_the_text() {
        assert_eq!(escaped("a < b & c\u{7} </text>"), "a &lt; b &amp; c &lt;/text&gt;");
    }
}
