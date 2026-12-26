//! What lies over the pages: menus, the window for the name of a playlist, the short message, the first sign-in.
use super::*;

const SHADOW: f32 = 8.0; // around a menu

pub fn menu_area(state: &State, assets: &Assets, menu: &Menu) -> Rect {
    let ticks = menu.items.iter().any(|i| i.on);
    let wide = menu.items.iter().map(|i| assets.width(&i.words, BODY)).fold(120.0, f32::max).min(320.0) + 62.0 + if ticks { 24.0 } else { 0.0 };
    let high = menu.items.len() as f32 * 40.0 + 8.0;
    rect(menu.at.0.min(state.width - wide - 8.0).max(8.0), menu.at.1.min(state.height - high - 8.0).max(8.0), wide, high).grow(SHADOW)
}

pub fn menu(ui: &Ui, menu: &Menu) {
    let d = ui.d;
    let ticks = menu.items.iter().any(|i| i.on);
    let area = menu_area(ui.s, d.assets, menu).grow(-SHADOW);
    let wide = area.w;
    ui.hit(rect(0.0, 0.0, ui.s.width, ui.s.height), Action::CloseMenu);
    for i in 1..=4 { d.fill(area.grow(i as f32 * 2.0), 6.0 + i as f32 * 2.0, BLACK.fade(0.12)); }
    d.fill(area, 6.0, ui.t.card.into());
    for (i, item) in menu.items.iter().enumerate() {
        let line = rect(area.x + 4.0, area.y + 4.0 + i as f32 * 40.0, wide - 8.0, 40.0);
        let on = if item.action == Action::Nothing { 0.0 } else { ui.on(&item.action) };
        if item.action != Action::Nothing { ui.glass(line, 4.0, &item.action); }
        let color = if item.action == Action::Nothing { ui.dim() } else { ui.text() };
        if !item.icon.is_empty() { d.icon(item.icon, (line.x + 20.0, line.center().1), 16.0, ui.dim().mix(ui.text(), on)); }
        let left = if menu.items.iter().any(|i| matches!(i.action, Action::Column(_))) { 14.0 } else { 40.0 };
        d.text(&item.words, BODY, rect(line.x + left, line.y, wide - 60.0 - if ticks { 24.0 } else { 0.0 }, 40.0), color);
        if let Action::Column(_) = item.action {
            let place = Rect::around((line.right() - 20.0, line.center().1), 16.0, 16.0);
            if item.on { d.fill(place, 3.0, ui.accent()); d.icon("check16", place.center(), 10.0, ui.t.card.into()); } else { d.fill(place, 3.0, BLACK.fade(0.4)); d.border(place, 3.0, 1.0, ui.dim()); }
        }
        else if item.on { d.icon("check16", (line.right() - 18.0, line.center().1), 16.0, ui.accent()); }
        ui.hit(line, item.action.clone());
    }
}

/// One line at the bottom of the window.
pub fn message_area(state: &State, assets: &Assets) -> Rect {
    let room = if state.mini || state.cinema || state.starting() { state.width } else { columns(state).side - 16.0 };
    let wide = (assets.width(&state.message, BODY) + 36.0).min(room - 32.0);
    rect((room - wide) / 2.0 + if state.starting() { 0.0 } else { 8.0 }, if state.cinema { 14.0 } else { state.height - 64.0 - if has_bar(state) { 52.0 } else { 0.0 } - if away(state).is_some() { 48.0 } else { 0.0 } }, wide, 40.0)
}

pub fn message(ui: &Ui) {
    let area = message_area(ui.s, ui.d.assets);
    let wide = area.w;
    ui.d.fill(area, 8.0, ui.accent());
    ui.d.text(&ui.s.message, BODY, rect(area.x + 16.0, area.y, wide - 32.0, 40.0), BLACK);
    ui.hit(area, Action::Nothing);
}

/// Whether something lies over the whole window.
fn covered(state: &State) -> bool { state.dialog || state.ask_update || state.editing.is_some() || state.finder.is_some() || state.cutter.as_ref().is_some_and(|c| c.open) }

