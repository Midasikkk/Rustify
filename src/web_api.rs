//! Spotify's Web API: the playlists, the search, the liked songs and starting a track in its playlist.
use crate::mixes::{self, MIX, NEW};
use crate::model::*;
use crate::soloist::{Command, Playback};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError { SignIn, Offline, Quota(Duration), Http(u16, String) }

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ApiError::SignIn => f.write_str(tr!("Нужно снова войти в Spotify: нажми на круг с буквой сверху", "You need to log in to Spotify again: press the circle with a letter at the top")),
            ApiError::Offline => f.write_str(tr!("Нет связи со Spotify", "No connection to Spotify")),
            ApiError::Quota(wait) if wait.as_secs() > 5400 => f.write_str(&trf!("Лимит запросов Spotify кончился, снова можно через {} ч.", "Spotify's request limit is used up, try again in {} h", wait.as_secs().div_ceil(3600))),
            ApiError::Quota(wait) => f.write_str(&trf!("Лимит запросов Spotify кончился, снова можно через {} мин.", "Spotify's request limit is used up, try again in {} min", wait.as_secs().div_ceil(60))),
            ApiError::Http(404, _) => f.write_str(tr!("Spotify этого не отдаёт", "Spotify doesn't share this")),
            ApiError::Http(500..=599, _) => f.write_str(tr!("У Spotify сейчас сбой, попробуй чуть позже", "Spotify is having trouble, try again a little later")),
            ApiError::Http(code, words) => f.write_str(&trf!("Spotify ответил {code}: {words}", "Spotify answered {code}: {words}")),
        }
    }
}
type Answer<T> = std::result::Result<T, ApiError>;

pub const SCOPES: &str = "playlist-read-private playlist-read-collaborative user-read-playback-state user-modify-playback-state user-library-read user-library-modify playlist-modify-public playlist-modify-private user-read-recently-played user-follow-read user-top-read user-follow-modify user-read-playback-position";
pub const REDIRECT: &str = "http://127.0.0.1:8989/login";

pub fn agent() -> Agent {
    Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .http_status_as_error(false).timeout_global(Some(Duration::from_secs(20))).input_buffer_size(16 << 10).output_buffer_size(16 << 10)
        .user_agent("Mozilla/5.0").build().new_agent()
}

struct Access { client: String, refresh: String, token: String, until: Option<Instant> }

pub struct WebApi { agent: Agent, base: String, accounts: String, access: Mutex<Access>, spent: Mutex<HashMap<String, Instant>>, keep: Box<dyn Fn(&str) + Send + Sync> }

impl WebApi {
    /// `keep` stores the refresh token whenever Spotify gives a new one.
    pub fn new(client: &str, refresh: &str, keep: impl Fn(&str) + Send + Sync + 'static) -> WebApi {
        #[cfg(feature = "demo")]
        if let Ok(base) = std::env::var("RUSTIFY_API") { return WebApi::at(&base, &base, client, "demo", keep); } // a made-up Spotify, see tools/phone.py
        WebApi::at("https://api.spotify.com/v1", "https://accounts.spotify.com", client, refresh, keep)
    }
    fn at(base: &str, accounts: &str, client: &str, refresh: &str, keep: impl Fn(&str) + Send + Sync + 'static) -> WebApi {
        let access = Access { client: client.into(), refresh: refresh.into(), token: String::new(), until: None };
        WebApi { agent: agent(), base: base.into(), accounts: accounts.into(), access: Mutex::new(access), spent: Mutex::default(), keep: Box::new(keep) }
    }

    pub fn signed_in(&self) -> bool { !self.access.lock().unwrap().refresh.is_empty() }
    pub fn sign_out(&self) { let mut a = self.access.lock().unwrap(); (a.refresh, a.token, a.until) = (String::new(), String::new(), None); }

    fn token(&self) -> Answer<String> {
        let mut access = self.access.lock().unwrap();
        if access.until.is_some_and(|t| t > Instant::now()) { return Ok(access.token.clone()); }
        if access.refresh.is_empty() { return Err(ApiError::SignIn); }
        let form = [("grant_type", "refresh_token"), ("refresh_token", &access.refresh), ("client_id", &access.client)];
        let answer = self.exchange(&form)?;
        self.accept(&mut access, &answer)?;
        Ok(access.token.clone())
    }

    fn exchange(&self, form: &[(&str, &str)]) -> Answer<Value> {
        let mut answer = self.agent.post(format!("{}/api/token", self.accounts)).send_form(form.iter().copied()).map_err(|_| ApiError::Offline)?;
        match answer.status().as_u16() {
            200 => serde_json::from_str(&answer.body_mut().read_to_string().map_err(|_| ApiError::Offline)?).map_err(|_| ApiError::Offline),
            400 | 401 => Err(ApiError::SignIn),
            code => Err(ApiError::Http(code, tr!("вход", "login").into())),
        }
    }

