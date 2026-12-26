//! What the client keeps on the disk, in the folder `data`: settings, lists of tracks, covers, lyrics.
use crate::model::*;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store { pub folder: PathBuf }

impl Store {
    fn file(&self, kind: &str, name: &str) -> PathBuf {
        let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        self.folder.join(kind).join(&name[name.len().saturating_sub(120)..])
    }
    pub fn bytes(&self, kind: &str, name: &str) -> Option<Vec<u8>> { std::fs::read(self.file(kind, name)).ok() }
    pub fn keep_bytes(&self, kind: &str, name: &str, bytes: &[u8]) { write(&self.file(kind, name), bytes); }
    pub fn read<T: DeserializeOwned>(&self, kind: &str, name: &str) -> Option<T> { serde_json::from_slice(&self.bytes(kind, name)?).ok() }
    pub fn forget(&self, kind: &str, name: &str) { let _ = std::fs::remove_file(self.file(kind, name)); }
    pub fn keep<T: Serialize>(&self, kind: &str, name: &str, value: &T) { if let Ok(bytes) = serde_json::to_vec(value) { self.keep_bytes(kind, name, &bytes); } }

    /// The songs of Spotify of which something of this kind is kept.
    pub fn songs(&self, kind: &str) -> Vec<String> { std::fs::read_dir(self.folder.join(kind)).into_iter().flatten().flatten().filter_map(|f| Some(format!("spotify:track:{}", f.file_name().to_str()?.strip_prefix("spotify_track_").filter(|id| id.len() == 22)?))).collect() }

    /// The tracks in all kept playlists that lie on the disk as files.
    pub fn local_tracks(&self) -> Vec<Track> {
        let lists = std::fs::read_dir(self.folder.join("lists")).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("spotify_playlist_"));
        let texts = lists.filter_map(|f| std::fs::read_to_string(f.path()).ok()).filter(|words| words.contains("spotify:local:")); // most have none and need not be read further
        texts.filter_map(|words| serde_json::from_str::<List>(&words).ok()).flat_map(|l| l.tracks).filter(|t| t.local && t.uri.starts_with("spotify:local:")).collect()
    }

    /// The tracks that were played here, one address in a line.
    pub fn played(&self) -> HashSet<String> { std::fs::read_to_string(self.folder.join("played.txt")).unwrap_or_default().lines().map(str::to_string).collect() }
    pub fn add_played(&self, uri: &str) {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(self.folder.join("played.txt")) { let _ = writeln!(file, "{uri}"); }
    }

    /// Without a file it is the first start, which speaks as Windows does. A file without a language is older than English.
    pub fn settings(&self) -> Settings { std::fs::read_to_string(self.folder.join("settings.ini")).map_or_else(|_| Settings { english: crate::words::of_windows(), ..Default::default() }, |text| Settings::parse(&text)) }
    pub fn keep_settings(&self, settings: &Settings) { write(&self.folder.join("settings.ini"), settings.text().as_bytes()); }
}

