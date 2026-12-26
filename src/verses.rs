//! The lyrics that are sung. Every line is a picture of its own; this program says when which word is sung and where a line goes,
//! and Windows lets the light run through the words and moves the lines on every frame of the monitor.
use crate::assets::{Assets, Style};
use crate::draw::{Color, Draw, Rect, rect};
use crate::model::{Line, Lyrics};
use crate::motion::{self, Glide, Piece, curve, ease, fade, opacity, rest, through};
use crate::window::{draw_on, new_surface};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::*;
use windows::core::Result;

const EARLY: u32 = 260; // milliseconds before a line begins it is on its way to the middle
const EDGE: [f32; 7] = [-11.0, -7.0, -3.5, 0.0, 3.5, 7.0, 11.0]; // units: between these places the light fades into the dark
const SHINE: [(f32, f32, f32); 9] = [(-170.0, -130.0, 0.06), (-130.0, -95.0, 0.14), (-95.0, -65.0, 0.24), (-65.0, -40.0, 0.34), (-40.0, -9.0, 0.44), (-9.0, -3.0, 0.34), (-3.0, 3.0, 0.22), (3.0, 9.0, 0.12), (9.0, 15.0, 0.05)]; // behind the light the words glow for a while: from, to, how much
const ROOM: f32 = 16.0; // units around a line for its glow

/// How and where the lyrics are shown.
#[derive(Clone, Copy, PartialEq)]
pub struct Look { pub area: Rect, pub style: Style, pub line: f32, pub gap: f32, pub top: f32, pub light: Color, pub dim: f32, pub large: bool, pub scale: f32 }

/// When the song is where: it was at 0 at `zero` of the clock of the movements, or it stands at `at` milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clock { Runs { zero: f64 }, Stands { at: u32 } }

impl Clock {
    pub fn ms(&self) -> f64 { match self { Clock::Runs { zero } => (motion::now() - zero) * 1000.0, Clock::Stands { at } => *at as f64 } }
}

/// A row of a line and the way of the light through it: `(milliseconds, place)`.
struct Row { top: f32, high: f32, way: Vec<(f32, f32)> }

/// A line in the window. `sung`: it is built of the pieces that let the light through; `again`: they are for a clock that is not right any more.
struct Verse { root: IDCompositionVisual2, y: Glide, light: Glide, sung: bool, again: bool, whole: IDCompositionVisual2, surface: IDCompositionSurface }

struct Song {
    key: String, look: Look, root: IDCompositionVisual2, lines: Vec<Line>, under: Vec<String>, places: Vec<(f32, f32)>, shown: HashMap<usize, Verse>,
    scroll: f32, current: Option<usize>, hover: Option<usize>, clock: Clock, thumb: Option<(IDCompositionVisual2, Glide, f32)>, pace: f32,
}

pub struct Verses { pub root: IDCompositionVisual2, song: Option<Song>, leaving: Vec<(IDCompositionVisual2, f64)> }

/// The line that is shown as the one that is sung: a little before it begins, so that it stands in its place in time.
pub fn current(lines: &[Line], ms: f64) -> Option<usize> { lines.iter().rposition(|l| l.from as f64 <= ms + EARLY as f64) }

fn hard(visual: &IDCompositionVisual2) -> Result<()> { unsafe { visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD) } }

/// What stands under a line: smaller than the line itself.
fn below(look: &Look) -> (Style, f32) { let size = (look.style.size() * if look.large { 0.5 } else { 0.72 }).round(); (crate::assets::style(crate::assets::Face::Text, size as u32), (size * 1.35).round()) }
fn under_high(assets: &Assets, look: &Look, words: &str) -> f32 { if words.is_empty() { 0.0 } else { let (style, line) = below(look); assets.rows(words, style, look.area.w, line) as f32 * line + 2.0 } }

