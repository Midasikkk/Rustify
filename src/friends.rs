//! Friends inside Rustify: a small server (the folder `server`) knows who knows whom and what everybody listens to.
//! Nothing is sent there until the user turns it on. What comes back was written by others, so only what is known to be harmless is taken.
use crate::cuts::Cut;
use crate::model::*;
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tungstenite::{ClientRequestBuilder, Error, Message, http::Uri};

/// Where the server is; without it there is nothing about friends in the window. A trial copy leaves the real one alone.
pub fn server() -> Option<String> {
    if cfg!(feature = "demo") { std::env::var("RUSTIFY_FRIENDS").ok() } else { Some("https://rustify-friends.rustify-friends.workers.dev/".into()) }
}

/// What is wanted beside the news.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask { News, On, Off, Hide, Add, Drop, Link, Cuts }

/// How a file is shown was told to the other devices of the user: its address, what was told, and what the file is known by there.
pub type Looks = std::collections::BTreeMap<String, (String, String)>;

/// What the friends were told last.
#[derive(Clone, Debug, PartialEq)]
pub struct Told { song: String, playing: bool, start: u64, with: Option<String> }

impl Told {
    /// Nothing while a song is about to start.
    fn of(now: &Now, with: Option<&String>) -> Option<Told> {
        let track = now.track.as_ref().filter(|_| !now.playing || now.position.moving)?;
        Some(Told { song: track.uri.clone(), playing: now.playing, start: if now.playing { now.position.at.saturating_sub(now.position.ms as u64) } else { 0 }, with: with.cloned() })
    }
    /// What has to be told: another song, a pause, another place in the song. What only lies there since the start of the program is no news.
    pub fn news(now: &Now, with: Option<&String>, old: Option<&Told>) -> Option<Told> {
        Told::of(now, with).filter(|_| now.track.as_ref().is_some_and(|t| !t.name.is_empty())).filter(|new| old.map_or(new.playing, |old| old.song != new.song || old.playing != new.playing || old.with != new.with || old.start.abs_diff(new.start) > 3000))
    }
}

/// The song as the friends get it. Of a file only the name: where it lies is nobody's business.
pub fn song(now: &Now, with: Option<&String>, now_ms: u64) -> Value {
    let Some(track) = &now.track else { return Value::Null };
    let mut track_ = json!(harmless(track.clone()));
    if let Some(with) = with { track_["with"] = with.as_str().into(); } // the server passes it on as a part of the song
    json!({ "track": track_.to_string(), "length": track.ms, "ms": now.position.now(now_ms, track.ms), "playing": now.playing })
}

