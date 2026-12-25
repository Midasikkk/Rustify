//! The icon near the clock. It is there only while the window is put away.
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

pub const TRAY: u32 = WM_APP + 4; // something was done with the icon
pub const SHOW: u32 = WM_APP + 5; // another start of the program wants to see the window; the answer is 1

/// Cuts words to the room that Windows has for them, with a zero at the end, and never in the middle of a letter.
fn put<const N: usize>(words: &str) -> [u16; N] {
    let mut room = [0; N];
    let mut at = 0;
    for letter in words.chars() {
        let mut two = [0; 2];
        let units = letter.encode_utf16(&mut two);
        if at + units.len() >= N { break; }
        room[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    room
}

fn about(window: HWND) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() } }

/// Puts the icon there, or only changes its words if it is there already. `news` is told in a balloon.
pub fn show(window: HWND, words: &str, news: Option<&str>) -> bool {
    let mut data = about(window);
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let small = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED);
        (data.uFlags, data.uCallbackMessage, data.hIcon, data.szTip) = (NIF_MESSAGE | NIF_ICON | NIF_TIP, TRAY, HICON(small.unwrap_or_default().0), put(words));
        if let Some(news) = news {
            data.uFlags |= NIF_INFO;
            (data.szInfoTitle, data.szInfo, data.dwInfoFlags) = (put("Rustify"), put(news), NIIF_NOSOUND);
        }
        Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() || Shell_NotifyIconW(NIM_ADD, &data).as_bool()
    }
}
pub fn hide(window: HWND) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &about(window)); } }

/// The menu at the mouse; gives the number of the line that was chosen. An empty line divides. It runs until it is closed, so nothing of the client may be held meanwhile.
pub fn menu(window: HWND, lines: &[&str]) -> Option<usize> {
    unsafe {
        // the menu is as dark as Windows is: this has no name, only a number
        if let Ok(library) = LoadLibraryW(w!("uxtheme.dll")) && let Some(prefer) = GetProcAddress(library, PCSTR(135 as _)) { std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i32) -> i32>(prefer)(1); }
        let menu = CreatePopupMenu().ok()?;
        for (n, words) in lines.iter().enumerate() {
            let _ = if words.is_empty() { AppendMenuW(menu, MF_SEPARATOR, 0, None) } else { AppendMenuW(menu, MF_STRING, n + 1, &HSTRING::from(words.replace('&', "&&"))) };
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(window); // else a press beside it does not close it
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = DestroyMenu(menu);
        (chosen.0 as usize).checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_cut_between_letters() {
        assert_eq!(put::<4>("abcdef"), [97, 98, 99, 0]);
        assert_eq!(put::<4>("ab😀"), [97, 98, 0, 0]);
        assert_eq!(put::<4>("a"), [97, 0, 0, 0]);
    }
}