impl Song {
    fn under(&self, i: usize) -> &str { self.under.get(i).map_or("", |w| w.as_str()) }
    fn px(&self, units: f32) -> f32 { units * self.look.scale }
    fn high(&self) -> f32 { self.places.last().map_or(0.0, |p| p.0 + p.1) + if self.look.large { self.look.area.h * 0.5 } else { 20.0 } }
    fn end(&self) -> f32 { (self.high() - self.look.area.h).max(0.0) }

    /// How bright a line is that is not sung: fainter far from the sung one and at the edges.
    fn light(&self, i: usize) -> f32 {
        if self.hover == Some(i) { return 0.95; }
        let (y, high) = (self.places[i].0 - self.scroll, self.places[i].1);
        let room = self.look.area.h;
        let inside = if self.look.large { ((y + high) / 90.0).min((room - y) / 170.0) } else { ((y + high * 0.7) / 26.0).min((room - y - high * 0.3) / 26.0) }.clamp(0.0, 1.0);
        if self.lines[i].from == u32::MAX { return inside * self.look.dim; } // the times are not known
        let away = (i as f32 - self.current.map_or(-1.0, |c| c as f32)).abs();
        inside * if self.look.large { (self.look.dim - 0.06 * (away - 1.0).max(0.0)).max(0.2) } else { self.look.dim }
    }

    fn seen(&self, i: usize, scroll: f32) -> bool { let (y, high) = self.places[i]; y + high + ROOM > scroll && y - ROOM < scroll + self.look.area.h }

    fn is_sung(&self, i: usize, ms: f64) -> bool { self.current == Some(i) || self.current == Some(i + 1) && self.lines[i].to as f64 > ms && !self.lines[i].words.is_empty() }

    /// The next moment at which another line is sung.
    fn next(&self, ms: f64) -> Option<f64> {
        let next = self.lines.get(self.current.map_or(0, |c| c + 1)).map(|l| l.from as f64 - EARLY as f64);
        let over = self.current.filter(|c| *c > 0).map(|c| self.lines[c - 1].to as f64).filter(|to| *to > ms);
        next.into_iter().chain(over).filter(|t| *t > ms - 1.0).min_by(f64::total_cmp)
    }

    /// The picture of a line, in the full colour of the words.
    fn picture(&self, composition: &IDCompositionDesktopDevice, assets: &Assets, i: usize, shine: bool) -> Result<IDCompositionSurface> {
        let (look, line, high) = (self.look, &self.lines[i], self.places[i].1);
        let surface = new_surface(composition, self.px(look.area.w + 2.0 * ROOM).ceil() as i32, self.px(high + 2.0 * ROOM).ceil() as i32)?;
        draw_on(&surface, |context| if let Ok(d) = Draw::new(context, assets, look.scale) {
            if line.words.is_empty() { for n in 0..3 { let (x, y) = self.dot(n); d.circle((x + ROOM, y + ROOM), look.style.size() * 0.2, look.light); } }
            else if shine { d.glow(&line.text(), look.style, look.line, ROOM, ROOM, look.area.w, look.light); }
            else {
                let main = d.paragraph(&line.text(), look.style, look.line, ROOM, ROOM, look.area.w, look.light);
                let (style, small) = below(&look);
                if !self.under(i).is_empty() { d.paragraph(self.under(i), style, small, ROOM, ROOM + main + 2.0, look.area.w, look.light.fade(0.8)); }
            }
            d.finish();
        })?;
        Ok(surface)
    }

    fn dot(&self, n: usize) -> (f32, f32) { let size = self.look.style.size(); (size * (0.3 + 0.62 * n as f32), self.look.line / 2.0) }