/// How the other devices of the user call a song: a file by what is in it, if that is known. Where it lies is not told.
pub fn known_as(uri: &str, id: Option<&str>) -> String {
    if is_of(uri, "track") { return uri.into(); }
    if let Some(id) = id { return format!("rustify:there:{id}"); }
    format!("rustify:there:{}", crate::system::sha256(uri.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// What the user's other devices know of what plays here: the song, whether it plays and since when (0: it is about to), how it goes on, and the songs around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { song: String, playing: bool, start: u64, shuffle: bool, repeat: Repeat, context: String, around: Vec<String> }

impl Row {
    pub fn of(now: &Now, next: &[(Track, bool)], before: &[Track]) -> Option<Row> {
        let start = if now.playing && now.position.moving { now.position.at.saturating_sub(now.position.ms as u64) } else if now.playing { 0 } else { now.position.ms as u64 };
        let around = before.iter().chain(next.iter().take(AROUND).map(|n| &n.0)).map(|t| t.uri.clone()).collect();
        Some(Row { song: now.track.as_ref()?.uri.clone(), playing: now.playing, start, shuffle: now.shuffle, repeat: now.repeat, context: now.context.clone(), around })
    }
    /// Whether the others have to hear of it: clocks that differ by a moment are the same.
    pub fn differs(&self, old: Option<&Row>) -> bool {
        old.is_none_or(|old| Row { start: self.start, ..old.clone() } != *self || self.start != 0 && old.start.abs_diff(self.start) > 700)
    }
}
const AROUND: usize = 20; // songs that come

/// The same in words.
pub fn row(now: &Now, next: &[(Track, bool)], before: &[Track], now_ms: u64, called: impl Fn(&str) -> String) -> Value {
    let song = |t: &Track| Track { uri: called(&t.uri), local: t.local, playable: true, ..harmless(t.clone()) };
    let Some(track) = &now.track else { return Value::Null };
    json!({ "song": song(track), "ms": now.position.now(now_ms, track.ms), "playing": now.playing, "shuffle": now.shuffle, "repeat": match now.repeat { Repeat::Off => "Off", Repeat::Context => "All", Repeat::Track => "One" },
        "context": if now.context.starts_with("spotify:") { &now.context } else { "" }, "prev": before.iter().map(song).collect::<Vec<_>>(), "next": next.iter().take(AROUND).map(|n| song(&n.0)).collect::<Vec<_>>() })
}

/// The answer of the server, or nothing.
pub fn ask(agent: &ureq::Agent, server: &str, body: &Value) -> Option<Value> {
    let mut answer = agent.post(server).header("Content-Type", "application/json").send(body.to_string()).ok()?;
    let code = answer.status().as_u16();
    if code != 200 { crate::system::log(&format!("friends: the server answers {code}")); return None; }
    serde_json::from_str(&answer.body_mut().with_config().limit(1 << 20).read_to_string().ok()?).ok()
}

const ANSWER: Duration = Duration::from_secs(10);
const SECOND: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });
const SILENCE: Duration = Duration::from_secs(45); // then the server is asked whether it is still there

/// Stays connected to the server and passes on what it tells by itself, or nothing when it cannot be reached. Ends after `stop`.
pub fn watch(server: &str, key: &str, stop: &AtomicBool, tell: impl Fn(Option<Value>)) {
    let mut pause = 1;
    while !stop.load(Ordering::Relaxed) {
        match connect(server, key) {
            Some((socket, line)) => { pause = 1; listen(socket, &line, &tell); }
            None => { pause = (pause * 2).min(60); tell(None); }
        }
        if !stop.load(Ordering::Relaxed) { std::thread::sleep(SECOND * pause); }
    }
}

type Socket = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

fn connect(server: &str, key: &str) -> Option<(Socket, TcpStream)> {
    let address: Uri = server.replacen("http", "ws", 1).parse().ok()?;
    let port = address.port_u16().unwrap_or(if address.scheme_str() == Some("wss") { 443 } else { 80 });
    let line = (address.host()?, port).to_socket_addrs().ok()?.find_map(|a| TcpStream::connect_timeout(&a, ANSWER).ok())?;
    line.set_read_timeout(Some(ANSWER)).ok()?;
    line.set_write_timeout(Some(ANSWER)).ok()?;
    let (socket, _) = tungstenite::client_tls(ClientRequestBuilder::new(address).with_header("rustify-key", key), line.try_clone().ok()?).ok()?;
    Some((socket, line))
}

/// Until the connection breaks.
fn listen(mut socket: Socket, line: &TcpStream, tell: &impl Fn(Option<Value>)) {
    let mut asked = false;
    loop {
        let _ = line.set_read_timeout(Some(if asked { ANSWER } else { SILENCE }));
        match socket.read() {
            Ok(Message::Text(words)) => { asked = false; if words.as_str() != "." && let Ok(news) = serde_json::from_str(&words) { tell(Some(news)); } }
            Ok(Message::Close(_)) => return,
            Ok(_) => asked = false,
            Err(Error::Io(e)) if !asked && matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => { asked = true; if socket.send(Message::text("?")).is_err() { return; } }
            Err(_) => return,
        }
    }
}

fn is_picture(address: &str) -> bool { address.strip_prefix("https://").and_then(|a| a.split('/').next()).is_some_and(|host| (host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com")) && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')) }
fn is_of(uri: &str, kind: &str) -> bool { uri.strip_prefix("spotify:").and_then(|u| u.strip_prefix(kind)?.strip_prefix(':')).is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())) }

/// Only addresses of Spotify stay in it.
fn harmless(track: Track) -> Track {
    let named = |n: Named, kind| Named { uri: if is_of(&n.uri, kind) { n.uri } else { String::new() }, name: n.name };
    let picture = |address: String| if is_picture(&address) { address } else { String::new() };
    let uri = if is_of(&track.uri, "track") && !track.local { track.uri } else { String::new() };
    Track { playable: !uri.is_empty(), uri, name: track.name, artists: track.artists.into_iter().take(10).map(|a| named(a, "artist")).collect(), album: named(track.album, "album"), cover: picture(track.cover), cover_large: picture(track.cover_large), ms: track.ms, explicit: track.explicit, ..Default::default() }
}

/// How the server calls the person with this key.
pub fn id(key: &str) -> String { crate::system::sha256(key.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect() }

/// The friends in the answer: who listens now comes first, then who has listened last.
pub fn friends(answer: &Value, me: &str, now_ms: u64) -> Vec<Friend> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut all: Vec<Friend> = answer["friends"].as_array().into_iter().flatten().map(|f| {
        let track = serde_json::from_str::<Track>(f["track"].as_str().unwrap_or("")).ok().map(harmless).filter(|t| !t.name.is_empty());
        let cover = text(&f["cover"]);
        let with_me = serde_json::from_str::<Value>(f["track"].as_str().unwrap_or("")).is_ok_and(|t| t["with"] == me);
        Friend { with_me, id: text(&f["id"]), name: text(&f["name"]), cover: if is_picture(&cover) { cover } else { String::new() }, playing: track.is_some() && f["playing"] == true, ms: f["ms"].as_u64().unwrap_or(0) as u32, at: now_ms.saturating_sub(f["ago"].as_u64().unwrap_or(0)), track }
    }).collect();
    all.sort_by_key(|f| (!f.playing, f.track.is_none(), std::cmp::Reverse(f.at)));
    all
}

/// The own file that plays on another device of the user, as if it played here.
pub fn elsewhere(answer: &Value, now_ms: u64) -> Option<Now> {
    let track = serde_json::from_str::<Track>(answer["here"]["track"].as_str()?).ok().map(harmless).filter(|t| !t.name.is_empty())?;
    let position = Position { ms: answer["here"]["ms"].as_u64()? as u32, at: now_ms.saturating_sub(answer["here"]["ago"].as_u64().unwrap_or(0)), moving: true };
    Some(Now { track: Some(Track { local: true, ..track }), playing: true, position, ..Default::default() })
}
/// When it is surely over, even if nothing more was heard.
pub fn over(now: &Now) -> u64 { now.position.at + now.track.as_ref().map_or(0, |t| t.ms.saturating_sub(now.position.ms)) as u64 + 10_000 }

/// The look of an own file for the other devices. A file is known by what is in it, or by its address at Spotify if it is not here.
pub fn look(uri: &str, look: &crate::own::Look, ms: u32, cover: Option<Vec<u8>>) -> (String, Value) {
    use crate::system::{base64url, sha256};
    let hash = std::fs::read(&look.file).map_or_else(|_| sha256(uri.as_bytes()), |bytes| sha256(&bytes));
    let cover = cover.and_then(|c| crate::pictures::square(&c, 400).ok()).map_or(String::new(), |c| base64url(&c));
    let stem = look.file.file_stem().unwrap_or_default().to_string_lossy();
    (hash[..16].iter().map(|b| format!("{b:02x}")).collect(), json!({ "uri": uri, "file": stem, "ms": ms, "name": look.name, "artist": look.artist, "cover": cover }))
}

/// What is told of a song that was heard to its end.
pub fn curve(wave: &[u8], parts: &Parts) -> Option<Curve> { crate::listen::complete(wave, 0).then(|| Curve { ms: wave.len() as u32 * crate::listen::FINE, marks: parts.marks.clone(), loud: crate::listen::letters(&crate::listen::coarse(wave)) }) }

/// What this computer knows of the cuts that are shared with the user's other devices: the number of the last change it has, and the songs whose cuts were changed here since.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shared { pub at: u64, pub changed: Vec<String> }

/// The cuts in an answer, as far as they are ones: the songs and their parts.
pub fn cuts(answer: &Value) -> Vec<(String, Vec<Cut>)> {
    answer["cuts"].as_object().into_iter().flatten().filter(|(song, _)| is_of(song, "track")).filter_map(|(song, parts)| Some((song.clone(), serde_json::from_value::<Vec<Cut>>(parts.clone()).ok()?))).collect()
}

/// "K7M29QXP4T" as "K7M29-QXP4T", the short code for another device "K7M2-9QXP".
pub fn code(code: &str) -> String { match code.split_at_checked(if code.len() == 8 { 4 } else { 5 }) { Some((a, b)) if !b.is_empty() => format!("{a}-{b}"), _ => code.into() } }

#[cfg(test)]
mod tests {
    use super::*;

    fn now(uri: &str, ms: u32, at: u64, moving: bool) -> Now { Now { track: Some(Track { uri: uri.into(), name: "N".into(), ms: 200_000, ..Default::default() }), playing: moving, position: Position { ms, at, moving }, ..Default::default() } }

    #[test]
    fn other_devices_hear_what_comes_but_not_where_files_lie() {
        let song = |uri: &str| Track { uri: uri.into(), name: "S".into(), ms: 200_000, local: uri.contains("local"), ..Default::default() };
        let now = Now { track: Some(song("spotify:track:a")), playing: true, position: Position { ms: 5000, at: 100_000, moving: true }, ..Default::default() };
        let next = [(song("rustify:local:secret"), false)];
        let words = row(&now, &next, &[], 101_000, |uri| known_as(uri, None)).to_string();
        assert!(!words.contains("secret") && words.contains(&known_as("rustify:local:secret", None)) && words.contains("spotify:track:a"));
        assert_eq!(known_as("spotify:local:::a:1", Some("0a")), "rustify:there:0a", "a file is known by what is in it");
        let told = Row::of(&now, &next, &[]).unwrap();
        let later = |ms, moving| Row::of(&Now { position: Position { ms, at: 100_000, moving }, ..now.clone() }, &next, &[]).unwrap();
        assert!(told.differs(None) && !told.differs(Some(&told)) && !later(5300, true).differs(Some(&told)), "the same");
        assert!(later(30_000, true).differs(Some(&told)), "another place");
        assert!(told.differs(Some(&later(0, false))), "it has begun");
        assert!(!later(0, false).differs(Some(&told)), "and is not about to begin again");
        assert!(Row::of(&now, &[], &[]).unwrap().differs(Some(&told)), "something else comes");
    }

    #[test]
    fn a_file_of_another_device_plays_here() {
        let track = serde_json::to_string(&Track { name: "Mine".into(), ms: 60_000, cover: "file:///x".into(), ..Default::default() }).unwrap();
        let now = elsewhere(&json!({ "here": { "track": track, "ms": 1000, "playing": true, "ago": 500 } }), 100_000).unwrap();
        assert_eq!((now.position.at, over(&now), now.track.as_ref().unwrap().local, now.track.as_ref().unwrap().cover.as_str()), (99_500, 168_500, true, ""));
        assert!(elsewhere(&json!({ "friends": [] }), 1).is_none());
    }
    #[test]
    fn only_news_are_told() {
        let playing = now("spotify:track:a", 1000, 50_000, true);
        assert_eq!(Told::news(&now("spotify:track:a", 1000, 0, false), None, None), None, "what lies there since the start");
        let told = Told::news(&playing, None, None).unwrap();
        assert_eq!(Told::news(&now("spotify:track:a", 11_500, 60_000, true), None, Some(&told)), None, "it only goes on");
        for new in [now("spotify:track:b", 1000, 50_000, true), now("spotify:track:a", 90_000, 60_000, true), now("spotify:track:a", 1000, 0, false)] { assert!(Told::news(&new, None, Some(&told)).is_some()); }
        assert_eq!(Told::news(&Now { playing: true, ..now("spotify:track:b", 0, 0, false) }, None, Some(&told)), None, "it is about to start");
        assert_eq!(Told::news(&Now::default(), None, Some(&told)), None);
    }

    #[test]
    fn a_file_keeps_its_place_for_itself() {
        let mut now = now("rustify:file:1", 5000, 10_000, true);
        let track = now.track.as_mut().unwrap();
        (track.local, track.cover, track.album.uri) = (true, r"C:\Users\somebody\cover.png".into(), r"C:\Users\somebody".into());
        let told = song(&now, None, 12_000);
        assert_eq!((told["ms"].as_u64(), told["playing"] == true), (Some(7000), true));
        assert!(told["track"].as_str().unwrap().contains(r#""name":"N""#) && !told.to_string().contains("Users") && !told.to_string().contains("rustify:"));
    }

    #[test]
    fn what_others_write_is_looked_through() {
        let track = |t: Track| serde_json::to_string(&t).unwrap();
        let good = Track { uri: "spotify:track:1a".into(), name: "Song".into(), artists: vec![Named { name: "A".into(), uri: "spotify:artist:b".into() }], cover: "https://i.scdn.co/image/1".into(), ..Default::default() };
        let bad = Track { uri: "spotify:track:1/../me".into(), name: "Trap".into(), album: Named { name: "X".into(), uri: "http://trap".into() }, cover: "https://i.scdn.co.trap.net/1".into(), cover_large: r"\\trap\share".into(), local: true, ..Default::default() };
        let all = friends(&json!({ "friends": [
            { "id": "1", "name": "Nobody", "cover": "https://trap.net/.scdn.co/", "track": "nonsense", "playing": true, "ago": 5 }, { "id": "2", "name": "Late", "cover": "", "track": track(bad), "playing": false, "ago": 60_000 },
            { "id": "3", "name": "Now", "cover": "https://i.scdn.co/image/2", "track": track(good.clone()), "playing": true, "ago": 9000 }, 7] }), "me", 100_000);
        assert_eq!(all.iter().map(|f| (f.name.as_str(), f.playing, f.at)).collect::<Vec<_>>(), [("Now", true, 91_000), ("Late", false, 40_000), ("", false, 100_000), ("Nobody", false, 99_995)]);
        assert_eq!((all[0].track.clone().unwrap(), all[0].cover.as_str()), (Track { playable: true, ..good.clone() }, "https://i.scdn.co/image/2"));
        assert_eq!(all[1].track.clone().unwrap(), Track { name: "Trap".into(), album: Named { name: "X".into(), uri: String::new() }, ..Default::default() });
        assert_eq!(all[3].cover, "");
        let now = Now { track: Some(good), playing: true, position: Position { ms: 5000, at: 10_000, moving: true }, ..Default::default() };
        let with = |who: &str| { let told = song(&now, Some(&who.to_string()), 12_000); let f = friends(&json!({ "friends": [{ "id": "4", "name": "B", "track": told["track"], "playing": true }] }), "me", 0).remove(0); (f.track.unwrap().name, f.with_me) };
        assert_eq!((with("me"), with("you")), (("Song".into(), true), ("Song".into(), false)));
        let told = Told::news(&now, None, None);
        assert!(Told::news(&now, None, told.as_ref()).is_none() && Told::news(&now, Some(&"4".to_string()), told.as_ref()).is_some());
        assert!(friends(&json!({ "friends": "none" }), "me", 0).is_empty());
    }

    #[test]
    fn a_song_ends_when_nothing_more_is_told() {
        let friend = Friend { track: Some(Track { ms: 100_000, ..Default::default() }), playing: true, ms: 40_000, at: 1_000_000, ..Default::default() };
        assert_eq!([1_000_000, 1_069_000, 1_071_000].map(|now| friend.plays(now)), [true, true, false]);
        assert_eq!(friend.since(), 1_060_000);
        let paused = Friend { playing: false, ..friend };
        assert_eq!((paused.plays(1_000_001), paused.since()), (false, 1_000_000));
    }

    /// The server tells something, then the line breaks: the client comes back by itself, and ends when it is told to.
    #[test]
    fn it_stays_connected() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", door.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for n in 0..2 {
                let mut socket = tungstenite::accept(door.accept().unwrap().0).unwrap();
                socket.send(Message::text(format!("{{\"n\":{n}}}"))).unwrap();
                socket.send(Message::text(".")).unwrap();
            }
            drop(door.accept()); // Windows would try a closed door for two seconds
        });
        let (stop, seen) = (AtomicBool::new(false), std::sync::Mutex::new(vec![]));
        watch(&address, "key", &stop, |news| { let mut seen = seen.lock().unwrap(); seen.push(news); if seen.len() == 3 { stop.store(true, Ordering::Relaxed); } });
        server.join().unwrap();
        assert_eq!(*seen.lock().unwrap(), [Some(json!({ "n": 0 })), Some(json!({ "n": 1 })), None]);
    }

    #[test]
    fn a_code_is_easy_to_read() { assert_eq!([code("K7M29QXP4T"), code("K7M29QXP"), code("K7M"), code("")], ["K7M29-QXP4T", "K7M2-9QXP", "K7M", ""]); }

    #[test]
    fn only_real_cuts_are_taken() {
        let all = cuts(&json!({ "cuts": { "spotify:track:1a": [[0, 5000], [7000, 8000]], "spotify:track:2b": [], "spotify:track:../x": [[1, 2]], "spotify:track:3c": [["a", 2]], "C:": [[1, 2]] } }));
        assert_eq!(all, [("spotify:track:1a".into(), vec![(0, 5000), (7000, 8000)]), ("spotify:track:2b".into(), vec![])]);
        assert!(cuts(&Value::Null).is_empty());
    }
}
