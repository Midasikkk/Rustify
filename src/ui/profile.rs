//! The page of the user: the friends, what is played most, the artists that are followed, the own playlists.
use super::pages::{Flow, HEAD, closed, flow};
use super::*;
use crate::friends;

pub(super) const GREEN: Color = Color([0x1e, 0xd7, 0x60], 1.0);
pub(super) const FRIEND: f32 = 60.0; // the height of a row

pub fn draw(ui: &Ui) {
    let s = ui.s;
    let own: Vec<Card> = s.cards.iter().filter(|c| !c.mine.is_empty() && c.mine == s.me.uri).cloned().collect();
    flow(ui, |f| {
        head(f, own.len());
        if s.circle.there { circle(f); }
        counted(f);
        if s.shelves.closed { closed(f); } else {
            let tops = s.tops[s.span].as_ref();
            spans(f, tr!("Любимые исполнители", "Top artists"));
            match tops {
                None => f.note(if s.busy { tr!("Загружаю…", "Loading…") } else { tr!("Пока ничего нет", "Nothing here yet") }),
                Some(tops) => {
                    if tops.artists.is_empty() && tops.tracks.is_empty() { f.note(tr!("За это время Spotify пока ничего не насчитал", "Spotify has nothing counted for this time yet")); }
                    if !tops.artists.is_empty() { f.cards(&tops.artists[..tops.artists.len().min(12)], 116.0); }
                    if !tops.tracks.is_empty() { f.head(tr!("Чаще всего играло", "Most played songs"), HEAD); f.tracks(&tops.tracks, 0); }
                }
            }
        }
        if !s.followed.is_empty() { f.head(tr!("Подписки", "Following"), HEAD); f.cards(&s.followed, 116.0); }
        if !own.is_empty() { f.head_with(tr!("Твои плейлисты", "Your playlists"), tr!("Новый плейлист", "New playlist"), Action::NewPlaylist(vec![])); f.cards(&own, 156.0); }
        if !s.recent.is_empty() { f.head(tr!("Недавно играло", "Recently played"), HEAD); f.tracks(&s.recent, s.tables().0.len()); }
    });
}

/// The photo, the name, and behind three dots what the menu of the account has.
fn head(f: &mut Flow, playlists: usize) {
    let (ui, d, c) = (f.ui, f.ui.d, columns(f.ui.s));
    let me = &ui.s.me;
    if f.sees(104.0) {
        ui.face(if me.below.is_empty() { &me.cover } else { &me.below }, &me.name, (c.left + 48.0, f.y + 48.0), 48.0);
        let (x, wide) = (c.left + 116.0, c.right - c.left - 116.0 - 44.0);
        d.text(tr!("Профиль", "Profile"), BODY, rect(x, f.y + 8.0, wide, 20.0), ui.dim());
        d.text(if me.name.is_empty() { tr!("Аккаунт", "Account") } else { &me.name }, style(Face::Heavy, 32), rect(x, f.y + 26.0, wide, 42.0), ui.text());
        let mut words = vec![];
        if playlists > 0 { words.push(many(playlists as u32, ["плейлист", "плейлиста", "плейлистов"], ["playlist", "playlists"])); }
        if !ui.s.followed.is_empty() { words.push(many(ui.s.followed.len() as u32, ["подписка", "подписки", "подписок"], ["following", "following"])); }
        d.text(&words.join(" • "), BODY, rect(x, f.y + 70.0, wide, 20.0), ui.dim());
        let dots = (c.right - 16.0, f.y + 48.0);
        d.icon("dots16", dots, 16.0, ui.lit(&Action::Account));
        ui.hit(Rect::around(dots, 32.0, 32.0).cut(f.seen), Action::Account);
    }
    f.y += 128.0;
}

