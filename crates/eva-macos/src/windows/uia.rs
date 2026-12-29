//! UI Automation: what macOS answers through Accessibility — the title of the
//! window in front, the selected text, what the focused field holds, and
//! finding something to press by its label. Roles are reported by the names
//! Accessibility gives them, so the rules about what takes text and what can
//! be pressed ([`crate::ax`], [`crate::ui`]) are one set for both systems.

use crate::ax::FocusText;
use crate::error::MacosError;
use crate::ui::{role_fits, score, words, Target, Want, MAX_NODES, MAX_TIME};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos};

/// How long an unresponsive app can hold up one question, in milliseconds.
const TIMEOUT_MS: u32 = 400;

/// The most characters read out of a field: enough to see a paste land.
const TEXT_LIMIT: i32 = 200_000;

thread_local! {
    static AUTOMATION: Option<IUIAutomation> = {
        super::com();
        // SAFETY: a plain COM creation; the interface lives with the thread.
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()
    };
}

/// Runs `ask` with the automation of this thread, giving apps `timeout` ms.
fn with_timeout<T>(timeout: u32, ask: impl FnOnce(&IUIAutomation) -> Option<T>) -> Option<T> {
    AUTOMATION.with(|automation| {
        let automation = automation.as_ref()?;
        if let Ok(limits) = automation.cast::<IUIAutomation2>() {
            // SAFETY: plain setters on a live interface.
            unsafe {
                let _ = limits.SetConnectionTimeout(timeout);
                let _ = limits.SetTransactionTimeout(timeout);
            }
        }
        ask(automation)
    })
}

fn focused() -> Option<IUIAutomationElement> {
    // SAFETY: a plain query.
    with_timeout(TIMEOUT_MS, |automation| unsafe { automation.GetFocusedElement() }.ok())
}

fn pattern<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: asks the element for one of its patterns; absent is an error.
    unsafe { element.GetCurrentPatternAs(id) }.ok()
}

/// The Accessibility name of a control type. A bare window, pane or custom
/// control gives none: editors that draw themselves look exactly like that,
/// and a paste wrongly refused loses the user's words.
fn role_of(kind: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    #[allow(non_upper_case_globals)]
    let role = match kind {
        UIA_ButtonControlTypeId => "AXButton",
        UIA_SplitButtonControlTypeId => "AXMenuButton",
        UIA_CheckBoxControlTypeId => "AXCheckBox",
        UIA_RadioButtonControlTypeId => "AXRadioButton",
        UIA_ComboBoxControlTypeId => "AXComboBox",
        UIA_EditControlTypeId => "AXTextField",
        UIA_DocumentControlTypeId => "AXTextArea",
        UIA_HyperlinkControlTypeId => "AXLink",
        UIA_ImageControlTypeId => "AXImage",
        UIA_ListControlTypeId => "AXList",
        UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId => "AXRow",
        UIA_DataItemControlTypeId => "AXCell",
        UIA_TreeControlTypeId => "AXOutline",
        UIA_TableControlTypeId | UIA_DataGridControlTypeId => "AXTable",
        UIA_MenuBarControlTypeId | UIA_MenuControlTypeId => "AXMenuBar",
        UIA_MenuItemControlTypeId => "AXMenuItem",
        UIA_TabControlTypeId => "AXTabGroup",
        UIA_TabItemControlTypeId => "AXTab",
        UIA_TextControlTypeId => "AXStaticText",
        UIA_SliderControlTypeId => "AXSlider",
        UIA_ToolBarControlTypeId => "AXToolbar",
        _ => return None,
    };
    Some(role)
}

/// [`role_of`] for what has the focus. A focused spreadsheet cell takes text
/// though it is no text field, so it is not reported as a plain cell.
fn focus_role(kind: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    role_of(kind).filter(|role| *role != "AXCell")
}

/// Always `true`: Windows asks for no permission.
pub fn prompt_for_accessibility() -> bool {
    true
}

/// The title of the window in front, if it is the one of process `pid`.
pub fn focused_window_title(pid: i32) -> Option<String> {
    crate::workspace::frontmost_app().filter(|app| app.pid == pid).and_then(|app| app.window_title)
}

/// The text selected in the focused element, if it exposes it.
pub fn selected_text(_frontmost_pid: Option<i32>) -> Option<String> {
    let text: IUIAutomationTextPattern = pattern(&focused()?, UIA_TextPatternId)?;
    // SAFETY: plain queries over live ranges.
    unsafe {
        let ranges = text.GetSelection().ok()?;
        let parts: Vec<String> = (0..ranges.Length().ok()?)
            .filter_map(|i| ranges.GetElement(i).ok()?.GetText(-1).ok().map(|part| part.to_string()))
            .collect();
        Some(parts.join("\n")).filter(|selected| !selected.is_empty())
    }
}

/// Whether the focus is on a password field.
pub(crate) fn password_focused() -> bool {
    // SAFETY: a plain query.
    focused().is_some_and(|element| unsafe { element.CurrentIsPassword() }.is_ok_and(|yes| yes.as_bool()))
}

