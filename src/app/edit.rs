//! Songs that are chosen, carried to another place, taken out of a playlist and brought back, and the quick search.
use super::*;
use crate::order::{self, Move};
use crate::web_api::revision;

/// What Ctrl+Z brings back.
pub enum Done { Taken(Removal), Moved(String, Vec<Move>), Cuts(String, Vec<Cut>), Theme(String, Theme) }

/// Songs that were taken out of a list: where they stood, and what the own files were before. `twice`: a copy of the same song stays, and at which place.
#[derive(Clone)]
pub struct Removal { list: String, gone: Vec<(usize, Track)>, twice: Vec<(usize, String)>, own: Option<Box<Own>> }

const GRACE: u32 = 20_000; // milliseconds until Spotify is told: till then a song comes back with the day on which it was added

/// The place of a row in Spotify's playlist, which does not know the files of this client.
fn abroad(tracks: &[Track], n: usize) -> usize { tracks[..n.min(tracks.len())].iter().filter(|t| !own::is_own(&t.uri)).count() }

/// Takes a file of Spotify out of the rows if a copy of it would stay: Spotify removes all copies at once and lets nobody put a file back. True if there was one.
fn keep_files(tracks: &[Track], rows: &mut Vec<usize>) -> bool {
    let all = rows.clone();
    rows.retain(|n| !tracks[*n].uri.starts_with("spotify:local:") || !tracks.iter().enumerate().any(|(k, t)| t.uri == tracks[*n].uri && !all.contains(&k)));
    rows.len() < all.len()
}

impl App {
    // ---------- choosing ----------

    /// The songs of the open list that are chosen, in the order in which they are shown.
    fn chosen_rows(&self) -> Vec<usize> { self.state.rows.iter().copied().filter(|n| self.state.chosen.contains(n)).collect() }
    pub(super) fn chosen_songs(&self) -> Vec<String> { let Some(list) = self.state.list() else { return vec![] }; self.chosen_rows().into_iter().map(|n| list.tracks[n].uri.clone()).collect() }

    pub(super) fn choose_row(&mut self, n: usize, control: bool, shift: bool) {
        let Some(track) = self.state.rows.get(n).copied().filter(|_| self.state.list().is_some()) else { return };
        let anchor = self.anchor.filter(|a| shift && *a < self.state.rows.len());
        if !control { self.state.chosen.clear(); }
        match anchor {
            Some(a) => self.state.chosen.extend(&self.state.rows[a.min(n)..=a.max(n)]),
            None => { if !self.state.chosen.remove(&track) { self.state.chosen.insert(track); } self.anchor = Some(n); }
        }
        self.dirty = true;
    }
    pub(super) fn choose_all(&mut self) { if self.state.list().is_some() { self.state.chosen = self.state.rows.iter().copied().collect(); self.dirty = true; } }
    /// True if something was chosen.
    pub(super) fn choose_none(&mut self) -> bool {
        self.anchor = None;
        let any = !std::mem::take(&mut self.state.chosen).is_empty() | self.state.doubles;
        if std::mem::take(&mut self.state.doubles) { self.order_rows(); }
        self.dirty |= any;
        any
    }

    pub(super) fn chosen_menu(&mut self) {
        let songs = self.chosen_songs();
        let words = trf!("Выбрано {}", "{} selected", tracks(songs.len() as u32));
        let foreign: Vec<String> = songs.iter().filter(|u| !own::is_own(u) && !u.contains(":local:")).cloned().collect();
        let mut items = vec![(words.as_str(), "", false, Action::Nothing), (tr!("В очередь", "Add to queue"), "addqueue16", false, Action::Enqueue(songs.clone())), (tr!("Добавить в плейлист", "Add to playlist"), "addto16", false, Action::PickPlaylist(songs))];
        if !foreign.is_empty() { items.push((tr!("В любимые", "Add to Liked Songs"), "save16", false, Action::SaveTrack(foreign))); }
        if self.state.can_edit() { items.push((tr!("Убрать из списка", "Remove from the list"), "trash16", false, Action::RemoveChosen)); }
        self.open_menu(items);
    }