/// Writes beside the file and then puts it in its place, so that a crash never leaves half of it.
fn write(file: &Path, bytes: &[u8]) {
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let part = file.with_extension(format!("part{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    if std::fs::write(&part, bytes).is_ok() { let _ = std::fs::rename(&part, file); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub guest: bool, // the Client ID came with the invitation of a friend
    pub client: String, pub theme: String, pub quality: u8, pub normalize: bool, pub level: u8, pub device: String, pub exclusive: bool, pub cache_gb: u16, pub autoplay: bool, pub volume: u8, pub place: Option<[i32; 4]>, pub maximized: bool, pub page: String, pub folded: bool,
    pub people: BTreeMap<String, String>, pub orders: BTreeMap<String, Sort>, pub columns: [bool; 6], pub fade: u16, pub keys: [Option<Combo>; 6], pub around: Around, pub stars_beat: bool, pub strip: Option<[i32; 2]>,
    pub english: bool, pub meaning: bool, pub reading: bool, // the latter two stand under the lyrics
    pub tray: bool, pub tray_told: bool, // the cross puts the window into the tray; that was explained once
    pub start: Start, // what it opens with
    pub friends: Option<bool>, // the friends are on; whether they see what plays here
    pub discord_all: bool, // else only files are told to Discord: it has the songs of Spotify from Spotify itself
}
impl Default for Settings {
    fn default() -> Settings { Settings { meaning: false, reading: false, tray: true, tray_told: false, guest: false, friends: None, client: String::new(), theme: "Звёздная ночь".into(), quality: 4, normalize: true, level: 1, device: String::new(), exclusive: false, cache_gb: 10, autoplay: true, volume: 50, place: None, maximized: false, page: String::new(), folded: false, people: BTreeMap::new(), orders: BTreeMap::new(), columns: [false, true, true, false, true, false], fade: 800, keys: COMBOS, around: Around::Glow, stars_beat: true, strip: None, discord_all: false, english: false, start: Start::Home } }
}

impl Settings {
    fn parse(text: &str) -> Settings {
        let (mut s, mut part) = (Settings::default(), "");
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { part = name; continue; }
            let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else { continue };
            match (part, key) {
                ("people", id) => { s.people.insert(id.into(), value.into()); }
                ("orders", uri) => if let Some(sort) = Sort::parse(value) { s.orders.insert(uri.into(), sort); },
                (_, "client") => s.client = value.into(),
                (_, "guest") => s.guest = value == "yes",
                (_, "theme") => s.theme = value.into(),
                (_, "quality") => s.quality = value.parse().unwrap_or(4),
                (_, "normalize") => s.normalize = value != "off",
                (_, "level") => s.level = value.parse().unwrap_or(1).min(2),
                (_, "device") => s.device = value.into(),
                (_, "exclusive") => s.exclusive = value == "on",
                (_, "autoplay") => s.autoplay = value != "off",
                (_, "cache") => s.cache_gb = value.parse().unwrap_or(10),
                (_, "volume") => s.volume = value.parse().unwrap_or(50).min(100),
                (_, "place") => s.place = value.split(' ').filter_map(|n| n.parse().ok()).collect::<Vec<i32>>().try_into().ok(),
                (_, "maximized") => s.maximized = value == "yes",
                (_, "page") => s.page = value.into(),
                (_, "start") => s.start = Start::parse(value),
                (_, "start_name") => if let Start::At(_, name) = &mut s.start { *name = value.into(); },
                (_, "columns") => s.columns = Column::ALL.map(|c| value.split(' ').any(|v| v == c.order().key())),
                ("keys", name) => if let Some(n) = KEYS.iter().position(|k| *k == name) { s.keys[n] = value.split_once(' ').and_then(|(with, key)| Some((with.parse().ok().filter(|w| *w < 8)?, key.parse().ok().filter(|k| *k < 255)?))); },
                (_, "around") => s.around = Around::parse(value),
                (_, "stars_beat") => s.stars_beat = value != "off",
                (_, "meaning") => s.meaning = value == "on",
                (_, "reading") => s.reading = value == "on",
                (_, "tray") => s.tray = value != "off",
                (_, "tray_told") => s.tray_told = value == "yes",
                (_, "language") => s.english = value == "en",
                (_, "discord") => s.discord_all = value == "all",
                (_, "friends") => s.friends = match value { "on" => Some(true), "hidden" => Some(false), _ => None },
                (_, "fade") => s.fade = value.parse().unwrap_or(800).min(FADE),
                (_, "strip") => s.strip = value.split(' ').filter_map(|n| n.parse().ok()).collect::<Vec<i32>>().try_into().ok(),
                (_, "lyrics") => s.folded = value == "folded",
                _ => {}
            }
        }
        s
    }

    /// How Soloist is to be started.
    pub fn sound(&self) -> crate::soloist::Options { crate::soloist::Options { quality: self.quality, level: self.normalize.then_some(self.level), device: self.device.clone(), exclusive: self.exclusive, cache_gb: self.cache_gb } }

    /// The page that is seen first.
    pub fn first_page(&self) -> Page { match &self.start { Start::Last if !self.page.is_empty() => Page::List(self.page.clone()), Start::At(page, _) => page.clone(), _ => Page::Home } }

    fn text(&self) -> String {
        let place = self.place.map_or(String::new(), |p| p.map(|n| n.to_string()).join(" "));
        let mut text = format!("client = {}\ntheme = {}\nquality = {}\nvolume = {}\nplace = {place}\nmaximized = {}\npage = {}\nstart = {}\nstart_name = {}\nlyrics = {}\ncolumns = {}\naround = {}\nstars_beat = {}\ndiscord = {}\nfade = {}\nstrip = {}\nlanguage = {}\n\n[people]\n", self.client, self.theme, self.quality, self.volume, if self.maximized { "yes" } else { "no" }, self.page, self.start.key(), if let Start::At(_, name) = &self.start { name } else { "" }, if self.folded { "folded" } else { "open" },
            Column::ALL.into_iter().filter(|c| self.columns[*c as usize]).map(|c| c.order().key()).collect::<Vec<_>>().join(" "), self.around.key(), if self.stars_beat { "on" } else { "off" }, if self.discord_all { "all" } else { "files" }, self.fade, self.strip.map_or(String::new(), |p| p.map(|n| n.to_string()).join(" ")), if self.english { "en" } else { "ru" });
        if self.guest { text.insert_str(0, "guest = yes\n"); }
        for (on, name) in [(self.meaning, "meaning"), (self.reading, "reading")] { if on { text.insert_str(0, &format!("{name} = on\n")); } }
        if !self.tray { text.insert_str(0, "tray = off\n"); }
        if !self.autoplay { text.insert_str(0, "autoplay = off\n"); }
        if !self.normalize { text.insert_str(0, "normalize = off\n"); }
        if self.level != 1 { text.insert_str(0, &format!("level = {}\n", self.level)); }
        if !self.device.is_empty() { text.insert_str(0, &format!("device = {}\n", self.device)); }
        if self.exclusive { text.insert_str(0, "exclusive = on\n"); }
        if self.cache_gb != 10 { text.insert_str(0, &format!("cache = {}\n", self.cache_gb)); }
        if self.tray_told { text.insert_str(0, "tray_told = yes\n"); }
        if let Some(shown) = self.friends { text.insert_str(0, if shown { "friends = on\n" } else { "friends = hidden\n" }); }
        for (id, name) in &self.people { text += &format!("{id} = {name}\n"); }
        text += "\n[keys]\n";
        for (key, combo) in KEYS.iter().zip(self.keys) { text += &format!("{key} = {}\n", combo.map_or("off".into(), |(with, key)| format!("{with} {key}"))); }
        text += "\n[orders]\n";
        for (uri, order) in &self.orders { text += &format!("{uri} = {}\n", order.key()); }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive() {
        let mut s = Settings { guest: true, client: "abc".into(), place: Some([2880, 0, 3840, 1032]), folded: true, page: "spotify:playlist:p".into(), volume: 7, ..Default::default() };
        s.people.insert("id1".into(), "*_*".into());
        s.people.insert("id2".into(), String::new());
        s.orders.insert("spotify:playlist:p".into(), Sort { by: Order::Added, turned: true });
        s.columns = [true, false, true, true, false, true];
        (s.around, s.stars_beat, s.fade, s.strip, s.discord_all, s.english, s.friends, s.start) = (Around::Ring, false, 1500, Some([-5, 40]), true, true, Some(false), Start::at(Page::List("spotify:album:b".into()), " A =\nb "));
        (s.keys[1], s.keys[2], s.tray, s.tray_told, s.normalize) = (Some((6, 0x78)), None, false, true, false);
        (s.level, s.device, s.exclusive, s.cache_gb) = (2, "{0.0.0.00000000}.{a}".into(), true, 0);
        s.autoplay = false;
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse("\u{feff}volume = 900\nplace = 1 2\nrubbish"), Settings { volume: 50, ..Default::default() });
    }

    #[test]
    fn it_opens_with_the_chosen_page() {
        let first = |text: &str| Settings::parse(text).first_page();
        assert_eq!(first("page = spotify:album:a"), Page::Home);
        assert_eq!(first("page = spotify:album:a\nstart = home"), Page::Home);
        assert_eq!(first("page = spotify:album:a\nstart = last"), Page::List("spotify:album:a".into()));
        assert_eq!(first("page =\nstart = last"), Page::Home);
        for (key, page) in [("spotify:album:b", Page::List("spotify:album:b".into())), (LIKED, Page::List(LIKED.into())), ("spotify:artist:c", Page::Artist("spotify:artist:c".into())), ("profile", Page::Profile), ("search", Page::Search), ("rubbish", Page::Home)] {
            assert_eq!(first(&format!("page = spotify:album:a\nstart = {key}\nstart_name = N")), page);
        }
        for page in [Page::Home, Page::Search, Page::Profile, Page::List(LIKED.into()), Page::Artist("spotify:artist:c".into())] {
            let s = Settings { start: Start::at(page.clone(), "N"), ..Default::default() };
            assert_eq!((Settings::parse(&s.text()).start, s.first_page()), (s.start.clone(), page));
        }
    }

    #[test]
    fn lists_survive() {
        let store = Store { folder: std::env::temp_dir().join(format!("rustify-test-{}", std::process::id())) };
        let list = List { uri: "spotify:playlist:p".into(), tracks: vec![Track { name: "ё".into(), local: true, ..Default::default() }], ..Default::default() };
        std::fs::create_dir_all(&store.folder).unwrap();
        std::fs::write(store.folder.join("settings.ini"), "volume = 5").unwrap(); // of a version that knew only Russian
        assert!(!store.settings().english);
        store.keep("lists", &list.uri, &list);
        assert_eq!(store.read::<List>("lists", &list.uri), Some(list));
        assert_eq!(store.read::<List>("lists", "other"), None);
        store.add_played("a"); store.add_played("b");
        assert_eq!(store.played().len(), 2);
        std::fs::remove_dir_all(&store.folder).unwrap();
    }
}