/// What can be done with several chosen songs.
pub fn has_bar(state: &State) -> bool { !state.mini && !state.cinema && !covered(state) && (state.chosen.len() > 1 || state.doubles) }
pub fn bar_area(state: &State) -> Rect { let room = columns(state).side - 16.0; let wide = 440.0f32.min(room - 32.0); rect((room - wide) / 2.0 + 8.0, state.height - 68.0, wide, 48.0) }

pub fn bar(ui: &Ui) {
    let (d, area) = (ui.d, bar_area(ui.s));
    d.fill(area, 24.0, ui.t.card.into());
    d.border(area, 24.0, 1.0, ui.text().fade(0.12));
    ui.hit(area, Action::Nothing);
    let count = ui.s.chosen.len();
    let words = if ui.s.doubles { trf!("Лишних копий: {count}", "Duplicates: {count}") } else { trf!("Выбрано: {count}", "Selected: {count}") };
    let y = area.center().1;
    let mut x = area.right() - 28.0;
    let mut put = |icon: &str, action: Action| { ui.button(icon, (x, y), 16.0, 40.0, ui.dim(), action); x -= 44.0; };
    put("cross16", Action::ChooseNone);
    if ui.s.can_edit() && count > 0 { put("trash16", Action::RemoveChosen); }
    if !ui.s.doubles { put("addto16", Action::PickPlaylist(vec![])); put("addqueue16", Action::Enqueue(vec![])); }
    d.text(&words, BODY_BOLD, rect(area.x + 24.0, area.y, x - area.x, area.h), ui.text());
}

/// Whether the way to the song that plays is offered, and on which side it is.
pub fn away(state: &State) -> Option<bool> { state.away().filter(|_| !covered(state) && state.carry.is_none() && !state.doubles) }
fn to_song() -> &'static str { tr!("К текущему треку", "To the current track") }
pub fn away_area(state: &State, assets: &Assets) -> Rect {
    let (room, wide) = (columns(state).side - 16.0, assets.width(to_song(), BODY_BOLD) + 58.0);
    rect((room - wide) / 2.0 + 8.0, state.height - 60.0 - if has_bar(state) { 56.0 } else { 0.0 }, wide, 36.0)
}
pub fn away_pill(ui: &Ui, up: bool) {
    let (d, area) = (ui.d, away_area(ui.s, ui.d.assets));
    d.fill(area, 18.0, ui.t.card.into());
    d.border(area, 18.0, 1.0, ui.text().fade(0.12));
    ui.glass(area, 18.0, &Action::ShowPlaying);
    d.triangle((area.x + 24.0, area.center().1), 5.0, !up, ui.accent());
    d.text(to_song(), BODY_BOLD, rect(area.x + 38.0, area.y, area.w - 44.0, area.h), ui.text());
    ui.hit(area, Action::ShowPlaying);
}

/// The friend in the top bar who is under the mouse, and what they listen to.
pub fn mate(state: &State) -> Option<&Friend> {
    let shown = |id: &str| state.menu.is_none() && !covered(state) && top_bar::mates(state).0.iter().any(|(_, f)| f.id == id);
    let (id, _) = state.hover.iter().filter(|h| h.1 > 0.5).filter_map(|h| if let Action::Mate(id) = &h.0 { Some((id, h.1)) } else { None }).max_by(|a, b| a.1.total_cmp(&b.1))?;
    state.circle.all.iter().find(|f| f.id == *id && shown(id))
}
pub fn mate_area(state: &State, assets: &Assets, friend: &Friend) -> Rect {
    let x = top_bar::mates(state).0.iter().find(|(_, f)| f.id == friend.id).map_or(0.0, |m| m.0);
    let head = assets.width(&friend.name, BODY_BOLD) + 14.0 + assets.width(&profile::when(state, friend), SMALL);
    let wide = head.max(assets.width(&profile::song(friend), BODY)) + 28.0;
    rect((x - 16.0).max(12.0), 54.0, wide.min(340.0).min(state.width - 24.0), 58.0)
}
pub fn mate_song(ui: &Ui, friend: &Friend) {
    let (d, area) = (ui.d, mate_area(ui.s, ui.d.assets, friend));
    d.fill(area, 8.0, ui.t.card.into());
    d.border(area, 8.0, 1.0, ui.text().fade(0.12));
    let (left, wide, when) = (area.x + 12.0, area.w - 24.0, profile::when(ui.s, friend));
    let beside = d.width(&when, SMALL) + 2.0;
    d.text(&friend.name, BODY_BOLD, rect(left, area.y + 8.0, wide - beside - 10.0, 20.0), ui.text());
    d.text_at(&when, SMALL, rect(left + wide - beside, area.y + 8.0, beside, 20.0), if friend.plays(ui.s.now_ms.max(friend.at)) { profile::GREEN } else { ui.dim() }, Align::Right);
    d.text(&profile::song(friend), BODY, rect(left, area.y + 30.0, wide + 2.0, 20.0), ui.dim());
}