/// How much was listened to in this Rustify, and what most.
fn counted(f: &mut Flow) {
    let (ui, d, c) = (f.ui, f.ui.d, columns(f.ui.s));
    let Some(all) = &ui.s.counted else { return };
    pills(f, tr!("Статистика", "Statistics"), 4, ui.s.counted_span, crate::stats::span_words, Action::Counted);
    if all.ms == 0 { return f.note(tr!("Здесь появится, сколько и что ты слушаешь в Rustify", "How much and what you play in Rustify will appear here")); }
    let minutes = all.ms / 60_000;
    let long = if minutes >= 60 { trf!("{} ч {} мин", "{} hr {} min", minutes / 60, minutes % 60) } else { trf!("{} мин", "{} min", minutes) };
    let wide = c.right - c.left;
    if f.sees(100.0) {
        d.text(&long, style(Face::Heavy, 32), rect(c.left, f.y, wide / 2.0, 42.0), ui.text());
        d.text(&format!("{} • {}", many(all.plays, ["прослушивание", "прослушивания", "прослушиваний"], ["play", "plays"]), tracks(all.songs)), BODY, rect(c.left, f.y + 46.0, wide / 2.0, 20.0), ui.dim());
        let (count, most, left) = (all.bars.len() as f32, *all.bars.iter().max().unwrap_or(&1) as f32, c.left + wide / 2.0 + 12.0);
        let step = (c.right - left) / count;
        let thick = (step * 0.7).min(22.0);
        for (n, ms) in all.bars.iter().enumerate() {
            let high = 3.0 + 65.0 * *ms as f32 / most.max(1.0);
            d.fill(rect(left + n as f32 * step + (step - thick) / 2.0, f.y + 72.0 - high, thick, high), thick.min(high).min(8.0) / 2.0, if *ms == 0 { ui.text().fade(0.12) } else { ui.accent() });
        }
    }
    f.y += 96.0;
    // the songs left, the artists right
    let half = (wide - 24.0) / 2.0;
    let count = |x: f32, y: f32, n: u32| d.text_at(&n.to_string(), BODY.even(), rect(x + half - 44.0, y, 40.0, 48.0), ui.dim(), Align::Right);
    d.text(tr!("Треки", "Songs"), BODY_BOLD, rect(c.left, f.y, half, 20.0), ui.dim());
    d.text(tr!("Исполнители", "Artists"), BODY_BOLD, rect(c.left + half + 24.0, f.y, half, 20.0), ui.dim());
    f.y += 26.0;
    for n in 0..all.tracks.len().max(all.artists.len()) {
        if f.sees(48.0) {
            if let Some((track, plays)) = all.tracks.get(n) {
                let action = Action::Again(n);
                let on = ui.on(&action);
                if on > 0.0 { d.fill(rect(c.left - 6.0, f.y, half + 6.0, 48.0), 8.0, Color(ui.t.row, 0.16 * on)); }
                ui.cover(&track.cover, rect(c.left, f.y + 5.0, 38.0, 38.0), 4.0);
                d.text(&track.name, BODY, rect(c.left + 48.0, f.y + 5.0, half - 94.0, 20.0), ui.text());
                d.text(&track.artist_names(), SMALL, rect(c.left + 48.0, f.y + 24.0, half - 94.0, 18.0), ui.dim());
                count(c.left, f.y, *plays);
                ui.hit(rect(c.left - 6.0, f.y, half + 6.0, 48.0).cut(f.seen), action);
            }
            if let Some((name, plays)) = all.artists.get(n) {
                let x = c.left + half + 24.0;
                d.text(&format!("{}", n + 1), BODY.even(), rect(x, f.y, 20.0, 48.0), ui.dim());
                d.text(name, BODY, rect(x + 24.0, f.y, half - 70.0, 48.0), ui.text());
                count(x, f.y, *plays);
            }
        }
        f.y += 48.0;
    }
    f.y += 24.0;
}

/// A headline, and beside it the spans of time; below it when there is no room.
fn spans(f: &mut Flow, words: &str) { pills(f, words, 3, f.ui.s.span, span_words, Action::Span) }
fn pills(f: &mut Flow, words: &str, count: usize, chosen: usize, span_words: fn(usize) -> &'static str, action: fn(usize) -> Action) {
    let (ui, d, c) = (f.ui, f.ui.d, columns(f.ui.s));
    let wide = |n: usize| d.width(span_words(n), BODY) + 24.0;
    let all = (0..count).map(wide).sum::<f32>() + 7.0 * (count - 1) as f32;
    let beside = c.left + d.width(words, HEAD) + 16.0 + all <= c.right;
    let (mut x, y) = if beside { (c.right - all, f.y + 1.0) } else { (c.left, f.y + 42.0) };
    for n in 0..count {
        let (area, open, action) = (rect(x, y, wide(n), 32.0), chosen == n, action(n));
        d.fill(area, 16.0, if open { ui.accent() } else { ui.text().fade(0.1) });
        if open { ui.bright_glass(area, 16.0, &action); } else { ui.glass(area, 16.0, &action); }
        d.text_at(span_words(n), BODY, area, if open { BLACK } else { ui.text() }, Align::Center);
        ui.hit(area.cut(f.seen), action);
        x += area.w + 7.0;
    }
    f.head(words, HEAD);
    if !beside { f.y += 40.0; }
}