    /// The way of the light through the rows of a line. A word is over when it was sung, also when the next one comes much later.
    fn rows(&self, assets: &Assets, i: usize) -> Vec<Row> {
        let (look, line) = (self.look, &self.lines[i]);
        let mut rows: Vec<Row> = Vec::new();
        let mut first = 0;
        for (n, (from, word)) in line.words.iter().enumerate() {
            let units = word.encode_utf16().count() as u32;
            let next = line.words.get(n + 1).map_or(line.to, |w| w.0).max(from + 60);
            let letters = word.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f32;
            let to = next.min(from + (self.pace * letters * 2.2).max(280.0) as u32) as f32;
            let pieces = assets.places(&line.text(), look.style, look.area.w, look.line, first, units);
            let wide: f32 = pieces.iter().map(|p| p.w).sum::<f32>().max(1.0);
            let mut at = *from as f32;
            for p in pieces {
                let time = (to - *from as f32) * p.w / wide;
                if rows.last().is_none_or(|r| p.y > r.top + 1.0) { rows.push(Row { top: p.y, high: p.h, way: vec![] }); }
                let way = &mut rows.last_mut().unwrap().way;
                if way.is_empty() { way.push((at, p.x + EDGE[0])); }
                let edge = way.last().unwrap().1;
                if at > way.last().unwrap().0 + 1.0 { way.push((at, edge)); }
                way.push((at + time.max(1.0), edge.max(p.right())));
                at += time;
            }
            first += units;
        }
        for row in &mut rows { let last = *row.way.last().unwrap(); row.way.push((last.0 + 120.0, last.1 - EDGE[0])); }
        rows
    }

    /// A curve of the light in pixels, `by` units beside it.
    fn along(&self, composition: &IDCompositionDesktopDevice, pieces: &[Piece], end: (f32, f32), by: f32, set: impl FnOnce(std::result::Result<&IDCompositionAnimation, f32>) -> Result<()>) -> Result<()> {
        let scale = self.look.scale;
        let place = |v: f32| (v + by + ROOM) * scale;
        let now = (self.clock.ms() / 1000.0) as f32;
        match self.clock {
            Clock::Runs { zero } if now < end.0 => {
                let left: Vec<Piece> = rest(pieces, now).iter().map(|p| Piece { at: (p.at - now).max(0.0), value: place(p.value), speed: p.speed * scale, b: p.b * scale, c: p.c * scale }).collect();
                // before the first word the light waits
                let wait = left[0].at > 0.0;
                let still = Piece { value: left[0].value, ..Default::default() };
                let all: Vec<Piece> = if wait { std::iter::once(still).chain(left).collect() } else { left };
                set(Ok(&curve(composition, zero + now as f64, &all, (end.0 - now, place(end.1)))?))
            }
            _ => set(Err(place(if now >= end.0 { end.1 } else { rest(pieces, now)[0].value }))),
        }
    }