    fn accept(&self, access: &mut Access, answer: &Value) -> Answer<()> {
        access.token = answer["access_token"].as_str().ok_or(ApiError::SignIn)?.into();
        access.until = Some(Instant::now() + Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60)));
        if let Some(new) = answer["refresh_token"].as_str() && new != access.refresh { access.refresh = new.into(); (self.keep)(new); }
        Ok(())
    }

    /// Opens Spotify's page with `open` and waits until the user has agreed there.
    pub fn sign_in(&self, client: &str, open: impl Fn(&str)) -> Answer<bool> {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        static LAST: AtomicUsize = AtomicUsize::new(0);
        let mine = LAST.fetch_add(1, SeqCst) + 1;
        let knock = || std::net::TcpListener::bind("127.0.0.1:8989");
        let door = (0..10).find_map(|_| knock().map_err(|_| std::thread::sleep(Duration::from_millis(100))).ok()).map_or_else(knock, Ok).map_err(|_| ApiError::Http(0, tr!("порт 8989 занят другой программой", "port 8989 is used by another program").into()))?;
        let (secret, state) = (crate::system::random_text(), crate::system::random_text());
        let challenge = crate::system::base64url(&crate::system::sha256(secret.as_bytes()));
        open(&format!("{}/authorize?response_type=code&client_id={client}&redirect_uri={}&code_challenge_method=S256&code_challenge={challenge}&state={state}&scope={}", self.accounts, encode(REDIRECT), encode(SCOPES)));
        let _ = door.set_nonblocking(true);
        let end = Instant::now() + Duration::from_secs(300);
        let code = loop {
            if LAST.load(SeqCst) != mine { return Ok(false); }
            if Instant::now() > end { return Err(ApiError::SignIn); }
            let Ok((mut guest, _)) = door.accept() else { std::thread::sleep(Duration::from_millis(200)); continue };
            let _ = (guest.set_nonblocking(false), guest.set_read_timeout(Some(Duration::from_secs(3))));
            let mut bytes = [0; 4096];
            let n = guest.read(&mut bytes).unwrap_or(0);
            let head = String::from_utf8_lossy(&bytes[..n]).into_owned();
            let query = head.split(' ').nth(1).and_then(|p| p.strip_prefix("/login?")).unwrap_or("").to_string();
            let part = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).map(str::to_string);
            let good = part("state").as_deref() == Some(&state);
            let words = if good && part("code").is_some() { tr!("Готово, вернись в Rustify", "Done, go back to Rustify") } else { tr!("Вход не удался", "Login failed") };
            let page = format!("<!doctype html><meta charset=utf-8><title>Rustify</title><body style='font:24px sans-serif;background:#0b1626;color:#fff;display:grid;place-items:center;height:90vh'>{words}");
            let _ = write!(guest, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
            if !good { continue; }
            break part("code").ok_or(ApiError::SignIn)?;
        };
        let answer = self.exchange(&[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", REDIRECT), ("client_id", client), ("code_verifier", &secret)])?;
        let mut access = self.access.lock().unwrap();
        access.client = client.into();
        self.spent.lock().unwrap().clear(); // another app of Spotify may have a limit of its own
        self.accept(&mut access, &answer).map(|_| true)
    }

    pub fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer<Value> {
        // Spotify wants no more questions of a kind whose limit is used up; the other kinds still work
        let kind = kind(method, path);
        if let Some(wait) = self.spent.lock().unwrap().get(&kind).and_then(|until| until.checked_duration_since(Instant::now())) { return Err(ApiError::Quota(wait)); }
        let (mut renewed, mut tries) = (false, 0);
        loop {
            let request = ureq::http::Request::builder().method(method).uri(format!("{}{path}", self.base)).header("Authorization", format!("Bearer {}", self.token()?));
            let begin = Instant::now();
            let answer = match &body {
                Some(body) => self.agent.run(request.header("Content-Type", "application/json").body(body.to_string()).unwrap()),
                None if method == "GET" => self.agent.run(request.body(()).unwrap()),
                None => self.agent.run(request.body(String::new()).unwrap()),
            };
            let mut answer = answer.map_err(|_| ApiError::Offline)?;
            let code = answer.status().as_u16();
            crate::system::log(&format!("{method} {} {code} {} ms", path.split('?').next().unwrap(), begin.elapsed().as_millis()));
            let wait = answer.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(1);
            let text = answer.body_mut().with_config().limit(50 << 20).read_to_string().map_err(|_| ApiError::Offline)?;
            let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            match code {
                200..=299 => return Ok(value),
                401 if !renewed => { renewed = true; self.access.lock().unwrap().until = None; }
                401 => return Err(ApiError::SignIn),
                429 if text.contains("QUOTA_EXCEEDED") || wait > 30 || tries == 3 => {
                    let wait = Duration::from_secs(wait);
                    self.spent.lock().unwrap().insert(kind, Instant::now() + wait);
                    return Err(ApiError::Quota(wait));
                }
                429 => { tries += 1; std::thread::sleep(Duration::from_secs(wait)); }
                _ => return Err(ApiError::Http(code, value["error"]["message"].as_str().unwrap_or("").into())),
            }
        }
    }
    fn get(&self, path: &str) -> Answer<Value> { self.call("GET", path, None) }

    /// All rows of a list that comes in pages.
    fn rows(&self, path: &str, page: usize) -> Answer<Vec<Value>> {
        let mut rows = Vec::new();
        loop {
            let mut answer = self.get(&format!("{path}{}limit={page}&offset={}", if path.contains('?') { '&' } else { '?' }, rows.len()))?;
            let total = answer["total"].as_u64().unwrap_or(0) as usize;
            let Value::Array(items) = answer["items"].take() else { return Ok(rows) };
            if items.is_empty() { return Ok(rows); }
            rows.extend(items);
            if rows.len() >= total { return Ok(rows); }
        }
    }

    /// The account: `uri` is its id, `below` the large picture.
    pub fn me(&self) -> Answer<Card> { let me = self.get("/me")?; Ok(Card { name: words(&me["display_name"]), uri: words(&me["id"]), cover: image(&me["images"], 64), below: image(&me["images"], 160), ..Default::default() }) }
    /// What the user has played most: in the last weeks, in half a year, in about a year.
    pub fn tops(&self, span: usize) -> Answer<Tops> {
        let get = |what: &str| self.get(&format!("/me/top/{what}?time_range={}&limit=20", ["short_term", "medium_term", "long_term"][span]));
        let (artists, tracks) = (get("artists")?, get("tracks")?);
        Ok(Tops { artists: artists["items"].as_array().into_iter().flatten().map(card).collect(), tracks: tracks["items"].as_array().into_iter().flatten().map(track).collect() })
    }
    /// The artists the user follows.
    pub fn followed(&self) -> Answer<Vec<Card>> {
        let (mut all, mut after) = (Vec::new(), String::new());
        loop {
            let answer = self.get(&format!("/me/following?type=artist&limit=50{after}"))?;
            let (page, next) = (&answer["artists"]["items"], words(&answer["artists"]["cursors"]["after"]));
            all.extend(page.as_array().into_iter().flatten().map(card));
            if next.is_empty() || page.as_array().is_none_or(Vec::is_empty) || all.len() >= 1000 { return Ok(all); }
            after = format!("&after={next}");
        }
    }

    pub fn playlists(&self) -> Answer<Vec<Card>> { Ok(self.rows("/me/playlists", 50)?.iter().filter(|p| p["uri"].is_string()).map(card).collect()) }
    /// The songs that were played last, and the lists they were played from. `known` are lists whose names are known already.
    pub fn recent(&self, known: &[Card]) -> Answer<(Vec<Track>, Vec<Card>)> {
        let (mut tracks, mut heard): (Vec<Track>, Vec<Card>) = Default::default();
        for row in self.get("/me/player/recently-played?limit=50")?["items"].as_array().into_iter().flatten() {
            let (track, uri) = (track(&row["track"]), words(&row["context"]["uri"]));
            let uri = if uri.ends_with(":collection") { LIKED.to_string() } else { uri };
            if heard.len() < 8 && (uri == LIKED || can_start(&uri) && !uri.is_empty()) && !heard.iter().any(|c| c.uri == uri) {
                let card = known.iter().find(|c| c.uri == uri).cloned().or_else(|| match uri.as_str() {
                    LIKED => Some(Card { uri: uri.clone(), ..Default::default() }),
                    _ if track.album.uri == uri => Some(Card { uri: uri.clone(), name: track.album.name.clone(), cover: track.cover_large.clone(), ..Default::default() }),
                    _ => self.public(&uri),
                });
                heard.extend(card);
            }
            if tracks.len() < 30 && !tracks.iter().any(|t| t.uri == track.uri) { tracks.push(track); }
        }
        Ok((tracks, heard))
    }
    /// The tests have everything at one address.
    fn outside<'a>(&'a self, address: &'a str) -> &'a str { if self.base.starts_with("https://api.spotify.com") { address } else { &self.base } }

    /// A list that Spotify has made itself, with its first songs as its widget shows them to everybody.
    fn made(&self, uri: &str, old: Option<&List>) -> Option<List> {
        let begin = Instant::now();
        let page = self.agent.get(format!("{}/embed/{}", self.outside("https://open.spotify.com"), uri.strip_prefix("spotify:")?.replace(':', "/"))).header("Accept-Language", tr!("ru", "en")).call().and_then(|mut a| Ok((a.status().as_u16(), a.body_mut().read_to_string()?)));
        let list = page.as_ref().ok().and_then(|p| mixes::widget(&p.1, uri));
        crate::system::log(&format!("widget {} {} songs {} ms", match &page { Ok(page) => page.0.to_string(), Err(error) => error.to_string() }, list.as_ref().map_or(0, |l| l.tracks.len()), begin.elapsed().as_millis()));
        let mut list = list?;
        fill(&mut list.tracks, old.into_iter().flat_map(|l| &l.tracks));
        if mixes::is_made(uri) { self.complete(&mut list.tracks); list.snapshot = mixes::made_at(uri); }
        if uri.contains(":album:") {
            list.kind = "Альбом".into();
            for track in &mut list.tracks { track.album = Named { name: list.name.clone(), uri: uri.into() }; }
        }
        Some(list)
    }

    /// The widget names neither albums nor covers.
    fn complete(&self, tracks: &mut [Track]) {
        let mut bare: Vec<&mut Track> = tracks.iter_mut().filter(|t| t.bare()).collect();
        for part in bare.chunks_mut(50) {
            let ids: Vec<&str> = part.iter().filter_map(|t| t.uri.rsplit(':').next()).collect();
            let Ok(more) = self.get(&format!("/tracks?ids={}", ids.join(","))) else { break };
            for (old, new) in part.iter_mut().zip(more["tracks"].as_array().into_iter().flatten()) { if new["uri"].is_string() { **old = Track { uri: old.uri.clone(), ..track(new) }; } }
        }
    }

    fn similar(&self, name: &str) -> Option<Vec<String>> { mixes::similar(&self.agent, self.outside("https://api.deezer.com"), name) }
    fn top_artists(&self) -> Answer<Vec<Card>> { Ok(self.get("/me/top/artists?time_range=short_term&limit=12")?["items"].as_array().into_iter().flatten().map(card).collect()) }

    /// Artists that sound like the ones the user listens to most, but are not among them.
    fn unheard(&self, top: &[Card]) -> Answer<Vec<String>> {
        let known: Vec<String> = top.iter().map(|c| c.name.clone()).collect();
        let similar: Vec<Vec<String>> = mixes::together(&known, |name| self.similar(name)).into_iter().flatten().collect();
        if similar.is_empty() && !known.is_empty() { return Err(ApiError::Offline); }
        Ok(mixes::unheard(&similar, &known, 12))
    }
    /// The new albums of these artists and of the ones the user follows, the newest first.
    pub fn released(&self, top: &[Card]) -> Answer<Vec<Card>> {
        let mut names: Vec<String> = top.iter().map(|c| c.name.clone()).collect();
        for artist in self.followed().unwrap_or_default() { if names.len() < 150 && !names.contains(&artist.name) { names.push(artist.name); } }
        let found: Vec<_> = mixes::together(&names, |name| {
            let found = mixes::released(&self.agent, self.outside("https://api.deezer.com"), name);
            if self.base.starts_with("https") { std::thread::sleep(Duration::from_millis(700)); } // Deezer answers fifty questions in five seconds
            found
        }).into_iter().flatten().collect();
        if found.is_empty() && !names.is_empty() { return Err(ApiError::Offline); }
        let mut all: Vec<_> = found.into_iter().flatten().collect();
        all.sort_by(|a, b| b.0.cmp(&a.0));
        let mut cards: Vec<Card> = Vec::new();
        for (_, card) in all { if cards.len() < 12 && !cards.iter().any(|c| mixes::same(&c.name, &card.name)) { cards.push(card); } }
        Ok(cards)
    }
    /// The address of such an album at Spotify.
    pub fn find_release(&self, uri: &str) -> Answer<Option<String>> {
        let (artist, title) = uri.trim_start_matches(mixes::RELEASE).split_once('\n').unwrap_or_default();
        let answer = self.get(&format!("/search?q={}&type=album&limit=10", encode(&format!("{title} {artist}"))))?;
        let all: Vec<&Value> = answer["albums"]["items"].as_array().into_iter().flatten().filter(|a| a["artists"].as_array().into_iter().flatten().any(|s| s["name"].as_str().is_some_and(|n| mixes::same(n, artist)))).collect();
        let named = |a: &&&Value| a["name"].as_str().is_some_and(|n| mixes::same(n, title));
        Ok(all.iter().find(named).or(all.first()).map(|a| words(&a["uri"])))
    }
    pub fn fresh(&self, top: &[Card]) -> Answer<Vec<Card>> {
        let found = mixes::together(&self.unheard(top)?, |name| {
            let answer = self.get(&format!("/search?q={}&type=artist&limit=5", encode(name)))?;
            Ok(answer["artists"]["items"].as_array().into_iter().flatten().filter(|a| a["name"].as_str().is_some_and(|n| mixes::same(n, name))).map(card).next())
        });
        found.into_iter().filter_map(|c| c.transpose()).collect()
    }

    /// A mix of this client: songs of an artist and of similar ones, or only of artists that are new to the user. Another one every day.
    fn mix(&self, uri: &str, old: Option<&List>) -> Answer<List> {
        let day = mixes::today();
        if let Some(old) = old && old.snapshot == day { return Ok(old.clone()); }
        let (name, cover, names) = if uri == NEW { (tr!("Открытия дня", "Discoveries of the day").to_string(), String::new(), self.unheard(&self.top_artists()?)?) } else {
            let Card { name, cover, .. } = self.singer(&uri[MIX.len()..])?;
            let mut names = vec![name.clone()];
            names.extend(self.similar(&name).unwrap_or_default());
            (trf!("Микс: {}", "{} Mix", name), cover, names)
        };
        let seed = uri.bytes().chain(day.bytes()).fold(7u64, |sum, b| sum.wrapping_mul(31).wrapping_add(b as u64));
        let mut dice = crate::order::Dice::new(seed);
        let mut tracks: Vec<Track> = Vec::new();
        for (n, found) in mixes::together(&names, |name| Ok((name.clone(), self.get(&format!("/search?q={}&type=track&limit=10", encode(&format!("artist:\"{name}\"")))) ?))).into_iter().enumerate() {
            let (name, answer) = found?;
            let mut songs: Vec<Track> = answer["tracks"]["items"].as_array().into_iter().flatten().map(track).filter(|t| t.playable && t.artists.iter().any(|a| mixes::same(&a.name, &name))).collect();
            for _ in 0..if n == 0 && uri != NEW { 8 } else { 4 } { if !songs.is_empty() { tracks.push(songs.remove(dice.roll(songs.len()))); } }
        }
        let order = crate::order::shuffled(&tracks.iter().collect::<Vec<_>>(), tracks.first().map_or("", |t| &t.uri), &[], &mut dice);
        let tracks: Vec<Track> = order.iter().filter_map(|uri| tracks.iter().find(|t| t.uri == *uri).cloned()).collect();
        let cover = if cover.is_empty() { tracks.first().map_or(String::new(), |t| t.cover_large.clone()) } else { cover };
        // without the similar artists it is asked for again the next time
        Ok(List { uri: uri.into(), name, kind: "Плейлист".into(), description: tr!("Собран из похожей музыки, завтра будет другой", "Made of similar music, a new one comes tomorrow").into(), cover, people: vec![Named { name: "Rustify".into(), uri: String::new() }], snapshot: if names.len() > 1 { day } else { String::new() }, total: tracks.len() as u32, tracks, ..Default::default() })
    }

    /// The name and the cover as everybody can see them: Spotify tells other programs nothing else about the lists it has made itself.
    fn public(&self, uri: &str) -> Option<Card> {
        let open = self.outside("https://open.spotify.com");
        let page = format!("https://open.spotify.com/{}", uri.trim_start_matches("spotify:").replace(':', "/"));
        let text = self.agent.get(format!("{open}/oembed?url={}", encode(&page))).header("Accept-Language", tr!("ru", "en")).call().ok()?.body_mut().read_to_string().ok()?;
        let about: Value = serde_json::from_str(&text).ok()?;
        about["title"].is_string().then(|| Card { uri: uri.into(), name: words(&about["title"]), cover: words(&about["thumbnail_url"]), round: uri.contains(":artist:"), ..Default::default() })
    }
    /// The covers of songs, from the pages that everybody can see.
    pub fn covers(&self, uris: &[String]) -> Vec<(String, String)> {
        mixes::together(uris, |uri| self.public(uri).filter(|c| !c.cover.is_empty()).map(|c| (uri.clone(), c.cover))).into_iter().flatten().collect()
    }
    /// The mixes that the normal Spotify has shown on this computer, and up to when its files were read. The `known` ones are only asked for again with `renew`: Spotify changes their covers.
    pub fn remembered(&self, user: &str, since: u64, known: &[String], renew: bool) -> (Vec<Card>, u64) {
        let (ids, seen) = mixes::remembered(user, since);
        let mut new: Vec<String> = ids.into_iter().map(|id| format!("spotify:playlist:{id}")).filter(|uri| !known.contains(uri)).collect();
        new.sort_by_key(|uri| mixes::rank(uri));
        new.truncate(36); // more are not shown anyway
        if renew { new.extend_from_slice(known); }
        let cards: Vec<Card> = mixes::together(&new, |uri| self.public(uri)).into_iter().flatten().collect();
        let seen = if cards.is_empty() && !new.is_empty() { since } else { seen }; // no connection: once more the next time
        (cards, seen)
    }
    /// The artists and songs of the last weeks, and the saved albums.
    pub fn shelves(&self) -> Answer<Shelves> {
        let albums = self.get("/me/albums?limit=50")?["items"].as_array().into_iter().flatten().map(|a| card(&a["album"])).collect();
        let shows = self.get("/me/shows?limit=50").map_or(vec![], |s| s["items"].as_array().into_iter().flatten().map(|s| card(&s["show"])).collect());
        let artists = match self.top_artists() { Err(ApiError::Http(403, _)) => return Ok(Shelves { albums, shows, closed: true, ..Default::default() }), answer => answer? };
        let top = self.get("/me/top/tracks?time_range=short_term&limit=10")?;
        Ok(Shelves { albums, shows, artists, top: top["items"].as_array().into_iter().flatten().map(track).collect(), ..Default::default() })
    }

    /// A playlist, an album or `liked`. `old` is what is kept on the disk: it is given back while the snapshot is the same.
    pub fn list(&self, uri: &str, old: Option<&List>, me: &str) -> Answer<List> {
        match self.whole(uri, old, me) {
            // Spotify answers only so many questions a day: then what is known, or what everybody can see
            Err(ApiError::Quota(wait)) => old.filter(|l| !l.tracks.is_empty()).cloned().or_else(|| if uri.contains(":playlist:") || uri.contains(":album:") { self.made(uri, None) } else { None }).ok_or(ApiError::Quota(wait)),
            answer => answer,
        }
    }

    fn whole(&self, uri: &str, old: Option<&List>, me: &str) -> Answer<List> {
        let id = uri.rsplit(':').next().unwrap_or("");
        if uri == LIKED {
            let mut first = self.get("/me/tracks?limit=50")?;
            let snapshot = format!("{} {}", first["total"], first["items"][0]["added_at"]);
            if let Some(old) = old && old.snapshot == snapshot && dated(old) { return Ok(old.clone()); }
            let top = first["items"].take().as_array().into_iter().flatten().map(row).collect();
            let tracks = match joined(top, first["total"].as_u64().unwrap_or(0) as usize, old.filter(|l| dated(l)).map_or(&[], |l| &l.tracks)) { Some(tracks) => tracks, None => self.rows("/me/tracks", 50)?.iter().map(row).collect() };
            return Ok(List { uri: LIKED.into(), name: "Любимые треки".into(), kind: "Плейлист".into(), total: tracks.len() as u32, snapshot, tracks, ..Default::default() });
        }
        if uri.contains(":album:") {
            let album = self.get(&format!("/albums/{id}"))?;
            let cover = image(&album["images"], 140);
            let parent = Named { name: words(&album["name"]), uri: uri.into() };
            let mut rows = album["tracks"]["items"].as_array().cloned().unwrap_or_default();
            if rows.len() < album["tracks"]["total"].as_u64().unwrap_or(0) as usize { rows = self.rows(&format!("/albums/{id}/tracks"), 50)?; }
            let tracks: Vec<Track> = rows.iter().map(|t| Track { album: parent.clone(), cover: image(&album["images"], 44), cover_large: image(&album["images"], 242), ..track(t) }).collect();
            let kind = match album["album_type"].as_str() { Some("single") => "Сингл", Some("compilation") => "Сборник", _ => "Альбом" };
            return Ok(List { uri: uri.into(), name: parent.name, kind: kind.into(), cover, people: named(&album["artists"]), total: tracks.len() as u32, description: words(&album["release_date"]), tracks, ..Default::default() });
        }
        if uri.contains(":show:") { return self.podcast(uri, id, old); }
        if uri.starts_with(MIX) { return self.mix(uri, old); }
        if mixes::is_made(uri) && let Some(old) = old.filter(|l| l.snapshot == mixes::made_at(uri) && !l.tracks.is_empty()) {
            let mut list = old.clone();
            self.complete(&mut list.tracks);
            return Ok(list);
        }
        // of the lists that Spotify has made itself it refuses either everything or only the songs
        match self.playlist(uri, id, old, me) { Err(ApiError::Http(403 | 404, _)) if let Some(list) = self.made(uri, old) => Ok(list), list => list }
    }

    /// A podcast with its newest episodes. The older ones that were asked for already stay.
    fn podcast(&self, uri: &str, id: &str, old: Option<&List>) -> Answer<List> {
        let about = self.get(&format!("/shows/{id}"))?;
        let show = Named { name: words(&about["name"]), uri: uri.into() };
        let page = self.get(&format!("/shows/{id}/episodes?limit=50"))?;
        let mut tracks: Vec<Track> = page["items"].as_array().into_iter().flatten().filter(|e| e["uri"].is_string()).map(|e| episode(e, &show, &about["images"])).collect();
        if let Some((at, old)) = old.and_then(|old| Some((old.tracks.iter().position(|t| Some(&t.uri) == tracks.last().map(|l| &l.uri))?, old))) { tracks.extend_from_slice(&old.tracks[at + 1..]); }
        Ok(List { uri: uri.into(), name: show.name, kind: "Подкаст".into(), cover: image(&about["images"], 140), people: vec![Named { name: words(&about["publisher"]), uri: String::new() }], total: page["total"].as_u64().unwrap_or(0) as u32, description: words(&about["description"]), tracks, ..Default::default() })
    }
    /// The next fifty episodes.
    pub fn older(&self, list: &List) -> Answer<List> {
        let page = self.get(&format!("/shows/{}/episodes?limit=50&offset={}", list.uri.rsplit(':').next().unwrap_or(""), list.tracks.len()))?;
        let (mut list, show) = (list.clone(), Named { name: list.name.clone(), uri: list.uri.clone() });
        let more: Vec<Track> = page["items"].as_array().into_iter().flatten().filter(|e| e["uri"].is_string()).map(|e| episode(e, &show, &Value::Null)).filter(|e| !list.tracks.iter().any(|t| t.uri == e.uri)).collect();
        if more.is_empty() { list.total = list.tracks.len() as u32; }
        list.tracks.extend(more);
        Ok(list)
    }

    fn playlist(&self, uri: &str, id: &str, old: Option<&List>, me: &str) -> Answer<List> {
        let about = self.get(&format!("/playlists/{id}?fields=name,description,public,collaborative,owner(id,display_name),images,followers.total,snapshot_id"))?;
        let snapshot = words(&about["snapshot_id"]);
        // Spotify names an old snapshot for minutes after a change, but its rows are always the new ones
        let known = old.filter(|old| !snapshot.is_empty() && dated(old) && (old.snapshot == snapshot || revision(&old.snapshot).zip(revision(&snapshot)).is_some_and(|(mine, named)| mine >= named)));
        let snapshot = known.map_or(snapshot, |old| old.snapshot.clone());
        let tracks = match known { Some(old) => old.tracks.clone(), None => self.rows(&format!("/playlists/{id}/items"), 100)?.iter().map(row).collect() };
        let owner = Named { name: words(&about["owner"]["display_name"]), uri: words(&about["owner"]["id"]) };
        let mut people = vec![owner.clone()];
        for t in &tracks { if !t.added_by.is_empty() && !people.iter().any(|p| p.uri == t.added_by) { people.push(Named { name: String::new(), uri: t.added_by.clone() }); } }
        Ok(List { uri: uri.into(), name: words(&about["name"]), kind: if about["public"] == true { "Открытый плейлист" } else { "Закрытый плейлист" }.into(), description: words(&about["description"]), cover: image(&about["images"], 140),
            mine: owner.uri == me || about["collaborative"] == true, people, faces: vec![], followers: about["followers"]["total"].as_u64().unwrap_or(0) as u32, snapshot, total: tracks.len() as u32, tracks })
    }

    fn singer(&self, id: &str) -> Answer<Card> {
        match self.get(&format!("/artists/{id}")) { Err(ApiError::Quota(wait)) => self.public(&format!("spotify:artist:{id}")).ok_or(ApiError::Quota(wait)), about => about.map(|a| card(&a)) }
    }

    pub fn artist(&self, uri: &str) -> Answer<(Card, Vec<Card>)> {
        let id = uri.rsplit(':').next().unwrap_or("");
        let about = self.singer(id)?;
        let albums = match self.get(&format!("/artists/{id}/albums?include_groups=album,single&limit=10")) {
            // the search has a limit of its own
            Err(ApiError::Quota(_)) => {
                let found = self.get(&format!("/search?q={}&type=album&limit=10", encode(&format!("artist:\"{}\"", about.name))))?;
                return Ok((about, found["albums"]["items"].as_array().into_iter().flatten().filter(|a| a["artists"].as_array().into_iter().flatten().any(|s| s["uri"] == uri)).map(card).collect()));
            }
            albums => albums?,
        };
        let mut cards: Vec<Card> = albums["items"].as_array().into_iter().flatten().map(card).collect();
        while cards.len() < (albums["total"].as_u64().unwrap_or(0) as usize).min(50) {
            let more = self.get(&format!("/artists/{id}/albums?include_groups=album,single&limit=10&offset={}", cards.len()))?;
            let more: Vec<Card> = more["items"].as_array().into_iter().flatten().map(card).collect();
            if more.is_empty() { break; }
            cards.extend(more);
        }
        Ok((about, cards))
    }

    pub fn search(&self, words: &str) -> Answer<Found> {
        let answer = self.get(&format!("/search?q={}&type=track,album,playlist,artist,show&limit=10", encode(words)))?;
        let cards = |kind: &str| answer[kind]["items"].as_array().into_iter().flatten().filter(|c| c["uri"].is_string()).map(card).collect();
        Ok(Found { words: words.into(), tracks: answer["tracks"]["items"].as_array().into_iter().flatten().map(track).collect(), albums: cards("albums"), playlists: cards("playlists"), artists: cards("artists"), shows: cards("shows") })
    }

    /// Starts the track inside of its playlist; without a track, the playlist from its beginning.
    pub fn play(&self, context: &str, uri: Option<&str>, ms: u32, device: &str) -> Answer<()> {
        let body = match uri { Some(uri) => json!({ "context_uri": context, "offset": { "uri": uri }, "position_ms": ms }), None => json!({ "context_uri": context }) };
        match self.call("PUT", &play_at(device), Some(body)) {
            // that a podcast can be the place to play from is nowhere promised
            Err(ApiError::Http(400 | 403, _)) if context.contains(":show:") && uri.is_some() => self.play_tracks(&[uri.unwrap_or("").to_string()], ms, device),
            answer => answer.map(|_| ()),
        }
    }
    pub fn play_tracks(&self, uris: &[String], ms: u32, device: &str) -> Answer<()> {
        self.call("PUT", &play_at(device), Some(json!({ "uris": uris, "position_ms": ms }))).map(|_| ())
    }
    /// The id, the name and the kind of every device that can play.
    pub fn devices(&self) -> Answer<Vec<Device>> {
        Ok(self.get("/me/player/devices")?["devices"].as_array().into_iter().flatten().map(|d| Device { id: words(&d["id"]), name: words(&d["name"]), kind: words(&d["type"]), active: d["is_active"] == true, volume: d["volume_percent"].as_u64().filter(|_| d["supports_volume"] != false).map(|v| v as u8) }).collect())
    }
    /// What plays now, wherever that is; `own` is the device of this client.
    pub fn player(&self, own: &str) -> Answer<Playback> {
        let p = self.get("/me/player")?;
        let repeat = match p["repeat_state"].as_str() { Some("context") => Repeat::Context, Some("track") => Repeat::Track, _ => Repeat::Off };
        let position = Position { ms: p["progress_ms"].as_u64().unwrap_or(0) as u32, at: sky::now_ms() as u64, moving: p["is_playing"] == true };
        Ok(Playback { playing: p["is_playing"] == true, track: p["item"]["uri"].is_string().then(|| track(&p["item"])), context: words(&p["context"]["uri"]), position, shuffle: p["shuffle_state"] == true, repeat, volume: 0, active: p["device"]["id"] == own, tier: String::new() })
    }
    pub fn move_to(&self, device: &str) -> Answer<()> { self.call("PUT", "/me/player", Some(json!({ "device_ids": [device] }))).map(|_| ()) }

    /// Does it on the device that plays now, wherever that is.
    pub fn steer(&self, command: &Command) -> Answer<()> {
        let (method, path) = match command {
            Command::Play(_) => ("PUT", "play".to_string()),
            Command::Pause => ("PUT", "pause".to_string()),
            Command::Next => ("POST", "next".to_string()),
            Command::Previous => ("POST", "previous".to_string()),
            Command::Seek(ms) => ("PUT", format!("seek?position_ms={ms}")),
            Command::Volume(volume) => ("PUT", format!("volume?volume_percent={volume}")),
            Command::Shuffle(on) => ("PUT", format!("shuffle?state={on}")),
            Command::Repeat(mode) => ("PUT", format!("repeat?state={}", match mode { Repeat::Off => "off", Repeat::Context => "context", Repeat::Track => "track" })),
            Command::Queue(uri) => ("POST", format!("queue?uri={}", encode(uri))),
            Command::GetQueue => return Ok(()),
        };
        self.call(method, &format!("/me/player/{path}"), None).map(|_| ())
    }

    /// A song of which only the address is known.
    pub fn song(&self, uri: &str) -> Answer<Track> { Ok(Track { uri: uri.into(), ..track(&self.get(&format!("/tracks/{}", uri.rsplit(':').next().unwrap_or("")))?) }) }
    /// The uris of the liked songs by the newest ones and those that are kept; `None` if that does not fit together.
    pub fn liked(&self, old: &List) -> Answer<Option<HashSet<String>>> {
        let first = self.get("/me/tracks?limit=50")?;
        let top = first["items"].as_array().into_iter().flatten().map(row).collect();
        Ok(joined(top, first["total"].as_u64().unwrap_or(0) as usize, &old.tracks).map(|all| all.into_iter().map(|t| t.uri).collect()))
    }
    pub fn is_saved(&self, uri: &str) -> Answer<bool> { Ok(self.get(&format!("/me/library/contains?uris={}", encode(uri)))?[0] == true) }
    pub fn save(&self, uris: &[String], on: bool) -> Answer<()> { uris.chunks(40).try_for_each(|part| self.call(if on { "PUT" } else { "DELETE" }, &format!("/me/library?uris={}", encode(&part.join(","))), None).map(|_| ())) }
    /// Adds up to 100 tracks, to the end or before the track that is at `place`. As the next two it answers with the playlist's new snapshot.
    pub fn add(&self, playlist: &str, uris: &[String], place: Option<usize>) -> Answer<String> {
        let mut body = json!({ "uris": uris });
        if let Some(place) = place { body["position"] = place.into(); }
        self.call("POST", &items(playlist), Some(body)).map(|a| words(&a["snapshot_id"]))
    }
    /// Takes out up to 100 tracks, every copy of them.
    pub fn remove(&self, playlist: &str, uris: &[String]) -> Answer<String> { self.call("DELETE", &items(playlist), Some(json!({ "items": uris.iter().map(|u| json!({ "uri": u })).collect::<Vec<_>>() }))).map(|a| words(&a["snapshot_id"])) }
    pub fn reorder(&self, playlist: &str, from: usize, len: usize, to: usize) -> Answer<String> { self.call("PUT", &items(playlist), Some(json!({ "range_start": from, "range_length": len, "insert_before": to }))).map(|a| words(&a["snapshot_id"])) }
    /// A new playlist of the user, which only they see.
    pub fn create(&self, name: &str, about: &str) -> Answer<Card> {
        let mut body = json!({ "name": name, "public": false });
        if !about.is_empty() { body["description"] = about.into(); }
        self.call("POST", "/me/playlists", Some(body)).map(|p| card(&p))
    }
    pub fn edit(&self, playlist: &str, name: &str, description: &str) -> Answer<()> {
        let mut body = json!({ "name": name });
        if !description.is_empty() { body["description"] = description.into(); }
        self.call("PUT", &format!("/playlists/{}", playlist.rsplit(':').next().unwrap()), Some(body)).map(|_| ())
    }
}

/// Without a device it is the one that plays now.
fn play_at(device: &str) -> String { if device.is_empty() { "/me/player/play".into() } else { format!("/me/player/play?device_id={device}") } }
fn items(playlist: &str) -> String { format!("/playlists/{}/items", playlist.rsplit(':').next().unwrap()) }
fn words(value: &Value) -> String { value.as_str().unwrap_or("").to_string() }
fn named(list: &Value) -> Vec<Named> { list.as_array().into_iter().flatten().map(|a| Named { name: words(&a["name"]), uri: words(&a["uri"]) }).filter(|a| !a.name.is_empty()).collect() }

/// The smallest picture that is at least `size` pixels wide, else the first one.
fn image(images: &Value, size: u64) -> String {
    let images: Vec<&Value> = images.as_array().into_iter().flatten().collect();
    images.iter().filter(|i| i["width"].as_u64().is_some_and(|w| w >= size)).min_by_key(|i| i["width"].as_u64()).or(images.first()).map_or(String::new(), |i| words(&i["url"]))
}

/// Whether a kept list knows when its songs came out: older versions of this program did not ask for it.
/// The number at the beginning of a playlist's snapshot: it grows by one with every change.
pub fn revision(snapshot: &str) -> Option<u32> {
    let digit = |c: u8| Some(match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None } as u64);
    let first = snapshot.as_bytes().get(..6).filter(|f| f.starts_with(b"AA"))?; // other kinds of snapshots do not begin with a number
    first.iter().try_fold(0, |sum, c| Some(sum << 6 | digit(*c)?)).map(|bits| (bits >> 4) as u32)
}