/// The little window that waits, whatever page is opened, until the user has found the one that Rustify shall open with. It can be moved.
pub fn picks(state: &State) -> bool { state.picking && !state.mini && !state.cinema && !covered(state) && state.step().0 == 0 }
fn pick_name(state: &State) -> &str {
    if state.page == Page::Setup { return tr!("Зайди на страницу", "Go to a page"); }
    Some(state.page_name()).filter(|n| !n.is_empty()).unwrap_or(tr!("Эта страница", "This page"))
}
/// As wide as the name of the page needs, up to the width of the page. It grows to both sides: its middle stays where it is.
pub fn pick_area(state: &State, assets: &Assets) -> Rect { pick_place(state, assets.width(pick_name(state), BODY)) }
fn pick_place(state: &State, words: f32) -> Rect {
    let (room, high) = (columns(state).side - 16.0, 104.0);
    let wide = (words.ceil() + 34.0).min(room - 32.0).max(220.0);
    let (middle, y) = state.pick_at.unwrap_or((room / 2.0 + 8.0, state.height - high - 76.0));
    rect((middle - wide / 2.0).min(state.width - wide - 8.0).max(8.0), y.min(state.height - high - 8.0).max(TOP), wide, high)
}
pub fn pick(ui: &Ui) {
    let (d, area) = (ui.d, pick_area(ui.s, ui.d.assets));
    d.fill(area, 12.0, ui.t.card.into());
    d.border(area, 12.0, 1.0, ui.accent().fade(0.6));
    ui.hit(area, Action::MovePick);
    let line = |y: f32, high: f32| rect(area.x + 12.0, area.y + y, area.w - 24.0, high);
    let ready = ui.s.page != Page::Setup;
    d.text_at(tr!("Открывать при запуске", "Open at start"), SMALL, line(10.0, 18.0), ui.dim(), Align::Center);
    d.text_at(pick_name(ui.s), BODY, line(28.0, 22.0), ui.text(), Align::Center);
    let row = line(58.0, 34.0);
    let (choose, cross) = (rect(row.x, row.y, row.w - 40.0, 34.0), rect(row.right() - 34.0, row.y, 34.0, 34.0));
    d.fill(choose, 17.0, if ready { ui.accent() } else { ui.text().fade(0.1) });
    if ready { ui.bright_glass(choose, 17.0, &Action::KeepStart); ui.hit(choose, Action::KeepStart); }
    d.text_at(tr!("Выбрать", "Choose"), BODY_BOLD, choose, if ready { BLACK } else { ui.dim() }, Align::Center);
    d.fill(cross, 17.0, ui.text().fade(0.1));
    ui.button("cross16", cross.center(), 16.0, 34.0, ui.dim(), Action::DropStart);
}