    /// Builds the line that is sung: its rows are cut where the light is, and the cuts move.
    fn sing(&self, composition: &IDCompositionDesktopDevice, assets: &Assets, i: usize, from: f32) -> Result<()> {
        let (verse, line, scale) = (&self.shown[&i], &self.lines[i], self.look.scale);
        let ms = self.clock.ms();
        let left = |at: f64| ((at - ms) / 1000.0).max(0.0) as f32;
        let runs = matches!(self.clock, Clock::Runs { .. });
        unsafe {
            verse.root.RemoveAllVisuals()?;
            if line.words.len() < 2 && !line.words.is_empty() {
                // only the beginning of the line is known: all of it becomes light
                let glow = composition.CreateVisual()?;
                glow.SetContent(&self.picture(composition, assets, i, true)?)?;
                verse.root.AddVisual(&glow, false, None)?;
                verse.root.AddVisual(&verse.whole, false, None)?;
                let mut way = Glide::still(from);
                way.go(1.0, 0.32, left(line.from as f64 - 120.0), 0.0);
                fade(&verse.whole, &way.curve(composition)?)?;
                let mut way = Glide::still(0.0);
                way.go(0.5, 0.4, left(line.from as f64 - 60.0), 0.0);
                return fade(&glow, &way.curve(composition)?);
            }
            if line.words.is_empty() {
                // a pause: three dots, one after the other
                let part = (line.to.saturating_sub(line.from)) as f32 / 3000.0;
                for n in 0..3 {
                    let dot = composition.CreateVisual()?;
                    dot.SetContent(&verse.surface)?;
                    let (x, _) = self.dot(n);
                    let (half, wide) = (self.look.style.size() * 0.31, self.px(self.look.area.w));
                    dot.SetClip2(&D2D_RECT_F { left: (x + ROOM - half) * scale, top: 0.0, right: ((x + ROOM + half) * scale).min(wide), bottom: self.px(self.places[i].1 + 2.0 * ROOM) })?;
                    verse.root.AddVisual(&dot, false, None)?;
                    let begin = line.from as f64 + (part * 1000.0 * n as f32) as f64;
                    let done = ((ms - begin) / (part as f64 * 1000.0)).clamp(0.0, 1.0) as f32;
                    let now = from + (1.0 - from) * done;
                    if !runs || done >= 1.0 { opacity(&dot, now)?; continue; }
                    let mut way = Glide::still(now);
                    way.go(1.0, part * (1.0 - done), left(begin), 0.0);
                    fade(&dot, &way.curve(composition)?)?;
                }
                return Ok(());
            }
            let shine = composition.CreateVisual()?;
            verse.root.AddVisual(&shine, false, None)?;
            let light = self.picture(composition, assets, i, true)?;
            let whole = (self.look.area.w + 2.0 * ROOM) * scale;
            let mut last = 0f32;
            for row in self.rows(assets, i) {
                let way: Vec<(f32, f32)> = row.way.iter().map(|p| (p.0 / 1000.0, p.1)).collect();
                let (pieces, end) = (through(&way), *way.last().unwrap());
                last = last.max(end.0);
                let (top, bottom) = (((row.top + ROOM) * scale).round(), ((row.top + row.high + ROOM) * scale).round());
                let strip = |picture: &IDCompositionSurface, into: &IDCompositionVisual2, from: Option<f32>, to: Option<f32>, more: f32| -> Result<IDCompositionVisual2> {
                    let part = composition.CreateVisual()?;
                    part.SetContent(picture)?;
                    hard(&part)?;
                    let clip = composition.CreateRectangleClip()?;
                    clip.SetTop2(top - more)?;
                    clip.SetBottom2(bottom + more)?;
                    match from { Some(by) => self.along(composition, &pieces, end, by, |v| match v { Ok(a) => clip.SetLeft(a), Err(v) => clip.SetLeft2(v) })?, None => clip.SetLeft2(0.0)? }
                    match to { Some(by) => self.along(composition, &pieces, end, by, |v| match v { Ok(a) => clip.SetRight(a), Err(v) => clip.SetRight2(v) })?, None => clip.SetRight2(whole)? }
                    part.SetClip(&clip)?;
                    into.AddVisual(&part, false, None)?;
                    Ok(part)
                };
                for (from, to, much) in SHINE { opacity(&strip(&light, &shine, Some(from), Some(to), 10.0 * scale)?, much)?; }
                strip(&verse.surface, &verse.root, None, Some(EDGE[0]), 0.0)?;
                let dim = self.look.dim;
                for (n, e) in EDGE.windows(2).enumerate() {
                    let part = 1.0 - (n as f32 + 0.5) / (EDGE.len() - 1) as f32;
                    opacity(&strip(&verse.surface, &verse.root, Some(e[0]), Some(e[1]), 0.0)?, dim + (1.0 - dim) * part * part * (3.0 - 2.0 * part))?;
                }
                let dark = strip(&verse.surface, &verse.root, Some(EDGE[EDGE.len() - 1]), None, 0.0)?;
                if from != dim && runs { fade(&dark, &ease(composition, from, dim, 0.35, 0.0)?)?; } else { opacity(&dark, dim)?; }
            }
            if !self.under(i).is_empty() {
                let part = composition.CreateVisual()?;
                part.SetContent(&verse.surface)?;
                let main = self.places[i].1 - under_high(assets, &self.look, self.under(i));
                part.SetClip2(&D2D_RECT_F { left: 0.0, top: ((main + ROOM) * scale).round(), right: whole, bottom: self.px(self.places[i].1 + 2.0 * ROOM) })?;
                verse.root.AddVisual(&part, false, None)?;
                if from < 1.0 && runs { fade(&part, &ease(composition, from, 1.0, 0.35, 0.0)?)?; }
            }
            // the glow dies away after the last word
            let after = last as f64 * 1000.0;
            if !runs { return opacity(&shine, if ms < after { 1.0 } else { 0.0 }); }
            let mut way = Glide::still(if ms < after { 1.0 } else { 0.0 });
            way.go(0.0, 0.7, left(after - 120.0), 0.0);
            fade(&shine, &way.curve(composition)?)
        }
    }