/// What a question is about: its address without the ids.
fn kind(method: &str, path: &str) -> String {
    let parts: Vec<&str> = path.split('?').next().unwrap().split('/').map(|p| if p.len() == 22 { "*" } else { p }).collect();
    format!("{method} {}", parts.join("/"))
}

/// The liked songs, when only the newest ones of them had to be asked for: new ones come to the top, the ones below are known.
fn joined(top: Vec<Track>, total: usize, old: &[Track]) -> Option<Vec<Track>> {
    if top.len() == total { return Some(top); }
    let new = total.checked_sub(old.len()).filter(|n| *n < top.len())?;
    let same = top.len() - new;
    if !top[new..].iter().map(|t| &t.uri).eq(old.iter().take(same).map(|t| &t.uri)) { return None; }
    Some(top.into_iter().chain(old[same..].iter().cloned()).collect())
}

/// An episode as a song: its podcast stands for the artist and the album.
fn episode(e: &Value, show: &Named, images: &Value) -> Track {
    let images = if e["images"].as_array().is_some_and(|i| !i.is_empty()) { &e["images"] } else { images };
    let point = &e["resume_point"];
    Track { artists: vec![show.clone()], album: show.clone(), cover: image(images, 44), cover_large: image(images, 242), released: words(&e["release_date"]),
        heard: if point["fully_played"] == true { OVER } else { point["resume_position_ms"].as_u64().unwrap_or(0) as u32 }, ..track(e) }
}

