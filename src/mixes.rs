//! Songs that Spotify's Web API does not give: the ones of Spotify's own mixes are read from its public widget page,
//! and what sounds similar comes from the open catalogue of Deezer. Neither needs an account.
use crate::model::*;
use serde_json::Value;
use ureq::Agent;

pub const MIX: &str = "rustify:mix:"; // then the id of an artist, or NEW
pub const NEW: &str = "rustify:mix:new";

/// Whether Spotify has made this list for one listener: the daily mixes, the radios, Discover Weekly.
pub fn is_made(uri: &str) -> bool { ["spotify:playlist:37i9dQZF1E", "spotify:playlist:37i9dQZEVX"].iter().any(|start| uri.starts_with(start)) }

/// Whether the order that is shown is not the one that Spotify would play: its mixes are read from another place, there they have an older order and some other songs.
pub fn is_shown_otherwise(uri: &str) -> bool { uri.starts_with(MIX) || is_made(uri) }

/// The ones that Spotify's home page offers, in the order in which they are shown here: the daily mixes, daylist, Discover Weekly and Release Radar, the repeated songs, the moods, the genres.
const OFFERED: [&str; 6] = ["37i9dQZF1E3", "37i9dQZF1EP", "37i9dQZEVX", "37i9dQZF1Ep", "37i9dQZF1EV", "37i9dQZF1EQ"];
/// The radios stand before the genres: they are only here if they were played or pasted.
pub fn rank(uri: &str) -> usize { let id = uri.rsplit(':').next().unwrap_or(""); OFFERED.iter().position(|start| id.starts_with(start)).map_or(9, |n| n * 2) }

/// The addresses of the offered mixes in the bytes of a file.
fn offered(bytes: &[u8]) -> Vec<String> {
    let mut ids: Vec<String> = bytes.windows(22).filter(|w| w.starts_with(b"37i9dQZ") && w.iter().all(u8::is_ascii_alphanumeric)).filter_map(|w| std::str::from_utf8(w).ok())
        .filter(|id| OFFERED.iter().any(|start| id.starts_with(start))).map(str::to_string).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The mixes that the normal Spotify has shown this user on this computer: it remembers them in its own files, of which only these addresses are read.
/// Only files that are newer than `since` (seconds) are looked through; gives back also the time of the newest one.
pub fn remembered(user: &str, since: u64) -> (Vec<String>, u64) {
    let (mut ids, mut newest) = (Vec::new(), since);
    if user.contains(['/', '\\', '.']) { return (ids, newest); }
    for (variable, place) in [("LOCALAPPDATA", "Spotify"), ("APPDATA", "Spotify"), ("LOCALAPPDATA", "Packages/SpotifyAB.SpotifyMusic_zpdnekdrzrea0/LocalState/Spotify")] {
        let folder = std::path::PathBuf::from(std::env::var_os(variable).unwrap_or_default()).join(place).join("Users").join(format!("{user}-user")).join("primary.ldb");
        for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Some(time) = file.metadata().ok().and_then(|m| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| t.as_secs()).filter(|t| *t > since) else { continue };
            let Ok(bytes) = std::fs::read(file.path()) else { continue };
            newest = newest.max(time);
            ids.extend(offered(&bytes));
        }
    }
    ids.sort();
    ids.dedup();
    (ids, newest)
}

/// The address of a list or an artist that was copied in Spotify: https://open.spotify.com/intl-ru/playlist/ID?si=… or spotify:playlist:ID.
pub fn from_link(words: &str) -> Option<String> {
    let words = words.trim();
    let path = words.strip_prefix("spotify:").map(|w| w.replace(':', "/")).or_else(|| words.split_once("open.spotify.com/").map(|w| w.1.to_string()))?;
    let mut parts = path.split(['?', '#']).next()?.split('/').skip_while(|p| p.starts_with("intl-"));
    let (kind, id) = (parts.next()?, parts.next()?);
    (["playlist", "album", "artist", "show"].contains(&kind) && id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| format!("spotify:{kind}:{id}"))
}

