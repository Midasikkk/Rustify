//! The page with the settings: a row of tabs, and below it what belongs to the open one.
use super::*;
use crate::assets::{Face, style};
use crate::pulse;

const HEAD: Style = style(Face::Title, 24);
pub(super) const RED: Color = Color([0xff, 0x6b, 0x6b], 1.0);

/// Lays the settings one below the other.
pub(super) struct Page<'a, 'b> { pub(super) ui: &'a Ui<'b>, pub(super) seen: Rect, pub(super) left: f32, pub(super) wide: f32, pub(super) y: f32 }

impl Page<'_, '_> {
    fn hit(&self, area: Rect, action: Action) { self.ui.hit(area.cut(self.seen), action); }
    pub(super) fn head(&mut self, words: &str) { self.ui.d.text(words, BODY_BOLD, rect(self.left, self.y, self.wide, 24.0), self.ui.text()); self.y += 26.0; }
    pub(super) fn note(&mut self, words: &str) { self.y += self.ui.d.paragraph(words, SMALL, 17.0, self.left, self.y, self.wide, self.ui.dim()) + 8.0; }

    /// A line that can be pressed; gives its area.
    fn row(&mut self, words: &str, high: f32, action: Action) -> Rect {
        let area = rect(self.left, self.y, self.wide, high);
        if action != Action::Nothing { self.ui.glass(rect(area.x - 10.0, area.y, area.w + 20.0, high), 6.0, &action); }
        self.ui.d.text(words, BODY, rect(area.x, area.y, area.w - 60.0, high), self.ui.text());
        if action != Action::Nothing { self.hit(area.grow(0.0), action); }
        self.y += high;
        area
    }
    /// One of several: the chosen one has a tick.
    fn choice(&mut self, words: &str, chosen: bool, action: Action) { let area = self.row(words, 38.0, action); if chosen { self.ui.d.icon("check16", (area.right() - 8.0, area.center().1), 16.0, self.ui.accent()); } }
    pub(super) fn switch(&mut self, words: &str, on: bool, action: Action) {
        let area = self.row(words, 42.0, action);
        let place = rect(area.right() - 38.0, area.center().1 - 10.0, 38.0, 20.0);
        self.ui.d.fill(place, 10.0, if on { self.ui.accent() } else { self.ui.text().fade(0.25) });
        self.ui.d.circle((if on { place.right() - 10.0 } else { place.x + 10.0 }, place.center().1), 7.5, if on { Color(self.ui.t.card, 1.0) } else { WHITE });
    }
    /// A small icon in a row that does something of its own.
    fn small(&self, icon: &str, x: f32, y: f32, action: Action) {
        let area = Rect::around((x, y), 32.0, 32.0);
        self.ui.glass(area, 16.0, &action);
        self.ui.d.icon(icon, (x, y), 16.0, self.ui.lit(&action));
        self.hit(area, action);
    }
    fn button(&mut self, words: &str, action: Action) {
        let area = rect(self.left, self.y, self.ui.d.width(words, BODY_BOLD) + 32.0, 34.0);
        self.ui.d.fill(area, 17.0, self.ui.text().fade(0.1));
        self.ui.glass(area, 17.0, &action);
        self.ui.d.text_at(words, BODY_BOLD, area, self.ui.text(), Align::Center);
        self.hit(area, action);
        self.y += 34.0;
    }
}

pub fn draw(ui: &Ui) {
    let (c, seen) = (columns(ui.s), page_area(ui.s));
    let mut page = Page { ui, seen, left: c.left, wide: c.right - c.left, y: TOP + 24.0 - ui.s.scroll };
    ui.d.faded(seen, 16.0, 0.0, false, || {
        ui.d.text(tr!("Настройки", "Settings"), HEAD, rect(page.left, page.y, page.wide, 34.0), ui.text());
        page.y += 48.0;
        tabs(&mut page);
        match ui.s.setup.tab { Tab::Sound => sound(&mut page), Tab::Keys => keys(&mut page), Tab::Themes => themes(&mut page), Tab::Styles => styles(&mut page), Tab::Program => program(&mut page) }
    });
    ui.page_height.set(page.y + ui.s.scroll - TOP + 24.0);
}