    /// Brings every line to its place. `time` 0 puts them there at once.
    fn arrange(&mut self, composition: &IDCompositionDesktopDevice, assets: &Assets, old: f32, time: f32, push: f32) -> Result<()> {
        let ms = self.clock.ms();
        let now = motion::now();
        let first = (0..self.lines.len()).find(|i| self.seen(*i, self.scroll.min(old)));
        for i in 0..self.lines.len() {
            let there = self.places[i].0 - self.scroll;
            let sung = self.is_sung(i, ms);
            let moving = self.shown.get(&i).is_some_and(|v| v.y.ends() > now);
            if !self.seen(i, self.scroll) && !self.seen(i, old) && !moving {
                if let Some(gone) = self.shown.remove(&i) { unsafe { self.root.RemoveVisual(&gone.root)?; } }
                continue;
            }
            let light = if sung { 1.0 } else { self.light(i) };
            if !self.shown.contains_key(&i) {
                let (root, whole, surface) = unsafe { (composition.CreateVisual()?, composition.CreateVisual()?, self.picture(composition, assets, i, false)?) };
                unsafe {
                    whole.SetContent(&surface)?;
                    root.AddVisual(&whole, false, None)?;
                    root.SetOffsetX2(0.0)?;
                    root.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                    self.root.AddVisual(&root, false, None)?;
                }
                opacity(&whole, if sung { self.look.dim } else { light })?;
                let start = Glide::still(self.places[i].0 - old);
                unsafe { root.SetOffsetY2(self.px(start.to() - ROOM + self.look.area.y).round())?; }
                self.shown.insert(i, Verse { root, y: start, light: Glide::still(if sung { self.look.dim } else { light }), sung: false, again: false, whole, surface });
            }
            // the lines below follow one after the other, as if they hung on each other
            let after = match (self.current, first) { (Some(c), Some(_)) if push < 0.5 => (i as f32 - c as f32).clamp(0.0, 7.0) * 0.028, _ => 0.0 };
            let top = self.look.area.y - ROOM;
            let scale = self.look.scale;
            let verse = self.shown.get_mut(&i).unwrap();
            if (verse.y.to() - there).abs() > 0.05 {
                if time > 0.0 { verse.y.go(there, time, after, push); } else { verse.y = Glide::still(there); }
                let way = verse.y;
                unsafe {
                    if time > 0.0 {
                        // whole pixels at the end: letters stand sharp
                        let pixels = way.map(|v| (v + top) * scale, ((there + top) * scale).round(), scale);
                        verse.root.SetOffsetY(&pixels.curve(composition)?)?;
                    } else { verse.root.SetOffsetY2(((there + top) * scale).round())?; }
                }
            }
            let again = std::mem::take(&mut verse.again);
            if sung && (again || !verse.sung) {
                verse.sung = true;
                let from = verse.light.at(now).0;
                verse.light = Glide::still(1.0);
                self.sing(composition, assets, i, from)?;
            } else if !sung && (verse.sung || (verse.light.to() - light).abs() > 0.01) {
                if std::mem::take(&mut verse.sung) {
                    unsafe { verse.root.RemoveAllVisuals()?; verse.root.AddVisual(&verse.whole, false, None)?; }
                    // a line that was left in the middle was not light yet
                    let over = self.lines[i].to as f64 <= ms + EARLY as f64 + 400.0 && self.lines[i].from as f64 <= ms;
                    verse.light = Glide::still(if over { 1.0 } else { self.look.dim });
                }
                verse.light.go(light, if time > 0.0 { time.max(0.25) } else { 0.2 }, 0.0, 0.3);
                fade(&verse.whole, &verse.light.curve(composition)?)?;
            }
        }
        self.slide(composition, time, push)
    }

