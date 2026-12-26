//! What the client knows and shows.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Named { pub name: String, pub uri: String }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub uri: String, pub name: String, pub artists: Vec<Named>, pub album: Named,
    pub cover: String, pub cover_large: String, // addresses of the small and the large picture
    pub ms: u32, pub explicit: bool, pub local: bool, pub playable: bool,
    pub added_by: String, pub added_at: String, #[serde(default)] pub released: String,
    /** of an episode: up to where it was heard, as Spotify knows it */ #[serde(default)] pub heard: u32,
}
/// The place of an episode that was heard to its end.
pub const OVER: u32 = u32::MAX;
impl Track {
    /// A part of a podcast.
    pub fn episode(&self) -> bool { self.uri.starts_with("spotify:episode:") }
    pub fn artist_names(&self) -> String { self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ") }
    /// Whether only its name is known, and the cover is the one of the list: so the public page of a mix tells it.
    pub fn bare(&self) -> bool { !self.local && self.album.uri.is_empty() }
}

/// The first songs of a list of Spotify's own that still have the cover of the list in the place of their own.
pub fn coverless(list: &List) -> Vec<String> { list.tracks.iter().filter(|t| t.bare() && t.cover == list.cover && t.uri.contains(":track:")).take(12).map(|t| t.uri.clone()).collect() }

/// Puts what is known of the same songs from elsewhere in the place of bare ones. True if something has changed.
pub fn fill<'a>(tracks: &mut [Track], known: impl IntoIterator<Item = &'a Track>) -> bool {
    if !tracks.iter().any(Track::bare) { return false; }
    let known: HashMap<&str, &Track> = known.into_iter().filter(|t| !t.bare() && !t.cover.is_empty()).map(|t| (t.uri.as_str(), t)).collect();
    let mut changed = false;
    for track in tracks.iter_mut().filter(|t| t.bare()) { if let Some(known) = known.get(track.uri.as_str()) { *track = Track { added_at: String::new(), added_by: String::new(), playable: track.playable, ..(*known).clone() }; changed = true; } }
    changed
}

/// A playlist, an album or the liked songs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub uri: String, pub name: String, pub kind: String, pub description: String, pub cover: String,
    pub people: Vec<Named>, pub faces: Vec<String>, pub followers: u32, pub mine: bool, pub snapshot: String, pub total: u32,
    pub tracks: Vec<Track>,
}

impl List {
    /// The lists of the client itself are kept with Russian words and shown in the chosen language.
    pub fn title(&self) -> &str { match self.uri.as_str() { LIKED => tr!("Любимые треки", "Liked Songs"), crate::own::OWN => tr!("Локальные треки", "Local tracks"), _ => &self.name } }
    pub fn kind_words(&self) -> &str {
        if !crate::words::english() { return &self.kind; }
        match self.kind.as_str() { "Плейлист" => "Playlist", "Открытый плейлист" => "Public playlist", "Закрытый плейлист" => "Private playlist", "Альбом" => "Album", "Сингл" => "Single", "Сборник" => "Compilation", "Подкаст" => "Podcast", "Файлы с твоего диска" => "Files from your disk", kind => kind }
    }
}

/// What the user has done with a list. Spotify still answers with the old list for a second, so the
/// change is made here at once, and the list without its snapshot is asked for a little later.
pub enum Change { Added(Vec<Track>), Removed(String), Edited(String, String) }

impl Change {
    pub fn words(&self) -> &'static str { match self { Change::Added(_) => tr!("Добавлено", "Added"), Change::Removed(_) => tr!("Убрано", "Removed"), Change::Edited(..) => tr!("Сохранено", "Saved") } }
    /// `me` has done it, just now.
    pub fn make(self, list: &mut List, now_ms: u64, me: &str) {
        let songs = matches!(self, Change::Added(_)) && list.uri != LIKED;
        if !songs { list.snapshot.clear(); } // Spotify tells the new one of a playlist whose songs were changed
        match self {
            Change::Added(tracks) => for track in tracks {
                let track = Track { added_at: stamp(now_ms), added_by: me.into(), ..track };
                if !songs { list.tracks.retain(|t| t.uri != track.uri); list.tracks.insert(0, track); continue; }
                let end = list.tracks.iter().rposition(|t| !crate::own::is_own(&t.uri)).map_or(0, |n| n + 1);
                list.tracks.insert(end, track)
            },
            Change::Removed(uri) => list.tracks.retain(|t| t.uri != uri),
            Change::Edited(name, about) => { list.name = name; if !about.is_empty() { list.description = about; } }
        }
        list.total = list.tracks.len() as u32;
    }
}

pub const LIKED: &str = "liked";

/// Whether Spotify can be asked to play this list. Others, as `spotify:webapi:…`, are only names for what plays just now.
pub fn can_start(context: &str) -> bool { context.is_empty() || context == crate::own::OWN || context.starts_with(crate::mixes::MIX) || ["playlist", "album", "artist", "show"].iter().any(|kind| context.starts_with(&format!("spotify:{kind}:"))) || context.ends_with(":collection") }

/// Something with a cover that can be opened: a playlist, an album, an artist.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card { pub uri: String, pub name: String, pub below: String, pub cover: String, pub year: String, pub round: bool, pub mine: String }

/// What the home page shows besides the playlists and the last songs. `heard`: the lists that were played last, on any device, also the ones that Spotify makes for the user.
/// `mixes`: the ones Spotify has made for the user, as far as they were seen here; `fresh`: artists the user may like, found on `day`; `seen`: up to when the files of the normal Spotify were looked through; `renewed`: the day on which the names and covers of `mixes` were asked for again.
/// `closed`: the sign-in is an older one and does not allow to see the artists and songs that are played most.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelves { pub heard: Vec<Card>, pub artists: Vec<Card>, pub albums: Vec<Card>, pub top: Vec<Track>, pub closed: bool,
    /** new albums of the artists the user hears or follows, and the day on which they were looked for */ #[serde(default)] pub released: Vec<Card>, #[serde(default)] pub asked: String,
    #[serde(default)] pub shows: Vec<Card>, #[serde(default)] pub mixes: Vec<Card>, #[serde(default)] pub fresh: Vec<Card>, #[serde(default)] pub day: String, #[serde(default)] pub seen: u64, #[serde(default)] pub renewed: String }
impl Shelves {
    /// Keeps a mix that Spotify has made for the user, so that it is found again when it was not played for long.
    pub fn keep_mix(&mut self, card: &Card) {
        if !crate::mixes::is_made(&card.uri) || card.name.is_empty() || ["Top ", "Viral ", "Топ", "Лучшие"].iter().any(|chart| card.name.starts_with(chart)) { return; }
        match self.mixes.iter_mut().find(|m| m.uri == card.uri) { Some(old) => *old = card.clone(), None => self.mixes.push(card.clone()) }
        self.mixes.sort_by_cached_key(|m| (crate::mixes::rank(&m.uri), m.name.clone()));
        self.mixes.truncate(24);
    }
}

/// What the user has played most in some span of time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tops { pub artists: Vec<Card>, pub tracks: Vec<Track> }
/// These spans, as Spotify counts them.
pub fn span_words(n: usize) -> &'static str { tr!(["Месяц", "Полгода", "Год"], ["Month", "6 months", "Year"])[n] }

/// Somebody else with Rustify, and the song they play or have played last, since when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friend { pub id: String, pub name: String, pub cover: String, pub track: Option<Track>, pub playing: bool, pub ms: u32, pub at: u64, /** they listen to what plays here */ pub with_me: bool }
impl Friend {
    /// When the song ends: the next one is told a little after it. Who has closed the program tells nothing more.
    fn end(&self) -> u64 { self.at + self.track.as_ref().map_or(0, |t| t.ms.saturating_sub(self.ms)) as u64 }
    /// Until when they are believed to listen, if nothing more is heard of them.
    fn until(&self) -> u64 { self.end() + 10_000 }
    pub fn plays(&self, now: u64) -> bool { self.playing && now < self.until() }
    /// Since when nothing plays.
    pub fn since(&self) -> u64 { if self.playing { self.end() } else { self.at } }
}
/// The friends. `link`: the code for another device of the user, `devices`: how many share the friends with this one already. `there`: this copy knows their server; `on`: the user wants them; `shown`: they see what plays here; `lost`: the server did not answer; `owner`: the owner of Rustify can be added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Circle { pub there: bool, pub on: bool, pub shown: bool, pub lost: bool, pub owner: bool, pub code: String, pub link: String, pub devices: u32, pub all: Vec<Friend> }

