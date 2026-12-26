//! What the client does: presses, keys, and what Spotify and the sound answer.
use crate::assets::{Assets, Picture, PictureKey};
use crate::backdrop;
use crate::cuts::{self, Cut, Cutter};
use crate::discord::Discord;
use crate::disk::FileSound;
use crate::draw::{Color, Draw, Rect, rect};
use crate::listen;
use crate::lyrics;
use crate::mixes;
use crate::model::*;
use crate::motion;
use crate::own::{self, OWN, Own};
use crate::pulse::{self, Pulse};
use crate::panel::{Panel, Press};
use crate::soloist::{Command, Heard, Playback, Sound};
use crate::stage::{self, Face, Seat, Shift};
use crate::store::{Settings, Store};
use crate::system;
use crate::theme::Theme;
use crate::ui::{self, player, playlist::context_of};
use crate::verses::Clock;
use crate::web_api::{ApiError, WebApi};
use crate::window::{self, Layers, Needle};
use crate::course::Course;
use crate::work::{Event, Pool, Post};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc::Receiver};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

mod away;
mod edit;
mod hide;
mod install;
mod library;
mod line;
mod paint;
mod social;
mod meaning;
mod counting;
mod sleep;
mod together;
mod soft;
mod start;

pub const SKY: usize = 1; // timers
pub const SLEEP: usize = 18;
pub const TICK: usize = 2;
pub const MESSAGE: usize = 3;
pub const TYPED: usize = 4;
pub const JOIN: usize = 5;
pub const RETRY: usize = 6;
pub const LATER: usize = 7;
pub const CARET: usize = 8;
pub const SING: usize = 9;
pub const LEAP: usize = 10;
pub const FADED: usize = 11;
pub const SOFT: usize = 12;
pub const TAKEN: usize = 13;
pub const SLOW: usize = 14;
pub const FRIENDS: usize = 15;
pub const ENDED: usize = 16;
pub const COVER: usize = 17;
const PATIENCE: Duration = Duration::from_millis(400); // so long the cover before may stay while the new one is on its way
fn waits() -> &'static str { tr!("Spotify не отдаёт музыку, жду", "Spotify isn't sending the music, waiting") }
const DRY: Duration = Duration::from_secs(8); // silence for so long is hardly a part of a song
fn no_file() -> &'static str { tr!("Файла этого трека нет в папках «Музыка» и «Загрузки»", "This track's file is not in your Music or Downloads folder") }
const WHEEL: f32 = 91.0; // units for one step of the wheel, as in Chromium

type Reply<T> = std::result::Result<T, ApiError>;

pub struct App {
    spell: Option<crate::stats::Spell>, // the song that is being listened to
    pair: together::Pair,
    worn_out: bool, // the translator has said that it is enough for today
    thumbs: Option<crate::thumbs::Thumbs>, pub button: u32, // the buttons on the taskbar; the message that the window has got its place there
    pub window: HWND, pub hidden: bool, pub taskbar: u32, /* in the tray; the message that the taskbar was made anew */ assets: Assets, pub layers: Layers, theme: Theme, pub state: State, zoom: f32, pub dirty: bool,
    inbox: Receiver<Event>, post: Post, files: Pool, net: Pool, player: Pool, writer: Pool, edits: HashMap<String, edit::Edits>, wish: Arc<AtomicUsize>, louder: Arc<AtomicUsize>, left: Vec<String>, checks: Arc<AtomicUsize>, checked: Instant, sure: Option<Instant>, begun: bool, play_when: Option<String>, taken: String, // what was copied last and is used already play_when: a mix that is still being made and plays then; begun: a song was started on the other device and is not heard yet; when Spotify itself has last named the song that is shown
    agent: ureq::Agent, demo: Option<Arc<Vec<u8>>>,
    sharing: Option<Vec<String>>, showing: bool, carrying: bool, todo: bool, ids: HashMap<PathBuf, String>, wanted_file: Option<(String, String)>, carried: Option<std::collections::BTreeMap<PathBuf, bool>>, elsewhere: Option<Now>, social: Pool, friends_key: String, told: Option<crate::friends::Told>, telling: bool, row_told: Option<crate::friends::Row>, rowing: bool, row_wait: Option<Instant>, watching: Option<Arc<AtomicBool>>, // what the friends know; whether they are told something just now; ends the connection to them
    folder: PathBuf, store: Store, pub settings: Settings, api: Arc<WebApi>, sound: Option<Sound>, device: String, active: bool,
    asked: usize, fetched: HashMap<String, Instant>, disc: Disc, lights: HashMap<String, Color>, light: Option<Color>, late: Option<(String, Instant)>, unseen: bool, side_height: f32, page_height: f32, bars: Option<((f32, f32), Rect)>, seen: Option<Seen>, toward: f32, backward: bool,
    scroll_to: f32, side_to: f32, frame: Instant, touched: Option<Instant>, glowing: bool, second: u32,
    pressed: Option<Action>, drag: Option<Bar>, ours: Option<String>, stale: Option<String>, next_waits: bool, start_uri: Option<String>, started: Instant, begin: u32, ignored: Option<Box<Playback>>, last_kept: Instant, loud: Instant,
    full: Option<window::Stand>, before_mini: Option<window::Stand>, mute: Option<u8>, still: Option<Instant>, measured: Instant, frozen: Option<(Position, Position)>, waits: bool, resume: Option<(String, u32)>, sets: u32, ready: u32, /* how often Soloist was started anew for a setting, and how often that is done */ flow: u32, changing: Option<crate::account::Follow>, // what is being written for the account and is not in its file yet // how long the songs flow into each other, as it is set in the account
    panel: Option<Panel>, discord: Discord, offline: bool, gave_up: bool, changed: Vec<String>, liked_name: String, liked: Option<(Instant, Option<HashSet<String>>)>,
    file: Option<FileSound>, file_number: usize, faded: bool,
    glass: [Vec<Rect>; 2], gleam: bool, // where the light follows the mouse, in the window and on the sheets; whether the mouse has moved there
    helping: bool, pub beside: Option<window::Stand>, led: bool, // the user is led through Spotify's site; how the window stood before; Spotify was opened for the last step
    fields: Vec<ui::Written>, selecting: bool, doubled: Option<Instant>, caret: Option<(Field, Input)>, in_front: bool,
    before: Option<u32>, trial: Option<Cut>, grab: Option<Grab>, pub grip: Option<(f32, f32)>, marked: Option<u32>, ear: Option<listen::Ear>, parts_known: bool, wave_known: bool, trail: Vec<Track>, own: Own,
    below: (usize, usize), over: bool, view: (bool, bool), awake: bool, fade: Option<soft::Fade>, past: Vec<String>, anchor: Option<usize>, held: Option<((f32, f32), Action)>, done: Vec<edit::Done>, pending: Option<edit::Removal>, pulse: Option<Pulse>, looked: Option<(Instant, bool)>, // how much of what can be pressed is not on a sheet; whether only the sheets have to be drawn; which view was seen; whether something moved in the picture before
}

/// What the mouse holds of a cut that is being chosen.
#[derive(Clone, Copy, PartialEq)]
enum Grab { End(bool), New(u32), Click(u32), Look }

/// What is on the turning cover, how large it is, and in which view.
#[derive(Clone, Default, PartialEq)]
struct Disc { faces: [Option<Face>; 3], side: u32, view: (bool, bool), around: Around }

/// What the picture before showed: where it differs from the next one, the change is played.
#[derive(Clone, PartialEq)]
struct Seen { cinema: bool, mini: (bool, bool), theme: Theme, english: bool, page: Page, filled: String, step: (u8, [bool; 4]), start: (bool, bool), song: String, next: String, side: (Side, bool, u8), buttons: (bool, bool, Repeat, bool, bool) }

impl App {
    pub fn new(window: HWND, folder: PathBuf, settings: Settings, store: Store, demo: Option<State>) -> Result<App> {
        let assets = Assets::load(&folder.join("assets/spotify"))?;
        let layers = Layers::create(window, &assets.factory)?;
        let (post, inbox) = Post::new(window);
        let secret = if demo.is_some() { String::new() } else { system::read_secret(&system::name()).unwrap_or_default() };
        let api = Arc::new(WebApi::new(&settings.client, &secret, |s| system::keep_secret(&system::name(), s)));
        let picture = demo.is_some().then(|| Arc::new(std::fs::read(folder.join("assets/demo.png")).unwrap_or_default()));
        let live = demo.is_none();
        let mut state = demo.unwrap_or_default();
        state.mouse = (-1.0, -1.0);
        let device = std::fs::read_to_string(folder.join("soloist/data/.device_id")).unwrap_or_default().trim().to_string();
        let now = Instant::now();
        let mut app = App { spell: None, pair: Default::default(), worn_out: false, thumbs: None, button: unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarButtonCreated")) }, window, hidden: false, helping: false, beside: None, led: false, taskbar: unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) }, assets, layers, theme: Theme { stars: !std::env::args().any(|a| a == "--no-stars"), ..Theme::default() }, state, zoom: ui::ZOOM, dirty: true, inbox, post, files: Pool::new(6, true), net: Pool::new(3, false), writer: Pool::new(1, false), sharing: None, showing: false, row_told: None, rowing: false, row_wait: None, carrying: false, todo: false, ids: HashMap::new(), wanted_file: None, carried: None, elsewhere: None, social: Pool::new(1, false), friends_key: String::new(), told: None, telling: false, watching: None, edits: HashMap::new(), player: Pool::new(1, false), wish: Arc::default(), louder: Arc::default(), left: vec![], checks: Arc::default(), checked: now, sure: None, begun: false, play_when: None, taken: String::new(), agent: crate::web_api::agent(), demo: picture,
            folder, store, settings, api, sound: None, device, active: false, asked: 0, fetched: HashMap::new(), disc: Disc::default(), lights: HashMap::new(), light: None, late: None, unseen: false, side_height: 0.0, page_height: 0.0, bars: None, seen: None, toward: 1.0, backward: false,
            scroll_to: 0.0, side_to: 0.0, frame: now, touched: None, glowing: false, second: 0, pressed: None, drag: None, ours: None, stale: None, next_waits: false, start_uri: None, started: now, begin: 0, ignored: None, last_kept: now, loud: now, full: None, before_mini: None, mute: None, still: None, measured: now, frozen: None, waits: false, resume: None, sets: 0, ready: 0, flow: 0, changing: None, panel: None, discord: Discord::default(), offline: false, gave_up: false, changed: vec![], liked_name: String::new(), liked: None, file: None, file_number: 0, faded: false, glass: Default::default(), gleam: false, fields: vec![], selecting: false, doubled: None, caret: None, in_front: false, before: None, trial: None, grab: None, grip: None, marked: None, ear: None, parts_known: false, wave_known: false, trail: vec![], own: Own::default(),
            below: (0, 0), over: false, view: (false, false), awake: false, fade: None, past: vec![], anchor: None, held: None, done: vec![], pending: None, pulse: None, looked: None };
        app.side_to = app.state.side_scroll;
        let folder = app.store.folder.clone();
        app.writer.run(move || crate::stats::load(&folder));
        if live { app.begin(); }
        #[cfg(feature = "demo")]
        if !live && crate::friends::server().is_some() { app.state.circle = Circle::default(); app.own = app.store.read("own", "files").unwrap_or_default(); app.begin_friends(); }
        #[cfg(feature = "demo")]
        if !live && let Some(file) = std::env::args().skip_while(|a| a != "--hear").nth(1) { app.hear_file(file); }
        app.state.loudness = app.state.now.volume as f32;
        Ok(app)
    }

    fn begin(&mut self) {
        self.read_theme();
        self.own = self.store.read("own", "files").unwrap_or_default();
        self.own_files();
        self.state.cached = self.store.played();
        self.state.people = self.settings.people.clone();
        self.state.columns = self.settings.columns;
        self.begin_friends();
        (self.state.around, self.state.stars_beat) = (self.settings.around, self.settings.stars_beat);
        self.past = self.store.read("lists", "past").unwrap_or_default();
        self.state.places = self.store.read("lists", "places").unwrap_or_default();
        self.state.lyrics_folded = self.settings.folded;
        self.state.now.volume = self.settings.volume;
        self.state.signed_in = self.api.signed_in();
        self.state.inputs.insert(Field::Client, Input::with(&self.settings.client));
        if let Some(me) = self.store.read("lists", "me") { self.state.me = me; }
        if let Some(cards) = self.store.read("lists", "cards") { self.state.cards = cards; self.own_lists(); }
        if let Some(shelves) = self.store.read("lists", "shelves") { self.state.shelves = shelves; }
        if let Some((track, context, ms)) = self.store.read::<(Track, String, u32)>("lists", "last") {
            self.know(&context);
            self.state.now.context = context;
            self.state.now.position = Position { ms, at: 0, moving: false };
            self.set_track(track);
        }
        self.show(self.settings.first_page());
        if self.state.signed_in { self.account(); }
        let post = self.post.clone();
        self.state.setup.autoplay = self.settings.autoplay;
        self.sound = Some(Sound::start(self.folder.join("soloist"), self.settings.sound(), move |heard| post.send(Event::Sound(heard))));
        self.state.no_key = !crate::soloist::has_key(&self.folder.join("soloist"));
        self.state.first = self.state.no_key;
        self.state.hello = self.state.first.then_some(0.0);
        if self.state.first { self.listen(); }
        self.state.guest = self.settings.guest;
        self.panel = Panel::new(self.window, &self.post).ok();
        if !crate::setup::own(&self.folder) { let post = self.post.clone(); crate::update::watch(self.folder.clone(), move || post.send(Event::Update)); }
        let post = self.post.clone();
        system::watch(&self.folder.join("themes"), move || post.send(Event::Themes));
    }

    pub fn scale(&self) -> f32 { self.zoom * unsafe { GetDpiForWindow(self.window) } as f32 / 96.0 }

    // ---------- the picture ----------

    /// Fits the sky, and after a change of the size the interface, to the window.
    pub fn place(&mut self) -> Result<()> {
        if self.folded() { return Ok(()); }
        let t = &self.theme;
        self.layers.sky.place(&self.layers.composition, self.window, t.sky_top, t.sky_bottom, t.stars)?;
        let size = window::client_size(self.window);
        let units = (size.0 as f32 / self.scale(), size.1 as f32 / self.scale());
        if size.0 > 0 && (std::mem::take(&mut self.unseen) || units != (self.state.width, self.state.height)) {
            (self.state.width, self.state.height) = units;
            self.draw()?;
        }
        self.layers.commit()
    }

    /// Tells the media keys and the card in Windows what plays, and Discord.
    pub fn on_taskbar(&mut self) { self.thumbs = None; if self.state.install.is_none() { self.thumbs = crate::thumbs::Thumbs::new(self.window, self.state.now.playing).ok(); } }
    pub fn tell_windows(&mut self) {
        if let Some(thumbs) = &mut self.thumbs { thumbs.show(self.window, self.state.now.playing); }
        if self.demo.is_none() {
            let here = self.follows() && self.settings.discord_all || self.file.is_some();
            match &self.elsewhere { Some(far) if !(here && self.state.now.playing) => self.discord.show(far, true, &self.api), _ => self.discord.show(&self.state.now, here, &self.api) }
        }
        self.tell_friends();
        self.tell_row();
        self.tell_tray();
        let Some(panel) = &mut self.panel else { return };
        let (store, now) = (&self.store, &self.state.now);
        let has = now.track.as_ref().is_some_and(|t| self.disc.faces[1].as_ref().is_some_and(|f| f.picture == t.cover_large)); // it is on the disc, so it is on the disk
        let _ = panel.show(now, self.active || self.file.is_some() || self.start_uri.is_some() || !now.playing, |address| store.bytes("pictures", address), has);
    }

    /// Whether the window is put away, or only a button on the taskbar. Windows makes it 160 pixels wide then, where nothing has room.
    fn folded(&self) -> bool { self.hidden || unsafe { IsIconic(self.window).as_bool() } }

    pub fn draw(&mut self) -> Result<()> {
        if self.folded() {
            // the picture is drawn when the window comes back; only the cover is kept ready, for the card of Windows too
            (self.dirty, self.unseen) = (false, true);
            return if self.state.width > 0.0 { self.turn() } else { Ok(()) };
        }
        let result = self.draw_once();
        if result.is_err() {
            // the graphics driver has restarted: the pictures were in its memory
            system::log(&format!("drawing: {result:?}"));
            #[cfg(feature = "demo")]
            eprintln!("drawing: {result:?}"); // for tools/check.py
            self.assets.pictures.borrow_mut().clear();
            (self.disc, self.seen) = (Disc::default(), None);
            self.layers.renew(self.window, &self.assets.factory)?;
            let t = &self.theme;
            self.layers.sky.place(&self.layers.composition, self.window, t.sky_top, t.sky_bottom, t.stars)?;
            return self.draw_once();
        }
        result
    }

    fn draw_once(&mut self) -> Result<()> {
        self.dirty = false;
        if self.help() { let _ = self.place(); return Ok(()); }
        self.watch_caret();
        self.state.now_ms = sky::now_ms() as u64;
        self.words()?;
        let size = window::client_size(self.window);
        let (scale, mut drawn) = (self.scale(), None);
        let panes: Vec<RECT> = ui::panes(&self.state).iter().map(|p| pixels(*p, scale)).collect();
        let shifts = self.shifts();
        let layers = &mut self.layers;
        layers.stage.draw(&layers.composition, size, &panes, &shifts, |context| if let Ok(d) = Draw::new(context, &self.assets, scale) { drawn = Some(ui::draw(&self.state, &d, &self.theme)); d.finish(); })?;
        if let Some(drawn) = drawn { self.take_in(drawn)?; }
        self.sheets()?;
        self.run()?;
        self.needle()?;
        self.over = false;
        self.light_up(); // something else may have come under the mouse
        self.fetch();
        self.turn()?;
        self.light()?;
        unsafe { SetTimer(Some(self.window), FADED, 120, None); }
        self.layers.commit()
    }

    /// Keeps what a picture tells about itself.
    fn take_in(&mut self, drawn: ui::Drawn) -> Result<()> {
        self.below = (drawn.hits.len(), drawn.fields.len());
        self.state.hits = drawn.hits;
        (self.side_height, self.page_height, self.bars) = (drawn.side_height, drawn.page_height, drawn.bars);
        self.fields = drawn.fields;
        self.glass[0] = drawn.glass;
        let scale = self.scale();
        let bars = self.bars.map(|((x, y), seen)| ((x * scale, y * scale), pixels(seen, scale)));
        self.layers.jumpers.show(&self.layers.composition, bars, scale)
    }

    /// Draws a part of the interface anew, at once.
    fn draw_part(&mut self, part: Rect) -> Result<()> {
        let (scale, mut drawn) = (self.scale(), None);
        self.layers.stage.draw_part(pixels(part, scale), |context| if let Ok(mut d) = Draw::new(context, &self.assets, scale) { d.only(part); drawn = Some(ui::draw(&self.state, &d, &self.theme)); d.finish(); })?;
        if let Some(drawn) = drawn {
            let sheets = (self.state.hits.split_off(self.below.0), self.fields.split_off(self.below.1));
            self.take_in(drawn)?;
            self.state.hits.extend(sheets.0);
            self.fields.extend(sheets.1);
        }
        Ok(())
    }

    /// The menu, the dialogs and the message, each on a sheet of its own.
    fn sheets(&mut self) -> Result<()> {
        let scale = self.scale();
        let size = window::client_size(self.window);
        self.glass[1].clear();
        for n in 0..ui::SHEETS {
            let open = ui::sheet_area(&self.state, &self.assets, n);
            // a menu grows from the place that was pressed, everything else from its middle
            let from = open.map_or((0.0, 0.0), |(area, _)| if n == ui::MENU { self.state.menu.as_ref().map_or(area.center(), |m| (m.at.0.clamp(area.x, area.right()), m.at.1.clamp(area.y, area.bottom()))) } else { area.center() });
            let mut drawn = None;
            let layers = &mut self.layers;
            layers.stage.sheet(&layers.composition, n, open.map(|o| pixels(o.0, scale)), (from.0 * scale, from.1 * scale), open.filter(|o| o.1).map(|_| size), |context| if let Ok(d) = Draw::new(context, &self.assets, scale) { drawn = Some(ui::sheet(&self.state, &d, &self.theme, n)); d.finish(); })?;
            if let Some(drawn) = drawn { self.state.hits.extend(drawn.hits); self.fields.extend(drawn.fields); self.glass[1].extend(drawn.glass); }
        }
        Ok(())
    }

    /// Where the song is, for everything that Windows moves.
    fn clock(&self) -> Clock {
        let now = &self.state.now.position;
        if !now.moving { return Clock::Stands { at: self.state.position() }; }
        Clock::Runs { zero: motion::now() - (now.ms as f64 + sky::now_ms() - now.at as f64).max(0.0) / 1000.0 }
    }

    /// Lets the bar of the song and its seconds go on with the sound. True if something is new.
    fn run(&mut self) -> Result<bool> {
        let (bar, clock, scale, s) = (Action::Slide(Bar::Progress), self.clock(), self.scale(), &self.state);
        let Layers { composition, course, digits, .. } = &mut self.layers;
        if s.now.track.is_none() || !s.hits.iter().any(|h| h.1 == bar) { course.hide()?; digits.hide()?; return Ok(true); }
        let (area, on, length, held) = (player::progress(s), ui::on(s, &bar), s.length(), self.drag == Some(Bar::Progress));
        let look = (area, on, scale, [self.theme.text.into(), self.theme.button.into()], s.parts.marks.clone(), s.cuts.clone(), s.cutter.as_ref().filter(|c| !c.open).map(|c| (c.from, c.to)), length);
        let (place, high) = (pixels(area.grow(8.0), scale), ui::cut::swollen(s, area));
        let (top, bottom, side) = ((high.y * scale).round(), (high.bottom() * scale).round(), (14.0 * scale).ceil());
        let draw = |context: &_, paint: &dyn Fn(&Draw)| if let Ok(d) = Draw::new(context, &self.assets, scale) { paint(&d); d.finish(); };
        course.paint(composition, look, place, (top, bottom, (bottom - top) / 2.0), (side as i32, side as i32), (0.0, 0.0), |c| draw(c, &|d| ui::filled(s, d, &self.theme)), |c| draw(c, &|d| crate::course::knob(d, side / scale, on)))?;
        let line = (area.x * scale, area.right() * scale);
        let mut new = course.run(composition, clock, (0.0, length as f32), line, length as f32, place.left as f32, 0.0, if held { 0.0 } else { 0.4 })?;
        // a second that begins before the next look at the clock is told already now
        let at = clock.ms().max(0.0) as u32;
        let wait = 1000 - at % 1000;
        let soon = matches!(clock, Clock::Runs { .. }) && wait < 190 && at + wait <= length;
        let (right, top) = player::seconds(area);
        if s.strip { digits.hide()?; } else { new |= digits.show(composition, &self.assets, &crate::model::clock(if soon { at + wait } else { at.min(length) }), right, top, self.theme.subtext.into(), scale, if soon { wait as f32 / 1000.0 } else { 0.0 }, !held)?; }
        let view = (s.cinema, s.mini);
        if std::mem::replace(&mut self.view, view) != view { for part in [&course.root, &digits.root] { motion::fade(part, &motion::ease(composition, 0.0, 1.0, 0.4, 0.3)?)?; } }
        Ok(new)
    }

