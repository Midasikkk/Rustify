//! What plays next: the songs that the user has put in between, and the order of the list, by chance or changed by hand.
use super::*;
use crate::order::{self, Dice, Move};

impl App {
    /// The next song that this client chooses itself.
    pub(super) fn next_ours(&self) -> Option<Track> { self.state.line.first().cloned().or_else(|| self.next_in_order(false)) }

    /// Whether this song is the next one that was put in between.
    pub(super) fn between(&self, uri: &str) -> bool { self.state.line.first().is_some_and(|t| t.uri == uri) }

    /// The order by chance belongs to the list that plays: it is made anew for another list and forgotten without the shuffle.
    pub(super) fn mix_up(&mut self) {
        let shuffle = self.state.now.shuffle;
        let Some((list, _)) = self.playing_list() else { return self.state.mix.clear() };
        let same = self.state.mix_of == (list.uri.clone(), shuffle) && !self.state.mix.is_empty();
        if !same && !shuffle { return self.state.mix.clear(); }
        let good: Vec<&Track> = list.tracks.iter().filter(|t| self.state.can_play(t)).collect();
        let dice = &mut Dice::new(sky::now_ms() as u64);
        if same {
            let mut mix = self.state.mix.clone();
            order::mix_in(&mut mix, &good, &self.state.left_at, dice);
            self.state.mix = mix;
            return;
        }
        let now = self.state.now.track.as_ref().map_or("", |t| t.uri.as_str());
        let mix = order::shuffled(&good, if self.state.left_at.is_empty() { now } else { &self.state.left_at }, &self.past, dice);
        (self.state.mix_of, self.state.mix) = ((list.uri.clone(), true), mix);
    }

    /// Remembers what was heard, so that the shuffle brings it later.
    pub(super) fn pass(&mut self, uri: &str) {
        self.past.retain(|p| p != uri);
        self.past.push(uri.into());
        let more = self.past.len().saturating_sub(300);
        self.past.drain(..more);
        if self.demo.is_none() { self.store.keep("lists", "past", &self.past); }
    }

    /// How many songs of the panel come from Spotify's own queue: they are its first ones.
    fn foreign(&self) -> usize { let hidden = [self.ours.as_ref(), self.stale.as_ref()]; self.state.queue.iter().filter(|q| q.1 && !hidden.contains(&Some(&q.0.uri))).count() }

    pub(super) fn enqueue(&mut self, uris: &[String]) {
        let songs: Vec<Track> = uris.iter().filter_map(|uri| self.known(uri).cloned()).filter(|t| self.state.can_play(t)).collect();
        if songs.is_empty() { return self.say(tr!("Этот трек сейчас не играет", "This track isn't playing right now")); }
        self.say(&if songs.len() == 1 { tr!("Добавлено в очередь", "Added to queue").to_string() } else { trf!("В очереди ещё {}", "Added {} to the queue", tracks(songs.len() as u32)) });
        if self.state.away.is_some() { return songs.into_iter().filter(|t| !t.local).for_each(|t| self.send(Command::Queue(t.uri))); }
        self.state.line.extend(songs);
        self.find_next();
    }

    /// Plays a row of the panel; what stands before it is left out.
    pub(super) fn play_next(&mut self, n: usize) {
        let Some((track, own)) = self.state.upcoming.get(n).cloned() else { return };
        self.alone();
        let foreign = self.foreign();
        if own && n < foreign {
            self.unsoften();
            self.file = None;
            // a song that is skipped anyway does not count
            for _ in 0..=self.state.queue.iter().filter(|q| Some(&q.0.uri) != self.stale.as_ref()).position(|q| q.1 && q.0.uri == track.uri).unwrap_or(n) { self.send(Command::Next); }
            return;
        }
        if self.state.away.is_none() {
            let before = (n - foreign.min(n)).min(self.state.line.len());
            self.state.line.drain(..before);
        }
        self.start(self.state.now.context.clone(), Some(track.uri), 0);
    }

    /// Puts songs from elsewhere to a place of the panel.
    pub(super) fn insert_next(&mut self, songs: Vec<Track>, to: usize) {
        if self.state.away.is_some() { return self.enqueue(&songs.into_iter().map(|t| t.uri).collect::<Vec<_>>()); }
        let at = to.saturating_sub(self.foreign()).min(self.state.line.len());
        let songs: Vec<Track> = songs.into_iter().filter(|t| self.state.can_play(t)).collect();
        self.state.line.splice(at..at, songs);
        self.find_next();
    }

    /// Moves a row of the panel before another one.
    pub(super) fn move_next(&mut self, from: usize, to: usize) {
        if self.state.away.is_some() { return self.say(tr!("Сейчас играет другое устройство, порядок очереди меняется только на нём", "Another device is playing, its queue can only be reordered there")); }
        let foreign = self.foreign();
        if from < foreign { return self.say(tr!("Этот трек поставлен в очередь с другого устройства, подвинуть его нельзя", "This track was queued from another device and can't be moved")); }
        let Some((track, _)) = self.state.upcoming.get(from).cloned() else { return };
        let (from, to, count) = (from - foreign, to.saturating_sub(foreign), self.state.line.len());
        let step = Move { from, len: 1, to };
        if from < count && to <= count { if to != from { step.make(&mut self.state.line); } return self.find_next(); }
        // the rest is the order of the list: it is written down before something in it changes its place
        let Some((uri, uris)) = self.playing_list().map(|(list, sort)| (list.uri.clone(), view(list, sort, "").into_iter().map(|n| list.tracks[n].uri.clone()).collect::<Vec<_>>())) else { return self.say(tr!("Порядок этого списка задаёт сам Spotify", "Spotify sets the order of this list")) };
        if self.state.mix.is_empty() { (self.state.mix_of, self.state.mix) = ((uri, self.state.now.shuffle), uris.clone()); }
        if from >= count && to < count { self.state.mix.retain(|u| *u != track.uri); self.state.line.insert(to, track); return self.find_next(); }
        if from < count { self.state.line.remove(from); if !uris.contains(&track.uri) { self.state.line.push(track); return self.find_next(); } }
        let before = self.state.upcoming.get(foreign + to).map(|t| t.0.uri.clone()).filter(|u| *u != track.uri);
        let after = self.state.upcoming.last().map(|t| t.0.uri.clone());
        if before.is_none() && after.as_ref() == Some(&track.uri) { return self.find_next(); }
        self.state.mix.retain(|u| *u != track.uri);
        let place = |uri: Option<String>| uri.and_then(|uri| self.state.mix.iter().position(|u| *u == uri));
        let at = place(before).or_else(|| place(after).map(|n| n + 1)).unwrap_or(self.state.mix.len());
        self.state.mix.insert(at, track.uri);
        self.find_next();
    }
}