    /// Shows only the songs that are in the playlist more than once; the needless copies are chosen.
    pub(super) fn find_doubles(&mut self) {
        let Some(list) = self.state.list() else { return };
        let groups = order::doubles(&list.tracks);
        if groups.is_empty() { return self.say(tr!("Дублей в этом плейлисте нет", "No duplicates in this playlist")); }
        self.state.chosen = groups.iter().flat_map(|g| g[1..].iter().copied()).collect();
        self.state.doubles = true;
        self.order_rows();
        (self.scroll_to, self.frame) = (0.0, Instant::now());
        self.say(&trf!("Лишних копий: {}. Delete уберёт их, Esc вернёт весь список", "Duplicates: {}. Delete removes them, Esc brings back the whole list", self.state.chosen.len()));
    }

    // ---------- taking out ----------

    pub(super) fn remove_rows(&mut self, uri: &str, mut rows: Vec<usize>) {
        self.tell_removal();
        rows.sort();
        rows.dedup();
        let Some(list) = self.state.lists.get(uri) else { return };
        rows.retain(|n| *n < list.tracks.len());
        let kept = keep_files(&list.tracks, &mut rows);
        if rows.is_empty() { return if kept { self.say(tr!("Копии файлов умеет убирать только сам Spotify", "Only Spotify itself can remove copies of files")) }; }
        self.crumble(uri, &rows);
        let Some(list) = self.state.lists.get(uri) else { return };
        // the list goes on after the song before the ones that are taken out
        let goes = |uri: &str| rows.iter().any(|n| list.tracks[*n].uri == uri);
        if goes(&self.state.left_at) && self.playing_list().is_some_and(|l| l.0.uri == uri) && let Some(before) = self.in_order(true, usize::MAX).into_iter().find(|t| !goes(&t.uri)) { self.state.left_at = before.uri; }
        let Some(list) = self.state.lists.get_mut(uri) else { return };
        let mut gone: Vec<(usize, Track)> = rows.iter().rev().map(|n| (*n, list.tracks.remove(*n))).collect();
        gone.reverse();
        list.total = list.tracks.len() as u32;
        // Spotify takes out all copies of a song at once
        let mut twice: Vec<(usize, String)> = list.tracks.iter().enumerate().filter(|(_, t)| !own::is_own(&t.uri) && gone.iter().any(|g| g.1.uri == t.uri)).map(|(n, t)| (abroad(&list.tracks, n), t.uri.clone())).collect();
        twice.sort();
        let files: Vec<String> = gone.iter().filter(|g| own::is_own(&g.1.uri)).map(|g| g.1.uri.clone()).collect();
        let removal = Removal { list: uri.into(), own: (!files.is_empty()).then(|| Box::new(self.own.clone())), twice, gone };
        for file in &files { self.own.remove(uri, file); }
        let count = removal.gone.len() as u32;
        if removal.gone.iter().any(|g| !own::is_own(&g.1.uri)) {
            self.touched_list(uri);
            self.pending = Some(removal.clone());
            unsafe { SetTimer(Some(self.window), TAKEN, GRACE, None); }
        }
        if uri == LIKED {
            if self.state.now.track.as_ref().is_some_and(|t| removal.gone.iter().any(|g| g.1.uri == t.uri)) { self.state.now.saved = false; }
            self.tell_removal(); // at once: a heart that is pressed meanwhile must not be undone later
        }
        self.done.push(Done::Taken(removal));
        self.choose_none();
        if files.is_empty() { self.order_rows(); self.find_next(); } else { self.own_files(); }
        self.say(&trf!("Убрано: {}. Ctrl+Z вернёт", "Removed {}. Ctrl+Z brings them back", tracks(count)));
    }

