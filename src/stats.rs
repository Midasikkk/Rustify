//! What was listened to in this Rustify: every song is a line in `heard.txt`, and only how often each was played stays in the memory.
use crate::model::{Named, Track};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;
use std::sync::RwLock;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

const FILE: &str = "heard.txt";
const LEAST: u32 = 30_000; // milliseconds: as with Spotify, less is not a play; or half of a song that is shorter than a minute

/// How often every song was played: the numbers of its address, 12 bytes for a song.
static PLAYS: RwLock<Option<HashMap<u64, u32>>> = RwLock::new(None);
fn number(uri: &str) -> u64 { let mut h = DefaultHasher::new(); uri.hash(&mut h); h.finish() }
pub fn plays(uri: &str) -> u32 { PLAYS.read().ok().and_then(|p| p.as_ref()?.get(&number(uri)).copied()).unwrap_or(0) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry { pub at: u64, pub ms: u32, pub counts: bool, pub track: Track } // seconds since 1970; how long it was heard

impl Entry {
    pub fn new(track: &Track, ms: u32, at: u64) -> Entry { Entry { at, ms, counts: ms >= LEAST || track.ms > 0 && ms >= track.ms / 2, track: track.clone() } }
    fn line(&self) -> String {
        let t = &self.track;
        let fields = [self.at.to_string(), self.ms.to_string(), (self.counts as u8).to_string(), t.uri.clone(), t.name.clone(), t.artist_names(), t.album.uri.clone(), if t.cover_large.is_empty() { t.cover.clone() } else { t.cover_large.clone() }];
        fields.map(|f| f.replace(['\t', '\n', '\r'], " ")).join("\t") + "\n"
    }
    fn parse(line: &str) -> Option<Entry> {
        let mut f = line.split('\t');
        let (at, ms, counts) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()? == "1");
        let mut text = || f.next().map(str::to_string);
        let (uri, name, artists, album, cover) = (text()?, text()?, text()?, text()?, text()?);
        Some(Entry { at, ms, counts, track: Track { local: uri.contains(":local:"), uri, name, artists: vec![Named { name: artists, uri: String::new() }], album: Named { name: String::new(), uri: album }, cover: cover.clone(), cover_large: cover, playable: true, ..Default::default() } })
    }
}

/// Counts what is in the file.
pub fn load(folder: &Path) { count(&std::fs::read_to_string(folder.join(FILE)).unwrap_or_default()); }
fn count(text: &str) {
    let mut plays = HashMap::new();
    for line in text.lines() { let mut f = line.split('\t').skip(2); if let (Some("1"), Some(uri)) = (f.next(), f.next()) { *plays.entry(number(uri)).or_default() += 1; } }
    if let Ok(mut all) = PLAYS.write() { *all = Some(plays); }
}
pub fn add(folder: &Path, entry: &Entry) {
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(folder.join(FILE)) { let _ = file.write_all(entry.line().as_bytes()); }
    if entry.counts && let Ok(mut all) = PLAYS.write() { *all.get_or_insert_default().entry(number(&entry.track.uri)).or_default() += 1; }
}

/// The spans that the page of the user offers: how many days, and in how many bars.
pub const SPANS: [(u64, usize); 4] = [(7, 7), (30, 30), (365, 12), (0, 12)];
pub fn span_words(n: usize) -> &'static str { tr!(["Неделя", "Месяц", "Год", "Всё время"], ["Week", "Month", "Year", "All time"])[n] }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary { pub ms: u64, pub plays: u32, pub songs: u32, pub tracks: Vec<(Track, u32)>, pub artists: Vec<(String, u32)>, pub bars: Vec<u64> }

/// The time of this computer against the one of Greenwich, in seconds.
fn beside() -> i64 { let mut zone = TIME_ZONE_INFORMATION::default(); let kind = unsafe { GetTimeZoneInformation(&mut zone) }; -60 * (zone.Bias + if kind == 2 { zone.DaylightBias } else { zone.StandardBias }) as i64 }

pub fn summary(folder: &Path, span: usize, now: u64) -> Summary { sum(&std::fs::read_to_string(folder.join(FILE)).unwrap_or_default(), span, now, beside()) }