    /// What runs over the picture of the song in the window of a cut.
    fn needle(&mut self) -> Result<()> {
        let (clock, scale) = (self.clock(), self.scale());
        let Layers { composition, stage, needle, .. } = &mut self.layers;
        let Some((cutter, (sheet, corner))) = self.state.cutter.as_ref().filter(|c| c.open).zip(stage.lying(ui::CUT)) else { *needle = None; return Ok(()) };
        let wave = ui::cut::wave(&self.state);
        let place = pixels(wave.grow(6.0), scale);
        if needle.as_ref().is_none_or(|n| n.on != sheet) {
            let course = Course::create(composition)?;
            let edge = |x: f32, by: f32| (x * scale).round() + by;
            unsafe {
                course.root.SetClip2(&D2D_RECT_F { left: edge(wave.x, -1.0) - corner.0, top: place.top as f32 - corner.1, right: edge(wave.right(), 1.0) - corner.0, bottom: place.bottom as f32 - corner.1 })?;
                sheet.AddVisual(&course.root, false, None)?;
            }
            *needle = Some(Needle { on: sheet, course, drawn: 0, view: cutter.view });
        }
        let Some(needle) = needle else { return Ok(()) };
        needle.drawn += 1;
        let draw = |context: &_, paint: &dyn Fn(&Draw)| if let Ok(d) = Draw::new(context, &self.assets, scale) { paint(&d); d.finish(); };
        let head = ((4.0 * scale).ceil(), ((wave.h + 6.0) * scale).ceil());
        needle.course.paint(composition, needle.drawn, place, (place.top as f32, place.bottom as f32, 0.0), (head.0 as i32, head.1 as i32), corner,
            |c| draw(c, &|d| ui::heard(&self.state, d, &self.theme)), |c| draw(c, &|d| crate::course::needle(d, head.0 / scale, head.1 / scale)))?;
        let time = if std::mem::replace(&mut needle.view, cutter.view) == cutter.view { 0.3 } else { 0.0 };
        needle.course.run(composition, clock, cutter.view, (wave.x * scale, wave.right() * scale), self.state.length() as f32, place.left as f32, corner.0, time)?;
        Ok(())
    }

    /// Draws only what lies on sheets.
    fn draw_sheets(&mut self) -> Result<()> {
        self.over = false;
        self.state.hits.truncate(self.below.0);
        self.fields.truncate(self.below.1);
        self.sheets()?;
        self.needle()
    }

    /// Which parts of the window show something else than in the picture before, and how they change.
    fn shifts(&mut self) -> Vec<(usize, Shift)> {
        let s = &self.state;
        let filled = match &s.page { Page::List(uri) => format!("{} {:?} {:?}", s.lists.contains_key(uri), s.order, s.columns), Page::Home => format!("{} {} {} {} {} {}", s.circle.songs(), s.cards.is_empty(), s.recent.is_empty(), s.shelves.heard.len(), s.shelves.artists.len(), s.shelves.albums.len()), Page::Search => s.found.words.clone(), Page::Artist(uri) => s.artists.contains_key(uri).to_string(), Page::Setup => format!("{:?} {}", s.setup.tab, s.setup.paint.is_some()), Page::Profile => format!("{} {} {} {} {}", s.span, s.tops[s.span].is_some(), s.circle.on, s.circle.code.is_empty(), s.circle.songs()) };
        let words = match s.lyrics { _ if s.takes() => 9, Lyrics::None => 0, Lyrics::Loading => 1, Lyrics::Missing => 2, _ => 3 };
        let new = Seen { cinema: s.cinema, mini: (s.mini, s.strip), theme: self.theme.clone(), english: crate::words::english(), page: s.page.clone(), filled, step: s.step(), start: (s.starting(), s.hello.is_some()), song: s.now.track.as_ref().map_or(String::new(), |t| t.uri.clone()), next: s.next.as_ref().map_or(String::new(), |t| t.uri.clone()),
            side: (s.side, s.lyrics_folded, words), buttons: (s.now.playing, s.now.shuffle, s.now.repeat, s.now.saved, s.now.volume == 0) };
        let back = if std::mem::take(&mut self.backward) { -1.0 } else { 1.0 };
        let Some(old) = self.seen.replace(new.clone()) else { return vec![] };
        if old == new || old.mini != new.mini { return vec![]; }
        let px = |units: f32| (units * self.scale()).round();
        let fade = |time| Shift { time, still: true, ..Default::default() };
        if old.cinema != new.cinema { return vec![(0, Shift { time: 0.4, ..Default::default() })]; }
        if old.start.0 != new.start.0 { return vec![(0, Shift { time: 0.6, ..Default::default() }), (1, Shift { time: 0.6, ..Default::default() })]; }
        if old.start.1 != new.start.1 { return vec![(1, Shift { into: (0.0, px(18.0)), time: 0.7, ..Default::default() })]; }
        if old.theme != new.theme || old.english != new.english { let time = if old.theme != new.theme { crate::sky_layer::CHANGE } else { 0.4 }; return (0..7).map(|n| (n, fade(time))).collect(); }
        let next_step = Shift { out: (px(-46.0), 0.0), into: (px(64.0), 0.0), time: 0.42, still: false };
        if new.start.0 { return if old.step.0 != new.step.0 { vec![(1, next_step)] } else if old.step != new.step { vec![(1, fade(0.3))] } else { vec![] }; } // nothing else is on the screen
        let mut shifts = Vec::new();
        if old.page != new.page { shifts.extend([(1, Shift { out: (px(-46.0 * back), 0.0), into: (px(64.0 * back), 0.0), time: 0.42, still: false }), (0, fade(0.25))]); }
        else if old.step.0 != new.step.0 { shifts.push((1, next_step)); }
        else if old.filled != new.filled || old.song != new.song { shifts.push((1, fade(0.28))); }
        let song = Shift { out: (px(-70.0 * self.toward), 0.0), into: (px(70.0 * self.toward), 0.0), time: 0.6, still: false };
        if old.song != new.song { shifts.push((3, song)); }
        if old.buttons != new.buttons || old.side.0 != new.side.0 || old.song != new.song { shifts.push((4, fade(0.2))); }
        if old.side.0 != new.side.0 || old.side.1 != new.side.1 { shifts.push((5, Shift { out: (0.0, px(10.0)), into: (0.0, px(22.0)), time: 0.34, still: false })); }
        else if old.side.2 != new.side.2 { shifts.push((5, fade(0.25))); }
        if old.next != new.next || old.side.0 != new.side.0 { shifts.push((6, song)); }
        shifts
    }

    /// Takes away what has finished its movement.
    pub fn faded(&mut self) {
        let moving = matches!(self.layers.sweep(), Ok(true));
        let _ = self.layers.commit();
        if !moving { unsafe { let _ = KillTimer(Some(self.window), FADED); } self.layers.trim(); }
    }

    /// Shows the lyrics where the song is. Windows moves them; this is only needed when another line begins or the song jumps.
    pub fn words(&mut self) -> Result<()> {
        unsafe { let _ = KillTimer(Some(self.window), SING); }
        let s = &self.state;
        let layers = &mut self.layers;
        let seen = !s.strip && !s.starting() && (s.cinema || s.side == Side::Lyrics && !s.lyrics_folded && s.signed_in && !s.takes()) && matches!(s.lyrics, Lyrics::Timed(_) | Lyrics::Plain(_)) && s.width > 0.0;
        let Some(track) = s.now.track.as_ref().filter(|_| seen) else { self.state.words_high = 0.0; return layers.verses.hide(&layers.composition, 0.2) };
        let scale = self.zoom * unsafe { GetDpiForWindow(self.window) } as f32 / 96.0;
        let mut look = if s.cinema { ui::cinema::look(s, scale) } else { ui::side::look(s, &self.theme, scale) };
        if let Lyrics::Plain(_) = s.lyrics { look.dim = if s.cinema { 0.85 } else { 0.7 }; }
        let at = s.now.position.ms as f64 + if s.now.position.moving { sky::now_ms() - s.now.position.at as f64 } else { 0.0 };
        let clock = if s.now.position.moving { Clock::Runs { zero: motion::now() - (at - s.shift as f64) / 1000.0 } } else { Clock::Stands { at: s.position().saturating_add_signed(-s.shift) } };
        let free = self.touched.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
        let new = !layers.verses.shows(&track.uri, look, &s.lyrics, &s.under) && {
            // lyrics without times stand still: they never begin
            let plain: Vec<Line>;
            let lines = match &s.lyrics { Lyrics::Timed(lines) => lines, Lyrics::Plain(words) => { plain = words.iter().map(|w| Line { from: u32::MAX, to: u32::MAX, words: vec![(u32::MAX, w.clone())] }).collect(); &plain } _ => return Ok(()) };
            layers.verses.show(&layers.composition, &self.assets, &track.uri, lines, &s.under, look, clock)?;
            true
        };
        let (scroll, next) = layers.verses.follow(&layers.composition, &self.assets, clock, free, new)?;
        self.state.words_high = layers.verses.end().unwrap_or(0.0) + look.area.h;
        if self.drag != Some(Bar::Side) { (self.state.side_scroll, self.side_to) = (scroll, scroll); }
        if let Some(ms) = next { unsafe { SetTimer(Some(self.window), SING, ms.max(1.0).ceil() as u32, None); } }
        Ok(())
    }

    /// Whether the lyrics are there to be scrolled.
    fn reading(&self) -> bool { self.layers.verses.end().is_some() }

    /// Another line begins.
    pub fn sing(&mut self) {
        self.state.now_ms = sky::now_ms() as u64;
        let _ = self.words();
        let _ = self.layers.commit();
        unsafe { SetTimer(Some(self.window), FADED, 1200, None); }
    }

    /// Lets what is under the mouse light up, and what it has left go dark.
    fn light_up(&mut self) {
        let under = ui::under(&self.state);
        for action in &under { if !self.state.hover.iter().any(|h| h.0 == *action) { self.state.hover.push((action.clone(), 0.0)); } }
        let glowing = self.state.hover.iter().any(|h| h.1 != under.contains(&h.0) as u8 as f32);
        if glowing && !self.glowing { self.frame = Instant::now(); }
        self.glowing = glowing;
    }

    fn side_end(&self) -> f32 { if let Some(end) = self.layers.verses.end() { return end; } (self.side_height - (self.state.height - 502.0)).max(0.0) }
    fn page_end(&self) -> f32 { (self.page_height - ui::page_area(&self.state).h).max(0.0) }

    pub fn moving(&self) -> bool { self.state.hello.is_some() || self.pushing() != 0.0 || self.scroll_to != self.state.scroll || self.side_to != self.state.side_scroll || self.glowing || self.gleam || self.over || self.state.gap.is_some() || self.state.loudness != self.state.now.volume as f32 || self.state.cutter.as_ref().is_some_and(|c| c.open && !c.still()) }

    /// One picture of what this program moves itself: the scrolling of a page, and the light under the mouse.
    pub fn step(&mut self) {
        let time = if self.awake { self.frame.elapsed().as_secs_f32().min(0.05) } else { 0.004 }; // the first picture after a rest
        self.frame = Instant::now();
        self.state.now_ms = sky::now_ms() as u64;
        if let Some(at) = &mut self.state.hello { *at += time; self.dirty = true; }
        self.state.hello.take_if(|at| *at >= ui::hello::END);
        let part = 1.0 - (-time / 0.07).exp();
        let ends = (self.page_end(), self.side_end());
        let old = (self.state.scroll, self.state.side_scroll);
        let away = ui::front::away(&self.state);
        let mate = ui::front::mate(&self.state).map(|f| f.id.clone());
        let push = self.pushing() * time;
        if push != 0.0 { self.scroll_to += push; }
        for (at, to, end) in [(&mut self.state.scroll, &mut self.scroll_to, ends.0), (&mut self.state.side_scroll, &mut self.side_to, ends.1)] {
            *to = to.clamp(0.0, end);
            *at = if (*to - *at).abs() < 0.3 { *to } else { *at + (*to - *at) * part };
        }
        self.over |= ui::front::away(&self.state) != away;
        let under = ui::under(&self.state);
        let mut parts: Vec<Rect> = Vec::new();
        for (action, light) in &mut self.state.hover {
            let to = under.contains(action) as u8 as f32;
            if *light == to { continue; }
            *light = if to > *light { (*light + time / 0.11).min(1.0) } else { (*light - time / 0.2).max(0.0) };
            for (n, hit) in self.state.hits.iter().enumerate().filter(|h| h.1.1 == *action) {
                if n >= self.below.0 { self.over = true; continue; }
                parts.push(hit.0.grow(9.0));
                // what a button lies on is lit by it too: a tile, a row
                parts.extend(self.state.hits[..n].iter().filter(|under| { let both = under.0.cut(hit.0); both.w > 0.0 && both.h > 0.0 }).map(|under| under.0.grow(9.0)));
            }
        }
        self.over |= ui::front::mate(&self.state).map(|f| &f.id) != mate.as_ref();
        if std::mem::take(&mut self.gleam) {
            let (x, y) = self.state.mouse;
            if self.glass[1].iter().any(|g| g.holds(x, y)) { self.over = true; }
            else { for part in self.glass[0].iter().filter(|g| g.holds(x, y)).map(|g| g.grow(3.0)) { if !parts.iter().any(|p| p.cut(part) == part) { parts.push(part); } } }
        }
        let volume = self.state.now.volume as f32;
        if self.state.loudness != volume {
            let far = volume - self.state.loudness;
            self.state.loudness = if far.abs() < 0.3 || self.drag == Some(Bar::Volume) { volume } else { self.state.loudness + far * part };
            parts.push(player::volume(&self.state).grow(9.0));
        }
        if let Some(cutter) = self.state.cutter.as_mut().filter(|c| c.open && !c.still()) { cutter.glide(time); self.over = true; }
        let closes = self.state.gap.is_some();
        if let Some(gap) = &mut self.state.gap { gap.1 += time; }
        self.state.gap.take_if(|g| ui::playlist::closed(g.1));
        let page = if self.state.scroll != old.0 || closes { Some(ui::panes(&self.state)[1]) } else { None };
        let side = if self.state.side_scroll != old.1 { let p = ui::panes(&self.state); Some(rect(p[5].x, p[5].y, p[5].w, self.state.height - p[5].y)) } else { None };
        if self.dirty { let _ = self.draw(); }
        else {
            let large: Vec<Rect> = page.into_iter().chain(side).collect();
            parts.retain(|p| !large.iter().any(|l| p.cut(*l) == *p));
            for part in large.into_iter().chain(parts) { if self.draw_part(part).is_err() { self.dirty = true; } }
            if self.over && self.draw_sheets().is_err() { self.dirty = true; }
            let _ = self.run();
            self.light_up();
            self.fetch();
            let _ = self.layers.commit();
        }
        let under = ui::under(&self.state);
        self.state.hover.retain(|h| h.1 > 0.0 || under.contains(&h.0));
        self.light_up();
        self.awake = self.moving();
    }

    /// Asks for the pictures that were missing.
    fn fetch(&self) {
        for key in self.assets.wanted.borrow_mut().drain(..) {
            let (post, demo, agent, store) = (self.post.clone(), self.demo.clone(), self.agent.clone(), self.store.clone());
            self.files.run(move || {
                let pixels = if let (Some(piece), Some(file)) = (key.0.strip_prefix("demo:"), demo) {
                    let n: Vec<i32> = piece.split(',').filter_map(|n| n.parse().ok()).collect();
                    <[i32; 4]>::try_from(n).ok().and_then(|n| crate::pictures::cut(&file, n, key.1, key.2).ok())
                } else {
                    picture(&agent, &store, &key.0).and_then(|bytes| crate::pictures::decode(&bytes, key.1, key.2).ok())
                };
                post.send(Event::Picture(key, pixels));
            });
        }
    }

    /// Puts the covers on their discs and lets them roll on when another song comes. Windows moves them.
    fn turn(&mut self) -> Result<()> {
        let ((x, y), radius) = player::cover(&self.state);
        let scale = self.scale();
        let size = (radius * 2.0 * scale).round() as u32;
        let ring = (size as f32 / 2.0 * crate::draw::AURA).ceil() as u32; // the light around the cover
        // they are seen in the right column, or in the left part of the large view
        let (panes, cinema) = (ui::panes(&self.state), self.state.cinema);
        let way = if cinema { rect(0.0, 0.0, panes[0].w.min(panes[4].w), self.state.height) } else { rect(panes[2].x, 0.0, panes[2].w, panes[2].bottom() + 40.0) }; // the light reaches behind the title
        let edge = (x - way.x).min(way.right() - x) * scale; // from the middle to the side of the column
        let seat = Seat { center: (x * scale, y * scale), gap: if cinema { way.w / 2.0 * scale } else { edge * 0.86 }, radius: size as f32 / 2.0, side: size + 2 * ring, alone: cinema || self.state.strip };
        let playing = self.state.now.playing && (self.demo.is_none() || self.state.now.position.moving);
        let face = |t: Option<&Track>| t.map(|t| Face { song: t.uri.clone(), picture: if t.cover_large.is_empty() { t.cover.clone() } else { t.cover_large.clone() } });
        let now = face(self.state.now.track.as_ref().filter(|_| !self.state.starting()));
        let beside = |t: &Option<Track>| face(t.as_ref().filter(|_| now.is_some() && !cinema && !self.state.strip));
        let mut faces = [beside(&self.state.prev), now.clone(), beside(&self.state.next)];
        // covers that were asked for while the user hurried through the songs, and are not needed any more
        self.assets.pictures.borrow_mut().retain(|key, entry| entry.1 < u64::MAX / 2 || faces.iter().flatten().any(|f| f.picture == key.0) && [size, backdrop::SIDE].contains(&key.1));
        let late = self.late.as_ref().is_some_and(|l| now.as_ref().is_some_and(|f| f.picture == l.0) && l.1.elapsed() >= PATIENCE);
        let found = covers(&self.assets.pictures, &self.assets.wanted, &mut faces, size, late, |face| self.layers.wheel.has(face, seat.side));
        self.fetch();
        let Some(found) = found else {
            let picture = now.map(|f| f.picture).unwrap_or_default();
            if self.late.as_ref().is_none_or(|l| l.0 != picture) {
                self.late = Some((picture, Instant::now()));
                unsafe { SetTimer(Some(self.window), COVER, PATIENCE.as_millis() as u32 + 30, None); }
            }
            return self.ring();
        };
        if !late { self.late = None; }
        // the light has the colour of the cover: it is kept as long as the cover is on a disc
        for (face, pixels) in &found { if let Some(color) = crate::pictures::light(pixels) { self.lights.insert(face.picture.clone(), color); } }
        self.lights.retain(|picture, _| faces.iter().flatten().any(|f| f.picture == *picture));
        self.light = faces[1].as_ref().and_then(|f| self.lights.get(&f.picture).copied());
        self.ring()?;
        let new = Disc { faces, side: seat.side, view: (cinema, self.state.mini), around: self.state.around };
        let Layers { composition, wheel, .. } = &mut self.layers;
        wheel.beats = self.state.around == Around::Glow && (self.active || self.file.is_some() || self.demo.is_some()); // the sound of another device is not heard here
        if self.disc == new {
            if wheel.keep(composition, seat, playing)? { wheel.frame(Some(pixels(way, scale)))?; }
            return Ok(());
        }
        let light = if cinema { crate::draw::WHITE } else { Color::from(self.theme.text).fade(0.4) };
        let mut skins = vec![];
        for face in new.faces.iter().flatten() {
            if wheel.has(face, seat.side) || skins.iter().any(|s: &(Face, _)| s.0 == *face) { continue; }
            let bytes = found.iter().find(|f| f.0 == *face).map(|f| f.1.as_slice()).filter(|b| !b.is_empty());
            let light = self.lights.get(&face.picture).copied().unwrap_or(light);
            let fade = (!cinema).then(|| (-0.4 * seat.radius, (edge - seat.gap) / stage::SMALL));
            skins.push((face.clone(), window::disc(composition, &self.assets, scale, size, ring, bytes, light, self.theme.card.into(), fade, self.state.around != Around::Ring)?));
        }
        let song = |d: &Disc| d.faces[1].as_ref().map(|f| f.song.clone());
        let (same, first, view) = (song(&self.disc) == song(&new), song(&self.disc).is_none(), self.disc.side != new.side || self.disc.view != new.view || self.disc.around != new.around);
        let toward = if same || first || view { 0 } else { std::mem::replace(&mut self.toward, 1.0) as i32 };
        wheel.frame(if view { None } else { Some(pixels(way, scale)) })?;
        wheel.put(composition, &new.faces, &mut skins, seat, toward, playing)?;
        self.disc = new;
        Ok(())
    }

    /// The ring around the cover: its place, and whether it has to listen.
    fn ring(&mut self) -> Result<()> {
        let (s, scale) = (&self.state, self.scale());
        let ((x, y), radius) = player::seat(s);
        let color = self.light.filter(|_| s.around == Around::Glow).unwrap_or(pulse::color(s.around, s.cinema, &self.theme).fade(if s.around == Around::Glow && !s.cinema { 0.4 } else { 1.0 }));
        let place = (s.around != Around::None && s.now.track.is_some() && !s.starting()).then(|| pulse::Place { center: (x * scale, y * scale), radius: radius * scale, color, around: s.around });
        self.layers.ring.put(&self.layers.composition, &self.layers.dxgi, place)?;
        self.watch_beat();
        Ok(())
    }

    /// The music is only listened to while the ring moves and somebody can see it.
    fn watch_beat(&mut self) {
        let s = &self.state;
        let plays = (s.around != Around::None || s.stars_beat && self.theme.stars) && s.now.playing && (self.active && self.start_uri.is_none() || self.file.is_some() || self.demo.is_some() && s.now.position.moving);
        if !plays && self.pulse.is_none() { return; }
        // whether another window lies over the cover is asked twice a second
        if self.looked.is_none_or(|l| l.0.elapsed().as_millis() > 500) { self.looked = Some((Instant::now(), self.in_sight())); }
        let on = plays && self.looked.is_some_and(|l| l.1);
        if on && self.pulse.is_none() { self.pulse = Pulse::new(self.window, self.demo.is_some()); }
        if let Some(pulse) = &self.pulse { pulse.tell(on, if self.demo.is_some() { 1.0 } else { crate::disk::loudness(self.state.now.volume) as f32 }, self.state.now.volume as f32 / 100.0); }
    }