fn dated(list: &List) -> bool { list.tracks.iter().any(|t| !t.released.is_empty()) || list.tracks.iter().all(|t| t.local || t.album.name.is_empty()) }

fn track(t: &Value) -> Track {
    let images = &t["album"]["images"];
    Track { uri: words(&t["uri"]), name: words(&t["name"]), artists: named(&t["artists"]), album: Named { name: words(&t["album"]["name"]), uri: words(&t["album"]["uri"]) }, cover: image(images, 44), cover_large: image(images, 242),
        ms: t["duration_ms"].as_u64().unwrap_or(0) as u32, explicit: t["explicit"] == true, local: t["is_local"] == true, playable: t["uri"].is_string() && t["is_playable"] != false, released: words(&t["album"]["release_date"]), ..Default::default() }
}

/// A row of a playlist. A track that Spotify has lost stays as a row, so that the numbers are the same as in Spotify.
fn row(r: &Value) -> Track {
    let item = if r["item"].is_object() { &r["item"] } else { &r["track"] };
    let mut track = track(item);
    if track.name.is_empty() && item.is_null() { track.name = tr!("Недоступный трек", "Unavailable track").into(); }
    (track.added_by, track.added_at) = (words(&r["added_by"]["id"]), words(&r["added_at"]));
    track.local |= r["is_local"] == true;
    track
}

