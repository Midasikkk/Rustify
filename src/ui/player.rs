use super::*;

/// The middle of the round cover, in units; its picture lies in a layer below the interface.
pub fn cover(state: &State) -> ((f32, f32), f32) { let (center, radius) = seat(state); (center, radius * crate::pulse::room(state.around)) }
/// The same without the ring that moves with the music.
pub fn seat(state: &State) -> ((f32, f32), f32) { if state.strip { return strip::seat(); } if state.cinema { return cinema::cover(state); } ((694.48 + columns(state).shift, 179.84), 110.0) }

/// The places of the two sliders.
pub fn progress(state: &State) -> Rect { if state.strip { return strip::progress(); } if state.cinema { return cinema::progress(state); } rect(570.56 + columns(state).shift, 343.53, 240.09, 4.0) }
pub fn volume(state: &State) -> Rect { rect(645.37 + columns(state).shift, 415.53, 76.0, 4.0) }

pub fn draw(ui: &Ui) {
    let (d, shift) = (ui.d, columns(ui.s).shift);
    let (center, _) = cover(ui.s);
    let Some(track) = &ui.s.now.track else { return };
    // the halves of the covers beside
    let ((x, y), radius) = cover(ui.s);
    let near = 0.55 * radius;
    if ui.s.prev.is_some() { ui.hit(rect(x - radius - 60.0, y - near, 56.0, 2.0 * near), Action::Before); }
    if ui.s.next.is_some() { ui.hit(rect(x + radius + 4.0, y - near, 56.0, 2.0 * near), Action::Next); }
    let name = d.width(&track.name, BODY).max(d.width(&track.artist_names(), SMALL)).min(260.0);
    let left = center.0 - (name + 38.4) / 2.0;
    d.text(&track.name, BODY, rect(left, 294.42, 260.0, 20.0), ui.text());
    let artists = track.artist_names();
    d.text(&artists, SMALL, rect(left, 312.29, 280.0, 18.0), ui.dim());
    if let Some(artist) = track.artists.first() { ui.hit(rect(left, 312.29, d.width(&artists, SMALL).min(280.0), 18.0), Action::Open(artist.uri.clone())); }
    ui.hit(rect(left, 294.42, name, 18.0), Action::Open(track.album.uri.clone()));
    let (icon, color, action) = if ui.s.now.saved { ("saved16", ui.accent(), Action::Save) } else if ui.s.is_mine(&track.uri) { ("saved16", ui.accent(), Action::TrackMenu) } else { ("save16", ui.dim(), Action::Save) };
    if !track.episode() { ui.button(icon, (left + name + 30.3, 311.89), 16.0, 28.0, color, action); }

    times(ui, progress(ui.s));
    buttons(ui, 690.56 + shift, 370.33);

    away(ui, 690.56 + shift, 441.5, true);
    let line = 417.93;
    for (name, x, side, action) in [("microphone16", 530.8, None, Action::ShowLyrics), ("queue16", 563.23, Some(crate::model::Side::Queue), Action::ShowQueue), ("devices16", 595.67, Some(crate::model::Side::Devices), Action::ShowDevices)] {
        let open = side == Some(ui.s.side);
        ui.button(name, (x + shift, line), 16.0, 32.0, if open { ui.accent() } else { ui.dim() }, action);
        if open { d.circle((x + shift, line + 14.0), 2.0, ui.accent()); }
    }
    let volume = ui.s.now.volume;
    ui.button(match volume { 0 => "mute16", 1..=33 => "volume116", 34..=66 => "volume216", _ => "volume316" }, (628.5 + shift, line), 16.0, 32.0, ui.dim(), Action::Mute);
    ui.slider(self::volume(ui.s), ui.s.loudness / 100.0, Bar::Volume);
    d.text(&format!("{volume}%"), BODY, rect(730.5 + shift, line - 10.0, 50.0, 20.0), ui.dim());
    let sleeps = ui.s.sleep != Sleep::Off;
    ui.button("clock16", (787.0 + shift, line), 16.0, 30.0, if sleeps { ui.accent() } else { ui.dim() }, Action::SleepMenu);
    if sleeps { d.circle((787.0 + shift, line + 14.0), 2.0, ui.accent()); }
    ui.button("pip16", (818.4 + shift, line), 16.0, 30.0, ui.dim(), Action::Mini);
    ui.button("fullscreen16", (851.22 + shift, line), 16.0, 30.0, ui.dim(), Action::FullScreen);
}

/// Where the time that has passed ends, and its upper edge. It has its own layer, as the filled part of the bar.
pub fn seconds(area: Rect) -> (f32, f32) { (area.x - 7.3, area.y - 6.7) }

