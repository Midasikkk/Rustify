//! The user's own files: what is dropped into the window goes to a folder of Rustify inside of "Music" and is shown beside the songs of Spotify.
//! Spotify does not let programs put such files into its playlists, so this client remembers itself where they belong. How a file is called and what
//! cover it has can be changed here; the file itself stays as it is.
use crate::disk;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::DataReader;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, PCWSTR, Result, w};

pub const OWN: &str = "rustify:local"; // the list with all of them
const MARK: &str = "rustify:local:"; // how the address of one begins

pub fn is_own(uri: &str) -> bool { uri.starts_with(MARK) }

/// How the user wants a file to be shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look { pub name: String, pub artist: String, pub cover: String, pub file: PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Song { pub track: Track, pub file: PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own { pub songs: Vec<Song>, pub lists: BTreeMap<String, Vec<String>>, pub looks: BTreeMap<String, Look> }

impl Own {
    /// Where the files lie, by the address of the track.
    pub fn files(&self) -> impl Iterator<Item = (String, PathBuf)> + '_ {
        self.songs.iter().map(|s| (s.track.uri.clone(), s.file.clone())).chain(self.looks.iter().map(|(uri, look)| (uri.clone(), look.file.clone()))).filter(|(_, file)| file.is_file())
    }

    /// All of the files as a list.
    pub fn list(&self) -> List {
        let mut list = List { uri: OWN.into(), name: "Локальные треки".into(), kind: "Файлы с твоего диска".into(), tracks: self.songs.iter().map(|s| s.track.clone()).collect(), ..Default::default() };
        self.dress(&mut list);
        list
    }

    /// Adds the files that belong to a list, and shows the files in it as the user wants them.
    pub fn dress(&self, list: &mut List) {
        for uri in self.lists.get(&list.uri).into_iter().flatten() {
            if !list.tracks.iter().any(|t| t.uri == *uri) && let Some(song) = self.songs.iter().find(|s| s.track.uri == *uri) { list.tracks.push(song.track.clone()); }
        }
        for track in &mut list.tracks { self.dress_track(track); }
        list.total = list.total.max(list.tracks.len() as u32);
        if list.uri == OWN { list.total = list.tracks.len() as u32; list.cover = list.tracks.iter().rev().map(|t| t.cover.clone()).find(|c| !c.is_empty()).unwrap_or_default(); }
    }

    pub fn dress_track(&self, track: &mut Track) {
        let Some(look) = self.looks.get(&track.uri).filter(|_| track.local) else { return };
        track.name = look.name.clone();
        track.artists = if look.artist.is_empty() { vec![] } else { vec![Named { name: look.artist.clone(), uri: String::new() }] };
        (track.cover, track.cover_large) = (look.cover.clone(), look.cover.clone());
    }

    /// Takes a file out of one list, or out of all of them. The file stays in its folder.
    pub fn remove(&mut self, list: &str, uri: &str) {
        if list != OWN { if let Some(uris) = self.lists.get_mut(list) { uris.retain(|u| u != uri); } return; }
        self.songs.retain(|s| s.track.uri != uri);
        self.looks.remove(uri);
        for uris in self.lists.values_mut() { uris.retain(|u| u != uri); }
    }
}

impl Own {
    /// Puts a file that was taken out back to where it was in `old`.
    pub fn bring_back(&mut self, old: &Own, uri: &str) {
        if let Some(n) = old.songs.iter().position(|s| s.track.uri == uri) && !self.songs.iter().any(|s| s.track.uri == uri) { self.songs.insert(n.min(self.songs.len()), old.songs[n].clone()); }
        if let Some(look) = old.looks.get(uri) { self.looks.entry(uri.into()).or_insert_with(|| look.clone()); }
        for (list, uris) in &old.lists {
            let new = self.lists.entry(list.clone()).or_default();
            if let Some(n) = uris.iter().position(|u| u == uri) && !new.iter().any(|u| u == uri) { new.insert(n.min(new.len()), uri.into()); }
        }
    }
}

/// The day and the time as Spotify writes them.
pub fn date(unix: u64) -> String {
    let (days, rest) = (unix / 86_400, unix % 86_400);
    // the civil calendar, counted from the first of March of the year 0
    let z = days as i64 + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let in_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * in_year + 2) / 153;
    let (d, m) = (in_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", era * 400 + year + (m <= 2) as i64, rest / 3600, rest / 60 % 60, rest % 60)
}

/// A name that is still free in the folder: "song.mp3", "song (2).mp3", …
fn free(folder: &Path, file: &Path) -> PathBuf {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, ending) = (part(file.file_stem()), part(file.extension()));
    (1..).map(|n| folder.join(if n == 1 { format!("{stem}.{ending}") } else { format!("{stem} ({n}).{ending}") })).find(|p| !p.exists()).unwrap()
}

