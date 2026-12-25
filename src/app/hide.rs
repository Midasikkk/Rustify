//! Closing puts the window into the tray, where the music goes on.
use super::*;
use crate::tray;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

impl App {
    /// Puts the window away instead of closing it. False if it really has to close.
    pub fn vanish(&mut self) -> bool {
        if !self.settings.tray || self.sound.is_none() || self.state.starting() { return false; }
        if self.hidden { return true; }
        let news = (!self.settings.tray_told).then_some(tr!("Музыка играет дальше. Открыть окно: нажми на значок. Закрыть совсем: правая кнопка, «Выйти»", "The music goes on. Click the icon to open the window, right-click it to quit"));
        if !tray::show(self.window, &self.tray_words(), news) { return false; } // without an icon there would be no way back
        if news.is_some() { self.settings.tray_told = true; self.keep_settings(); }
        (self.hidden, self.state.menu, self.state.focus) = (true, None, None);
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
            self.layers.trim();
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); // what is not used now leaves the memory
        }
        true
    }

    /// Brings the window back, wherever it was put away. True: it is there.
    pub fn appear(&mut self) -> bool {
        if std::mem::take(&mut self.hidden) {
            tray::hide(self.window);
            self.dirty = true;
            if self.layers.lost() { let _ = self.draw(); }
            let _ = self.place(); // the picture is new before it is seen
            let _ = self.layers.sky.fly(&self.layers.composition);
            let _ = self.layers.commit();
            unsafe { let _ = ShowWindow(self.window, SW_SHOW); }
        }
        unsafe { if IsIconic(self.window).as_bool() { let _ = ShowWindow(self.window, SW_RESTORE); } }
        self.sound.is_some()
    }

    fn tray_words(&self) -> String {
        self.state.now.track.as_ref().map_or("Rustify".into(), |t| match t.artists.first() { Some(artist) if !artist.name.is_empty() => format!("{} — {}", artist.name, t.name), _ => t.name.clone() })
    }
    pub(super) fn tell_tray(&self) { if self.hidden { tray::show(self.window, &self.tray_words(), None); } }
    /// The taskbar was made anew, without its icons.
    pub fn tray_again(&self) { self.tell_tray(); }

    /// The menu of the icon.
    pub fn tray_lines(&self) -> Vec<(String, Action)> {
        let line = |words: &str, action| (words.to_string(), action);
        let mut lines = vec![line(tr!("Открыть Rustify", "Open Rustify"), Action::Appear), line("", Action::Nothing)];
        if self.state.now.track.is_some() {
            lines.extend([line(if self.state.now.playing { tr!("Пауза", "Pause") } else { tr!("Играть", "Play") }, Action::PlayPause), line(tr!("Следующий трек", "Next track"), Action::Next), line(tr!("Предыдущий трек", "Previous track"), Action::Previous), line("", Action::Nothing)]);
        }
        lines.push(line(tr!("Выйти", "Quit"), Action::Quit));
        lines
    }
}
