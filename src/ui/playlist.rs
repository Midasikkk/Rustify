use super::*;
use crate::assets::{Face, style};

pub const ROW: f32 = 56.0;
pub const FIRST: f32 = 417.33; // where the rows start while nothing is scrolled
const CLOSING: (f32, f32) = (0.25, 0.4); // the gap of a row that is gone waits, then closes; seconds
const HEAD: f32 = 36.0; // the line with "Название"
const LEFT: f32 = 82.14; // where the names begin
const PALE: Color = Color([0xf0, 0xc3, 0xbd], 1.0);

/// How Spotify calls the place from which a list plays.
pub fn context_of(uri: &str, me: &str) -> String { if uri == LIKED { format!("spotify:user:{me}:collection") } else { uri.to_string() } }

/// The columns beside the name that have room: where they begin and how wide they are; `name` is where the name ends.
pub struct Table { pub name: f32, pub cells: Vec<(Column, f32, f32)>, pub length: bool, pub short: bool }

/// Rows without a table, as in the search.
pub fn plain(state: &State) -> Table { Table { name: columns(state).right - 160.9, cells: vec![], length: true, short: false } }

pub fn table(state: &State, list: &List) -> Table {
    let c = columns(state);
    let length = state.columns[Column::Length as usize];
    let right = c.right - if length { 120.0 } else { 52.0 };
    let album = list.uri.contains(":album:") || list.uri.contains(":show:"); // everything there is from the same one
    let known = |what: &Column| state.columns[*what as usize] && match what {
        Column::Album => !album && list.tracks.iter().any(|t| !t.album.name.is_empty()),
        Column::By => list.tracks.iter().any(|t| !t.added_by.is_empty()),
        Column::Added => list.tracks.iter().any(|t| !t.added_at.is_empty()),
        Column::Released => !album && list.tracks.iter().any(|t| !t.released.is_empty()),
        Column::Length => false,
        Column::Plays => true,
    };
    let mut shown: Vec<Column> = Column::ALL.into_iter().filter(known).collect();
    // six parts for the name, four for the album, three for everything else; what has no room is left out
    let parts = |what: Column| if what == Column::Album { 4.0 } else { 3.0 };
    let least = |what: Column| match what { Column::By => 206.0, Column::Plays => 126.0, _ => 146.0 };
    loop {
        let part = (right - LEFT) / (6.0 + shown.iter().map(|w| parts(*w)).sum::<f32>());
        let wide = |what: Column| (parts(what) * part).max(least(what));
        let name = right - shown.iter().map(|w| wide(*w)).sum::<f32>();
        // the last one is written shorter and stands close to the length
        if name - LEFT < 230.0 && let [one] = shown[..] {
            let (wide, end) = (80.0, c.right - if length { 90.0 } else { 44.0 });
            return Table { name: end - wide - 10.0, cells: vec![(one, end - wide, wide + 16.0)], length, short: true };
        }
        if name - LEFT < 230.0 && !shown.is_empty() {
            let last = [Column::Released, Column::Album, Column::By, Column::Added, Column::Plays].into_iter().find(|w| shown.contains(w));
            shown.retain(|w| Some(*w) != last);
            continue;
        }
        let mut x = name;
        let cells: Vec<_> = shown.iter().map(|w| { let cell = (*w, x, wide(*w)); x += cell.2; cell }).collect();
        return Table { name: if cells.is_empty() { c.right - if length { 160.9 } else { 64.0 } } else { name - 16.0 }, cells, length, short: false };
    }
}