/// Moves a file into the folder. From another disk it is copied, and the old one goes only when the copy is complete.
fn bring(folder: &Path, file: &Path) -> std::io::Result<PathBuf> {
    if file.parent() == Some(folder) { return Ok(file.into()); }
    std::fs::create_dir_all(folder)?;
    let to = free(folder, file);
    if std::fs::rename(file, &to).is_ok() { return Ok(to); }
    let size = std::fs::metadata(file)?.len();
    match std::fs::copy(file, &to) {
        Ok(copied) if copied == size => {}
        other => { let _ = std::fs::remove_file(&to); return Err(other.err().unwrap_or_else(|| std::io::ErrorKind::WriteZero.into())); }
    }
    let _ = std::fs::remove_file(file); // one that is open somewhere stays there too
    Ok(to)
}

/// The name, the artist, the length and the cover that are written in a file.
fn tags(file: &Path) -> Result<(String, String, u32, Option<Vec<u8>>)> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?;
    let music = file.Properties()?.GetMusicPropertiesAsync()?.join()?;
    let cover = (|| -> Result<Vec<u8>> {
        let picture = file.GetThumbnailAsync(ThumbnailMode::MusicView, 600, ThumbnailOptions::None)?.join()?;
        if picture.Type()? != windows::Storage::FileProperties::ThumbnailType::Image { return Ok(vec![]); } // only the sign of the program for music
        let reader = DataReader::CreateDataReader(&picture)?;
        let size = reader.LoadAsync(picture.Size()? as u32)?.join()?;
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    })().ok().filter(|b| !b.is_empty());
    Ok((music.Title()?.to_string().trim().into(), music.Artist()?.to_string().trim().into(), (music.Duration()?.Duration / 10_000) as u32, cover))
}

/// Where the files of Rustify lie.
pub fn folder() -> Option<PathBuf> { Some(disk::folders().into_iter().next()?.join("Rustify")) }

/// What came of the files that were dropped: the songs, which file went where, and how many could not be taken.
#[derive(Debug, Default)]
pub struct Taken { pub songs: Vec<Song>, pub moved: HashMap<PathBuf, PathBuf>, pub failed: usize }

/// Moves files, and what is in folders, to the folder of Rustify. `keep` stores a cover under its address.
pub fn take(folder: &Path, paths: &[PathBuf], now: u64, keep: impl Fn(&str, &[u8])) -> Taken {
    let mut found = vec![];
    for path in paths { if path.is_dir() { disk::collect(path, &mut found); } else if disk::is_song(path) { found.push(path.clone()); } }
    let mut taken = Taken::default();
    for (n, file) in found.iter().enumerate() {
        let Ok(to) = bring(folder, file) else { taken.failed += 1; continue };
        let uri = format!("{MARK}{now:x}{n:03x}");
        let (name, artist, ms, cover) = tags(&to).unwrap_or_default();
        let stem = file.file_stem().unwrap_or_default().to_string_lossy().trim().to_string();
        // a file without tags is often called "artist - title"
        let (artist, name) = if !name.is_empty() { (artist, name) } else { stem.split_once(" - ").filter(|_| artist.is_empty()).map_or((artist, stem.clone()), |(a, t)| (a.trim().into(), t.trim().into())) };
        let cover = cover.map_or(String::new(), |bytes| { let address = format!("{uri}:cover"); keep(&address, &bytes); address });
        let artists = if artist.is_empty() { vec![] } else { vec![Named { name: artist, uri: String::new() }] };
        taken.songs.push(Song { track: Track { uri, name, artists, cover: cover.clone(), cover_large: cover, ms, local: true, playable: true, added_at: date(now / 1000 + n as u64), ..Default::default() }, file: to.clone() });
        taken.moved.insert(file.clone(), to);
    }
    taken
}

/// Lets the user choose a picture or a folder; `done` gets it.
pub fn choose_picture(owner: isize, done: impl FnOnce(PathBuf) + Send + 'static) {
    choose(owner, |dialog| unsafe {
        let pictures = HSTRING::from(tr!("Картинки", "Pictures"));
        dialog.SetTitle(&HSTRING::from(tr!("Обложка трека", "Track cover")))?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(pictures.as_ptr()), pszSpec: w!("*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif") }])
    }, done);
}
pub fn choose_folder(owner: isize, done: impl FnOnce(PathBuf) + Send + 'static) {
    choose(owner, |dialog| unsafe { dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM) }, done);
}

/// The window of Windows needs a thread of its own.
fn choose(owner: isize, set: impl FnOnce(&IFileOpenDialog) -> Result<()> + Send + 'static, done: impl FnOnce(PathBuf) + Send + 'static) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::*;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let chosen = (|| -> Result<PathBuf> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            set(&dialog)?;
            dialog.Show(Some(HWND(owner as _)))?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(name.to_string()?);
            CoTaskMemFree(Some(name.0 as _));
            Ok(path)
        })();
        if let Ok(path) = chosen { done(path); }
        CoUninitialize();
    });
}