    /// The rows that are seen turn into dust, and the ones below them close the gap.
    fn crumble(&mut self, uri: &str, gone: &[usize]) {
        let s = &self.state;
        if s.mini || s.strip || s.cinema || s.doubles || s.list().is_none_or(|l| l.uri != uri) { return; }
        let rows: Vec<usize> = (0..s.rows.len()).filter(|n| gone.contains(&s.rows[*n])).collect();
        let places = ui::playlist::places(s, &rows);
        let Some(above) = places.first().and_then(|p| rows.iter().position(|n| *n == p.0)) else { return };
        let (scale, areas) = (self.scale(), places.iter().map(|p| pixels(p.1, self.scale())).collect::<Vec<_>>());
        let Layers { device, composition, dust, .. } = &mut self.layers;
        let done = dust.blow(device, composition, &areas, |context| if let Ok(d) = Draw::new(context, &self.assets, scale) { ui::draw(&self.state, &d, &self.theme); d.finish(); });
        if done.is_err() { return; } // the rows go without a show
        self.state.gap = Some((places.iter().map(|p| p.0 - above).collect(), 0.0));
        self.frame = Instant::now();
    }

    /// Tells Spotify which songs were taken out.
    pub fn tell_removal(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), TAKEN); }
        let Some(removal) = self.pending.take() else { return };
        let (uri, steps) = (removal.list.clone(), removal.twice.is_empty().then(|| removal.uris().len().div_ceil(100) as u32));
        self.tell(&uri, steps, move |api| removal.tell(api));
    }

    // ---------- bringing back ----------

    pub(super) fn undo(&mut self) {
        match self.done.pop() {
            None => self.say(tr!("Отменять нечего", "Nothing to undo")),
            Some(Done::Theme(name, theme)) => { self.keep_theme(&name, &theme); self.act(Action::SetTheme(name)); self.say(tr!("Тема снова на месте", "The theme is back")); }
            Some(Done::Cuts(song, cuts)) => {
                self.trial = None;
                self.store.keep("cuts", &song, &cuts);
                self.share_cuts(song.clone());
                if self.state.now.track.as_ref().is_some_and(|t| t.uri == song) { (self.state.cuts, self.state.cutter) = (cuts, None); }
                self.say(tr!("Куски этого трека снова как были", "The cuts of this track are back as they were"));
            }
            Some(Done::Moved(uri, steps)) => { let back: Vec<Move> = steps.iter().rev().map(|m| m.back()).collect(); self.move_songs(&uri, back); self.say(tr!("Порядок снова как был", "The order is back as it was")); }
            Some(Done::Taken(removal)) => {
                let waits = self.pending.take().is_some();
                unsafe { let _ = KillTimer(Some(self.window), TAKEN); }
                if let Some(old) = &removal.own { for (_, track) in removal.gone.iter().filter(|g| own::is_own(&g.1.uri)) { self.own.bring_back(old, &track.uri); } }
                let Some(list) = self.state.lists.get_mut(&removal.list) else { return };
                let mut lost = false;
                let mut back: Vec<(usize, Vec<String>)> = vec![]; // for Spotify: to which place, and what
                for (n, track) in &removal.gone {
                    if !waits && track.uri.starts_with("spotify:local:") { lost = true; continue; } // Spotify lets nobody else put its files into a list
                    let n = (*n).min(list.tracks.len());
                    let at = abroad(&list.tracks, n);
                    if !list.tracks.iter().any(|t| own::is_own(&t.uri) && t.uri == track.uri) { list.tracks.insert(n, track.clone()); }
                    if own::is_own(&track.uri) { continue; }
                    match back.last_mut() { Some((from, uris)) if *from + uris.len() == at && uris.len() < 100 => uris.push(track.uri.clone()), _ => back.push((at, vec![track.uri.clone()])) }
                }
                list.total = list.tracks.len() as u32;
                if let Some(now) = &self.state.now.track && self.state.now.context == context_of(&removal.list, &self.state.me.uri) && removal.gone.iter().any(|g| g.1.uri == now.uri) { self.state.left_at = now.uri.clone(); }
                if removal.list == LIKED && self.state.now.track.as_ref().is_some_and(|t| removal.gone.iter().any(|g| g.1.uri == t.uri)) { self.state.now.saved = true; }
                if !waits && !back.is_empty() {
                    // the songs get another date there, so the list is asked for again
                    let uri = removal.list.clone();
                    self.tell(&removal.list, None, move |api| back.iter().try_fold(String::new(), |_, (at, uris)| if uri == LIKED { api.save(uris, true).map(|_| String::new()) } else { api.add(&uri, uris, Some(*at)) }));
                } else { self.touched_list(&removal.list); }
                self.own_files();
                self.choose_none();
                self.say(if lost { tr!("Вернул, кроме файлов: их в плейлист может добавить только сам Spotify", "Restored, except files: only Spotify itself can add them to a playlist") } else if waits { tr!("Вернул на место", "Restored") } else { tr!("Вернул на место, но дата добавления теперь сегодняшняя", "Restored, but the date added is now today") });
            }
        }
    }

    // ---------- another order ----------

    pub(super) fn move_rows(&mut self, rows: &[usize], to: usize) {
        let Some(list) = self.state.list().filter(|l| l.uri != OWN) else { return self.say(tr!("Здесь порядок не меняется", "The order can't be changed here")) };
        if !self.state.can_edit() { return self.say(tr!("Порядок можно менять только в своём плейлисте", "You can only reorder your own playlist")); }
        if self.state.order != Sort::default() || self.state.doubles || !self.state.typed(Field::Find).is_empty() { return self.say(tr!("Двигать можно в «Своём порядке»: нажми на # над списком", "Tracks can be moved in \"Custom order\": press # above the list")); }
        if rows.iter().any(|n| own::is_own(&list.tracks[*n].uri)) { return self.say(tr!("Свои файлы всегда стоят в конце плейлиста", "Your own files always stay at the end of the playlist")); }
        let (uri, steps) = (list.uri.clone(), order::moves(rows, abroad(&list.tracks, to)));
        if steps.is_empty() { return; }
        self.choose_none();
        self.move_songs(&uri, steps.clone());
        self.done.push(Done::Moved(uri, steps));
        self.say(tr!("Переставлено. Ctrl+Z вернёт", "Moved. Ctrl+Z undoes it"));
    }

    fn move_songs(&mut self, uri: &str, steps: Vec<Move>) {
        self.tell_removal();
        let Some(list) = self.state.lists.get_mut(uri) else { return };
        if steps.iter().any(|s| s.from + s.len > list.tracks.len() || s.to > list.tracks.len()) { return; } // it was changed somewhere else meanwhile
        for step in &steps { step.make(&mut list.tracks); }
        self.order_rows();
        self.find_next();
        let name = uri.to_string();
        self.tell(uri, Some(steps.len() as u32), move |api| steps.iter().try_fold(String::new(), |_, s| api.reorder(&name, s.from, s.len, s.to)));
    }

    pub(super) fn add_to(&mut self, uri: &str, songs: Vec<String>) {
        if uri == LIKED { return self.act(Action::SaveTrack(songs.into_iter().filter(|u| !own::is_own(u) && !u.contains(":local:")).collect())); }
        self.tell_removal();
        let here = |u: &String| self.state.lists.get(uri).is_some_and(|l| l.tracks.iter().any(|t| t.uri == *u));
        let new: Vec<Track> = songs.iter().filter(|u| !here(u)).filter_map(|u| self.known(u).cloned()).collect();
        if new.is_empty() { return self.say(if songs.len() == 1 { tr!("Этот трек уже есть в плейлисте", "This track is already in the playlist") } else { tr!("Все эти треки уже есть в плейлисте", "All these tracks are already in the playlist") }); }
        let (files, new): (Vec<Track>, Vec<Track>) = new.into_iter().partition(|t| own::is_own(&t.uri));
        if !files.is_empty() { self.own.lists.entry(uri.into()).or_default().extend(files.iter().map(|t| t.uri.clone())); self.own_files(); self.say(tr!("Добавлено", "Added")); }
        let (new, foreign): (Vec<Track>, Vec<Track>) = new.into_iter().partition(|t| !t.uri.starts_with("spotify:local:"));
        if !foreign.is_empty() { self.say(tr!("Файлы самого Spotify в другой плейлист может добавить только он сам", "Only Spotify itself can add its files to another playlist")); }
        if new.is_empty() { return; }
        let (name, uris) = (uri.to_string(), new.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
        if let Some(list) = self.state.lists.get_mut(uri) { Change::Added(new).make(list, sky::now_ms() as u64, &self.state.me.uri); self.order_rows(); self.find_next(); }
        self.say(tr!("Добавлено", "Added"));
        self.tell(uri, Some(uris.len().div_ceil(100) as u32), move |api| uris.chunks(100).try_fold(String::new(), |_, part| api.add(&name, part, None)));
    }

    // ---------- carrying ----------

    /// The mouse moves while a row is held: after a few units the row comes along. True while something is carried.
    pub(super) fn carry(&mut self) -> bool {
        let (x, y) = self.state.mouse;
        if let Some((at, action)) = self.held.clone() {
            if (x - at.0).hypot(y - at.1) < 7.0 { return false; }
            self.held = None;
            self.pressed = None;
            let (rows, tracks, from) = match action {
                Action::QueueRow(n) => (vec![], self.state.upcoming.get(n).map(|t| t.0.clone()).into_iter().collect::<Vec<_>>(), Some(n)),
                Action::Row(n) => match self.state.list() {
                    Some(list) => {
                        let Some(row) = self.state.rows.get(n).copied() else { return false };
                        let rows = if self.state.chosen.contains(&row) { self.chosen_rows() } else { vec![row] };
                        let tracks = rows.iter().map(|n| list.tracks[*n].clone()).collect();
                        let mut rows = rows;
                        rows.sort();
                        (rows, tracks, None)
                    }
                    None => (vec![], self.state.track_at(n).cloned().into_iter().collect(), None),
                },
                _ => return false,
            };
            if tracks.is_empty() { return false; }
            self.state.carry = Some(Carry { words: if tracks.len() == 1 { tracks[0].name.clone() } else { crate::model::tracks(tracks.len() as u32) }, rows, tracks, from, over: None });
            self.dirty = true;
            let _ = self.ghost(true);
        }
        if self.state.carry.is_none() { return false; }
        let over = self.spot();
        if let Some(carry) = &mut self.state.carry && carry.over != over { carry.over = over; self.dirty = true; }
        self.light_up();
        if self.pushing() != 0.0 && !self.moving() { self.frame = Instant::now(); }
        let _ = self.ghost(false);
        let _ = self.layers.commit();
        true
    }

    /// Where the carried songs would go.
    fn spot(&self) -> Option<Spot> {
        let (s, (x, y)) = (&self.state, self.state.mouse);
        if let Some(Action::Drop(spot)) = self.under() { return Some(spot); }
        let carry = s.carry.as_ref()?;
        let area = ui::side::queue_area(s);
        if s.side == Side::Queue && area.holds(x, y) { return Some(Spot::Queue((((y - area.y - 4.0 + s.side_scroll) / 56.0).round().max(0.0) as usize).min(s.upcoming.len()))); }
        let page = ui::page_area(s);
        if carry.rows.is_empty() || !page.holds(x, y) { return None; }
        Some(Spot::Row((((y - ui::playlist::FIRST + s.scroll) / ui::playlist::ROW).round().max(0.0) as usize).min(s.rows.len())))
    }

    /// Near the upper or lower edge the list moves on under the carried songs: units a second.
    pub(super) fn pushing(&self) -> f32 {
        let (page, (_, y)) = (ui::page_area(&self.state), self.state.mouse);
        if self.state.carry.as_ref().is_none_or(|c| c.rows.is_empty()) || self.state.mouse.0 > page.right() { return 0.0; }
        let (up, down) = (page.y + 60.0 - y, y - page.bottom() + 60.0);
        if up > 0.0 && self.state.scroll > 0.0 { -up.min(60.0) * 14.0 } else if down > 0.0 && self.state.scroll < self.page_end() { down.min(60.0) * 14.0 } else { 0.0 }
    }

    /// The name that goes with the mouse; `new` when it has to be drawn.
    fn ghost(&mut self, new: bool) -> Result<()> {
        let scale = self.scale();
        let Some(carry) = &self.state.carry else { return motion::opacity(&self.layers.ghost, 0.0) };
        if new {
            let wide = self.assets.width(&carry.words, ui::BODY).min(240.0) + 28.0;
            let surface = window::new_surface(&self.layers.composition, (wide * scale).ceil() as i32, (32.0 * scale).ceil() as i32)?;
            window::draw_on(&surface, |context| if let Ok(d) = Draw::new(context, &self.assets, scale) {
                d.fill(rect(0.0, 0.0, wide, 32.0), 8.0, self.theme.button.into());
                d.text(&carry.words, ui::BODY, rect(14.0, 0.0, wide - 26.0, 32.0), crate::draw::BLACK);
                d.finish();
            })?;
            unsafe { self.layers.ghost.SetContent(&surface)?; }
            motion::fade(&self.layers.ghost, &motion::ease(&self.layers.composition, 0.0, 0.95, 0.15, 0.3)?)?;
        }
        unsafe {
            self.layers.ghost.SetOffsetX2(((self.state.mouse.0 + 12.0) * scale).round())?;
            self.layers.ghost.SetOffsetY2(((self.state.mouse.1 + 8.0) * scale).round())
        }
    }

    /// The button is up: the songs stay where they were carried. True if something was carried.
    pub(super) fn let_go(&mut self) -> bool {
        self.held = None;
        let Some(carry) = self.state.carry.take() else { return false };
        if let Ok(way) = motion::ease(&self.layers.composition, 0.95, 0.0, 0.15, 0.3) { let _ = motion::fade(&self.layers.ghost, &way); }
        self.dirty = true;
        let uris = || carry.tracks.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
        match carry.over {
            Some(Spot::Line) => self.enqueue(&uris()),
            Some(Spot::List(uri)) => self.add_to(&uri, uris()),
            Some(Spot::Queue(to)) => match carry.from { Some(from) => self.move_next(from, to), None => self.insert_next(carry.tracks, to) },
            Some(Spot::Row(to)) => self.move_rows(&carry.rows, to),
            None => {}
        }
        true
    }
    /// The carried songs stay where they were.
    pub fn put_back(&mut self) { if let Some(carry) = &mut self.state.carry { carry.over = None; self.let_go(); } self.held = None; }

    // ---------- the quick search ----------

    pub(super) fn quick(&mut self) {
        if self.state.mini { return; }
        self.state.inputs.remove(&Field::Quick);
        (self.state.finder, self.state.focus) = (Some(Finder::default()), Some(Field::Quick));
        self.dirty = true;
    }
    pub(super) fn quick_typed(&mut self) {
        let first = self.state.list().map_or(String::new(), |l| l.uri.clone());
        let found = order::quick(self.state.lists.values(), &first, self.state.typed(Field::Quick), ui::FOUND);
        if let Some(finder) = &mut self.state.finder { *finder = Finder { found, at: 0 }; }
    }
    /// Another row of what was found is chosen.
    pub(super) fn quick_step(&mut self, down: bool) { if let Some(finder) = &mut self.state.finder { let count = finder.found.len() + 1; finder.at = (finder.at + if down { 1 } else { count - 1 }) % count; } }
    pub(super) fn quick_take(&mut self, n: usize) {
        let Some(finder) = self.state.finder.take() else { return };
        let words = self.state.typed(Field::Quick).trim().to_string();
        self.state.focus = None;
        match finder.found.into_iter().nth(n) {
            Some(Quick::List(card)) => self.go(Page::List(card.uri)),
            Some(Quick::Song(list, track)) => {
                if !self.state.can_play(&track) { return self.say(if track.local { no_file() } else { tr!("Этот трек сейчас недоступен в Spotify", "This track isn't available on Spotify right now") }); }
                self.new_round();
                self.start(context_of(&list, &self.state.me.uri), Some(track.uri), 0);
            }
            None if words.is_empty() => {}
            None => { self.go(Page::Search); self.state.inputs.insert(Field::Search, Input::with(&words)); self.search(); }
        }
    }
}

