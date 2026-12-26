//! What the user keeps at Spotify: their own playlists, saved albums and playlists of others, the artists they follow.
use super::*;

impl App {
    /// Whether an album, a playlist of somebody or an artist is kept. Asked for only when it cannot be known from what is here.
    pub(super) fn learn_kept(&mut self, uri: &str) {
        if self.state.kept.contains_key(uri) || !self.state.signed_in || !uri.starts_with("spotify:") { return; }
        let shelves = &self.state.shelves;
        let known = if uri.contains(":playlist:") { Some(self.state.cards.iter().any(|c| c.uri == uri)) }
            else if shelves.albums.iter().chain(&shelves.shows).chain(&self.state.followed).any(|c| c.uri == uri) { Some(true) }
            else if uri.contains(":album:") && self.fetched.contains_key("shelves") && !shelves.albums.is_empty() && shelves.albums.len() < 50 { Some(false) }
            else { None };
        if let Some(on) = known { if !uri.contains(":playlist:") { self.state.kept.insert(uri.into(), on); } return; }
        let (uri, name) = (uri.to_string(), uri.to_string());
        self.ask(move |api| api.is_saved(&uri), move |on| Event::Kept(name, on));
    }

    /// Keeps it or lets it go; the button shows it at once.
    fn keep(&mut self, uri: String) {
        let on = !self.state.is_kept(&uri);
        self.take_kept(&uri, on);
        let name = uri.clone();
        self.ask(move |api| api.save(&[uri], on), move |done| Event::KeptNow(name, on, done));
    }
    /// What is known here follows: the shelves of the home page and the page of the user.
    fn take_kept(&mut self, uri: &str, on: bool) {
        self.state.kept.insert(uri.into(), on);
        let card = if uri.contains(":artist:") { self.state.artists.get(uri).map(|a| a.0.clone()) } else { self.state.lists.get(uri).map(|l| Card { uri: uri.into(), name: l.name.clone(), below: l.people.first().map_or(String::new(), |p| p.name.clone()), cover: l.cover.clone(), year: if uri.contains(":album:") { l.description.chars().take(4).collect() } else { String::new() }, mine: if uri.contains(":playlist:") { l.people.first().map_or(String::new(), |p| p.uri.clone()) } else { String::new() }, ..Default::default() }) };
        let cards = if uri.contains(":artist:") { &mut self.state.followed } else if uri.contains(":album:") { &mut self.state.shelves.albums } else if uri.contains(":show:") { &mut self.state.shelves.shows } else { &mut self.state.cards };
        cards.retain(|c| c.uri != uri);
        if on && let Some(card) = card { cards.insert(0, card); }
        if uri.contains(":artist:") { self.keep_profile(); } else if uri.contains(":album:") || uri.contains(":show:") { self.store.keep("lists", "shelves", &self.state.shelves); } else { self.store.keep("lists", "cards", &self.state.cards); }
    }

    /// Spotify's answer.
    pub(super) fn kept_now(&mut self, uri: String, on: bool, done: std::result::Result<(), ApiError>) {
        match done {
            Ok(()) => self.say(match (uri.contains(":artist:") || uri.contains(":show:"), on) { (true, true) => tr!("Теперь в подписках", "Followed"), (true, false) => tr!("Больше не в подписках", "Unfollowed"), (false, true) => tr!("Сохранено в библиотеку", "Saved to your library"), (false, false) => tr!("Убрано из библиотеки", "Removed from your library") }),
            Err(error) => {
                self.take_kept(&uri, !on);
                self.state.renew |= matches!(error, ApiError::Http(403, _));
                if self.state.renew { self.say(tr!("Для этого войди в Spotify один раз снова: разрешение новое", "Log in to Spotify once more for this: it needs a new permission")); } else { self.say(&error.to_string()); }
            }
        }
    }

    pub(super) fn library(&mut self, action: Action) {
        match action {
            Action::Keep(uri) => self.keep(uri),
            Action::NewPlaylist(songs) => {
                self.state.inputs.insert(Field::Name, Input::with(tr!("Мой плейлист", "My playlist")));
                self.state.inputs.insert(Field::About, Input::default());
                self.state.inputs.entry(Field::Name).or_default().select_all();
                (self.state.making, self.state.dialog, self.state.focus) = (Some(songs), true, Some(Field::Name));
            }
            Action::DropList(uri) => {
                let name = self.state.name_of(&Page::List(uri.clone())).to_string();
                self.open_menu(vec![(&trf!("Удалить «{name}»?", "Delete \"{name}\"?"), "", false, Action::Nothing), (tr!("Да, удалить", "Yes, delete"), "trash16", false, Action::DropListNow(uri)), (tr!("Оставить", "Keep it"), "", false, Action::CloseMenu)]);
            }
            Action::DropListNow(uri) => { let name = uri.clone(); self.ask(move |api| api.save(&[uri], false), move |done| Event::Dropped(name, done)); }
            _ => {}
        }
    }

    pub(super) fn make_playlist(&mut self, songs: Vec<String>, name: String, about: String) { self.ask(move |api| api.create(&name, &about), move |card| Event::Made(songs, card)); }

    /// The new playlist opens, with the songs it was made for.
    pub(super) fn made(&mut self, songs: Vec<String>, card: Card) {
        let uri = card.uri.clone();
        let me = Named { name: self.state.me.name.clone(), uri: self.state.me.uri.clone() };
        self.state.lists.insert(uri.clone(), List { uri: uri.clone(), name: card.name.clone(), kind: "Закрытый плейлист".into(), people: vec![me], mine: true, ..Default::default() });
        self.state.cards.insert(0, Card { mine: self.state.me.uri.clone(), below: self.state.me.name.clone(), ..card });
        self.store.keep("lists", "cards", &self.state.cards);
        self.fetched.insert(uri.clone(), Instant::now()); // it is empty
        if songs.is_empty() { self.go(Page::List(uri)); return self.say(tr!("Плейлист создан", "The playlist is made")); }
        self.add_to(&uri, songs);
        self.say(&trf!("Создан плейлист «{}»", "Made the playlist \"{}\"", self.state.name_of(&Page::List(uri.clone()))));
    }

    pub(super) fn dropped_list(&mut self, uri: &str) {
        self.state.cards.retain(|c| c.uri != uri);
        self.state.shelves.heard.retain(|c| c.uri != uri);
        self.state.lists.remove(uri);
        self.store.forget("lists", uri);
        self.store.keep("lists", "cards", &self.state.cards);
        let gone = Page::List(uri.into());
        if self.settings.page == uri { self.settings.page = LIKED.into(); }
        if self.state.page == gone { self.show(Page::Home); }
        self.state.back.retain(|p| *p != gone);
        self.state.forward.retain(|p| *p != gone);
        self.state.find_owned();
        self.say(tr!("Плейлист удалён. Вернуть его можно 90 дней на сайте Spotify, в настройках аккаунта", "The playlist is deleted. For 90 days you can bring it back on Spotify's site, in the account settings"));
    }
}