pub(super) fn pill(f: &Flow, words: &str, left: f32, y: f32, main: bool, action: Action) -> f32 {
    let area = rect(left, y, f.ui.d.width(words, BODY_BOLD) + 32.0, 36.0);
    f.ui.d.fill(area, 18.0, if main { f.ui.accent() } else { f.ui.text().fade(0.1) });
    if main { f.ui.bright_glass(area, 18.0, &action); } else { f.ui.glass(area, 18.0, &action); }
    f.ui.d.text_at(words, BODY_BOLD, area, if main { BLACK } else { f.ui.text() }, Align::Center);
    f.ui.hit(area.cut(f.seen), action);
    area.right()
}

fn circle(f: &mut Flow) {
    let (ui, d, c, circle) = (f.ui, f.ui.d, columns(f.ui.s), &f.ui.s.circle);
    let wide = c.right - c.left;
    f.head(tr!("Друзья", "Friends"), HEAD);
    if !circle.on {
        f.y += d.paragraph(tr!("Видно, что сейчас слушают друзья с Rustify, а им видно тебя", "See what friends with Rustify listen to, and they see you"), BODY, 20.0, c.left, f.y, wide, ui.dim()) + 14.0;
        pill(f, tr!("Включить", "Turn on"), c.left, f.y, true, Action::FriendsOn);
        f.y += 68.0;
        return;
    }
    if circle.lost { f.note(tr!("Сервер друзей не отвечает, пробую снова", "The friends server doesn't answer, trying again")); }
    for friend in &circle.all {
        if f.sees(FRIEND) { row(f, friend); }
        f.y += FRIEND;
    }
    if circle.all.is_empty() && !circle.lost { f.y += d.paragraph(tr!("Пока никого. Отправь другу свой код или введи его", "Nobody yet. Send a friend your code or enter theirs"), BODY, 20.0, c.left, f.y, wide, ui.dim()); }
    f.y += 14.0;
    if !circle.code.is_empty() {
        let words = tr!("Твой код", "Your code");
        d.text(words, BODY, rect(c.left, f.y, 120.0, 36.0), ui.dim());
        let copy = tr!("Скопировать", "Copy");
        d.text(&friends::code(&circle.code), NAME, rect(c.left + d.width(words, BODY) + 12.0, f.y, 180.0, 36.0), ui.text());
        pill(f, copy, c.right - d.width(copy, BODY_BOLD) - 32.0, f.y, false, Action::CopyCode);
        f.y += 46.0;
        // the same friends and cuts on the phone
        let words = tr!("Rustify на телефоне", "Rustify on the phone");
        d.text(words, BODY, rect(c.left, f.y, 180.0, 36.0), ui.dim());
        let press = if circle.link.is_empty() { tr!("Подключить", "Connect") } else { tr!("Готово", "Done") };
        if !circle.link.is_empty() { d.text(&friends::code(&circle.link), NAME, rect(c.left + d.width(words, BODY) + 12.0, f.y, 180.0, 36.0), ui.accent()); }
        else if circle.devices > 0 { d.text(tr!("подключён", "connected"), BODY, rect(c.left + d.width(words, BODY) + 12.0, f.y, 120.0, 36.0), GREEN); }
        pill(f, press, c.right - d.width(press, BODY_BOLD) - 32.0, f.y, false, Action::LinkPhone);
        f.y += 46.0;
        if !circle.link.is_empty() { f.y += d.paragraph(tr!("Впиши этот код на телефоне: Профиль → Подключить к компьютеру. Друзья, вырезанные куски, очередь и свои файлы станут общими: файлы до 50 МБ передаются через сервер и сразу после этого там удаляются. Код действует 10 минут", "Enter this code on the phone: Profile → Connect to the computer. Friends, cuts, the queue and your own files will be shared: files of up to 50 MB go through the server and are deleted there right after. The code is good for 10 minutes"), BODY, 20.0, c.left, f.y, wide, ui.dim()) + 12.0; }
    }
    let add = tr!("Добавить", "Add");
    let left = c.right - d.width(add, BODY_BOLD) - 32.0;
    let field = rect(c.left, f.y, left - c.left - 10.0, 36.0);
    d.fill(field, 18.0, ui.t.card.into());
    if ui.s.focus == Some(Field::Friend) { d.border(field, 18.0, 1.8, ui.text()); }
    if f.sees(36.0) { ui.field(Field::Friend, rect(field.x + 16.0, field.y, field.w - 32.0, field.h), BODY, tr!("Код друга", "Friend's code")); }
    pill(f, add, left, f.y, !ui.s.typed(Field::Friend).trim().is_empty(), Action::AddFriend);
    f.y += 48.0;
    if circle.owner {
        pill(f, tr!("Добавить владельца Rustify", "Add the owner of Rustify"), c.left, f.y, false, Action::AddOwner);
        f.y += 48.0;
    }
    let mut page = setup::Page { ui, seen: f.seen, left: c.left, wide, y: f.y };
    page.switch(tr!("Показывать друзьям, что я слушаю", "Show friends what I listen to"), circle.shown, Action::FriendsShown);
    f.y = page.y + 2.0;
    let off = tr!("Выключить друзей", "Turn friends off");
    let area = rect(c.left, f.y, d.width(off, BODY), 24.0);
    d.text(off, BODY, rect(area.x, area.y, area.w + 4.0, area.h), ui.lit(&Action::FriendsOff));
    ui.hit(area.cut(f.seen), Action::FriendsOff);
    f.y += 52.0;
}

