//! The pause that fades, and the keys that work while another program is in front.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The sound on its way to silence or back. `level` is where it is, 0 to 1, `from` where it began. After it has gone (`quiet`) it stays silent until something plays again,
/// else the end of what Soloist has in store would be heard; `still`: Soloist has said that it stands.
pub struct Fade { ms: u32, begin: Instant, up: bool, from: f32, level: f32, quiet: bool, still: bool }

impl Fade {
    /// Whether the sound still fades out: what Soloist says of its own state meanwhile is old.
    pub fn goes(&self) -> bool { !self.up && !self.quiet }
    /// Milliseconds since it began.
    pub fn since(&self) -> u32 { self.begin.elapsed().as_millis() as u32 }
}

/// Spotify's volume at a level of the fade. The sound itself follows the square of the level, which the ear takes for an even way; Spotify's scale has 2 % for every decibel.
fn faded(volume: u8, level: f32) -> u8 { if level <= 0.0 { 0 } else { (volume as f32 + 80.0 * level.min(1.0).log10()).max(0.0).round() as u8 } }

impl App {
    /// Lets the sound come (`up`) or go; at the end of going it is paused.
    pub(super) fn soften(&mut self, up: bool) { self.soften_in(up, self.settings.fade as u32); }
    pub(super) fn soften_in(&mut self, up: bool, ms: u32) {
        let from = self.fade.as_ref().map_or(if up { 0.0 } else { 1.0 }, |f| f.level);
        self.fade = Some(Fade { ms, begin: Instant::now(), up, from, level: from, quiet: false, still: false });
        if ms == 0 { return self.softer(); }
        self.loudly();
        unsafe { SetTimer(Some(self.window), SOFT, if ms > 2000 { 100 } else { 25 }, None); }
    }

    /// Tells the sound how loud it has to be just now.
    fn loudly(&mut self) {
        let volume = faded(self.settings.volume, self.fade.as_ref().map_or(1.0, |f| f.level));
        if let Some(file) = &self.file { file.volume(volume); } else { self.loud = Instant::now(); self.send(Command::Volume(volume)); }
    }

    /// The timer of a fade.
    pub fn softer(&mut self) {
        let Some(fade) = self.fade.as_mut().filter(|f| !f.quiet) else { unsafe { let _ = KillTimer(Some(self.window), SOFT); } return };
        let part = if fade.ms == 0 { 1.0 } else { fade.begin.elapsed().as_millis() as f32 / fade.ms as f32 };
        fade.level = if fade.up { fade.from + part } else { fade.from - part }.clamp(0.0, 1.0);
        let (up, over) = (fade.up, fade.level == if fade.up { 1.0 } else { 0.0 });
        fade.quiet = over && !up;
        if over && up { return self.unsoften(); }
        self.loudly();
        if !over { return; }
        if let Some(file) = &self.file { file.pause(); } else { self.send(Command::Pause); }
    }

    /// The volume as it is set, at once: the sound is back, or something else plays now.
    pub(super) fn unsoften(&mut self) {
        if self.fade.take().is_none() { return; }
        unsafe { let _ = KillTimer(Some(self.window), SOFT); }
        self.loudly();
    }

    /// What Soloist says of its state after a pause that has faded: if it plays again without this window, as from the phone, the sound comes back.
    pub(super) fn silent(&mut self, playing: bool) {
        let Some(fade) = self.fade.as_mut().filter(|f| f.quiet) else { return };
        if !playing { fade.still = true; } else if fade.still { self.soften(true); }
    }

    /// Asks Windows for the keys. Another program can have some of them already; at the start that is said once.
    pub fn take_keys(&mut self) {
        self.free_keys();
        if self.demo.is_some() { return; } // the user's own client has them
        self.state.setup.taken = std::array::from_fn(|n| self.settings.keys[n].is_some_and(|(with, key)| unsafe {
            let once = if n == 3 || n == 4 { HOT_KEY_MODIFIERS(0) } else { MOD_NOREPEAT }; // the volume goes on while they are held
            RegisterHotKey(Some(self.window), n as i32, HOT_KEY_MODIFIERS(with) | once, key).is_err()
        }));
    }
    fn free_keys(&self) { for n in 0..KEYS.len() { unsafe { let _ = UnregisterHotKey(Some(self.window), n as i32); } } }

    /// Waits for new keys: the old ones have to be free, else the window never hears them.
    pub(super) fn rebind(&mut self, n: Option<usize>) { self.state.setup.waits = n; if n.is_some() { self.free_keys(); } else { self.take_keys(); } self.dirty = true; }

