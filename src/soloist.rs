//! The sound: Spotify's own player Soloist, which runs hidden beside the client and is steered over a
//! channel on this computer (a WebSocket at 127.0.0.1).
use crate::account::Follow;
use crate::model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Program, Stdio};
use std::sync::mpsc::*;
use std::time::{Duration, Instant, SystemTime};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

#[derive(Clone, Debug, PartialEq)]
pub enum Command { Play(Option<String>), Pause, Next, Previous, Seek(u32), Volume(u8), Shuffle(bool), Repeat(Repeat), Queue(String), GetQueue }

impl Command {
    fn messages(&self) -> Vec<String> {
        let one = |command: &str, more: Value| {
            let mut m = json!({ "type": "command", "command": command });
            for (k, v) in more.as_object().into_iter().flatten() { m[k] = v.clone(); }
            m.to_string()
        };
        let none = Value::Null;
        match self {
            Command::Play(None) => vec![one("play", none)],
            Command::Play(Some(uri)) => vec![one("play", json!({ "uri": uri }))],
            Command::Pause => vec![one("pause", none)],
            Command::Next => vec![one("skip_next", none)],
            Command::Previous => vec![one("skip_prev", none)],
            Command::Seek(ms) => vec![one("seek", json!({ "position_ms": ms }))],
            Command::Volume(v) => vec![one("set_volume", json!({ "volume": v }))],
            Command::Shuffle(on) => vec![one("set_shuffle", json!({ "enabled": on }))],
            Command::Repeat(mode) => {
                let (track, context) = (one("set_repeat_track", json!({ "enabled": *mode == Repeat::Track })), one("set_repeat_context", json!({ "enabled": *mode == Repeat::Context })));
                if *mode == Repeat::Track { vec![context, track] } else { vec![track, context] }
            }
            Command::Queue(uri) => vec![one("add_to_queue", json!({ "uri": uri }))],
            Command::GetQueue => vec![one("get_queue", json!({ "limit": 0 }))],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playback { pub playing: bool, pub track: Option<Track>, pub context: String, pub position: Position, pub shuffle: bool, pub repeat: Repeat, pub volume: u8, pub active: bool, pub tier: String }

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Ready(u32), Auth { signed_in: bool, active: bool }, Playback(Box<Playback>), Playing(bool), Track(Box<Track>), Context(String), Position(Position), Options(bool, Repeat), Volume(u8), Active(bool),
    /// What comes next, and whether the user has put it there.
    Queue(Vec<(Track, bool)>),
    Error(String), Stopped, GaveUp,
    /// Whether the key was put away, or why not.
    Key(std::result::Result<(), String>),
}

impl Heard {
    /// For the log.
    pub fn short(&self) -> String {
        match self {
            Heard::Playback(p) => format!("sound: {} {:?} at {} ms, context {}, shuffle {}, volume {}, active {}, {}", if p.playing { "plays" } else { "is quiet" }, p.track.as_ref().map(|t| &t.name), p.position.ms, p.context, p.shuffle, p.volume, p.active, p.tier),
            Heard::Track(t) => format!("sound: track {:?}, {} ms", t.name, t.ms),
            Heard::Queue(q) => format!("sound: queue of {}, first {:?}", q.len(), q.first().map(|q| (&q.0.name, q.1))),
            other => format!("sound: {other:?}"),
        }
    }
}

fn text(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn name(entity: &Value) -> Named { Named { name: text(&entity["decorations"]["identity"]["name"]), uri: text(&entity["uri"]) } }

fn track(entity: &Value) -> Track {
    let d = &entity["decorations"];
    // the address says how large the picture is: 64, 300 and 640 pixels
    let covers: Vec<String> = d["visual_identity"]["cover"].as_array().into_iter().flatten().map(|c| text(&c["url"])).collect();
    let cover = |size: &str| covers.iter().find(|c| c.contains(size)).or(covers.first()).cloned().unwrap_or_default();
    let Named { name: title, uri } = name(entity);
    Track { local: uri.starts_with("spotify:local:"), uri, name: title, artists: d["creators"].as_array().into_iter().flatten().map(|c| name(&c["entity"])).collect(), album: name(&d["parent"]["entity"]),
        cover: cover("00004851"), cover_large: cover("00001e02"), ms: d["playback"]["duration_ms"].as_u64().unwrap_or(0) as u32,
        explicit: d["playback"]["content_ratings"].as_array().is_some_and(|r| r.iter().any(|r| r == "explicit")), playable: true, ..Default::default() }
}

fn position(p: &Value) -> Position { Position { ms: p["position_ms"].as_f64().unwrap_or(0.0).max(0.0) as u32, at: p["timestamp_ms"].as_f64().unwrap_or(0.0) as u64, moving: p["speed"].as_f64().unwrap_or(0.0) > 0.0 } }
fn options(o: &Value) -> (bool, Repeat) { (o["shuffle"] == true, match o["repeat"].as_str() { Some("context") => Repeat::Context, Some("track") => Repeat::Track, _ => Repeat::Off }) }

pub fn parse(message: &str) -> Option<Heard> {
    let m: Value = serde_json::from_str(message).ok()?;
    Some(match m["type"].as_str()? {
        "auth_state" => Heard::Auth { signed_in: m["logged_in"] == true, active: m["is_active"] == true },
        "playback_state" => {
            let (shuffle, repeat) = options(&m["options"]);
            Heard::Playback(Box::new(Playback { playing: matches!(m["status"].as_str(), Some("playing" | "buffering")), track: m["item"]["uri"].as_str().filter(|u| !u.is_empty()).map(|_| track(&m["item"])), context: text(&m["context"]["uri"]),
                position: position(&m["position"]), shuffle, repeat, volume: m["volume"].as_u64().unwrap_or(0) as u8, active: m["is_active"] == true, tier: text(&m["audio_quality"]["tier"]) }))
        }
        "playback_changed" => Heard::Playing(matches!(m["status"].as_str(), Some("playing" | "buffering"))),
        "track_changed" => Heard::Track(Box::new(track(&m["item"]))),
        "context_changed" => Heard::Context(text(&m["context"]["uri"])),
        "position_sync" => Heard::Position(position(&m["position"])),
        "options_changed" => { let (shuffle, repeat) = options(&m["options"]); Heard::Options(shuffle, repeat) }
        "volume_changed" => Heard::Volume(m["volume"].as_u64()? as u8),
        "device_changed" => Heard::Active(m["is_active"] == true),
        "queue_changed" => Heard::Queue(m["upcoming"].as_array()?.iter().filter(|q| q["item"]["uri"].as_str().is_some_and(|u| u.starts_with("spotify:"))).map(|q| (track(&q["item"]), q["source"] == "queue")).collect()),
        "error" => Heard::Error(text(&m["message"])),
        _ => return None,
    })
}

const MARKER: &str = "audio.non_metered_quality_migrated_to_playback_settings";
const QUALITY: [&str; 2] = ["audio.play_bitrate_enumeration", "audio.play_bitrate_non_metered_enumeration"];

/// The settings of Soloist with another quality. It reads the quality only while the marker is missing.
pub fn with_quality(prefs: &str, quality: u8) -> String {
    let own = |line: &str| line.split('=').next().is_some_and(|k| k == MARKER || QUALITY.contains(&k));
    let mut lines: Vec<String> = prefs.lines().filter(|l| !own(l) && !l.is_empty()).map(str::to_string).collect();
    lines.extend(QUALITY.map(|k| format!("{k}={quality}")));
    lines.join("\n") + "\n"
}

/// The quality is also kept for each device in the file `device_settings`, and that one wins: entry 1 has the
/// quality and the time of the change, and the later change wins against the copy on Spotify's side.
/// Returns the changed file, or nothing if the quality is already there or the file looks different.
pub fn with_device_quality(file: &[u8], quality: u8, now: u64) -> Option<Vec<u8>> {
    const ENTRY: [u8; 5] = [0x10, 1, 0x1a, 2, 0x18]; // key: 1; value, 2 bytes long: a number
    let at = file.windows(ENTRY.len()).position(|w| w == ENTRY)? + ENTRY.len();
    let time = at + 2;
    if file.get(at)? == &quality || file.get(at + 1)? != &0x20 { return None; }
    let end = time + file[time..].iter().position(|b| b & 0x80 == 0)? + 1;
    let digits = (end - time) as u32;
    if now >> (7 * digits) != 0 { return None; }
    let mut new = file.to_vec();
    new[at] = quality;
    for n in 0..digits { new[time + n as usize] = (now >> (7 * n)) as u8 & 0x7f | if n + 1 < digits { 0x80 } else { 0 }; }
    Some(new)
}

/// Soloist forgets songs that are not in its index yet when it is ended too early.
pub fn may_close(index: SystemTime, newest_track: SystemTime, waited: Duration) -> bool { index >= newest_track || waited >= Duration::from_secs(15) }

/// How long to wait before the start after the `n`-th failure in a row (from 1).
pub fn restart_delay(n: usize) -> Option<Duration> { [2, 10, 30].get(n - 1).map(|s| Duration::from_secs(*s)) }

const BUILD: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";

#[derive(Debug, PartialEq)]
pub enum Renewal { NotYet, ForNextStart, Now }
/// A build of Soloist works for 90 days; 30 days before the end the client looks for a new one.
pub fn renewal(days: u64) -> Renewal { match days { 0..60 => Renewal::NotYet, 60..89 => Renewal::ForNextStart, _ => Renewal::Now } }

/// Whether the program is signed by Spotify and unchanged.
pub fn signed_by_spotify(file: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    let answer = Program::new("powershell.exe").env_remove("PSModulePath").env("FILE", file).creation_flags(0x0800_0000)
        .args(["-NoProfile", "-Command", "$s = Get-AuthenticodeSignature -LiteralPath $env:FILE; \"$($s.Status)|$($s.SignerCertificate.Subject)\""]).output();
    answer.is_ok_and(|a| String::from_utf8_lossy(&a.stdout).trim().starts_with("Valid|CN=Spotify AB,"))
}

fn built(file: &Path) -> Option<SystemTime> { std::fs::metadata(file).and_then(|m| m.modified()).ok() }

/// Fetches the present build of Soloist into the folder `new`, if it is a newer one and really from Spotify.
pub fn fetch(folder: &Path) -> std::result::Result<bool, String> {
    use std::os::windows::process::CommandExt;
    let (zip, part, new) = (folder.join("new.zip"), folder.join("new.part"), folder.join("new"));
    if new.join("soloist.exe").exists() { return Ok(true); }
    let mut answer = crate::web_api::agent().get(BUILD).config().timeout_global(Some(Duration::from_secs(600))).build().call().map_err(|e| e.to_string())?;
    if answer.status() != 200 { return Err(format!("the server answers {}", answer.status())); }
    let bytes = answer.body_mut().with_config().limit(200 << 20).read_to_vec().map_err(|e| e.to_string())?;
    std::fs::write(&zip, bytes).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
    let unpacked = Program::new(format!("{windows}\\System32\\tar.exe")).arg("-xf").arg(&zip).arg("-C").arg(&part).creation_flags(0x0800_0000 /* no window */).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&zip);
    let program = part.join("soloist.exe");
    let result = if !unpacked || !program.exists() { Err("the archive is broken".into()) }
        else if !signed_by_spotify(&program) { Err("the signature is not Spotify's".into()) }
        else if built(&program) <= built(&folder.join("app/soloist.exe")) { Ok(false) }
        else { std::fs::rename(&part, &new).map(|_| true).map_err(|e| e.to_string()) };
    let _ = std::fs::remove_dir_all(&part);
    result
}

/// Puts the fetched build in the place of the old one. Only while Soloist does not run.
pub fn install(folder: &Path) -> bool {
    let (app, new, old) = (folder.join("app"), folder.join("new"), folder.join("old"));
    if !new.join("soloist.exe").exists() { return false; }
    if !signed_by_spotify(&new.join("soloist.exe")) { let _ = std::fs::remove_dir_all(&new); return false; }
    let _ = std::fs::remove_dir_all(&old);
    if app.exists() && std::fs::rename(&app, &old).is_err() { return false; }
    if std::fs::rename(&new, &app).is_err() { let _ = std::fs::rename(&old, &app); return false; }
    let _ = std::fs::remove_dir_all(&old);
    true
}

/// Before the start: the fetched build is put in place, and a new one is looked for when it is time.
fn renew(folder: &Path) {
    use crate::system::log;
    if install(folder) { log("Soloist: the new build is in place"); }
    let days = built(&folder.join("app/soloist.exe")).and_then(|b| b.elapsed().ok()).map_or(999, |age| age.as_secs() / 86_400);
    let folder = folder.to_path_buf();
    let look = move || { let found = fetch(&folder); log(&format!("Soloist is {days} days old, looked for a new build: {found:?}")); if days >= 89 && found == Ok(true) { install(&folder); } };
    match renewal(days) { Renewal::NotYet => {} Renewal::ForNextStart => { std::thread::spawn(look); } Renewal::Now => look() }
}

enum Order { Send(Command), Lost(usize), Set(Options, Option<Follow>, bool), Key(String), Quit(Sender<()>) }

pub struct Sound(Sender<Order>);

impl Sound {
    pub fn start(folder: PathBuf, options: Options, tell: impl Fn(Heard) + Send + Clone + 'static) -> Sound {
        let (orders, inbox) = channel();
        let own = orders.clone();
        std::thread::spawn(move || run(&folder, options, inbox, own, tell));
        Sound(orders)
    }
    pub fn send(&self, command: Command) { let _ = self.0.send(Order::Send(command)); }
    /// Restarts Soloist with other settings; `follow` is written for the account on the way.
    pub fn set(&self, options: Options, follow: Option<Follow>, pause: bool) { let _ = self.0.send(Order::Set(options, follow, pause)); }
    /// Gives Soloist its key; an empty one takes the key away.
    pub fn key(&self, key: String) { let _ = self.0.send(Order::Key(key)); }
    /// Pauses, waits until the songs are safe in the cache, and ends Soloist.
    pub fn close(&self) { let (done, wait) = channel(); if self.0.send(Order::Quit(done)).is_ok() { let _ = wait.recv_timeout(Duration::from_secs(20)); } }
}

fn key_file(folder: &Path) -> PathBuf { folder.join("data/credentials/api_key") }
/// The program under the name of the client: then the Task Manager shows both as one. It is the same file, not a copy.
fn program(folder: &Path) -> PathBuf {
    let (real, link) = (folder.join("app/soloist.exe"), folder.join("app/Rustify.exe"));
    if link.exists() || std::fs::hard_link(&real, &link).is_ok() { link } else { real }
}
/// Where the songs are kept: beside the program, or in the folder that was chosen at the installation, if its disk is there.
pub fn cache(folder: &Path) -> PathBuf {
    let chosen = std::fs::read_to_string(folder.join(CACHE)).map(|t| PathBuf::from(t.trim())).ok();
    chosen.filter(|p| p.is_absolute() && std::fs::create_dir_all(p).is_ok()).unwrap_or(folder.join("cache"))
}
pub const CACHE: &str = "cache.txt";
/// Without a key of its user Soloist does not start.
pub fn has_key(folder: &Path) -> bool { key_file(folder).exists() }

/// Soloist puts the key away itself. It goes to its input, so that no list of programs shows it.
fn keep_key(folder: &Path, key: &str) -> std::result::Result<(), String> {
    use std::{io::Write, os::windows::process::CommandExt};
    let program = folder.join("app/soloist.exe");
    if !program.exists() { fetch(folder).map_err(|e| trf!("Не получилось скачать звук Spotify: {e}", "Couldn't download the Spotify sound engine: {e}"))?; install(folder); }
    let done = || -> std::io::Result<bool> {
        let mut child = Program::new(program).args(["setup-api-key", "-D"]).arg(folder.join("data")).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn()?;
        child.stdin.take().unwrap().write_all(format!("{key}\n").as_bytes())?;
        Ok(child.wait()?.success())
    };
    if done().is_ok_and(|good| good) && has_key(folder) { Ok(()) } else { Err(tr!("Ключ не записался, попробуй ещё раз", "The key wasn't saved, try again").into()) }
}

fn run(folder: &Path, mut options: Options, inbox: Receiver<Order>, own: Sender<Order>, tell: impl Fn(Heard) + Send + Clone + 'static) {
    let _ = std::fs::create_dir_all(folder);
    renew(folder);
    let (mut round, mut failures, mut follow, mut sets) = (0, 0, None, 0);
    loop {
        while !has_key(folder) {
            match inbox.recv() {
                Ok(Order::Key(key)) if !key.is_empty() => tell(Heard::Key(keep_key(folder, &key))),
                Ok(Order::Quit(done)) => { let _ = done.send(()); return; }
                Ok(Order::Set(new, then, _)) => (options, follow, sets) = (new, then.or(follow), sets + 1),
                Ok(_) => {}
                Err(_) => return,
            }
        }
        round += 1;
        let begin = Instant::now();
        let mut again = false;
        if let Some((mut child, _job, mut socket)) = launch(folder, &options, follow.take()) {
            if let Ok(copy) = socket.get_ref().try_clone() {
                let (tell, own, round) = (tell.clone(), own.clone(), round);
                std::thread::spawn(move || {
                    let mut socket = WebSocket::from_raw_socket(copy, Role::Client, None);
                    while let Ok(message) = socket.read() { if let Message::Text(m) = message && let Some(heard) = parse(m.as_str()) { tell(heard); } }
                    let _ = own.send(Order::Lost(round));
                });
            }
            tell(Heard::Ready(sets));
            loop {
                match inbox.recv() {
                    Ok(Order::Send(command)) => for m in command.messages() { let _ = socket.send(Message::text(m)); },
                    Ok(Order::Lost(which)) if which == round => break,
                    Ok(Order::Lost(_)) => {}
                    Ok(Order::Set(new, then, pause)) => { (options, follow, sets) = (new, then.or(follow), sets + 1); again = true; finish(folder, &mut socket, pause); break; }
                    Ok(Order::Key(_)) => { let _ = (child.kill(), child.wait(), std::fs::remove_file(key_file(folder))); again = true; break; }
                    Ok(Order::Quit(done)) => { finish(folder, &mut socket, true); let _ = (child.kill(), child.wait(), done.send(())); return; }
                    Err(_) => { let _ = child.kill(); return; }
                }
            }
            let _ = (child.kill(), child.wait());
        }
        if again { failures = 0; continue; }
        if begin.elapsed() > Duration::from_secs(300) { failures = 0; }
        failures += 1;
        let delay = restart_delay(failures);
        tell(if delay.is_some() { Heard::Stopped } else { Heard::GaveUp });
        let end = Instant::now() + delay.unwrap_or(Duration::from_secs(1 << 30));
        while let Ok(order) = inbox.recv_timeout(end.saturating_duration_since(Instant::now())) {
            match order {
                Order::Quit(done) => { let _ = done.send(()); return; }
                Order::Set(new, then, _) => {
                    (options, follow, sets) = (new, then.or(follow), sets + 1);
                    if delay.is_none() { failures = 0; break; } // another setting may be what helps
                }
                Order::Send(_) if delay.is_none() => { failures = 0; break; } // the user presses a button: one more try
                _ => {}
            }
        }
    }
}

/// The newest change among the songs, and the change of their index.
fn cache_times(folder: &Path) -> (SystemTime, SystemTime) {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut newest = SystemTime::UNIX_EPOCH;
    let mut folders = vec![cache(folder)];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() { folders.push(path); } else if path.extension().is_some_and(|e| e == "file") { newest = newest.max(time(&path)); }
        }
    }
    (time(&folder.join("data/cache/Storage/index.dat")), newest)
}