/// The quick search: a field, and what is found in the own lists.
const FIELD: f32 = 60.0;
const FOUND_ROW: f32 = 52.0;
pub fn finder_area(state: &State, finder: &Finder) -> Rect {
    let wide = 560.0f32.min(state.width - 48.0);
    let rows = if state.typed(Field::Quick).trim().is_empty() { 0.8 } else { finder.found.len() as f32 + 1.0 };
    rect((state.width - wide) / 2.0, (state.height * 0.16).max(76.0), wide, FIELD + rows * FOUND_ROW + 10.0)
}
pub fn finder(ui: &Ui, finder: &Finder) {
    let (d, area) = (ui.d, finder_area(ui.s, finder));
    ui.hit(rect(0.0, 0.0, ui.s.width, ui.s.height), Action::Behind);
    d.fill(area, 10.0, ui.t.card.into());
    ui.hit(area, Action::Nothing);
    d.icon("search24", (area.x + 30.0, area.y + FIELD / 2.0), 24.0, ui.dim());
    ui.field(Field::Quick, rect(area.x + 56.0, area.y, area.w - 80.0, FIELD), NAME, tr!("Трек, исполнитель или плейлист", "Track, artist or playlist"));
    d.fill(rect(area.x, area.y + FIELD, area.w, 1.0), 0.0, ui.text().fade(0.1));
    let words = ui.s.typed(Field::Quick).trim();
    if words.is_empty() { d.text(tr!("Ищет по твоим плейлистам, даже без интернета. Enter включает", "Searches your playlists, even offline. Enter plays"), SMALL, rect(area.x + 24.0, area.y + FIELD + 6.0, area.w - 48.0, 36.0), ui.dim()); return; }
    for n in 0..=finder.found.len() {
        let line = rect(area.x + 6.0, area.y + FIELD + 5.0 + n as f32 * FOUND_ROW, area.w - 12.0, FOUND_ROW);
        let lit = if finder.at == n { 1.0 } else { 0.5 * ui.on(&Action::Found(n)) };
        if lit > 0.0 { d.fill(line, 6.0, Color(ui.t.row, 0.2 * lit)); }
        let picture = rect(line.x + 10.0, line.y + 7.0, 38.0, 38.0);
        let (name, below) = match finder.found.get(n) {
            Some(Quick::List(card)) => { if card.uri == LIKED { d.fill(picture, 4.0, Color([0x50, 0x38, 0xa0], 1.0)); d.icon("heart16", picture.center(), 16.0, WHITE); } else { ui.cover(&card.cover, picture, 4.0); } (card.name.clone(), tr!("Плейлист", "Playlist").to_string()) }
            Some(Quick::Song(list, track)) => {
                ui.cover(&track.cover, picture, 4.0);
                let place = ui.s.lists.get(list).map_or("", |l| l.title());
                (track.name.clone(), if place.is_empty() { track.artist_names() } else { format!("{} • {place}", track.artist_names()) })
            }
            None => { d.icon("search16", picture.center(), 16.0, ui.dim()); (trf!("Искать «{words}» во всём Spotify", "Search all of Spotify for \"{words}\""), String::new()) }
        };
        let left = line.x + 62.0;
        d.text(&name, NAME, rect(left, line.y + if below.is_empty() { 15.0 } else { 5.0 }, line.w - 74.0, 22.0), ui.text());
        d.text(&below, SMALL, rect(left, line.y + 27.0, line.w - 74.0, 18.0), ui.dim());
        ui.hit(line, Action::Found(n));
    }
}

pub(super) fn field(ui: &Ui, field: Field, area: Rect, hint: &str) {
    ui.d.fill(area, 4.0, ui.text().fade(0.1));
    if ui.s.focus == Some(field) { ui.d.border(area, 4.0, 1.0, ui.dim()); }
    ui.field(field, rect(area.x + 12.0, area.y, area.w - 24.0, area.h), BODY, hint);
}

pub fn pill(ui: &Ui, words: &str, right: f32, y: f32, main: bool, action: Action) -> f32 {
    let wide = ui.d.width(words, BODY_BOLD) + 40.0;
    let area = rect(right - wide, y, wide, 40.0);
    if main { ui.d.fill(area, 20.0, ui.accent()); ui.bright_glass(area, 20.0, &action); } else { ui.glass(area, 20.0, &action); }
    ui.d.text_at(words, BODY_BOLD, area, if main { BLACK } else { ui.text() }, Align::Center);
    ui.hit(area, action);
    right - wide - 8.0
}

pub fn dialog_area(state: &State, high: f32) -> Rect { rect((state.width - 440.0) / 2.0, (state.height - high) / 2.0, 440.0, high) }

