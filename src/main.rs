#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[macro_use]
mod words;
mod account;
mod app;
mod assets;
mod backdrop;
mod course;
mod carry;
mod cuts;
mod discord;
mod disk;
mod draw;
mod dust;
mod fall;
mod friends;
mod listen;
mod lyrics;
mod mixes;
mod model;
mod motion;
mod order;
mod own;
mod panel;
mod pictures;
mod pulse;
mod setup;
mod sky_layer;
mod soloist;
mod stats;
mod stage;
mod store;
mod surface;
mod system;
mod theme;
mod thumbs;
mod tray;
mod under;
mod update;
mod ui;
mod verses;
mod web_api;
mod window;
mod work;

use app::App;
use model::Action;
use std::cell::RefCell;
use window::Hit;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, SetCurrentProcessExplicitAppUserModelID};
use windows::core::{HSTRING, Result};

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }
/// Windows sometimes calls the window again while it is still at work: then there is no answer.
fn with<T>(run: impl FnOnce(&mut App) -> T) -> Option<T> { APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(run)) }

/// One client at a time: a second start shows the window of the first one. If that one is just closing, the start waits for its end.
fn only_one() -> bool {
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{}", system::name()))) else { return true };
        for _ in 0..125 {
            if matches!(WaitForSingleObject(mutex, 200), WAIT_OBJECT_0 | WAIT_ABANDONED) { return true; } // it is held until the end of the program
            if let Ok(first) = FindWindowW(&HSTRING::from(system::name()), None) {
                // it can be put away to the tray; one that is just closing does not answer
                let mut there = 0;
                SendMessageTimeoutW(first, tray::SHOW, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut there));
                if there != 1 && !IsWindowVisible(first).as_bool() { continue; }
                if IsIconic(first).as_bool() { let _ = ShowWindow(first, SW_RESTORE); }
                let _ = SetForegroundWindow(first);
                return false;
            }
        }
        false
    }
}

fn point(b: LPARAM) -> POINT { POINT { x: b.0 as i16 as i32, y: (b.0 >> 16) as i16 as i32 } }
fn down(key: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(key.0 as i32) < 0 } }