fn sum(text: &str, span: usize, now: u64, beside: i64) -> Summary {
    let (days, bars) = SPANS[span];
    let day = |at: u64| (at as i64 + beside).div_euclid(86_400);
    let today = day(now);
    let mut all = text.lines().filter_map(Entry::parse).peekable();
    // whole days, today is the last one
    let first = if days > 0 { today + 1 - days as i64 } else { all.peek().map_or(today, |e| day(e.at)).min(today + 1 - bars as i64) };
    let long = (today + 1 - first).max(1);
    let mut s = Summary { bars: vec![0; bars], ..Default::default() };
    let (mut tracks, mut artists): (HashMap<String, (Track, u32, u64)>, HashMap<String, (u32, u64)>) = Default::default();
    for e in all.filter(|e| (first..=today).contains(&day(e.at))) {
        s.ms += e.ms as u64;
        s.bars[((day(e.at) - first) * bars as i64 / long) as usize] += e.ms as u64;
        s.plays += e.counts as u32;
        for name in e.track.artist_names().split(", ").filter(|n| !n.is_empty()) { let a = artists.entry(name.into()).or_default(); a.0 += e.counts as u32; a.1 += e.ms as u64; }
        let t = tracks.entry(e.track.uri.clone()).or_insert_with(|| (e.track.clone(), 0, 0));
        (t.0, t.1, t.2) = (e.track, t.1 + e.counts as u32, t.2 + e.ms as u64);
    }
    s.songs = tracks.values().filter(|t| t.1 > 0).count() as u32;
    let mut tracks: Vec<_> = tracks.into_values().filter(|t| t.1 > 0).collect();
    tracks.sort_by(|a, b| (b.1, b.2, &a.0.name).cmp(&(a.1, a.2, &b.0.name)));
    let mut artists: Vec<_> = artists.into_iter().filter(|a| a.1.0 > 0).collect();
    artists.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    s.tracks = tracks.into_iter().take(5).map(|t| (t.0, t.1)).collect();
    s.artists = artists.into_iter().take(5).map(|a| (a.0, a.1.0)).collect();
    s
}

/// A song that is being listened to.
pub struct Spell { track: Track, ms: u32, last: std::time::Instant, at: u32 }
impl Spell {
    pub fn new(track: &Track, at: u32) -> Spell { Spell { track: track.clone(), ms: 0, last: std::time::Instant::now(), at } }
    /// Goes on with it; `false` when another song plays, or the same one from its beginning again.
    pub fn goes(&mut self, uri: &str, at: u32, playing: bool) -> bool {
        if self.track.uri != uri || at < 5000 && self.track.ms > 20_000 && self.at + 10_000 > self.track.ms { return false; }
        // between two looks is an eighth of a second; after a sleep of the computer it is not counted
        if playing { self.ms += self.last.elapsed().as_millis().min(1000) as u32; }
        (self.last, self.at) = (std::time::Instant::now(), at);
        true
    }
    pub fn entry(&self) -> Option<Entry> { (self.ms >= 5000).then(|| Entry::new(&self.track, self.ms, sky::now_ms() as u64 / 1000)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(uri: &str, artist: &str) -> Track { Track { uri: uri.into(), name: format!("name\tof {uri}"), ms: 200_000, artists: vec![Named { name: artist.into(), uri: String::new() }], ..Default::default() } }

    #[test]
    fn lines_come_back() {
        let e = Entry::new(&song("a", "X"), 40_000, 77);
        let back = Entry::parse(e.line().trim_end_matches('\n')).unwrap();
        assert_eq!((back.at, back.ms, back.counts, back.track.uri.as_str(), back.track.name.as_str(), back.track.artist_names().as_str()), (77, 40_000, true, "a", "name of a", "X"));
        assert!(!Entry::new(&song("a", "X"), 20_000, 0).counts && Entry::new(&Track { ms: 30_000, ..song("a", "X") }, 16_000, 0).counts);
        assert_eq!(Entry::parse("broken"), None);
    }

    #[test]
    fn a_week_is_summed() {
        let now = 100 * 86_400 + 3600; // an hour after midnight
        let text: String = [("old", 92, 60_000), ("a", 94, 100_000), ("b", 100, 60_000), ("a", 100, 60_000), ("c", 100, 9_000)].map(|(uri, day, ms)| Entry::new(&song(uri, if uri == "b" { "Y" } else { "X, Z" }), ms, day * 86_400 + 60).line()).concat();
        let s = sum(&text, 0, now, 0);
        assert_eq!((s.ms, s.plays, s.songs, s.bars.clone()), (229_000, 3, 2, vec![100_000, 0, 0, 0, 0, 0, 129_000]));
        assert_eq!(s.tracks.iter().map(|t| (t.0.uri.as_str(), t.1)).collect::<Vec<_>>(), [("a", 2), ("b", 1)]);
        assert_eq!(s.artists, [("X".to_string(), 2), ("Z".to_string(), 2), ("Y".to_string(), 1)]);
        assert_eq!((sum(&text, 3, now, 0).plays, sum("", 3, now, 0).ms), (4, 0));
        // three hours to the east the day has begun earlier
        assert_eq!(sum(&Entry::new(&song("a", "X"), 60_000, 99 * 86_400 + 79_000).line(), 0, now, 10_800).bars[6], 60_000);
        count(&text);
        assert_eq!([plays("a"), plays("c"), plays("none")], [2, 0, 0]);
    }

    #[test]
    fn a_song_again_is_another_play() {
        let mut spell = Spell::new(&song("a", "X"), 0);
        assert!(spell.goes("a", 1000, true) && spell.goes("a", 195_000, true) && !spell.goes("a", 300, true) && !spell.goes("b", 195_100, true));
        let mut spell = Spell::new(&song("a", "X"), 0);
        assert!(spell.goes("a", 90_000, true) && spell.goes("a", 0, true), "somebody only went back");
        assert!(spell.entry().is_none());
    }
}