/// The line above the table: a press sorts, the right button chooses the columns.
fn titles(ui: &Ui, table: &Table, y: f32) {
    let (d, c, sort) = (ui.d, columns(ui.s), ui.s.order);
    ui.hit(rect(c.left, y, c.right - c.left, HEAD), Action::Columns);
    let title = |words: &str, x: f32, wide: f32, order: Order| {
        let action = Action::SortBy(order);
        let chosen = sort.by == order;
        let long = d.text(words, BODY, rect(x, y, wide - if chosen { 22.0 } else { 8.0 }, HEAD), if chosen { ui.text() } else { ui.lit(&action) });
        if chosen { d.triangle((x + long + 14.0, y + HEAD / 2.0 + 0.5), 5.0, sort.falls(), ui.accent()); }
        ui.hit(rect(x, y, wide - 8.0, HEAD), action);
    };
    d.text_at("#", NAME, rect(c.left, y, 32.9, HEAD), ui.lit(&Action::SortBy(Order::Own)), Align::Right);
    ui.hit(rect(c.left, y, 40.0, HEAD), Action::SortBy(Order::Own));
    title(tr!("Название", "Title"), LEFT, table.name - LEFT, Order::Name);
    for (what, x, wide) in &table.cells { title(if table.short { what.short() } else { what.words() }, *x, *wide, what.order()); }
    if table.length {
        let (chosen, action) = (sort.by == Order::Length, Action::SortBy(Order::Length));
        d.icon("clock16", (c.right - 56.4, y + HEAD / 2.0 - 0.6), 16.0, if chosen { ui.text() } else { ui.lit(&action) });
        if chosen { d.triangle((c.right - 36.0, y + HEAD / 2.0 + 0.5), 5.0, sort.falls(), ui.accent()); }
        ui.hit(rect(c.right - 80.0, y, 60.0, HEAD), action);
    }
    d.fill(rect(c.left, y + HEAD - 0.9, c.right - c.left, 0.9), 0.0, ui.text().fade(0.1));
}

/// The rows that are seen: from, to (not included).
pub fn visible_rows(scroll: f32, height: f32, count: usize) -> (usize, usize) {
    let first = (scroll / ROW).floor().max(0.0) as usize;
    (first.min(count), (((scroll + height) / ROW).ceil().max(0.0) as usize).min(count))
}

/// How far a row still stands below its place, because the rows before it have just been taken out: `gap` has their old places and the seconds since then.
fn sunk(gap: &Option<(Vec<usize>, f32)>, n: usize) -> f32 {
    let Some((gone, time)) = gap else { return 0.0 };
    let t = ((time - CLOSING.0) / CLOSING.1).clamp(0.0, 1.0);
    gone.iter().enumerate().filter(|(k, old)| **old <= n + k).count() as f32 * ROW * (1.0 - t * t * (3.0 - 2.0 * t))
}
pub fn closed(time: f32) -> bool { time >= CLOSING.0 + CLOSING.1 }

/// The places of rows in the window, as far as they are seen.
pub fn places(state: &State, rows: &[usize]) -> Vec<(usize, Rect)> {
    let (c, top) = (columns(state), (FIRST - state.scroll).max(TOP + HEAD));
    let seen = rect(c.left, top, c.right - c.left, state.height - 8.0 - top);
    rows.iter().map(|n| (*n, rect(c.left, FIRST - state.scroll + *n as f32 * ROW, seen.w, ROW).cut(seen))).filter(|p| p.1.h > 1.0 && p.1.w > 1.0).collect()
}

pub fn draw(ui: &Ui) {
    let Some(list) = ui.s.list() else { return pages::absent(ui) };
    ui.page_height.set(FIRST - TOP + ui.s.rows.len() as f32 * ROW + 24.0);
    let (d, c) = (ui.d, columns(ui.s));
    let bottom = ui.s.height - 8.0;
    let head = (FIRST - HEAD - 8.0 - ui.s.scroll).max(TOP); // the header of the table stays at the top
    let page = rect(8.0, TOP, c.right + 24.0 - 8.0, bottom - TOP);
    if head > TOP { d.clipped(rect(0.0, TOP, page.right(), head - TOP), || header(ui, list, -ui.s.scroll)); }

    let table = table(ui.s, list);
    titles(ui, &table, head);

    let rows = rect(8.0, head + HEAD, page.w, bottom - head - HEAD);
    let start = FIRST - ui.s.scroll; // where row 0 is
    let paint = || {
        let (from, to) = visible_rows(rows.y - start, rows.h, ui.s.rows.len());
        for n in from..to { row(ui, &list.tracks[ui.s.rows[n]], n, start + n as f32 * ROW + sunk(&ui.s.gap, n), rows, &table); }
        if let Some(Carry { over: Some(Spot::Row(n)), .. }) = &ui.s.carry { d.bar(rect(c.left, start + *n as f32 * ROW - 1.0, c.right - c.left, 2.0), ui.accent()); }
    };
    if ui.s.rows.is_empty() && !list.tracks.is_empty() && !ui.s.typed(Field::Find).trim().is_empty() { d.text(tr!("Ничего не нашлось", "Nothing found"), BODY, rect(c.left, start + 12.0, c.right - c.left, 24.0), ui.dim()); }
    if head > TOP { d.clipped(rows, paint) } else { d.faded(rows, 32.0, 0.0, false, paint) }
}