    /// Spotify can fail to send the music. In the beginning of a song Soloist says that it waits, later it goes on counting in silence.
    fn watch_sound(&mut self) {
        let here = self.state.now.playing && (self.active || self.demo.is_some()) && self.state.away.is_none() && self.file.is_none() && self.fade.is_none() && self.state.now.volume > 0;
        if !here { return self.sounds(); }
        if self.measured.elapsed() < Duration::from_secs(1) { return; }
        self.measured = Instant::now();
        let position = self.state.now.position;
        self.frozen.take_if(|f| f.1 != position); // another song or another moment of it
        let silent = !position.moving && self.frozen.is_none() || !self.settings.exclusive && crate::listen::loud() == Some(0.0); // alone on the device it is not seen in the mixer
        if !silent {
            if let Some((counted, _)) = self.frozen { self.state.now.position = counted; } // Soloist has counted on
            return self.sounds();
        }
        let since = self.still.get_or_insert_with(Instant::now).elapsed();
        if since < if position.moving { DRY } else { DRY / 2 } { return; }
        if position.moving {
            // back to where the sound broke off
            let ms = self.state.position().saturating_sub(since.as_millis() as u32).max(position.ms);
            self.state.now.position = Position { ms, at: 0, moving: false };
            self.frozen = Some((position, self.state.now.position));
        }
        if std::mem::replace(&mut self.waits, true) { return; }
        self.say(waits());
        unsafe { let _ = KillTimer(Some(self.window), MESSAGE); } // it stays as long as this lasts
    }

    fn sounds(&mut self) {
        (self.still, self.frozen) = (None, None);
        if std::mem::take(&mut self.waits) && self.state.message == waits() { self.hush(); }
    }

