//! Listening together with a friend: this Rustify plays what theirs plays, at the same place. They only have to listen as always.
use super::*;

const OFF: u32 = 1500; // milliseconds that nobody minds
const LEAST: Duration = Duration::from_secs(10); // between two corrections

/// `asked`: the song that was started for them, and when it began there. `held`: the user has paused. `led`: it is not the user who starts something now. `moved`: the last correction.
pub(super) struct Pair { asked: Option<(String, u64)>, pub held: bool, pub led: bool, moved: Instant }
impl Default for Pair { fn default() -> Pair { Pair { asked: None, held: false, led: false, moved: Instant::now() } } }

/// What has to be done to hear the same.
#[derive(Debug, PartialEq)]
enum Step { Fine, /** nothing of theirs can be heard now */ Wait, Go(u32), Start(String, u32), Move(u32) }

/// `asked`: the song that was started for them, and when it began there.
fn step(friend: &Friend, song: &str, ms: u32, playing: bool, now: u64, asked: Option<&(String, u64)>) -> Step {
    let Some(track) = friend.track.as_ref().filter(|t| friend.plays(now) && !t.uri.is_empty()) else { return if playing { Step::Wait } else { Step::Fine } };
    let place = friend.ms + now.saturating_sub(friend.at) as u32;
    if place + 3000 > track.ms { return Step::Fine; } // the next one is told in a moment
    let began = friend.at.saturating_sub(friend.ms as u64);
    let new = asked.is_none_or(|(uri, at)| *uri != track.uri || at.abs_diff(began) > 3000);
    if song != track.uri { return if new { Step::Start(track.uri.clone(), place) } else { Step::Fine }; }
    if !playing { return if !new { Step::Fine } else if ms + 5000 < track.ms { Step::Go(place) } else { Step::Start(track.uri.clone(), place) }; }
    if ms.abs_diff(place) > OFF { Step::Move(place) } else { Step::Fine }
}

impl App {
    fn mate(&self) -> Option<&Friend> { let id = self.state.with.as_ref()?; self.state.circle.all.iter().find(|f| f.id == *id) }

    /// The user begins to listen with a friend, or stops it.
    pub(super) fn listen_with(&mut self, id: String) {
        if self.state.with.as_ref() == Some(&id) { return self.alone(); }
        self.state.with = Some(id);
        (self.pair.asked, self.pair.held, self.dirty) = (None, false, true);
        let Some(friend) = self.mate().cloned() else { self.state.with = None; return };
        let words = if friend.plays(sky::now_ms() as u64) { trf!("Теперь вы слушаете вместе: {}", "Listening together with {}", friend.name) } else { trf!("{} сейчас ничего не слушает. Начнётся вместе с музыкой там", "{} isn't listening to anything now. It starts when their music does", friend.name) };
        self.say(&words);
        self.keep_pair();
        self.tell_friends();
    }

    /// Whatever the user chooses by hand is played for them alone. Nothing happens when it is the friend's song that is started.
    pub(super) fn alone(&mut self) {
        if self.pair.led || self.state.with.is_none() { return; }
        self.state.with = None;
        self.dirty = true;
        self.say(tr!("Теперь слушаешь отдельно", "You listen on your own now"));
        self.tell_friends();
    }

    /// Pause and play keep together: after a pause it goes on where the friend is by then. `true`: that was all.
    pub(super) fn pair_held(&mut self) -> bool {
        if self.pair.led || self.state.with.is_none() { return false; }
        self.pair.held = self.state.now.playing;
        if self.pair.held { return false; }
        self.pair.asked = None;
        self.keep_pair();
        true
    }

    /// Something was heard of the friends, or an eighth of a second has passed.
    pub(super) fn keep_pair(&mut self) {
        if self.state.with.is_none() || self.pair.held || self.state.circle.lost { return; }
        let Some(friend) = self.mate() else { return self.alone() };
        let now = &self.state.now;
        let did = step(friend, now.track.as_ref().map_or("", |t| &t.uri), self.state.position(), now.playing, sky::now_ms() as u64, self.pair.asked.as_ref());
        if did == Step::Fine || self.start_uri.is_some() && !matches!(did, Step::Start(..)) || matches!(did, Step::Move(_)) && (!now.position.moving || self.pair.moved.elapsed() < LEAST) { return; }
        let file = friend.track.as_ref().filter(|t| friend.playing && t.uri.is_empty()).map(|_| friend.name.clone());
        let asked = friend.track.as_ref().map(|t| (t.clone(), friend.at.saturating_sub(friend.ms as u64)));
        self.pair.led = true;
        match did {
            Step::Wait => {
                if let Some(name) = file { self.say(&trf!("{}: там играет свой файл, здесь его нет. Жду следующий трек", "{} plays a file of their own that isn't here. Waiting for the next song", name)); }
                self.play_pause();
                self.pair.asked = None; // the same song may go on in a moment
            }
            Step::Go(ms) => { self.pair.asked = asked.map(|a| (a.0.uri, a.1)); self.play_pause(); if self.start_uri.is_none() { self.seek(ms); } }
            Step::Move(ms) => self.seek(ms),
            Step::Start(uri, ms) => {
                self.start(String::new(), Some(uri), ms);
                #[cfg(feature = "demo")]
                if self.demo.is_some() { self.start_uri = None; self.state.now.position = Position { ms, at: sky::now_ms() as u64, moving: true }; } // nobody says there that it plays
                if let Some((track, began)) = asked { self.pair.asked = Some((track.uri.clone(), began)); if self.state.now.track.as_ref().is_none_or(|t| t.uri != track.uri) { self.set_track(track); } }
            }
            Step::Fine => {}
        }
        (self.pair.led, self.pair.moved, self.dirty) = (false, Instant::now(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_is_heard() {
        let song = |uri: &str| Track { uri: uri.into(), ms: 200_000, name: "x".into(), ..Default::default() };
        let friend = Friend { track: Some(song("a")), playing: true, ms: 10_000, at: 100_000, ..Default::default() };
        let now = 120_000; // they are at 30 s
        let go = |song: &str, ms: u32, playing: bool, asked: Option<(&str, u64)>| step(&friend, song, ms, playing, now, asked.map(|a| (a.0.to_string(), a.1)).as_ref());
        assert_eq!(go("b", 5000, true, None), Step::Start("a".into(), 30_000));
        assert_eq!(go("b", 5000, true, Some(("a", 90_500))), Step::Fine, "it is asked for only once");
        assert_eq!([go("a", 29_000, true, None), go("a", 33_000, true, None)], [Step::Fine, Step::Move(30_000)]);
        assert_eq!([go("a", 12_000, false, None), go("a", 12_000, false, Some(("a", 90_000))), go("a", 199_000, false, Some(("a", 10_000)))], [Step::Go(30_000), Step::Fine, Step::Start("a".into(), 30_000)]);
        assert_eq!(step(&friend, "a", 199_000, true, 288_000, None), Step::Fine, "the next song is told soon");
        let still = Friend { playing: false, ..friend.clone() };
        assert_eq!([step(&still, "a", 9000, true, now, None), step(&still, "a", 9000, false, now, None)], [Step::Wait, Step::Fine]);
        let file = Friend { track: Some(song("")), ..friend.clone() };
        assert_eq!(step(&file, "a", 9000, true, now, None), Step::Wait);
    }
}