impl Removal {
    pub fn is_of(&self, list: &str) -> bool { self.list == list }
    /// The songs that Spotify has to take out, each of them once.
    fn uris(&self) -> Vec<String> {
        let mut uris: Vec<String> = self.gone.iter().map(|g| g.1.uri.clone()).filter(|u| !own::is_own(u)).collect();
        uris.sort();
        uris.dedup();
        uris
    }
    /// Tells Spotify; a copy that stays is put back to its place.
    pub fn tell(&self, api: &WebApi) -> Reply<String> {
        if self.list == LIKED { return api.save(&self.uris(), false).map(|_| String::new()); }
        let mut now = String::new();
        for part in self.uris().chunks(100) { now = api.remove(&self.list, part)?; }
        for (at, uri) in &self.twice {
            // the copy that stays must not get lost because the net was away for a moment
            let mut put = Ok(String::new());
            for wait in [0, 1, 4, 15] { std::thread::sleep(std::time::Duration::from_secs(wait)); put = api.add(&self.list, std::slice::from_ref(uri), Some(*at)); if put.is_ok() { break; } }
            now = put?;
        }
        Ok(now)
    }
}

/// What is known of a playlist that was changed here: how often, how many of these changes Spotify has not confirmed yet, the number its snapshot should have then, and its newest snapshot.
#[derive(Default)]
pub struct Edits { pub number: u32, pub open: u32, expect: Option<u32>, latest: String }