fn finish(folder: &Path, socket: &mut WebSocket<std::net::TcpStream>, pause: bool) {
    for m in pause.then(|| Command::Pause.messages()).into_iter().flatten() { let _ = socket.send(Message::text(m)); }
    let begin = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let (index, newest) = cache_times(folder);
        if may_close(index, newest, begin.elapsed()) { return; }
    }
}

/// A job that ends Soloist when the client ends, however that happens.
struct Job(HANDLE);
impl Job {
    /// Ends everything in the job but this process: beside Soloist runs a second one that only waits to report its crashes to Spotify.
    fn only(&self, keep: u32) {
        #[repr(C)]
        struct List { assigned: u32, count: u32, ids: [usize; 16] }
        let mut list = List { assigned: 0, count: 0, ids: [0; 16] };
        unsafe {
            if QueryInformationJobObject(Some(self.0), JobObjectBasicProcessIdList, &mut list as *mut _ as _, size_of::<List>() as u32, None).is_err() { return; }
            for id in list.ids.iter().take(list.count as usize).map(|id| *id as u32).filter(|id| *id != keep) {
                if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, id) { let _ = TerminateProcess(process, 0); let _ = windows::Win32::Foundation::CloseHandle(process); }
            }
        }
    }
}
impl Drop for Job { fn drop(&mut self) { unsafe { let _ = windows::Win32::Foundation::CloseHandle(self.0); } } }

static PROCESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The number of the process that plays, 0 before there is one.
pub fn process() -> u32 { PROCESS.load(std::sync::atomic::Ordering::Relaxed) }

pub fn set_process(number: u32) { PROCESS.store(number, std::sync::atomic::Ordering::Relaxed) }

const LEVELS: [&str; 3] = ["quiet", "normal", "loud"];

/// How Soloist is started. `level`: how loud all songs are made, or nothing to leave each as it is. `device`: its id in Windows, empty for the default one.
#[derive(Clone, Debug, PartialEq)]
pub struct Options { pub quality: u8, pub level: Option<u8>, pub device: String, pub exclusive: bool, pub cache_gb: u16 }

/// The switch for equally loud songs. A build of Soloist that does not know it would not start with it: its list of changes tells.
fn leveling(folder: &Path, level: Option<u8>) -> Option<[&'static str; 2]> {
    let knows = std::fs::read_to_string(folder.join("app/CHANGELOG.md")).is_ok_and(|t| t.contains("--volume-normalization"));
    knows.then_some(["--volume-normalization", level.map_or("off", |n| LEVELS[n.min(2) as usize])])
}

fn launch(folder: &Path, options: &Options, follow: Option<Follow>) -> Option<(Child, Job, WebSocket<std::net::TcpStream>)> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    let (data, quality) = (folder.join("data"), options.quality);
    if let Some(follow) = follow { crate::account::write(folder, follow, sky::now_ms() as u64); }
    let mut prefs = vec![data.join("settings/prefs")];
    prefs.extend(std::fs::read_dir(data.join("settings/Users")).into_iter().flatten().flatten().map(|u| u.path().join("prefs")));
    for file in prefs { if let Ok(old) = std::fs::read_to_string(&file) { let _ = std::fs::write(&file, with_quality(&old, quality)); } }
    for user in std::fs::read_dir(data.join("cache/Users")).into_iter().flatten().flatten() {
        let file = user.path().join("device_settings");
        if let Some(new) = std::fs::read(&file).ok().and_then(|old| with_device_quality(&old, quality, sky::now_ms() as u64)) { let _ = std::fs::write(&file, new); }
    }
    for file in ["ws.port", "ws.addr", "soloist.pid"] { let _ = std::fs::remove_file(data.join(file)); }
    let mut child = Program::new(program(folder)).arg("-n").arg(crate::system::name()).args(["-z", &(options.cache_gb as u32 * 1024).to_string(), "-w", "127.0.0.1:0", "-D"]).arg(&data).arg("-C").arg(cache(folder)).args(leveling(folder, options.level).into_iter().flatten())
        .args((!options.device.is_empty() && crate::listen::outputs().iter().any(|o| o.0 == options.device)).then(|| ["-d", &options.device]).into_iter().flatten()) // a device that is gone would keep it from starting
        .args(options.exclusive.then_some("-e"))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000 /* no window */).spawn().ok()?;
    let job = unsafe {
        let job = Job(CreateJobObjectW(None, None).ok()?);
        let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &limit as *const _ as _, size_of_val(&limit) as u32);
        let _ = AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()));
        job
    };
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(100));
        if child.try_wait().ok()?.is_some() { return None; }
        let Some(port) = std::fs::read_to_string(data.join("ws.port")).ok().and_then(|p| p.trim().parse::<u16>().ok()) else { continue };
        let Ok(stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else { continue };
        let _ = stream.set_nodelay(true);
        if let Ok((socket, _)) = tungstenite::client(format!("ws://127.0.0.1:{port}/"), stream) { job.only(child.id()); set_process(child.id()); return Some((child, job, socket)); }
    }
    let _ = child.kill();
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_build_that_knows_the_switch_gets_it() {
        let folder = std::env::temp_dir().join(format!("rustify-level-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("app")).unwrap();
        assert_eq!(leveling(&folder, Some(1)), None);
        std::fs::write(folder.join("app/CHANGELOG.md"), "Use `--volume-normalization off`").unwrap();
        assert_eq!((leveling(&folder, Some(2)), leveling(&folder, None)), (Some(["--volume-normalization", "loud"]), Some(["--volume-normalization", "off"])));
        let _ = std::fs::remove_dir_all(&folder);
    }

    const SONG: &str = r#"{"uri":"spotify:track:1","entity_type":"track","decorations":{"identity":{"name":"My Song"},"visual_identity":{"cover":[{"url":"https://i/ab67616d0000b2731","size":"xlarge"},{"url":"https://i/ab67616d00001e021","size":"large"},{"url":"https://i/ab67616d000048511","size":"small"}]},"parent":{"entity":{"uri":"spotify:album:2","decorations":{"identity":{"name":"Album"}}}},"creators":[{"entity":{"uri":"spotify:artist:3","decorations":{"identity":{"name":"Artist"}}}}],"playback":{"duration_ms":210000,"content_ratings":["explicit"]}}}"#;

    #[test]
    fn the_songs_are_kept_where_the_user_wanted() {
        let folder = std::env::temp_dir().join(format!("rustify-cache-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(cache(&folder), folder.join("cache"));
        std::fs::write(folder.join(CACHE), folder.join("other").display().to_string()).unwrap();
        assert_eq!(cache(&folder), folder.join("other"));
        // a file stands there: as if the disk was gone
        std::fs::write(folder.join("file"), "").unwrap();
        std::fs::write(folder.join(CACHE), folder.join("file/x").display().to_string()).unwrap();
        assert_eq!(cache(&folder), folder.join("cache"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn parses_state_queue_errors() {
        let Some(Heard::Playback(p)) = parse(&format!(r#"{{"type":"playback_state","status":"playing","audio_quality":{{"tier":"very_high"}},"item":{SONG},"context":{{"uri":"spotify:playlist:9"}},"position":{{"position_ms":45000,"timestamp_ms":1747654321000,"speed":1.0}},"volume":65,"is_active":true,"options":{{"shuffle":true,"repeat":"track"}}}}"#)) else { panic!() };
        let t = p.track.as_ref().unwrap();
        assert_eq!((t.name.as_str(), t.artist_names().as_str(), t.album.uri.as_str(), t.ms, t.explicit), ("My Song", "Artist", "spotify:album:2", 210_000, true));
        assert_eq!((t.cover.as_str(), t.cover_large.as_str()), ("https://i/ab67616d000048511", "https://i/ab67616d00001e021"));
        assert_eq!((p.playing, p.context.as_str(), p.shuffle, p.repeat, p.volume, p.active, p.tier.as_str()), (true, "spotify:playlist:9", true, Repeat::Track, 65, true, "very_high"));
        assert_eq!(p.position, Position { ms: 45_000, at: 1_747_654_321_000, moving: true });
        let Some(Heard::Playback(idle)) = parse(r#"{"type":"playback_state","status":"idle","item":{"uri":"","entity_type":""},"position":{"position_ms":0,"timestamp_ms":0,"speed":0.0}}"#) else { panic!() };
        assert!(!idle.playing && idle.track.is_none());
        let Some(Heard::Queue(q)) = parse(&format!(r#"{{"type":"queue_changed","previous":[],"upcoming":[{{"uid":"a","source":"queue","item":{SONG}}},{{"uid":"b","source":"context","item":{SONG}}}]}}"#)) else { panic!() };
        assert_eq!(q.iter().map(|q| q.1).collect::<Vec<_>>(), [true, false]);
        assert_eq!(parse(r#"{"type":"error","message":"unknown command"}"#), Some(Heard::Error("unknown command".into())));
        assert_eq!((parse("not json"), parse(r#"{"type":"news"}"#)), (None, None));
    }

    #[test]
    fn repeat_needs_two_commands() {
        assert_eq!(Command::Repeat(Repeat::Track).messages(), [r#"{"command":"set_repeat_context","enabled":false,"type":"command"}"#, r#"{"command":"set_repeat_track","enabled":true,"type":"command"}"#]);
        assert_eq!(Command::Seek(30_000).messages(), [r#"{"command":"seek","position_ms":30000,"type":"command"}"#]);
    }

    #[test]
    fn prefs_keep_other_lines() {
        let old = "storage.size=10240\naudio.play_bitrate_enumeration=2\naudio.non_metered_quality_migrated_to_playback_settings=true\ncore.clock_delta=0\n";
        assert_eq!(with_quality(old, 4), "storage.size=10240\ncore.clock_delta=0\naudio.play_bitrate_enumeration=4\naudio.play_bitrate_non_metered_enumeration=4\n");
    }

    #[test]
    fn closes_after_index() {
        let t = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert!(may_close(t(20), t(10), Duration::ZERO) && may_close(t(10), t(10), Duration::ZERO));
        assert!(!may_close(t(10), t(20), Duration::from_secs(14)) && may_close(t(10), t(20), Duration::from_secs(15)));
    }

    #[test]
    fn device_quality_is_changed_with_its_time() {
        let entry = |quality: u8, time: &[u8]| [&[0x0a, 3, b'i', b'd', b'x', 0x10, 1, 0x1a, 2, 0x18, quality, 0x20], time, &[0x0a, 0x2e, 0x10, 2, 0x1a, 2, 0x10, 1]].concat();
        let old = entry(4, &[0x8c, 0xd2, 0xf1, 0xfe, 0xa9, 0x34]);
        let now = 1_797_980_000_000u64;
        let new = with_device_quality(&old, 3, now).unwrap();
        let time = new[12..18].iter().enumerate().fold(0u64, |t, (n, b)| t | ((b & 0x7f) as u64) << (7 * n));
        assert_eq!((new.len(), new[10], time, &new[18..]), (old.len(), 3, now, &old[18..]));
        assert_eq!(with_device_quality(&old, 4, now), None); // nothing to change
        assert_eq!(with_device_quality(b"something else", 3, now), None);
        assert_eq!(with_device_quality(&old[..11], 3, now), None); // cut off
    }

    #[test]
    fn renews_in_time() { assert_eq!([0, 59, 60, 88, 89, 400].map(renewal), [Renewal::NotYet, Renewal::NotYet, Renewal::ForNextStart, Renewal::ForNextStart, Renewal::Now, Renewal::Now]); }

    #[test]
    fn foreign_signatures_are_refused() {
        assert!(!signed_by_spotify(&std::env::current_exe().unwrap())); // unsigned
        assert!(!signed_by_spotify(Path::new("C:\\Windows\\explorer.exe"))); // signed by Microsoft
        assert!(!signed_by_spotify(Path::new("C:\\no such file.exe")));
        let ours = Path::new("soloist/app/soloist.exe");
        if ours.exists() { assert!(signed_by_spotify(ours)); }
    }

    /// Fetches the real build into an empty folder: cargo test -- --ignored fetches
    #[test]
    #[ignore]
    fn fetches_and_installs() {
        let folder = std::env::temp_dir().join("rustify-renew-test");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("app")).unwrap();
        std::fs::write(folder.join("app/soloist.exe"), "an old one").unwrap();
        std::fs::File::options().write(true).open(folder.join("app/soloist.exe")).unwrap().set_modified(SystemTime::now() - Duration::from_secs(70 * 86_400)).unwrap();
        assert_eq!(fetch(&folder), Ok(true));
        assert!(install(&folder));
        assert!(signed_by_spotify(&folder.join("app/soloist.exe")));
        assert_eq!(fetch(&folder), Ok(false)); // nothing newer now
        assert!(!folder.join("new").exists() && !folder.join("old").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_job_keeps_only_one_process() {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        let run = || Program::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
        let (mut keep, mut other) = (run(), run());
        let job = Job(unsafe { CreateJobObjectW(None, None).unwrap() });
        for child in [&keep, &other] { unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).unwrap(); } }
        job.only(keep.id());
        std::thread::sleep(Duration::from_millis(300));
        let ended = [&mut keep, &mut other].map(|child| child.try_wait().unwrap().is_some());
        let _ = (keep.kill(), other.kill());
        assert_eq!(ended, [false, true]);
    }

    #[test]
    fn restart_delays() { assert_eq!([1, 2, 3, 4].map(|n| restart_delay(n).map(|d| d.as_secs())), [Some(2), Some(10), Some(30), None]); }
}