    /// The bar beside the lyrics.
    fn slide(&mut self, composition: &IDCompositionDesktopDevice, time: f32, push: f32) -> Result<()> {
        let (area, scale, whole) = (self.look.area, self.look.scale, self.high());
        let Some((visual, way, _)) = &mut self.thumb else { return Ok(()) };
        let track = crate::ui::side::track(area);
        let high = track.h * area.h / whole;
        let y = track.y + (track.h - high) * (self.scroll / (whole - area.h).max(1.0)).clamp(0.0, 1.0);
        if (way.to() - y).abs() < 0.05 { return Ok(()); }
        unsafe {
            if time > 0.0 { way.go(y, time, 0.0, push); visual.SetOffsetY(&way.map(|v| v * scale, y * scale, scale).curve(composition)?) } else { *way = Glide::still(y); visual.SetOffsetY2(y * scale) }
        }
    }
}

impl Verses {
    pub fn create(composition: &IDCompositionDesktopDevice) -> Result<Verses> { Ok(Verses { root: unsafe { composition.CreateVisual()? }, song: None, leaving: vec![] }) }

    pub fn shows(&self, key: &str, look: Look, words: &Lyrics, under: &[String]) -> bool {
        let count = match words { Lyrics::Timed(lines) => lines.len(), Lyrics::Plain(lines) => lines.len(), _ => 0 };
        self.song.as_ref().is_some_and(|s| s.key == key && s.look == look && s.lines.len() == count && s.under == under)
    }

    /// Shows the lyrics of a song; other ones fade away.
    pub fn show(&mut self, composition: &IDCompositionDesktopDevice, assets: &Assets, key: &str, lines: &[Line], under: &[String], look: Look, clock: Clock) -> Result<()> {
        // another size of the window: the same lyrics without a show
        let quiet = self.song.as_ref().is_some_and(|s| s.key == key && s.look.large == look.large);
        self.hide(composition, if quiet { 0.0 } else { 0.25 })?;
        let root = unsafe { composition.CreateVisual()? };
        let (area, s) = (look.area, look.scale);
        unsafe {
            root.SetOffsetX2(((area.x - ROOM) * s).round())?;
            root.SetClip2(&D2D_RECT_F { left: 0.0, top: (area.y * s).round(), right: ((area.w + 2.0 * ROOM) * s).ceil(), bottom: (area.bottom() * s).round() })?;
            self.root.AddVisual(&root, false, None)?;
        }
        let mut y = look.top;
        let places = lines.iter().enumerate().map(|(i, l)| {
            let high = if l.words.is_empty() { look.line } else { assets.rows(&l.text(), look.style, look.area.w, look.line) as f32 * look.line + under_high(assets, &look, under.get(i).map_or("", |w| w.as_str())) };
            let place = (y, high);
            y += high + look.gap;
            place
        }).collect();
        let mut paces: Vec<f32> = lines.iter().flat_map(|l| l.words.windows(2).map(|w| (w[1].0 - w[0].0) as f32 / w[0].1.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f32)).collect();
        paces.sort_by(f32::total_cmp);
        let mut song = Song { key: key.into(), look, root, lines: lines.to_vec(), under: under.to_vec(), places, shown: HashMap::new(), scroll: 0.0, current: None, hover: None, clock, thumb: None, pace: paces.get(paces.len() / 2).copied().unwrap_or(80.0) };
        if !look.large && song.high() > area.h {
            let visual = unsafe { composition.CreateVisual()? };
            let track = crate::ui::side::track(area);
            let high = track.h * area.h / song.high();
            let surface = new_surface(composition, (track.w * s).ceil() as i32, (high * s).ceil().max(1.0) as i32)?;
            draw_on(&surface, |context| if let Ok(d) = Draw::new(context, assets, s) { d.fill(rect(0.0, 0.0, track.w, high), track.w / 2.0, look.light.fade(0.3)); d.finish(); })?;
            unsafe { visual.SetContent(&surface)?; visual.SetOffsetX2((track.x * s).round())?; self.root.AddVisual(&visual, false, None)?; }
            song.thumb = Some((visual, Glide::still(-1e6), high));
        }
        if !quiet {
            let come = ease(composition, 0.0, 1.0, 0.45, 0.0)?;
            fade(&song.root, &come)?;
            if let Some(t) = &song.thumb { fade(&t.0, &come)?; }
        }
        self.song = Some(song);
        Ok(())
    }