/// What the page of the widget tells: the list with its songs, still without albums and covers.
pub fn widget(page: &str, uri: &str) -> Option<List> {
    let data = page.split_once("id=\"__NEXT_DATA__\"")?.1.split_once('>')?.1.split_once("</script>")?.0;
    let data: Value = serde_json::from_str(data).ok()?;
    let about = &data["props"]["pageProps"]["state"]["data"]["entity"];
    let text = |v: &Value| v.as_str().unwrap_or("").replace('\u{a0}', " ");
    let cover = text(about["coverArt"]["sources"][0].get("url").unwrap_or(&about["visualIdentity"]["image"][0]["url"])); // an album has only the second one
    let tracks: Vec<Track> = about["trackList"].as_array()?.iter().filter(|t| t["entityType"] == "track").map(|t| Track {
        uri: text(&t["uri"]), name: text(&t["title"]), artists: vec![Named { name: text(&t["subtitle"]), uri: String::new() }], cover: cover.clone(), cover_large: cover.clone(),
        ms: t["duration"].as_u64().unwrap_or(0) as u32, explicit: t["isExplicit"] == true, playable: t["isPlayable"] != false, ..Default::default()
    }).collect();
    Some(List { uri: uri.into(), name: text(&about["name"]), kind: "Плейлист".into(), cover, people: vec![Named { name: text(&about["subtitle"]), uri: String::new() }], total: tracks.len() as u32, tracks, ..Default::default() })
}

/// A new album, still without its address at Spotify.
pub const RELEASE: &str = "rustify:release:";
const NEWS: u64 = 60; // days: so long an album is new

fn ask(agent: &Agent, address: String) -> Option<Vec<Value>> {
    let text = agent.get(address).call().ok()?.body_mut().read_to_string().ok()?;
    Some(serde_json::from_str::<Value>(&text).ok()?["data"].as_array().cloned().unwrap_or_default())
}
fn known(agent: &Agent, base: &str, name: &str) -> Option<Option<Value>> {
    let found = ask(agent, format!("{base}/search/artist?limit=5&q={}", crate::web_api::encode(name)))?;
    // several can have the same name: the one that most people listen to
    Some(found.into_iter().filter(|a| a["name"].as_str().is_some_and(|n| same(n, name))).max_by_key(|a| a["nb_fan"].as_u64()).map(|a| a["id"].clone()))
}

/// What an artist has brought out lately, with the day of each. The catalogue of Deezer is open and does not count against Spotify's limit. `None`: no connection.
pub fn released(agent: &Agent, base: &str, name: &str) -> Option<Vec<(String, Card)>> {
    let Some(id) = known(agent, base, name)? else { return Some(vec![]) };
    let first = crate::own::date((sky::now_ms() as u64 / 1000).saturating_sub(NEWS * 86_400));
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let all = ask(agent, format!("{base}/artist/{id}/albums?limit=25"))?;
    Some(all.iter().map(|a| (text(&a["release_date"]), a)).filter(|(day, _)| *day >= first).map(|(day, a)| {
        let short = day.get(5..10).map_or(String::new(), |d| if crate::words::english() { crate::model::day(&day).split(',').next().unwrap_or("").to_string() } else { format!("{}.{}", &d[3..], &d[..2]) });
        (day, Card { uri: format!("{RELEASE}{name}\n{}", text(&a["title"])), name: text(&a["title"]), below: name.into(), cover: text(&a["cover_medium"]), year: short, ..Default::default() })
    }).collect())
}

/// The names of artists that sound like this one. `None`: no connection.
pub fn similar(agent: &Agent, base: &str, name: &str) -> Option<Vec<String>> {
    let Some(id) = known(agent, base, name)? else { return Some(vec![]) };
    Some(ask(agent, format!("{base}/artist/{id}/related?limit=10"))?.iter().filter_map(|a| a["name"].as_str().map(str::to_string)).collect())
}

pub fn same(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }

/// The artists that are named most often, without the known ones.
pub fn unheard(similar: &[Vec<String>], known: &[String], count: usize) -> Vec<String> {
    let mut names: Vec<(String, usize)> = Vec::new();
    for name in similar.iter().flatten().filter(|n| !known.iter().any(|k| same(k, n))) {
        match names.iter_mut().find(|n| same(&n.0, name)) { Some(n) => n.1 += 1, None => names.push((name.clone(), 1)) }
    }
    names.sort_by_key(|n| std::cmp::Reverse(n.1));
    names.into_iter().take(count).map(|n| n.0).collect()
}