impl App {
    /// A playlist looks different here now: an answer that was asked for before does not count any more.
    fn touched_list(&mut self, uri: &str) { self.edits.entry(uri.into()).or_default().number += 1; }

    /// Tells Spotify of a change that was made here already, one after the other. `steps`: by how much the number of the snapshot grows; without it the list is asked for again.
    fn tell(&mut self, uri: &str, steps: Option<u32>, run: impl FnOnce(&WebApi) -> Reply<String> + Send + 'static) {
        if self.demo.is_some() { return; }
        let from = self.state.lists.get(uri).and_then(|l| revision(&l.snapshot));
        let edits = self.edits.entry(uri.into()).or_default();
        if edits.open == 0 { edits.expect = from; }
        edits.expect = edits.expect.zip(steps).map(|(from, steps)| from + steps);
        edits.number += 1;
        edits.open += 1;
        self.asked += 1;
        self.state.busy = true;
        let (api, post, uri) = (self.api.clone(), self.post.clone(), uri.to_string());
        self.writer.run(move || { let answer = run(&api); post.send(Event::Edited(uri, answer)); post.send(Event::Idle); });
        self.set_timer();
    }

    /// Spotify has confirmed a change, or refused it. When nothing else has happened to the list there, it is the same as here.
    pub(super) fn edited(&mut self, uri: &str, snapshot: Option<&String>) {
        let Some(edits) = self.edits.get_mut(uri) else { return };
        edits.open -= 1;
        match snapshot { Some(new) => edits.latest = new.clone(), None => edits.expect = None }
        if edits.open > 0 { return; }
        let same = snapshot.filter(|s| edits.expect.take().is_some_and(|n| revision(s) == Some(n)));
        let Some(list) = self.state.lists.get_mut(uri) else { return };
        list.snapshot = same.cloned().unwrap_or_default();
        if same.is_some() && !self.pending.as_ref().is_some_and(|p| p.is_of(uri)) { self.store.keep("lists", uri, list); }
        if same.is_none() { self.soon(uri); }
    }