/// A page with no field focused is reported as a read-only document whose
/// "value" is its address.
fn is_bare_page(read_only: bool, value: &str) -> bool {
    read_only
        && value.split_once(':').is_some_and(|(scheme, _)| scheme.len() > 1 && !scheme.contains(char::is_whitespace))
}

/// What a field holds. Some rich editors have a value that is always empty, so
/// an empty one is checked against the text; a field that is just empty stays
/// `Some("")`, which is a place to type, unlike `None`.
fn contents(value: Option<String>, whole: impl FnOnce() -> Option<String>) -> Option<String> {
    match value {
        Some(value) if !value.is_empty() => Some(value),
        empty => whole().or(empty),
    }
}

/// The focused element of whatever app is in front, read for a paste.
pub fn focused_text(_frontmost_pid: Option<i32>) -> Option<FocusText> {
    let element = focused()?;
    // A terminal's screen is text that changes by itself, and calls itself
    // plain text: it takes a paste, but its contents prove nothing.
    if crate::workspace::terminal_in_front() {
        return Some(FocusText { value: None, has_cursor: true, role: Some("AXTextArea".to_string()) });
    }
    // SAFETY: plain queries on live elements and patterns.
    unsafe {
        let role = focus_role(element.CurrentControlType().ok()?);
        let value: Option<IUIAutomationValuePattern> = pattern(&element, UIA_ValuePatternId);
        let read_only = value.as_ref().and_then(|v| v.CurrentIsReadOnly().ok()).is_some_and(|yes| yes.as_bool());
        let value = value.and_then(|v| v.CurrentValue().ok()).map(|v| v.to_string());
        if value.as_deref().is_some_and(|value| is_bare_page(read_only, value)) {
            return Some(FocusText { value: None, has_cursor: false, role: Some("AXWebArea".to_string()) });
        }
        let text: Option<IUIAutomationTextPattern> = pattern(&element, UIA_TextPatternId);
        let whole = || text.as_ref()?.DocumentRange().ok()?.GetText(TEXT_LIMIT).ok().map(|t| t.to_string());
        Some(FocusText { value: contents(value, whole), has_cursor: text.is_some(), role: role.map(str::to_string) })
    }
}

/// What a control in the window in front is called, by what to do with it.
struct Seen {
    element: IUIAutomationElement,
    role: &'static str,
    labels: Vec<String>,
}

/// The controls of the window in front that `want` asks for, with the labels
/// they carry, read in one go: asking one by one takes seconds.
fn controls(want: Want) -> Option<Vec<Seen>> {
    with_timeout(MAX_TIME.as_millis() as u32, |automation| {
        // SAFETY: plain COM calls; the elements returned carry the cached
        // properties the request below asks for.
        unsafe {
            let window = automation.ElementFromHandle(GetForegroundWindow()).ok()?;
            let cache = automation.CreateCacheRequest().ok()?;
            for property in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_HelpTextPropertyId,
                UIA_ValueValuePropertyId,
                UIA_IsPasswordPropertyId,
            ] {
                cache.AddProperty(property).ok()?;
            }
            cache.AddPattern(UIA_ValuePatternId).ok()?;
            let visible = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false)).ok()?;
            let condition = automation.CreateAndCondition(&visible, &automation.ControlViewCondition().ok()?).ok()?;
            let found = window.FindAllBuildCache(TreeScope_Descendants, &condition, &cache).ok()?;
            let count = found.Length().ok()?.min(MAX_NODES as i32);
            let controls = (0..count)
                .filter_map(|i| {
                    let element = found.GetElement(i).ok()?;
                    let kind = element.CachedControlType().ok()?;
                    let role = role_of(kind).unwrap_or("AXGroup");
                    // A document is the page itself, not a field in it.
                    if !role_fits(want, role, None) || (want == Want::Field && kind == UIA_DocumentControlTypeId) {
                        return None;
                    }
                    let mut labels: Vec<BSTR> =
                        [element.CachedName(), element.CachedHelpText()].into_iter().filter_map(|l| l.ok()).collect();
                    if !element.CachedIsPassword().is_ok_and(|yes| yes.as_bool()) {
                        let value = element.GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId);
                        labels.extend(value.and_then(|v| v.CachedValue()));
                    }
                    let labels = labels.into_iter().map(|l| l.to_string()).filter(|l| !l.is_empty()).collect();
                    Some(Seen { element, role, labels })
                })
                .collect();
            Some(controls)
        }
    })
}

/// Looks in the window in front (of the app `pid`) for the element whose label
/// best matches any of `labels` ("search", "buscar").
///
/// # Errors
/// [`MacosError::UiNotAllowed`] if Windows will not show the window's controls
/// (a program running as administrator).
pub fn find(pid: i32, labels: &[&str], want: Want) -> Result<Option<Target>, MacosError> {
    if crate::workspace::foreground_pid() != Some(pid as u32) {
        return Ok(None);
    }
    let wanted: Vec<Vec<String>> = labels.iter().map(|l| words(l)).filter(|w| !w.is_empty()).collect();
    let mut best: Option<(u32, Target)> = None;
    for seen in controls(want).ok_or(MacosError::UiNotAllowed)? {
        for label in seen.labels {
            let points = wanted.iter().filter_map(|w| score(w, &label)).max();
            if let Some(points) = points.filter(|p| best.as_ref().is_none_or(|(b, _)| p > b)) {
                best = Some((points, Target { element: seen.element.clone(), role: seen.role.to_string(), label }));
            }
        }
    }
    Ok(best.map(|(_, target)| target))
}

