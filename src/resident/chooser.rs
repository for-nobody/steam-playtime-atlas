//! Opt-in Win32 choice before the default launch acquires a writer.
use super::instance::{Request, Response, Scope};
use super::{Issue, scheduler, tray};
use crate::storage::schema::locale::{preference, text, windows};
use std::{ffi::c_void, path::Path, ptr::null_mut, time::Duration};

type Handle = *mut c_void;
const APP: u16 = 1; // IDOK is also the dialog manager's default Enter action.
const CANCEL: u16 = 2; // IDCANCEL handles Escape.
const OFFLINE: u16 = 3;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    App,
    Offline,
    Cancel,
}

pub(crate) fn ask(parent: &Path) -> Result<bool, Issue> {
    decide(parent, dialog, tray::open_uri)
}

/// The only true result transfers control to the regular foreground path.
/// Drop the chooser lock before starting a potentially long-lived foreground.
pub(crate) fn decide(
    parent: &Path,
    prompt: impl FnOnce(usize, bool) -> Result<Choice, Issue>,
    open: impl FnOnce(&str) -> bool,
) -> Result<bool, Issue> {
    let scope = Scope::open(parent).map_err(|_| Issue::Access)?;
    let Some(_lock) = scope.chooser_lock().map_err(|_| Issue::Access)? else {
        return Ok(false);
    };
    let paused = scope.forward(Request::Status, scheduler::request_id()?, Duration::ZERO)
        == Ok(Response::Paused);
    match prompt(windows(preference(parent)), paused)? {
        Choice::Cancel => Ok(false),
        Choice::App => Ok(true),
        Choice::Offline => {
            // This validated file opener has no rebuild or sync fallback.
            crate::report::publish::open_with(parent, false, open)?;
            Ok(false)
        }
    }
}

// DLGTEMPLATE and DLGITEMTEMPLATE, expressed as WORDs, with DWORD-aligned
// items. Dialog units and native controls follow the system font and colours.
fn template(language: usize, paused: bool) -> Vec<u32> {
    let msg = |key| text(language, key).encode_utf16().chain([0]);
    // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_CENTER | DS_SHELLFONT
    let mut words: Vec<u16> = vec![0x08c8, 0x80c8, 0, 0, 5, 0, 0, 260, 142, 0, 0];
    words.extend(msg("chooser.title"));
    words.push(9);
    words.extend("MS Shell Dlg 2".encode_utf16().chain([0]));
    for (id, rect, key) in [
        (APP, [10, 10, 240, 22], "chooser.app"),
        (
            u16::MAX,
            [12, 35, 236, 24],
            if paused {
                "chooser.paused"
            } else {
                "chooser.description"
            },
        ),
        (OFFLINE, [10, 61, 240, 22], "tray.view"),
        (u16::MAX, [12, 86, 236, 24], "chooser.snapshot"),
        (CANCEL, [178, 112, 72, 20], "ui.Cancel"),
    ] {
        if !words.len().is_multiple_of(2) {
            words.push(0);
        }
        let (style, class) = if id == u16::MAX {
            (0x5000, 0x82) // STATIC
        } else {
            (0x5001, 0x80) // tab-stop BUTTON
        };
        words.extend([u16::from(id == APP), style, 0, 0]);
        words.extend(rect);
        words.extend([id, 0xffff, class]);
        words.extend(msg(key));
        words.push(0);
    }
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u32::from(p[0]) | (u32::from(p[1]) << 16))
        .collect()
}

fn command(message: u32, w: usize) -> Option<u16> {
    match message {
        0x0010 => Some(CANCEL), // WM_CLOSE
        0x0111 if w >> 16 == 0 && matches!(w as u16, APP | OFFLINE | CANCEL) => Some(w as u16),
        _ => None,
    }
}

unsafe extern "system" fn dialog_proc(window: Handle, message: u32, w: usize, _l: isize) -> isize {
    if message == 0x0110 {
        return 1;
    } // Default focus on the first tab stop.
    if let Some(id) = command(message, w) {
        // SAFETY: window is the live modal dialog passed by Windows.
        unsafe {
            EndDialog(window, id as isize);
        }
        return 1;
    }
    0
}

fn dialog(language: usize, paused: bool) -> Result<Choice, Issue> {
    let dialog = template(language, paused);
    // SAFETY: DWORD aligned, NUL-terminated static labels and the template
    // remain valid until this synchronous modal call returns.
    match unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(std::ptr::null()),
            dialog.as_ptr(),
            null_mut(),
            dialog_proc,
            0,
        )
    } {
        1 => Ok(Choice::App),
        2 => Ok(Choice::Cancel),
        3 => Ok(Choice::Offline),
        _ => Err(Issue::Startup),
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DialogBoxIndirectParamW(
        module: Handle,
        template: *const u32,
        owner: Handle,
        callback: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
        parameter: isize,
    ) -> isize;
    fn EndDialog(window: Handle, value: isize) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m11g_dialog_layout_and_keys() {
        for language in 0..4 {
            for paused in [false, true] {
                let words = template(language, paused)
                    .into_iter()
                    .flat_map(|n| [n as u16, (n >> 16) as u16])
                    .collect::<Vec<_>>();
                assert_eq!(words[4], 5);
                let mut cursor = 11;
                let string = |cursor: &mut usize| {
                    let first = *cursor;
                    while words[*cursor] != 0 {
                        *cursor += 1;
                    }
                    *cursor += 1;
                    String::from_utf16(&words[first..*cursor - 1]).unwrap()
                };
                assert_eq!(string(&mut cursor), text(language, "chooser.title"));
                assert_eq!(words[cursor], 9);
                cursor += 1;
                assert_eq!(string(&mut cursor), "MS Shell Dlg 2");
                let mut buttons = Vec::new();
                let mut bottom = 0;
                for i in 0..5 {
                    cursor += cursor % 2;
                    let item = &words[cursor..cursor + 11];
                    assert_eq!(item[9], 0xffff);
                    assert!(matches!(item[10], 0x80 | 0x82));
                    let button = item[10] == 0x80;
                    assert_eq!(item[0], u16::from(i == 0));
                    assert_eq!(item[1] & 1 != 0, button);
                    assert!(item[4] + item[6] <= words[7] && item[5] >= bottom);
                    bottom = item[5] + item[7];
                    if button {
                        buttons.push(item[8]);
                    }
                    cursor += 11;
                    let label = string(&mut cursor);
                    assert!(!label.is_empty() && label != "This message is unavailable.");
                    if i == 1 {
                        assert_eq!(
                            label,
                            text(
                                language,
                                if paused {
                                    "chooser.paused"
                                } else {
                                    "chooser.description"
                                }
                            )
                        );
                    }
                    assert_eq!(words[cursor], 0);
                    cursor += 1;
                }
                assert!(bottom <= words[8] && words.len() - cursor < 2);
                assert_eq!(buttons, [APP, OFFLINE, CANCEL]);
            }
        }
        assert_eq!(command(0x111, 1), Some(APP));
        assert_eq!(command(0x111, 2), Some(CANCEL));
        assert_eq!(command(0x111, 3), Some(OFFLINE));
        assert_eq!(command(0x10, 0), Some(CANCEL));
        assert_eq!(command(0x111, 0x10001), None);
        assert_eq!(command(0x110, 0), None);
    }
}