/// Since when they listen or have listened.
pub(super) fn when(s: &State, friend: &Friend) -> String {
    match &friend.track { None => String::new(), _ if friend.with_me && friend.plays(s.now_ms.max(friend.at)) => tr!("вместе с тобой", "with you").into(), _ if friend.plays(s.now_ms.max(friend.at)) => tr!("сейчас", "now").into(), _ if s.now_ms < friend.since() + 60_000 => tr!("только что", "just now").into(), _ => ago(&stamp(friend.since()), s.now_ms.max(friend.since()), true) }
}
pub(super) fn song(friend: &Friend) -> String {
    friend.track.as_ref().map_or(tr!("Пока ничего не играло", "Nothing played yet").to_string(), |t| if t.artists.is_empty() { t.name.clone() } else { format!("{} • {}", t.name, t.artist_names()) })
}

/// The photo with a green dot while they listen, the name, the song and since when.
pub(super) fn row(f: &Flow, friend: &Friend) {
    let (ui, d, c) = (f.ui, f.ui.d, columns(f.ui.s));
    let (play, menu) = (Action::PlayFriend(friend.id.clone()), Action::FriendMenu(friend.id.clone()));
    let area = rect(c.left, f.y, c.right - c.left, FRIEND);
    let on = ui.on(&play).max(ui.on(&menu));
    if on > 0.0 { d.fill(rect(area.x - 8.0, area.y, area.w + 16.0, area.h), 8.0, Color(ui.t.row, 0.16 * on)); }
    let photo = (area.x + 22.0, area.center().1);
    ui.face(&friend.cover, &friend.name, photo, 20.0);
    if friend.track.is_some() {
        if on > 0.0 { d.circle(photo, 20.0, BLACK.fade(0.6 * on)); d.icon("play16", photo, 16.0, WHITE.fade(on)); }
        ui.hit(area.cut(f.seen), play);
    }
    let plays = friend.plays(ui.s.now_ms.max(friend.at));
    if plays && on < 1.0 { d.circle((photo.0 + 15.0, photo.1 + 14.0), 6.5, Color(ui.t.sky_bottom, 1.0 - on)); d.circle((photo.0 + 15.0, photo.1 + 14.0), 4.5, GREEN.fade(1.0 - on)); }
    let when = when(ui.s, friend);
    let (left, right) = (area.x + 56.0, area.right() - 36.0);
    let beside = d.width(&when, SMALL) + 2.0;
    d.text(&friend.name, NAME, rect(left, area.y + 8.0, right - left - beside - 10.0, 24.0), ui.text());
    d.text_at(&when, SMALL, rect(right - beside, area.y + 8.0, beside, 24.0), if plays { GREEN } else { ui.dim() }, Align::Right);
    d.text(&song(friend), BODY, rect(left, area.y + 31.0, right - left, 20.0), ui.dim().mix(ui.text(), on));
    let dots = (area.right() - 14.0, area.center().1);
    d.icon("dots16", dots, 16.0, ui.lit(&menu).fade(0.5 + 0.5 * on));
    ui.hit(Rect::around(dots, 32.0, 32.0).cut(f.seen), menu);
}