fn tabs(page: &mut Page) {
    let (d, mut x) = (page.ui.d, page.left);
    for tab in Tab::ALL {
        let (open, action) = (page.ui.s.setup.tab == tab, Action::Tab(tab));
        let wide = d.width(tab.words(), BODY) + 24.0;
        if x + wide > page.left + page.wide + 1.0 && x > page.left { (x, page.y) = (page.left, page.y + 40.0); }
        let area = rect(x, page.y, wide, 32.0);
        d.fill(area, 16.0, if open { page.ui.accent() } else { page.ui.text().fade(0.1) });
        if open { page.ui.bright_glass(area, 16.0, &action); } else { page.ui.glass(area, 16.0, &action); }
        d.text_at(tab.words(), BODY, area, if open { BLACK } else { page.ui.text() }, Align::Center);
        page.hit(area, action);
        x += wide + 7.0;
    }
    page.y += 56.0;
}

fn sound(page: &mut Page) {
    let (ui, setup) = (page.ui, &page.ui.s.setup);
    page.head(tr!("Качество звука", "Sound quality"));
    let tier = match ui.s.tier.as_str() { "low" => tr!("низкое", "low"), "normal" => tr!("обычное", "normal"), "high" => tr!("высокое", "high"), "very_high" => tr!("очень высокое", "very high"), "lossless" => tr!("без потерь", "lossless"), _ => "" };
    if !tier.is_empty() { page.note(&trf!("Сейчас играет: {tier}", "Playing now: {tier}")); }
    for (n, words) in [(4, tr!("Очень высокое, 320 кбит/с", "Very high, 320 kbps")), (3, tr!("Высокое, 160 кбит/с", "High, 160 kbps")), (2, tr!("Обычное, 96 кбит/с", "Normal, 96 kbps"))] { page.choice(words, setup.quality == n, Action::SetQuality(n)); }
    page.y += 24.0;
    page.switch(tr!("Выравнивать громкость треков", "Play all songs equally loud"), setup.normalize, Action::Normalize);
    if setup.normalize {
        for (n, words) in [(0, tr!("Уровень: тише", "Level: quiet")), (1, tr!("Уровень: обычный", "Level: normal")), (2, tr!("Уровень: громче", "Level: loud"))] { page.choice(words, setup.level == n, Action::Level(n)); }
    }
    page.y += 24.0;
    page.head(tr!("Переход между треками", "Crossfade"));
    page.note(tr!("Сколько секунд конец одного трека звучит вместе с началом следующего. Это настройка аккаунта, в самом Spotify она тоже поменяется", "For how many seconds the end of a song plays together with the start of the next one. It is a setting of the account: Spotify gets it too"));
    let area = rect(page.left, page.y + 12.0, page.wide - 84.0, 4.0);
    let part = setup.follow_flow as f32 / 12_000.0;
    ui.slider(area, part, Bar::Flow);
    ui.d.circle((area.x + area.w * part, area.center().1), 6.0, WHITE);
    let words = if setup.follow_flow == 0 { tr!("выключен", "off").to_string() } else { trf!("{} с", "{} s", setup.follow_flow / 1000) };
    ui.d.text_at(&words, BODY.even(), rect(page.left, page.y, page.wide, 28.0), ui.text(), Align::Right);
    page.y += 32.0;
    page.switch(tr!("Без пауз между треками", "Gapless playback"), setup.gapless, Action::Gapless);
    page.switch(tr!("Автовоспроизведение", "Autoplay"), setup.autoplay, Action::Autoplay);
    page.note(tr!("Когда плейлист или альбом закончился, играет микс из похожей музыки", "When a playlist or an album is over, a mix of similar music plays"));
    page.y += 24.0;
    page.head(tr!("Плавная пауза", "Smooth pause"));
    page.note(tr!("За сколько звук затихает на паузе и возвращается обратно", "How long the sound takes to fade out on pause and come back"));
    let area = rect(page.left, page.y + 12.0, page.wide - 84.0, 4.0);
    let part = setup.fade as f32 / FADE as f32;
    ui.slider(area, part, Bar::Fade);
    ui.d.circle((area.x + area.w * part, area.center().1), 6.0, WHITE);
    let words = if setup.fade == 0 { tr!("выключена", "off").to_string() } else { trf!("{},{} с", "{}.{} s", setup.fade / 1000, setup.fade / 100 % 10) };
    ui.d.text_at(&words, BODY.even(), rect(page.left, page.y, page.wide, 28.0), ui.text(), Align::Right);
    page.y += 32.0;
    page.y += 24.0;
    page.head(tr!("Куда играть", "Output"));
    let there = setup.devices.iter().any(|d| d.0 == setup.device);
    page.choice(tr!("Как в Windows", "The default of Windows"), !there, Action::Output(String::new()));
    for (id, name) in &setup.devices { page.choice(name, setup.device == *id, Action::Output(id.clone())); }
    page.switch(tr!("Монопольный режим", "Exclusive mode"), setup.exclusive, Action::Exclusive);
    page.note(tr!("Звук идёт мимо микшера Windows. Другие программы на этом устройстве молчат, пока играет музыка, а обложка и звёзды не двигаются в такт", "The sound passes by the Windows mixer. Other programs are silent on that device while music plays, and the cover and the stars do not move with it"));
    page.y += 24.0;
    page.head(tr!("Кэш треков", "Song cache"));
    page.note(tr!("Сколько места могут занять уже сыгранные треки, чтобы не качаться снова", "How much room the played songs may take so as not to be fetched again"));
    for gb in [1, 5, 10, 20, 50, 0] { page.choice(&if gb == 0 { tr!("Без ограничения", "No limit").to_string() } else { trf!("{} ГБ", "{} GB", gb) }, setup.cache_gb == gb, Action::CacheSize(gb)); }
}