/// The number that is shown at a row: the home page has two lists of songs, and each begins with 1.
fn number_of(state: &State, n: usize) -> usize { let top = state.tables().0.len(); if matches!(state.page, Page::Home | Page::Profile) && n >= top { n - top + 1 } else { n + 1 } }

pub fn row(ui: &Ui, track: &Track, n: usize, y: f32, seen: Rect, table: &Table) {
    let (d, c) = (ui.d, columns(ui.s));
    let area = rect(c.left, y, c.right - c.left, ROW);
    let on = ui.on(&Action::Row(n)); // the mouse is over the row
    ui.hit(area.cut(seen), Action::Row(n));
    let chosen = !ui.s.chosen.is_empty() && ui.s.list().is_some() && ui.s.rows.get(n).is_some_and(|r| ui.s.chosen.contains(r));
    let light = 0.16 * on + if chosen { 0.2 } else { 0.0 };
    if light > 0.0 { d.fill(area, 8.0, Color(ui.t.row, light)); }
    let playing = if let Page::List(_) = ui.s.page { ui.s.playing_row == Some(n) } else { ui.s.now.track.as_ref().is_some_and(|t| t.uri == track.uri) };
    let pale = if ui.s.can_play(track) { 1.0 } else { 0.4 };
    let pale = if track.uri.starts_with("demo") { 1.0 } else { pale };

    let number = (57.7, y + 27.3);
    let button = if pale == 1.0 { on } else { 0.0 };
    if button > 0.0 {
        d.icon(if playing && ui.s.now.playing { "pause16" } else { "play16" }, number, 16.0, ui.text().fade(button));
        ui.hit(Rect::around(number, 28.0, 28.0).cut(seen), Action::PlayRow(n));
    }
    if playing && ui.s.now.playing { if button < 0.5 { ui.bars.set(Some((number, seen))); } }
    else if button < 1.0 { d.text_at(&(number_of(ui.s, n)).to_string(), NAME.even(), rect(c.left - 10.0, y, 39.6, 53.9), if playing { ui.accent() } else { ui.dim() }.fade(1.0 - button), Align::Right); }
    let quiet = ui.dim().mix(ui.text(), on).fade(pale); // brighter on the lit row
    let cover = rect(82.16, y + 8.0, 40.0, 40.0);
    ui.cover(&track.cover, cover, 4.0);
    let (left, right) = (134.2, table.name);
    let name = rect(left, y + 6.4, right - left, 24.0);
    d.text(&track.name, NAME, name, if playing { ui.accent() } else { ui.text() }.fade(pale));
    let line = y + 39.0;
    let mut x = left;
    if track.explicit {
        d.fill(rect(x, line - 8.0, 16.0, 16.0), 4.0, ui.text().fade(0.1));
        d.text_at("E", style(Face::Bold, 12), rect(x, line - 8.0, 16.0, 16.0), ui.text(), Align::Center);
        x += 20.0;
    }
    match ui.s.owned.get(&track.uri) { // the user's playlists have it already, this version or another
        Some(None) => { d.icon("saved16", (x + 8.0, line), 14.0, ui.accent().fade(pale)); x += 21.0; }
        Some(Some(kinds)) => {
            let kinds: Vec<&str> = kinds.iter().take(2).map(|k| if k.is_empty() { tr!("оригинал", "original") } else { k.as_str() }).collect();
            let words = trf!("Есть {}", "Have {}", kinds.join(", "));
            let small = style(Face::Bold, 12);
            let w = (d.width(&words, small) + 1.0).min(((right - x) * 0.6).max(0.0));
            d.fill(rect(x, line - 8.0, w + 12.0, 16.0), 4.0, ui.accent().fade(0.18 * pale));
            d.text_at(&words, small, rect(x + 6.0, line - 8.0, w, 16.0), ui.accent().fade(pale), Align::Left);
            x += w + 18.0;
        }
        None => {}
    }
    // on the page of a podcast its name would be in every row
    let dated = track.episode() && matches!(&ui.s.page, Page::List(uri) if *uri == track.album.uri);
    if dated { x += d.text(&day(&track.released), BODY, rect(x, line - 10.0, (right - x).max(0.0), 20.0), quiet); }
    for (i, artist) in track.artists.iter().enumerate().filter(|_| !dated) {
        if i > 0 && right - x < 32.0 { break; }
        if i > 0 { x += d.text(", ", BODY, rect(x, line - 10.0, 20.0, 20.0), ui.dim().fade(pale)) + 3.4; }
        let area = rect(x, line - 10.0, (right - x).max(0.0), 20.0);
        let action = Action::Open(artist.uri.clone());
        let line_on = if !artist.uri.is_empty() && on > 0.0 && rect(x, area.y, d.width(&artist.name, BODY), 20.0).holds(ui.s.mouse.0, ui.s.mouse.1) { ui.on(&action) } else { 0.0 };
        let w = d.text(&artist.name, BODY, area, quiet);
        if line_on > 0.0 { d.fill(rect(x, line + 7.0, w, 0.9), 0.0, ui.text().fade(line_on)); }
        if !artist.uri.is_empty() { ui.hit(rect(x, area.y, w, 20.0).cut(seen), action); }
        if d.width(&artist.name, BODY) > area.w { break; } // only a part of the name had room
        x += w;
    }
    if track.episode() {
        let words = match ui.s.place_of(track) { 0 => String::new(), OVER => tr!("• прослушано", "• played").into(), at => trf!("• осталось {} мин.", "• {} min left", track.ms.saturating_sub(at).div_ceil(60_000)) };
        if right - x > 60.0 { d.text(&words, BODY, rect(x + 6.0, line - 10.0, right - x - 6.0, 20.0), ui.accent().fade(pale)); }
    }
    for (what, x, wide) in &table.cells {
        let place = rect(*x, y, wide - 16.0, 55.4);
        match what {
            Column::Album => {
                let action = Action::Open(track.album.uri.clone());
                let w = d.text(&track.album.name, BODY, place, quiet);
                let line_on = if on > 0.0 { ui.on(&action) } else { 0.0 };
                if !track.album.uri.is_empty() {
                    if line_on > 0.0 { d.fill(rect(*x, y + 35.0, w, 0.9), 0.0, ui.text().fade(line_on)); }
                    ui.hit(rect(*x, y + 18.0, w, 20.0).cut(seen), action);
                }
            }
            Column::By => { d.text(ui.s.person(&track.added_by), BODY, place, quiet); }
            Column::Added => { d.text(&ago(&track.added_at, ui.s.now_ms, table.short), BODY, place, quiet); }
            Column::Released => { d.text(&if table.short { track.released.chars().take(4).collect() } else { day(&track.released) }, BODY, place, quiet); }
            Column::Length => {}
            Column::Plays => { let n = crate::stats::plays(&track.uri); d.text(&if n == 0 { "—".to_string() } else { n.to_string() }, BODY.even(), place, if n == 0 { quiet.fade(0.5) } else { quiet }); }
        }
    }
    if table.length { d.text_at(&clock(track.ms + 500), BODY.even(), rect(c.right - 105.0, y, 59.6, 55.4), quiet, Align::Right); }
    let adding = ui.s.page == Page::Search && ui.s.add_to.is_some();
    if on > 0.0 || adding {
        let (name, action) = if adding { ("plus16", Action::RowAdd(n)) } else { ("dots16", Action::RowMenu(n)) };
        let center = (c.right - 24.0, y + 28.0);
        d.icon(name, center, 16.0, ui.lit(&action).fade(if adding { 1.0 } else { on }));
        ui.hit(Rect::around(center, 32.0, 32.0).cut(seen), action);
    }
}