/// The slider of the song with its length.
pub fn times(ui: &Ui, area: Rect) {
    let (d, ms) = (ui.d, ui.s.now.track.as_ref().map_or(0, |t| t.ms));
    let (_, top) = seconds(area);
    d.text(&clock(ms + 500), SMALL.even(), rect(area.right() + 7.74, top, 52.7, 18.0), ui.dim());
    cut::bar(ui, area);
}

/// Which other device plays, if one does. A press opens the choice of the devices.
pub fn away(ui: &Ui, x: f32, line: f32, center: bool) {
    let friend = ui.s.with.as_ref().and_then(|id| ui.s.circle.all.iter().find(|f| f.id == *id));
    let Some(name) = &ui.s.away else {
        // or with whom they listen; a press ends it
        let Some(friend) = friend else { return };
        let action = Action::With(friend.id.clone());
        let words = trf!("Вместе: {}", "Together with {}", friend.name);
        let wide = ui.d.width(&words, SMALL).min(270.0);
        let left = if center { x - (wide + 44.0) / 2.0 } else { x };
        ui.d.icon("person16", (left + 8.0, line), 16.0, ui.accent());
        ui.d.text(&words, SMALL, rect(left + 22.0, line - 9.0, 270.0, 18.0), ui.accent());
        ui.d.icon("cross16", (left + 22.0 + wide + 14.0, line), 12.0, ui.lit(&action));
        return ui.hit(rect(left - 4.0, line - 11.0, wide + 52.0, 22.0), action);
    };
    let kind = ui.s.devices.iter().find(|d| d.active).map_or("Smartphone", |d| &d.kind);
    let icon = match kind { "Smartphone" => "phone16", "Speaker" => "speaker16", _ => "computer16" };
    let words = if name.is_empty() { tr!("Играет на другом устройстве", "Playing on another device").to_string() } else { trf!("Играет на {}", "Playing on {}", name) };
    let wide = ui.d.width(&words, SMALL).min(270.0);
    let left = if center { x - (wide + 22.0) / 2.0 } else { x };
    ui.d.icon(icon, (left + 8.0, line), 16.0, ui.accent());
    ui.d.text(&words, SMALL, rect(left + 22.0, line - 9.0, 270.0, 18.0), ui.accent());
    ui.hit(rect(left - 4.0, line - 11.0, wide + 30.0, 22.0), Action::ShowDevices);
}

/// Shuffle, back, play, on, and remove or repeat.
pub fn buttons(ui: &Ui, middle: f32, line: f32) {
    let d = ui.d;
    let shuffled = ui.s.now.shuffle;
    let talk = ui.s.now.track.as_ref().is_some_and(Track::episode); // there it is of more use to jump a little
    let jump = |x: f32, words: &str, seconds: i32| {
        let area = Rect::around((x, line), 36.0, 32.0);
        d.text_at(words, SMALL.even(), area, ui.lit(&Action::Jump(seconds)), Align::Center);
        ui.hit(area, Action::Jump(seconds));
    };
    if talk { jump(middle - 88.57, "−15", -15); jump(middle + 87.66, "+30", 30); }
    else {
    ui.button("shuffle16", (middle - 88.57, line), 16.0, 32.0, if shuffled { ui.accent() } else { ui.dim() }, Action::Shuffle);
    if shuffled { d.circle((middle - 88.57, line + 14.0), 2.0, ui.accent()); }
    }
    ui.button("previous16", (middle - 47.7, line), 16.0, 32.0, ui.dim(), Action::Previous);
    let radius = 16.0 + 0.8 * ui.on(&Action::PlayPause);
    d.circle((middle, line), radius, WHITE);
    ui.bright_glass(Rect::around((middle, line), 2.0 * radius, 2.0 * radius), radius, &Action::PlayPause);
    d.icon(if ui.s.now.playing { "pause16" } else { "play16" }, (middle, line), 16.0, Color(ui.t.sky_bottom, 1.0));
    ui.hit(Rect::around((middle, line), 32.0, 32.0), Action::PlayPause);
    ui.button("next16", (middle + 47.8, line), 16.0, 32.0, ui.dim(), Action::Next);
    if talk {}
    else if ui.s.now.repeat == Repeat::Off { ui.button("cross16", (middle + 87.66, line), 16.0, 32.0, ui.dim(), Action::Remove); }
    else { ui.button(if ui.s.now.repeat == Repeat::Track { "repeat116" } else { "repeat16" }, (middle + 87.66, line), 16.0, 32.0, ui.accent(), Action::Repeat); d.circle((middle + 87.66, line + 14.0), 2.0, ui.accent()); }
}