fn keys(page: &mut Page) {
    let (ui, d, setup) = (page.ui, page.ui.d, &page.ui.s.setup);
    page.head(tr!("Поверх игр и других окон", "Over games and other windows"));
    page.note(tr!("Нажми на сочетание и набери новое. Esc оставит старое, Delete уберёт совсем", "Press a shortcut and type a new one. Esc keeps the old one, Delete removes it"));
    for n in 0..KEYS.len() {
        let words = key_words(n);
        let (middle, waits, action) = (page.y + 20.0, setup.waits == Some(n), Action::Rebind(n));
        d.text(words, BODY, rect(page.left, page.y, page.wide, 40.0), ui.text());
        let combo = if waits { tr!("Жду клавиши…", "Press the keys…").to_string() } else { setup.keys[n].map_or(tr!("не задано", "not set").to_string(), combo_words) };
        let wide = d.width(&combo, BODY) + 28.0;
        let chip = rect(page.left + page.wide - wide, middle - 15.0, wide, 30.0);
        d.fill(chip, 6.0, ui.text().fade(0.09));
        ui.glass(chip, 6.0, &action);
        if waits { d.border(chip, 6.0, 1.5, ui.accent()); }
        d.text_at(&combo, BODY, chip, if waits { ui.accent() } else if setup.keys[n].is_none() { ui.dim() } else if setup.taken[n] { RED } else { ui.text() }, Align::Center);
        if setup.taken[n] && !waits { d.text_at(tr!("занято", "taken"), SMALL, rect(chip.x - 80.0, page.y, 70.0, 40.0), RED, Align::Right); }
        page.hit(chip, action);
        page.y += 40.0;
    }
    page.y += 8.0;
    page.button(tr!("Вернуть как было", "Reset to default"), Action::KeysBack);
    page.y += 28.0;
    page.head(tr!("В окне Rustify", "In the Rustify window"));
    for (combo, words) in [(tr!("Пробел", "Space"), tr!("Пауза", "Pause")), ("Ctrl+→  Ctrl+←", tr!("Следующий и предыдущий трек", "Next and previous track")), ("Ctrl+↑  Ctrl+↓", tr!("Громкость", "Volume")), ("Ctrl+F", tr!("Быстрый поиск", "Quick search")), ("Ctrl+Shift+F", tr!("Поиск в открытом плейлисте", "Search in the open playlist")), ("Ctrl+K", tr!("Поиск в Spotify", "Search Spotify")), ("Ctrl+Z", tr!("Отменить", "Undo")),
        ("Ctrl+A", tr!("Выделить все треки", "Select all tracks")), ("Delete", tr!("Убрать выделенные треки", "Remove the selected tracks")), ("Ctrl+S", tr!("Перемешивание", "Shuffle")), ("Ctrl+R", tr!("Повтор", "Repeat")), ("Alt+S", tr!("Начало и конец куска для пропуска", "Start and end of a part to skip")), ("F11", tr!("Во весь экран", "Full screen"))] {
        d.text(words, BODY, rect(page.left, page.y, page.wide, 30.0), ui.text());
        d.text_at(combo, BODY, rect(page.left, page.y, page.wide, 30.0), ui.dim(), Align::Right);
        page.y += 30.0;
    }
}