    /// Whether the cover is not behind another window.
    fn in_sight(&self) -> bool {
        let ((x, y), radius) = player::seat(&self.state);
        let scale = self.scale();
        unsafe {
            !self.folded() && (self.demo.is_some() || [(0.0, 0.0), (0.7, 0.7), (-0.7, -0.7)].iter().any(|(by_x, by_y)| {
                let mut at = POINT { x: ((x + by_x * radius) * scale) as i32, y: ((y + by_y * radius) * scale) as i32 };
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.window, &mut at);
                GetAncestor(WindowFromPoint(at), GA_ROOT) == self.window
            }))
        }
    }

    /// The music sounds different now: the ring and the stars show it.
    pub fn beat(&mut self) {
        let Some(pulse) = &self.pulse else { return };
        let beat = pulse.take();
        let layers = &mut self.layers;
        let _ = layers.ring.show(beat);
        let _ = layers.sky.beat(if self.state.stars_beat { beat.bass } else { 0.0 });
        let _ = layers.commit();
    }

    /// Shows the living background behind the large lyrics.
    fn light(&mut self) -> Result<()> {
        if !self.state.cinema { return self.layers.backdrop.hide(&self.layers.composition); }
        let size = window::client_size(self.window);
        let address = self.state.now.track.as_ref().map(|t| t.cover_large.clone()).unwrap_or_default();
        if self.layers.backdrop.shows(&address, size) { return Ok(()); }
        let layers = &mut self.layers;
        if layers.backdrop.shows_picture(&address) { return layers.backdrop.show(&layers.composition, &address, None, size); }
        if address.is_empty() { return layers.backdrop.show(&layers.composition, "", Some(&[40; (backdrop::SIDE * backdrop::SIDE * 4) as usize]), size); }
        let key = (address.clone(), backdrop::SIDE, backdrop::SIDE);
        let mut pictures = self.assets.pictures.borrow_mut();
        match pictures.get(&key) {
            None => { pictures.insert(key.clone(), (Picture::Asked, u64::MAX / 2)); self.assets.wanted.borrow_mut().push(key); drop(pictures); self.fetch(); }
            Some((Picture::Pixels(pixels), _)) => { layers.backdrop.show(&layers.composition, &address, Some(pixels), size)?; pictures.remove(&key); }
            Some((Picture::Missing, _)) => { layers.backdrop.show(&layers.composition, &address, Some(&[40; (backdrop::SIDE * backdrop::SIDE * 4) as usize]), size)?; pictures.remove(&key); }
            _ => {}
        }
        Ok(())
    }

    fn read_theme(&mut self) {
        if self.state.setup.paint.is_some() { return; } // it is seen while it is painted
        let name = self.settings.theme.clone();
        match std::fs::read_to_string(self.folder.join("themes").join(format!("{name}.ini"))).map_err(|_| tr!("файла нет", "file not found").to_string()).and_then(|t| Theme::parse(&t)) {
            Ok(theme) if theme != self.theme => { self.theme = theme; self.dirty = true; let _ = self.place(); }
            Ok(_) => {}
            Err(error) => self.say(&trf!("Тема «{name}»: {error}", "Theme \"{name}\": {error}")),
        }
    }

    /// The eighth of a second while music plays: the clock, the sung line, the jumping bars.
    pub fn tick(&mut self) {
        self.state.now_ms = sky::now_ms() as u64;
        let at = self.state.position();
        if self.folded() {} // nobody sees it
        else if self.state.busy { self.dirty = true; }
        else if !self.dirty {
            // what was heard meanwhile comes into the picture of the song
            self.over |= at / 1000 != self.second && self.state.cutter.is_some();
            if matches!(self.run(), Ok(true)) { let _ = self.layers.commit(); }
        }
        self.second = at / 1000;
        self.watch_beat();
        self.watch_sound();
        // Spotify plays another song than the one that was asked for: then that one is shown
        if self.start_uri.is_some() && self.started.elapsed() > Duration::from_secs(10) && let Some(heard) = self.ignored.take() {
            self.start_uri = None;
            if let Some(track) = &self.state.now.track { let words = trf!("Spotify не даёт включить «{}»", "Spotify doesn't let \"{}\" play", track.name); self.say(&words); }
            self.heard(Heard::Playback(heard));
        }
        let Some(track) = self.state.now.track.clone() else { return };
        self.hear(&track);
        self.count(&track, at);
        self.keep_pair();
        if self.leap(at, track.ms) || self.song_ends(at, track.ms) { return; }
        if let Some(file) = &self.file && self.state.now.playing {
            if let Some(ms) = file.position() && ms.abs_diff(at) > 200 { self.state.now.position = Position { ms, at: self.state.now_ms, moving: true }; }
            if self.last_kept.elapsed() > Duration::from_secs(10) { self.keep_last(); }
            return;
        }
        // the song there is over, and Soloist says nothing of the next one
        if self.state.away.is_some() && self.state.now.playing && track.ms > 0 && at >= track.ms && self.checked.elapsed() > Duration::from_secs(5) { self.left = vec![track.uri.clone()]; self.check(&[700, 2500]); }
        if !self.state.now.playing || !self.active { return; }
        if at > 15_000 && self.state.cached.insert(track.uri.clone()) { self.store.add_played(&track.uri); }
        if self.last_kept.elapsed() > Duration::from_secs(10) { self.keep_last(); }
        if self.state.with.is_some() { return; } // the friend says what comes
        // the list is shown in another order than Spotify's: the next song goes to the queue shortly before the end
        let left = track.ms.saturating_sub(at);
        if self.fade.is_none() && !(self.flow..self.flow + 1800).contains(&left) { self.unfade(); }
        // the order is over: the mix is made in time and begins before Soloist takes a song of its own
        if track.ms > 0 && left < self.flow + 15_000 && self.ends_here() && let Some(mix) = self.next_mix() {
            let today = self.state.lists.get(&mix).is_some_and(|l| l.snapshot == mixes::today());
            if !today && self.fetched.get(&mix).is_none_or(|t| t.elapsed() > Duration::from_secs(60)) { return self.refresh(&mix); }
            if left < self.flow + 300 {
                if self.state.lists.get(&mix).is_some_and(|l| !l.tracks.is_empty()) {
                    self.send(Command::Pause); // else a song of Soloist's own is heard at the seam
                    return self.play_list(&mix);
                } // one of another day will do
                self.send(Command::Pause);
                self.stop_clock();
                return self.play_when = Some(mix); // it plays when it is there
            }
            if left < self.flow + 1800 {
                (self.faded, self.loud) = (true, Instant::now());
                self.send(Command::Volume((self.settings.volume as u32 * (left - self.flow - 300) / 1500) as u8));
            }
            return;
        }
        if track.ms > 0 && left < self.flow + 7000 && self.state.now.repeat != Repeat::Track && self.ours.is_none() && self.queued_by_user().is_none() && let Some(next) = self.next_ours() {
            if !next.local { return self.queue_ours(&next.uri); }
            // a file follows: the song fades out before Spotify can let its own next one flow in
            if left < self.flow + 300 { return self.start(self.state.now.context.clone(), Some(next.uri), 0); }
            if left < self.flow + 1800 {
                (self.faded, self.loud) = (true, Instant::now());
                self.send(Command::Volume((self.settings.volume as u32 * (left - self.flow - 300) / 1500) as u8));
            }
        }
    }

    /// After a song that has faded out: the volume as it was.
    fn unfade(&mut self) { if std::mem::take(&mut self.faded) { self.loud = Instant::now(); self.send(Command::Volume(self.settings.volume)); } }

    /// The timer runs only while there is something to move.
    pub fn set_timer(&self) {
        unsafe {
            if (self.state.now.playing || self.state.busy) && (self.demo.is_none() || self.state.now.position.moving) { SetTimer(Some(self.window), TICK, 125, None); } else { let _ = KillTimer(Some(self.window), TICK); }
        }
    }

    fn keep_last(&mut self) {
        self.last_kept = Instant::now();
        if let Some(track) = self.state.now.track.clone().filter(Track::episode) {
            let at = self.state.position();
            self.state.places.insert(track.uri, if at + 30_000 > track.ms { OVER } else { at });
            self.store.keep("lists", "places", &self.state.places);
        }
        if let Some(track) = &self.state.now.track { self.store.keep("lists", "last", &(track, &self.state.now.context, self.state.position())); }
    }

    /// One line at the bottom for six seconds.
    /// Whether the user does not know yet that Spotify's limit is used up.
    fn is_news(&mut self, wait: Duration) -> bool {
        let (now, before) = (Instant::now(), self.state.limit);
        self.state.limit = before.max(Some(now + wait));
        before.is_none_or(|until| until <= now)
    }

    pub fn say(&mut self, words: &str) {
        system::log(words);
        self.state.message = words.into();
        self.dirty = true;
        unsafe { SetTimer(Some(self.window), MESSAGE, 6000, None); }
    }
    pub fn hush(&mut self) { self.state.message.clear(); self.dirty = true; unsafe { let _ = KillTimer(Some(self.window), MESSAGE); } }

    // ---------- Spotify's Web API ----------

    fn ask<T: 'static>(&mut self, run: impl FnOnce(&WebApi) -> T + Send + 'static, then: impl FnOnce(T) -> Event + Send + 'static) {
        if self.demo.is_some() && (!cfg!(feature = "demo") || std::env::var_os("RUSTIFY_API").is_none()) { return; }
        self.asked += 1;
        self.state.busy = true;
        let (api, post) = (self.api.clone(), self.post.clone());
        self.net.run(move || { let answer = run(&api); post.send(then(answer)); post.send(Event::Idle); });
        self.set_timer();
    }

    fn account(&mut self) {
        self.ask(|api| api.me(), Event::Me);
        self.ask(|api| api.playlists(), Event::Playlists);
        self.ask_recent();
    }

    fn ask_recent(&mut self) {
        let known: Vec<Card> = self.state.cards.iter().chain(&self.state.shelves.heard).cloned().collect();
        self.ask(move |api| api.recent(&known), Event::Recent);
    }

    fn knows_liked(&self) -> bool { self.liked.as_ref().is_some_and(|l| l.0.elapsed() < Duration::from_secs(3600)) }

    /// Whether the song that plays is liked. Spotify answers only so many questions a day: so one an hour for all songs, and one for every song only if the liked ones are not kept here.
    fn learn_saved(&mut self, uri: String) {
        let known = self.knows_liked();
        if known && let Some((_, Some(all))) = &self.liked { self.state.now.saved = all.contains(&uri); return; }
        let old: Option<List> = if known { None } else { self.state.lists.get(LIKED).cloned().or_else(|| self.store.read("lists", LIKED)) };
        let name = uri.clone();
        self.ask(move |api| match old.and_then(|old| api.liked(&old).ok().flatten()) { Some(all) => Ok((all.contains(&uri), Some(all))), None => api.is_saved(&uri).map(|on| (on, None)) }, move |on| Event::Saved(name, on));
    }

    fn refresh(&mut self, uri: &str) {
        let asked = self.edits.get(uri).map_or((0, 0), |e| (e.number, e.open));
        if uri == OWN || asked.1 > 0 { return; } // what is told just now asks again by itself
        self.fetched.insert(uri.into(), Instant::now());
        let (uri, old, me) = (uri.to_string(), self.state.lists.get(uri).cloned(), self.state.me.uri.clone());
        let name = uri.clone();
        self.ask(move |api| api.list(&uri, old.as_ref(), &me), move |answer| Event::List(name, asked.0, answer));
    }

    pub fn events(&mut self) {
        while let Ok(event) = self.inbox.try_recv() {
            self.dirty = true;
            // it did not work: the list is asked for as it is
            if let Event::Changed(uri, Err(_), _) = &event { if let Some(list) = self.state.lists.get_mut(uri) { list.snapshot.clear(); } self.changed.push(uri.clone()); unsafe { SetTimer(Some(self.window), LATER, 3000, None); } }
            if let Event::Changed(uri, ..) | Event::Edited(uri, _) = &event && uri == LIKED { self.liked = None; }
            if let Event::List(uri, _, Ok(list)) = &event && uri == LIKED { self.liked = Some((Instant::now(), Some(list.tracks.iter().map(|t| t.uri.clone()).collect()))); }
            if let Event::Edited(uri, answer) = &event { self.edited(uri, answer.as_ref().ok()); }
            // what did not come is asked for again as soon as its page is opened, but not when the limit is used up
            match &event {
                Event::Shelves(Err(ApiError::Quota(_))) | Event::Recent(Err(ApiError::Quota(_))) | Event::Artist(_, Err(ApiError::Quota(_))) | Event::Tops(_, Err(ApiError::Quota(_))) | Event::Followed(Err(ApiError::Quota(_))) | Event::List(_, _, Err(ApiError::Quota(_))) => {}
                Event::Shelves(Err(_)) => { self.fetched.remove("shelves"); }
                Event::Recent(Err(_)) => { self.fetched.remove("home"); }
                Event::Artist(uri, Err(_)) => { self.fetched.remove(uri); }
                Event::Tops(span, Err(_)) => { self.fetched.remove(&format!("tops{span}")); }
                Event::Followed(Err(_)) => { self.fetched.remove("followed"); }
                Event::List(uri, _, Err(e)) if !uri.starts_with(mixes::MIX) && !matches!(e, ApiError::Http(403 | 404, _)) && !self.state.lists.contains_key(uri) && self.play_when.as_ref() != Some(uri) => { self.fetched.remove(uri); }
                Event::Found(Err(_)) => self.state.unfound = true,
                // a trouble at the very start must not leave the client empty until the next one
                Event::Me(Err(ApiError::Http(500..=599, _))) | Event::Playlists(Err(ApiError::Http(500..=599, _))) if self.state.cards.is_empty() => unsafe { SetTimer(Some(self.window), RETRY, 60_000, None); },
                Event::Me(Err(ApiError::Quota(wait))) | Event::Playlists(Err(ApiError::Quota(wait))) if self.state.cards.is_empty() => unsafe { SetTimer(Some(self.window), RETRY, (wait.as_millis() as u32).clamp(60_000, i32::MAX as u32), None); },
                _ => {}
            }
            let told = matches!(event, Event::Changed(..) | Event::Edited(..) | Event::Made(..) | Event::Dropped(..) | Event::SignedIn(_)); // the user has done something and must know that it did not work
            match event {
                Event::Edited(_, Ok(_)) => {}
                Event::Picture(key, pixels) => if let Some(entry) = self.assets.pictures.borrow_mut().get_mut(&key) { entry.0 = pixels.map_or(Picture::Missing, Picture::Pixels); },
                Event::Parts(uri, parts, whole) => if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) {
                    if whole { self.store.keep("parts", &uri, &parts); self.parts_known = true; }
                    // the guess by the lyrics covers the whole song, what was heard so far does not
                    if whole || self.state.rough.is_empty() && !matches!(&self.state.lyrics, Lyrics::Timed(_)) { self.state.parts.marks = parts.marks; }
                    self.state.parts.loud = parts.loud;
                    if whole { self.share_curve(&uri); }
                },
                Event::Heard(uri) => if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) { self.keep_wave(); self.wave_known = true; self.ear = None; self.share_curve(&uri); },
                Event::Pictured(uri, parts, wave) => {
                    self.store.keep("parts", &uri, &parts); self.store.keep_bytes("waves", &uri, &wave);
                    if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) { (self.parts_known, self.wave_known, self.ear) = (true, true, None); *self.state.wave.lock().unwrap() = wave; self.state.parts = parts; self.dirty = true; }
                }
                Event::Curve(uri, curve) => self.curve_came(uri, curve),
                Event::Idle => { self.asked -= 1; self.state.busy = self.asked > 0; self.set_timer(); }
                Event::Sound(heard) => { system::log(&heard.short()); self.heard(heard) }
                Event::Press(press) => self.media(press),
                Event::Files(files) => { self.state.files.extend(files); self.find_next(); self.share_files(); if let Some((file, list)) = self.wanted_file.take() { self.start_file(&file, &list); } }
                Event::FileDone(number, ended) => if number == self.file_number && self.file.is_some() {
                    if !ended { self.file = None; self.stop_clock(); self.say(tr!("Этот файл не получилось проиграть", "Couldn't play this file")); }
                    else if self.state.now.repeat == Repeat::Track { self.seek(0); self.file.iter().for_each(FileSound::play); }
                    else { self.skip(false); }
                },
                Event::Me(Ok(me)) => {
                    self.offline = false; self.store.keep("lists", "me", &me); self.state.me = me; self.faces(); self.own_lists(); if self.state.page == Page::Home { self.find_mixes(); } }
                Event::Playlists(Ok(cards)) => { self.store.keep("lists", "cards", &cards); self.state.cards = cards; self.own_lists(); }
                Event::Recent(Ok((tracks, heard))) => { for card in &heard { self.state.shelves.keep_mix(card); } (self.state.recent, self.state.shelves.heard) = (tracks, heard); self.state.find_owned(); self.store.keep("lists", "shelves", &self.state.shelves); }
                Event::Shelves(Ok(shelves)) => { let old = std::mem::take(&mut self.state.shelves);
                    self.state.shelves = Shelves { heard: old.heard, mixes: old.mixes, fresh: old.fresh, day: old.day, released: old.released, asked: old.asked, seen: old.seen, renewed: old.renewed, ..shelves };
                    self.state.find_owned();
                    self.store.keep("lists", "shelves", &self.state.shelves);
                    let top = self.state.shelves.artists.clone();
                    if self.state.shelves.asked != mixes::today() && !top.is_empty() { let top = top.clone(); self.ask(move |api| api.released(&top), Event::Released); }
                    if self.state.shelves.day != mixes::today() && !top.is_empty() { self.ask(move |api| api.fresh(&top), Event::Fresh); }
                }
                Event::Mixes(cards, seen) => {
                    for card in &cards { self.state.shelves.keep_mix(card); }
                    self.state.shelves.seen = seen;
                    if !cards.is_empty() { self.state.shelves.renewed = mixes::today(); }
                    self.store.keep("lists", "shelves", &self.state.shelves);
                }
                Event::Counted(span, all) => if span == self.state.counted_span { self.state.counted = Some(all); },
                Event::Released(Err(_)) => {} // tomorrow, or with the next start
                Event::Released(Ok(cards)) => { (self.state.shelves.released, self.state.shelves.asked) = (cards, mixes::today()); self.store.keep("lists", "shelves", &self.state.shelves); }
                Event::ReleaseIs(old, Ok(Some(uri))) => {
                    if let Some(card) = self.state.shelves.released.iter_mut().find(|c| c.uri == old) { card.uri = uri.clone(); self.store.keep("lists", "shelves", &self.state.shelves); }
                    self.act(Action::Open(uri));
                }
                Event::ReleaseIs(_, Ok(None)) => self.say(tr!("В Spotify этого релиза пока нет", "This release isn't on Spotify yet")),
                Event::Fresh(Ok(fresh)) => { (self.state.shelves.fresh, self.state.shelves.day) = (fresh, mixes::today()); self.store.keep("lists", "shelves", &self.state.shelves); }
                Event::List(uri, _, Ok(_)) if self.pending.as_ref().is_some_and(|p| p.is_of(&uri)) => {} // Spotify does not know yet what was taken out
                Event::List(uri, asked, Ok(mut list)) => {
                    if !self.is_new(asked, &mut list) { self.soon(&uri); continue; }
                    fill(&mut list.tracks, self.state.lists.values().flat_map(|l| &l.tracks).chain(self.state.queue.iter().map(|q| &q.0)));
                    if self.state.page == Page::List(uri.clone()) && self.state.lists.get(&uri).is_some_and(|l| l.tracks.iter().map(|t| &t.uri).ne(list.tracks.iter().map(|t| &t.uri))) { self.choose_none(); }
                    if self.state.lists.get(&uri) != Some(&list) { self.store.keep("lists", &uri, &list); }
                    for person in list.people.iter().filter(|p| p.name.is_empty()) { self.settings.people.entry(person.uri.clone()).or_default(); }
                    if mixes::is_made(&uri) {
                        self.state.shelves.keep_mix(&Card { uri: uri.clone(), name: list.name.clone(), cover: list.cover.clone(), ..Default::default() });
                        self.store.keep("lists", "shelves", &self.state.shelves);
                    }
                    self.state.lists.insert(uri.clone(), list);
                    self.faces();
                    self.find_files();
                    self.order_rows();
                    self.find_next();
                    if self.play_when.take_if(|w| *w == uri).is_some() { self.play_list(&uri); }
                    self.dress_playing(&uri);
                    self.ask_covers(uri);
                }
                Event::Covers(uri, covers) => if !covers.is_empty() {
                    let dress = |track: &mut Track| if let Some((_, cover)) = covers.iter().find(|c| c.0 == track.uri).filter(|_| track.bare()) { (track.cover, track.cover_large) = (cover.clone(), cover.replace("ab67616d00001e02", "ab67616d0000b273")); };
                    if let Some(list) = self.state.lists.get_mut(&uri) { list.tracks.iter_mut().for_each(dress); self.store.keep("lists", &uri, list); }
                    self.state.queue.iter_mut().for_each(|q| dress(&mut q.0));
                    self.dress_playing(&uri);
                    self.find_next();
                    self.ask_covers(uri);
                }
                Event::List(uri, _, Err(ApiError::Http(404 | 403, _))) if !self.state.lists.contains_key(&uri) => {
                    let card = self.state.cards.iter().chain(&self.state.found.playlists).chain(&self.state.shelves.heard).find(|c| c.uri == uri).cloned().unwrap_or_default();
                    let show = uri.starts_with("spotify:show:");
                    self.state.lists.insert(uri.clone(), List { uri, name: card.name, kind: if show { "Подкаст" } else { "Плейлист" }.into(), cover: card.cover, people: vec![Named { name: card.below, uri: String::new() }], ..Default::default() });
                    self.order_rows();
                    if show { self.play_when = None; return self.say(tr!("Spotify не показывает этот подкаст в стране твоего аккаунта", "Spotify doesn't offer this podcast in your account's country")); }
                    self.say(tr!("Список треков этого плейлиста Spotify другим программам не отдаёт, но включить его можно", "Spotify doesn't share this playlist's tracks with other apps, but you can still play it"));
                    if let Some(uri) = self.play_when.take() { self.play_list(&uri); }
                }
                // the songs of yesterday are better than silence
                Event::List(uri, _, Err(_)) if mixes::is_made(&uri) && self.play_when.as_ref() == Some(&uri) => self.play_list(&uri),
                Event::Tops(span, Ok(tops)) => { self.state.tops[span] = Some(tops); self.keep_profile(); }
                Event::Tops(_, Err(ApiError::Http(403, _))) => self.state.shelves.closed = true,
                Event::Followed(Ok(followed)) => { self.state.followed = followed; self.keep_profile(); }
                Event::Followed(Err(ApiError::Http(403, _))) => {}
                Event::Looks(done) => self.looks_told(done),
                Event::Carried(files, done) => self.carried(files, *done),
                Event::RowTold(row, good) => self.row_told(row, good),
                Event::Friends(what, told, answer) => self.friends_came(what, told, answer),
                Event::Circle(news) => self.circle_came(news),
                Event::Artist(uri, Ok(artist)) => { self.state.artists.insert(uri, artist); }
                Event::Found(Ok(found)) => if found.words == self.state.typed(Field::Search).trim() { self.state.found = found; self.state.find_owned(); },
                Event::Lyrics(uri, words) => if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) {
                    if let (Lyrics::Timed(lines), false) = (&words, self.parts_known) { self.state.parts.marks = cuts::by_lyrics(lines); }
                    self.state.lyrics = words; self.state.side_scroll = 0.0; self.side_to = 0.0; self.find_under(); },
                Event::Under(uri, under, refusal) => self.under_came(&uri, under, refusal),
                Event::Named(_, Ok(track)) => if !track.name.is_empty() && self.state.now.track.as_ref().is_some_and(|t| t.uri == track.uri) { self.set_track(track); },
                Event::Named(uri, Err(e)) => system::log(&format!("no name for {uri}: {e:?}")),
                Event::Saved(uri, Ok((on, all))) => {
                    if all.is_some() || !self.knows_liked() { self.liked = Some((Instant::now(), all)); }
                    if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) { self.state.now.saved = on; }
                }
                Event::Devices(Ok(devices)) => self.devices(devices),
                Event::Kept(uri, Ok(on)) => { self.state.kept.insert(uri, on); }
                Event::KeptNow(uri, on, done) => self.kept_now(uri, on, done),
                Event::Made(songs, Ok(card)) => self.made(songs, card),
                Event::Dropped(uri, Ok(())) => self.dropped_list(&uri),
                Event::Changed(uri, Ok(()), change) => {
                    self.say(change.words());
                    let Some(list) = self.state.lists.get_mut(&uri) else { continue };
                    change.make(list, sky::now_ms() as u64, &self.state.me.uri);
                    self.changed.push(uri);
                    unsafe { SetTimer(Some(self.window), LATER, 3000, None); }
                    self.order_rows();
                    self.find_next();
                }
                Event::SignedIn(Ok(false)) => {} // the user has begun anew
                Event::SignedIn(Ok(true)) => { (self.state.signed_in, self.state.refused, self.state.renew) = (true, false, false); self.stop_watching(); self.raise(); self.wait_for_spotify(); self.to_spotify(); self.settings.client = self.state.typed(Field::Client).trim().to_string(); self.keep_settings(); self.account(); self.fetched.remove("shelves"); let page = self.state.page.clone(); self.show(page); }
                Event::Picked(field, path) => self.picked(field, path),
                Event::Installed(result) => self.installed(result),
                Event::Taken(taken, list) => self.taken(taken, list),
                Event::Cover(uri, picture) => if self.state.editing.as_ref().is_some_and(|e| e.0 == uri) { self.cover_from(picture); },
                Event::Themes => { self.read_theme(); if self.state.page == Page::Setup { self.fill_setup(); } }
                Event::Update => self.state.update = true,
                Event::Me(Err(ApiError::Http(403, _))) if self.state.me.uri.is_empty() => (self.state.signed_in, self.state.refused) = (false, true),
                Event::Tops(_, Err(e)) | Event::Followed(Err(e)) | Event::Me(Err(e)) | Event::Playlists(Err(e)) | Event::Recent(Err(e)) | Event::Shelves(Err(e)) | Event::Fresh(Err(e)) | Event::ReleaseIs(_, Err(e)) | Event::List(_, _, Err(e)) | Event::Edited(_, Err(e)) | Event::Artist(_, Err(e)) | Event::Found(Err(e)) | Event::Saved(_, Err(e)) | Event::Devices(Err(e)) | Event::Changed(_, Err(e), _) | Event::Kept(_, Err(e)) | Event::Made(_, Err(e)) | Event::Dropped(_, Err(e)) | Event::SignedIn(Err(e)) => {
                    let waited = self.play_when.take().is_some();
                    if e == ApiError::SignIn && self.state.signed_in { self.state.signed_in = false; }
                    if e == ApiError::Offline {
                        unsafe { SetTimer(Some(self.window), RETRY, 20_000, None); }
                        if std::mem::replace(&mut self.offline, true) { continue; } // it was said already
                    }
                    if let ApiError::Quota(wait) = e && !self.is_news(wait) && !waited && !told { continue; }
                    self.say(&e.to_string());
                }
                Event::Started(Err(e)) => { self.start_uri = None; self.state.now.playing = false; self.say(&if matches!(e, ApiError::Http(404, _)) { tr!("Звук ещё не подключился к Spotify, попробуй через пару секунд", "The sound is still connecting to Spotify, try again in a few seconds").to_string() } else { e.to_string() }); }
                Event::Steered(command, Err(e)) => self.unsteered(command, e),
                Event::Steered(Command::Next | Command::Previous, Ok(())) => self.check(&[700, 2500]),
                Event::There(there) => self.there(there),
                Event::Started(Ok(())) if self.state.away.is_none() => self.started = Instant::now().checked_sub(Duration::from_secs(8)).unwrap_or(self.started), // the song comes at once or not at all
                Event::Started(Ok(())) => if self.state.away.is_some() {
                    self.begun = true;
                    if self.start_uri.is_some() { self.state.now.position.moving = true; self.state.now.position.at = sky::now_ms() as u64; }
                    self.check(&[700, 2500]);
                },
                Event::Steered(_, Ok(())) => {}
            }
        }
    }

    /// The song that plays is shown as it is in this list, if less was known of it.
    fn dress_playing(&mut self, uri: &str) {
        let Some(track) = self.state.now.track.as_mut().filter(|t| t.bare()) else { return };
        if let Some(better) = self.state.lists.get(uri).and_then(|l| l.tracks.iter().find(|t| t.uri == track.uri)) { *track = better.clone(); }
    }

    /// The songs of a mix come without covers: these are asked for a few at a time.
    fn ask_covers(&mut self, uri: String) {
        let songs = self.state.lists.get(&uri).filter(|_| mixes::is_made(&uri)).map_or(vec![], coverless);
        if !songs.is_empty() { self.ask(move |api| api.covers(&songs), move |covers| Event::Covers(uri, covers)); }
    }

    /// The user's own playlists are needed to know which songs are in them.
    fn own_lists(&mut self) {
        for uri in self.state.cards.iter().filter(|c| !c.mine.is_empty() && c.mine == self.state.me.uri).map(|c| c.uri.clone()).collect::<Vec<_>>() {
            if self.state.lists.contains_key(&uri) || self.fetched.contains_key(&uri) { continue; }
            if let Some(list) = self.store.read("lists", &uri) { self.state.lists.insert(uri, list); self.find_files(); } else if self.state.signed_in { self.refresh(&uri); }
        }
        self.state.find_owned();
    }

    /// Shows the user's own files in their lists, with the names and covers they were given.
    fn own_files(&mut self) {
        if self.demo.is_none() { self.store.keep("own", "files", &self.own); }
        self.state.files.extend(self.own.files());
        self.state.lists.insert(OWN.into(), self.own.list());
        for list in self.state.lists.values_mut() { self.own.dress(list); }
        if let Some(track) = &mut self.state.now.track { self.own.dress_track(track); }
        self.order_rows();
        self.find_next();
        self.share_looks();
        self.share_files();
        self.dirty = true;
    }

    /// Files were dropped into the window: songs go to the folder of Rustify and into the playlist that is open, a picture becomes a cover.
    pub fn dropped(&mut self, paths: Vec<PathBuf>) {
        if self.state.install.is_some() { return; }
        if self.state.editing.is_some() && let [path] = &paths[..] && !crate::disk::is_song(path) && path.is_file() { return self.cover_from(std::fs::read(path).ok().map(|b| (String::new(), b))); }
        if !paths.iter().any(|p| p.is_dir() || crate::disk::is_song(p)) { return self.say(tr!("Сюда можно перетащить музыку: mp3, m4a, flac, wav, ogg и другие", "You can drop music here: mp3, m4a, flac, wav, ogg and more")); }
        let Some(folder) = own::folder() else { return self.say(tr!("Не нашлась папка «Музыка»", "Couldn't find your Music folder")) };
        let list = self.state.list().filter(|l| l.mine && l.uri.contains(":playlist:")).map(|l| l.uri.clone());
        // a file that plays right now cannot be moved
        if let Some(track) = self.state.now.track.as_ref().filter(|_| self.file.is_some()) && let Some(file) = self.state.files.get(&track.uri) && paths.contains(file) { return self.say(tr!("Этот файл сейчас играет, сначала включи другой трек", "This file is playing, start another track first")); }
        self.say(tr!("Переношу файлы…", "Moving files…"));
        let (post, store) = (self.post.clone(), self.store.clone());
        self.net.run(move || post.send(Event::Taken(own::take(&folder, &paths, sky::now_ms() as u64, |address, bytes| store.keep_bytes("pictures", address, bytes)), list)));
    }

    fn taken(&mut self, taken: own::Taken, list: Option<String>) {
        // tracks of Spotify's playlists that were played from these files
        for file in self.state.files.values_mut() { if let Some(to) = taken.moved.get(file) { *file = to.clone(); } }
        for look in self.own.looks.values_mut() { if let Some(to) = taken.moved.get(&look.file) { look.file = to.clone(); } }
        let count = taken.songs.len() as u32;
        for song in taken.songs {
            // a file that was here already is not taken twice
            let uri = match self.own.songs.iter().find(|s| s.file == song.file) { Some(old) => old.track.uri.clone(), None => { let uri = song.track.uri.clone(); self.own.songs.push(song); uri } };
            if let Some(list) = &list { let uris = self.own.lists.entry(list.clone()).or_default(); if !uris.contains(&uri) { uris.push(uri); } }
        }
        self.own_files();
        let place = list.and_then(|l| self.state.lists.get(&l)).map_or(tr!("Локальные треки", "Local tracks").to_string(), |l| l.title().to_string());
        let failed = if taken.failed > 0 { trf!(". Не получилось перенести: {}", ". Couldn't move: {}", taken.failed) } else { String::new() };
        self.say(&if count > 0 { trf!("Добавлено в «{place}»: {}{failed}", "Added to \"{place}\": {}{failed}", tracks(count)) } else if taken.failed > 0 { failed[2..].to_string() } else { tr!("Музыки там не нашлось", "No music found there").into() });
        if place == tr!("Локальные треки", "Local tracks") && count > 0 && self.state.page != Page::List(OWN.into()) { self.go(Page::List(OWN.into())); }
    }

    /// A picture for the file that is being changed.
    fn cover_from(&mut self, picture: Option<(String, Vec<u8>)>) {
        let Some((address, bytes)) = picture.and_then(|(a, b)| Some((a, crate::pictures::cover(&b).ok()?))) else { return self.say(tr!("Картинки там не нашлось", "No picture found there")) };
        let Some((uri, cover)) = &mut self.state.editing else { return };
        // Discord takes covers only from the net; else a new address, so that the old picture is not shown
        *cover = if address.starts_with("https://") { address } else { format!("{uri}:{:x}", sky::now_ms() as u64) };
        self.store.keep_bytes("pictures", cover, &bytes);
        self.hush();
        self.dirty = true;
    }

    /// Takes the cover from the clipboard: a picture, its address, or the address of a page with it. False if there is only other text.
    fn paste_cover(&mut self) -> bool {
        let words = system::paste();
        let address = words.trim();
        if address.starts_with("http://") || address.starts_with("https://") {
            let Some((uri, _)) = self.state.editing.clone() else { return false };
            self.say(tr!("Ищу обложку по ссылке…", "Looking for a cover at this link…"));
            let (agent, post, address) = (self.agent.clone(), self.post.clone(), address.to_string());
            self.net.run(move || post.send(Event::Cover(uri, own::cover_at(&agent, &address))));
            return true;
        }
        let Some(bytes) = system::paste_picture() else { return false };
        self.cover_from(Some((String::new(), bytes)));
        true
    }

    /// Looks where the tracks from the disk lie.
    fn find_files(&mut self) {
        let tracks: Vec<Track> = self.state.lists.values().flat_map(|l| &l.tracks).filter(|t| t.local && !self.state.files.contains_key(&t.uri)).cloned().collect();
        for list in self.state.lists.values_mut() { self.own.dress(list); }
        if tracks.is_empty() { return; }
        let post = self.post.clone();
        self.net.run(move || post.send(Event::Files(crate::disk::find(&tracks))));
    }

    /// The picture of the user beside their own playlists.
    fn faces(&mut self) {
        let me = self.state.me.clone();
        for list in self.state.lists.values_mut() { list.faces = if !me.cover.is_empty() && list.people.first().is_some_and(|p| p.uri == me.uri) { vec![me.cover.clone()] } else { vec![] }; list.mine |= !me.uri.is_empty() && list.people.first().is_some_and(|p| p.uri == me.uri); }
    }

    /// After a lost connection or a sleep: everything that is shown is asked for again.
    pub fn retry(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), RETRY); }
        self.fetched.clear();
        if !self.state.signed_in { return; }
        self.account();
        match self.state.page.clone() {
            Page::List(uri) => self.refresh(&uri),
            Page::Search if self.state.unfound => self.search(),
            Page::Artist(uri) if !self.state.artists.contains_key(&uri) => self.show(Page::Artist(uri)),
            Page::Home => self.ask_shelves(),
            Page::Profile => self.ask_profile(),
            _ => {}
        }
    }

    /// Three seconds after the last change of a list.
    pub fn later(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), LATER); }
        self.changed.sort();
        self.changed.dedup();
        for uri in std::mem::take(&mut self.changed) { self.refresh(&uri); }
    }

    /// The window is used again: the playlist may have changed on the phone.
    pub fn focus(&mut self) {
        self.in_front = true;
        self.take_copied(false);
        self.dirty |= self.state.focus.is_some();
        if let Page::List(uri) = self.state.page.clone() && self.state.signed_in && self.fetched.get(&uri).is_some_and(|t| t.elapsed() > Duration::from_secs(120)) { self.refresh(&uri); }
    }

    // ---------- the sound ----------

    fn media(&mut self, press: Press) {
        match press {
            Press::Play => if !self.state.now.playing { self.play_pause() },
            Press::Pause => if self.state.now.playing { self.play_pause() },
            Press::Next => self.skip(false),
            Press::Previous => self.skip(true),
            Press::Seek(ms) => self.seek(ms),
            Press::Shuffle(on) => if on != self.state.now.shuffle { self.act(Action::Shuffle) },
            Press::Repeat(mode) => { self.state.now.repeat = mode; self.send(Command::Repeat(mode)); }
        }
    }

    fn send(&self, command: Command) { if self.state.away.is_some() && command != Command::GetQueue { return self.steer(command); } if let Some(sound) = &self.sound { sound.send(command); } }

    fn known(&self, uri: &str) -> Option<&Track> { self.state.lists.values().flat_map(|l| &l.tracks).chain(&self.state.found.tracks).chain(&self.state.recent).chain(&self.state.shelves.top).chain(self.state.tops.iter().flatten().flat_map(|t| &t.tracks)).chain(self.state.circle.all.iter().filter_map(|f| f.track.as_ref())).find(|t| t.uri == uri && (t.local || !t.cover.is_empty())) }

    fn heard(&mut self, heard: Heard) {
        // it fades out, but it is a pause already
        if self.fade.as_ref().is_some_and(|f| f.goes()) && matches!(heard, Heard::Playing(_) | Heard::Position(_) | Heard::Playback(_)) { return; }
        match &heard { Heard::Playing(playing) => self.silent(*playing), Heard::Playback(p) => self.silent(p.playing && p.active), Heard::Stopped => self.fade = None, _ => {} }
        // a file from the disk plays, Soloist should be silent
        if self.file.is_some() {
            match &heard {
                Heard::Playback(p) if p.playing && p.active => {
                    self.active = true;
                    if self.started.elapsed() < Duration::from_secs(5) { return self.send(Command::Pause); } // a song that was asked for just before
                    self.file = None; // it was switched on from the phone
                }
                Heard::Playback(p) if p.playing && p.track.is_some() && !self.state.now.playing => self.file = None, // it stands still here, and the phone plays
                Heard::Active(active) => return self.set_active(*active),
                Heard::Stopped => { self.active = false; return; }
                Heard::GaveUp => { self.active = false; self.gave_up = true; return; }
                Heard::Playback(_) | Heard::Track(_) | Heard::Context(_) | Heard::Playing(_) | Heard::Position(_) => return,
                _ => {}
            }
        }
        // the list is over: similar music goes on
        let stops = match &heard { Heard::Playing(playing) => !playing, Heard::Playback(p) => !p.playing, _ => false };
        if stops && let Some(mix) = self.after_the_end() { self.stop_clock(); return self.play_list(&mix); }
        // the song is over and a file follows, but Spotify goes on with its own next one
        let current = self.state.now.track.as_ref().filter(|_| self.start_uri.is_none() && self.active && self.state.now.playing);
        let other = match &heard { Heard::Track(t) => current.is_some_and(|c| c.uri != t.uri), Heard::Playback(p) => current.is_some_and(|c| p.track.as_ref().is_none_or(|t| t.uri != c.uri)), _ => false };
        if other && self.state.with.is_none() && self.state.position() + 10_000 > current.map_or(0, |c| c.ms) && self.queued_by_user().is_none() && self.state.now.repeat != Repeat::Track
            && let Some(next) = self.next_ours().filter(|t| t.local) { return self.start(self.state.now.context.clone(), Some(next.uri), 0); }
        match heard {
            Heard::Ready(sets) => {
                (self.gave_up, self.ready) = (false, sets);
                self.flow = crate::account::read(&self.folder.join("soloist")).flow;
                if sets == self.sets { self.changing = None; }
                self.flow = self.changing.map_or(self.flow, |f| f.flow);
                if sets == self.sets && let Some((uri, ms)) = self.resume.take() { // else another restart follows at once
                    let led = std::mem::replace(&mut self.pair.led, self.state.with.is_some()); // listening together goes on
                    self.start(self.state.now.context.clone(), Some(uri), ms);
                    self.pair.led = led;
                }
            }
            Heard::Auth { signed_in, active } => {
                self.set_active(active);
                let before = std::mem::replace(&mut self.state.unpaired, !signed_in && self.state.first);
                if self.state.unpaired && !before { self.wait_for_spotify(); self.to_spotify(); }
                // right after the start Soloist is not signed in for a second
                unsafe { if signed_in { let _ = KillTimer(Some(self.window), JOIN); } else if !self.state.first { SetTimer(Some(self.window), JOIN, 10_000, None); } }
            }
            Heard::Active(active) => { self.set_active(active); if self.state.away.is_some() { self.find_devices(); } else if !active { self.stop_clock(); } }
            Heard::Playback(p) => {
                if self.is_old(&p) { return; }
                self.begun &= !p.playing;
                self.set_active(p.active);
                self.state.tier = p.tier.clone();
                let Some(track) = p.track else { if self.start_uri.is_none() && !p.playing { self.stop_clock(); } return };
                if !p.active && p.playing && self.start_uri.is_none() { self.follow(); }
                if !self.follows() { return; }
                if self.start_uri.as_ref().is_some_and(|u| *u != track.uri) { self.ignored = Some(Box::new(Playback { track: Some(track), ..*p })); return; } // still the song before the one that was asked for
                // Spotify has a name of its own for the liked songs
                if self.start_uri.take().is_some() && self.state.now.context.ends_with(":collection") { self.liked_name = p.context.clone(); }
                let same = self.state.now.track.as_ref().is_some_and(|t| t.uri == track.uri);
                (self.state.now.shuffle, self.state.now.repeat, self.state.now.position) = (p.shuffle, p.repeat, if same { self.settled(p.position) } else { p.position });
                self.set_context(p.context);
                self.set_track(track);
                self.set_playing(p.playing);
                self.catch_up();
            }
            Heard::Track(track) if self.active && self.start_uri.is_none() && self.stale.take_if(|s| *s == track.uri).is_some() => {
                if let Some(ours) = self.ours.clone() { self.expect(ours); }
                self.send(Command::Next);
            }
            Heard::Track(track) => {
                // another device has chosen a song of the list
                if self.start_uri.is_none() && self.ours.as_ref() != Some(&track.uri) && self.queued_by_user().is_none_or(|t| t.uri != track.uri) && self.state.now.track.as_ref().is_some_and(|t| t.uri != track.uri) { self.new_round(); }
                self.left.clear(); if self.follows() && self.start_uri.as_ref().is_none_or(|u| *u == track.uri) { self.set_track(*track); } }
            Heard::Context(context) => if self.follows() && self.start_uri.is_none() { self.set_context(context); },
            Heard::Playing(playing) => if self.follows() && self.start_uri.is_none() { self.set_playing(playing); },
            Heard::Position(position) => if self.follows() && self.left.is_empty() && self.start_uri.is_none() && self.drag != Some(Bar::Progress) { self.state.now.position = self.settled(position); self.catch_up(); },
            Heard::Options(shuffle, repeat) => { (self.state.now.shuffle, self.state.now.repeat) = (shuffle, repeat); self.find_next(); }
            Heard::Volume(volume) => if self.active && self.fade.is_none() && self.drag != Some(Bar::Volume) && self.loud.elapsed() > Duration::from_secs(2) { self.state.now.volume = volume; self.settings.volume = volume; },
            Heard::Queue(queue) => {
                // Soloist knows the covers of the songs that come
                let context = self.state.now.context.clone();
                if let Some(list) = self.state.lists.get_mut(&context).filter(|l| mixes::is_made(&l.uri)) && fill(&mut list.tracks, queue.iter().map(|q| &q.0)) { self.store.keep("lists", &context, list); self.dirty = true; }
                self.state.queue = queue.into_iter().map(|(t, own)| (self.known(&t.uri).cloned().unwrap_or(t), own)).collect();
                if self.state.away.is_some() && self.state.queue.first().is_some_and(|q| self.state.now.track.as_ref().is_some_and(|t| t.uri == q.0.uri)) && !self.left.is_empty() { self.state.queue.remove(0); } // it is still behind
                self.stale.take_if(|s| !self.state.queue.iter().any(|q| q.1 && q.0.uri == *s));
                if self.next_waits && self.state.queue.iter().any(|q| q.1 && Some(&q.0.uri) == self.ours.as_ref()) { self.next_waits = false; self.send(Command::Next); }
                self.find_next();
            }
            Heard::Error(_) => {}
            Heard::Stopped => {
                if self.state.away.is_none() && self.state.now.playing && let Some(track) = &self.state.now.track { self.resume = Some((track.uri.clone(), self.state.position())); }
                self.here();
                self.active = false;
                self.stop_clock();
                self.say(tr!("Звук прервался, запускаю заново", "The sound stopped, restarting it"));
            }
            Heard::Key(Ok(())) => { self.state.no_key = false; self.state.inputs.remove(&Field::Key); self.after_key(); }
            Heard::Key(Err(words)) => { self.taken.clear(); self.say(&words); }
            Heard::GaveUp => { self.here(); self.gave_up = true; self.active = false; self.stop_clock(); self.say(tr!("Звук не запускается. Нажми «играть», чтобы попробовать ещё раз", "The sound won't start. Press play to try again")); }
        }
    }

    /// Soloist says of a song that stands still a place about a quarter of a second too early: then the own clock is right.
    fn settled(&mut self, heard: Position) -> Position {
        self.state.now_ms = sky::now_ms() as u64;
        let own = self.state.position();
        if !heard.moving && (heard.ms..heard.ms + 450).contains(&own) { Position { ms: own, at: 0, moving: false } } else { heard }
    }

    /// The volume is the one that was set here, whatever Spotify remembers.
    fn set_active(&mut self, active: bool) {
        if active { self.here(); }
        if active && !self.active { self.fade = None; self.send(Command::Volume(self.settings.volume)); self.loud = Instant::now(); }
        self.active = active;
    }

    /// The page that asks to choose Rustify in Spotify begins short; what may be wrong is told after a minute.
    fn wait_for_spotify(&mut self) {
        (self.state.spotify, self.state.slow, self.dirty) = (crate::setup::spotify_app().is_some(), false, true);
        unsafe { SetTimer(Some(self.window), SLOW, 60_000, None); }
    }
    pub fn slow(&mut self) { (self.state.slow, self.dirty) = (true, true); unsafe { let _ = KillTimer(Some(self.window), SLOW); } }

    pub fn join(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), JOIN); }
        if self.state.now.track.is_none() { self.state.unpaired = true; self.wait_for_spotify(); return; } // nothing has ever played here
        self.say(tr!("Открой Spotify на телефоне и выбери устройство Rustify, чтобы включить звук", "Open Spotify on your phone and choose the device Rustify to turn on the sound"));
    }

    fn stop_clock(&mut self) {
        self.state.now_ms = sky::now_ms() as u64;
        self.state.now.position = Position { ms: self.state.position(), at: 0, moving: false };
        self.set_playing(false);
    }

    fn set_playing(&mut self, playing: bool) {
        if !playing { self.sounds(); }
        if !playing && self.state.now.position.moving { self.state.now_ms = sky::now_ms() as u64; self.state.now.position = Position { ms: self.state.position(), at: 0, moving: false }; }
        if self.state.now.playing == playing { return; }
        self.state.now.playing = playing;
        if let Some(track) = self.state.now.track.clone() { self.hear(&track); } // the clock stops, so this is the last chance to say it
        self.keep_last();
        self.set_timer();
        self.watch_beat();
    }

    /// The list that plays is needed for its order, also when its page was not opened yet.
    fn know(&mut self, context: &str) {
        let uri = if context.ends_with(":collection") { LIKED } else { context };
        if (uri == LIKED || uri.contains(":playlist:")) && !self.state.lists.contains_key(uri) && let Some(list) = self.store.read("lists", uri) { self.state.lists.insert(uri.into(), list); self.find_files(); }
    }

    fn set_context(&mut self, mut context: String) {
        if !context.is_empty() && context == self.liked_name { context = context_of(LIKED, &self.state.me.uri); }
        if context.is_empty() || self.state.now.context == context { return; }
        if mixes::is_shown_otherwise(&self.state.now.context) && !can_start(&context) { return; } // Spotify knows only single songs of it
        self.know(&context);
        self.state.now.context = context;
        self.send(Command::GetQueue);
    }

    fn set_track(&mut self, track: Track) {
        if let Some(now) = self.state.now.track.as_mut().filter(|t| t.uri == track.uri) {
            if now.bare() && !track.bare() || now.name.is_empty() && !track.name.is_empty() {
                let named = now.name.is_empty();
                *now = track.clone();
                self.dirty = true;
                if named { self.find_words(track, true); }
            }
            return;
        }
        // back to the song before: its cover comes from the left
        let is = |t: &Option<Track>| t.as_ref().is_some_and(|t| t.uri == track.uri);
        if is(&self.state.prev) && !is(&self.state.next) { self.toward = -1.0; }
        self.keep_wave();
        self.begin = 0;
        if self.trail.last().is_some_and(|t| t.uri == track.uri) { self.trail.pop(); } else if let Some(old) = self.state.now.track.clone() { self.trail.push(old); if self.trail.len() > 100 { self.trail.remove(0); } }
        let track = self.known(&track.uri).filter(|k| !k.bare() || track.bare()).cloned().unwrap_or(track);
        if self.between(&track.uri) { self.state.line.remove(0); }
        else if self.start_uri.is_some() || self.queued_by_user().is_none_or(|t| t.uri != track.uri) { self.state.left_at = track.uri.clone(); } // else it is put in between
        // the user has chosen another song than the one that waits in Spotify's queue: it cannot be taken out, only skipped later
        if let Some(ours) = self.ours.take() && ours != track.uri { self.stale = Some(ours); }
        self.next_waits = false;
        self.pass(&track.uri);
        let uri = track.uri.clone();
        self.state.now.saved = false;
        self.state.under.clear();
        self.state.lyrics = Lyrics::Loading;
        self.touched = None;
        (self.before, self.trial, self.grab, self.marked, self.state.cutter, self.sure) = (None, None, None, None, None, None);
        let known = self.store.read("parts", &uri);
        self.parts_known = known.is_some();
        let wave = self.store.bytes("waves", &uri).filter(|w| w.len() == (track.ms / listen::FINE) as usize).unwrap_or_else(|| vec![0; (track.ms / listen::FINE) as usize]);
        self.wave_known = listen::complete(&wave, 0);
        self.state.wave = listen::Wave::new(std::sync::Mutex::new(wave));
        self.state.parts = known.unwrap_or_default();
        self.state.rough = vec![];
        if !self.wave_known || !self.parts_known { self.picture(&track); }
        self.state.cuts = self.store.read("cuts", &uri).unwrap_or_default();
        self.state.shift = self.store.read("shifts", &uri).unwrap_or(0);
        // what another device plays sometimes comes from Soloist without a name
        if track.name.is_empty() && uri.starts_with("spotify:track:") { let (uri, name) = (uri.clone(), uri.clone()); self.ask(move |api| api.song(&uri), move |song| Event::Named(name, song)); }
        else if track.episode() { self.state.lyrics = Lyrics::Missing; }
        else { self.find_words(track.clone(), false); }
        self.state.now.track = Some(track);
        if self.state.lists.get(LIKED).is_some_and(|l| l.tracks.iter().any(|t| t.uri == uri)) { self.state.now.saved = true; }
        else if self.state.signed_in && ![":local:", ":episode:"].iter().any(|k| uri.contains(k)) { self.learn_saved(uri); }
        self.order_rows();
        self.find_next();
        self.send(Command::GetQueue);
    }

    /// Finds the picture of a song before it was heard: in its file, or with somebody who has heard it.
    fn picture(&mut self, track: &Track) {
        if self.demo.is_some() && !track.uri.starts_with("spotify:track:") { return; }
        if let Some(file) = self.state.files.get(&track.uri).cloned() {
            let (post, uri, ms) = (self.post.clone(), track.uri.clone(), track.ms);
            if ms < 15 * 60_000 { std::thread::spawn(move || if let Some((parts, wave)) = listen::whole(&file, ms) { post.send(Event::Pictured(uri, parts, wave)); }); }
        } else { self.find_curve(&track.uri); }
    }

    /// Remembers what was heard of the song that plays, also when it was not all of it.
    fn keep_wave(&self) {
        let (Some(track), wave) = (&self.state.now.track, self.state.wave.lock().unwrap()) else { return };
        if self.demo.is_none() && !self.wave_known && wave.iter().any(|l| *l > 0) { self.store.keep_bytes("waves", &track.uri, &wave); }
    }

    /// Looks for the lyrics of a song: here first, then in the net. `anew` when it has got another name.
    fn find_words(&self, song: Track, anew: bool) {
        let (agent, store, post) = (self.agent.clone(), self.store.clone(), self.post.clone());
        self.net.run(move || {
            // that there were none is no news for ever: somebody may have written them since
            let known = if anew { None } else { store.read("words", &song.uri).filter(|w| *w != Lyrics::Missing) };
            let words = known.unwrap_or_else(|| match lyrics::find(&agent, &song) { Ok(words) => { store.keep("words", &song.uri, &words); words } Err(()) => Lyrics::None });
            post.send(Event::Lyrics(song.uri, words));
        });
    }

    /// The list that plays now, with the order in which it is shown.
    fn playing_list(&self) -> Option<(&List, Sort)> {
        let context = &self.state.now.context;
        let list = self.state.lists.values().find(|l| context_of(&l.uri, &self.state.me.uri) == *context)?;
        Some((list, self.settings.orders.get(&list.uri).copied().unwrap_or_default()))
    }
    fn in_order(&self, back: bool, count: usize) -> Vec<Track> { self.playing_list().map_or(vec![], |(list, order)| self.state.in_order(list, order, back, count)) }
    fn next_in_order(&self, back: bool) -> Option<Track> { self.in_order(back, 1).pop() }
    /// The song at the head of the queue, if the user has put it there.
    fn queued_by_user(&self) -> Option<&Track> { self.state.queue.iter().find(|q| q.1 && Some(&q.0.uri) != self.stale.as_ref()).map(|q| &q.0).filter(|t| Some(&t.uri) != self.ours.as_ref()) }
    /// The last song of the order that the client chooses itself plays, and a mix is to follow it.
    fn ends_here(&self) -> bool {
        let now = &self.state.now;
        self.settings.autoplay && now.repeat == Repeat::Off && self.state.away.is_none() && self.state.with.is_none() && !self.pair.led && self.state.line.is_empty() && self.queued_by_user().is_none()
            && self.playing_list().is_some_and(|(list, order)| self.state.orders(list, order) && list.tracks.iter().any(|t| t.uri == self.state.left_at) && self.state.in_order(list, order, false, 1).is_empty())
    }
    /// The mix by the artist of the song that plays, or of the one before if that is a file; none after an episode.
    fn next_mix(&self) -> Option<String> {
        let now = self.state.now.track.as_ref().filter(|t| !t.uri.starts_with("spotify:episode:"))?;
        let artist = std::iter::once(now).chain(self.trail.iter().rev()).find_map(|t| t.artists.first()?.uri.strip_prefix("spotify:artist:"))?;
        Some(format!("{}{artist}", mixes::MIX))
    }
    /// The mix that follows, if Soloist has stopped because the last song is over.
    fn after_the_end(&self) -> Option<String> {
        let (now, length) = (&self.state.now, self.state.length());
        let over = self.settings.autoplay && self.active && now.playing && now.repeat == Repeat::Off && self.start_uri.is_none() && self.state.next.is_none()
            && self.state.away.is_none() && self.state.with.is_none() && !self.pair.led && length > 0 && self.state.position() + 5000 >= length;
        self.next_mix().filter(|_| over)
    }

    fn queue_ours(&mut self, uri: &str) {
        self.ours = Some(uri.into());
        // the same song once more: nothing tells that it has begun
        if self.between(uri) && self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) { self.state.line.remove(0); }
        let waits = self.stale.take_if(|s| s == uri).is_some(); // from an earlier time
        self.send(if waits { Command::GetQueue } else { Command::Queue(uri.into()) });
    }

    fn find_next(&mut self) {
        if self.state.away.is_some() { // the other device has its own order
            self.state.upcoming = self.state.queue.clone();
            self.state.prev = self.trail.last().cloned();
            self.state.next = if self.state.now.repeat == Repeat::Track { self.state.now.track.clone() } else { self.state.queue.first().map(|q| q.0.clone()) };
            return self.fetch_next();
        }
        self.mix_up();
        // while a file plays, Spotify's own order stands still
        let queue: Vec<(Track, bool)> = self.state.queue.iter().filter(|q| q.1 || self.file.is_none()).cloned().collect();
        self.state.upcoming = upcoming(&queue, [self.ours.as_deref(), self.stale.as_deref()], &self.state.line, self.in_order(false, 50));
        self.state.before = self.in_order(true, 5);
        if self.state.before.is_empty() { self.state.before = self.trail.iter().rev().take(5).cloned().collect(); }
        self.state.prev = self.state.before.first().cloned();
        let ends = self.ends_here();
        if ends { self.state.upcoming.retain(|q| q.1); }
        self.state.next = if self.state.now.repeat == Repeat::Track { self.state.now.track.clone() } else { self.queued_by_user().cloned().or_else(|| self.next_ours()).or_else(|| queue.first().filter(|_| !ends).map(|q| q.0.clone())) };
        self.fetch_next();
    }

    /// The next cover comes from the net in time, so that it can roll in at once.
    fn fetch_next(&self) {
        if let Some(address) = self.state.next.as_ref().map(|t| t.cover_large.clone()).filter(|a| a.starts_with("http") && self.store.bytes("pictures", a).is_none()) {
            let (agent, store) = (self.agent.clone(), self.store.clone());
            self.files.run(move || { picture(&agent, &store, &address); });
        }
    }

    /// Starts a song in its list, on the device that plays now or else on this computer.
    fn start(&mut self, mut context: String, uri: Option<String>, mut ms: u32) {
        self.alone();
        (self.play_when, self.resume) = (None, None);
        // an episode goes on where it was left
        if ms == 0 && let Some(place) = uri.as_ref().filter(|u| u.starts_with("spotify:episode:")).and_then(|u| self.known(u)).map(|t| self.state.place_of(t)) && place != OVER { ms = place; }
        // songs that were started by hand are in a list that lives only as long as they play: then a playlist with this song goes on
        if !can_start(&context) && !self.pair.led && let Some(uri) = &uri { context = self.state.lists.values().find(|l| l.mine && l.tracks.iter().any(|t| t.uri == *uri)).map_or(String::new(), |l| context_of(&l.uri, &self.state.me.uri)); }
        let file = uri.as_ref().and_then(|uri| self.state.files.get(uri)).cloned();
        if file.is_none() && uri.as_ref().is_some_and(|uri| uri.contains(":local:")) { return self.say(no_file()); }
        self.unsoften();
        self.file = None;
        if let Some(uri) = &uri {
            let between = self.between(uri);
            if between && self.state.now.track.as_ref().is_some_and(|t| t.uri == *uri) { self.state.line.remove(0); }
            if let Some(track) = self.known(uri).cloned() { self.leave_song(); self.set_track(track); }
            self.expect(uri.clone());
            if !between { self.state.left_at = uri.clone(); }
        }
        self.state.now.context = context.clone();
        self.state.now.position = Position { ms, at: 0, moving: false };
        self.set_playing(true);
        self.order_rows();
        self.find_next();
        if let Some(file) = file { return self.play_file(&file, ms); }
        let restarting = self.ready != self.sets && self.state.away.is_none() && uri.is_some();
        if std::mem::take(&mut self.gave_up) | restarting { // it plays when Soloist is there
            self.resume = uri.map(|uri| (uri, ms));
            return self.send(Command::GetQueue); // any command makes it try again
        }
        self.begin = if self.state.away.is_none() { ms } else { 0 };
        let songs: Vec<String> = match (&uri, self.state.lists.get(&context)) {
            (Some(uri), Some(list)) if mixes::is_shown_otherwise(&context) => std::iter::once(uri).chain(list.tracks.iter().map(|t| &t.uri).skip_while(|u| *u != uri).skip(1)).cloned().collect(),
            _ => uri.iter().cloned().collect(),
        };
        self.play(move |api, device| match &uri { Some(_) if context.is_empty() || mixes::is_shown_otherwise(&context) => api.play_tracks(&songs, ms, device), uri => api.play(&context, uri.as_deref(), ms, device) });
    }

    fn play_file(&mut self, file: &std::path::Path, ms: u32) {
        self.wish.fetch_add(1, Ordering::Relaxed); // a song of Spotify that has not started yet is not wanted any more
        (self.start_uri, self.ignored) = (None, None);
        if self.follows() { self.send(Command::Pause); }
        self.here();
        self.unfade();
        self.file_number += 1;
        let (post, number) = (self.post.clone(), self.file_number);
        match FileSound::start(file, ms, self.settings.volume, move |ended| post.send(Event::FileDone(number, ended))) {
            Ok(sound) => { self.file = Some(sound); self.state.now.position = Position { ms, at: sky::now_ms() as u64, moving: true }; self.find_next(); }
            Err(error) => {
                system::log(&format!("file: {error:?}"));
                if let Some(track) = &self.state.now.track { self.state.files.remove(&track.uri); } // it is looked for again with the next refresh
                self.stop_clock();
                self.say(no_file());
            }
        }
    }

    /// Asks Spotify to play, one wish after the other. Only the last one counts. A device that has just
    /// started needs a moment until Spotify knows it. If the other device that was playing is gone, it plays here.
    fn play(&mut self, run: impl Fn(&WebApi, &str) -> Reply<()> + Send + 'static) {
        let number = self.wish.fetch_add(1, Ordering::Relaxed) + 1;
        let (api, post, wish) = (self.api.clone(), self.post.clone(), self.wish.clone());
        let (own, mut there) = (self.device.clone(), self.state.away.is_some());
        self.player.run(move || {
            for turn in 0.. {
                if wish.load(Ordering::Relaxed) != number { return; }
                match run(&api, if there { "" } else { &own }) { Err(ApiError::Http(404, _)) if there => there = false, Err(ApiError::Http(404 | 500..=504, _)) if turn < 7 => std::thread::sleep(Duration::from_secs(1)), answer => return post.send(Event::Started(answer)) }
            }
        });
    }

    /// Soloist begins some songs at 0, wherever they were asked to begin.
    fn catch_up(&mut self) {
        if self.begin == 0 || !self.state.now.position.moving { return; }
        let ms = std::mem::take(&mut self.begin);
        if self.state.position() + 3000 < ms { self.seek(ms); }
    }

    /// Until this song plays, everything that is heard still belongs to the one before.
    fn expect(&mut self, uri: String) { (self.start_uri, self.started, self.ignored) = (Some(uri), Instant::now(), None); }

    /// A song was chosen by hand: the shuffle begins anew with it. In the old order the songs that were heard lately stand at the end, just as they were heard.
    fn new_round(&mut self) { if self.state.now.shuffle { self.state.mix.clear(); } }

    fn play_row(&mut self, n: usize) {
        let Some(track) = self.state.track_at(n).cloned() else { return };
        if track.local && !self.state.can_play(&track) { return self.say(no_file()); }
        if !track.playable { return self.say(tr!("Этот трек сейчас недоступен в Spotify", "This track isn't available on Spotify right now")); }
        if let Page::List(uri) = &self.state.page { let context = context_of(uri, &self.state.me.uri); self.new_round(); return self.start(context, Some(track.uri), 0); }
        // rows of the search and of the home page: this one and the ones below it
        let (top, recent) = self.state.tables();
        let (all, n) = if self.state.page == Page::Search { (&self.state.found.tracks[..], n) } else if n < top.len() { (top, n) } else { (recent, n - top.len()) };
        (self.file, self.play_when, self.resume) = (None, None, None);
        let uris: Vec<String> = all[n..].iter().filter(|t| t.playable && !t.local).map(|t| t.uri.clone()).collect();
        self.unsoften();
        self.leave_song();
        self.set_track(track.clone());
        self.expect(track.uri);
        self.state.now.context = String::new();
        self.state.now.position = Position::default();
        self.set_playing(true);
        self.play(move |api, device| api.play_tracks(&uris, 0, device));
    }

    /// Starts a list: a random song with the shuffle, else the first one that is shown.
    fn play_list(&mut self, uri: &str) {
        let context = context_of(uri, &self.state.me.uri);
        self.play_when = None;
        if uri.starts_with(mixes::MIX) && !self.state.lists.contains_key(uri) && let Some(list) = self.store.read("lists", uri) { self.state.lists.insert(uri.into(), list); }
        if uri.starts_with(mixes::MIX) {
            let old = self.fetched.get(uri).is_none_or(|t| t.elapsed() > Duration::from_secs(5)); // a request that failed is soon tried again
            // Spotify knows nothing of this list: without its songs there is only waiting
            if !self.state.lists.contains_key(uri) || old && self.state.lists[uri].snapshot != mixes::today() {
                self.play_when = Some(uri.into());
                self.say(tr!("Собираю микс", "Making the mix"));
                if old { self.refresh(uri); }
                return;
            }
        }
        // Spotify puts other songs into its mixes, also when they are not opened
        if mixes::is_made(uri) && self.state.signed_in && self.fetched.get(uri).is_none_or(|t| t.elapsed() > Duration::from_secs(6 * 3600)) {
            self.play_when = Some(uri.into());
            return self.refresh(uri);
        }
        let Some(list) = self.state.lists.get(uri) else { return self.start(context, None, 0) };
        let rows = view(list, self.settings.orders.get(uri).copied().unwrap_or_default(), "");
        let good: Vec<&Track> = rows.iter().map(|n| &list.tracks[*n]).filter(|t| self.state.can_play(t)).collect();
        // the lists that Spotify itself has made come without their songs: such a one is started as a whole
        if good.is_empty() && (list.kind != "Плейлист" || uri == LIKED) { return self.say(tr!("Здесь пока нечего играть", "Nothing to play here yet")); }
        // by chance, but not the same one again
        let other: Vec<&Track> = good.iter().copied().filter(|t| self.state.now.track.as_ref().is_none_or(|now| now.uri != t.uri)).collect();
        let good = if (self.state.now.shuffle || uri.starts_with(mixes::MIX)) && !other.is_empty() { other } else { good };
        if self.state.now.shuffle { self.state.mix.clear(); } // a new round
        let pick = if good.is_empty() { None } else { Some(good[if self.state.now.shuffle { sky::now_ms() as usize % good.len() } else { 0 }].uri.clone()) };
        self.start(context, pick, 0);
    }

    fn play_pause(&mut self) {
        if self.pair_held() { return; }
        (self.resume, self.play_when) = (None, None);
        if let Some(file) = &self.file {
            if self.state.now.playing { self.soften(false); return self.stop_clock(); }
            if !self.fade.as_ref().is_some_and(|f| f.goes()) { file.volume(0); }
            file.play();
            self.state.now.position = Position { ms: self.state.position(), at: sky::now_ms() as u64, moving: true };
            self.soften(true);
            return self.set_playing(true);
        }
        if self.state.away.is_some() {
            if self.state.now.playing { self.send(Command::Pause); self.stop_clock(); } else { self.send(Command::Play(None)); self.set_playing(true); }
            return;
        }
        if self.state.now.playing { if self.active && self.start_uri.is_none() { self.soften(false); } else { self.send(Command::Pause); } self.stop_clock(); }
        else if self.active && self.start_uri.is_none() && self.state.now.track.as_ref().is_none_or(|t| !t.local) {
            // still fading out: Soloist has not stopped and will not say where the song is
            if let Some(gone) = self.fade.as_ref().filter(|f| f.goes()).map(|f| f.since()) { self.state.now.position = Position { ms: self.state.now.position.ms + gone, at: sky::now_ms() as u64, moving: true }; }
            self.soften(true);
            self.send(Command::Play(None));
            self.set_playing(true);
        }
        else if let Some(track) = &self.state.now.track { self.start(self.state.now.context.clone(), Some(track.uri.clone()), self.state.position()); }
        else if let Page::List(uri) = self.state.page.clone() { self.play_list(&uri); }
    }

    fn skip(&mut self, back: bool) {
        self.alone();
        #[cfg(feature = "demo")]
        if self.demo.is_some() && self.state.away.is_none() {
            // the next row of the page, to look at the change of the song
            let at = self.state.playing_row.filter(|n| *n < 10).unwrap_or(1);
            self.toward = if back { -1.0 } else { 1.0 };
            if let Some(track) = self.state.track_at(if back { at.saturating_sub(1) } else { at + 1 }).cloned() { self.set_track(Track { cover_large: track.cover.clone(), ..track }); self.state.now.position = Position { ms: 0, at: sky::now_ms() as u64, moving: true }; self.dirty = true; }
            return;
        }
        if self.state.away.is_some() {
            if back && self.state.position() > 3000 { return self.seek(0); }
            return self.skip_there(back);
        }
        if !self.active && self.file.is_none() { return; }
        self.unsoften();
        if back {
            if self.state.position() > 3000 { return self.seek(0); }
            self.toward = -1.0;
            return match self.next_in_order(true) { Some(track) => self.start(self.state.now.context.clone(), Some(track.uri), 0), None => { self.file = None; self.send(Command::Previous) } };
        }
        if self.ends_here() {
            if let Some(mix) = self.next_mix() { self.file = None; return self.play_list(&mix); }
            if self.file.take().is_some() { return self.stop_clock(); } // files only: the list is over
        }
        let next = if self.ours.is_none() && self.queued_by_user().is_none() { self.next_ours() } else { None };
        if let Some(next) = next.as_ref().filter(|t| t.local || self.file.is_some()) { return self.start(self.state.now.context.clone(), Some(next.uri.clone()), 0); }
        if self.file.is_some() && self.queued_by_user().is_none() { // the shuffle: Spotify does not know where the file was
            let list = self.playing_list().map(|l| l.0.uri.clone());
            if let Some(uri) = list { return self.play_list(&uri); }
        }
        self.file = None;
        if let Some(next) = next { self.next_waits = true; self.queue_ours(&next.uri); } else { self.send(Command::Next); }
    }

    fn seek(&mut self, ms: u32) {
        self.alone();
        self.before = (ms >= 1000).then_some(ms); // from the very beginning a cut there counts again
        self.state.now.position = Position { ms, at: sky::now_ms() as u64, moving: self.state.now.playing };
        if let Some(file) = &self.file { file.seek(ms); } else if self.follows() { self.send(Command::Seek(ms)); }
        self.touched = None;
        self.dirty = true;
    }

    fn volume(&mut self, volume: u8) {
        if self.state.now.volume == volume { return; }
        if self.state.away.is_some() { return self.volume_there(volume); }
        self.state.now.volume = volume;
        self.settings.volume = volume;
        self.dirty = true;
        if self.fade.is_some() { return; } // it comes to the new volume by itself
        if let Some(file) = &self.file { file.volume(volume); }
        self.send(Command::Volume(volume));
        self.dirty = true;
    }

    // ---------- pages ----------

    fn go(&mut self, page: Page) {
        self.state.leave(page.clone());
        self.show(page);
    }

    fn ask_shelves(&mut self) {
        if self.fetched.get("shelves").is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) { return; }
        self.fetched.insert("shelves".into(), Instant::now());
        self.ask(|api| api.shelves(), Event::Shelves);
    }

    fn history(&mut self, back: bool) {
        self.backward = back;
        if self.state.travel(back) { let page = self.state.page.clone(); self.show(page); }
    }

    fn show(&mut self, page: Page) {
        if page != Page::Search { self.state.add_to = None; }
        self.state.inputs.remove(&Field::Find);
        self.state.focus = None;
        if self.state.setup.waits.is_some() { self.rebind(None); }
        if page == Page::Setup { self.fill_setup(); }
        if page != Page::Profile { self.state.inputs.remove(&Field::Friend); }
        (self.state.doubles, self.anchor) = (false, None);
        self.state.chosen.clear();
        (self.state.scroll, self.scroll_to) = (0.0, 0.0);
        let old = |app: &App, uri: &str| app.fetched.get(uri).is_none_or(|t| t.elapsed() > Duration::from_secs(60));
        match &page {
            Page::List(uri) => {
                self.settings.page = uri.clone();
                self.state.order = self.settings.orders.get(uri).copied().unwrap_or_default();
                if !self.state.lists.contains_key(uri) && let Some(list) = self.store.read("lists", uri) { self.state.lists.insert(uri.clone(), list); self.faces(); self.find_files(); }
                if self.state.signed_in && old(self, uri) { self.refresh(uri); }
                self.learn_kept(uri);
            }
            Page::Home => if self.state.signed_in {
                self.find_mixes();
                self.ask_shelves();
                if self.fetched.get("home").is_none_or(|t| t.elapsed() > Duration::from_secs(300)) { self.fetched.insert("home".into(), Instant::now()); if !self.state.cards.is_empty() { self.ask(|api| api.playlists(), Event::Playlists); self.ask_recent(); } }
            },
            Page::Profile => { self.sum_up(); if self.state.signed_in { self.ask_profile(); } }
            Page::Artist(uri) if self.fetched.get(uri).is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) => { let (uri, name) = (uri.clone(), uri.clone()); self.fetched.insert(uri.clone(), Instant::now()); self.ask(move |api| api.artist(&uri), move |a| Event::Artist(name, a)); }
            _ => {}
        }
        if let Page::Artist(uri) = &page { self.learn_kept(uri); }
        self.state.page = page;
        self.order_rows();
        self.dirty = true;
    }

    fn order_rows(&mut self) {
        let rows = if self.state.doubles { self.state.list().map_or(vec![], |l| crate::order::doubles(&l.tracks).concat()) } else { vec![] };
        let rows = if !rows.is_empty() { rows } else { self.state.doubles = false; self.state.list().map_or(vec![], |l| view(l, self.state.order, self.state.typed(Field::Find))) };
        self.state.playing_row = self.state.list().zip(self.state.now.track.as_ref()).and_then(|(l, now)| rows.iter().position(|n| l.tracks[*n].uri == now.uri));
        self.state.rows = rows;
        self.state.find_owned();
    }

    pub fn search(&mut self) {
        unsafe { let _ = KillTimer(Some(self.window), TYPED); }
        let words = self.state.typed(Field::Search).trim().to_string();
        if let Some(uri) = mixes::from_link(&words) {
            self.state.inputs.remove(&Field::Search);
            return self.act(Action::Open(uri));
        }
        if words.is_empty() { self.state.found = Found::default(); self.dirty = true; } else if words != self.state.found.words { self.state.unfound = false; self.ask(move |api| api.search(&words), Event::Found); }
    }

    // ---------- presses ----------

    pub fn at(&self, x: f32, y: f32) -> Option<Action> {
        match ui::hit(&self.state, x, y) { Some(Action::Words) => self.layers.verses.at(x, y).map(Action::Lyric), action => action }
    }
    fn under(&self) -> Option<Action> { self.at(self.state.mouse.0, self.state.mouse.1) }

    pub fn mouse(&mut self, x: f32, y: f32) {
        self.state.mouse = (x / self.scale(), y / self.scale());
        if let Some(bar) = self.drag { return self.slide(bar); }
        if let Some((x, y)) = self.grip { self.state.pick_at = Some((self.state.mouse.0 - x, self.state.mouse.1 - y)); self.over = true; return; }
        if self.grab.is_some() { return self.pull(); }
        if self.carry() { return; }
        if self.selecting && let Some(field) = self.state.focus { return self.point_at(field, true); }
        self.light_up();
        self.gleam |= self.glass.iter().flatten().any(|g| g.holds(x / self.scale(), y / self.scale()));
        let words = matches!(self.under(), Some(Action::Lyric(_))).then_some(self.state.mouse);
        let layers = &mut self.layers;
        if matches!(layers.verses.point(&layers.composition, words), Ok(true)) { let _ = layers.commit(); }
    }

    // ---------- the parts of a song that are skipped ----------

    /// Listens to a song that was not heard to its end yet, to find its parts.
    fn hear(&mut self, track: &Track) {
        if self.demo.is_some() || track.episode() { return; }
        let playing = self.state.now.playing && (self.active || self.file.is_some()) && self.start_uri.is_none() && self.frozen.is_none();
        let now = || listen::Now { uri: track.uri.clone(), length: track.ms, position: self.state.now.position, playing, volume: if self.fade.is_some() { 0 } else { self.state.now.volume }, cut: self.state.cuts.iter().map(|c| c.1 - c.0).sum(), known: self.parts_known, wave: self.state.wave.clone() };
        if self.parts_known && self.wave_known { self.ear = None; return; }
        if let Some(ear) = self.ear.as_ref().filter(|e| e.hears(&track.uri)) { ear.tell(now()); }
        else if playing && track.ms > 20_000 { self.ear = Some(listen::Ear::listen(now(), self.post.clone())); }
    }

    /// Jumps over a part when the song comes to it.
    fn leap(&mut self, at: u32, length: u32) -> bool {
        let ours = self.follows() || self.file.is_some() || self.demo.is_some();
        if !self.state.now.playing || !ours || self.state.with.is_some() || self.start_uri.is_some() || self.drag == Some(Bar::Progress) { return false; }
        let old = self.state.cutter.as_ref().and_then(|c| c.old);
        let cuts: Vec<Cut> = self.state.cuts.iter().enumerate().filter(|c| Some(c.0) != old).map(|c| *c.1).chain(self.trial).collect();
        if cuts.is_empty() || self.state.away.is_some() && self.unsure(&cuts, at) { return false; }
        let before = self.before.replace(at);
        if let Some((_, to)) = cuts::entered(&cuts, before, at) {
            if to + 1500 < length { self.seek(to); } else if self.state.sleep == Sleep::Song { self.doze(1000); } else if self.state.now.repeat == Repeat::Track { self.seek(0); } else { self.skip(false); }
            return true;
        }
        if let Some(wait) = cuts::wait(&cuts, at).filter(|w| *w < 300) { unsafe { SetTimer(Some(self.window), LEAP, wait.max(10), None); } }
        false
    }

    /// Before the cuts change: Ctrl+Z brings them back.
    fn note_cuts(&mut self) { if let Some(track) = &self.state.now.track { self.done.push(edit::Done::Cuts(track.uri.clone(), self.state.cuts.clone())); } }
    fn keep_cuts(&mut self) {
        self.trial = None;
        if let Some(track) = &self.state.now.track { let uri = track.uri.clone(); self.store.keep("cuts", &uri, &self.state.cuts); self.share_cuts(uri); }
    }

    /// The moment of the song under the mouse; a mark that is not farther than `reach` units attracts it.
    fn under_mouse(&self, reach: f32) -> u32 {
        let length = self.state.length();
        let part = |area: Rect| (self.state.mouse.0 - area.x) / area.w;
        let (area, ms, seen) = match self.state.cutter.as_ref().filter(|c| c.open) {
            Some(cutter) => { let area = ui::cut::wave(&self.state); (area, cutter.at(part(area)), cutter.wide() as u32) }
            None => { let area = player::progress(&self.state); (area, (part(area).clamp(0.0, 1.0) * length as f32) as u32, length) }
        };
        cuts::snap(&self.state.parts.marks, length, ms, (reach / area.w * seen as f32) as u32)
    }

    /// The right button on the bar of the song begins a cut, and pulls it.
    pub fn right_press(&mut self) {
        if self.under() != Some(Action::Slide(Bar::Progress)) || self.state.now.track.is_none() { return; }
        if self.state.mini { return self.say(tr!("Вырезать кусок можно в большом окне", "You can cut out a part in the full-size window")); }
        let ms = self.under_mouse(3.0);
        self.grab = Some(Grab::New(ms));
        self.state.cutter = Some(Cutter { from: ms, to: ms, end: true, ..Default::default() });
        self.dirty = true;
    }

    /// The right button is up again: the window opens with what was pulled, or with the cut or the part of the song under the mouse.
    fn chosen(&mut self) {
        let Some(cutter) = &self.state.cutter else { return };
        let (from, to, at) = (cutter.from, cutter.to, self.under_mouse(0.0));
        let (mut from, mut to, mut old) = (from, to, None);
        if to - from < 2 * cuts::SHORTEST {
            old = self.state.cuts.iter().position(|c| (c.0..c.1).contains(&at));
            (from, to) = old.map_or_else(|| cuts::part(&self.state.parts.marks, self.state.length(), at), |n| self.state.cuts[n]);
        }
        self.state.cutter = Some(Cutter::open(from, to, old, self.state.length()));
        self.state.focus = None;
        self.dirty = true;
    }

    fn choose(&mut self, from: u32, to: u32) {
        let length = self.state.length();
        let Some(cutter) = &mut self.state.cutter else { return };
        (cutter.from, cutter.to) = (from.min(length.saturating_sub(cuts::SHORTEST)), to.min(length).max(from + cuts::SHORTEST));
        // somewhere else entirely: that is another cut, the saved one stays
        if cutter.old.and_then(|n| self.state.cuts.get(n)).is_some_and(|c| cutter.from >= c.1 || cutter.to <= c.0) { cutter.old = None; }
        if self.trial.is_some() { self.trial = Some((cutter.from, cutter.to)); }
        if self.grab.is_some() { cutter.shown = (cutter.from as f32, cutter.to as f32); } // it is in the hand
        self.over = true;
    }

    /// The left button in the window: takes an end of the cut, or begins another one.
    fn take(&mut self) {
        let (ms, near) = (self.under_mouse(0.0), self.near_end());
        let Some(cutter) = &mut self.state.cutter else { return };
        if let Some(end) = near { cutter.end = end; self.grab = Some(Grab::End(end)); } else { self.grab = Some(Grab::Click(ms)); }
        self.dirty = true;
    }

    /// Which end of the cut is under the mouse, so that it can be pulled: false is the beginning.
    pub fn near_end(&self) -> Option<bool> {
        let (area, x, cutter) = (ui::cut::wave(&self.state), self.state.mouse.0, self.state.cutter.as_ref()?);
        let away = |end: u32| (area.x + area.w * cutter.part(end as f32) - x).abs();
        let end = away(cutter.to) < away(cutter.from);
        (away(if end { cutter.to } else { cutter.from }) <= 9.0).then_some(end)
    }

    fn pull(&mut self) {
        let ms = self.under_mouse(if self.state.cutter.as_ref().is_some_and(|c| c.open) { 5.0 } else { 3.0 });
        let Some(cutter) = &self.state.cutter else { return };
        let (from, to) = (cutter.from, cutter.to);
        match self.grab {
            Some(Grab::Look) => {
                let (area, length) = (ui::cut::whole(&self.state), self.state.length());
                let ms = (((self.state.mouse.0 - area.x) / area.w).clamp(0.0, 1.0) * length as f32) as u32;
                if let Some(cutter) = &mut self.state.cutter { cutter.look(ms, length); }
            }
            Some(Grab::End(false)) => self.choose(ms.min(to.saturating_sub(cuts::SHORTEST)), to),
            Some(Grab::End(true)) => self.choose(from, ms.max(from + cuts::SHORTEST)),
            Some(Grab::Click(start)) => if ms.abs_diff(start) as f32 > 4.0 / ui::cut::wave(&self.state).w * cutter.wide() { self.grab = Some(Grab::New(start)); self.pull(); },
            Some(Grab::New(start)) => if let Some(cutter) = &mut self.state.cutter { (cutter.from, cutter.to, cutter.end) = (start.min(ms), start.max(ms), ms >= start); if cutter.open { let (from, to) = (cutter.from, cutter.to); self.choose(from, to); } },
            None => {}
        }
        if self.state.cutter.as_ref().is_some_and(|c| c.open) { self.over = true; } else { self.dirty = true; }
    }

    /// A click on another cut opens that one, anywhere else the song goes on from there.
    fn click_wave(&mut self, ms: u32) {
        if let Some(n) = self.state.cuts.iter().position(|c| (c.0..c.1).contains(&ms)).filter(|n| self.state.cutter.as_ref().is_some_and(|c| c.old != Some(*n))) {
            let (from, to) = self.state.cuts[n];
            (self.state.cutter, self.trial) = (self.state.cutter.as_ref().map(|c| c.other(from, to, Some(n))), None);
            self.dirty = true;
        } else { self.seek(ms); }
    }

    /// Moves the end that was touched last.
    fn nudge(&mut self, by: i32) {
        let Some(cutter) = &self.state.cutter else { return };
        let (from, to) = (cutter.from, cutter.to);
        if cutter.end { self.choose(from, to.saturating_add_signed(by).max(from + cuts::SHORTEST)); } else { self.choose(from.saturating_add_signed(by).min(to.saturating_sub(cuts::SHORTEST)), to); }
        let length = self.state.length();
        if let Some(cutter) = &mut self.state.cutter { cutter.follow(length); }
    }

    /// Alt+S: the first press marks the beginning, the second the end, as in the plugin.
    pub fn mark_cut(&mut self) {
        if self.state.now.track.is_none() || self.state.mini { return; }
        let at = self.state.position();
        match self.marked.take().filter(|from| at > from + cuts::SHORTEST) {
            None => { self.marked = Some(at); self.say(&trf!("Начало: {}. Alt+S ещё раз отметит конец", "Start: {}. Press Alt+S again to mark the end", cuts::time(at))); }
            Some(from) => { self.state.cutter = Some(Cutter::open(from, at, None, self.state.length())); self.dirty = true; }
        }
    }

    fn slide(&mut self, bar: Bar) {
        let part = |area: Rect, across: bool| if across { ((self.state.mouse.0 - area.x) / area.w).clamp(0.0, 1.0) } else { ((self.state.mouse.1 - area.y) / area.h).clamp(0.0, 1.0) };
        match bar {
            Bar::Progress => { let ms = self.under_mouse(3.0); self.state.now.position = Position { ms, at: 0, moving: false }; }
            Bar::Fade => if let Some(area) = self.state.hits.iter().find(|h| h.1 == Action::Slide(bar)).map(|h| h.0.grow(-6.0)) {
                self.settings.fade = (part(area, true) * FADE as f32 / 100.0).round() as u16 * 100;
                self.state.setup.fade = self.settings.fade;
            },
            Bar::Flow => if let Some(area) = self.state.hits.iter().find(|h| h.1 == Action::Slide(bar)).map(|h| h.0.grow(-6.0)) {
                self.state.setup.follow_flow = (part(area, true) * 12.0).round() as u32 * 1000;
            },
            Bar::Hue | Bar::Shade => if let Some(area) = self.state.hits.iter().find(|h| h.1 == Action::Slide(bar)).map(|h| h.0.grow(-ui::setup::REACH)) {
                let at = (part(area, true), part(area, false));
                self.color(bar, at);
            },
            Bar::Volume => { let v = (part(player::volume(&self.state), true) * 100.0).round() as u8; self.volume(v); }
            Bar::Side => { self.touched = Some(Instant::now()); let to = part(ui::side::track(ui::side::lyrics_area(&self.state)), false) * self.side_end(); if self.reading() { return self.read(to, true); } self.side_to = to; self.state.side_scroll = to; }
        }
        self.dirty = true;
    }

    pub fn press(&mut self) {
        self.pressed = self.under();
        if self.state.setup.waits.is_some() && !matches!(self.pressed, Some(Action::Rebind(_))) { self.rebind(None); }
        if self.pressed == Some(Action::MovePick) { let area = ui::front::pick_area(&self.state, &self.assets); (self.pressed, self.grip) = (None, Some((self.state.mouse.0 - area.center().0, self.state.mouse.1 - area.y))); return; }
        let row = ui::under(&self.state).into_iter().find(|a| matches!(a, Action::Row(_) | Action::QueueRow(_)));
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        if let Some(Action::Row(n)) = row && (down(VK_CONTROL) || down(VK_SHIFT)) { self.pressed = None; return self.choose_row(n, down(VK_CONTROL), down(VK_SHIFT)); }
        self.held = row.map(|a| (self.state.mouse, a));
        if self.pressed == Some(Action::Wave) { return self.take(); }
        if self.pressed == Some(Action::Look) { self.grab = Some(Grab::Look); return self.pull(); }
        if let Some(Action::Slide(bar)) = self.pressed { self.drag = Some(bar); return self.slide(bar); }
        if let Some(Action::Focus(field)) = self.pressed {
            // the third press selects everything, as in a browser
            let third = self.doubled.take().is_some_and(|t| t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128);
            self.pressed = None;
            if self.state.focus != Some(field) { self.act(Action::Focus(field)); if field == Field::Hex { return; } } // the whole colour is chosen: another one is put in at once
            if !third { self.selecting = true; self.point_at(field, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0); } else { self.act(Action::Focus(field)); }
            return;
        }
        if !matches!(self.pressed, Some(Action::Focus(_) | Action::Nothing | Action::SaveDetails | Action::SaveSong | Action::PickCover | Action::PasteCover | Action::Found(_))) && self.state.focus.is_some() { self.state.focus = None; self.dirty = true; }
    }

    /// Puts the caret of a field where the mouse is.
    fn point_at(&mut self, field: Field, select: bool) {
        let x = self.state.mouse.0;
        let to = self.fields.iter().find(|f| f.0 == field).map_or(0, |(_, left, style, text)| self.assets.letter_at(text, *style, x - left));
        self.state.inputs.entry(field).or_default().go(to, select);
        self.dirty = true;
    }

    /// Lets the caret blink: it is seen at once after everything that is typed, and not while another program is in front.
    fn watch_caret(&mut self) {
        let now = self.state.focus.filter(|_| self.in_front).map(|field| (field, self.state.inputs.get(&field).cloned().unwrap_or_default()));
        if now == self.caret { return; }
        self.state.caret_hidden = now.is_none();
        unsafe { match GetCaretBlinkTime() { pause if now.is_some() && pause != u32::MAX && pause > 0 => { SetTimer(Some(self.window), CARET, pause, None); } _ => { let _ = KillTimer(Some(self.window), CARET); } } }
        self.caret = now;
    }
    pub fn blink(&mut self) { self.state.caret_hidden = !self.state.caret_hidden; self.dirty = true; }
    pub fn leave(&mut self) { self.in_front = false; self.selecting = false; self.dirty |= self.state.focus.is_some(); }

    pub fn release(&mut self) {
        if self.grip.take().is_some() || std::mem::take(&mut self.selecting) || self.let_go() { return; }
        if let Some(grab) = self.grab.take() { if let Grab::Click(ms) = grab { self.click_wave(ms); } return; }
        if let Some(bar) = self.drag.take() { match bar { Bar::Progress => { let ms = self.state.now.position.ms; self.seek(ms); } Bar::Fade => self.keep_settings(), Bar::Flow => if self.state.setup.follow_flow != self.flow { self.restart_sound(Some(crate::account::Follow { flow: self.state.setup.follow_flow, gapless: self.state.setup.gapless })); }, Bar::Hue | Bar::Shade => self.painted(), _ => {} } return; }
        if let Some(action) = self.pressed.take() && action != Action::Columns && self.under().as_ref() == Some(&action) {
            if let Action::Row(n) = action { self.choose_row(n, false, false) } else { self.act(action) }
        }
    }

    pub fn double(&mut self) {
        match self.under() {
            Some(Action::Row(n)) => self.play_row(n),
            Some(Action::Wave) => { let (from, to) = cuts::part(&self.state.parts.marks, self.state.length(), self.under_mouse(0.0)); self.choose(from, to); }
            Some(Action::Focus(field)) => { self.press(); self.selecting = false; self.state.inputs.entry(field).or_default().select_word(); self.doubled = Some(Instant::now()); }
            _ => self.press(),
        }
    }
    pub fn right_click(&mut self) { if self.grab.take().is_some() { return self.chosen(); } match self.under() { Some(Action::Row(n) | Action::PlayRow(n)) => self.act(Action::RowMenu(n)), Some(Action::Mate(id)) => self.act(Action::FriendMenu(id)), Some(Action::CloseMenu) => self.act(Action::CloseMenu), Some(Action::SortBy(_) | Action::Columns) => self.act(Action::Columns),
        _ if self.state.mouse.0 > ui::columns(&self.state).side && (ui::TOP..340.0).contains(&self.state.mouse.1) => self.act(Action::TrackMenu), _ => {} } }

    pub fn wheel(&mut self, steps: f32) {
        if self.state.cutter.is_some() {
            let (area, x, length) = (ui::cut::wave(&self.state), self.state.mouse.0, self.state.length());
            if let Some(cutter) = &mut self.state.cutter { cutter.zoom(steps, ((x - area.x) / area.w).clamp(0.0, 1.0), length); }
            self.over = true;
            return;
        }
        if self.state.menu.is_some() || self.state.dialog || self.state.ask_update || self.state.editing.is_some() || self.state.finder.is_some() { return; }
        self.frame = if self.moving() { self.frame } else { Instant::now() };
        if self.state.strip || self.under() == Some(Action::Slide(Bar::Volume)) { let v = (self.state.now.volume as f32 + steps * 5.0).clamp(0.0, 100.0) as u8; return self.volume(v); }
        if self.state.mini || self.state.cinema || self.state.mouse.0 > ui::columns(&self.state).side - 16.0 { self.touched = Some(Instant::now()); if self.reading() { self.read(self.side_to - steps * WHEEL, false); } else { self.side_to = (self.side_to - steps * WHEEL).clamp(0.0, self.side_end()); } }
        else { self.scroll_to = (self.scroll_to - steps * WHEEL).clamp(0.0, self.page_end()); }
    }

    /// Scrolls the lyrics by hand.
    fn read(&mut self, to: f32, at_once: bool) {
        let layers = &mut self.layers;
        if let Ok(at) = layers.verses.scroll(&layers.composition, &self.assets, to, at_once) { (self.state.side_scroll, self.side_to) = (at, at); }
        let _ = layers.commit();
    }

    fn open_menu(&mut self, items: Vec<(&str, &'static str, bool, Action)>) {
        self.state.menu = Some(Menu { at: self.state.mouse, items: items.into_iter().map(|(words, icon, on, action)| Item { words: words.into(), icon, on, action }).collect() });
        self.state.focus = None;
    }

    /// Shows the open list in another order; it also goes on playing in this one.
    fn sort(&mut self, sort: Sort) {
        let Page::List(uri) = &self.state.page else { return };
        self.settings.orders.insert(uri.clone(), sort);
        if !self.state.now.shuffle { self.state.mix.clear(); }
        self.state.order = sort;
        self.order_rows();
        self.find_next();
        self.keep_settings();
    }

    fn track_menu(&mut self, track: &Track) {
        let saved = self.state.now.saved && self.state.now.track.as_ref().is_some_and(|t| t.uri == track.uri);
        let mut items = vec![(tr!("В очередь", "Add to queue"), "addqueue16", false, Action::Enqueue(vec![track.uri.clone()])), (tr!("Добавить в плейлист", "Add to playlist"), "addto16", false, Action::PickPlaylist(vec![track.uri.clone()]))];
        items.push(if saved { (tr!("Убрать из любимых", "Remove from Liked Songs"), "saved16", false, Action::Save) } else { (tr!("В любимые", "Add to Liked Songs"), "save16", false, Action::SaveTrack(vec![track.uri.clone()])) });
        if let Some(list) = self.state.list() && list.mine && list.uri.contains(":playlist:") { items.push((tr!("Убрать из этого плейлиста", "Remove from this playlist"), "trash16", false, Action::RemoveTrack(list.uri.clone(), track.uri.clone()))); }
        if let Some(artist) = track.artists.first() && !artist.uri.is_empty() { items.push((tr!("Исполнитель", "Artist"), "artist16", false, Action::Open(artist.uri.clone()))); }
        if !track.album.uri.is_empty() { items.push((tr!("Альбом", "Album"), "album16", false, Action::Open(track.album.uri.clone()))); }
        items.push((tr!("Копировать ссылку", "Copy link"), "link16", false, Action::Copy(track.uri.clone())));
        if track.episode() {
            items.remove(2);
            items.retain(|i| !matches!(i.3, Action::Open(_)));
            items.insert(2, (tr!("Подкаст", "Podcast"), "artist16", false, Action::Open(track.album.uri.clone())));
        }
        if track.local {
            items = if self.state.can_play(track) { vec![(tr!("В очередь", "Add to queue"), "addqueue16", false, Action::Enqueue(vec![track.uri.clone()])), (tr!("Название, артист и обложка", "Title, artist and cover"), "pencil16", false, Action::EditSong(track.uri.clone()))] } else { vec![(no_file(), "folder16", false, Action::Nothing)] };
            if own::is_own(&track.uri) && let Some(list) = self.state.list() { items.push((if list.uri == OWN { tr!("Убрать из локальных треков", "Remove from local tracks") } else { tr!("Убрать из этого плейлиста", "Remove from this playlist") }, "trash16", false, Action::RemoveTrack(list.uri.clone(), track.uri.clone()))); }
        }
        self.open_menu(items);
    }

    pub fn act(&mut self, action: Action) {
        self.dirty = true;
        if self.install(&action) { return; }
        let menu = self.state.menu.take();
        if menu.is_some() && action == Action::CloseMenu { return; }
        match action {
            Action::Home => self.go(Page::Home),
            Action::Profile | Action::Span(_) | Action::FriendsOn | Action::FriendsOff | Action::FriendsShown | Action::CopyCode | Action::LinkPhone | Action::AddFriend | Action::AddOwner | Action::PlayFriend(_) | Action::With(_) | Action::Mate(_) | Action::FriendMenu(_) | Action::DropFriend(_) => self.social(action),
            Action::Keep(_) | Action::NewPlaylist(_) | Action::DropList(_) | Action::DropListNow(_) => self.library(action),
            Action::Jump(seconds) => { let end = self.state.now.track.as_ref().map_or(0, |t| t.ms.saturating_sub(1000)); self.seek(self.state.position().saturating_add_signed(seconds * 1000).min(end)); }
            Action::Older(uri) => if let Some(list) = self.state.lists.get(&uri).cloned() { self.ask(move |api| api.older(&list), move |answer| Event::List(uri, 0, answer)); },
            Action::UnderMenu => self.under_menu(),
            Action::Under(meaning) => self.switch_under(meaning),
            Action::Counted(span) => { self.state.counted_span = span; self.sum_up(); }
            Action::Again(n) => if let Some((track, _)) = self.state.counted.as_ref().and_then(|c| c.tracks.get(n)).cloned() { self.start(track.album.uri.clone(), Some(track.uri), 0); },
            Action::SleepMenu => self.sleep_menu(),
            Action::Sleep(minutes) => self.sleep(minutes),
            Action::SleepSong => self.sleep_song(),
            Action::Back => self.history(true),
            Action::Forward => self.history(false),
            Action::Open(uri) if uri.starts_with(mixes::RELEASE) => { let old = uri.clone(); self.ask(move |api| api.find_release(&uri), move |found| Event::ReleaseIs(old, found)); }
            Action::Open(uri) if uri.contains(":artist:") => self.go(Page::Artist(uri)),
            Action::Open(uri) if !uri.is_empty() => self.go(Page::List(uri)),
            Action::Focus(field) => {
                if field == Field::Search { if self.state.page != Page::Search { self.go(Page::Search); } }
                self.state.inputs.entry(field).or_default().select_all();
                self.state.focus = Some(field);
            }
            Action::Add => if let Some(list) = self.state.list() {
                let list = Named { name: list.title().into(), uri: list.uri.clone() };
                self.go(Page::Search);
                self.state.add_to = Some(list);
                self.act(Action::Focus(Field::Search));
            },
            Action::RowAdd(n) => if let (Some(list), Some(track)) = (self.state.add_to.clone(), self.state.track_at(n).cloned()) { self.act(Action::AddTo(list.uri, vec![track.uri])); },
            Action::AddTo(list, uris) => self.add_to(&list, uris),
            Action::RemoveTrack(list, uri) => {
                let rows = self.state.lists.get(&list).map_or(vec![], |l| l.tracks.iter().enumerate().filter(|t| t.1.uri == uri).map(|t| t.0).collect());
                self.remove_rows(&list, rows);
            }
            Action::RemoveChosen => if self.state.can_edit() && let Page::List(uri) = self.state.page.clone() { let rows = self.state.chosen.iter().copied().collect(); self.remove_rows(&uri, rows); } else { self.say(tr!("Убирать треки можно только из своего плейлиста", "You can only remove tracks from your own playlist")); },
            Action::ChooseNone => { self.choose_none(); }
            Action::Doubles => self.find_doubles(),
            Action::Found(n) => self.quick_take(n),
            Action::Drop(_) => {}
            Action::Around(around) => { (self.state.around, self.settings.around) = (around, around); self.keep_settings(); }
            Action::StarsBeat => { self.state.stars_beat ^= true; self.settings.stars_beat = self.state.stars_beat; self.keep_settings(); if !self.state.stars_beat { let _ = self.layers.sky.beat(0.0); } }
            Action::Rebind(n) => { let waits = self.state.setup.waits == Some(n); self.rebind(if waits { None } else { Some(n) }) }
            Action::KeysBack => { self.settings.keys = COMBOS; self.take_keys(); self.fill_setup(); self.keep_settings(); }
            Action::ThemesFolder => system::open(&self.folder.join("themes").to_string_lossy()),
            Action::Behind => if self.state.cutter.is_some() { self.act(Action::CloseCut) } else { self.act(Action::CloseDialog) },
            Action::Settings => if self.state.page == Page::Setup { self.history(true) } else { self.go(Page::Setup) },
            Action::Tab(tab) => { self.state.setup.tab = tab; if self.state.setup.waits.is_some() { self.rebind(None); } (self.state.scroll, self.scroll_to) = (0.0, 0.0); }
            Action::Remove => {
                let Some((track, list)) = self.state.now.track.clone().zip(self.playing_list().map(|l| l.0.clone())) else { return self.say(tr!("Трек играет не из твоего плейлиста", "This track isn't playing from your playlist")) };
                if list.uri != LIKED && (!list.mine || !list.uri.contains(":playlist:")) { return self.say(tr!("Убрать трек можно только из своего плейлиста", "You can only remove a track from your own playlist")); }
                // the next song is started by its name: Spotify would look for it from the place of this one, which is not in the list any more
                let next = if self.state.away.is_none() { self.next_ours() } else { None }.or_else(|| self.state.queue.first().map(|q| q.0.clone())).filter(|t| t.uri != track.uri);
                match next { Some(next) if self.queued_by_user().is_none() => self.start(self.state.now.context.clone(), Some(next.uri), 0), _ => self.skip(false) }
                self.act(Action::RemoveTrack(list.uri, track.uri));
            }
            Action::Save => if let Some(track) = self.state.now.track.clone() { 
                let on = !self.state.now.saved;
                self.state.now.saved = on;
                let change = if on { Change::Added(vec![track.clone()]) } else { Change::Removed(track.uri.clone()) };
                self.ask(move |api| api.save(&[track.uri], on), move |done| Event::Changed(LIKED.into(), done, change));
            },
            Action::SaveTrack(uris) => {
                if self.state.now.track.as_ref().is_some_and(|t| uris.contains(&t.uri)) { self.state.now.saved = true; }
                let tracks: Vec<Track> = uris.iter().filter_map(|uri| self.known(uri).or(self.state.now.track.as_ref().filter(|t| t.uri == *uri)).cloned()).collect();
                if tracks.is_empty() { return; }
                self.ask(move |api| api.save(&uris, true), |done| Event::Changed(LIKED.into(), done, Change::Added(tracks)));
            }
            Action::Enqueue(uris) => { let uris = if uris.is_empty() { self.chosen_songs() } else { uris }; self.enqueue(&uris) }
            Action::Copy(uri) => { let mut parts = uri.rsplit(':'); let (id, kind) = (parts.next().unwrap_or(""), parts.next().unwrap_or("")); system::copy(&format!("https://open.spotify.com/{kind}/{id}")); self.say(tr!("Ссылка скопирована", "Link copied")); }
            Action::PickPlaylist(uris) => {
                let uris = if uris.is_empty() { self.chosen_songs() } else { uris };
                let mine: Vec<Card> = self.state.cards.iter().filter(|c| c.mine == self.state.me.uri).take(18).cloned().collect();
                let new = (tr!("Новый плейлист", "New playlist"), "plus16", false, Action::NewPlaylist(uris.clone()));
                self.open_menu(std::iter::once(new).chain(mine.iter().map(|c| (c.name.as_str(), "note16", false, Action::AddTo(c.uri.clone(), uris.clone())))).collect());
            }
            Action::RowMenu(n) if self.state.chosen.len() > 1 && self.state.rows.get(n).is_some_and(|r| self.state.chosen.contains(r)) => self.chosen_menu(),
            Action::RowMenu(n) => if let Some(track) = self.state.track_at(n).cloned() { self.track_menu(&track); },
            Action::TrackMenu => if let Some(track) = self.state.now.track.clone() { self.track_menu(&track); },
            Action::ListMenu => if let Some(list) = self.state.list() {
                let (uri, own) = (list.uri.clone(), list.mine);
                let mut items = vec![(tr!("Создать микс", "Create mix"), "mix16", false, Action::Mix)];
                if own { items.extend([(tr!("Добавить треки", "Add tracks"), "plus16", false, Action::Add), (tr!("Найти дубли", "Find duplicates"), "search16", false, Action::Doubles), (tr!("Название и сведения", "Name and details"), "pencil16", false, Action::Details)]); }
                if uri.starts_with("spotify:") { items.push((tr!("Копировать ссылку", "Copy link"), "link16", false, Action::Copy(uri.clone()))); }
                if self.state.is_theirs(&uri) { items.push((tr!("Удалить плейлист", "Delete playlist"), "trash16", false, Action::DropList(uri))); }
                self.open_menu(items);
            },
            Action::ListArrow => if let Some(list) = self.state.list() {
                let kept = list.tracks.iter().filter(|t| self.state.cached.contains(&t.uri)).count();
                let words = trf!("Уже в кэше: {} из {}. Остальные лягут туда, когда сыграют", "Already in the cache: {} of {}. The rest get there once they are played", kept, list.tracks.len());
                self.say(&words);
            },
            Action::OrderMenu => { let now = self.state.order; self.open_menu(Order::ALL.map(|o| (o.words(), "", o == now.by, Action::SetOrder(o))).to_vec()); }
            Action::SetOrder(order) => self.sort(order.into()),
            Action::SortBy(order) => self.sort(if order == Order::Own { order.into() } else { self.state.order.pressed(order) }),
            // the menu stays open, so that several columns can be chosen
            Action::Columns | Action::Column(_) => {
                if let Action::Column(what) = action { self.state.columns[what as usize] ^= true; self.settings.columns = self.state.columns; self.keep_settings();
                    let hidden = self.state.columns[what as usize] && what != Column::Length && self.state.list().is_some_and(|l| !ui::playlist::table(&self.state, l).cells.iter().any(|c| c.0 == what));
                    if hidden { self.say(&trf!("«{}» появится, когда окно станет шире", "\"{}\" will appear when the window is wider", what.words())); } else { self.hush(); }
                }
                let items = std::iter::once((tr!("Столбцы", "Columns"), "", false, Action::Columns)).chain(Column::ALL.map(|c| (c.words(), "", self.state.columns[c as usize], Action::Column(c)))).collect();
                self.open_menu(items);
                if let (Some(old), Some(new)) = (menu, &mut self.state.menu) && matches!(action, Action::Column(_)) { new.at = old.at; }
            }
            Action::Details => if let Some((name, about)) = self.state.list().map(|l| (l.name.clone(), l.description.clone())) {
                self.state.inputs.insert(Field::Name, Input::with(&name));
                self.state.inputs.insert(Field::About, Input::with(&about));
                (self.state.making, self.state.dialog, self.state.focus) = (None, true, Some(Field::Name));
            },
            Action::SaveDetails => {
                let (name, about) = (self.state.typed(Field::Name).trim().to_string(), self.state.typed(Field::About).trim().to_string());
                if name.is_empty() { return self.say(tr!("Название не может быть пустым", "The name can't be empty")); }
                (self.state.dialog, self.state.focus) = (false, None);
                if let Some(songs) = self.state.making.take() { return self.make_playlist(songs, name, about); }
                let Page::List(uri) = self.state.page.clone() else { return };
                let (list, change) = (uri.clone(), Change::Edited(name.clone(), about.clone()));
                self.ask(move |api| api.edit(&uri, &name, &about), move |done| Event::Changed(list, done, change));
            }
            Action::CloseDialog => { (self.state.dialog, self.state.ask_update, self.state.editing, self.state.finder) = (false, false, None, None); self.state.focus = None; }

            Action::EditSong(uri) => if let Some(track) = self.known(&uri).cloned() {
                self.state.inputs.insert(Field::Song, Input::with(&track.name));
                self.state.inputs.insert(Field::Singer, Input::with(&track.artist_names()));
                (self.state.editing, self.state.focus) = (Some((uri, track.cover_large)), Some(Field::Song));
            },
            Action::PickCover => if let Some((uri, _)) = self.state.editing.clone() { let post = self.post.clone(); own::choose_picture(self.window.0 as isize, move |path| post.send(Event::Cover(uri, std::fs::read(path).ok().map(|b| (String::new(), b))))); },
            Action::PasteCover => if !self.paste_cover() { self.say(tr!("Сначала скопируй картинку или ссылку на неё", "First copy a picture or a link to it")); },
            Action::SaveSong => {
                let (name, artist) = (self.state.typed(Field::Song).trim().to_string(), self.state.typed(Field::Singer).trim().to_string());
                if name.is_empty() { return self.say(tr!("Название не может быть пустым", "The name can't be empty")); }
                let Some((uri, cover)) = self.state.editing.take() else { return };
                self.state.focus = None;
                let file = self.state.files.get(&uri).cloned().unwrap_or_default();
                let old = self.known(&uri).map(|t| (t.name.clone(), t.artist_names()));
                let renamed = old.is_none_or(|old| old != (name.clone(), artist.clone()));
                self.own.looks.insert(uri.clone(), own::Look { name, artist, cover, file });
                self.own_files();
                if renamed && let Some(track) = self.known(&uri).cloned() { self.find_words(track, true); }
                self.say(tr!("Сохранено", "Saved"));
            }
            Action::Shift(by) => if let Some(track) = &self.state.now.track { self.state.shift = (self.state.shift + by).clamp(-9900, 9900); self.store.keep("shifts", &track.uri, &self.state.shift); },

            Action::PlayPause => self.play_pause(),
            Action::PlayRow(n) => if self.state.track_at(n).zip(self.state.now.track.as_ref()).is_some_and(|(a, b)| a.uri == b.uri) { self.play_pause() } else { self.play_row(n) },
            Action::PlayList(uri) => if self.state.now.context == context_of(&uri, &self.state.me.uri) && self.state.now.track.is_some() { self.play_pause() } else { self.play_list(&uri) },
            Action::Mix => if let Page::List(uri) = self.state.page.clone() { self.state.now.shuffle = true; self.send(Command::Shuffle(true)); self.play_list(&uri); },
            Action::Previous => self.skip(true),
            Action::Next => self.skip(false),
            Action::Before => if self.state.away.is_some() { self.skip_there(true) } else if self.demo.is_some() { self.skip(true) } else if let Some(track) = self.state.prev.clone() { self.start(self.state.now.context.clone(), Some(track.uri), 0) },
            Action::Shuffle => { let on = !self.state.now.shuffle; self.state.now.shuffle = on; self.send(Command::Shuffle(on)); self.state.mix.clear(); self.find_next(); }
            Action::Repeat => {
                let mode = match self.state.now.repeat { Repeat::Off => Repeat::Context, Repeat::Context => Repeat::Track, Repeat::Track => Repeat::Off };
                self.state.now.repeat = mode;
                self.send(Command::Repeat(mode));
                self.say(match mode { Repeat::Off => tr!("Повтор выключен", "Repeat is off"), Repeat::Context => tr!("Повтор всего списка", "Repeating the whole list"), Repeat::Track => tr!("Повтор трека", "Repeating this track") });
            }
            Action::Mute => { let back = self.mute.take(); if self.state.now.volume > 0 { self.mute = Some(self.state.now.volume); self.volume(0); } else { self.volume(back.unwrap_or(50)); } }
            Action::Lyric(ms) => self.seek(ms.saturating_add_signed(self.state.shift)),
            Action::ShowPlaying => match self.state.playing_row {
                Some(n) => { self.frame = Instant::now(); self.scroll_to = (ui::playlist::FIRST - ui::TOP + (n as f32 + 0.5) * ui::playlist::ROW - ui::page_area(&self.state).h / 2.0).clamp(0.0, self.page_end()); }
                None => { let list = self.playing_list().map(|l| l.0.uri.clone()); if let Some(uri) = list { self.go(Page::List(uri)); if self.state.playing_row.is_some() { let _ = self.draw(); self.act(Action::ShowPlaying); } } }
            },
            Action::FoldLyrics => { self.state.lyrics_folded = !self.state.lyrics_folded; self.settings.folded = self.state.lyrics_folded; }
            Action::ShowLyrics if self.state.side == Side::Lyrics && !self.state.lyrics_folded && !self.state.mini => self.act(Action::Cinema),
            Action::SaveCut => if let Some(cutter) = self.state.cutter.take() {
                self.note_cuts();
                if let Some(old) = cutter.old { self.state.cuts.remove(old); }
                cuts::add(&mut self.state.cuts, (cutter.from, cutter.to));
                self.keep_cuts();
                self.say(tr!("Готово: этот кусок будет пропускаться", "Done: this part will be skipped"));
            },
            Action::DeleteCut => if let Some(old) = self.state.cutter.take().and_then(|c| c.old) { self.note_cuts(); self.state.cuts.remove(old); self.keep_cuts(); self.say(tr!("Кусок снова будет играть. Ctrl+Z вернёт вырезку", "This part will play again. Ctrl+Z brings the cut back")); },
            Action::TryCut => if let Some(cutter) = &self.state.cutter {
                let (from, to) = (cutter.from, cutter.to);
                self.seek(from.saturating_sub(3000));
                (self.before, self.trial) = (from.checked_sub(3000), Some((from, to)));
                if !self.state.now.playing { self.play_pause(); }
            },
            Action::CutEnd(end) => { let length = self.state.length(); if let Some(cutter) = &mut self.state.cutter { cutter.near(end, length); } }
            Action::CloseCut => (self.state.cutter, self.trial) = (None, None),
            Action::Cinema => self.cinema(!self.state.cinema),
            Action::ShowLyrics => { self.show_side(Side::Lyrics); self.state.lyrics_folded = false; self.settings.folded = false; }
            Action::ShowQueue => { self.show_side(if self.state.side == Side::Queue { Side::Lyrics } else { Side::Queue }); self.send(Command::GetQueue); }
            Action::ShowDevices => { if self.state.cinema { self.cinema(false); } self.show_side(if self.state.side == Side::Devices { Side::Lyrics } else { Side::Devices }); self.ask(|api| api.devices(), Event::Devices); }
            Action::QueueRow(n) => self.play_next(n),
            Action::Device(id) => {
                let name = self.state.devices.iter().find(|d| d.id == id).map_or(String::new(), |d| d.name.clone());
                self.ask(move |api| { api.move_to(&id)?; std::thread::sleep(Duration::from_millis(800)); api.devices() }, Event::Devices);
                self.say(&trf!("Переключаю на «{name}»", "Switching to \"{name}\""));
            }

            Action::Paint | Action::NewTheme | Action::PaintPart(_) | Action::PaintStars | Action::PaintDone | Action::PaintBack | Action::DropTheme(_) | Action::SendTheme(_) | Action::TakeTheme => self.paint(action),
            Action::CopyWords(words) => { system::copy(words); self.say(tr!("Скопировано", "Copied")); }
            Action::SetTheme(name) => { self.state.setup.paint = None; self.settings.theme = name; self.read_theme(); self.fill_setup(); self.keep_settings(); }
            Action::Language => { self.settings.english ^= true; crate::words::choose(self.settings.english); self.hush(); self.keep_settings(); }
            Action::SetQuality(quality) => if quality != self.settings.quality {
                self.settings.quality = quality;
                self.restart_sound(None);
            },
            Action::Normalize => { self.settings.normalize ^= true; self.restart_sound(None); }
            Action::Level(level) => if level != self.settings.level { self.settings.level = level; self.restart_sound(None); },
            Action::Output(id) => if id != self.settings.device { self.settings.device = id; self.restart_sound(None); },
            Action::Exclusive => { self.settings.exclusive ^= true; self.restart_sound(None); }
            Action::CacheSize(gb) => if gb != self.settings.cache_gb { self.settings.cache_gb = gb; self.restart_sound(None); },
            Action::Autoplay => { self.settings.autoplay ^= true; self.state.setup.autoplay = self.settings.autoplay; self.keep_settings(); self.find_next(); }
            Action::Gapless => self.restart_sound(Some(crate::account::Follow { flow: self.flow, gapless: !self.state.setup.gapless })),
            Action::StartWith(start) => self.start_with(start),
            Action::PickStart => (self.state.picking, self.state.pick_at) = (true, None),
            Action::DropStart => self.state.picking = false,
            Action::KeepStart => {
                let start = Start::at(self.state.page.clone(), self.state.page_name());
                self.state.picking = false;
                self.start_with(start);
                let name = self.state.page_name();
                let words = if name.is_empty() { tr!("При запуске откроется эта страница", "This page will open at start").to_string() } else { trf!("При запуске откроется: {name}", "Will open at start: {name}") };
                self.say(&words);
            }
            Action::MovePick => {}
            Action::DiscordAll(all) => { (self.settings.discord_all, self.state.setup.discord_all) = (all, all); self.keep_settings(); }
            Action::Autostart => { system::autostart(Some(!system::autostart(None))); self.fill_setup(); }
            Action::CacheFolder => system::open(&crate::soloist::cache(&self.folder.join("soloist")).to_string_lossy()),
            Action::Account => { let name = if self.state.me.name.is_empty() { tr!("Аккаунт", "Account") } else { &self.state.me.name }.to_string(); self.open_menu(vec![(&name, "person16", false, Action::Nothing), (tr!("Выйти из аккаунта", "Log out"), "exitfull16", false, Action::SignOut), (&format!("v{}", crate::update::MINE), "", false, Action::Nothing)]); }
            Action::SignOut => { self.api.sign_out(); system::keep_secret(&system::name(), ""); self.state.signed_in = false; }
            Action::SignIn => {
                let client = self.state.typed(Field::Client).trim().to_string();
                if client.len() != 32 { return self.say(tr!("Client ID это 32 буквы и цифры со страницы приложения", "A Client ID is 32 letters and digits from your app's page")); }
                self.say(tr!("Жду вход в браузере", "Waiting for you to log in in the browser"));
                self.ask(move |api| api.sign_in(&client, system::open), Event::SignedIn);
            }
            Action::SaveKey => {
                let key = self.state.typed(Field::Key).trim().to_string();
                if key.is_empty() || key.contains(char::is_whitespace) { return self.say(tr!("Вставь ключ целиком, без пробелов", "Paste the whole key, without spaces")); }
                self.say(tr!("Записываю ключ и готовлю звук", "Saving the key and getting the sound ready"));
                #[cfg(feature = "demo")]
                if self.demo.is_some() { // as Soloist does it: the key is good, and a moment later it says that nobody is signed in
                    let post = self.post.clone();
                    std::thread::spawn(move || for heard in [Heard::Key(Ok(())), Heard::Auth { signed_in: false, active: false }] { std::thread::sleep(Duration::from_millis(900)); post.send(Event::Sound(heard)); });
                }
                if let Some(sound) = &self.sound { sound.key(key); }
            }
            Action::ForgetKey => { (self.state.no_key, self.state.first, self.state.unpaired) = (true, true, false); if let Some(sound) = &self.sound { sound.key(String::new()); } }
            Action::Update => { self.state.news = crate::update::news(&self.folder, crate::words::english()); self.state.ask_update = true; }
            Action::AllNews => system::open(crate::update::PAGE),
            Action::InstallUpdate => { self.state.ask_update = false; if crate::update::begin() { self.act(Action::Quit); } else { self.say(tr!("Обновление не запустилось, попробуй ещё раз", "The update didn't start, try again")); } }
            Action::OpenSpotify => if let Some(app) = crate::setup::spotify_app() { system::open(&app); },
            Action::Dashboard => self.open_site(),
            Action::SkipHello => if let Some(at) = &mut self.state.hello { *at = at.max(ui::hello::LAST); },
            Action::HaveIt => { self.state.have = true; self.watch_copies(); self.taken.clear(); self.take_copied(false); }
            Action::Invite => self.invite(),

            Action::Minimize => unsafe { let _ = ShowWindow(self.window, SW_MINIMIZE); },
            Action::Maximize => unsafe { let _ = ShowWindow(self.window, if IsZoomed(self.window).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); },
            Action::Close if self.vanish() => {}
            Action::Appear => { self.appear(); }
            Action::Tray => { self.settings.tray = !self.settings.tray; self.fill_setup(); self.keep_settings(); }
            Action::Close | Action::Quit => unsafe { let _ = PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)); },
            Action::FullScreen => self.full_screen(),
            Action::Mini => { let on = !self.state.mini; self.shape(on, on) }
            Action::Large => self.shape(true, false),
            Action::Browse(_) | Action::WantDesktop | Action::WantAutostart | Action::PutHere => {} // see `install`
            Action::Words | Action::Wave | Action::Look | Action::Row(_) | Action::Slide(_) | Action::CloseMenu | Action::Nothing | Action::Open(_) => {}
        }
    }

    fn show_side(&mut self, side: Side) { self.state.side = side; (self.state.side_scroll, self.side_to) = (0.0, 0.0); }

    /// The lyrics over the whole window, or the usual view.
    fn cinema(&mut self, on: bool) {
        self.state.cinema = on && self.state.now.track.is_some();
        self.show_side(Side::Lyrics);
        self.touched = None;
    }

    fn full_screen(&mut self) {
        self.cinema(self.full.is_none());
        match self.full.take() { Some(old) => window::put_back(self.window, old), None => { self.full = Some(window::stand(self.window)); window::put(self.window, window::screen_of(self.window, false)); } }
    }

    /// A small window above all others, the narrow player or the right column; and back.
    fn shape(&mut self, mini: bool, strip: bool) {
        self.keep_strip();
        self.state.cinema = false;
        unsafe {
            let old = window::stand(self.window);
            let now = old.0;
            let free = window::screen_of(self.window, true);
            let size = |(w, h): (f32, f32)| ((w * self.scale()).round() as i32, (h * self.scale()).round() as i32);
            let place = if !mini { now } else if strip {
                let (w, h) = size(ui::strip::SIZE);
                let [left, top] = self.settings.strip.unwrap_or([free.right - w, free.bottom - h]);
                window::clamp_place(RECT { left, top, right: left + w, bottom: top + h }, &window::screens())
            } else {
                // it grows from the corner of the strip that is nearer to the edge of the screen
                let (w, h) = size((364.0, 600.0));
                let left = if now.left + now.right > free.left + free.right { now.right - w } else { now.left }.min(free.right - w).max(free.left);
                let top = if now.top + now.bottom > free.top + free.bottom { now.bottom - h } else { now.top }.min(free.bottom - h).max(free.top);
                RECT { left, top, right: left + w, bottom: top + h }
            };
            if mini && self.before_mini.is_none() { self.before_mini = Some(old); }
            (self.state.mini, self.state.strip) = (mini, strip);
            self.state.width = 0.0; // draw anew
            // without this button Windows does not put the strip over half of the screen when it touches an edge
            let style = GetWindowLongPtrW(self.window, GWL_STYLE);
            let button = WS_MAXIMIZEBOX.0 as isize;
            SetWindowLongPtrW(self.window, GWL_STYLE, if strip { style & !button } else { style | button });
            match self.before_mini.take_if(|_| !mini) { Some(old) => window::put_back(self.window, old), None => window::put(self.window, place) }
            // a window that was never told otherwise ignores the first wish to be above the others
            for order in [Some(HWND_NOTOPMOST), mini.then_some(HWND_TOPMOST)].into_iter().flatten() { let _ = SetWindowPos(self.window, Some(order), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE); }
        }
    }

    /// Remembers where the narrow player stands.
    pub fn keep_strip(&mut self) {
        if !self.state.strip { return; }
        let mut now = RECT::default();
        unsafe { let _ = GetWindowRect(self.window, &mut now); }
        self.settings.strip = Some([now.left, now.top]);
        if self.demo.is_none() { self.keep_settings(); }
    }

    // ---------- keys ----------

    pub fn key(&mut self, key: u32, control: bool, shift: bool) -> bool {
        const BACK: u32 = 8; const TAB: u32 = 9; const ENTER: u32 = 13; const ESCAPE: u32 = 27; const SPACE: u32 = 32; const PAGE_UP: u32 = 33; const PAGE_DOWN: u32 = 34; const END: u32 = 35; const HOME: u32 = 36;
        const LEFT: u32 = 37; const UP: u32 = 38; const RIGHT: u32 = 39; const DOWN: u32 = 40; const DELETE: u32 = 46; const F11: u32 = 122;
        self.dirty = true;
        let letter = char::from_u32(key).unwrap_or(' ');
        if control && letter == 'V' && self.state.editing.is_some() && self.paste_cover() { return true; }
        if let Some(field) = self.state.focus {
            let input = self.state.inputs.entry(field).or_default();
            let before = input.text.clone();
            match (key, control, letter) {
                (BACK | DELETE, ..) => { let to = input.beside(key == BACK, control); input.erase(to) }
                (LEFT | RIGHT, ..) => {
                    let (from, end) = input.selected();
                    let to = if from < end && !shift { if key == LEFT { from } else { end } } else { input.beside(key == LEFT, control) };
                    input.go(to, shift)
                }
                (HOME, ..) => input.go(0, shift),
                (END, ..) => input.go(usize::MAX, shift),
                (_, true, 'A') => input.select_all(),
                (_, true, 'C' | 'X') => { let (from, end) = input.selected(); if from < end && field != Field::Key { system::copy(input.part(from, end)); if letter == 'X' { input.insert(""); } } }
                (_, true, 'V') => input.insert(&system::paste()),
                (UP | DOWN, ..) if field == Field::Quick => self.quick_step(key == DOWN),
                (TAB, ..) if self.state.editing.is_some() => self.state.focus = Some(if field == Field::Song { Field::Singer } else { Field::Song }),
                (TAB, ..) if self.state.dialog => self.state.focus = Some(if field == Field::Name { Field::About } else { Field::Name }),
                (TAB, ..) if self.state.install.is_some() => self.state.focus = Some(if field == Field::Place { Field::Cache } else { Field::Place }),
                (ENTER, ..) => match field { Field::Theme | Field::Hex => { self.name_theme(); self.state.focus = None; } Field::Place | Field::Cache => self.act(Action::PutHere), Field::Quick => { let n = self.state.finder.as_ref().map_or(0, |f| f.at); self.quick_take(n) } Field::Search => self.search(), Field::Client => self.act(Action::SignIn), Field::Friend => self.act(Action::AddFriend), Field::Key => self.act(Action::SaveKey), Field::Name | Field::About => self.act(Action::SaveDetails), Field::Song | Field::Singer => self.act(Action::SaveSong), Field::Find => self.state.focus = None },
                (ESCAPE, ..) => { if field == Field::Find { self.state.inputs.remove(&field); self.order_rows(); } self.state.focus = None; self.state.dialog = false; (self.state.editing, self.state.finder) = (None, None); return true; }
                _ => return false,
            }
            if self.state.typed(field) != before { self.typed(field); }
            return true;
        }
        if self.state.install.is_some() { if key == ENTER { self.act(Action::PutHere); } return false; }
        let length = self.state.length();
        if let Some(cutter) = self.state.cutter.as_mut().filter(|c| c.open) {
            match key {
                ESCAPE => self.act(Action::CloseCut),
                ENTER => self.act(Action::SaveCut),
                DELETE => self.act(Action::DeleteCut),
                TAB => { let (end, length) = (!cutter.end, length); cutter.end = end; cutter.follow(length); }
                LEFT | RIGHT => { let step = cutter.step() * if shift { 10 } else { 1 }; self.nudge(if key == LEFT { -step } else { step }) }
                SPACE => self.play_pause(),
                _ => return false,
            }
            return true;
        }
        match (key, control, letter) {
            (ESCAPE, ..) if self.state.carry.is_some() => self.put_back(),
            (ESCAPE, ..) if self.state.menu.is_none() && !self.state.dialog && self.state.editing.is_none() && self.choose_none() => {}
            (ESCAPE, ..) => { if self.state.menu.take().is_none() && !std::mem::take(&mut self.state.ask_update) && !std::mem::take(&mut self.state.dialog) && self.state.editing.take().is_none() { if self.full.is_some() { self.full_screen(); } else if self.state.cinema { self.cinema(false); } } }
            (SPACE, ..) => self.play_pause(),
            (F11, ..) => self.full_screen(),
            (LEFT, true, _) => self.skip(true),
            (RIGHT, true, _) => self.skip(false),
            (UP, true, _) => { let v = (self.state.now.volume + 5).min(100); self.volume(v) }
            (DOWN, true, _) => { let v = self.state.now.volume.saturating_sub(5); self.volume(v) }
            (_, true, 'R') => self.act(Action::Repeat),
            (_, true, 'S') => self.act(Action::Shuffle),
            (DELETE, ..) if !self.state.chosen.is_empty() => self.act(Action::RemoveChosen),
            (_, true, 'A') => self.choose_all(),
            (_, true, 'Z') => self.undo(),
            (_, true, 'F') if !shift => self.quick(),
            (_, true, 'F') if self.state.list().is_some() => { self.scroll_to = 0.0; self.act(Action::Focus(Field::Find)) }
            (_, true, 'K' | 'L' | 'F') => self.act(Action::Focus(Field::Search)),
            (_, true, 'Q') => self.act(Action::Quit),
            (UP | DOWN | PAGE_UP | PAGE_DOWN | HOME | END, false, _) => {
                let page = ui::page_area(&self.state).h * 0.85;
                self.frame = Instant::now();
                self.scroll_to = (self.scroll_to + match key { UP => -ui::playlist::ROW, DOWN => ui::playlist::ROW, PAGE_UP => -page, PAGE_DOWN => page, HOME => -1e6, _ => 1e6 }).clamp(0.0, self.page_end());
            }
            _ => return false,
        }
        true
    }

    pub fn letter(&mut self, unit: u16) {
        let Some(field) = self.state.focus else { return };
        if unit < 32 || unit == 127 { return; }
        // letters outside of the first 65536 come in two halves
        thread_local! { static HALF: std::cell::Cell<u16> = const { std::cell::Cell::new(0) }; }
        if (0xd800..0xdc00).contains(&unit) { HALF.set(unit); return; }
        let half = HALF.take();
        let units = if (0xdc00..0xe000).contains(&unit) && half != 0 { vec![half, unit] } else { vec![unit] };
        self.state.inputs.entry(field).or_default().insert(&String::from_utf16_lossy(&units));
        self.typed(field);
    }

    fn typed(&mut self, field: Field) {
        self.dirty = true;
        match field {
            Field::Find => { self.order_rows(); (self.scroll_to, self.frame) = (self.scroll_to.min(self.page_end()), Instant::now()); }
            Field::Quick => self.quick_typed(),
            Field::Hex => self.hex_typed(),
            Field::Search => unsafe { SetTimer(Some(self.window), TYPED, 400, None); },
            _ => {}
        }
    }

    // ---------- the end ----------

    fn start_with(&mut self, start: Start) { (self.settings.start, self.state.setup.start) = (start.clone(), start); self.keep_settings(); }
    fn keep_settings(&mut self) { if self.state.install.is_some() { return; } self.state.people = self.settings.people.clone(); self.store.keep_settings(&self.settings); }

    /// Remembers everything and gives the sound back, to be ended outside of the window's work.
    pub fn end(&mut self) -> Option<Sound> {
        self.sound.as_ref()?;
        if std::mem::take(&mut self.hidden) { crate::tray::hide(self.window); }
        self.keep_last();
        self.count_up();
        self.all_told();
        self.file = None;
        unsafe {
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if self.full.is_none() && self.before_mini.is_none() && self.beside.is_none() && GetWindowPlacement(self.window, &mut place).is_ok() {
                let mut r = place.rcNormalPosition;
                self.settings.maximized = IsZoomed(self.window).as_bool();
                if !self.settings.maximized && !IsIconic(self.window).as_bool() { let _ = GetWindowRect(self.window, &mut r); }
                self.settings.place = Some([r.left, r.top, r.right, r.bottom]);
            }
        }
        self.keep_settings();
        self.sound.take()
    }
}