fn card(c: &Value) -> Card {
    let kind = words(&c["type"]);
    let below = match kind.as_str() { "playlist" => words(&c["owner"]["display_name"]), "show" => words(&c["publisher"]), "album" => named(&c["artists"]).iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", "), _ => String::new() };
    Card { uri: words(&c["uri"]), name: words(&c["name"]), below, cover: image(&c["images"], 160), year: words(&c["release_date"]).chars().take(4).collect(), round: kind == "artist", mine: words(&c["owner"]["id"]) }
}

pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Arc;

    type Log = Arc<Mutex<Vec<String>>>;

    /// A server on this computer that answers with `answer(method and path, number of the request)`: status, extra header, body.
    pub(crate) fn server(answer: impl Fn(&str, usize) -> (u16, String, String) + Send + 'static) -> (WebApi, Log, Log) {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        let (log, kept): (Log, Log) = Default::default();
        let notes = log.clone();
        std::thread::spawn(move || for guest in door.incoming() {
            let mut guest = guest.unwrap();
            let mut reader = BufReader::new(guest.try_clone().unwrap());
            let (mut first, mut size) = (String::new(), 0);
            reader.read_line(&mut first).unwrap();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") { size = n.trim().parse().unwrap(); }
                if line.trim().is_empty() { break; }
            }
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            let what = first.rsplit_once(' ').unwrap().0.to_string();
            let n = { let mut l = notes.lock().unwrap(); l.push(format!("{what} {}", String::from_utf8_lossy(&body)).trim().to_string()); l.len() };
            let (code, header, body) = answer(&what, n);
            let _ = write!(guest, "HTTP/1.1 {code} X\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        let keep = kept.clone();
        (WebApi::at(&address, &address, "client", "old", move |t| keep.lock().unwrap().push(t.into())), log, kept)
    }
    const TOKEN: &str = r#"{"access_token":"a","expires_in":3600}"#;
    fn ok(body: impl Into<String>) -> (u16, String, String) { (200, String::new(), body.into()) }
    fn number(path: &str, name: &str) -> usize { path.split(name).nth(1).unwrap().split('&').next().unwrap().parse().unwrap() }

    fn playlist(path: &str) -> (u16, String, String) {
        if path.starts_with("POST") { return ok(TOKEN); }
        if !path.contains("/items") { return ok(r#"{"name":"L","snapshot_id":"s1","public":true,"owner":{"id":"me","display_name":"anna"},"followers":{"total":1},"images":[{"url":"big","width":640},{"url":"mid","width":300},{"url":"tiny","width":60}]}"#); }
        let (offset, limit) = (number(path, "offset="), number(path, "limit="));
        let rows: Vec<Value> = (offset..(offset + limit).min(457)).map(|i| match i {
            3 => json!({ "is_local": true, "added_by": { "id": "me" }, "item": { "uri": "spotify:local:::x:1", "name": "x", "is_local": true } }),
            4 => json!({ "added_by": { "id": "me" }, "item": null }),
            _ => json!({ "added_by": { "id": if i == 9 { "friend" } else { "me" } }, "item": { "uri": format!("t{i}"), "name": format!("n{i}"), "is_playable": i != 5, "duration_ms": 1000, "artists": [{ "name": "A", "uri": "a" }] } }),
        }).collect();
        ok(json!({ "total": 457, "items": rows }).to_string())
    }

    #[test]
    fn a_library_changes() {
        let (api, log, _) = server(|p, _| if p.contains("/api/token") { ok(TOKEN) } else if p.contains("/contains") { ok("[true]") } else if p.starts_with("POST") { (201, String::new(), r#"{"uri":"spotify:playlist:n","type":"playlist","name":"N","owner":{"id":"me"}}"#.into()) } else { ok("") });
        assert_eq!(api.create("N", "").map(|c| (c.uri, c.name, c.mine)), Ok(("spotify:playlist:n".into(), "N".into(), "me".into())));
        assert_eq!((api.is_saved("spotify:album:a"), api.save(&["spotify:artist:b".into()], true), api.save(&["spotify:playlist:n".into()], false)), (Ok(true), Ok(()), Ok(())));
        assert_eq!(log.lock().unwrap()[1..], [r#"POST /me/playlists {"name":"N","public":false}"#, "GET /me/library/contains?uris=spotify%3Aalbum%3Aa", "PUT /me/library?uris=spotify%3Aartist%3Ab", "DELETE /me/library?uris=spotify%3Aplaylist%3An"]);
    }

    #[test]
    fn snapshots_have_numbers() {
        assert_eq!(["AAAAAfN5/92A8O2gcQfEP3qQRrqnFBlr", "AAAABpT8y7CcT46/bkBEsLN3lLwR5C7g", "AAABAAAA", "MTIsYWJj", "", "AA"].map(revision), [Some(1), Some(6), Some(256), None, None, None]);
    }

    #[test]
    fn pages_are_joined() {
        let (api, log, _) = server(|p, _| playlist(p));
        let list = api.list("spotify:playlist:p", None, "me").unwrap();
        assert_eq!((list.tracks.len(), list.tracks[456].name.as_str(), list.mine, list.cover.as_str()), (457, "n456", true, "mid"));
        assert_eq!(list.people.iter().map(|p| (p.name.as_str(), p.uri.as_str())).collect::<Vec<_>>(), [("anna", "me"), ("", "friend")]);
        assert_eq!(log.lock().unwrap().iter().filter(|l| l.contains("/items")).count(), 5);
    }

    #[test]
    fn local_and_empty_rows_are_kept() {
        let (api, ..) = server(|p, _| playlist(p));
        let t = api.list("spotify:playlist:p", None, "me").unwrap().tracks;
        assert_eq!((t[3].local, t[4].name.as_str(), t[4].playable, t[5].playable, t[6].playable, t[6].name.as_str()), (true, "Недоступный трек", false, false, true, "n6"));
    }

    #[test]
    fn unchanged_snapshot_uses_cache() {
        let (api, log, _) = server(|p, _| playlist(p));
        let old = List { snapshot: "s1".into(), tracks: vec![Track { uri: "kept".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(api.list("spotify:playlist:p", Some(&old), "me").unwrap().tracks, old.tracks);
        assert!(!log.lock().unwrap().iter().any(|l| l.contains("/items")));
    }

    #[test]
    fn retries_after_429() {
        let (api, log, _) = server(|p, n| if p.starts_with("POST") { ok(TOKEN) } else if n < 4 { (429, "Retry-After: 0\r\n".into(), "{}".into()) } else { ok(r#"{"id":"me","display_name":"M"}"#) });
        assert_eq!(api.me().unwrap().name, "M");
        assert_eq!(log.lock().unwrap().len(), 4);
    }

    #[test]
    fn quota_is_not_retried() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else { (429, "Retry-After: 5\r\n".into(), r#"{"error":{"reason":"QUOTA_EXCEEDED"}}"#.into()) });
        assert_eq!(api.me(), Err(ApiError::Quota(Duration::from_secs(5))));
        assert_eq!(log.lock().unwrap().len(), 2); // the token and one request
        // nor asked again before its time; other questions still are
        assert!(matches!(api.me(), Err(ApiError::Quota(wait)) if wait <= Duration::from_secs(5)));
        assert_eq!(log.lock().unwrap().len(), 2);
        assert!(api.playlists().is_err());
        assert_eq!(log.lock().unwrap().len(), 3);
        assert_eq!(kind("GET", "/playlists/37i9dQZF1E35inxxG3M2aK/items?limit=5"), "GET /playlists/*/items");
    }

    #[test]
    fn a_like_does_not_load_all_liked_songs() {
        let songs = |uris: std::ops::Range<usize>| uris.map(|n| Track { uri: format!("t{n}"), ..Default::default() }).collect::<Vec<_>>();
        let names = |list: Option<Vec<Track>>| list.map(|l| l.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
        let all = names(Some(songs(0..300)));
        assert_eq!(names(joined(songs(0..50), 300, &songs(2..300))), all); // two new ones
        assert_eq!(names(joined(songs(0..50), 300, &songs(0..300))), all); // the change was made here
        assert_eq!(names(joined(songs(0..3), 3, &songs(5..9))), names(Some(songs(0..3))));
        for old in [0..0, 60..300, 1..300, 0..301] { if old != (1..300) { assert_eq!(joined(songs(0..50), 300, &songs(old)), None); } }
        let mut other = songs(0..300);
        other.remove(20);
        assert_eq!(joined(songs(0..50), 300, &other), None); // one is missing in the middle
    }

    #[test]
    fn expired_token_refreshes_once() {
        let (api, log, kept) = server(|p, n| if p.starts_with("POST") { ok(format!(r#"{{"access_token":"a{n}","expires_in":3600,"refresh_token":"new"}}"#)) } else { (401, String::new(), "{}".into()) });
        assert_eq!(api.me(), Err(ApiError::SignIn));
        let log = log.lock().unwrap();
        assert_eq!(log.iter().map(|l| l.split(' ').next().unwrap()).collect::<Vec<_>>(), ["POST", "GET", "POST", "GET"]);
        assert!(log[0].contains("refresh_token=old") && log[2].contains("refresh_token=new"));
        assert_eq!(*kept.lock().unwrap(), ["new"]);
    }

    #[test]
    fn no_net_is_offline() { assert_eq!(WebApi::at("http://127.0.0.1:9", "http://127.0.0.1:9", "c", "r", |_| ()).me(), Err(ApiError::Offline)); }

    #[test]
    fn steers_the_device_that_plays() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST /api/token") { ok(TOKEN) } else { (204, String::new(), String::new()) });
        for command in [Command::Play(None), Command::Pause, Command::Next, Command::Previous, Command::Seek(7), Command::Volume(40), Command::Shuffle(true), Command::Repeat(Repeat::Context), Command::Queue("spotify:track:t".into())] { api.steer(&command).unwrap(); }
        api.play("spotify:playlist:p", None, 0, "").unwrap();
        assert_eq!(log.lock().unwrap()[1..].iter().map(|l| l.trim_end()).collect::<Vec<_>>(), ["PUT /me/player/play", "PUT /me/player/pause", "POST /me/player/next", "POST /me/player/previous", "PUT /me/player/seek?position_ms=7", "PUT /me/player/volume?volume_percent=40",
            "PUT /me/player/shuffle?state=true", "PUT /me/player/repeat?state=context", "POST /me/player/queue?uri=spotify%3Atrack%3At", r#"PUT /me/player/play {"context_uri":"spotify:playlist:p"}"#]);
    }

    #[test]
    fn the_home_page_names_what_was_played_last() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else if p.contains("oembed") { ok(r#"{"title":"Discover Weekly","thumbnail_url":"c"}"#) } else if p.contains("/top/") { (403, String::new(), r#"{"error":{"message":"Insufficient client scope"}}"#.into()) }
            else if p.contains("/albums") { ok(r#"{"items":[{"album":{"uri":"spotify:album:z","name":"Z","type":"album"}}]}"#) }
            else {
                let row = |song: &str, context: Value| json!({ "track": { "uri": song, "name": song, "album": { "uri": "spotify:album:a", "name": "A" } }, "context": context });
                let from = |uri: &str| json!({ "uri": uri });
                ok(json!({ "items": [row("1", from("spotify:playlist:mix")), row("2", from("spotify:playlist:mix")), row("1", from("spotify:album:a")), row("3", from("spotify:user:me:collection")), row("4", Value::Null), row("5", from("spotify:playlist:own"))] }).to_string())
            });
        let own = Card { uri: "spotify:playlist:own".into(), name: "Own".into(), ..Default::default() };
        let (tracks, heard) = api.recent(&[own]).unwrap();
        assert_eq!(tracks.iter().map(|t| t.uri.as_str()).collect::<String>(), "12345");
        assert_eq!(heard.iter().map(|c| (c.uri.as_str(), c.name.as_str())).collect::<Vec<_>>(), [("spotify:playlist:mix", "Discover Weekly"), ("spotify:album:a", "A"), (LIKED, ""), ("spotify:playlist:own", "Own")]);
        assert_eq!(log.lock().unwrap().iter().filter(|l| l.contains("oembed")).count(), 1);
        let shelves = api.shelves().unwrap();
        assert!(shelves.closed && shelves.artists.is_empty() && shelves.albums[0].name == "Z");
    }

    #[test]
    fn pages_open_also_when_the_limit_is_used_up() {
        let (api, _, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) }
            else if p.contains("oembed") { ok(r#"{"title":"Queen","thumbnail_url":"c"}"#) }
            else if p.contains("/embed/album/9") { ok(format!(r#"<script id="__NEXT_DATA__" type="application/json">{}</script>"#, json!({ "props": { "pageProps": { "state": { "data": { "entity": { "name": "Opera", "subtitle": "Queen", "visualIdentity": { "image": [{ "url": "c" }] }, "trackList": [{ "uri": "spotify:track:1", "title": "One", "duration": 1000, "entityType": "track" }] } } } } } }))) }
            else if p.contains("type=album") { ok(r#"{"albums":{"items":[{"uri":"a","name":"Opera","artists":[{"uri":"spotify:artist:7"}]},{"uri":"b","name":"Other","artists":[{"uri":"spotify:artist:8"}]}]}}"#) }
            else { (429, "Retry-After: 73560\r\n".into(), "{}".into()) });
        let (about, albums) = api.artist("spotify:artist:7").unwrap();
        assert_eq!((about.name.as_str(), albums.iter().map(|a| a.name.as_str()).collect::<Vec<_>>()), ("Queen", vec!["Opera"]));
        let album = api.list("spotify:album:9", None, "me").unwrap();
        assert_eq!((album.kind.as_str(), album.cover.as_str(), album.tracks[0].name.as_str(), album.tracks[0].cover.as_str(), album.snapshot.as_str()), ("Альбом", "c", "One", "c", ""));
        assert_eq!(api.list("spotify:album:none", Some(&album), "me"), Ok(album));
        assert!(matches!(api.list(LIKED, None, "me"), Err(ApiError::Quota(_))));
    }

    #[test]
    fn covers_come_from_the_public_pages() {
        let (api, _, _) = server(|p, _| if p.contains("track%2F1") { ok(r#"{"title":"One","thumbnail_url":"c"}"#) } else { (404, String::new(), "{}".into()) });
        assert_eq!(api.covers(&["spotify:track:1".into(), "spotify:track:2".into()]), [("spotify:track:1".to_string(), "c".to_string())]);
    }

    #[test]
    fn a_mix_of_spotify_shows_its_songs() {
        for refused in ["/playlists/", "/items"] {
        let (api, _, _) = server(move |p, _| if p.starts_with("POST") { ok(TOKEN) } else if p.contains("/embed/") {
            let songs = json!([{ "uri": "spotify:track:1", "title": "One", "subtitle": "A,\u{a0}B", "duration": 1000, "entityType": "track" }, { "uri": "spotify:track:2", "title": "Two", "subtitle": "C", "duration": 2000, "entityType": "track" }]);
            ok(format!(r#"<html><script id="__NEXT_DATA__" type="application/json">{}</script></html>"#, json!({ "props": { "pageProps": { "state": { "data": { "entity": { "name": "Daily Mix 1", "subtitle": "Spotify", "coverArt": { "sources": [{ "url": "c" }] }, "trackList": songs } } } } } })))
        } else if p.contains("/tracks?ids=1,2") { ok(r#"{"tracks":[{"uri":"spotify:track:other","name":"One","album":{"name":"First","images":[{"url":"big","width":640}]}},null]}"#) } else if p.contains(refused) { (404, String::new(), "{}".into()) } else { ok(r#"{"name":"Daily Mix 1","snapshot_id":"s"}"#) });
        let list = api.list("spotify:playlist:37i9dQZF1E35inxxG3M2aK", None, "me").unwrap();
        assert_eq!((list.name.as_str(), list.people[0].name.as_str(), list.total, list.mine), ("Daily Mix 1", "Spotify", 2, false));
        assert_eq!(list.tracks.iter().map(|t| (t.uri.as_str(), t.name.as_str(), t.cover.as_str(), t.album.name.as_str())).collect::<Vec<_>>(), [("spotify:track:1", "One", "big", "First"), ("spotify:track:2", "Two", "c", "")]);
        }
        let (api, _, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else { (404, String::new(), "{}".into()) });
        assert!(matches!(api.list("spotify:playlist:x", None, "me"), Err(ApiError::Http(404, _))));
    }

    #[test]
    fn new_albums_come_from_the_open_catalogue() {
        let new = crate::own::date(sky::now_ms() as u64 / 1000 - 5 * 86_400)[..10].to_string();
        let (api, _, _) = server(move |p, _| if p.starts_with("POST") { ok(TOKEN) }
            else if p.contains("/me/following") { ok(r#"{"artists":{"items":[{"name":"A","type":"artist"},{"name":"B","type":"artist"}],"cursors":{}}}"#) }
            else if p.contains("/search/artist") { let n = p.chars().last().unwrap(); ok(json!({ "data": [{ "id": n as u32, "name": n.to_string(), "nb_fan": 5 }] }).to_string()) }
            else if p.contains("/artist/65/albums") { ok(json!({ "data": [{ "title": "New", "release_date": new, "cover_medium": "c" }, { "title": "Old", "release_date": "2001-01-01" }] }).to_string()) }
            else if p.contains("/artist/") { ok(r#"{"data":[]}"#) }
            else if p.contains("/search?") { ok(r#"{"albums":{"items":[{"uri":"other","name":"New","artists":[{"name":"X"}]},{"uri":"spotify:album:n","name":"New","artists":[{"name":"A"}]}]}}"#) } else { (404, String::new(), "{}".into()) });
        let cards = api.released(&[Card { name: "A".into(), ..Default::default() }]).unwrap();
        assert_eq!(cards.iter().map(|c| (c.name.as_str(), c.below.as_str(), c.cover.as_str())).collect::<Vec<_>>(), [("New", "A", "c")]);
        assert_eq!(api.find_release(&cards[0].uri).unwrap(), Some("spotify:album:n".to_string()));
        assert_eq!(api.find_release("rustify:release:Nobody\nNew").unwrap(), None);
    }

    #[test]
    fn a_podcast_goes_on_where_it_was_left() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) }
            else if p.contains("offset=2") { ok(r#"{"total":3,"items":[{"uri":"spotify:episode:c","name":"C"}]}"#) }
            else if p.contains("/episodes") { ok(r#"{"total":3,"items":[{"uri":"spotify:episode:a","name":"A","duration_ms":9000,"release_date":"2026-01-02","images":[{"url":"e"}],"resume_point":{"resume_position_ms":7}},{"uri":"spotify:episode:b","name":"B","resume_point":{"fully_played":true}}]}"#) }
            else if p.contains("/shows/s") { ok(r#"{"name":"Show","publisher":"P","images":[{"url":"i"}]}"#) }
            else if p.contains("context_uri") { (403, String::new(), "{}".into()) } else { ok("{}") });
        let list = api.list("spotify:show:s", None, "me").unwrap();
        assert_eq!(list.tracks.iter().map(|t| (t.name.as_str(), t.heard, t.cover.as_str(), t.artist_names())).collect::<Vec<_>>(), [("A", 7, "e", "Show".to_string()), ("B", OVER, "i", "Show".to_string())]);
        let more = api.older(&list).unwrap();
        assert_eq!((more.tracks.len(), more.total), (3, 3));
        assert_eq!(api.list("spotify:show:s", Some(&more), "me").unwrap().tracks.len(), 3, "the older ones stay");
        api.play("spotify:show:s", Some("spotify:episode:a"), 7, "d").ok();
        assert!(log.lock().unwrap().iter().any(|l| l.starts_with("PUT /me/player/play")));
    }

    #[test]
    fn an_own_mix_is_made_of_similar_artists() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) }
            else if p.contains("/search/artist") { ok(r#"{"data":[{"id":7,"name":"A","nb_fan":5},{"id":8,"name":"a","nb_fan":1}]}"#) }
            else if p.contains("/artist/7/related") { ok(r#"{"data":[{"name":"B"},{"name":"C"}]}"#) }
            else if p.contains("/me/top/artists") { ok(r#"{"items":[{"uri":"spotify:artist:1","name":"A","type":"artist"}]}"#) }
            else if p.contains("/artists/") { ok(r#"{"name":"A","images":[{"url":"face","width":300}]}"#) }
            else if p.contains("type=artist") { ok(r#"{"artists":{"items":[{"uri":"spotify:artist:b","name":"B","type":"artist"}]}}"#) }
            else {
                let name = p.split("artist%3A%22").nth(1).unwrap()[..1].to_string();
                ok(json!({ "tracks": { "items": (0..10).map(|n| json!({ "uri": format!("{name}{n}"), "name": "x", "artists": [{ "name": if n == 9 { "Someone" } else { &name } }] })).collect::<Vec<_>>() } }).to_string())
            });
        let mix = api.list("rustify:mix:1", None, "me").unwrap();
        let count = |list: &List, name: &str| list.tracks.iter().filter(|t| t.artists[0].name == name).count();
        assert_eq!((mix.cover.as_str(), ["A", "B", "C", "Someone"].map(|n| count(&mix, n))), ("face", [8, 4, 4, 0]));
        let asked = log.lock().unwrap().len();
        assert_eq!(api.list("rustify:mix:1", Some(&mix), "me").unwrap(), mix);
        assert_eq!(log.lock().unwrap().len(), asked, "the same one for the whole day");
        assert_eq!(["A", "B", "C"].map(|n| count(&api.list(NEW, None, "me").unwrap(), n)), [0, 4, 4]);
        let top = [Card { name: "A".into(), ..Default::default() }];
        assert_eq!(api.fresh(&top).unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["B"]);
    }

    #[test]
    fn the_page_of_the_user() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) }
            else if p.contains("/me/top/artists") { ok(r#"{"items":[{"uri":"spotify:artist:1","name":"A","type":"artist"}]}"#) }
            else if p.contains("/me/top/tracks") { ok(r#"{"items":[{"uri":"spotify:track:1","name":"T"}]}"#) }
            else if p.contains("after=x") { ok(r#"{"artists":{"items":[{"uri":"spotify:artist:3","name":"C","type":"artist"}],"cursors":{"after":null}}}"#) }
            else { ok(r#"{"artists":{"items":[{"uri":"spotify:artist:2","name":"B","type":"artist"}],"cursors":{"after":"x"}}}"#) });
        let tops = api.tops(2).unwrap();
        assert_eq!((tops.artists[0].name.as_str(), tops.artists[0].round, tops.tracks[0].name.as_str()), ("A", true, "T"));
        assert!(log.lock().unwrap().iter().filter(|l| l.contains("long_term")).count() == 2);
        assert_eq!(api.followed().unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["B", "C"]);
    }

    #[test]
    fn asks_what_plays() {
        let (api, _, _) = server(|p, _| ok(if p.starts_with("POST") { TOKEN.to_string() } else { r#"{"device":{"id":"ph"},"is_playing":true,"progress_ms":7000,"shuffle_state":true,"repeat_state":"context","context":{"uri":"spotify:playlist:p"},"item":{"uri":"spotify:track:t","name":"T","duration_ms":9000}}"#.to_string() }));
        let p = api.player("pc").unwrap();
        assert_eq!((p.track.unwrap().uri.as_str(), p.playing, p.position.ms, p.position.moving, p.shuffle, p.repeat, p.context.as_str(), p.active), ("spotify:track:t", true, 7000, true, true, Repeat::Context, "spotify:playlist:p", false));
        assert!(api.player("ph").unwrap().active);
        let (api, _, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else { (204, String::new(), String::new()) });
        assert!(api.player("pc").unwrap().track.is_none());
    }

    #[test]
    fn one_question_tells_all_liked_songs() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else { ok(r#"{"total":3,"items":[{"track":{"uri":"spotify:track:new","name":"N"}},{"track":{"uri":"spotify:track:a","name":"A"}}]}"#) });
        let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let old = List { tracks: vec![song("spotify:track:a"), song("spotify:track:b")], ..Default::default() };
        let all = api.liked(&old).unwrap().unwrap();
        assert!(all.len() == 3 && all.contains("spotify:track:new") && all.contains("spotify:track:b"));
        assert!(api.liked(&List::default()).unwrap().is_none(), "too much is missing");
        assert_eq!(log.lock().unwrap().iter().filter(|p| p.contains("/me/tracks")).count(), 2);
    }

    #[test]
    fn a_song_without_a_name_gets_one() {
        let (api, _, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else if p.contains("/tracks/1") { ok(r#"{"uri":"spotify:track:other","name":"One","artists":[{"name":"A","uri":"a"}]}"#) } else { (404, String::new(), "{}".into()) });
        let song = api.song("spotify:track:1").unwrap();
        assert_eq!((song.uri.as_str(), song.name.as_str(), song.artist_names().as_str()), ("spotify:track:1", "One", "A"), "it stays the one that was asked for");
        assert!(api.song("spotify:track:2").is_err());
    }

    #[test]
    fn a_device_without_a_volume() {
        let (api, _, _) = server(|p, _| ok(if p.starts_with("POST") { TOKEN.to_string() } else { r#"{"devices":[{"id":"a","name":"iPhone","type":"Smartphone","is_active":true,"supports_volume":false,"volume_percent":100},{"id":"b","name":"PC","type":"Computer","is_active":false,"supports_volume":true,"volume_percent":30}]}"#.to_string() }));
        assert_eq!(api.devices().unwrap().iter().map(|d| (d.name.as_str(), d.active, d.volume)).collect::<Vec<_>>(), [("iPhone", true, None), ("PC", false, Some(30))]);
    }

    #[test]
    fn starts_by_the_link_of_the_track() {
        let (api, log, _) = server(|p, _| if p.starts_with("POST") { ok(TOKEN) } else { (204, String::new(), String::new()) });
        api.play("spotify:playlist:p", Some("spotify:track:t"), 7, "d").unwrap();
        assert_eq!(log.lock().unwrap()[1], r#"PUT /me/player/play?device_id=d {"context_uri":"spotify:playlist:p","offset":{"uri":"spotify:track:t"},"position_ms":7}"#);
    }
}

/// With the real account, only while the client is closed: cargo test -- --ignored --nocapture playlist_for_tests
#[cfg(test)]
pub mod real {
    use super::*;
    const FILE: &str = "data/test-playlist.txt";
    pub fn api() -> WebApi { WebApi::new(&crate::store::Store { folder: "data".into() }.settings().client, &crate::system::read_secret("Rustify").unwrap(), |s| crate::system::keep_secret("Rustify", s)) }

    #[test]
    #[ignore]
    fn playlist_for_tests_made() {
        std::fs::write(FILE, made(&api())).unwrap();
    }
    pub fn made(api: &WebApi) -> String {
        let made = api.call("POST", "/me/playlists", Some(json!({ "name": "Rustify проверка", "public": false, "description": "Временный, удалится сам" }))).unwrap();
        made["uri"].as_str().unwrap().into()
    }
    pub fn gone(api: &WebApi, uri: &str) { api.call("DELETE", &format!("/me/library?uris={}", encode(uri)), None).unwrap(); }

    /// Who presses the button once more, or with another Client ID, does not wait for the first try to end.
    #[test]
    fn a_new_sign_in_takes_the_place_of_the_old_one() {
        let begin = Instant::now();
        let first = std::thread::spawn(|| WebApi::at("http://127.0.0.1:9", "http://127.0.0.1:9", "", "", |_| ()).sign_in("first", |_| ()));
        std::thread::sleep(Duration::from_millis(400));
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || WebApi::at("http://127.0.0.1:9", "http://127.0.0.1:9", "", "", |_| ()).sign_in("second", move |page| tell.send(page.to_string()).unwrap()));
        assert_eq!(first.join().unwrap(), Ok(false));
        assert!(told.recv_timeout(Duration::from_secs(5)).unwrap().contains("client_id=second"));
        assert!(begin.elapsed() < Duration::from_secs(5));
    }

    /// Without the account: what the home page shows on this computer after the normal Spotify was used here.
    #[test]
    #[ignore]
    fn mixes_come_from_the_normal_spotify() {
        let me: Card = serde_json::from_slice(&std::fs::read("data/lists/me").unwrap()).unwrap();
        let api = WebApi::at("https://api.spotify.com/v1", "https://accounts.spotify.com", "", "", |_| ());
        let begin = Instant::now();
        let (cards, _) = api.remembered(&me.uri, 0, &[], false);
        let mut shelves = Shelves::default();
        for card in &cards { shelves.keep_mix(card); }
        println!("{} with a name in {} ms, shown: {:?}, without a cover: {}", cards.len(), begin.elapsed().as_millis(), shelves.mixes.iter().map(|m| &m.name).collect::<Vec<_>>(), shelves.mixes.iter().filter(|m| m.cover.is_empty()).count());
    }

    /// Without the account: only the public page.
    #[test]
    #[ignore]
    fn a_public_mix_is_read() {
        let api = WebApi::at("https://api.spotify.com/v1", "https://accounts.spotify.com", "", "", |_| ());
        for id in ["37i9dQZF1DXcBWIGoYBM5M", "37i9dQZF1E35inxxG3M2aK", "37i9dQZEVXcJZyENOWUFo7"] {
            let begin = Instant::now();
            let _ = api.agent.get(format!("https://api.spotify.com/v1/playlists/{id}")).call().unwrap().body_mut().read_to_string();
            let list = api.made(&format!("spotify:playlist:{id}"), None).expect(id);
            println!("{id}: {} songs, {} ms", list.tracks.len(), begin.elapsed().as_millis());
        }
    }

    /// Reads only: a mix of Spotify, an own one, the new artists.
    #[test]
    #[ignore]
    fn mixes_are_filled() {
        crate::system::open_log(std::path::Path::new("target/mixes.log"));
        let api = api();
        let show = |what: &str, list: &List, since: Instant| println!("{what}: {} songs, {} with a cover, {} artists, {} ms", list.tracks.len(), list.tracks.iter().filter(|t| !t.cover.is_empty() && !t.album.name.is_empty()).count(), list.tracks.iter().map(|t| t.artist_names()).collect::<std::collections::HashSet<_>>().len(), since.elapsed().as_millis());
        let begin = Instant::now();
        for uri in ["spotify:playlist:37i9dQZF1DXcBWIGoYBM5M", "spotify:playlist:37i9dQZF1E35inxxG3M2aK"] { match api.list(uri, None, "") { Ok(list) => show("Spotify's", &list, begin), Err(error) => println!("songs of Spotify's: {error:?}") } }
        let top = api.shelves().unwrap().artists;
        let begin = Instant::now();
        println!("fresh: {} of {} artists, {} ms", api.fresh(&top).unwrap().len(), top.len(), begin.elapsed().as_millis());
        for uri in [NEW.to_string(), format!("{MIX}{}", top[0].uri.rsplit(':').next().unwrap())] { let begin = Instant::now(); show("own", &api.list(&uri, None, "").unwrap(), begin); }
    }

    #[test]
    #[ignore]
    fn playlist_for_tests_gone() {
        let uri = std::fs::read_to_string(FILE).unwrap();
        gone(&api(), &uri);
        std::fs::remove_file(FILE).unwrap();
    }
}