/// Presses the play button of the page Spotify is showing — "Reproducir Chill"
/// — and not the player's own, which would resume what was playing before.
pub(crate) fn press_play_of_spotify() -> bool {
    let spotify = crate::workspace::frontmost_app()
        .and_then(|app| app.bundle_identifier)
        .is_some_and(|id| id.to_lowercase().contains("spotify"));
    if !spotify {
        return false;
    }
    let page_button = |label: &str| {
        let label = words(label);
        label.len() > 1 && matches!(label[0].as_str(), "reproducir" | "play")
    };
    controls(Want::Pressable)
        .unwrap_or_default()
        .into_iter()
        .filter(|seen| seen.role == "AXButton")
        .find_map(|seen| {
            let label = seen.labels.iter().find(|l| page_button(l))?.clone();
            Some(Target { element: seen.element, role: seen.role.to_string(), label })
        })
        .is_some_and(|target| press(&target).is_ok())
}

/// Presses `target`, as a click would.
///
/// # Errors
/// [`MacosError::UiActionFailed`] if the element does not take the press.
pub fn press(target: &Target) -> Result<(), MacosError> {
    let element = &target.element;
    // SAFETY: plain calls on live patterns.
    let done = unsafe {
        pattern::<IUIAutomationInvokePattern>(element, UIA_InvokePatternId)
            .map(|p| p.Invoke())
            .or_else(|| pattern::<IUIAutomationTogglePattern>(element, UIA_TogglePatternId).map(|p| p.Toggle()))
            .or_else(|| {
                pattern::<IUIAutomationSelectionItemPattern>(element, UIA_SelectionItemPatternId).map(|p| p.Select())
            })
            .or_else(|| {
                pattern::<IUIAutomationExpandCollapsePattern>(element, UIA_ExpandCollapsePatternId).map(|p| p.Expand())
            })
            .is_some_and(|result| result.is_ok())
    };
    if done || click(element).is_some() {
        Ok(())
    } else {
        Err(MacosError::UiActionFailed(target.label.clone()))
    }
}

/// A real click in the middle of `element`, for what has no action of its own
/// (a clickable text or picture); the pointer goes back to where it was.
fn click(element: &IUIAutomationElement) -> Option<()> {
    let button = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
    };
    let mut at = POINT::default();
    let mut before = POINT::default();
    // SAFETY: live out-parameters, and fully initialised input events.
    unsafe {
        element.GetClickablePoint(&mut at).ok()?.as_bool().then_some(())?;
        GetCursorPos(&mut before).ok()?;
        SetCursorPos(at.x, at.y).ok()?;
        let events = [button(MOUSEEVENTF_LEFTDOWN), button(MOUSEEVENTF_LEFTUP)];
        let sent = SendInput(&events, std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let _ = SetCursorPos(before.x, before.y);
        (sent == 2).then_some(())
    }
}

/// Moves the keyboard focus to `target`.
///
/// # Errors
/// [`MacosError::UiActionFailed`] if the element does not take focus.
pub fn focus(target: &Target) -> Result<(), MacosError> {
    // SAFETY: a plain call on a live element.
    unsafe { target.element.SetFocus() }.map_err(|_| MacosError::UiActionFailed(target.label.clone()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn a_page_with_nothing_focused_is_told_from_a_read_only_text() {
        assert!(is_bare_page(true, "https://github.com/"));
        assert!(is_bare_page(true, "about:blank"));
        assert!(!is_bare_page(false, "https://github.com/"), "an address typed in a field is text");
        assert!(!is_bare_page(true, "Nota: solo lectura"[5..].trim()));
        assert!(!is_bare_page(true, "C:\\notas.txt"));
    }

    #[test]
    fn an_empty_field_is_not_mistaken_for_no_field() {
        assert_eq!(contents(Some(String::new()), || None).as_deref(), Some(""));
        assert_eq!(contents(Some(String::new()), || Some("hola".into())).as_deref(), Some("hola"));
        assert_eq!(contents(Some("a".into()), || None).as_deref(), Some("a"));
        assert_eq!(contents(None, || None), None);
    }

    #[test]
    fn a_spreadsheet_cell_takes_text_and_a_list_row_does_not() {
        assert_eq!(focus_role(UIA_DataItemControlTypeId), None);
        assert_eq!(focus_role(UIA_ListItemControlTypeId), Some("AXRow"));
    }

    #[test]
    #[ignore = "prints what has the focus, to check it against a real window"]
    fn show_what_has_the_focus() {
        eprintln!("{:?} {:?}", focused_text(None), crate::ax::text_target_focused(None));
    }

    #[test]
    fn whatever_has_the_focus_can_be_asked_about_without_failing() {
        let _ = (focused_text(None), selected_text(None), password_focused());
    }
}