    /// Takes the lyrics away within `time` seconds.
    pub fn hide(&mut self, composition: &IDCompositionDesktopDevice, time: f32) -> Result<()> {
        let Some(song) = self.song.take() else { return Ok(()) };
        for visual in std::iter::once(song.root).chain(song.thumb.map(|t| t.0)) {
            if time > 0.0 { fade(&visual, &ease(composition, 1.0, 0.0, time, 0.3)?)?; self.leaving.push((visual, motion::now() + time as f64)); } else { unsafe { self.root.RemoveVisual(&visual)?; } }
        }
        Ok(())
    }

    /// Forgets what has faded away. True while something still does.
    pub fn sweep(&mut self) -> Result<bool> {
        let now = motion::now();
        for (visual, _) in self.leaving.extract_if(.., |l| l.1 <= now) { unsafe { self.root.RemoveVisual(&visual)?; } }
        Ok(!self.leaving.is_empty())
    }

    /// Follows the song. `scroll` is given when the user has scrolled; else the sung line goes to its place.
    /// Returns how far the lyrics are scrolled and in how many milliseconds something changes.
    pub fn follow(&mut self, composition: &IDCompositionDesktopDevice, assets: &Assets, clock: Clock, free: bool, first: bool) -> Result<(f32, Option<f64>)> {
        let Some(song) = &mut self.song else { return Ok((0.0, None)) };
        let ms = clock.ms();
        let same = match (song.clock, clock) { (Clock::Runs { zero: a }, Clock::Runs { zero: b }) => (a - b).abs() < 0.012, (a, b) => a == b };
        if !same || first {
            song.clock = clock;
            for verse in song.shown.values_mut() { if verse.sung { verse.again = true; verse.light = Glide::still(song.look.dim); } }
        }
        let current = current(&song.lines, song.clock.ms());
        let old = song.scroll;
        let changed = current != song.current;
        song.current = current;
        if (changed || first || !same) && !free {
            let (y, high) = current.map_or((0.0, 0.0), |c| song.places[c]);
            song.scroll = (y + high / 2.0 - song.look.area.h * if song.look.large { 0.38 } else { 0.5 }).clamp(0.0, song.end());
        }
        if !first && (song.scroll - old).abs() > song.look.area.h * 1.2 {
            // a jump to another part of the song: the lines there come instead of a long way
            let (key, lines, under, look) = (song.key.clone(), song.lines.clone(), song.under.clone(), song.look);
            self.hide(composition, 0.25)?;
            self.show(composition, assets, &key, &lines, &under, look, clock)?;
            return self.follow(composition, assets, clock, false, true);
        }
        song.arrange(composition, assets, if first { song.scroll } else { old }, if first { 0.0 } else { 0.85 }, 0.0)?;
        let next = if matches!(clock, Clock::Runs { .. }) { song.next(ms).map(|t| t - ms) } else { None };
        Ok((song.scroll, next))
    }