/// The picture at an address, or the one that a page shows of itself: SoundCloud, YouTube, Bandcamp and most others name it for previews.
/// With the address of the picture itself.
pub fn cover_at(agent: &ureq::Agent, address: &str) -> Option<(String, Vec<u8>)> {
    let load = |address: &str| {
        let mut answer = agent.get(address).call().ok().filter(|a| a.status() == 200)?;
        answer.body_mut().with_config().limit(20 << 20).read_to_vec().ok()
    };
    let bytes = load(address)?;
    if crate::pictures::decode(&bytes, 8, 8).is_ok() { return Some((address.into(), bytes)); }
    let address = page_picture(&String::from_utf8_lossy(&bytes))?;
    load(&address).map(|bytes| (address, bytes))
}

/// `<meta property="og:image" content="…">`, in any order.
fn page_picture(page: &str) -> Option<String> {
    let tag = page.split('<').filter(|t| t.starts_with("meta")).find(|t| t.contains("og:image\"") || t.contains("twitter:image\"") || t.contains("og:image'"))?;
    let after = tag.split_once("content=")?.1;
    let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let address = after[1..].split(quote).next()?.replace("&amp;", "&");
    if let Some(rest) = address.strip_prefix("//") { return Some(format!("https://{rest}")); }
    address.starts_with("http").then_some(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str, name: &str) -> Song { Song { track: Track { uri: uri.into(), name: name.into(), local: true, ..Default::default() }, file: PathBuf::new() } }

    #[test]
    fn a_page_names_its_picture() {
        let page = |tag: &str| page_picture(&format!("<html><meta charset=utf-8>{tag}<p>x"));
        assert_eq!(page(r#"<meta property="og:image:width" content="5"><meta property="og:image" content="https://a.b/c.jpg?x=1&amp;y=2">"#).as_deref(), Some("https://a.b/c.jpg?x=1&y=2"));
        assert_eq!(page("<meta content='//a.b/c.png' property='og:image'>").as_deref(), Some("https://a.b/c.png"));
        assert_eq!((page("<meta property=\"og:image\">"), page("")), (None, None));
    }

    #[test]
    #[ignore = "needs the net"]
    fn covers_from_the_net() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        for address in ["https://soundcloud.com/fortunasound/closertoher", "https://www.youtube.com/watch?v=dQw4w9WgXcQ"] {
            let (own, picture) = cover_at(&crate::web_api::agent(), address).expect(address);
            let small = crate::pictures::cover(&picture).unwrap();
            println!("{address}: {own} {} bytes, kept {}", picture.len(), small.len());
        }
    }

    #[test]
    fn dates_are_written_as_spotify_does() {
        assert_eq!([0, 951_782_400, 1_798_040_327].map(date), ["1970-01-01T00:00:00Z", "2000-02-29T00:00:00Z", "2026-12-23T15:38:47Z"]);
    }

    #[test]
    fn a_file_is_in_its_list_once_and_looks_as_wanted() {
        let mut own = Own { songs: vec![song("rustify:local:1", "track01")], ..Default::default() };
        own.lists.insert("p".into(), vec!["rustify:local:1".into()]);
        own.looks.insert("rustify:local:1".into(), Look { name: "Имя".into(), artist: "Кто-то".into(), cover: "c".into(), ..Default::default() });
        let mut list = List { uri: "p".into(), total: 2, tracks: vec![Track::default(), Track::default()], ..Default::default() };
        for _ in 0..2 { own.dress(&mut list); }
        assert_eq!((list.tracks.len(), list.total, list.tracks[2].name.as_str(), list.tracks[2].artist_names().as_str(), list.tracks[2].cover_large.as_str()), (3, 3, "Имя", "Кто-то", "c"));
        assert_eq!((own.list().total, own.list().cover.as_str()), (1, "c"));
        own.remove("p", "rustify:local:1");
        assert_eq!((own.lists["p"].len(), own.songs.len()), (0, 1));
        own.remove(OWN, "rustify:local:1");
        assert_eq!((own.songs.len(), own.looks.len()), (0, 0));
    }

    #[test]
    fn dropped_files_move_and_never_replace_another() {
        let base = std::env::temp_dir().join(format!("rustify-own-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        std::fs::create_dir_all(from.join("album")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        for (name, words) in [("Кто - Что.mp3", "new"), ("album/b.flac", "b"), ("album/cover.jpg", "no song"), ("note.txt", "no song")] { std::fs::write(from.join(name), words).unwrap(); }
        std::fs::write(to.join("Кто - Что.mp3"), "old").unwrap();
        let taken = take(&to, &[from.join("Кто - Что.mp3"), from.join("album"), from.join("note.txt"), base.join("gone.mp3")], 1_798_040_327_000, |_, _| {});
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        assert_eq!([read(to.join("Кто - Что.mp3")), read(to.join("Кто - Что (2).mp3")), read(to.join("b.flac"))], ["old", "new", "b"]);
        assert_eq!((from.join("Кто - Что.mp3").exists(), from.join("album/b.flac").exists(), from.join("album/cover.jpg").exists(), from.join("note.txt").exists()), (false, false, true, true));
        assert_eq!((taken.songs.len(), taken.failed, taken.moved.len()), (2, 1, 2));
        assert!(taken.songs.iter().all(|s| s.track.local && s.track.playable));
        assert_eq!((taken.songs[0].track.name.as_str(), taken.songs[1].track.name.as_str()), ("Что", "b"));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