/// The cover, the name and the buttons above the table.
fn header(ui: &Ui, list: &List, y: f32) {
    let (d, c) = (ui.d, columns(ui.s));
    let cover = rect(c.left, 105.89 + y, 128.13, 128.13);
    if list.uri == LIKED { d.fill(cover, 4.0, Color([0x50, 0x38, 0xa0], 1.0)); d.icon("heart24", cover.center(), 52.0, WHITE); } else { ui.cover(&list.cover, cover, 4.0); }
    let (x, wide) = (176.33, c.right - 176.33);
    d.text(list.kind_words(), BODY, rect(x, 129.13 + y, wide, 20.0), ui.text());
    d.text(list.title(), style(Face::Heavy, 32), rect(x, 146.61 + y, wide, 42.0), ui.text());
    let line = 204.45 + y;
    let mut at = x;
    if list.uri.contains(":playlist:") || list.uri == "demo" {
        at = 186.27;
        d.circle((at, line), 10.0, Color([0x1f; 3], 1.0));
        d.icon("plus16", (at, line), 12.0, ui.text());
        if list.mine { ui.hit(Rect::around((at, line), 20.0, 20.0), Action::Add); }
        at += 19.8;
        d.circle((at, line), 10.0, Color(ui.t.sky_top, 1.0));
        d.icon("person16", (at, line), 12.0, ui.dim());
        for face in &list.faces { at += 19.4; d.image(face, Rect::around((at, line), 20.0, 20.0), 10.0); }
        at += 13.4;
    }
    let known = |p: &Named| Named { name: ui.s.people.get(&p.uri).filter(|n| !n.is_empty()).unwrap_or(&p.name).clone(), uri: p.uri.clone() };
    let people: Vec<Named> = list.people.iter().map(known).filter(|p| !p.name.is_empty()).collect();
    for (i, person) in people.iter().enumerate() {
        if i > 0 { d.text(tr!("и", "and"), BODY, rect(at + 3.6, line - 9.2, 40.0, 20.0), ui.dim()); at += 7.2 + d.width(tr!("и", "and"), BODY); }
        let w = d.text(&person.name, BODY, rect(at, line - 9.2, wide, 20.0), ui.lit(&Action::Open(person.uri.clone())));
        if person.uri.contains(":artist:") { ui.hit(rect(at, line - 9.2, w, 20.0), Action::Open(person.uri.clone())); }
        at += w;
    }
    if list.followers > 0 { d.text(&format!("• {}", many(list.followers, ["сохранение", "сохранения", "сохранений"], ["save", "saves"])), BODY, rect(at + 4.0, line - 9.2, wide, 20.0), PALE); }
    let minutes = list.tracks.iter().map(|t| t.ms as u64).sum::<u64>() / 60_000;
    let long = if minutes >= 60 { trf!("{} ч. {} мин.", "{} hr {} min", minutes / 60, minutes % 60) } else { trf!("{minutes} мин.", "{minutes} min") };
    let show = list.uri.contains(":show:");
    d.text(&if show { episodes(list.total) } else { format!("{}, {long}", tracks(list.total)) }, BODY, rect(x, 214.49 + y, wide, 20.0), PALE);

    let line = 290.7 + y;
    let here = ui.s.now.playing && ui.s.now.context == context_of(&list.uri, &ui.s.me.uri);
    let play = Action::PlayList(list.uri.clone());
    let radius = 24.1 + 0.9 * ui.on(&play);
    d.circle((56.8, line), radius, ui.accent());
    ui.bright_glass(Rect::around((56.8, line), 2.0 * radius, 2.0 * radius), radius, &play);
    d.icon(if here { "pause24" } else { "play24" }, (56.8, line), 24.0, Color(ui.t.sky_bottom, 1.0));
    ui.hit(Rect::around((56.8, line), 48.0, 48.0), play);
    if let Some(track) = &ui.s.now.track {
        let frame = rect(96.76, 266.6 + y, 37.27, 47.3);
        ui.cover(&track.cover, frame.grow(-3.0), 4.0);
        d.border(frame, 6.0, 1.8, ui.text().fade(0.7 + 0.3 * ui.on(&Action::ShowPlaying)));
        ui.hit(frame, Action::ShowPlaying);
    }
    ui.button("shuffle24", (162.97, line), 24.0, 36.0, if ui.s.now.shuffle { ui.accent() } else { ui.dim() }, Action::Shuffle);
    if ui.s.now.shuffle { d.circle((162.97, line + 17.6), 2.0, ui.accent()); }
    let own = list.uri == crate::own::OWN;
    if !own { // these two are about Spotify
        let kept = list.tracks.iter().filter(|t| ui.s.cached.contains(&t.uri)).count() * 2 > list.tracks.len();
        ui.button("downloaded24", (203.14, line), 24.0, 36.0, if kept { ui.accent() } else { ui.dim().fade(0.5) }, Action::ListArrow);
        ui.button("dots24", (241.9, line), 24.0, 36.0, ui.dim(), Action::ListMenu);
    }
    let icon = c.right - 15.5;
    let free = if own { 185.0 } else { 262.0 }; // here the buttons on the left end
    ui.button("list16", (icon, line - 0.9), 16.0, 28.0, ui.dim(), Action::OrderMenu);
    if ui.s.focus == Some(Field::Find) || !ui.s.typed(Field::Find).is_empty() {
        let left = (icon - 197.0).max(free);
        let field = rect(left, line - 16.9, icon - 17.0 - left, 32.0);
        d.fill(field, 4.0, ui.text().fade(0.1));
        ui.button("search16", (field.x + 15.85, line - 0.9), 16.0, 32.0, ui.text(), Action::Focus(Field::Find));
        ui.field(Field::Find, rect(field.x + 32.0, field.y, field.w - 40.0, field.h), BODY, tr!("Найти в плейлисте", "Find in playlist"));
    } else {
        let words = ui.s.order.by.words();
        let order = d.width(words, BODY);
        let fits = icon - 53.0 - order > free; // in a narrow window only the icon is left
        if fits {
            d.text_at(words, BODY, rect(icon - 217.3, line - 10.4, 200.0, 20.0), ui.lit(&Action::OrderMenu), Align::Right);
            ui.hit(rect(icon - 16.4 - order, line - 16.0, order + 28.0, 32.0), Action::OrderMenu);
        }
        ui.button("search16", (if fits { (icon - 181.15).max(free + 16.0) } else { icon - 34.0 }, line - 0.9), 16.0, 32.0, ui.dim(), Action::Focus(Field::Find));
    }

    let mut x = c.left;
    let row = rect(c.left, 330.47 + y, c.right + 13.6 - c.left, 31.9);
    let kept = ui.s.is_kept(&list.uri);
    let keep = if kept { ("saved16", tr!("Сохранено", "Saved"), Action::Keep(list.uri.clone())) } else { ("save16", tr!("Сохранить", "Save"), Action::Keep(list.uri.clone())) };
    let keep = if show { (keep.0, if kept { tr!("В подписках", "Following") } else { tr!("Подписаться", "Follow") }, keep.2) } else { keep };
    let older = show && (list.tracks.len() as u32) < list.total;
    d.faded(row, 0.0, 20.0, true, || for (icon, words, action) in [keep, ("plus16", tr!("Ещё выпуски", "More episodes"), Action::Older(list.uri.clone())), ("plus16", tr!("Добавить", "Add"), Action::Add), ("mix16", tr!("Создать микс", "Create mix"), Action::Mix), ("pencil16", tr!("Название и сведения", "Name and details"), Action::Details)] {
        let foreign = !ui.s.is_theirs(&list.uri) && [":album:", ":playlist:", ":show:"].iter().any(|kind| list.uri.contains(kind)) && !crate::mixes::is_made(&list.uri);
        if own || match &action { Action::Keep(_) => !foreign, Action::Older(_) => !older, Action::Mix => show, _ => !list.mine } { continue; }
        let wide = 36.0 + d.width(words, BODY_BOLD) + 16.0;
        let chip = rect(x, row.y, wide, row.h);
        d.fill(chip, 16.0, ui.text().fade(0.1));
        ui.glass(chip, 16.0, &action);
        d.icon(icon, (x + 19.6, chip.center().1), 16.0, if icon == "saved16" { ui.accent() } else { ui.text() });
        d.text(words, BODY_BOLD, rect(x + 35.9, chip.y, wide, chip.h), ui.text());
        ui.hit(chip, action);
        x += wide + 8.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_close_the_gap() {
        // of the rows 0 to 6 the ones at 2 and 4 are gone
        let gap = |time| Some((vec![2, 4], time));
        assert_eq!([0, 1, 2, 3, 4].map(|n| sunk(&gap(0.0), n) / ROW), [0.0, 0.0, 1.0, 2.0, 2.0]);
        assert!(sunk(&gap(0.45), 2) > 0.0 && sunk(&gap(0.45), 2) < ROW && !closed(0.45));
        assert!(sunk(&gap(0.7), 4) == 0.0 && closed(0.7) && sunk(&None, 4) == 0.0);
    }

    #[test]
    fn only_seen_rows() {
        assert_eq!(visible_rows(0.0, 514.0, 457), (0, 10));
        assert_eq!(visible_rows(-100.0, 514.0, 457), (0, 8));
        assert_eq!(visible_rows(56.0, 112.0, 457), (1, 3));
        assert_eq!(visible_rows(57.0, 112.0, 457), (1, 4));
        assert_eq!(visible_rows(25_500.0, 514.0, 457), (455, 457));
        assert_eq!(visible_rows(0.0, 514.0, 0), (0, 0));
    }
}