    /// Scrolls by hand.
    pub fn scroll(&mut self, composition: &IDCompositionDesktopDevice, assets: &Assets, to: f32, at_once: bool) -> Result<f32> {
        let Some(song) = &mut self.song else { return Ok(0.0) };
        let old = song.scroll;
        song.scroll = to.clamp(0.0, song.end());
        if song.scroll != old { song.arrange(composition, assets, old, if at_once { 0.0 } else { 0.32 }, 1.0)?; }
        Ok(song.scroll)
    }

    pub fn end(&self) -> Option<f32> { self.song.as_ref().map(Song::end) }

    /// The line at a place of the window: its number and when it begins.
    pub fn at(&self, x: f32, y: f32) -> Option<u32> { self.number(x, y).map(|i| self.song.as_ref().unwrap().lines[i].from).filter(|ms| *ms != u32::MAX) }
    fn number(&self, x: f32, y: f32) -> Option<usize> {
        let song = self.song.as_ref()?;
        if !song.look.area.holds(x, y) { return None; }
        let y = y - song.look.area.y + song.scroll;
        song.places.iter().position(|p| y >= p.0 - 2.0 && y < p.0 + p.1 + 2.0)
    }

    /// The line under the mouse is brighter.
    pub fn point(&mut self, composition: &IDCompositionDesktopDevice, at: Option<(f32, f32)>) -> Result<bool> {
        let hover = at.and_then(|(x, y)| self.number(x, y));
        let Some(song) = &mut self.song else { return Ok(false) };
        if song.hover == hover { return Ok(false); }
        let old = std::mem::replace(&mut song.hover, hover);
        for i in [old, hover].into_iter().flatten() {
            let light = song.light(i);
            if let Some(verse) = song.shown.get_mut(&i).filter(|v| !v.sung) { verse.light.go(light, 0.16, 0.0, 0.6); fade(&verse.whole, &verse.light.curve(composition)?)?; }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::{Direct3D::D3D_DRIVER_TYPE_WARP, Direct3D11::*, Dxgi::IDXGIDevice};
    use windows::core::Interface;

    fn device(assets: &Assets) -> IDCompositionDesktopDevice {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None).unwrap();
            DCompositionCreateDevice2(&assets.factory.CreateDevice(&device.unwrap().cast::<IDXGIDevice>().unwrap()).unwrap()).unwrap()
        }
    }
    const LOOK: Look = Look { area: Rect { x: 0.0, y: 0.0, w: 300.0, h: 400.0 }, style: crate::ui::BODY_BOLD, line: 24.0, gap: 12.0, top: 10.0, light: Color([255; 3], 1.0), dim: 0.5, large: false, scale: 1.0 };
    fn at(ms: f64) -> Clock { Clock::Runs { zero: motion::now() - ms / 1000.0 } }

    #[test]
    fn a_line_goes_dark_when_the_song_jumps_away() {
        let assets = Assets::load(std::path::Path::new("assets/spotify")).unwrap();
        let composition = device(&assets);
        let lines: Vec<Line> = (0..5).map(|n| Line { from: n * 3000, to: n * 3000 + 2900, words: vec![(n * 3000, "one ".into()), (n * 3000 + 1000, "two".into())] }).collect();
        let mut verses = Verses::create(&composition).unwrap();
        verses.show(&composition, &assets, "a", &lines, &[], LOOK, at(1000.0)).unwrap();
        verses.follow(&composition, &assets, at(1000.0), false, true).unwrap();
        // the user goes on; the clock is put right just as the next line begins; the user goes back
        for (ms, old, new) in [(7000.0, 0, 2), (9020.0, 2, 3), (4000.0, 3, 1)] {
            verses.follow(&composition, &assets, at(ms), false, false).unwrap();
            let shown = &verses.song.as_ref().unwrap().shown;
            assert!(shown[&new].sung && !shown[&old].sung);
            assert!(shown[&old].light.ends() > motion::now(), "line {old} was left as it was at {ms}"); // it goes dark
        }
    }
}
