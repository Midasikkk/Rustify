use super::*;
use crate::assets::{Face, style};
use crate::verses::Look;

const HEAD: Style = style(Face::Bold, 16);
const WORDS: Style = style(Face::Bold, 18);
const LINE: f32 = 24.3; // a line of the lyrics
const GAP: f32 = 12.0; // between two lines

/// The part of the right column in which the lyrics move.
pub fn lyrics_area(state: &State) -> Rect { if state.cinema { return cinema::words(state); } let c = columns(state); let high = state.height - 94.99 - 486.01; rect(c.side, 486.01, 326.0, if high < 24.0 { 0.0 } else { high }) } // less than a line is not shown

pub fn draw(ui: &Ui) {
    if ui.s.takes() { return targets(ui); }
    match ui.s.side { crate::model::Side::Lyrics => {} side => return list(ui, side) }
    if ui.s.now.track.is_none() { return; } // nothing plays yet
    let (d, c) = (ui.d, columns(ui.s));
    d.text(tr!("Текст трека", "Lyrics"), HEAD, rect(c.side, 455.49, 280.0, 22.0), ui.text());
    ui.button(if ui.s.lyrics_folded { "unfold" } else { "fold" }, (c.side + 315.41, 466.53), 16.0, 32.0, ui.text(), Action::FoldLyrics);
    if !ui.s.lyrics_folded {
        if let Lyrics::Timed(_) | Lyrics::Plain(_) = ui.s.lyrics {
            let at = (c.side + 172.0, 466.53);
            d.text_at("Aя", BODY_BOLD, Rect::around(at, 30.0, 24.0), if ui.s.under_on { ui.accent() } else { ui.dim().fade(0.6).mix(ui.text(), ui.on(&Action::UnderMenu)) }, Align::Center);
            ui.hit(Rect::around(at, 34.0, 28.0), Action::UnderMenu);
        }
        if let Lyrics::Timed(_) = ui.s.lyrics {
            // for a text that was written for another version of the song
            let shift = ui.s.shift;
            let (left, right, line) = (c.side + 204.0, c.side + 284.0, 466.53);
            for (words, x, by) in [("−", left, -100), ("+", right, 100)] {
                d.text_at(words, BODY_BOLD, Rect::around((x, line), 24.0, 24.0), ui.dim().fade(0.6).mix(ui.text(), ui.on(&Action::Shift(by))), Align::Center);
                ui.hit(Rect::around((x, line), 28.0, 28.0), Action::Shift(by));
            }
            let words = trf!("{}{},{} с", "{}{}.{} s", if shift < 0 { "−" } else if shift > 0 { "+" } else { "" }, shift.abs() / 1000, shift.abs() / 100 % 10);
            d.text_at(&words, SMALL.even(), rect(left, line - 10.0, right - left, 20.0), if shift == 0 { ui.dim().fade(0.6) } else { ui.text() }, Align::Center);
        }
        lyrics(ui);
    }
    let y = ui.s.height - 71.19;
    if let Some(track) = ui.s.next.as_ref().filter(|_| y > 482.0) { // a low window has no place for it
        let cover = rect(c.side, y, 47.5, 47.5);
        ui.cover(&track.cover, cover, 4.0);
        let x = c.side + 59.5;
        d.text(tr!("Следующий трек", "Next track"), SMALL, rect(x, y - 4.0, 260.0, 18.0), ui.dim());
        d.text(&track.name, HEAD, rect(x, y + 13.7, 270.0, 20.0), ui.text());
        d.text(&track.artist_names(), SMALL, rect(x, y + 33.6, 270.0, 18.0), ui.dim());
        ui.hit(rect(c.side, y, 330.0, 47.5), Action::Next);
    }
}

/// The way of the bar on the right edge of the lyrics.
pub fn track(area: Rect) -> Rect { rect(area.right() + 6.06, area.y + 15.5, 5.5, area.h - 26.5) }

pub fn lyrics(ui: &Ui) {
    let (d, area) = (ui.d, lyrics_area(ui.s));
    let note = |words: &str| { d.text(words, BODY, rect(area.x, area.y, area.w, 24.0), ui.dim()); };
    match &ui.s.lyrics {
        Lyrics::None => {}
        Lyrics::Loading => note(tr!("Ищу текст…", "Looking for lyrics…")),
        Lyrics::Missing => note(tr!("Текста этого трека нет", "No lyrics for this track")),
        // the words themselves lie in layers of their own
        Lyrics::Timed(_) | Lyrics::Plain(_) => { ui.hit(area, Action::Words); ui.side_height.set(ui.s.words_high); bar(ui, area, false); }
    }
}

/// How the lyrics look in the column.
pub fn look(state: &State, theme: &Theme, scale: f32) -> Look {
    Look { area: lyrics_area(state), style: WORDS, line: LINE, gap: GAP, top: 4.0, light: theme.text.into(), dim: 0.55, large: false, scale }
}

fn bar(ui: &Ui, area: Rect, thumb: bool) {
    let (d, whole) = (ui.d, ui.side_height.get());
    if whole <= area.h { return; }
    let track = track(area);
    let x = track.center().0;
    let grey = ui.text().fade(0.25 + 0.25 * ui.on(&Action::Slide(Bar::Side)));
    d.icon("bar up", (x, area.y + 10.3), 5.5, grey);
    d.icon("bar down", (x, area.bottom() - 4.9), 5.5, grey);
    let part = track.h * area.h / whole;
    let y = track.y + (track.h - part) * (ui.s.side_scroll / (whole - area.h)).clamp(0.0, 1.0);
    if thumb { d.fill(rect(track.x, y, track.w, part), 2.75, grey); }
    ui.hit(rect(track.x - 3.0, track.y, 12.0, track.h), Action::Slide(Bar::Side));
}