fn themes(page: &mut Page) {
    let (d, setup) = (page.ui.d, &page.ui.s.setup);
    if let Some(paint) = &setup.paint { return self::paint(page, paint); }
    page.head(tr!("Цвета окна", "Window colors"));
    for (name, theme) in &setup.themes {
        let area = page.row("", 56.0, Action::SetTheme(name.clone()));
        let swatch = rect(area.x, area.y + 8.0, 64.0, 40.0);
        d.clipped(swatch, || for i in 0..20 { d.fill(rect(swatch.x, swatch.y + i as f32 * 2.0, 64.0, 2.5), 0.0, Color(theme.sky_top, 1.0).mix(Color(theme.sky_bottom, 1.0), i as f32 / 19.0)); });
        d.border(swatch, 4.0, 1.0, page.ui.text().fade(0.25));
        d.circle((swatch.x + 48.0, swatch.y + 26.0), 7.0, theme.button.into());
        d.bar(rect(swatch.x + 9.0, swatch.y + 21.0, 24.0, 3.0), theme.text.into());
        d.bar(rect(swatch.x + 9.0, swatch.y + 28.0, 16.0, 3.0), theme.subtext.into());
        d.text(if name == "Звёздная ночь" { tr!("Звёздная ночь", "Starry Night") } else { name }, BODY, rect(swatch.right() + 14.0, area.y, area.w - if *name == setup.theme { 220.0 } else { 90.0 }, 56.0), page.ui.text());
        if *name == setup.theme {
            d.icon("check16", (area.right() - 8.0, area.center().1), 16.0, page.ui.accent());
            page.small("pencil16", area.right() - 44.0, area.center().1, Action::Paint);
            if !crate::setup::is_ours(name) { page.small("trash16", area.right() - 80.0, area.center().1, Action::DropTheme(name.clone())); page.small("link16", area.right() - 116.0, area.center().1, Action::SendTheme(name.clone())); }
        }
    }
    page.y += 12.0;
    page.button(tr!("Сделать свою тему", "Make your own theme"), Action::NewTheme);
    page.y += 10.0;
    page.button(tr!("Вставить код темы от друга", "Paste a theme code from a friend"), Action::TakeTheme);
    page.y += 10.0;
    page.button(tr!("Открыть папку с темами", "Open the themes folder"), Action::ThemesFolder);
}

/// So far beside the picker the mouse still holds a colour.
pub const REACH: f32 = 6.0;

