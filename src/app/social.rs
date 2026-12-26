//! The page of the user, and the friends on it: when the server is asked, and what its answers change.
use super::*;
use crate::carry;
use crate::cuts::Cut;
use crate::friends::{self, Ask, Shared, Told};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SOON: u32 = 1000; // songs that are only skipped are not told
const RARELY: u32 = 60_000; // after a failure

impl App {
    fn friends_name() -> String { format!("{} friends", system::name()) }

    pub(super) fn begin_friends(&mut self) {
        let circle = &mut self.state.circle;
        circle.there = friends::server().is_some();
        circle.on = circle.there && self.settings.friends.is_some();
        circle.shown = self.settings.friends != Some(false);
        if circle.on { self.friends_key = system::read_secret(&App::friends_name()).unwrap_or_default(); }
        circle.on &= !self.friends_key.is_empty();
        self.watch_friends();
    }

    /// What the friends play comes by itself as long as they are on.
    fn watch_friends(&mut self) {
        let Some(server) = friends::server().filter(|_| self.state.circle.on && self.watching.is_none()) else { return };
        let (stop, key, post) = (Arc::new(AtomicBool::new(false)), self.friends_key.clone(), self.post.clone());
        self.watching = Some(stop.clone());
        let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || friends::watch(&server, &key, &stop, |news| post.send(Event::Circle(news))));
    }

    /// It came by itself.
    pub(super) fn circle_came(&mut self, news: Option<Value>) {
        if !self.state.circle.on { return; } // they were turned off meanwhile
        self.state.circle.lost = news.is_none();
        if let Some(news) = news { if news["do"].is_object() { self.steered_from(&news["do"]); } else { self.see_friends(&news); } }
    }
    fn see_friends(&mut self, news: &Value) {
        let circle = &mut self.state.circle;
        circle.owner = news["owner"] == true;
        circle.code = news["code"].as_str().unwrap_or("").into();
        let devices = std::mem::replace(&mut circle.devices, news["devices"].as_u64().unwrap_or(0) as u32);
        let joined = circle.devices > devices && !circle.link.is_empty();
        if joined { circle.link.clear(); }
        let all = friends::friends(news, &friends::id(&self.friends_key), sky::now_ms() as u64);
        let came = all.iter().find(|f| f.with_me && f.playing && !circle.all.iter().any(|o| o.id == f.id && o.with_me)).map(|f| f.name.clone());
        circle.all = all;
        if let Some(name) = came { self.say(&trf!("{} слушает вместе с тобой", "{} is listening together with you", name)); }
        self.keep_pair();
        let old = self.elsewhere.take().is_some();
        self.elsewhere = friends::elsewhere(news, sky::now_ms() as u64).map(|now| self.dressed_like_here(now));
        if old != self.elsewhere.is_some() { system::log(if old { "no own file plays on another device any more" } else { "an own file plays on another device" }); }
        self.friend_ended();
        if joined { self.say(tr!("Телефон подключён, друзья, вырезанные куски, очередь и свои файлы теперь общие", "The phone is connected, friends, cuts, the queue and your own files are shared now")); }
        if self.state.circle.devices == 0 { self.forget_shared(); } // another device would begin anew
        self.sync_cuts(news["cut"].as_u64().unwrap_or(0));
        self.share_looks();
        self.todo |= news["todo"] == true;
        self.share_files();
        self.share_heard();
        self.tell_windows();
    }

    // ---------- what plays here, on the user's other devices ----------

    /// Tells them what plays here and what comes, in the order of this client: Spotify itself does not know it.
    pub(super) fn tell_row(&mut self) {
        if self.state.circle.devices == 0 || !self.state.circle.on { self.row_told = None; return; }
        if self.rowing || self.row_wait.is_some_and(|w| w.elapsed() < Duration::from_secs(10)) { return; }
        let here = self.state.away.is_none() && (self.active || self.file.is_some() || cfg!(feature = "demo"));
        let row = friends::Row::of(&self.state.now, &self.state.upcoming, &self.state.before).filter(|_| here);
        // what only lies there since the start of the program is no news
        if match &row { Some(row) => !row.differs(self.row_told.as_ref()) || self.row_told.is_none() && !self.state.now.playing, None => self.row_told.is_none() } { return; }
        let Some(server) = friends::server() else { return };
        let mut words = if row.is_some() { friends::row(&self.state.now, &self.state.upcoming, &self.state.before, sky::now_ms() as u64, |uri| self.called(uri)) } else { Value::Null };
        // a phone cannot find the mixes of Spotify by itself
        if row.is_some() { words["mixes"] = self.state.shelves.mixes.iter().map(|m| json!({ "uri": m.uri, "name": m.name, "cover": m.cover })).collect(); }
        let body = json!({ "key": self.friends_key, "name": self.state.me.name, "cover": self.state.me.cover, "row": words });
        self.rowing = true;
        let (agent, post) = (self.agent.clone(), self.post.clone());
        self.social.run(move || post.send(Event::RowTold(row, friends::ask(&agent, &server, &body).is_some())));
    }
    pub(super) fn row_told(&mut self, row: Option<friends::Row>, good: bool) {
        self.rowing = false;
        self.row_wait = (!good).then(Instant::now);
        if good { self.row_told = row; self.tell_row(); } // something may have changed meanwhile
    }

    fn called(&self, uri: &str) -> String { friends::known_as(uri, self.state.files.get(uri).and_then(|f| self.ids.get(f)).map(String::as_str)) }

    /// Another device of the user wants something of what plays here.
    fn steered_from(&mut self, wish: &Value) {
        if self.state.away.is_some() { return; }
        self.dirty = true;
        if let Some(to) = wish["to"].as_str() {
            // a file that was chosen there comes with the list in which it stands
            if let Some((file, list)) = to.split_once(' ') { return self.start_file(file, list); }
            let is = |t: &Track| self.called(&t.uri) == to;
            if self.state.now.track.as_ref().is_some_and(is) { return; }
            if let Some(n) = self.state.upcoming.iter().position(|n| is(&n.0)) { return self.play_next(n); }
            let before = self.state.prev.iter().chain(self.trail.iter().rev()).find(|t| is(t)).cloned().or_else(|| self.in_order(true, 30).into_iter().find(is));
            match before { Some(track) => { self.toward = -1.0; self.start(self.state.now.context.clone(), Some(track.uri), 0); } None => self.row_told = None } // it sees an old order
        }
        if let Some(by) = wish["skip"].as_i64() { if by < 0 { self.act(Action::Before); } else { self.skip(false); } }
        if let Some(play) = wish["play"].as_bool() && play != self.state.now.playing { self.play_pause(); }
        if let Some(ms) = wish["ms"].as_u64() { self.seek(ms as u32); }
    }

    pub(super) fn start_file(&mut self, file: &str, list: &str) {
        // a list that was not opened yet: its files are looked for first
        let new = !self.state.lists.contains_key(list);
        self.know(list);
        if new && self.state.lists.get(list).is_some_and(|l| l.tracks.iter().any(|t| t.local && !self.state.files.contains_key(&t.uri))) { self.wanted_file = Some((file.into(), list.into())); return; }
        let lists = [list, OWN].into_iter().filter_map(|uri| self.state.lists.get(uri));
        let found = lists.flat_map(|l| l.tracks.iter().map(move |t| (l, t))).find(|(_, t)| t.local && self.called(&t.uri) == file).map(|(l, t)| (context_of(&l.uri, &self.state.me.uri), t.uri.clone()));
        match found { Some((context, uri)) => { self.new_round(); self.start(context, Some(uri), 0) } None => { system::log("a file that is wanted there is not here"); self.row_told = None } }
    }

    // ---------- the pictures of the songs: whoever hears one first draws it for all ----------

    /// Asks for the picture of a Spotify song that was not heard here yet.
    pub(super) fn find_curve(&self, uri: &str) {
        if !uri.starts_with("spotify:track:") { return; }
        if let Some(curve) = self.store.read("curves", uri) { return self.post.send(Event::Curve(uri.into(), Some(curve))); }
        let Some(server) = friends::server().filter(|_| self.state.circle.there && self.state.circle.on) else { return };
        let body = json!({ "key": self.friends_key, "name": self.state.me.name, "cover": self.state.me.cover, "curves": { "get": uri } });
        let (agent, post, store, uri) = (self.agent.clone(), self.post.clone(), self.store.clone(), uri.to_string());
        self.social.run(move || {
            let curve: Option<Curve> = friends::ask(&agent, &server, &body).and_then(|a| serde_json::from_value(a["curve"].clone()).ok());
            if let Some(curve) = &curve { store.keep("curves", &uri, curve); }
            post.send(Event::Curve(uri, curve));
        });
    }
    pub(super) fn curve_came(&mut self, uri: String, curve: Option<Curve>) {
        let Some((track, curve)) = self.state.now.track.as_ref().filter(|t| t.uri == uri).zip(curve) else { return };
        if curve.ms.abs_diff(track.ms) > 1000 { return; }
        self.state.rough = listen::numbers(&curve.loud);
        if !self.parts_known && !curve.marks.is_empty() { self.state.parts.marks = curve.marks; }
        self.dirty = true;
    }
    /// Gives away the picture of a song that was heard here to its end.
    pub(super) fn share_curve(&self, uri: &str) {
        if !uri.starts_with("spotify:track:") || !self.parts_known || !self.wave_known { return; }
        if let Some(curve) = friends::curve(&self.state.wave.lock().unwrap(), &self.state.parts) { self.give_curves(vec![(uri.to_string(), curve)]); }
    }
    /// Once: those that were heard before there was somebody to give them to.
    pub(super) fn share_heard(&self) {
        if self.demo.is_some() || self.store.bytes("lists", "curves told").is_some() { return; }
        let all: Vec<(String, Curve)> = self.store.songs("waves").into_iter().filter_map(|uri| Some((uri.clone(), friends::curve(&self.store.bytes("waves", &uri)?, &self.store.read("parts", &uri)?)?))).collect();
        self.store.keep("lists", "curves told", &all.len());
        for part in all.chunks(20) { self.give_curves(part.to_vec()); }
    }
    fn give_curves(&self, curves: Vec<(String, Curve)>) {
        let Some(server) = friends::server().filter(|_| self.state.circle.there && self.state.circle.on) else { return };
        let set: serde_json::Map<String, Value> = curves.into_iter().map(|(uri, c)| (uri, json!(c))).collect();
        let body = json!({ "key": self.friends_key, "name": self.state.me.name, "cover": self.state.me.cover, "curves": { "set": set } });
        let agent = self.agent.clone();
        self.social.run(move || { friends::ask(&agent, &server, &body); });
    }

    // ---------- own files on all devices of the user ----------

    /// A file that plays on the phone may have been given its cover here.
    fn dressed_like_here(&self, mut now: Now) -> Now {
        if let Some(track) = &mut now.track && let Some(look) = self.own.looks.values().find(|l| l.name == track.name && l.artist == track.artist_names()) { track.cover_large = look.cover.clone(); }
        now
    }
    /// Tells the other devices which files are called otherwise here or have another cover.
    pub(super) fn share_looks(&mut self) {
        const AT_ONCE: usize = 8;
        let Some(server) = friends::server().filter(|_| self.state.circle.devices > 0 && !self.showing) else { return };
        let told = self.store.read::<friends::Looks>("lists", "shared looks").unwrap_or_default();
        let mark = |l: &own::Look| format!("{}\n{}\n{}\n{}", l.name, l.artist, l.cover, l.file.display());
        let new: Vec<(String, own::Look, u32)> = self.own.looks.iter().filter(|(uri, l)| told.get(*uri).is_none_or(|(old, _)| *old != mark(l))).take(AT_ONCE)
            .map(|(uri, l)| (uri.clone(), l.clone(), self.known(uri).map_or(0, |t| t.ms))).collect();
        let gone: Vec<(String, String)> = told.iter().filter(|(uri, _)| !self.own.looks.contains_key(*uri)).take(AT_ONCE).map(|(uri, (_, id))| (uri.clone(), id.clone())).collect();
        if new.is_empty() && gone.is_empty() { return; }
        self.showing = true;
        let (agent, post, store, key) = (self.agent.clone(), self.post.clone(), self.store.clone(), self.friends_key.clone());
        let (name, cover) = (self.state.me.name.clone(), self.state.me.cover.clone());
        self.social.run(move || {
            let tell = |id: &str, look: Value| friends::ask(&agent, &server, &json!({ "key": key, "name": name, "cover": cover, "files": { "since": u32::MAX as u64 * 1_000_000, "set": { id: look } } })).is_some();
            let mut done = vec![];
            for (uri, look, ms) in new {
                let (id, words) = friends::look(&uri, &look, ms, store.bytes("pictures", &look.cover));
                if tell(&id, words) { let mark = mark(&look); done.push((uri, Some((mark, id)))); }
            }
            for (uri, id) in gone { if tell(&id, Value::Null) { done.push((uri, None)); } }
            post.send(Event::Looks(done));
        });
    }
    pub(super) fn looks_told(&mut self, done: Vec<(String, Option<(String, String)>)>) {
        self.showing = false;
        if done.is_empty() || self.state.circle.devices == 0 { return; } // the next news tries it again
        let mut told = self.store.read::<friends::Looks>("lists", "shared looks").unwrap_or_default();
        for (uri, look) in done { match look { Some(look) => told.insert(uri, look), None => told.remove(&uri) }; }
        self.store.keep("lists", "shared looks", &told);
        self.share_looks();
    }

    // ---------- the own files on all devices of the user ----------

    fn forget_shared(&mut self) {
        for name in ["shared cuts", "shared looks", "shared files"] { self.store.forget("lists", name); }
        self.carried = None;
    }
    /// Gives the files that were added here to the other devices, and takes theirs. Does nothing while all is the same everywhere.
    pub(super) fn share_files(&mut self) {
        let Some(server) = friends::server().filter(|_| self.state.circle.devices > 0 && !self.carrying) else { return };
        let Some(folder) = own::folder() else { return };
        let mut files: BTreeMap<PathBuf, bool> = self.state.files.values().map(|f| (f.clone(), false)).collect();
        files.extend(self.own.songs.iter().map(|s| (s.file.clone(), true)));
        if self.carried.as_ref() == Some(&files) && !self.todo { return; }
        let (first, looked) = (self.carried.is_none(), files.clone()); // since the start
        (self.carrying, self.todo) = (true, false);
        let known = self.store.read("lists", "shared files").unwrap_or_default();
        self.ids = carry::ids(&known);
        let carrier = carry::Carrier { agent: self.agent.clone(), server, key: self.friends_key.clone(), name: self.state.me.name.clone(), cover: self.state.me.cover.clone() };
        let (post, store) = (self.post.clone(), self.store.clone());
        Pool::new(1, false).run(move || {
            if first { // the playlists that were not opened yet have local tracks too
                let tracks = store.local_tracks();
                if !tracks.is_empty() { for file in crate::disk::find(&tracks).into_values() { files.entry(file).or_insert(false); } }
            }
            post.send(Event::Carried(looked, Box::new(carrier.go(known, &files, &folder, sky::now_ms() as u64, |address, bytes| store.keep_bytes("pictures", address, bytes)))));
        });
    }
    pub(super) fn carried(&mut self, files: BTreeMap<PathBuf, bool>, done: carry::Carried) {
        self.carrying = false;
        if self.state.circle.devices == 0 { return; }
        let Some(known) = done.known else { return }; // the next news tries it again
        self.store.keep("lists", "shared files", &known);
        self.ids = carry::ids(&known);
        self.carried = Some(files);
        self.todo |= done.more;
        let new: Vec<own::Song> = done.taken.songs.into_iter().filter(|s| !self.own.songs.iter().any(|o| o.file == s.file)).collect();
        match &new[..] {
            [] => return self.share_files(),
            [song] => self.say(&trf!("С другого устройства пришёл трек: {}", "A song came from your other device: {}", song.track.name)),
            _ => self.say(&trf!("С другого устройства пришло: {}", "Came from your other device: {}", tracks(new.len() as u32))),
        }
        self.own.songs.extend(new);
        self.own_files(); // tells the server that they are here
    }

    // ---------- the cuts on all devices of the user ----------

    /// The cuts of a song were changed here.
    pub(super) fn share_cuts(&mut self, uri: String) {
        if let Some(sent) = &mut self.sharing { sent.retain(|u| *u != uri); } // what is on its way is old already
        let Some(mut shared) = self.store.read::<Shared>("lists", "shared cuts").filter(|_| uri.starts_with("spotify:track:")) else { return };
        shared.changed.retain(|u| *u != uri);
        shared.changed.push(uri);
        self.store.keep("lists", "shared cuts", &shared);
        self.sync_cuts(0);
    }
    /// Brings the changes to the server and takes those of the other devices; `there` is the number of the last change that the server has. The first time all cuts go there, and what is known there already stays.
    fn sync_cuts(&mut self, there: u64) {
        if self.state.circle.devices == 0 || self.sharing.is_some() { return; }
        let old = self.store.read::<Shared>("lists", "shared cuts");
        let first = old.is_none();
        let shared = old.unwrap_or_else(|| Shared { at: 0, changed: self.store.songs("cuts") });
        if !first && shared.changed.is_empty() && there <= shared.at { return; }
        let sent: Vec<String> = shared.changed.iter().take(500).cloned().collect();
        let set: serde_json::Map<String, Value> = sent.iter().map(|uri| (uri.clone(), json!(self.store.read::<Vec<Cut>>("cuts", uri).unwrap_or_default()))).filter(|(_, cuts)| !first || *cuts != json!([])).collect();
        self.sharing = Some(sent);
        self.ask_friends(Ask::Cuts, json!({ "since": shared.at, "first": first, "set": set }));
    }
    fn cuts_came(&mut self, answer: Option<&Value>) {
        let Some(sent) = self.sharing.take() else { return };
        let Some(answer) = answer else { return }; // the next news tries it again
        let first = self.store.read::<Shared>("lists", "shared cuts").is_none();
        let mut shared = self.store.read::<Shared>("lists", "shared cuts").unwrap_or_else(|| Shared { at: 0, changed: self.store.songs("cuts") });
        shared.changed.retain(|uri| !sent.contains(uri));
        for (uri, cuts) in friends::cuts(answer) {
            if shared.changed.contains(&uri) || self.store.read::<Vec<Cut>>("cuts", &uri).unwrap_or_default() == cuts { continue; }
            self.store.keep("cuts", &uri, &cuts);
            if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) { (self.state.cuts, self.state.cutter) = (cuts, None); self.dirty = true; }
        }
        shared.at = answer["cut"].as_u64().unwrap_or(shared.at);
        // the rest of a very long first list is told as changes
        if first { system::log(&format!("cuts: {} told, {} to tell", sent.len(), shared.changed.len())); }
        self.store.keep("lists", "shared cuts", &shared);
        if !shared.changed.is_empty() { self.sync_cuts(0); }
    }
    /// The green ring goes out by itself when the song of a friend is over and nothing more was heard of them.
    pub fn friend_ended(&mut self) {
        self.state.now_ms = sky::now_ms() as u64;
        self.dirty = true;
        if self.elsewhere.as_ref().is_some_and(|now| friends::over(now) <= self.state.now_ms) { self.elsewhere = None; self.tell_windows(); }
        let ends = self.state.circle.next_end(self.state.now_ms).into_iter().chain(self.elsewhere.as_ref().map(friends::over));
        let wait = ends.min().map(|end| (end - self.state.now_ms).min(3_600_000) as u32);
        unsafe { if let Some(wait) = wait { SetTimer(Some(self.window), ENDED, wait, None); } else { let _ = KillTimer(Some(self.window), ENDED); } }
    }

    /// Everything the page of the user shows, as far as it is not here yet.
    pub(super) fn ask_profile(&mut self) {
        if self.state.tops.iter().all(Option::is_none) && self.state.followed.is_empty() && let Some((tops, followed)) = self.store.read("lists", "profile") { (self.state.tops, self.state.followed) = (tops, followed); }
        let old = |app: &App, what: &str| app.fetched.get(what).is_none_or(|t| t.elapsed() > Duration::from_secs(3600));
        let span = self.state.span;
        let name = format!("tops{span}");
        if old(self, &name) { self.fetched.insert(name, Instant::now()); self.ask(move |api| api.tops(span), move |a| Event::Tops(span, a)); }
        if old(self, "followed") { self.fetched.insert("followed".into(), Instant::now()); self.ask(|api| api.followed(), Event::Followed); }
        if self.fetched.get("home").is_none_or(|t| t.elapsed() > Duration::from_secs(300)) { self.fetched.insert("home".into(), Instant::now()); self.ask_recent(); }
    }
    pub(super) fn keep_profile(&mut self) { self.store.keep("lists", "profile", &(&self.state.tops, &self.state.followed)); self.state.find_owned(); }

    // ---------- friends ----------

    /// Something may have changed: it is told a little later.
    pub(super) fn tell_friends(&mut self) {
        if !self.state.circle.on || !self.state.circle.shown || self.telling || self.state.me == Card::default() || Told::news(&self.state.now, self.state.with.as_ref(), self.told.as_ref()).is_none() { return; }
        self.telling = true;
        unsafe { SetTimer(Some(self.window), FRIENDS, SOON, None); }
    }

    /// The timer: there is something to tell.
    pub fn friends_time(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), FRIENDS); }
        if self.telling { self.ask_friends(Ask::News, Value::Null); }
    }

    fn ask_friends(&mut self, what: Ask, more: Value) {
        let Some(server) = friends::server() else { return };
        if what == Ask::On && self.friends_key.is_empty() { self.friends_key = system::random_text(); system::keep_secret(&App::friends_name(), &self.friends_key); }
        let me = &self.state.me;
        let mut body = json!({ "key": self.friends_key, "name": me.name, "cover": me.cover });
        let told = Told::news(&self.state.now, self.state.with.as_ref(), self.told.as_ref()).filter(|_| self.state.circle.shown && what != Ask::Hide && what != Ask::Off);
        if told.is_some() { body["song"] = friends::song(&self.state.now, self.state.with.as_ref(), sky::now_ms() as u64); }
        match what { Ask::Off => body["leave"] = true.into(), Ask::Hide => body["song"] = Value::Null, Ask::Add => body["add"] = more, Ask::Drop => body["drop"] = more, Ask::Link => body["link"] = true.into(), Ask::Cuts => body["cuts"] = more, Ask::News | Ask::On => {} }
        self.telling = true;
        let (agent, post) = (self.agent.clone(), self.post.clone());
        self.social.run(move || post.send(Event::Friends(what, told, friends::ask(&agent, &server, &body))));
    }

    pub(super) fn friends_came(&mut self, what: Ask, told: Option<Told>, answer: Option<Value>) {
        if what == Ask::Cuts { self.cuts_came(answer.as_ref()); }
        let circle = &mut self.state.circle;
        let Some(answer) = answer else {
            if what != Ask::News && what != Ask::Cuts { self.say(tr!("Сервер друзей не отвечает, попробуй чуть позже", "The friends server doesn't answer, try again a little later")); }
            if self.state.circle.on { unsafe { SetTimer(Some(self.window), FRIENDS, RARELY, None); } } else { self.telling = false; }
            return;
        };
        self.telling = false;
        match what {
            Ask::Off => {
                if let Some(watching) = self.watching.take() { watching.store(true, Ordering::Relaxed); }
                self.state.circle = Circle { there: true, shown: true, ..Default::default() };
                (self.told, self.settings.friends) = (None, None);
                self.friends_key.clear();
                self.forget_shared();
                self.elsewhere = None;
                system::keep_secret(&App::friends_name(), "");
                self.keep_settings();
                return self.say(tr!("Друзья выключены, на сервере о тебе ничего не осталось", "Friends are off, the server keeps nothing about you"));
            }
            Ask::On => { circle.on = true; self.settings.friends = Some(circle.shown); self.keep_settings(); self.see_friends(&answer); self.watch_friends(); }
            Ask::Hide => { circle.shown = false; self.told = None; self.settings.friends = Some(false); self.keep_settings(); }
            Ask::Add => {
                let words = match answer["wrong"].as_str() {
                    Some("self") => tr!("Это твой собственный код, нужен код друга", "That's your own code, you need your friend's"),
                    Some("full") => tr!("Слишком много друзей", "Too many friends"),
                    Some(_) => tr!("Такого кода нет, проверь его", "There is no such code, check it"),
                    None => { self.state.inputs.remove(&Field::Friend); self.state.focus = None; tr!("Готово, теперь вы видите друг друга", "Done, now you see each other") }
                };
                if self.state.inputs.contains_key(&Field::Friend) { self.act(Action::Focus(Field::Friend)); } // the next one takes its place
                self.say(words);
            }
            Ask::Link => { circle.link = answer["link"].as_str().unwrap_or("").into(); if circle.link.is_empty() { self.say(tr!("Сервер друзей ещё не умеет подключать телефон", "The friends server can't connect a phone yet")); } }
            Ask::News | Ask::Drop | Ask::Cuts => {}
        }
        if told.is_some() { self.told = told; }
    }

    fn friend(&self, id: &str) -> Option<&Friend> { self.state.circle.all.iter().find(|f| f.id == id) }

    /// What is pressed on the page of the user.
    pub(super) fn social(&mut self, action: Action) {
        match action {
            Action::Profile if self.state.no_key || !self.state.signed_in || self.state.unpaired => self.act(Action::Account), // its page cannot be seen now
            Action::Profile => if self.state.page == Page::Profile { self.history(true) } else { self.go(Page::Profile) },
            Action::Span(span) => { self.state.span = span; self.ask_profile(); self.state.find_owned(); }
            Action::FriendsOn => self.ask_friends(Ask::On, Value::Null),
            Action::FriendsOff => self.ask_friends(Ask::Off, Value::Null),
            Action::FriendsShown => if self.state.circle.shown { self.ask_friends(Ask::Hide, Value::Null) } else {
                self.state.circle.shown = true;
                self.settings.friends = Some(true);
                self.keep_settings();
            },
            Action::CopyCode => { system::copy(&friends::code(&self.state.circle.code)); self.say(tr!("Код скопирован, отправь его другу", "The code is copied, send it to your friend")); }
            Action::LinkPhone => if self.state.circle.link.is_empty() { self.ask_friends(Ask::Link, Value::Null) } else { self.state.circle.link.clear() },
            Action::AddFriend => {
                let code = self.state.typed(Field::Friend).trim().to_string();
                if code.is_empty() { self.state.inputs.entry(Field::Friend).or_default(); self.state.focus = Some(Field::Friend); } else { self.ask_friends(Ask::Add, code.into()); }
            }
            Action::AddOwner => self.ask_friends(Ask::Add, "owner".into()),
            Action::DropFriend(id) => self.ask_friends(Ask::Drop, id.into()),
            Action::FriendMenu(id) => if let Some(friend) = self.friend(&id).cloned() {
                let with = self.state.with.as_ref() == Some(&friend.id);
                let mut items = vec![(if with { tr!("Слушать отдельно", "Listen on your own") } else { tr!("Слушать вместе", "Listen together") }, "person16", false, Action::With(friend.id.clone()))];
                if let Some(track) = &friend.track {
                    if let Some(artist) = track.artists.first().filter(|a| !a.uri.is_empty()) { items.push((tr!("Исполнитель", "Artist"), "artist16", false, Action::Open(artist.uri.clone()))); }
                    if !track.album.uri.is_empty() { items.push((tr!("Альбом", "Album"), "album16", false, Action::Open(track.album.uri.clone()))); }
                }
                items.push((tr!("Убрать из друзей", "Remove from friends"), "trash16", false, Action::DropFriend(friend.id.clone())));
                self.open_menu(items);
            },
            Action::Mate(id) => self.act(if self.friend(&id).is_some_and(|f| f.track.is_some()) { Action::PlayFriend(id) } else { Action::Profile }),
            Action::With(id) => self.listen_with(id),
            Action::PlayFriend(id) => if let Some(track) = self.friend(&id).and_then(|f| f.track.clone()) {
                if self.state.now.track.as_ref().is_some_and(|t| t.uri == track.uri && !t.uri.is_empty()) { if !self.state.now.playing { self.play_pause(); } }
                else if track.uri.is_empty() { // a file of theirs: perhaps Spotify has it too
                    let words = format!("{} {}", track.name, track.artist_names());
                    self.go(Page::Search);
                    self.state.inputs.insert(Field::Search, Input::with(words.trim()));
                    self.search();
                } else { self.start(track.album.uri.clone(), Some(track.uri), 0); }
            },
            _ => {}
        }
    }
}
