//! Another device plays, such as the phone: its song is shown here as in Spotify itself, and what is pressed here is done there.
use super::*;

impl App {
    /// Whether something of Spotify plays that is shown here, on this computer or elsewhere.
    pub(super) fn follows(&self) -> bool { self.active || self.state.away.is_some() }

    /// Another device has begun to play.
    pub(super) fn follow(&mut self) {
        self.play_when = None; // a mix that is still being made must not take the music back
        if self.state.away.is_some() { return; }
        (self.fade, self.next_waits, self.faded, self.mute) = (None, false, false, None);
        self.state.away = Some(String::new());
        self.left.clear();
        self.find_devices();
    }

    /// The music is on this computer again, or nowhere.
    pub(super) fn here(&mut self) {
        if self.state.away.take().is_none() { return; }
        (self.state.now.volume, self.mute, self.dirty) = (self.settings.volume, None, true);
        self.find_next();
    }

    /// The next song there, or the one before. Soloist sometimes hears nothing of it for minutes: so the song that must follow is shown at once, and Spotify is asked whether it is the right one.
    pub(super) fn skip_there(&mut self, back: bool) {
        self.alone();
        self.toward = if back { -1.0 } else { 1.0 };
        self.send(if back { Command::Previous } else { Command::Next });
        let Some(track) = (if back { self.trail.last().cloned() } else { self.state.queue.first().map(|q| q.0.clone()) }) else { return };
        if !back { self.state.queue.remove(0); }
        self.leave_song();
        self.set_track(track);
        self.state.now.position = Position { ms: 0, at: sky::now_ms() as u64, moving: true };
        self.set_playing(true);
    }

    /// The song that is shown is left there: what Soloist still says of it is old.
    pub(super) fn leave_song(&mut self) { if self.state.away.is_some() && let Some(track) = &self.state.now.track { self.left.push(track.uri.clone()); } }

    /// Whether this is such an old message. Only that the music stands is still believed.
    pub(super) fn is_old(&mut self, p: &Playback) -> bool {
        let Some(track) = p.track.as_ref().filter(|_| self.state.away.is_some() && !p.active) else { return false };
        if self.state.now.track.as_ref().is_some_and(|t| t.uri == track.uri) { return false; }
        if !self.left.contains(&track.uri) { self.left.clear(); return false; }
        if !p.playing { self.stop_clock(); }
        self.check(&[700, 2500]);
        true
    }

    /// Whether a part comes near that has to be jumped over there, and it is not sure that this song still plays: else the jump would hit another one. Then Spotify is asked in time.
    pub(super) fn unsure(&mut self, cuts: &[Cut], at: u32) -> bool {
        let near = cuts::entered(cuts, self.before, at).is_some() || cuts::wait(cuts, at).is_some_and(|w| w < 3000);
        if !near || self.sure.is_some_and(|s| s.elapsed() < Duration::from_secs(6)) { return false; }
        if self.checked.elapsed() > Duration::from_secs(4) { self.check(&[0]); }
        true
    }

    /// Asks Spotify itself what plays there after these milliseconds, until it is another song than the ones that were left; the last answer counts in any case.
    pub(super) fn check(&mut self, waits: &'static [u64]) {
        if self.state.away.is_none() || self.demo.is_some() && std::env::var_os("RUSTIFY_API").is_none() { return; }
        self.checked = Instant::now();
        let (api, post, checks, own, left) = (self.api.clone(), self.post.clone(), self.checks.clone(), self.device.clone(), self.left.clone());
        let number = checks.fetch_add(1, Ordering::Relaxed) + 1;
        self.net.run(move || for (n, wait) in waits.iter().enumerate() {
            std::thread::sleep(Duration::from_millis(*wait));
            if checks.load(Ordering::Relaxed) != number { return; }
            let Ok(there) = api.player(&own) else { return };
            if there.track.as_ref().is_some_and(|t| !left.contains(&t.uri)) || n + 1 == waits.len() { return post.send(Event::There(Box::new(there))); }
        });
    }