    /// The keys that are pressed while new ones are awaited. True if they were meant for that.
    pub fn catch(&mut self, key: u32, control: bool, shift: bool, alt: bool) -> bool {
        let Some(n) = self.state.setup.waits else { return false };
        let with = alt as u32 + 2 * control as u32 + 4 * shift as u32;
        match key {
            0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5 => return true, // Ctrl, Alt, Shift and the key of Windows alone: the last one is still to come
            0x1b if with == 0 => {}
            0x2e if with == 0 => self.settings.keys[n] = None,
            _ if with & 3 == 0 && !(0x70..=0x87).contains(&key) => { self.say(tr!("Добавь к клавише Ctrl или Alt, иначе она перестанет работать в других программах", "Add Ctrl or Alt to the key, otherwise it will stop working in other programs")); return true; }
            _ => {
                if let Some(other) = (0..KEYS.len()).find(|o| *o != n && self.settings.keys[*o] == Some((with, key))) { self.settings.keys[other] = None; self.say(&trf!("Раньше это сочетание делало другое: {}", "This shortcut used to do something else: {}", key_words(other).to_lowercase())); }
                self.settings.keys[n] = Some((with, key));
            }
        }
        self.rebind(None);
        self.fill_setup();
        self.keep_settings();
        if self.state.setup.taken[n] { self.say(tr!("Это сочетание занято другой программой, выбери другое", "Another program uses this shortcut, choose a different one")); }
        true
    }

    /// What the page with the settings has to know.
    /// Soloist is started anew with the settings as they are now; `follow` changes those of the account.
    pub(super) fn restart_sound(&mut self, follow: Option<crate::account::Follow>) {
        let pause = self.active; // the phone is not to be paused
        self.before_restart();
        self.sets += 1;
        if let Some(follow) = follow {
            self.changing = Some(follow); (self.flow, self.state.setup.follow_flow, self.state.setup.gapless) = (follow.flow, follow.flow, follow.gapless); }
        if let Some(sound) = &self.sound { sound.set(self.settings.sound(), follow, pause); }
        self.say(tr!("Перезапускаю звук", "Restarting the sound"));
    }

    /// A setting that needs Soloist anew: what plays goes on from the same place afterwards.
    pub(super) fn before_restart(&mut self) {
        self.fill_setup();
        self.keep_settings();
        if self.file.is_none() && self.state.away.is_none() {
            if self.state.now.playing && let Some(track) = &self.state.now.track { self.resume = Some((track.uri.clone(), self.state.position())); }
            self.stop_clock();
        }
        self.active = false;
    }

    pub(super) fn fill_setup(&mut self) {
        let mut themes: Vec<(String, Theme)> = std::fs::read_dir(self.folder.join("themes")).into_iter().flatten().flatten()
            .filter_map(|f| Some((f.file_name().to_str()?.strip_suffix(".ini")?.to_string(), Theme::parse(&std::fs::read_to_string(f.path()).ok()?).ok()?))).collect();
        themes.sort_by(|a, b| a.0.cmp(&b.0));
        let setup = &mut self.state.setup;
        (setup.level, setup.device, setup.exclusive, setup.cache_gb) = (self.settings.level, self.settings.device.clone(), self.settings.exclusive, self.settings.cache_gb);
        let follow = self.changing.unwrap_or_else(|| crate::account::read(&self.folder.join("soloist")));
        (setup.follow_flow, setup.gapless, setup.devices) = (follow.flow, follow.gapless, crate::listen::outputs());
        self.flow = follow.flow; // it may have been changed on another device
        setup.autoplay = self.settings.autoplay;
        (setup.quality, setup.normalize, setup.fade, setup.keys, setup.theme, setup.themes, setup.autostart, setup.tray, setup.discord_all, setup.start) = (self.settings.quality, self.settings.normalize, self.settings.fade, self.settings.keys, self.settings.theme.clone(), themes, system::autostart(None), self.settings.tray, self.settings.discord_all, self.settings.start.clone());
        self.dirty = true;
    }

    pub fn hotkey(&mut self, n: usize) {
        let volume = self.state.now.volume;
        self.dirty = true;
        match n {
            0 => self.play_pause(),
            1 => self.skip(false),
            2 => self.skip(true),
            3 => self.volume((volume + 5).min(100)),
            4 => self.volume(volume.saturating_sub(5)),
            _ => if let Some(track) = self.state.now.track.clone().filter(|t| !t.local && !t.episode()) { self.act(Action::SaveTrack(vec![track.uri])); }, // it never takes a song out by accident
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_goes_and_comes() {
        assert_eq!([(100, 1.0), (40, 1.0), (100, 0.0), (0, 0.5), (100, 0.5), (100, 0.1)].map(|(v, l)| faded(v, l)), [100, 40, 0, 0, 76, 20]);
        // in the middle of the way the sound is a quarter as strong, at every volume that can be heard then
        for volume in [100, 60] { let part = crate::disk::loudness(faded(volume, 0.5)) / crate::disk::loudness(volume); assert!((0.24..0.26).contains(&part), "{part}"); }
        for n in 0..50 { assert!(faded(80, n as f32 / 50.0) <= faded(80, (n + 1) as f32 / 50.0)); }
    }
}