/// Does it for all of them, four at a time.
pub fn together<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let mut done = Vec::new();
    for part in items.chunks(4) {
        std::thread::scope(|s| { let all: Vec<_> = part.iter().map(|item| s.spawn(|| run(item))).collect(); done.extend(all.into_iter().filter_map(|t| t.join().ok())); });
    }
    done
}

/// How long a list that Spotify has made stays as it is: its public page changes every few minutes, and the songs must not change places while they are heard. The daylist is another one several times a day.
pub fn made_at(uri: &str) -> String { (sky::now_ms() as u64 / if uri.contains(":37i9dQZF1EP") { 10_800_000 } else { 86_400_000 }).to_string() }

pub fn today() -> String { (sky::now_ms() as u64 / 86_400_000).to_string() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_understood() {
        let id = "37i9dQZF1E35inxxG3M2aK";
        let list = Some(format!("spotify:playlist:{id}"));
        for link in [format!("https://open.spotify.com/playlist/{id}?si=abc"), format!(" https://open.spotify.com/intl-ru/playlist/{id} "), format!("spotify:playlist:{id}")] { assert_eq!(from_link(&link), list); }
        for other in ["daft punk", "https://open.spotify.com/track/37i9dQZF1E35inxxG3M2aK", "https://open.spotify.com/playlist/../me", "spotify:"] { assert_eq!(from_link(other), None); }
        assert!(is_made(&list.unwrap()) && !is_made("spotify:playlist:6QGekVBdjNUsEBMd6qrxdV"));
    }

    #[test]
    fn mixes_are_found_in_files() {
        let bytes = b"\x00spotify:playlist:37i9dQZF1E35inxxG3M2aK\x01x37i9dQZEVXcJZyENOWUFo7\xff37i9dQZF1E4oJSdHZrVjxD 37i9dQZF1E35inxxG3M2aK 37i9dQZF1E3short";
        assert_eq!(offered(bytes), ["37i9dQZEVXcJZyENOWUFo7", "37i9dQZF1E35inxxG3M2aK"]);
        let mut shelves = Shelves::default();
        for (id, name) in [("37i9dQZF1EQx", "Trap Mix"), ("37i9dQZF1E4x", "A Radio"), ("37i9dQZEVXbx", "Top 50 - Global"), ("37i9dQZF1E3b", "Daily Mix 2"), ("37i9dQZF1E3a", "Daily Mix 1"), ("37i9dQZF1EPx", "daylist")] { shelves.keep_mix(&Card { uri: format!("spotify:playlist:{id}"), name: name.into(), ..Default::default() }); }
        assert_eq!(shelves.mixes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Daily Mix 1", "Daily Mix 2", "daylist", "A Radio", "Trap Mix"]);
    }

    /// Reads what the normal Spotify remembers here: cargo test -- --ignored --nocapture spotify_remembers
    #[test]
    #[ignore]
    fn spotify_remembers() {
        let me: Card = serde_json::from_slice(&std::fs::read("data/lists/me").unwrap()).unwrap();
        let begin = std::time::Instant::now();
        let (ids, newest) = remembered(&me.uri, 0);
        println!("{} mixes in {} ms", ids.len(), begin.elapsed().as_millis());
        let begin = std::time::Instant::now();
        println!("again: {} in {} ms", remembered(&me.uri, newest).0.len(), begin.elapsed().as_millis());
    }

    #[test]
    fn new_artists_are_the_ones_named_most() {
        let names = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(unheard(&[names(&["A", "B", "Known"]), names(&["C", "b"])], &names(&["known"]), 2), ["B", "A"]);
    }

    /// Asks the real pages: cargo test -- --ignored widget_answers
    #[test]
    #[ignore]
    fn widget_answers() {
        let agent = crate::web_api::agent();
        let page = agent.get("https://open.spotify.com/embed/playlist/37i9dQZF1DXcBWIGoYBM5M").call().unwrap().body_mut().read_to_string().unwrap();
        let list = widget(&page, "u").unwrap();
        assert!(list.tracks.len() > 20 && list.tracks.iter().all(|t| t.uri.starts_with("spotify:track:") && !t.name.is_empty() && t.ms > 0) && list.cover.starts_with("https"), "{list:?}");
        let names = similar(&agent, "https://api.deezer.com", "Daft Punk").unwrap();
        assert!(names.len() > 3, "{names:?}");
    }
}