    pub(super) fn there(&mut self, mut there: Box<Playback>) {
        if self.state.away.is_none() || there.active { return; }
        // the other device has taken the song and stays silent, as a Spotify that was closed a moment ago: then it plays here
        if self.begun && !there.playing {
            self.begun = false;
            self.here();
            return self.start(self.state.now.context.clone(), self.start_uri.clone(), 0);
        }
        there.tier = self.state.tier.clone();
        let mut left = std::mem::take(&mut self.left);
        left.retain(|uri| there.track.as_ref().is_some_and(|t| t.uri != *uri));
        self.heard(Heard::Playback(there));
        self.left = left; // Soloist can still be behind
        self.sure = self.state.now.track.is_some().then(Instant::now);
    }

    /// Asks for the devices. Spotify's list can be a moment behind: then once more.
    pub(super) fn find_devices(&mut self) {
        let own = self.device.clone();
        self.ask(move |api| {
            for _ in 0..3 {
                let found = api.devices()?;
                if found.iter().any(|d| d.active && d.id != own) { return Ok(found); }
                std::thread::sleep(Duration::from_secs(1));
            }
            api.devices()
        }, Event::Devices);
    }

    pub(super) fn devices(&mut self, devices: Vec<Device>) {
        self.state.devices = devices;
        let Some(there) = self.state.devices.iter().find(|d| d.active && d.id != self.device).filter(|_| self.state.away.is_some()) else { return };
        self.state.away = Some(there.name.clone());
        if self.drag != Some(Bar::Volume) && self.loud.elapsed() > Duration::from_secs(2) { self.state.now.volume = there.volume.unwrap_or(100); }
    }

    /// Does it on the other device. Of many volumes in a row, as while the slider is pulled, only the last one is sent.
    pub(super) fn steer(&self, command: Command) {
        let (api, post, louder) = (self.api.clone(), self.post.clone(), self.louder.clone());
        let number = matches!(command, Command::Volume(_)).then(|| louder.fetch_add(1, Ordering::Relaxed) + 1);
        self.player.run(move || {
            let old = || number.is_some_and(|n| louder.load(Ordering::Relaxed) != n);
            if old() { return; }
            if number.is_some() { std::thread::sleep(Duration::from_millis(250)); if old() { return; } }
            let answer = api.steer(&command);
            post.send(Event::Steered(command, answer));
        });
    }

    /// It did not work there. When the device is gone, the song goes on here if it was to be played.
    pub(super) fn unsteered(&mut self, command: Command, error: ApiError) {
        if self.state.away.is_none() { return; }
        if !matches!(error, ApiError::Http(404, _)) {
            self.left.clear(); // the song that was to be left still plays
            self.check(&[700, 2500]);
            return self.say(&error.to_string());
        }
        self.here();
        self.stop_clock();
        if let (Command::Play(_), Some(track)) = (command, &self.state.now.track) { self.start(self.state.now.context.clone(), Some(track.uri.clone()), self.state.position()); }
    }

    /// The volume of the other device. Some, such as the iPhone, let nobody else change it.
    pub(super) fn volume_there(&mut self, volume: u8) {
        self.dirty = true;
        if self.state.devices.iter().any(|d| d.active && d.id != self.device && d.volume.is_none()) { return self.say(tr!("Громкость этого устройства меняется только на нём самом", "This device's volume can only be changed on the device itself")); }
        (self.state.now.volume, self.loud) = (volume, Instant::now());
        self.steer(Command::Volume(volume));
    }

    /// Messages as Soloist sends them, one in a line of a file that grows: to try a phone that is not there.
    #[cfg(feature = "demo")]
    pub(super) fn hear_file(&self, file: String) {
        let post = self.post.clone();
        std::thread::spawn(move || { let mut heard = 0; loop {
            let all = std::fs::read_to_string(&file).unwrap_or_default();
            for line in all.lines().skip(heard) { heard += 1; if let Some(news) = crate::soloist::parse(line) { post.send(Event::Sound(news)); } }
            std::thread::sleep(Duration::from_millis(100));
        } });
    }
}
