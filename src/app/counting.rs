//! Counts what is listened to here. What plays on the phone is not heard by this Rustify and not counted.
use super::*;
use crate::stats::{self, Spell};

impl App {
    /// With every tick of the clock.
    pub(super) fn count(&mut self, track: &Track, at: u32) {
        if self.demo.is_some() { return; }
        let here = self.state.now.playing && self.state.away.is_none() && self.start_uri.is_none() && (self.active || self.file.is_some());
        if self.spell.as_mut().is_some_and(|s| s.goes(&track.uri, at, here)) { return; }
        self.count_up();
        if here && !track.name.is_empty() { self.spell = Some(Spell::new(track, at)); }
    }
    /// The song is over, or the program ends.
    pub(super) fn count_up(&mut self) {
        let Some(entry) = self.spell.take().and_then(|s| s.entry()) else { return };
        stats::add(&self.store.folder, &entry);
        if self.state.page == Page::Profile { self.sum_up(); }
    }
    pub(super) fn sum_up(&self) {
        let (folder, post, span) = (self.store.folder.clone(), self.post.clone(), self.state.counted_span);
        self.writer.run(move || post.send(Event::Counted(span, stats::summary(&folder, span, sky::now_ms() as u64 / 1000))));
    }
}