/// The name and the description of a playlist.
pub fn details(ui: &Ui) {
    let d = ui.d;
    ui.hit(rect(0.0, 0.0, ui.s.width, ui.s.height), Action::Behind);
    let area = dialog_area(ui.s, 260.0);
    d.fill(area, 8.0, ui.t.card.into());
    ui.hit(area, Action::Nothing);
    let (x, wide) = (area.x + 24.0, area.w - 48.0);
    let new = ui.s.making.is_some();
    d.text(if new { tr!("Новый плейлист", "New playlist") } else { tr!("Название и сведения", "Name and details") }, crate::assets::style(Face::Title, 24), rect(x, area.y + 20.0, wide, 32.0), ui.text());
    field(ui, Field::Name, rect(x, area.y + 68.0, wide, 44.0), tr!("Название", "Name"));
    field(ui, Field::About, rect(x, area.y + 124.0, wide, 44.0), tr!("Описание", "Description"));
    let next = pill(ui, if new { tr!("Создать", "Create") } else { tr!("Сохранить", "Save") }, area.right() - 24.0, area.y + 196.0, true, Action::SaveDetails);
    pill(ui, tr!("Отмена", "Cancel"), next, area.y + 196.0, false, Action::CloseDialog);
}

pub const SONG: f32 = 312.0; // how high the window of a file is

/// The name, the artist and the cover of a file.
pub fn song(ui: &Ui, cover: &str) {
    let d = ui.d;
    ui.hit(rect(0.0, 0.0, ui.s.width, ui.s.height), Action::Behind);
    let area = dialog_area(ui.s, SONG);
    d.fill(area, 8.0, ui.t.card.into());
    ui.hit(area, Action::Nothing);
    let x = area.x + 24.0;
    d.text(tr!("Локальный трек", "Local track"), crate::assets::style(Face::Title, 24), rect(x, area.y + 20.0, 380.0, 32.0), ui.text());
    let picture = rect(x, area.y + 68.0, 100.0, 100.0);
    ui.cover(cover, picture, 6.0);
    let on = ui.on(&Action::PickCover);
    if on > 0.0 { d.fill(picture, 6.0, BLACK.fade(0.55 * on)); d.icon("pencil16", picture.center(), 24.0, WHITE.fade(on)); }
    ui.hit(picture, Action::PickCover);
    let (left, wide) = (x + 116.0, area.right() - 24.0 - x - 116.0);
    field(ui, Field::Song, rect(left, area.y + 68.0, wide, 44.0), tr!("Название", "Title"));
    field(ui, Field::Singer, rect(left, area.y + 124.0, wide, 44.0), tr!("Исполнитель", "Artist"));
    let words = tr!("Скопируй картинку, её адрес или ссылку на страницу трека (SoundCloud, YouTube) и нажми Ctrl+V: обложка появится сама", "Copy a picture, its address or a link to the track's page (SoundCloud, YouTube) and press Ctrl+V: the cover appears by itself");
    d.paragraph(words, SMALL, 17.0, x, area.y + 182.0, area.w - 48.0, ui.dim());
    let y = area.bottom() - 64.0;
    let next = pill(ui, tr!("Сохранить", "Save"), area.right() - 24.0, y, true, Action::SaveSong);
    pill(ui, tr!("Отмена", "Cancel"), next, y, false, Action::CloseDialog);
    pill(ui, tr!("Вставить обложку", "Paste cover"), x - 20.0 + d.width(tr!("Вставить обложку", "Paste cover"), BODY_BOLD) + 40.0, y, false, Action::PasteCover);
}

const NEWS: f32 = 392.0 - 16.0; // how wide the lines about a new version are
fn news_high(assets: &Assets, words: &str) -> f32 { assets.rows(words, BODY, NEWS, 21.0) as f32 * 21.0 + 8.0 }
pub fn update_area(state: &State, assets: &Assets) -> Rect { dialog_area(state, 200.0 + state.news.1.iter().map(|words| news_high(assets, words)).sum::<f32>()) }