/// The colours of a theme on the left, the one that is held on the right.
fn paint(page: &mut Page, paint: &Paint) {
    let (ui, d) = (page.ui, page.ui.d);
    page.head(tr!("Своя тема", "Your own theme"));
    page.note(tr!("Выбери слева, что красить. Всё окно меняется сразу и сохраняется само", "Choose on the left what to paint. The whole window changes at once and is saved by itself"));
    let field = |what, area: Rect| {
        d.fill(area, 4.0, ui.text().fade(0.1));
        if ui.s.focus == Some(what) { d.border(area, 4.0, 1.0, ui.dim()); }
        d.clipped(page.seen, || ui.field(what, rect(area.x + 12.0, area.y, area.w - 24.0, area.h), BODY, tr!("Название", "Name")));
    };
    field(Field::Theme, rect(page.left, page.y, page.wide, 40.0));
    page.y += 56.0;
    let (top, half) = (page.y, page.wide * 0.5 - 12.0);
    let words = [tr!("Верх неба", "Top of the sky"), tr!("Низ неба", "Bottom of the sky"), tr!("Текст", "Text"), tr!("Второй текст", "Second text"), tr!("Кнопки", "Buttons"), tr!("Меню", "Menus"), tr!("Строка под мышкой", "Row under the mouse")];
    for (n, (words, color)) in words.into_iter().zip(paint.theme.colors()).enumerate() {
        let (area, action) = (rect(page.left, top + n as f32 * 40.0, half, 38.0), Action::PaintPart(n));
        if n == paint.part { d.fill(area, 6.0, ui.text().fade(0.12)); }
        ui.glass(area, 6.0, &action);
        d.circle((area.x + 20.0, area.center().1), 10.0, color.into());
        d.border(Rect::around((area.x + 20.0, area.center().1), 20.0, 20.0), 10.0, 1.0, ui.text().fade(0.35));
        d.text(words, BODY, rect(area.x + 40.0, area.y, area.w - 44.0, area.h), ui.text());
        page.hit(area, action);
    }
    // the shades of one hue: fuller to the right, darker to the bottom
    let shades = rect(page.left + half + 24.0, top, half, 176.0);
    let full: Color = crate::theme::from_hsv([paint.hsv[0], 1.0, 1.0]).into();
    d.across(shades, &[WHITE, full]);
    d.faded(shades, shades.h, 0.0, false, || d.fill(shades, 0.0, BLACK));
    let knob = |at: (f32, f32), color: Color| { d.circle(at, 9.0, BLACK.fade(0.5)); d.circle(at, 8.0, WHITE); d.circle(at, 6.0, color); };
    knob((shades.x + shades.w * paint.hsv[1], shades.y + shades.h * (1.0 - paint.hsv[2])), paint.theme.colors()[paint.part].into());
    page.hit(shades.grow(REACH), Action::Slide(Bar::Shade));
    let hues = rect(shades.x, shades.bottom() + 20.0, half, 14.0);
    let rainbow: Vec<Color> = (0..=6).map(|n| crate::theme::from_hsv([n as f32 / 6.0, 1.0, 1.0]).into()).collect();
    d.across(hues, &rainbow);
    knob((hues.x + hues.w * paint.hsv[0], hues.center().1), full);
    page.hit(hues.grow(REACH), Action::Slide(Bar::Hue));
    field(Field::Hex, rect(shades.x, hues.bottom() + 18.0, half, 36.0));
    page.y = top + 7.0 * 40.0 + 8.0;
    page.switch(tr!("Звёзды", "Stars"), paint.theme.stars, Action::PaintStars);
    page.y += 16.0;
    let done = front::pill(ui, tr!("Готово", "Done"), page.left + page.wide, page.y, true, Action::PaintDone);
    front::pill(ui, tr!("Вернуть как было", "Undo everything"), done, page.y, false, Action::PaintBack);
    page.y += 48.0;
}

