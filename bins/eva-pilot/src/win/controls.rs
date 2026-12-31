//! What the app itself says is in its window, through UI Automation.

use super::com;
use crate::scene::{Element, Kind, Rect};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowThreadProcessId, IsWindowVisible};

/// The most elements read from one window.
const MAX_NODES: i32 = 3_000;
/// How long an app that does not answer can hold this up, in milliseconds.
const TIMEOUT_MS: u32 = 2_500;

fn kind_of(id: UIA_CONTROLTYPE_ID, writable: bool) -> Option<Kind> {
    #[allow(non_upper_case_globals)]
    Some(match id {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => Kind::Button,
        UIA_HyperlinkControlTypeId => Kind::Link,
        UIA_CheckBoxControlTypeId | UIA_RadioButtonControlTypeId => Kind::Check,
        UIA_EditControlTypeId => Kind::Field,
        UIA_DocumentControlTypeId if writable => Kind::Field,
        UIA_ComboBoxControlTypeId => {
            if writable {
                Kind::Field
            } else {
                Kind::Button
            }
        }
        UIA_MenuItemControlTypeId => Kind::Menu,
        UIA_TabItemControlTypeId => Kind::Tab,
        UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId => Kind::Item,
        UIA_TextControlTypeId => Kind::Text,
        _ => return None,
    })
}

/// The menus and drop-downs `window` has open: windows of their own.
fn popups(window: HWND) -> Vec<HWND> {
    unsafe extern "system" fn collect(found: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole enumeration.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        // SAFETY: a plain query.
        if unsafe { IsWindowVisible(found) }.as_bool() {
            list.push(found);
        }
        true.into()
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during this call, with the pointer given.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        let _ = EnumThreadWindows(thread, Some(collect), LPARAM((&raw mut list) as isize));
    }
    // In front-to-back order: only what is in front of the window is a popup of it.
    let ahead = list.iter().position(|w| *w == window).unwrap_or(0);
    list.truncate(ahead.min(4));
    list
}

/// The controls of `window` and of its open menus.
pub(super) fn read(window: HWND) -> windows::core::Result<Vec<Element>> {
    com();
    // SAFETY: plain COM calls; every element carries the cached properties
    // asked for in the request.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(limits) = windows::core::Interface::cast::<IUIAutomation2>(&automation) {
            let _ = limits.SetConnectionTimeout(TIMEOUT_MS);
            let _ = limits.SetTransactionTimeout(TIMEOUT_MS);
        }
        let cache = automation.CreateCacheRequest()?;
        for property in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_HelpTextPropertyId,
            UIA_ValueValuePropertyId,
            UIA_ValueIsReadOnlyPropertyId,
            UIA_ToggleToggleStatePropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
        ] {
            cache.AddProperty(property)?;
        }
        for pattern in [UIA_ValuePatternId, UIA_TogglePatternId, UIA_SelectionItemPatternId] {
            cache.AddPattern(pattern)?;
        }
        let visible = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let condition = automation.CreateAndCondition(&visible, &automation.ControlViewCondition()?)?;

        let mut out = Vec::new();
        for (at, root) in popups(window).into_iter().chain([window]).enumerate() {
            let element = match automation.ElementFromHandle(root) {
                Ok(element) => element,
                Err(error) if root == window => return Err(error),
                Err(_) => continue,
            };
            let _ = at;
            let found = element.FindAllBuildCache(TreeScope_Descendants, &condition, &cache)?;
            for i in 0..found.Length()?.min(MAX_NODES) {
                if let Some(element) = found.GetElement(i).ok().and_then(|e| describe(&e)) {
                    out.push(element);
                }
            }
        }
        Ok(out)
    }
}

/// Reads one element out of the cache.
unsafe fn describe(e: &IUIAutomationElement) -> Option<Element> {
    // SAFETY: only cached properties and patterns, all asked for in `read`.
    unsafe {
        let password = e.CachedIsPassword().is_ok_and(|yes| yes.as_bool());
        let value = e.GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok();
        let writable = value.as_ref().is_some_and(|v| v.CachedIsReadOnly().is_ok_and(|yes| !yes.as_bool()));
        let kind = kind_of(e.CachedControlType().ok()?, writable)?;
        let r = e.CachedBoundingRectangle().ok()?;
        let mut name = e.CachedName().map(|n| n.to_string()).unwrap_or_default();
        if name.trim().is_empty() {
            name = e.CachedHelpText().map(|n| n.to_string()).unwrap_or_default();
        }
        let state = || {
            let toggled = e
                .GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .and_then(|t| t.CachedToggleState())
                .ok()
                .map(|s| if s == ToggleState_On { "marcada" } else { "sin marcar" });
            let selected = || {
                e.GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                    .and_then(|s| s.CachedIsSelected())
                    .is_ok_and(|yes| yes.as_bool())
                    .then_some("seleccionado")
            };
            toggled.or_else(selected).map(str::to_string)
        };
        let value = if password {
            String::new()
        } else {
            value
                .and_then(|v| v.CachedValue().ok())
                .map(|v| v.to_string())
                .filter(|v| !v.is_empty())
                .or_else(state)
                .unwrap_or_default()
        };
        Some(Element {
            kind,
            name,
            value,
            rect: Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top },
            enabled: e.CachedIsEnabled().is_ok_and(|yes| yes.as_bool()),
            focused: e.CachedHasKeyboardFocus().is_ok_and(|yes| yes.as_bool()),
            password,
            from_picture: false,
        })
    }
}