/// The question before a new version is put in place, and what is new in it.
pub fn update(ui: &Ui) {
    let d = ui.d;
    ui.hit(rect(0.0, 0.0, ui.s.width, ui.s.height), Action::Behind);
    let area = update_area(ui.s, d.assets);
    d.fill(area, 8.0, ui.t.card.into());
    ui.hit(area, Action::Nothing);
    let (x, wide) = (area.x + 24.0, area.w - 48.0);
    let (version, news) = &ui.s.news;
    d.text(&trf!("Что нового в {version}", "What's new in {version}"), crate::assets::style(Face::Title, 24), rect(x, area.y + 20.0, wide, 32.0), ui.text());
    let mut y = area.y + 64.0;
    for words in news {
        d.fill(Rect::around((x + 3.0, y + 10.5), 5.0, 5.0), 2.5, ui.accent());
        d.paragraph(words, BODY, 21.0, x + 16.0, y, NEWS, ui.text());
        y += news_high(d.assets, words);
    }
    let all = tr!("Все изменения на GitHub", "All changes on GitHub");
    let link = rect(x, y, d.width(all, BODY_BOLD) + 2.0, 24.0);
    d.text(all, BODY_BOLD, link, ui.accent().mix(ui.text(), ui.on(&Action::AllNews)));
    ui.hit(link, Action::AllNews);
    d.text(tr!("Rustify закроется и сразу откроется снова", "Rustify will close and open again right away"), SMALL, rect(x, y + 32.0, wide, 20.0), ui.dim());
    let y = area.bottom() - 64.0;
    let next = pill(ui, tr!("Установить", "Install"), area.right() - 24.0, y, true, Action::InstallUpdate);
    pill(ui, tr!("Отмена", "Cancel"), next, y, false, Action::CloseDialog);
}