fn styles(page: &mut Page) {
    let (ui, d) = (page.ui, page.ui.d);
    page.head(tr!("Обложка в такт музыке", "Cover that moves with the music"));
    page.y += 4.0;
    let wide = (page.wide - 24.0) / 3.0;
    for (n, (around, words)) in [(Around::Glow, tr!("Сияние", "Glow")), (Around::Ring, tr!("Кольцо NCS", "NCS ring")), (Around::None, tr!("Без анимации", "No animation"))].into_iter().enumerate() {
        let (area, action) = (rect(page.left + n as f32 * (wide + 12.0), page.y, wide, 148.0), Action::Around(around));
        let chosen = ui.s.around == around;
        d.fill(area, 8.0, ui.text().fade(0.06));
        ui.glass(area, 8.0, &action);
        if chosen { d.border(area, 8.0, 2.0, ui.accent()); }
        pulse::sample(d, (area.center().0, area.y + 60.0), 38.0, around, ui.t);
        d.text_at(words, BODY, rect(area.x, area.bottom() - 34.0, wide, 24.0), ui.text(), Align::Center);
        page.hit(area, action);
    }
    page.y += 172.0;
    page.head(tr!("Небо", "Sky"));
    page.switch(tr!("Звёзды вспыхивают вместе с басом", "Stars flash with the bass"), ui.s.stars_beat, Action::StarsBeat);
}

fn program(page: &mut Page) {
    page.head(tr!("Язык", "Language"));
    let english = crate::words::english();
    for (words, chosen) in [("Русский", !english), ("English", english)] { page.choice(words, chosen, if chosen { Action::Nothing } else { Action::Language }); }
    page.y += 24.0;
    page.head(tr!("При запуске открывать", "Open at start"));
    let start = &page.ui.s.setup.start;
    page.choice(tr!("Главную", "Home page"), *start == Start::Home, Action::StartWith(Start::Home));
    page.choice(tr!("Последний открытый плейлист или альбом", "The last open playlist or album"), *start == Start::Last, Action::StartWith(Start::Last));
    if let Start::At(at, name) = start {
        let name = Some(page.ui.s.name_of(at)).filter(|n| !n.is_empty()).unwrap_or(name); // as it is called now, or as it was when it was chosen
        page.choice(&if name.is_empty() { tr!("Свою страницу", "Your own page").to_string() } else { trf!("Свою страницу: {name}", "Your own page: {name}") }, true, Action::Nothing);
    }
    page.y += 8.0;
    page.button(tr!("Выбрать страницу вручную", "Choose a page yourself"), Action::PickStart);
    page.y += 28.0;
    page.switch(tr!("Запускать вместе с Windows", "Start with Windows"), page.ui.s.setup.autostart, Action::Autostart);
    page.switch(tr!("Крестик сворачивает в трей", "The cross minimizes to the tray"), page.ui.s.setup.tray, Action::Tray);
    for (words, icon, action) in [(tr!("Папка с кэшем музыки", "Music cache folder"), "folder16", Action::CacheFolder), (tr!("Выйти из программы", "Quit"), "cross16", Action::Quit)] {
        let area = page.row(words, 42.0, action);
        page.ui.d.icon(icon, (area.right() - 8.0, area.center().1), 16.0, page.ui.dim());
    }
    page.y += 24.0;
    page.head(tr!("Показывать в Discord", "Show in Discord"));
    let all = page.ui.s.setup.discord_all;
    page.choice(tr!("Только локальные треки", "Local tracks only"), !all, Action::DiscordAll(false));
    page.choice(tr!("Всю музыку", "All music"), all, Action::DiscordAll(true));
    page.y += 6.0;
    page.note(if all { tr!("Чтобы статус был один, открой в настройках Discord подключённый Spotify и выключи его показ в статусе", "To have just one status, open the connected Spotify in Discord's settings and turn off showing it as your status") } else { tr!("Остальную музыку показывает сам Spotify, если он подключён к Discord", "Spotify itself shows the other music if it is connected to Discord") });
    page.y += 12.0;
    if !page.ui.s.guest {
        page.head(tr!("Друзья", "Friends"));
        page.note(tr!("Rustify сделает файл-приглашение, с ним другу почти нечего настраивать. Позвать можно до пяти человек", "Rustify makes an invitation file that leaves your friend almost nothing to set up. You can invite up to five people"));
        page.button(tr!("Пригласить друга", "Invite a friend"), Action::Invite);
        page.y += 16.0;
    }
    page.note(&format!("Rustify {}", crate::update::MINE));
}