    /// Asks for a list again in a moment.
    pub(super) fn soon(&mut self, uri: &str) { self.changed.push(uri.into()); unsafe { SetTimer(Some(self.window), LATER, 3000, None); } }

    /// Whether the answer of Spotify is the list as it is now. Its snapshot can be older than its rows.
    pub(super) fn is_new(&self, asked: u32, list: &mut List) -> bool {
        let Some(edits) = self.edits.get(&list.uri) else { return true };
        if edits.number != asked || edits.open > 0 { return false; }
        if revision(&edits.latest) > revision(&list.snapshot) { list.snapshot = edits.latest.clone(); }
        true
    }

    /// Waits until Spotify knows everything that was done here.
    pub(super) fn all_told(&mut self) {
        self.tell_removal();
        let (done, wait) = std::sync::mpsc::channel();
        self.writer.run(move || { let _ = done.send(()); });
        let _ = wait.recv_timeout(std::time::Duration::from_secs(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str) -> Track { Track { uri: uri.into(), ..Default::default() } }

    #[test]
    fn a_file_with_a_copy_stays() {
        let tracks = ["spotify:local:a", "b", "spotify:local:a", "b", "spotify:local:c"].map(song);
        for (rows, left, kept) in [(vec![2, 3], vec![3], true), (vec![0, 2, 4], vec![0, 2, 4], false), (vec![2], vec![], true)] {
            let mut rows = rows;
            assert_eq!((keep_files(&tracks, &mut rows), rows), (kept, left));
        }
    }

    #[test]
    fn a_liked_song_is_taken_out_of_the_library() {
        let (api, log, _) = crate::web_api::tests::server(|p, _| if p.starts_with("POST /api/token") { (200, String::new(), r#"{"access_token":"a","expires_in":3600}"#.into()) } else { (200, String::new(), String::new()) });
        Removal { list: LIKED.into(), gone: vec![(0, song("spotify:track:a"))], twice: vec![], own: None }.tell(&api).unwrap();
        assert_eq!(log.lock().unwrap()[1..].iter().map(|l| l.trim_end()).collect::<Vec<_>>(), ["DELETE /me/library?uris=spotify%3Atrack%3Aa"]);
    }

    /// Makes a playlist of its own in the user's account and takes it away again.
    #[test]
    #[ignore]
    fn spotify_does_what_it_is_told() {
        let api = crate::web_api::real::api();
        let uri = crate::web_api::real::made(&api);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let songs: Vec<String> = api.search("Rick Astley").unwrap().tracks.iter().take(4).map(|t| t.uri.clone()).collect();
            let [a, b, c, d] = &songs[..] else { panic!("four songs are needed") };
            let there = |want: &[&String]| {
                for _ in 0..10 { if api.list(&uri, None, "").unwrap().tracks.iter().map(|t| &t.uri).eq(want.iter().copied()) { return; } std::thread::sleep(std::time::Duration::from_secs(1)); }
                panic!("the playlist is another one");
            };
            api.add(&uri, &[a, b, c, a, d].map(String::clone), None).unwrap();
            there(&[a, b, c, a, d]);
            // the second copy goes, the first one stays at its place
            Removal { list: uri.clone(), gone: vec![(3, song(a))], twice: vec![(0, a.clone())], own: None }.tell(&api).unwrap();
            there(&[a, b, c, d]);
            let step = &order::moves(&[0], 3)[0];
            api.reorder(&uri, step.from, step.len, step.to).unwrap();
            there(&[b, c, a, d]);
            let back = step.back();
            api.reorder(&uri, back.from, back.len, back.to).unwrap();
            there(&[a, b, c, d]);
            Removal { list: uri.clone(), gone: vec![(1, song(b)), (2, song(c))], twice: vec![], own: None }.tell(&api).unwrap();
            there(&[a, d]);
            api.add(&uri, &[b.clone(), c.clone()], Some(1)).unwrap();
            there(&[a, b, c, d]);
        }));
        crate::web_api::real::gone(&api, &uri);
        result.unwrap();
    }
}