/// While songs are carried: where they can be put.
fn targets(ui: &Ui) {
    let (d, c) = (ui.d, columns(ui.s));
    d.text(tr!("Куда положить", "Where to put it"), HEAD, rect(c.side, 455.49, 280.0, 22.0), ui.text());
    let area = rect(c.side - 8.0, 484.0, 340.0, (ui.s.height - 16.0 - 484.0).max(0.0));
    let open = ui.s.list().map_or("", |l| l.uri.as_str());
    let own = ui.s.cards.iter().filter(|p| p.mine == ui.s.me.uri && p.uri != open && p.uri != LIKED).map(|p| (p.name.as_str(), p.cover.as_str(), Spot::List(p.uri.clone())));
    let mut places = vec![(tr!("В очередь", "Add to queue"), "addqueue16", Spot::Line)];
    if open != LIKED { places.push((tr!("Любимые треки", "Liked Songs"), "heart16", Spot::List(LIKED.into()))); }
    places.extend(own);
    const HIGH: f32 = 48.0;
    let rows = (area.h / HIGH).floor().max(1.0) as usize;
    let across = if places.len() > rows { 2 } else { 1 };
    let wide = area.w / across as f32;
    let over = ui.s.carry.as_ref().and_then(|c| c.over.as_ref());
    for (n, (name, picture, spot)) in places.into_iter().take(rows * across).enumerate() {
        let line = rect(area.x + (n % across) as f32 * wide, area.y + (n / across) as f32 * HIGH, wide, HIGH).grow(-2.0);
        let chosen = over == Some(&spot);
        d.fill(line, 8.0, if chosen { ui.accent().fade(0.22) } else { ui.text().fade(0.06) });
        if chosen { d.border(line, 8.0, 1.5, ui.accent()); }
        let place = rect(line.x + 6.0, line.y + 6.0, 32.0, 32.0);
        if n == 0 || picture == "heart16" { d.icon(picture, place.center(), 16.0, ui.text()); } else { ui.cover(picture, place, 4.0); }
        d.text(name, BODY, rect(line.x + 48.0, line.y, line.w - 56.0, line.h), ui.text());
        ui.hit(line.grow(2.0), Action::Drop(spot));
    }
}

/// The part of the right column with the rows of the queue.
pub fn queue_area(state: &State) -> Rect { rect(columns(state).side - 8.0, 486.01, 340.0, (state.height - 16.0 - 486.01).max(0.0)) }

/// The queue or the devices in the place of the lyrics.
fn list(ui: &Ui, side: crate::model::Side) {
    let (d, c) = (ui.d, columns(ui.s));
    let devices = side == crate::model::Side::Devices;
    d.text(if devices { tr!("Где играет", "Devices") } else { tr!("Очередь", "Queue") }, HEAD, rect(c.side, 455.49, 280.0, 22.0), ui.text());
    ui.button("cross16", (c.side + 315.41, 466.53), 16.0, 32.0, ui.dim(), Action::ShowLyrics);
    let area = queue_area(ui.s);
    let count = if devices { ui.s.devices.len() } else { ui.s.upcoming.len() };
    if count == 0 { d.text(if devices && ui.s.busy { tr!("Ищу устройства…", "Looking for devices…") } else if devices { tr!("Устройств не видно", "No devices in sight") } else { tr!("Дальше пусто", "Nothing is next") }, BODY, rect(c.side, area.y, 300.0, 24.0), ui.dim()); }
    d.clipped(area, || {
        for n in 0..count {
            let line = rect(area.x, area.y + 4.0 - ui.s.side_scroll + n as f32 * 56.0, area.w - 8.0, 56.0);
            if line.bottom() < area.y || line.y > area.bottom() { continue; }
            let action = if devices { Action::Device(ui.s.devices[n].id.clone()) } else { Action::QueueRow(n) };
            let on = ui.on(&action);
            if on > 0.0 { d.fill(line, 8.0, Color(ui.t.row, 0.16 * on)); }
            let picture = rect(line.x + 8.0, line.y + 8.0, 40.0, 40.0);
            let (name, below, color) = if devices {
                let device = &ui.s.devices[n];
                let icon = match device.kind.as_str() { "Smartphone" => "phone24", "Speaker" => "speaker24", _ => "computer24" };
                d.icon(icon, picture.center(), 24.0, if device.active { ui.accent() } else { ui.dim() });
                (device.name.clone(), if device.active { tr!("Играет здесь", "Playing here") } else { "" }.to_string(), if device.active { ui.accent() } else { ui.text() })
            } else {
                let (track, own) = &ui.s.upcoming[n];
                ui.cover(&track.cover, picture, 4.0);
                (track.name.clone(), if *own { trf!("В очереди • {}", "Queued • {}", track.artist_names()) } else { track.artist_names() }, ui.text())
            };
            let single = below.is_empty();
            d.text(&name, BODY, rect(line.x + 60.0, line.y + if single { 18.0 } else { 8.0 }, line.w - 68.0, 20.0), color);
            d.text(&below, SMALL, rect(line.x + 60.0, line.y + 29.0, line.w - 68.0, 18.0), ui.dim());
            ui.hit(line.cut(area), action);
        }
        if let Some(Carry { over: Some(Spot::Queue(n)), .. }) = &ui.s.carry { d.bar(rect(area.x + 4.0, area.y + 3.0 - ui.s.side_scroll + *n as f32 * 56.0, area.w - 16.0, 2.0), ui.accent()); }
    });
    ui.side_height.set(count as f32 * 56.0 + 12.0);
    bar(ui, rect(c.side, area.y, 326.0, area.h), true);
}