/// The pixels of the covers that are not on a disc yet (`has`). Those that are not there are asked for and leave their place in `faces`;
/// without the middle one nothing changes yet: None. If it is `late`, its disc is shown without a picture.
fn covers(pictures: &RefCell<HashMap<PictureKey, (Picture, u64)>>, wanted: &RefCell<Vec<PictureKey>>, faces: &mut [Option<Face>; 3], size: u32, late: bool, has: impl Fn(&Face) -> bool) -> Option<Vec<(Face, Vec<u8>)>> {
    let mut pictures = pictures.borrow_mut();
    let mut found: Vec<(Face, Vec<u8>)> = vec![];
    for n in 0..3 {
        let Some(face) = &faces[n] else { continue };
        if face.picture.is_empty() || has(face) || found.iter().any(|f| f.0 == *face) { continue; }
        let key = (face.picture.clone(), size, size);
        match pictures.remove(&key).map(|p| p.0) { // its pixels are on the disc soon
            Some(Picture::Pixels(pixels)) => { found.push((face.clone(), pixels)); continue; }
            Some(Picture::Missing) => { found.push((face.clone(), vec![])); continue; }
            Some(_) => { pictures.insert(key, (Picture::Asked, u64::MAX / 2)); }
            None => { pictures.insert(key.clone(), (Picture::Asked, u64::MAX / 2)); wanted.borrow_mut().push(key); }
        }
        if n == 1 && late { faces[1].as_mut().unwrap().picture.clear(); continue; }
        if n == 1 { for (face, pixels) in found { pictures.insert((face.picture, size, size), (Picture::Pixels(pixels), u64::MAX / 2)); } return None; }
        faces[n] = None;
    }
    Some(found)
}