impl Circle {
    /// As they stand in the top bar: who listens now is first, and nobody changes the place because of a new song.
    pub fn mates(&self, now: u64) -> Vec<&Friend> {
        let mut all: Vec<&Friend> = self.all.iter().collect();
        all.sort_by_key(|f| (!f.plays(now.max(f.at)), f.name.to_lowercase(), &f.id));
        all
    }
    /// When the next friend is seen to listen no more.
    pub fn next_end(&self, now: u64) -> Option<u64> { self.all.iter().filter(|f| f.plays(now)).map(Friend::until).min() }
    pub fn songs(&self) -> String { self.all.iter().map(|f| format!("{} {}\n", f.id, f.track.as_ref().map_or("", |t| &t.name))).collect() }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found { pub words: String, pub tracks: Vec<Track>, pub albums: Vec<Card>, pub playlists: Vec<Card>, pub artists: Vec<Card>, pub shows: Vec<Card> }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device { pub id: String, pub name: String, pub kind: String, pub active: bool, pub volume: Option<u8> } // no volume: it cannot be changed from here

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Order { #[default] Own, Name, Artist, Album, Added, Length, By, Released, Plays }
impl Order {
    pub const ALL: [Order; 9] = [Order::Own, Order::Name, Order::Artist, Order::Album, Order::Added, Order::Length, Order::By, Order::Released, Order::Plays];
    pub fn key(self) -> &'static str { ["own", "name", "artist", "album", "added", "length", "by", "released", "plays"][self as usize] }
    pub fn words(self) -> &'static str { tr!(["Свой порядок", "По названию", "По исполнителю", "По альбому", "По дате добавления", "По длительности", "По добавившему", "По дате выпуска", "По прослушиваниям"], ["Custom order", "Title", "Artist", "Album", "Date added", "Duration", "Added by", "Release date", "Plays"])[self as usize] }
}

/// How a list is sorted: `turned` is the other way round than usual. Usually dates begin with the newest one, everything else with the smallest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sort { pub by: Order, pub turned: bool }
impl From<Order> for Sort { fn from(by: Order) -> Sort { Sort { by, turned: false } } }
impl Sort {
    pub fn parse(text: &str) -> Option<Sort> {
        let (key, turned) = text.strip_suffix(" turned").map_or((text, false), |t| (t, true));
        Order::ALL.into_iter().find(|o| o.key() == key).map(|by| Sort { by, turned })
    }
    pub fn key(self) -> String { format!("{}{}", self.by.key(), if self.turned { " turned" } else { "" }) }
    /// What a press on the head of a column does: sort by it, turn it round, and then the own order of the list again.
    pub fn pressed(self, by: Order) -> Sort { if self.by != by { by.into() } else if !self.turned { Sort { by, turned: true } } else { Sort::default() } }
    /// Whether the largest or newest one stands above.
    pub fn falls(self) -> bool { matches!(self.by, Order::Added | Order::Released | Order::Plays) != self.turned }
}

/// What the table of a list tells beside the name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Column { Album, By, Added, Released, Length, Plays }
impl Column {
    pub const ALL: [Column; 6] = [Column::Album, Column::By, Column::Added, Column::Released, Column::Length, Column::Plays];
    pub fn words(self) -> &'static str { tr!(["Альбом", "Добавлено пользователем", "Дата добавления", "Дата выпуска", "Длительность", "Прослушивания"], ["Album", "Added by", "Date added", "Release date", "Duration", "Plays"])[self as usize] }
    /// The same for a narrow window.
    pub fn short(self) -> &'static str { tr!(["Альбом", "Добавил", "Дата", "Выпуск", "", "Прослуш."], ["Album", "Added by", "Added", "Released", "", "Plays"])[self as usize] }
    pub fn order(self) -> Order { [Order::Album, Order::By, Order::Added, Order::Released, Order::Length, Order::Plays][self as usize] }
}

const MONTHS: [&str; 12] = ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."];
const ENGLISH_MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "2024-05-03" as "3 мая 2024 г." or "May 3, 2024"; a year alone stays as it is.
pub fn day(date: &str) -> String {
    let n: Vec<usize> = date.get(..10).unwrap_or("").split('-').filter_map(|n| n.parse().ok()).collect();
    match n[..] { [year, month @ 1..=12, day] => tr!(format!("{day} {} {year} г.", MONTHS[month - 1]), format!("{} {day}, {year}", ENGLISH_MONTHS[month - 1])), _ => date.to_string() }
}

/// A moment as Spotify writes it: "2026-12-23T16:38:25Z".
pub fn stamp(now_ms: u64) -> String {
    let (seconds, days) = (now_ms / 1000 % 86_400, (now_ms / 86_400_000) as i64 + 719_468);
    // years that begin in March, as in `ago`
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let m = (5 * rest + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    format!("{:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z", year + era * 400 + (month <= 2) as i64, rest - (153 * m + 2) / 5 + 1, seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// How long ago "2026-12-23T16:38:25Z" was, rounded as Spotify does it: after seven and a half days it is one week, after ten and a half two; after 30 days the day itself. `short` for a narrow window: "2 нед.", "29.02.24".
pub fn ago(date: &str, now_ms: u64, short: bool) -> String {
    let just = if short { tr!("сейчас", "now") } else { tr!("только что", "just now") };
    let n: Vec<i64> = date.split(['-', 'T', ':', 'Z', '.']).filter_map(|n| n.parse().ok()).collect();
    let [year, month, d, hour, minute, ..] = n[..] else { return if date == "9" { just.into() } else { String::new() } };
    // the days since 1970, with years that begin in March
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468;
    let minutes = (now_ms / 60_000) as i64 - (days * 1440 + hour * 60 + minute);
    let round = |by: i64| (minutes + by / 2) / by;
    let some = |n: i64, ru, en| trf!("{} назад", "{} ago", many(n as u32, ru, en));
    if short {
        return match minutes {
            ..1 => just.into(),
            1..60 => trf!("{minutes} мин.", "{minutes}m"),
            60..1410 => trf!("{} ч.", "{}h", round(60)),
            1410..9360 => trf!("{} дн.", "{}d", round(1440)),
            9360..43_200 => trf!("{} нед.", "{}w", round(10_080)),
            _ if crate::words::english() => format!("{} {year}", ENGLISH_MONTHS[(month - 1).clamp(0, 11) as usize]),
            _ => format!("{d:02}.{month:02}.{:02}", year % 100),
        };
    }
    match minutes {
        ..1 => just.into(),
        1..60 => some(minutes, ["минуту", "минуты", "минут"], ["minute", "minutes"]),
        60..1410 => some(round(60), ["час", "часа", "часов"], ["hour", "hours"]),
        1410..9360 => some(round(1440), ["день", "дня", "дней"], ["day", "days"]),
        9360..43_200 => some(round(10_080), ["неделю", "недели", "недель"], ["week", "weeks"]),
        _ => day(date),
    }
}

/// The rows of the list that fit the words, in this order: numbers of its tracks.
pub fn view(list: &List, sort: impl Into<Sort>, words: &str) -> Vec<usize> {
    let sort = sort.into();
    let words = words.trim().to_lowercase();
    let fits = |t: &Track| words.is_empty() || t.name.to_lowercase().contains(&words) || t.album.name.to_lowercase().contains(&words) || t.artist_names().to_lowercase().contains(&words);
    let mut rows: Vec<usize> = (0..list.tracks.len()).filter(|n| fits(&list.tracks[*n])).collect();
    let t = |n: &usize| &list.tracks[*n];
    match sort.by {
        Order::Own => {}
        Order::Name => rows.sort_by_cached_key(|n| t(n).name.to_lowercase()),
        Order::Artist => rows.sort_by_cached_key(|n| t(n).artist_names().to_lowercase()),
        Order::Album => rows.sort_by_cached_key(|n| t(n).album.name.to_lowercase()),
        Order::Added => { rows.reverse(); rows.sort_by(|a, b| t(b).added_at.cmp(&t(a).added_at)); } // the newest first
        Order::Length => rows.sort_by_key(|n| t(n).ms),
        Order::By => rows.sort_by_key(|n| list.people.iter().position(|p| p.uri == t(n).added_by)),
        Order::Released => { rows.reverse(); rows.sort_by(|a, b| t(b).released.cmp(&t(a).released)); }
        Order::Plays => rows.sort_by_cached_key(|n| std::cmp::Reverse(crate::stats::plays(&t(n).uri))),
    }
    if sort.turned { rows.reverse(); }
    rows
}

/// What the panel "queue" shows: the songs that were put there on another device, the ones that were put there here (`line`), then the list in the order that is shown.
/// `hidden` are the songs that the client itself has put into Spotify's queue to keep this order.
pub fn upcoming(queue: &[(Track, bool)], hidden: [Option<&str>; 2], line: &[Track], list: Vec<Track>) -> Vec<(Track, bool)> {
    let theirs = if list.is_empty() { queue.iter().filter(|q| !q.1).cloned().collect() } else { vec![] };
    queue.iter().filter(|q| q.1 && !hidden.contains(&Some(&q.0.uri))).cloned().chain(line.iter().map(|t| (t.clone(), true))).chain(theirs).chain(list.into_iter().map(|t| (t, false))).collect()
}

/// Where the music is: at `ms` when the clock showed `at`, moving or not.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position { pub ms: u32, pub at: u64, pub moving: bool }

impl Position {
    /// Where it is when the clock shows `now`, in a track that is `length` long.
    pub fn now(&self, now: u64, length: u32) -> u32 { (self.ms as u64 + if self.moving { now.saturating_sub(self.at) } else { 0 }).min(length as u64) as u32 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repeat { #[default] Off, Context, Track }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now { pub track: Option<Track>, pub playing: bool, pub position: Position, pub shuffle: bool, pub repeat: Repeat, pub volume: u8, pub context: String, pub saved: bool }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Lyrics { #[default] None, Loading, Missing, Timed(Vec<Line>), Plain(Vec<String>) }

/// The parts of a song: where a new one begins (milliseconds), and how loud every second is (0: not heard yet).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parts { pub marks: Vec<u32>, pub loud: Vec<u8> }

/// How a song sounds, as somebody has heard it: its length, where its parts begin, and a letter for every tenth of a second.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Curve { pub ms: u32, pub marks: Vec<u32>, pub loud: String }

/// A line that is sung from `from` to `to`. Its words with their times, or all of it as one when only the line has a time; no words: a pause.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line { pub from: u32, pub to: u32, pub words: Vec<(u32, String)> }

impl Line {
    pub fn text(&self) -> String { self.words.iter().map(|w| w.1.as_str()).collect() }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Page { #[default] Home, Search, List(String), Artist(String), Setup, Profile }

/// What Rustify opens with: the home page, the last playlist, or a page that the user has chosen, with its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Start { #[default] Home, Last, At(Page, String) }
impl Start {
    pub fn at(page: Page, name: &str) -> Start { if page == Page::Home { Start::Home } else { Start::At(page, name.split(|c: char| c.is_control() || c == ' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")) } }
    pub fn key(&self) -> &str { match self { Start::Last => "last", Start::At(Page::List(uri) | Page::Artist(uri), _) => uri, Start::At(Page::Search, _) => "search", Start::At(Page::Profile, _) => "profile", _ => "home" } }
    pub fn parse(key: &str) -> Start {
        let page = match key { "last" => return Start::Last, "search" => Page::Search, "profile" => Page::Profile, _ if key.contains(":artist:") => Page::Artist(key.into()), _ if key == LIKED || key.contains(':') => Page::List(key.into()), _ => return Start::Home };
        Start::At(page, String::new())
    }
}

/// What moves around the cover with the music: nothing, a ring as in the videos of NCS, or a light from the edge of the disc.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Around { None, Ring, #[default] Glow }
impl Around {
    pub fn key(self) -> &'static str { match self { Around::None => "off", Around::Ring => "ring", Around::Glow => "glow" } }
    pub fn parse(key: &str) -> Around { match key { "off" => Around::None, "ring" => Around::Ring, _ => Around::Glow } }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tab { #[default] Sound, Keys, Themes, Styles, Program }
impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Sound, Tab::Keys, Tab::Themes, Tab::Styles, Tab::Program];
    pub fn words(self) -> &'static str { tr!(["Звук", "Горячие клавиши", "Темы", "Стили", "Программа"], ["Sound", "Hotkeys", "Themes", "Styles", "App"])[self as usize] }
}

/// Keys that are pressed together: Alt 1, Ctrl 2, Shift 4, as Windows counts them, and the number of the last key.
pub type Combo = (u32, u32);
/// What the keys over other windows do: its name in the settings file. `key_words` tells it.
pub const KEYS: [&str; 6] = ["pause", "next", "previous", "louder", "quieter", "like"];
pub fn key_words(n: usize) -> &'static str { tr!(["Пауза", "Следующий трек", "Предыдущий трек", "Громче", "Тише", "Добавить в любимые"], ["Pause", "Next track", "Previous track", "Volume up", "Volume down", "Add to Liked Songs"])[n] }
pub const COMBOS: [Option<Combo>; 6] = [Some((3, 0x20)), Some((3, 0x27)), Some((3, 0x25)), Some((3, 0x26)), Some((3, 0x28)), Some((3, 0x4c))]; // Ctrl+Alt and the space bar, the arrows, L
pub fn combo_words((with, key): Combo) -> String {
    let last = match key {
        0x20 => tr!("Пробел", "Space").into(), 0x25 => "←".into(), 0x26 => "↑".into(), 0x27 => "→".into(), 0x28 => "↓".into(), 0x30..=0x39 | 0x41..=0x5a => (key as u8 as char).to_string(), 0x60..=0x69 => format!("Num {}", key - 0x60), 0x70..=0x87 => format!("F{}", key - 0x6f),
        0x21 => "PgUp".into(), 0x22 => "PgDn".into(), 0x23 => "End".into(), 0x24 => "Home".into(), 0x2d => "Insert".into(), 0x0d => "Enter".into(), 0x09 => "Tab".into(), 0x08 => "Backspace".into(), 0x13 => "Pause".into(),
        0x6a => "Num *".into(), 0x6b => "Num +".into(), 0x6d => "Num -".into(), 0x6e => "Num .".into(), 0x6f => "Num /".into(), 0xba => ";".into(), 0xbb => "=".into(), 0xbc => ",".into(), 0xbd => "-".into(), 0xbe => ".".into(), 0xbf => "/".into(), 0xc0 => "`".into(),
        0xdb => "[".into(), 0xdc => "\\".into(), 0xdd => "]".into(), 0xde => "'".into(), _ => trf!("клавиша {key}", "key {key}"),
    };
    [(2, "Ctrl+"), (1, "Alt+"), (4, "Shift+")].iter().filter(|m| with & m.0 != 0).map(|m| m.1).collect::<String>() + &last
}

pub const FADE: u16 = 3000; // the longest pause that fades, in milliseconds
/// The theme that is being painted: what it was before, which file it has now, and the colour that is held.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint { pub from: (String, crate::theme::Theme), pub name: Option<String>, pub theme: crate::theme::Theme, pub part: usize, pub hsv: [f32; 3] }

/// What the page with the settings shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub tab: Tab, pub quality: u8, pub normalize: bool, pub level: u8, pub device: String, pub exclusive: bool, pub cache_gb: u16, pub devices: Vec<(String, String)>, pub follow_flow: u32, pub gapless: bool, pub autoplay: bool, pub fade: u16, pub theme: String, pub themes: Vec<(String, crate::theme::Theme)>, pub autostart: bool, pub tray: bool, pub discord_all: bool, pub start: Start,
    pub paint: Option<Paint>,
    pub keys: [Option<Combo>; 6], pub taken: [bool; 6], pub waits: Option<usize>, // which of them another program has; for which one new keys are awaited
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bar { Progress, Volume, Side, Fade, Flow, Hue, Shade }

/// What the lower right part shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side { #[default] Lyrics, Queue, Devices }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field { Search, Find, Quick, Client, Key, Name, About, Song, Singer, Place, Cache, Friend, Theme, Hex }

/// A line of text that is being typed. `caret` counts letters; what lies between it and `anchor` is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input { pub text: String, pub caret: usize, pub anchor: usize }

impl Input {
    pub fn with(text: &str) -> Input { let end = text.chars().count(); Input { text: text.into(), caret: end, anchor: end } }
    fn byte(&self, letter: usize) -> usize { self.text.char_indices().nth(letter).map_or(self.text.len(), |c| c.0) }
    /// The selected letters: from the first one to the one behind the last.
    pub fn selected(&self) -> (usize, usize) { (self.caret.min(self.anchor), self.caret.max(self.anchor)) }
    pub fn part(&self, from: usize, to: usize) -> &str { &self.text[self.byte(from)..self.byte(to)] }
    pub fn insert(&mut self, words: &str) {
        let words: String = words.chars().filter(|c| !c.is_control()).collect();
        let (from, to) = self.selected();
        self.text.replace_range(self.byte(from)..self.byte(to), &words);
        self.go(from + words.chars().count(), false);
    }
    /// Removes what is selected, or everything up to the letter `to`.
    pub fn erase(&mut self, to: usize) {
        if self.caret == self.anchor { self.go(to, true); }
        self.insert("");
    }
    /// Puts the caret before the letter `to`; `select` keeps the other end of the selection.
    pub fn go(&mut self, to: usize, select: bool) { self.caret = to.min(self.text.chars().count()); if !select { self.anchor = self.caret; } }
    /// The place one letter or, with `word`, one word beside the caret.
    pub fn beside(&self, back: bool, word: bool) -> usize {
        if !word { return if back { self.caret.saturating_sub(1) } else { self.caret + 1 }; }
        let letters: Vec<char> = self.text.chars().collect();
        let mut at = self.caret;
        if back {
            while at > 0 && letters[at - 1].is_whitespace() { at -= 1; }
            while at > 0 && !letters[at - 1].is_whitespace() { at -= 1; }
        } else {
            while at < letters.len() && !letters[at].is_whitespace() { at += 1; }
            while at < letters.len() && letters[at].is_whitespace() { at += 1; }
        }
        at
    }
    /// Selects the word at the caret.
    pub fn select_word(&mut self) {
        let letters: Vec<char> = self.text.chars().collect();
        let inside = |n: usize| letters[n].is_alphanumeric();
        let (mut from, mut to) = (self.caret, self.caret);
        while from > 0 && inside(from - 1) { from -= 1; }
        while to < letters.len() && inside(to) { to += 1; }
        (self.anchor, self.caret) = (from, to);
    }
    pub fn select_all(&mut self) { (self.anchor, self.caret) = (0, self.text.chars().count()); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub words: String, pub icon: &'static str, pub on: bool, pub action: Action }
#[derive(Clone, Debug, PartialEq)]
pub struct Menu { pub at: (f32, f32), pub items: Vec<Item> }

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Back, Forward, Settings, Tab(Tab), Home, Account, Minimize, Maximize, Close,
    PlayPause, PlayList(String), PlayRow(usize), ShowPlaying, Shuffle, Repeat, ListArrow, ListMenu, OrderMenu, Add, Mix, Details,
    Row(usize), RowMenu(usize), Open(String), RowAdd(usize), TrackMenu,
    Save, Previous, Next, Before, Remove, ShowLyrics, ShowQueue, ShowDevices, Mute, Mini, FullScreen, Cinema, FoldLyrics, Lyric(u32), Words, QueueRow(usize), Device(String), Slide(Bar),
    SetOrder(Order), SortBy(Order), Columns, Column(Column), SetTheme(String), SetQuality(u8), Normalize, Level(u8), Output(String), Exclusive, CacheSize(u16), Gapless, Autoplay, Autostart, Tray, Appear, CacheFolder, Quit, SignIn, SignOut, Dashboard,
    Enqueue(Vec<String>), Copy(String), SaveTrack(Vec<String>), PickPlaylist(Vec<String>), AddTo(String, Vec<String>), RemoveTrack(String, String),
    RemoveChosen, ChooseNone, Doubles, Found(usize), Drop(Spot), Large, Around(Around), StarsBeat, Language, StartWith(Start), PickStart, KeepStart, DropStart, MovePick, DiscordAll(bool), Rebind(usize), KeysBack, ThemesFolder, Paint, NewTheme, PaintPart(usize), PaintStars, PaintDone, PaintBack, DropTheme(String), SendTheme(String), TakeTheme, CopyWords(&'static str),
    SaveKey, ForgetKey, HaveIt, SkipHello, OpenSpotify, Browse(Field), WantDesktop, WantAutostart, PutHere, Invite, Update, InstallUpdate, AllNews,
    Wave, SaveCut, CutEnd(bool), Look, DeleteCut, TryCut, CloseCut,
    EditSong(String), PickCover, PasteCover, SaveSong, Shift(i32),
    Profile, Span(usize), FriendsOn, FriendsOff, FriendsShown, CopyCode, LinkPhone, AddFriend, AddOwner, PlayFriend(String), /** listen together with a friend, or alone again */ With(String), Mate(String), FriendMenu(String), DropFriend(String),
    /** an album, a playlist or an artist in the library */ Keep(String), NewPlaylist(Vec<String>), DropList(String), DropListNow(String),
    /** seconds */ Jump(i32), /** older episodes */ Older(String),
    /** the time for the own numbers */ Counted(usize), /** a song of them */ Again(usize), UnderMenu, /** the meaning, else the reading */ Under(bool), SleepMenu, /** minutes; 0: not any more */ Sleep(u32), SleepSong,
    Focus(Field), SaveDetails, CloseMenu, CloseDialog, /** beside an open dialog, which closes it */ Behind, Nothing,
}

/// When the music turns itself off: never, at this moment (milliseconds), at the end of the song.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sleep { #[default] Off, At(u64), Song }

/// Something that the quick search has found: a playlist, or a song and its list.
#[derive(Clone, Debug, PartialEq)]
pub enum Quick { List(Card), Song(String, Box<Track>) }
/// The window of the quick search; `at` is the row that Enter takes, the one behind the last asks Spotify.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Finder { pub found: Vec<Quick>, pub at: usize }

/// Where songs can be carried: before a row of the list or of the queue, to a playlist, to the end of what was put in between.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot { Row(usize), Queue(usize), List(String), Line }
/// Songs that the mouse carries: `rows` are their numbers in the open list, `from` is the row of the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry { pub words: String, pub rows: Vec<usize>, pub tracks: Vec<Track>, pub from: Option<usize>, pub over: Option<Spot> }

/// The installation: where an older one lies, what is wanted, whether it is at work, and what went wrong.
#[derive(Clone, Debug, Default)]
pub struct Install { pub found: Option<String>, pub desktop: bool, pub autostart: bool, pub busy: bool, pub wrong: String }

#[derive(Default)]
pub struct State {
    pub width: f32, pub height: f32, pub mini: bool, pub cinema: bool, // the window in units
    pub page: Page, pub back: Vec<Page>, pub forward: Vec<Page>,
    pub lists: HashMap<String, List>, pub loudness: f32, pub order: Sort, pub columns: [bool; 6], pub rows: Vec<usize>, pub gap: Option<(Vec<usize>, f32)>,
    pub cards: Vec<Card>, pub recent: Vec<Track>, pub shelves: Shelves, pub found: Found, pub artists: HashMap<String, (Card, Vec<Card>)>, pub add_to: Option<Named>,
    pub now: Now, pub next: Option<Track>, pub prev: Option<Track>, pub before: Vec<Track>, pub playing_row: Option<usize>, pub queue: Vec<(Track, bool)>, pub upcoming: Vec<(Track, bool)>, pub left_at: String, pub devices: Vec<Device>, pub away: Option<String>, pub tier: String,
    // away: another device plays what is shown; its name, empty until it is known
    pub line: Vec<Track>, // what the user has put in between here
    pub mix: Vec<String>, pub mix_of: (String, bool), // another order of the list that plays, by chance or by hand; of which list, and whether by chance
    pub chosen: std::collections::BTreeSet<usize>, pub doubles: bool, // tracks of the open list; whether only its copies are shown
    pub owned: HashMap<String, Option<Vec<String>>>, // songs of the page that the user's playlists have: the same version, or which others
    pub carry: Option<Carry>, pub finder: Option<Finder>,
    pub tops: [Option<Tops>; 3], pub span: usize, pub followed: Vec<Card>, pub circle: Circle, // the page of the user
    pub strip: bool, // the small window is the narrow player, not the one with the lyrics
    pub around: Around, pub stars_beat: bool, pub setup: Setup, // the cover and the stars move with the music
    pub side: Side, pub lyrics: Lyrics, pub lyrics_folded: bool, pub scroll: f32, pub side_scroll: f32, pub words_high: f32, // how high the lyrics are
    pub cached: std::collections::HashSet<String>, // tracks that were played here
    pub files: HashMap<String, std::path::PathBuf>, // where the tracks from the disk lie
    pub busy: bool, pub limit: Option<std::time::Instant>, /* until then Spotify answers no more questions of some kind */ pub unfound: bool, pub signed_in: bool, pub me: Card, pub people: BTreeMap<String, String>, pub message: String,
    pub inputs: HashMap<Field, Input>, pub focus: Option<Field>, pub caret_hidden: bool, pub menu: Option<Menu>, pub dialog: bool, pub making: Option<Vec<String>>, // the dialog is for a new playlist with these songs
    pub kept: HashMap<String, bool>, pub renew: bool, // what is in the library, as far as it is known; the sign-in is an older one that does not allow to change it
    pub picking: bool, pub pick_at: Option<(f32, f32)>, // the user looks for the page that Rustify shall open with; where the little window for it was moved to: its middle and its top
    pub first: bool, pub no_key: bool, pub unpaired: bool, pub site: bool, pub have: bool, pub refused: bool, pub guest: bool, pub hello: Option<f32>, // the first start: what Soloist still needs; a page of Spotify's site was opened for the step; the user has already what the step wants; the account is not allowed to use the Spotify app; that app belongs to a friend; how many seconds the greeting has lasted
    pub spotify: bool, pub slow: bool, // the app of Spotify is on this computer; it was not connected for a minute
    pub install: Option<Install>, // the window is the one of the installation
    pub update: bool, pub ask_update: bool, pub news: (String, Vec<String>), // a new version lies ready; the question about it is open; its number and what is new in it
    pub parts: Parts, pub cuts: Vec<crate::cuts::Cut>, pub cutter: Option<crate::cuts::Cutter>, pub wave: crate::listen::Wave, pub rough: Vec<u8>, // of the song that plays
    pub editing: Option<(String, String)>, // the file whose name and cover are being changed: its address and the cover
    pub sleep: Sleep,
    pub with: Option<String>, // the friend whose music is played here too
    pub counted: Option<crate::stats::Summary>, pub counted_span: usize, // what was listened to here
    pub under: Vec<String>, pub under_on: bool, // what stands under the lines of the lyrics
    pub places: HashMap<String, u32>, // up to where the episodes were heard here
    pub shift: i32, // milliseconds by which the lyrics of this song come later than written
    pub mouse: (f32, f32), pub hits: Vec<(crate::draw::Rect, Action)>, pub hover: Vec<(Action, f32)>, pub now_ms: u64, // hover: what is lit by the mouse, and how much
}

impl State {
    /// Which step of the sign-in is on the screen, 0 for none, and what it looks like. What Soloist still waits for behind a step does not change it.
    pub fn step(&self) -> (u8, [bool; 4]) {
        let step = if self.no_key { 1 } else if !self.signed_in { 2 } else if self.unpaired { 3 } else { 0 };
        let filled = match step { 1 => !self.typed(Field::Key).trim().is_empty(), 2 => self.typed(Field::Client).trim().len() == 32, _ => false };
        (step, if step == 0 { [false; 4] } else { [self.site, self.refused, self.slow, filled] })
    }
    /// The steps of the first start have the whole window for themselves.
    pub fn starting(&self) -> bool { self.first && (self.no_key || !self.signed_in || self.unpaired) && !self.mini && !self.cinema }
    /// Whether an album, a playlist or an artist is in the user's library.
    /// Where an episode goes on.
    pub fn place_of(&self, track: &Track) -> u32 { self.places.get(&track.uri).copied().unwrap_or(track.heard) }
    pub fn is_kept(&self, uri: &str) -> bool { if uri.contains(":playlist:") { self.cards.iter().any(|c| c.uri == uri) } else { self.kept.get(uri).copied().unwrap_or(false) } }
    /// Whether the user has made this playlist; one that is only shared with them they cannot delete.
    pub fn is_theirs(&self, uri: &str) -> bool { !self.me.uri.is_empty() && self.cards.iter().any(|c| c.uri == uri && c.mine == self.me.uri) }
    pub fn list(&self) -> Option<&List> { if let Page::List(uri) = &self.page { self.lists.get(uri) } else { None } }
    /// What the open page is called; empty while it is not known yet.
    pub fn page_name(&self) -> &str { self.name_of(&self.page) }
    pub fn name_of<'a>(&'a self, page: &Page) -> &'a str {
        let card = |uri: &str| self.cards.iter().chain(&self.shelves.heard).chain(&self.shelves.albums).chain(&self.shelves.artists).find(|c| c.uri == uri).map_or("", |c| c.name.as_str());
        match page {
            Page::Home => tr!("Главная", "Home"), Page::Search => tr!("Поиск", "Search"), Page::Setup => tr!("Настройки", "Settings"), Page::Profile => tr!("Профиль", "Profile"),
            Page::List(uri) if uri == LIKED => tr!("Любимые треки", "Liked Songs"),
            Page::List(uri) if uri == crate::own::OWN => tr!("Локальные треки", "Local tracks"),
            Page::List(uri) => self.lists.get(uri).map(|l| l.title()).filter(|n| !n.is_empty()).unwrap_or_else(|| card(uri)),
            Page::Artist(uri) => self.artists.get(uri).map(|a| a.0.name.as_str()).filter(|n| !n.is_empty()).unwrap_or_else(|| card(uri)),
        }
    }
    /// The name of somebody who has added a song.
    pub fn person(&self, id: &str) -> &str {
        let named = self.people.get(id).map(String::as_str).or_else(|| self.lists.values().flat_map(|l| &l.people).find(|p| p.uri == id).map(|p| p.name.as_str()));
        if id.is_empty() { "" } else { named.filter(|n| !n.is_empty()).unwrap_or(if self.me.uri == id { &self.me.name } else { "—" }) }
    }
    pub fn typed(&self, field: Field) -> &str { self.inputs.get(&field).map_or("", |i| i.text.as_str()) }
    /// The two lists of songs on the home page or the one of the user: played most, and last. Their rows are counted on.
    pub fn tables(&self) -> (&[Track], &[Track]) { (if self.page == Page::Profile { self.tops[self.span].as_ref().map_or(&[], |t| &t.tracks) } else { &self.shelves.top }, &self.recent) }
    /// The track in the `n`-th row of the page.
    pub fn track_at(&self, n: usize) -> Option<&Track> {
        match &self.page { Page::List(_) => self.list()?.tracks.get(*self.rows.get(n)?), Page::Search => self.found.tracks.get(n), Page::Home | Page::Profile => { let (top, recent) = self.tables(); top.iter().chain(recent).nth(n) } Page::Artist(_) | Page::Setup => None }
    }
    /// Whether the right column shows where the carried songs can be put.
    pub fn takes(&self) -> bool { self.side != Side::Queue && self.carry.as_ref().is_some_and(|c| c.from.is_none()) }
    /// Whether songs can be taken out of the open list.
    pub fn can_edit(&self) -> bool { self.list().is_some_and(|l| l.uri == crate::own::OWN || l.mine && (l.uri.contains(":playlist:") || l.uri == "demo")) }
    /// Whether the song that plays is in the open list, but not in the part that is seen: then on which side.
    pub fn away(&self) -> Option<bool> {
        let (n, area) = (self.playing_row? as f32, crate::ui::page_area(self));
        let y = crate::ui::playlist::FIRST - self.scroll + n * crate::ui::playlist::ROW;
        if self.mini || self.cinema || self.list().is_none() { None } else if y + 30.0 < area.y + 36.0 { Some(true) } else if y + 20.0 > area.bottom() { Some(false) } else { None }
    }
    pub fn can_play(&self, track: &Track) -> bool { if track.local { self.files.contains_key(&track.uri) } else { track.playable } }
    /// Whether one of the user's own playlists has this track.
    pub fn is_mine(&self, uri: &str) -> bool { self.lists.values().any(|l| l.mine && l.uri.contains(":playlist:") && l.tracks.iter().any(|t| t.uri == uri)) }
    /// Looks which songs of the page are in the user's own playlists already, also in another version. Not in these playlists themselves.
    pub fn find_owned(&mut self) {
        let page: Vec<&Track> = match &self.page {
            Page::List(uri) if uri != LIKED && uri != crate::own::OWN => self.list().filter(|l| !l.mine).map_or(vec![], |l| l.tracks.iter().collect()),
            Page::Search => self.found.tracks.iter().collect(),
            Page::Home | Page::Profile => { let (top, recent) = self.tables(); top.iter().chain(recent).collect() }
            _ => vec![],
        };
        let own = self.lists.values().filter(|l| l.mine && l.uri.contains(":playlist:")).flat_map(|l| &l.tracks);
        self.owned = if page.is_empty() { HashMap::new() } else { crate::order::owned(own, page.into_iter()) };
    }
    /// The next or the previous tracks of a list in the order that is shown, when Spotify itself would take others.
    /// After a song that the user has put in between, the list goes on where it was left.
    pub fn in_order(&self, list: &List, sort: impl Into<Sort>, back: bool, count: usize) -> Vec<Track> {
        let sort = sort.into();
        let mixed = !self.mix.is_empty() && self.mix_of.0 == list.uri;
        if !self.orders(list, sort) { return vec![]; }
        let rows = if mixed {
            let places: HashMap<&str, usize> = list.tracks.iter().enumerate().map(|(n, t)| (t.uri.as_str(), n)).collect();
            self.mix.iter().filter_map(|u| places.get(u.as_str()).copied()).collect()
        } else { view(list, sort, "") };
        let row = |uri: &str| rows.iter().position(|n| list.tracks[*n].uri == uri);
        let Some(at) = row(&self.left_at) else { return vec![] };
        let between = self.now.track.as_ref().is_some_and(|t| t.uri != self.left_at); // then the way back leads to the song before it
        let end = if !back && self.now.repeat == Repeat::Off && self.setup.autoplay { rows.len() - at } else { rows.len() }; // a mix follows the last song, not the first one again
        (if back && between { 0 } else { 1 }..end).map(|i| &list.tracks[rows[(if back { at + rows.len() - i } else { at + i }) % rows.len()]]).filter(|t| self.can_play(t)).take(count).cloned().collect()
    }
    /// Whether the client says what comes, and not Spotify itself.
    pub fn orders(&self, list: &List, sort: impl Into<Sort>) -> bool {
        let mixed = !self.mix.is_empty() && self.mix_of.0 == list.uri;
        mixed || !self.now.shuffle && (sort.into().by != Order::Own || crate::mixes::is_shown_otherwise(&list.uri) || list.tracks.iter().any(|t| t.local && self.can_play(t)))
    }
    pub fn position(&self) -> u32 {
        self.now.position.now(self.now_ms, self.now.track.as_ref().map_or(0, |t| t.ms))
    }

    /// How long the song that plays is; never 0.
    pub fn length(&self) -> u32 { self.now.track.as_ref().map_or(0, |t| t.ms).max(1) }

    /// Goes to another page; the arrow back leads here again.
    pub fn leave(&mut self, to: Page) {
        if to == self.page { return; }
        self.back.push(std::mem::replace(&mut self.page, to));
        self.forward.clear();
    }
    /// The arrows back and forward. True if there was somewhere to go.
    pub fn travel(&mut self, back: bool) -> bool {
        let (from, to) = if back { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let Some(page) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.page, page));
        true
    }
}

/// "3:07", "1:02:07"
pub fn clock(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// "1 трек", "2 трека", "5 треков"; "1 track", "2 tracks"
pub fn many(n: u32, [one, few, many]: [&str; 3], [single, plural]: [&str; 2]) -> String {
    if crate::words::english() { return format!("{n} {}", if n == 1 { single } else { plural }); }
    let word = match (n % 10, n % 100) { (1, x) if x != 11 => one, (2..=4, x) if !(12..=14).contains(&x) => few, _ => many };
    format!("{n} {word}")
}
pub fn episodes(n: u32) -> String { many(n, ["выпуск", "выпуска", "выпусков"], ["episode", "episodes"]) }
pub fn tracks(n: u32) -> String { many(n, ["трек", "трека", "треков"], ["track", "tracks"]) }

/// A made-up playlist, to look at the window without an account. Its covers are cut from assets/demo.png.
#[cfg(any(test, feature = "demo"))]
pub fn demo() -> State {
    let cut = |x, y, w, h| format!("demo:{x},{y},{w},{h}");
    let named = |name: &str| Named { name: name.into(), uri: String::new() };
    let rows = [("Полночный трамвай", "Северный ветер", 196, false), ("Записано на кухне", "", 138, false), ("Маяк", "Северный ветер", 127, false), ("Paper Planets", "Low Tide", 135, false), ("Снег в наушниках", "Северный ветер", 183, false),
        ("Slow Motion Rain", "Low Tide", 138, false), ("Дом у воды", "Тихий час", 251, false), ("Neon Garden", "Low Tide, Mira", 194, true), ("Second Moon", "Mira", 85, true), ("Последний этаж", "", 100, false)];
    let mut tracks: Vec<Track> = rows.iter().enumerate().map(|(i, (name, artist, s, explicit))| Track {
        uri: format!("demo:{i}"), name: name.to_string(), artists: if artist.is_empty() { vec![] } else { vec![named(artist)] },
        cover: if i == 1 { String::new() } else if i == 9 { cut(90, 466, 44, 44) } else { cut(90, [466, 0, 589, 651, 712, 774, 835, 896, 958][i], 44, 44) }, ms: s * 1000, explicit: *explicit, local: i == 1, playable: i != 1, ..Default::default()
    }).collect();
    tracks.extend((10..457).map(|i| Track { uri: format!("demo:{i}"), name: format!("Трек {}", i + 1), ms: 128_800, playable: true, ..Default::default() }));
    let list = List { uri: "demo".into(), name: "Ночная дорога".into(), kind: "Открытый плейлист".into(), cover: cut(36, 116, 140, 140), people: vec![named("Аня"), named("Лёша")], faces: vec![cut(236, 214, 22, 22)], followers: 1, mine: true, total: 457, tracks, ..Default::default() };
    let words = ["", "Город гаснет за окном", "Мы уходим далеко", "Дальше, дальше, дальше, дальше", "Город гаснет за окном", "Мы уходим далеко", "", "Дальше, дальше, дальше, дальше", "Город гаснет за окном", "Мы уходим далеко", "", "Дальше"];
    State {
        page: Page::List("demo".into()), rows: (0..457).collect(), order: Order::Added.into(), columns: [false, true, true, false, true, std::env::args().any(|a| a == "--library")], back: vec![Page::Home], cached: list.tracks.iter().filter(|t| !t.local).map(|t| t.uri.clone()).collect(), lists: HashMap::from([("demo".into(), list)]),
        now: Now { track: Some(Track { uri: "demo:300".into(), name: "Над облаками".into(), artists: vec![named("Северный ветер")], cover: cut(107, 294, 39, 49), cover_large: cut(640, 76, 242, 242), ms: 129_000, playable: true, ..Default::default() }),
            playing: true, position: Position { ms: 104_800, at: 0, moving: false }, shuffle: true, volume: 100, context: "demo".into(), saved: true, ..Default::default() },
        next: Some(Track { name: "Тёплый свет".into(), artists: vec![named("Тихий час")], cover: cut(579, 954, 52, 52), ..Default::default() }),
        lyrics: Lyrics::Timed(words.iter().cycle().take(12).enumerate().map(|(i, l)| Line { from: 200_000 + i as u32, to: 200_001 + i as u32, words: vec![(200_000 + i as u32, l.to_string())] }).collect()), side_scroll: 38.0, stars_beat: true, me: Card { name: "Аня".into(), ..Default::default() }, signed_in: true, busy: true, mouse: (-1.0, -1.0), ..Default::default()
    }
}

/// The demonstration with a song that runs: words with times, a pause, a line of two rows.
#[cfg(feature = "demo")]
pub fn song() -> State {
    let mut state = demo();
    let rows = [(3000, 6000, "Фонари плывут назад по одному"), (6200, 9000, "Every window holds a light"), (9000, 14_000, ""), (14_000, 21_000, "И пока дорога тянется до самого рассвета, никуда не нужно торопиться"),
        (21_500, 24_000, "Просто едем"), (24_000, 27_000, "дальше"), (27_000, 30_000, "сквозь ночной туман"), (30_000, 34_000, "туда, где тихо"), (34_000, 38_000, "и видно каждую звезду"), (38_000, 60_000, "")];
    state.lyrics = Lyrics::Timed(rows.iter().map(|(from, to, text)| {
        let words: Vec<&str> = text.split_inclusive(' ').collect();
        Line { from: *from, to: *to, words: words.iter().enumerate().map(|(i, w)| (from + (to - from) * i as u32 / words.len() as u32, w.to_string())).collect() }
    }).collect());
    for (n, track) in state.lists.get_mut("demo").unwrap().tracks.iter_mut().enumerate() {
        (track.added_by, track.added_at) = (["Аня", "Лёша"][n % 2].into(), format!("2026-{:02}-{:02}T12:00:00Z", 12 - n / 40, 28 - n % 27));
        if track.local { track.uri = format!("file:{n}"); } // its cover can be changed
        (track.album.name, track.released) = (format!("Альбом {}", n * 7 % 50), format!("20{:02}-0{}-15", 10 + n % 16, 1 + n % 9));
    }
    for n in [3, 6, 3] { let copy = state.lists["demo"].tracks[n].clone(); state.lists.get_mut("demo").unwrap().tracks.push(copy); } // to be found as copies
    state.files = state.lists["demo"].tracks.iter().filter(|t| t.local).map(|t| (t.uri.clone(), "demo.mp3".into())).collect();
    state.now.position = Position { ms: 2000, at: sky::now_ms() as u64, moving: true };
    state.side_scroll = 0.0;
    state.busy = false;
    state.parts = Parts { marks: vec![14_000, 31_000, 52_000, 68_500, 90_000, 111_000], loud: (0..129).map(|s| (120.0 + 60.0 * ((s / 17 % 2) as f32) + 50.0 * (s as f32 * 1.7).sin()) as u8).collect() };
    state.cuts = vec![(68_500, 90_000)];
    let card = |n: usize, name: &str, round: bool| { let track = &state.lists["demo"].tracks[n]; Card { uri: format!("demo:card{n}{round}"), name: name.into(), below: if round { String::new() } else { track.artist_names() }, cover: track.cover.clone(), round, ..Default::default() } };
    let heard = [(0, "Открытия недели"), (2, "Микс дня 1"), (3, "Paper Planets, радио"), (4, "Ночная дорога"), (5, "Для пробежки"), (6, "Тихий час")].iter().map(|(n, name)| card(*n, name, false)).chain([Card { uri: LIKED.into(), ..Default::default() }]).collect();
    let artists = ["Северный ветер", "Low Tide", "Тихий час", "Mira", "Second Moon"].iter().enumerate().map(|(n, name)| card(n + 2, name, true)).collect();
    let albums = ["Маяк", "Paper Planets", "Снег", "Slow Motion", "Дом у воды", "Neon"].iter().enumerate().map(|(n, name)| card(n + 2, name, false)).collect();
    state.shelves = Shelves { shows: vec![], released: vec![], asked: String::new(), heard, artists, albums, top: state.lists["demo"].tracks[2..7].to_vec(), closed: std::env::args().any(|a| a == "--closed"),
        mixes: ["Daily Mix 1", "Daily Mix 2", "Discover Weekly", "Радар новинок"].iter().enumerate().map(|(n, name)| Card { uri: format!("spotify:playlist:37i9dQZF1E3demo{n}"), ..card(n + 3, name, false) }).collect(),
        fresh: ["Second Moon", "Снег", "Neon", "Маяк"].iter().enumerate().map(|(n, name)| card(n + 4, name, true)).collect(), day: String::new(), seen: 0, renewed: String::new() };
    state.recent = state.lists["demo"].tracks[7..9].to_vec();
    state.tops = [Some(Tops { artists: state.shelves.artists.clone(), tracks: state.lists["demo"].tracks[2..12].to_vec() }), Some(Tops { artists: state.shelves.fresh.clone(), tracks: state.lists["demo"].tracks[12..30].to_vec() }), None];
    state.followed = state.shelves.fresh.iter().chain(&state.shelves.artists).cloned().collect();
    // the first steps, to look at them
    let step = |word: &str| std::env::args().any(|a| a == word);
    if step("--key") { (state.first, state.no_key, state.signed_in) = (true, true, false); } else if step("--invited") { (state.first, state.signed_in) = (true, false); state.inputs.insert(Field::Client, Input::with("0123456789abcdef0123456789abcdef")); } else if step("--client") { (state.first, state.signed_in) = (true, false); } else if step("--pair") { (state.first, state.unpaired, state.spotify) = (true, true, true); }
    (state.site, state.refused) = (step("--site"), step("--refused")); if step("--photo") { state.me.cover = state.lists["demo"].tracks[0].cover.clone(); }
    if step("--owned") { // a mix with songs that the user has already
        let mix = state.lists.get_mut("demo").unwrap();
        (mix.mine, mix.name) = (false, "Микс дня 1".into());
        let mut own = mix.tracks[..9].to_vec();
        for (track, kind) in own.iter_mut().zip([" - Slowed", "", "", " (Ultra Slowed)", " - Slowed + Reverb", "", " - Second Drop Super Slowed Reverb Version", " (Sped Up)", " - Super Slowed"]) { track.uri += "own"; track.name += kind; }
        mix.tracks[4].name += " - Super Slowed"; mix.tracks[5].name += " - Slowed";
        own[7].uri = "demo:7".into(); own.remove(2);
        state.lists.insert("spotify:playlist:own".into(), List { uri: "spotify:playlist:own".into(), mine: true, tracks: own, ..Default::default() });
        state.find_owned();
    }
    let friend = |n: usize, name: &str, track: Option<usize>, playing, ago: u64| Friend { with_me: false, id: n.to_string(), name: name.into(), cover: if n % 2 == 0 { state.lists["demo"].tracks[n].cover.clone() } else { String::new() }, track: track.map(|t| state.lists["demo"].tracks[t].clone()), playing, ms: 0, at: sky::now_ms() as u64 - ago * 60_000 };
    let all = vec![friend(1, "Лёша", Some(4), true, 0), friend(2, "Аня с очень длинным именем, которое никуда не помещается", Some(8), true, 1), friend(3, "midnight driver", Some(6), false, 12), friend(4, "Кот", Some(9), false, 60 * 30), friend(5, "Новенький", None, false, 0)];
    state.circle = Circle { there: true, on: step("--friends") || step("--alone"), shown: true, lost: step("--lost"), owner: true, code: "K7M29QXP4T".into(), link: if step("--link") { "4HV9ZC2T".into() } else { String::new() }, devices: step("--linked") as u32, all: if step("--friends") { all } else { vec![] } };
    state.update = step("--update");
    if step("--paint") { state.page = Page::Setup; state.setup.tab = Tab::Themes; state.setup.themes = vec![("Моя тема".into(), Default::default()), ("Звёздная ночь".into(), Default::default())]; state.setup.theme = "Моя тема".into(); }
    if step("--liked") {
        let list = state.lists.remove("demo").unwrap();
        state.lists.insert(LIKED.into(), List { uri: LIKED.into(), mine: false, kind: "Плейлист".into(), ..list });
        (state.page, state.now.context) = (Page::List(LIKED.into()), crate::ui::playlist::context_of(LIKED, &state.me.uri));
    }
    if step("--library") { // with a made-up Spotify at RUSTIFY_API: an account that has a playlist and follows somebody
        state.me.uri = "anya".into();
        let mine = |n: usize, name: &str, of: &str| Card { uri: format!("spotify:playlist:{}", n.to_string().repeat(22)), name: name.into(), below: of.into(), mine: of.into(), cover: state.lists["demo"].tracks[n].cover.clone(), ..Default::default() };
        state.cards = vec![mine(3, "Дорога домой", "anya"), mine(4, "Чужой плейлист", "kot")];
        state.page = Page::Home;
    }
    if step("--hello") { (state.first, state.no_key, state.hello) = (true, true, Some(0.0)); }
    state
}

/// The demonstration with names in many scripts and a line that is being sung.
#[cfg(any(test, feature = "demo"))]
pub fn sheet() -> State {
    let mut state = demo();
    let names = ["Ёжик и ёлка — «Ночь» № 5", "Звёзды 🌌✨ падают 😴🔥", "أغنية عربية جميلة", "夜に駆ける・星空の歌", "한국어 노래 제목", "שיר בעברית", "Ελληνικό τραγούδι", "เพลงไทยเพราะมาก", "Zażółć gęślą jaźń ƒ ß ñ", "Příliš žluťoučký kůň"];
    for (track, name) in state.lists.get_mut("demo").unwrap().tracks.iter_mut().zip(names) { track.name = name.into(); }
    state.playing_row = Some(1);
    state.now.position.ms = 1000;
    if let Lyrics::Timed(lines) = &mut state.lyrics { lines[3].from = 0; lines[4].words[0].1 = "Очень длинная строка песни, которой мало одной линии, поэтому она переносится".into(); }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_in_order() {
        let t = |name: &str, day: &str, ms| Track { name: name.into(), added_at: day.into(), ms, ..Default::default() };
        let list = List { tracks: vec![t("б", "1", 3), t("А", "2", 1), t("в", "2", 2)], ..Default::default() };
        assert_eq!([Order::Own, Order::Name, Order::Added, Order::Length].map(|o| view(&list, o, "")), [vec![0, 1, 2], vec![1, 0, 2], vec![2, 1, 0], vec![1, 2, 0]]);
        assert_eq!(view(&list, Order::Own, " Б"), [0]);
        assert_eq!(view(&list, Order::Name, "").into_iter().rev().collect::<Vec<_>>(), view(&list, Sort { by: Order::Name, turned: true }, ""));
        // three presses on the head of a column lead back to where it was
        let presses = (0..3).scan(Sort::default(), |s, _| { *s = s.pressed(Order::Added); Some((*s, s.falls())) }).collect::<Vec<_>>();
        assert_eq!(presses, [(Sort { by: Order::Added, turned: false }, true), (Sort { by: Order::Added, turned: true }, false), (Sort::default(), false)]);
        for sort in [Sort { by: Order::Released, turned: true }, Order::By.into()] { assert_eq!(Sort::parse(&sort.key()), Some(sort)); }
    }

    #[test]
    fn stamps_are_as_spotify_writes_them() { assert_eq!([0, 951_782_400_000, 1_798_043_905_000, 1_798_761_599_999].map(stamp), ["1970-01-01T00:00:00Z", "2000-02-29T00:00:00Z", "2026-12-23T16:38:25Z", "2026-12-31T23:59:59Z"]); }

    #[test]
    fn a_step_stays_while_soloist_gets_ready_behind_it() {
        let mut state = State { first: true, no_key: true, ..Default::default() };
        assert_eq!(state.step().0, 1);
        state.no_key = false;
        let second = state.step();
        state.unpaired = true; // Soloist has started and is not signed in yet
        assert_eq!((second.0, state.step()), (2, second));
        state.signed_in = true;
        assert_eq!(state.step().0, 3);
        state.unpaired = false;
        assert_eq!(state.step(), (0, [false; 4]));
    }

    #[test]
    fn combos_in_words() { assert_eq!([(3, 0x20), (6, 0x4c), (0, 0x78), (1, 0x64)].map(combo_words), ["Ctrl+Alt+Пробел", "Ctrl+Shift+L", "F9", "Alt+Num 4"]); }

    #[test]
    fn weeks_are_rounded_as_in_spotify() {
        let now = 1_798_047_956_000; // 2026-12-23 17:45:56, compared with the user's Spotify at that time
        assert_eq!(["2026-12-14T22:17:12Z", "2026-12-11T16:12:15Z", "2026-12-11T09:46:20Z"].map(|d| ago(d, now, false)), ["1 неделю назад", "2 недели назад", "2 недели назад"]);
        assert_eq!(["2026-12-17T05:00:00Z", "2026-12-17T05:50:00Z", "2026-11-24T00:00:00Z", "2026-12-22T17:00:00Z"].map(|d| ago(d, now, true)), ["1 нед.", "6 дн.", "4 нед.", "1 дн."]);
    }

    #[test]
    fn dates_in_words() {
        let now = 1_798_043_905_000; // 2026-12-23 16:38:25
        let brief = |date| ago(date, now, true);
        assert_eq!([brief("2026-12-23T16:38:00Z"), brief("2026-12-21T10:00:00Z"), brief("2026-12-09T10:00:00Z"), brief("2024-02-29T10:00:00Z")], ["сейчас", "2 дн.", "2 нед.", "29.02.24"]);
        let ago = |date| ago(date, now, false);
        assert_eq!([ago("2026-12-23T16:38:00Z"), ago("2026-12-23T15:38:00Z"), ago("2026-12-21T10:00:00Z"), ago("2026-12-09T10:00:00Z"), ago("2026-12-16T10:00:00Z"), ago("2024-02-29T10:00:00Z")], ["только что", "1 час назад", "2 дня назад", "2 недели назад", "1 неделю назад", "29 февр. 2024 г."]);
        assert_eq!([ago("9"), ago(""), day("2024"), day("2024-05-03"), day("")], ["только что", "", "2024", "3 мая 2024 г.", ""]);
    }

    #[test]
    fn the_end_is_the_end_when_a_mix_follows() {
        let t = |uri: &str| Track { uri: uri.into(), playable: true, ..Default::default() };
        let list = List { uri: "l".into(), tracks: ["a", "b", "c"].map(t).into(), ..Default::default() };
        let mut state = State { left_at: "c".into(), mix: ["a", "b", "c"].map(String::from).into(), mix_of: ("l".into(), true), ..Default::default() };
        assert_eq!(state.in_order(&list, Order::Own, false, 9).len(), 2, "without autoplay it begins again");
        state.setup.autoplay = true;
        assert!(state.orders(&list, Order::Own) && state.in_order(&list, Order::Own, false, 9).is_empty());
        state.left_at = "a".into();
        assert_eq!(state.in_order(&list, Order::Own, false, 9).len(), 2, "no wrap, but all that is left");
        (state.left_at, state.now.repeat) = ("c".into(), Repeat::Context);
        assert_eq!(state.in_order(&list, Order::Own, false, 9).len(), 2);
    }

    #[test]
    fn next_follows_the_shown_order() {
        let t = |uri: &str, day: &str, local| Track { uri: uri.into(), added_at: day.into(), local, playable: true, ..Default::default() };
        let list = List { tracks: vec![t("a", "1", false), t("b", "2", true), t("c", "3", false), t("d", "4", false)], ..Default::default() };
        let mut state = State { now: Now { track: Some(t("c", "", false)), ..Default::default() }, left_at: "c".into(), ..Default::default() };
        let go = |s: &State, order, back| s.in_order(&list, order, back, 1).pop().map(|t| t.uri);
        assert_eq!((go(&state, Order::Added, false), go(&state, Order::Added, true)), (Some("a".into()), Some("d".into()))); // the file from the disk is skipped
        assert_eq!(go(&state, Order::Own, false), None);
        (state.now.track, state.left_at) = (Some(t("a", "", false)), "a".into());
        assert_eq!(go(&state, Order::Added, false), Some("d".into()));
        assert_eq!(state.in_order(&list, Order::Added, false, 9).iter().map(|t| t.uri.as_str()).collect::<String>(), "dc");
        state.files.insert("b".into(), "b.mp3".into()); // now the file is there: Spotify's own order would leave it out
        assert_eq!([Order::Added, Order::Own].map(|o| state.in_order(&list, o, false, 9).iter().map(|t| t.uri.as_str()).collect::<String>()), ["dcb", "bcd"]);
        state.files.clear();
        (state.now.track, state.left_at) = (Some(t("a", "", false)), "d".into()); // "a" was put in between from the queue
        assert_eq!((go(&state, Order::Added, false), go(&state, Order::Added, true)), (Some("c".into()), Some("d".into())));
        state.left_at = "of another list".into();
        assert_eq!(go(&state, Order::Added, false), None);
        state.now.shuffle = true;
        assert_eq!(go(&state, Order::Added, false), None);
    }

    #[test]
    fn tracks_of_own_playlists_are_known() {
        let list = |uri: &str, mine| (uri.to_string(), List { uri: uri.into(), mine, tracks: vec![Track { uri: format!("in {uri}"), ..Default::default() }], ..Default::default() });
        let mut state = State { lists: HashMap::from([list("spotify:playlist:a", true), list("spotify:playlist:b", false), list("spotify:album:c", true)]), ..Default::default() };
        assert_eq!(["in spotify:playlist:a", "in spotify:playlist:b", "in spotify:album:c", "x"].map(|uri| state.is_mine(uri)), [true, false, false, false]);
        // the same song in a foreign list is marked, in the user's own one it is not
        let song = state.lists["spotify:playlist:a"].tracks[0].clone();
        state.lists.get_mut("spotify:playlist:b").unwrap().tracks.push(song);
        let mut marked = |uri: &str| { state.page = Page::List(uri.into()); state.find_owned(); state.owned.clone() };
        assert_eq!((marked("spotify:playlist:b"), marked("spotify:playlist:a").len()), (HashMap::from([("in spotify:playlist:a".into(), None)]), 0));
    }

    #[test]
    fn only_lasting_lists_are_started_again() {
        assert_eq!(["spotify:playlist:a", "spotify:user:me:collection", "", "rustify:local", "rustify:mix:a", "spotify:webapi:38qr", "spotify:station:track:x"].map(can_start), [true, true, true, true, true, false, false]);
    }

    #[test]
    fn bare_songs_get_their_covers() {
        let full = Track { uri: "a".into(), name: "A".into(), album: Named { name: "Album".into(), uri: "album".into() }, cover: "own".into(), added_at: "1".into(), ..Default::default() };
        let mut tracks = ["a", "b"].map(|uri| Track { uri: uri.into(), cover: "of the mix".into(), ..Default::default() });
        assert!(fill(&mut tracks, [&full]) && !fill(&mut tracks, [&full]));
        assert_eq!(tracks.iter().map(|t| (t.cover.as_str(), t.added_at.as_str())).collect::<Vec<_>>(), [("own", ""), ("of the mix", "")]);
        let mut list = List { cover: "of the mix".into(), tracks: vec![Track { uri: "spotify:track:c".into(), cover: "of the mix".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(coverless(&list), ["spotify:track:c"]);
        list.tracks[0].cover = "own".into();
        assert!(coverless(&list).is_empty());
    }

    #[test]
    fn mixes_go_on_as_they_are_shown() {
        let t = |uri: &str| Track { uri: uri.into(), playable: true, ..Default::default() };
        let mut state = State { left_at: "c".into(), ..Default::default() };
        state.now.track = Some(t("c"));
        for (uri, next, before) in [("spotify:playlist:37i9dQZF1E35inxxG3M2aK", Some("a"), Some("b")), ("rustify:mix:new", Some("a"), Some("b")), ("spotify:playlist:9", None, None)] {
            let list = List { uri: uri.into(), tracks: ["a", "b", "c"].map(t).into(), ..Default::default() };
            let go = |back| state.in_order(&list, Order::Own, back, 1).pop().map(|t| t.uri);
            assert_eq!((go(false).as_deref(), go(true).as_deref()), (next, before), "{uri}");
        }
    }

    #[test]
    fn upcoming_songs() {
        let t = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let uris = |rows: Vec<(Track, bool)>| rows.iter().map(|r| format!("{}{}", r.0.uri, if r.1 { "!" } else { "" })).collect::<String>();
        let queue = [(t("o"), true), (t("u"), true), (t("x"), false), (t("y"), false)];
        assert_eq!(uris(upcoming(&queue, [None, Some("o")], &[t("l")], vec![t("a"), t("b")])), "u!l!ab"); // the client's own song in the queue is the next one of the list
        assert_eq!(uris(upcoming(&queue, [None, None], &[], vec![])), "o!u!xy"); // Spotify's own order
    }

    #[test]
    fn typing() {
        let mut i = Input::with("ёж");
        i.insert("ик\n"); i.go(1, false); i.insert("-");
        assert_eq!((i.text.as_str(), i.caret, i.part(0, i.caret)), ("ё-жик", 2, "ё-"));
        i.erase(i.beside(true, false)); i.erase(i.beside(false, false));
        assert_eq!((i.text.as_str(), i.caret), ("ёик", 1));
        i.select_all(); i.insert("z");
        assert_eq!((i.text.as_str(), i.caret), ("z", 1));
        for back in [false, true, true] { i.erase(i.beside(back, false)); }
        assert_eq!(i, Input::default());
    }

    #[test]
    fn selecting() {
        let mut i = Input::with("три слова тут");
        i.go(i.beside(true, true), true); i.go(i.beside(true, true), true);
        assert_eq!((i.selected(), i.part(i.caret, i.anchor)), ((4, 13), "слова тут"));
        i.go(6, false); i.select_word();
        assert_eq!(i.selected(), (4, 9));
        i.insert("");
        assert_eq!((i.text.as_str(), i.selected()), ("три  тут", (4, 4)));
        i.go(0, false); i.erase(i.beside(false, true));
        assert_eq!((i.text.as_str(), i.beside(false, true)), ("тут", 3));
    }

    #[test]
    fn changes_are_seen_at_once() {
        let song = |n: &str, at: &str| Track { uri: n.into(), added_at: at.into(), ..Default::default() };
        let mut list = List { uri: "p".into(), snapshot: "s".into(), tracks: vec![song("a", "2026-01-01"), song("b", "2026-02-01")], total: 2, ..Default::default() };
        Change::Added(vec![song("c", "")]).make(&mut list, 1_798_043_905_000, "me");
        assert_eq!((list.total, view(&list, Order::Added, ""), list.tracks[2].added_by.as_str()), (3, vec![2, 1, 0], "me"));
        Change::Removed("a".into()).make(&mut list, 0, "me");
        assert_eq!(list.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        Change::Edited("new".into(), String::new()).make(&mut list, 0, "me");
        assert_eq!((list.name.as_str(), list.total), ("new", 2));
    }

    #[test]
    fn friends_in_the_top_bar() {
        let friend = |name: &str, playing, at| Friend { id: name.into(), name: name.into(), track: Some(Track { ms: 100_000, ..Default::default() }), playing, at, ..Default::default() };
        let circle = Circle { all: vec![friend("b", true, 5_000), friend("A", true, 1_000), friend("0", false, 9_000)], ..Default::default() };
        let names = |now| circle.mates(now).iter().map(|f| f.name.clone()).collect::<String>();
        assert_eq!(names(10_000), "Ab0"); // who listens is first, then by the name
        assert_eq!(circle.next_end(10_000), Some(111_000));
        assert_eq!((names(111_000), circle.next_end(111_000)), ("b0A".into(), Some(115_000))); // nothing more was heard of A
        assert_eq!((names(115_000), circle.next_end(115_000)), ("0Ab".into(), None));
    }

    #[test]
    fn history_back_forward() {
        let mut s = State::default();
        let list = |n: &str| Page::List(n.into());
        s.leave(list("a"));
        s.leave(list("a")); // the same page is no step
        s.leave(Page::Search);
        assert!(s.travel(true) && s.page == list("a"));
        assert!(s.travel(true) && s.page == Page::Home);
        assert!(!s.travel(true) && s.page == Page::Home);
        assert!(s.travel(false) && s.page == list("a"));
        s.leave(list("b")); // a new way: what was ahead is forgotten
        assert!(!s.travel(false));
        assert!(s.travel(true) && s.page == list("a"));
    }

    #[test]
    fn position_moves_only_while_playing() {
        let mut state = State { now: Now { track: Some(Track { ms: 10_000, ..Default::default() }), position: Position { ms: 1000, at: 500, moving: true }, ..Default::default() }, now_ms: 2500, ..Default::default() };
        assert_eq!(state.position(), 3000);
        state.now_ms = 400; // the clock of the sound is a little ahead
        assert_eq!(state.position(), 1000);
        state.now_ms = 99_999;
        assert_eq!(state.position(), 10_000);
        state.now.position.moving = false;
        assert_eq!(state.position(), 1000);
    }

    #[test]
    fn english_words() {
        crate::words::choose(true);
        let now = 1_798_050_000_000; // 2026-12-23T18:20:00Z
        assert_eq!([1, 2, 21].map(tracks), ["1 track", "2 tracks", "21 tracks"]);
        assert_eq!((day("2024-05-03"), day("2024")), ("May 3, 2024".into(), "2024".into()));
        assert_eq!(["2026-12-23T17:20:00Z", "2026-12-21T18:20:00Z", "2024-02-29T10:00:00Z"].map(|d| ago(d, now, false)), ["1 hour ago", "2 days ago", "Feb 29, 2024"]);
        assert_eq!(["9", "2026-12-23T17:20:00Z", "2026-12-21T18:20:00Z", "2024-02-29T10:00:00Z"].map(|d| ago(d, now, true)), ["now", "1h", "2d", "Feb 2024"]);
        let list = |uri: &str| List { uri: uri.into(), name: "Моё".into(), kind: "Плейлист".into(), ..Default::default() };
        assert_eq!((list(LIKED).title(), list("spotify:playlist:p").title(), list(LIKED).kind_words()), ("Liked Songs", "Моё", "Playlist"));
        assert_eq!((Order::Own.words(), Tab::Program.words(), combo_words((3, 0x20))), ("Custom order", "App", "Ctrl+Alt+Space".into()));
        crate::words::choose(false);
    }

    #[test]
    fn russian_numbers() {
        assert_eq!([1, 2, 5, 11, 21, 112, 457].map(|n| tracks(n)), ["1 трек", "2 трека", "5 треков", "11 треков", "21 трек", "112 треков", "457 треков"]);
        assert_eq!([clock(59_999), clock(196_000), clock(3_727_000)], ["0:59", "3:16", "1:02:07"]);
    }
}