unsafe extern "system" fn procedure(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    const DONE: LRESULT = LRESULT(0);
    unsafe {
        let usual = || DefWindowProcW(window, message, a, b);
        let at = point(b); // where the mouse is, for its messages
        match message {
            WM_NCCALCSIZE if a.0 != 0 => { window::whole_window(window, &mut (*(b.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0]); DONE }
            WM_NCHITTEST => {
                let mut at = point(b);
                let _ = ScreenToClient(window, &mut at);
                let button = with(|app| app.at(at.x as f32 / app.scale(), at.y as f32 / app.scale())).flatten();
                if with(|app| app.state.strip) == Some(true) { return LRESULT(if button.is_some() { HTCLIENT } else { HTCAPTION } as isize); }
                if button == Some(Action::Maximize) { return LRESULT(HTMAXBUTTON as isize); } // Windows shows its layouts there
                LRESULT(match window::hit_test(at.x, at.y, window::client_size(window), GetDpiForWindow(window), button.is_some()) {
                    Hit::Client => HTCLIENT, Hit::Caption => HTCAPTION,
                    Hit::Left => HTLEFT, Hit::Right => HTRIGHT, Hit::Top => HTTOP, Hit::Bottom => HTBOTTOM,
                    Hit::TopLeft => HTTOPLEFT, Hit::TopRight => HTTOPRIGHT, Hit::BottomLeft => HTBOTTOMLEFT, Hit::BottomRight => HTBOTTOMRIGHT,
                } as isize)
            }
            WM_WINDOWPOSCHANGED | WM_DISPLAYCHANGE | WM_DPICHANGED | work::PLACE => {
                if message == WM_DPICHANGED { let r = *(b.0 as *const RECT); let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
                // the client may be busy with the very press that has changed the window: then a little later
                if with(|app| { let _ = app.place(); app.set_timer(); }).is_none() { let _ = PostMessageW(Some(window), work::PLACE, WPARAM(0), LPARAM(0)); }
                usual()
            }
            WM_GETMINMAXINFO => {
                if let Some((scale, mini, strip)) = with(|app| (app.scale(), app.state.mini || app.beside.is_some(), app.state.strip)).filter(|_| with(|app| app.state.install.is_none()) == Some(true)) { (*(b.0 as *mut MINMAXINFO)).ptMinTrackSize = if strip { POINT { x: 100, y: 40 } } else { POINT { x: (if mini { 340.0 } else { 800.0 } * scale) as i32, y: (440.0 * scale) as i32 } }; }
                DONE
            }
            WM_MOVING => { with(|app| if app.state.strip { let place = &mut *(b.0 as *mut RECT); *place = window::snap(*place, window::screen_of(window, true), 24); }); LRESULT(1) }
            WM_EXITSIZEMOVE => { with(|app| app.keep_strip()); DONE }
            WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP if with(|app| app.state.strip) == Some(true) => { if message == WM_NCLBUTTONDBLCLK { with(|app| app.act(Action::Mini)); } DONE }
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                let mut at = point(b);
                let outside = message == WM_NCMOUSEMOVE;
                if outside { let _ = ScreenToClient(window, &mut at); }
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: if outside { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE }, hwndTrack: window, dwHoverTime: 0 });
                with(|app| app.mouse(at.x as f32, at.y as f32));
                if outside { usual() } else { DONE }
            }
            WM_SETCURSOR if b.0 as u32 & 0xffff == HTCLIENT => {
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                let _ = ScreenToClient(window, &mut at);
                let shape = match with(|app| app.at(at.x as f32 / app.scale(), at.y as f32 / app.scale())).flatten() {
                    // the buttons of the window have an arrow everywhere in Windows, a row is played by a double click
                    None | Some(Action::Nothing | Action::CloseMenu | Action::Behind | Action::Row(_) | Action::Columns | Action::Minimize | Action::Maximize | Action::Close) => IDC_ARROW,
                    Some(Action::Focus(_)) => IDC_IBEAM,
                    Some(Action::MovePick) => IDC_SIZEALL,
                    Some(Action::Wave) if with(|app| { app.mouse(at.x as f32, at.y as f32); app.near_end() }).flatten().is_some() => IDC_SIZEWE,
                    Some(Action::Open(uri)) if uri.is_empty() => IDC_ARROW,
                    _ => IDC_HAND,
                };
                if let Ok(cursor) = LoadCursorW(None, shape) { SetCursor(Some(cursor)); }
                LRESULT(1)
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE if cfg!(feature = "demo") && std::env::var_os("RUSTIFY_HOLD").is_some() => DONE, // the real mouse is never over a test copy
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => { with(|app| if app.state.carry.is_none() { app.mouse(-1.0, -1.0) }); DONE }
            WM_LBUTTONDOWN => { SetCapture(window); with(|app| { app.mouse(at.x as f32, at.y as f32); app.press() }); DONE }
            WM_LBUTTONDBLCLK => { SetCapture(window); with(|app| { app.mouse(at.x as f32, at.y as f32); app.double() }); DONE }
            WM_LBUTTONUP => { with(|app| { app.mouse(at.x as f32, at.y as f32); app.release() }); let _ = ReleaseCapture(); DONE }
            WM_RBUTTONDOWN => { SetCapture(window); with(|app| { app.mouse(at.x as f32, at.y as f32); app.right_press() }); DONE }
            WM_RBUTTONUP => { let _ = ReleaseCapture(); with(|app| { app.mouse(at.x as f32, at.y as f32); app.right_click() }); DONE }
            WM_XBUTTONUP => { let back = a.0 >> 16 & 0xffff == 1; with(|app| app.act(if back { Action::Back } else { Action::Forward })); LRESULT(1) }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if a.0 as u32 == HTMAXBUTTON => DONE,
            WM_NCLBUTTONUP if a.0 as u32 == HTMAXBUTTON => { let _ = ShowWindow(window, if IsZoomed(window).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); DONE }
            WM_DROPFILES => {
                let files = HDROP(a.0 as _);
                let paths = (0..DragQueryFileW(files, u32::MAX, None)).map(|n| { let mut name = vec![0; DragQueryFileW(files, n, None) as usize + 1]; DragQueryFileW(files, n, Some(&mut name)); name.pop(); std::path::PathBuf::from(String::from_utf16_lossy(&name)) }).collect();
                DragFinish(files);
                with(|app| app.dropped(paths));
                DONE
            }
            WM_MOUSEWHEEL => { let steps = (a.0 >> 16) as i16 as f32 / 120.0; with(|app| app.wheel(steps)); DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (control, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
                if with(|app| app.catch(a.0 as u32, control, shift, alt)) == Some(true) { return DONE; }
                if alt && a.0 as u8 == b'S' { with(|app| app.mark_cut()); return DONE; }
                if alt { if let Some(action) = match VIRTUAL_KEY(a.0 as u16) { VK_LEFT => Some(Action::Back), VK_RIGHT => Some(Action::Forward), _ => None } { with(|app| app.act(action)); return DONE; } return usual(); }
                if with(|app| app.key(a.0 as u32, control, shift)) == Some(true) { DONE } else { usual() }
            }
            WM_SYSCHAR if a.0 != VK_SPACE.0 as usize => DONE, // else Windows beeps at Alt+S
            WM_CHAR => { with(|app| app.letter(a.0 as u16)); DONE }
            WM_TIMER => {
                with(|app| match a.0 {
                    app::SKY => if app.hidden {} else if app.layers.lost() { app.dirty = true } else { let _ = app.layers.sky.fly(&app.layers.composition); let _ = app.layers.commit(); }
                    app::TICK => app.tick(),
                    app::MESSAGE => app.hush(),
                    app::JOIN => app.join(),
                    app::SLOW => app.slow(),
                    app::RETRY => app.retry(),
                    app::LATER => app.later(),
                    app::FRIENDS => app.friends_time(),
                    app::ENDED => app.friend_ended(),
                    app::COVER => { let _ = KillTimer(Some(window), app::COVER); app.dirty = true }
                    app::CARET => app.blink(),
                    app::SING => app.sing(),
                    app::FADED => app.faded(),
                    app::SOFT => app.softer(),
                    app::SLEEP => app.slept(),
                    app::TAKEN => app.tell_removal(),
                    app::LEAP => { let _ = KillTimer(Some(window), app::LEAP); app.tick() }
                    _ => app.search(),
                });
                DONE
            }
            WM_HOTKEY => { with(|app| app.hotkey(a.0)); DONE }
            WM_CAPTURECHANGED => { with(|app| { app.grip = None; app.put_back() }); DONE }
            work::WAKE => { with(|app| app.events()); DONE }
            work::BEAT => { with(|app| app.beat()); DONE }
            WM_CLIPBOARDUPDATE => { with(|app| app.take_copied(true)); DONE }
            WM_SETFOCUS => { with(|app| app.focus()); DONE }
            WM_KILLFOCUS => { with(|app| app.leave()); DONE }
            WM_POWERBROADCAST if a.0 as u32 == PBT_APMRESUMEAUTOMATIC => { SetTimer(Some(window), app::RETRY, 5000, None); LRESULT(1) }
            WM_ERASEBKGND => LRESULT(1),
            tray::SHOW => LRESULT((with(|app| app.appear()) == Some(true)) as isize),
            tray::TRAY => {
                match b.0 as u32 {
                    WM_LBUTTONUP => { with(|app| app.appear()); let _ = SetForegroundWindow(window); }
                    WM_RBUTTONUP => if let Some(lines) = with(|app| app.tray_lines()) {
                        let words: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
                        if let Some(n) = tray::menu(window, &words) { with(|app| app.act(lines[n].1.clone())); if lines[n].1 == Action::Appear { let _ = SetForegroundWindow(window); } }
                    },
                    _ => {}
                }
                DONE
            }
            _ if message == with(|app| app.taskbar).unwrap_or(0) && message != 0 => { with(|app| app.tray_again()); DONE }
            _ if message == with(|app| app.button).unwrap_or(0) && message != 0 => { with(|app| app.on_taskbar()); DONE }
            WM_COMMAND if (a.0 >> 16) as u32 == thumbs::CLICKED => { with(|app| app.act(match a.0 as u32 & 0xffff { thumbs::PREVIOUS => Action::Previous, thumbs::PLAY => Action::PlayPause, _ => Action::Next })); DONE }
            // the cross, Alt+F4 and the menu of the taskbar; WM_CLOSE itself always ends the program
            WM_SYSCOMMAND if a.0 as u32 & 0xfff0 == SC_CLOSE && with(|app| app.vanish()) == Some(true) => DONE,
            WM_CLOSE => {
                let _ = ShowWindow(window, SW_HIDE);
                if let Some(sound) = with(|app| app.end()).flatten() { sound.close(); }
                let _ = DestroyWindow(window);
                DONE
            }
            WM_ENDSESSION if a.0 != 0 => { if let Some(sound) = with(|app| app.end()).flatten() { sound.close(); } DONE }
            WM_DESTROY => { PostQuitMessage(0); DONE }
            _ => usual(),
        }
    }
}

fn main() { if let Err(error) = run() { fall::fell(&format!("{error:?}")); std::process::exit(1); } }

/// The file that was given away was opened: its window asks where to put the program.
fn install() -> Result<()> {
    unsafe {
        let name = HSTRING::from(setup::window_name());
        if let Ok(first) = FindWindowW(&name, None) { let _ = SetForegroundWindow(first); return Ok(()); }
        let _ = SetCurrentProcessExplicitAppUserModelID(&name);
        let grown = |n: i32| n * GetDpiForSystem() as i32 / 96;
        let place = window::clamp_place(RECT { left: 100_000, top: 0, right: 100_000 + grown(720), bottom: grown(600) }, &window::screens());
        let window = window::create(place, Some(procedure), &name)?;
        SetWindowLongPtrW(window, GWL_STYLE, GetWindowLongPtrW(window, GWL_STYLE) & !((WS_MAXIMIZEBOX | WS_THICKFRAME).0 as isize));
        let folder = std::env::temp_dir().join("rustify-setup"); // nothing is written there
        let settings = store::Settings { english: words::english(), ..Default::default() };
        let app = App::new(window, folder.clone(), settings, store::Store { folder }, Some(setup::plan()))?;
        APP.with(|slot| *slot.borrow_mut() = Some(app));
        with(|app| { app.place()?; app.layers.trim(); Ok::<_, windows::core::Error>(()) }).unwrap()?;
        SetTimer(Some(window), app::SKY, sky_layer::RENEW, None);
        let _ = ShowWindow(window, SW_SHOW);
        turn()
    }
}

fn run() -> Result<()> {
    let has = |name: &str| std::env::args().any(|a| a == name);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        words::choose(words::of_windows());
        // the file that was given away: it puts itself on this computer and starts from there
        let Some(folder) = setup::home() else { return install() };
        words::choose(store::Store { folder: folder.join("data") }.settings().english);
        for (word, work) in [("--look", update::look as fn(&std::path::Path)), ("--replace", update::replace), ("--uninstall", setup::remove), ("--fell", fall::tell)] { if has(word) { work(&folder); return Ok(()); } }
        let store = store::Store { folder: folder.join("data") };
        #[cfg(not(feature = "demo"))]
        let demo = None;
        #[cfg(feature = "demo")]
        let demo = if has("--sing") { Some(model::song()) } else if has("--sheet") { Some(model::sheet()) } else if has("--demo") { Some(model::demo()) } else { None };
        let live = demo.is_none();
        let store = if live { store } else { store::Store { folder: std::env::temp_dir().join("rustify-demo") } }; // the demonstration never touches the data of the user
        if live && !only_one() { return Ok(()); }
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(system::name()));
        if live { system::open_log(&folder.join("data/rustify.log")); fall::watch(&folder); } else { system::open_log(&store.folder.join("rustify.log")); }
        if !setup::own(&folder) { let _ = setup::refresh(&folder); setup::looks(&folder); }
        let settings = if live { store.settings() } else { Default::default() };
        words::choose(settings.english || cfg!(feature = "demo") && has("--english"));
        // the first time the window stands in the middle of the main screen: a place on no screen is moved there
        let grown = |n: i32| n * GetDpiForSystem() as i32 / 96;
        let [left, top, right, bottom] = settings.place.unwrap_or([100_000, 0, 100_000 + grown(960), grown(1032)]);
        let place = window::clamp_place(RECT { left, top, right, bottom }, &window::screens());
        let window = window::create(place, Some(procedure), &HSTRING::from(system::name()))?;
        let maximized = settings.maximized;
        let app = App::new(window, folder, settings, store, demo)?;
        APP.with(|slot| *slot.borrow_mut() = Some(app));
        with(|app| { app.place()?; app.layers.trim(); Ok::<_, windows::core::Error>(()) }).unwrap()?;
        if live { with(|app| app.take_keys()); }
        DragAcceptFiles(window, true);
        SetTimer(Some(window), app::SKY, sky_layer::RENEW, None);
        let _ = ShowWindow(window, if !live || has("--quiet") { SW_SHOWNOACTIVATE } else if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        #[cfg(feature = "demo")]
        if has("--fall") { panic!("a trial") } else if has("--fault") { std::ptr::null_mut::<u8>().write_volatile(1) } // to see the window of `fall`
        turn()
    }
}

/// Everything that comes to the window, until it is closed.
fn turn() -> Result<()> {
    unsafe {
        let mut message = MSG::default();
        loop {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT { return Ok(()); }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            with(|app| if app.dirty { app.tell_windows() });
            let worked = with(|app| if app.moving() { app.step(); let _ = app.layers.wait(); true } else if app.dirty { let _ = app.draw(); true } else { false });
            if worked != Some(true) { let _ = WaitMessage(); }
        }
    }
}