/// The pixels that a part of the window covers.
fn pixels(part: Rect, scale: f32) -> RECT { RECT { left: (part.x * scale).round() as i32, top: (part.y * scale).round() as i32, right: (part.right() * scale).round() as i32, bottom: (part.bottom() * scale).round() as i32 } }

/// A picture from the disk, else from the net.
fn picture(agent: &ureq::Agent, store: &Store, address: &str) -> Option<Vec<u8>> {
    if let Some(bytes) = store.bytes("pictures", address) { return Some(bytes); }
    // a connection that hangs is given up soon, and another one is tried
    let bytes = [5, 20].into_iter().find_map(|patience| {
        let mut answer = agent.get(address).config().timeout_global(Some(Duration::from_secs(patience))).build().call().ok()?;
        if answer.status() != 200 { return None; }
        answer.body_mut().with_config().limit(10 << 20).read_to_vec().ok()
    })?;
    store.keep_bytes("pictures", address, &bytes);
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_that_is_still_on_its_way_does_not_stop_the_others() {
        let face = |name: &str| Some(Face { song: name.into(), picture: name.into() });
        let key = |name: &str| (name.to_string(), 9, 9);
        let (pictures, wanted) = (RefCell::new(HashMap::from([(key("a"), (Picture::Pixels(vec![1]), 0)), (key("b"), (Picture::Asked, 0))])), RefCell::default());
        let mut faces = [face("a"), face("b"), face("c")];
        // the middle one is not there: nothing changes, and the one before is kept
        assert!(covers(&pictures, &wanted, &mut faces, 9, false, |_| false).is_none());
        assert!(matches!(pictures.borrow()[&key("a")].0, Picture::Pixels(_)) && wanted.borrow().is_empty());
        pictures.borrow_mut().insert(key("b"), (Picture::Pixels(vec![2]), 0));
        let found = covers(&pictures, &wanted, &mut faces, 9, false, |_| false).unwrap();
        assert_eq!(found.into_iter().map(|f| (f.0.song, f.1)).collect::<Vec<_>>(), [("a".to_string(), vec![1]), ("b".to_string(), vec![2])]);
        assert_eq!((&faces[2], wanted.take()), (&None, vec![key("c")]));
        // it does not come: its disc is shown without a picture, the cover before does not stay for ever
        let mut faces = [None, face("d"), None];
        assert!(covers(&pictures, &wanted, &mut faces, 9, false, |_| false).is_none());
        assert!(covers(&pictures, &wanted, &mut faces, 9, true, |_| false).unwrap().is_empty());
        assert_eq!((faces[1].take(), wanted.take()), (Some(Face { song: "d".into(), picture: String::new() }), vec![key("d")]));
    }
}
