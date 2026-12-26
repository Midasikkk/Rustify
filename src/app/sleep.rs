//! The timer that turns the music off: after some minutes, or at the end of the song.
use super::*;

const LONG: u32 = 8000; // milliseconds: so slowly the sound goes when the time is over
const END: u32 = 2000; // the same at the end of a song

/// Whether a song has to go now to be silent before the next one flows into it (`flow` milliseconds before the end). The look comes once a second.
fn ends(at: u32, length: u32, flow: u32) -> bool { length > 0 && at + END + flow + 1000 >= length }

impl App {
    pub(super) fn sleep_menu(&mut self) {
        let now = sky::now_ms() as u64;
        let mut items = vec![(tr!("Выключить музыку", "Turn the music off").to_string(), "", false, Action::Nothing)];
        items.extend([15, 30, 45, 60, 120].map(|m| (if m < 60 { trf!("Через {} минут", "In {} minutes", m) } else if m == 60 { tr!("Через час", "In an hour").to_string() } else { tr!("Через 2 часа", "In 2 hours").to_string() }, "clock16", false, Action::Sleep(m))));
        items.push((tr!("После этого трека", "After this track").into(), "note16", self.state.sleep == Sleep::Song, Action::SleepSong));
        if let Sleep::At(end) = self.state.sleep { items.push((trf!("Отменить, осталось {} мин.", "Cancel, {} min left", end.saturating_sub(now).div_ceil(60_000).max(1)), "cross16", false, Action::Sleep(0))); }
        self.open_menu(items.iter().map(|(words, icon, on, action)| (words.as_str(), *icon, *on, action.clone())).collect());
    }

    pub(super) fn sleep(&mut self, minutes: u32) {
        self.state.sleep = if minutes == 0 { Sleep::Off } else { Sleep::At(sky::now_ms() as u64 + minutes as u64 * 60_000) };
        unsafe { if minutes == 0 { let _ = KillTimer(Some(self.window), SLEEP); } else { SetTimer(Some(self.window), SLEEP, minutes * 60_000 - LONG, None); } }
        if minutes == 0 { self.say(tr!("Таймер отменён", "The timer is off")); } else { self.say(&trf!("Музыка плавно выключится через {} мин.", "The music will fade out in {} min", minutes)); }
    }
    pub(super) fn sleep_song(&mut self) {
        let on = self.state.sleep != Sleep::Song;
        unsafe { let _ = KillTimer(Some(self.window), SLEEP); }
        self.state.sleep = if on { Sleep::Song } else { Sleep::Off };
        self.say(if on { tr!("Музыка выключится, когда трек закончится", "The music will stop when this track ends") } else { tr!("Таймер отменён", "The timer is off") });
    }

    /// The timer: the time is over.
    pub fn slept(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), SLEEP); }
        self.doze(LONG);
    }
    /// While a song plays: whether it is just ending and the music has to stop with it.
    pub(super) fn song_ends(&mut self, at: u32, length: u32) -> bool {
        if self.state.sleep != Sleep::Song || !self.state.now.playing || self.start_uri.is_some() || !ends(at, length, if self.file.is_some() { 0 } else { self.flow }) { return false; }
        self.doze(END);
        true
    }
    /// The sound goes slowly, then it is a pause as any other.
    pub(super) fn doze(&mut self, ms: u32) {
        self.play_when = None;
        self.state.sleep = Sleep::Off;
        self.dirty = true;
        if !self.state.now.playing { return; }
        self.pair.held = true; // also a friend does not wake them up
        let soft = self.state.away.is_none() && (self.file.is_some() || self.active && self.start_uri.is_none());
        if soft { self.soften_in(false, ms); self.stop_clock(); } else { self.pair.led = true; self.play_pause(); self.pair.led = false; }
        self.say(tr!("Музыка выключена по таймеру. Спокойной ночи", "The timer turned the music off. Good night"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_silent_before_the_next_song() {
        let first = |flow| (0..261).map(|s| s * 1000 + 999).find(|at| ends(*at, 261_013, flow)).unwrap();
        assert!(first(3000) + END <= 261_013 - 3000 && first(0) + END <= 261_013);
        assert!(!ends(200_000, 261_013, 3000) && !ends(5000, 0, 3000));
    }
}