/// What stands under the lines of a step.
enum Part<'a> { Big(&'a str, Action), Small(&'a str, Action), Wanted(Field, &'a str), Picture, Form, Note(&'a str) }

/// The form for a new app on Spotify's site, with the names it has there. Without words: a tick is put there.
const FORM: [(&str, &str); 4] = [("App name", "Rustify"), ("App description", "Music"), ("Redirect URIs", crate::web_api::REDIRECT), ("Web API", "")];

/// A step of the first start: its name, and in a few words what to do, one line for each. Nobody reads more. It stands in the middle of the window; after the first start, beside the player.
fn step(ui: &Ui, number: u8, title: &str, lines: &[&str], parts: &[Part]) {
    let (d, c, first) = (ui.d, columns(ui.s), ui.s.starting());
    let wide = if first { 480.0f32.min(ui.s.width - 64.0) } else { c.right - c.left };
    let left = if first { d.snap((ui.s.width - wide) / 2.0) } else { c.left };
    let side = if first { Align::Center } else { Align::Left };
    let clear = ui.text().fade(0.0);
    let line = |words: &str, y: f32, color: Color| d.paragraph(words, BODY, 21.0, left + 42.0, y, wide - 42.0, color);
    let high = |part: &Part| match part { Part::Big(..) => 64.0, Part::Small(..) => 52.0, Part::Wanted(..) => 62.0, Part::Picture => 92.0, Part::Form => FORM.len() as f32 * 38.0 + 24.0, Part::Note(words) => d.paragraph(words, BODY, 21.0, left, 0.0, wide, clear) + 20.0 };
    let all = 100.0 + lines.iter().map(|words| line(words, 0.0, clear) + 19.0).sum::<f32>() + parts.iter().map(high).sum::<f32>();
    let mut y = if first { d.snap(((ui.s.height - all) / 2.0).max(TOP + 8.0)) } else { 92.0 };
    if ui.s.first { d.text_at(&trf!("Шаг {number} из 3", "Step {number} of 3"), BODY, rect(left, y, wide, 22.0), ui.dim(), side); }
    d.text_at(title, crate::assets::style(Face::Heavy, 32), rect(left, y + 24.0, wide, 42.0), ui.text(), side);
    y += 92.0;
    for (n, words) in lines.iter().enumerate() {
        let circle = rect(left, y, 28.0, 28.0);
        d.fill(circle, 14.0, ui.text().fade(0.12));
        d.text_at(&(n + 1).to_string(), BODY_BOLD, circle, ui.text(), Align::Center);
        y += line(words, y + 3.0, ui.text()) + 19.0;
    }
    y += 8.0;
    for part in parts {
        match part {
            Part::Big(words, action) => {
                let area = rect(left, y, wide, 52.0);
                d.fill(area, 26.0, ui.accent());
                ui.bright_glass(area, 26.0, action);
                d.text_at(words, BODY_BOLD, area, BLACK, Align::Center);
                ui.hit(area, action.clone());
            }
            Part::Small(words, action) => { pill(ui, words, left + (wide + d.width(words, BODY_BOLD) + 40.0) / 2.0, y, false, action.clone()); }
            Part::Wanted(what, hint) => field(ui, *what, rect(left, y, wide, 48.0), hint),
            Part::Picture => {
                // what has to be found in Spotify, as it looks there
                let area = rect(left, y, wide, 72.0);
                let middle = area.center().1;
                d.fill(area, 8.0, ui.text().fade(0.08));
                d.fill(rect(area.x + 24.0, middle - 24.0, 48.0, 48.0), 24.0, ui.accent().fade(0.22));
                d.icon("devices16", (area.x + 48.0, middle), 24.0, ui.accent());
                d.icon("computer24", (area.x + 128.0, middle), 24.0, ui.text());
                d.text("Rustify", BODY_BOLD, rect(area.x + 152.0, middle - 12.0, 200.0, 24.0), ui.text());
            }
            Part::Form => {
                // the form on the site with what belongs into it; a press copies
                d.fill(rect(left, y, wide, FORM.len() as f32 * 38.0 + 8.0), 8.0, ui.text().fade(0.08));
                for (n, (name, value)) in FORM.into_iter().enumerate() {
                    let area = rect(left + 4.0, y + 4.0 + n as f32 * 38.0, wide - 8.0, 38.0);
                    d.text(name, BODY, rect(area.x + 12.0, area.y, 116.0, area.h), ui.dim());
                    if value.is_empty() { d.icon("check16", (area.x + 142.0, area.center().1), 16.0, ui.accent()); continue; }
                    let action = Action::CopyWords(value);
                    ui.glass(area, 6.0, &action);
                    d.text(value, BODY_BOLD, rect(area.x + 134.0, area.y, area.w - 170.0, area.h), ui.text());
                    d.icon("link16", (area.right() - 20.0, area.center().1), 16.0, ui.lit(&action));
                    ui.hit(area, action);
                }
            }
            Part::Note(words) => { d.paragraph(words, BODY, 21.0, left, y, wide, ui.dim()); }
        }
        y += high(part);
    }
}

/// Soloist has no key yet.
pub fn key(ui: &Ui) {
    let lines = [tr!("Открой сайт и войди в свой Spotify, нужен Premium", "Open the site and log in to your Spotify, Premium is needed"), tr!("Создай там ключ и скопируй его", "Create a key there and copy it"), tr!("Готово, дальше Rustify сам", "Done, Rustify does the rest")];
    let wanted = Part::Wanted(Field::Key, tr!("Жду, пока ты скопируешь ключ", "Waiting for you to copy the key"));
    let parts = if !ui.s.site { [Part::Big(tr!("Открыть сайт", "Open the site"), Action::Dashboard), Part::Small(tr!("Ключ уже есть", "I have a key"), Action::HaveIt)] }
        else if ui.s.typed(Field::Key).trim().is_empty() { [wanted, Part::Big(tr!("Открыть сайт ещё раз", "Open the site again"), Action::Dashboard)] }
        else { [wanted, Part::Big(tr!("Это мой ключ, дальше", "This is my key, next"), Action::SaveKey)] };
    step(ui, 1, tr!("Включим звук", "Let's turn on the sound"), &lines, &parts);
}

/// Soloist waits until it is chosen in Spotify.
pub fn pair(ui: &Ui) {
    let first = if ui.s.spotify { tr!("Открой Spotify", "Open Spotify") } else { tr!("Открой Spotify на телефоне, в той же сети Wi-Fi", "Open Spotify on your phone, in the same Wi-Fi") };
    let mut parts = vec![Part::Picture];
    if ui.s.spotify { parts.push(Part::Big(tr!("Открыть Spotify", "Open Spotify"), Action::OpenSpotify)); }
    if ui.s.slow {
        parts.push(Part::Note(tr!("Rustify нет в списке? Нужна одна сеть со Spotify, а если Windows спросит о доступе к сети, разреши. Rustify есть, но не включается? Проверь ключ.", "Rustify is not in the list? It needs the same network as Spotify, and if Windows asks about network access, allow it. Rustify is there but doesn't start? Check the key.")));
        parts.push(Part::Small(tr!("Ввести ключ заново", "Enter the key again"), Action::ForgetKey));
    }
    step(ui, 3, tr!("Последнее нажатие", "One last press"), &[first, tr!("Нажми внизу на этот значок", "Press this icon at the bottom"), tr!("Выбери Rustify", "Choose Rustify")], &parts);
}

/// The first start, and after the user has signed out.
pub fn welcome(ui: &Ui) {
    let title = tr!("Вход в Spotify", "Log in to Spotify");
    if ui.s.refused {
        return step(ui, 2, title, &[tr!("Напиши другу, который дал тебе Rustify, почту своего Spotify", "Send the email of your Spotify to the friend who gave you Rustify"), tr!("Друг добавит её на сайте Spotify", "Your friend adds it on the Spotify site"), tr!("Потом нажми кнопку", "Then press the button")], &[Part::Big(tr!("Меня добавили, войти", "I was added, log in"), Action::SignIn)]);
    }
    if ui.s.typed(Field::Client).trim().len() == 32 {
        return step(ui, 2, title, &[tr!("Откроется браузер, нажми там «Принимаю»", "The browser opens, press \"Agree\" there"), tr!("Готово, дальше Rustify сам", "Done, Rustify does the rest")], &[Part::Big(tr!("Войти", "Log in"), Action::SignIn)]);
    }
    if ui.s.site && ui.s.have {
        return step(ui, 2, title, &[tr!("Скопируй Client ID своего приложения, дальше Rustify сам", "Copy the Client ID of your app, Rustify does the rest")], &[Part::Wanted(Field::Client, tr!("Жду, пока ты скопируешь Client ID", "Waiting for you to copy the Client ID")), Part::Big(tr!("Создать новое приложение", "Create a new app"), Action::Dashboard)]);
    }
    if ui.s.site {
        let lines = [
            tr!("Впиши на сайте то, что ниже. Адрес уже скопирован: Ctrl+V и кнопка Add", "Fill in the form on the site as below. The address is already copied: Ctrl+V and the Add button"),
            tr!("Нажми Save и скопируй Client ID, дальше Rustify сам", "Press Save and copy the Client ID, Rustify does the rest"),
        ];
        return step(ui, 2, title, &lines, &[Part::Form, Part::Wanted(Field::Client, tr!("Жду, пока ты скопируешь Client ID", "Waiting for you to copy the Client ID")), Part::Big(tr!("Открыть сайт ещё раз", "Open the site again"), Action::Dashboard)]);
    }
    let lines = [
        tr!("Открой сайт и создай там приложение, что вписать, я покажу", "Open the site and create an app there, you will see what to fill in"),
        tr!("Скопируй Client ID, дальше Rustify сам", "Copy the Client ID, Rustify does the rest"),
    ];
    let parts = [Part::Big(tr!("Открыть сайт", "Open the site"), Action::Dashboard), Part::Small(tr!("Client ID уже есть", "I have a Client ID"), Action::HaveIt)];
    step(ui, 2, title, &lines, &parts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_of_the_first_page_stays_in_the_window_on_every_page() {
        let mut s = State { width: 876.0, height: 942.0, signed_in: true, ..Default::default() };
        assert!(!picks(&s));
        s.picking = true;
        for page in [Page::Home, Page::Search, Page::Profile, Page::Setup, Page::List("spotify:album:a".into()), Page::Artist("spotify:artist:b".into())] { s.leave(page); assert!(picks(&s)); }
        for at in [None, Some((-500.0, -500.0)), Some((5000.0, 5000.0)), Some((100.0, 300.0))] {
            s.pick_at = at;
            for words in [0.0, 300.0, 5000.0] {
                let area = pick_place(&s, words);
                assert!(area.x >= 0.0 && area.y >= TOP && area.right() <= s.width && area.bottom() <= s.height, "{at:?} {words}");
            }
        }
        // a long name makes it wider to both sides, a very long one only as wide as the page
        s.pick_at = Some((300.0, 300.0));
        let [short, long, endless] = [80.0, 300.0, 5000.0].map(|words| pick_place(&s, words));
        assert_eq!((short.w, short.center().0, long.center().0, short.h), (220.0, 300.0, 300.0, long.h));
        assert!(long.w >= 324.0 && long.w < endless.w && endless.w < columns(&s).side);
        // the name is known before the list has come
        s.cards = vec![Card { uri: "spotify:playlist:p".into(), name: "Mine".into(), ..Default::default() }];
        assert_eq!([LIKED, "spotify:playlist:p", "spotify:playlist:q"].map(|uri| s.name_of(&Page::List(uri.into())).is_empty()), [false, false, true]);
    }
}
