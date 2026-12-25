//! What the first start does by itself: it takes over what the user has copied on Spotify's site and goes on to the next step.
use super::*;
use crate::setup::is_client;
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};

const HOST: &str = "https://developer.spotify.com";
const HELP: (f32, f32) = (470.0, 700.0); // the small window beside the browser
const SITE: &str = "https://developer.spotify.com/dashboard/";

/// Whether it can be a key: Spotify does not say how one looks.
fn like_key(words: &str) -> bool { (20..=400).contains(&words.len()) && words.bytes().all(|b| b.is_ascii_graphic()) && !words.contains("://") && words.bytes().any(|b| b.is_ascii_digit()) && words.bytes().any(|b| b.is_ascii_alphabetic()) }
/// The Client ID in the address of the page of a Spotify app. The secret beside it looks the same, so the address goes before the words.
fn of_page(page: &str) -> Option<&str> { page.strip_prefix(SITE)?.get(..32).filter(|w| is_client(w)) }
/// Whether it was copied on Spotify's site for developers.
fn of_site(page: &str) -> bool { page.strip_prefix(HOST).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')) }
/// Whether it is surely the key. Firefox tells only the site, not the page: there the Client ID and its secret can be copied too.
fn sure_key(page: &str, words: &str) -> bool { page.starts_with(&format!("{SITE}soloist")) || of_site(page) && page.len() <= HOST.len() + 1 && !is_client(words) }
/// Whether what lies in the clipboard is taken: not what is in the field already, and what was there before only if it is copied once more.
fn is_new(words: &str, before: &str, field: &str, value: &str, copied: bool) -> bool { field != value && (copied || words != before) }

impl App {
    /// Opens the page that belongs to the step.
    pub(super) fn open_site(&mut self) {
        (self.helping, self.state.have) = (true, false);
        if !self.state.no_key { system::copy(crate::web_api::REDIRECT); }
        self.watch_copies();
        system::open(&format!("{SITE}{}", if self.state.no_key { "soloist" } else { "create" }));
    }

    /// From now on what is copied is looked at, until this step is done.
    pub(super) fn watch_copies(&mut self) {
        if !std::mem::replace(&mut self.state.site, true) { self.listen(); }
    }
    /// In the first steps that begins before the site is opened from here: its page may be open already.
    pub(super) fn listen(&mut self) {
        self.taken = system::paste().trim().to_string(); // it was there before
        unsafe { let _ = AddClipboardFormatListener(self.window); }
    }
    pub(super) fn stop_watching(&mut self) {
        self.state.site = false;
        if !self.state.first || self.state.signed_in { unsafe { let _ = RemoveClipboardFormatListener(self.window); } }
        self.taken.clear();
    }

    /// Something was copied just now, or the user has come back to the window.
    pub fn take_copied(&mut self, copied: bool) {
        if !(self.state.site || self.state.starting()) || !self.state.no_key && self.state.signed_in || system::copied_secretly() { return; }
        let (words, page) = (system::paste().trim().to_string(), system::copied_from());
        if words.is_empty() || !self.state.site && !of_site(&page) { return; }
        let new = |field, value: &str| is_new(&words, &self.taken, self.state.typed(field).trim(), value, copied);
        if self.state.no_key && like_key(&words) {
            if !new(Field::Key, &words) { return; }
            self.state.inputs.insert(Field::Key, Input::with(&words));
            (self.state.site, self.dirty) = (true, true);
            // what comes from anywhere else may be a password: the user decides
            let words = if sure_key(&page, &words) { self.act(Action::SaveKey); tr!("Ключ вставлен автоматически, готовлю звук", "The key was pasted automatically, getting the sound ready") }
                else { tr!("Вставлено автоматически. Если это ключ, нажми кнопку", "Pasted automatically. If this is the key, press the button") };
            self.say(words);
            self.raise();
        } else if !self.state.no_key && let Some(client) = of_page(&page).or(Some(words.as_str()).filter(|w| is_client(w))) {
            if !new(Field::Client, client) { return; }
            self.state.inputs.insert(Field::Client, Input::with(client));
            self.act(Action::SignIn);
            self.say(tr!("Client ID вставлен автоматически, жду вход в браузере", "The Client ID was pasted automatically, waiting for you to log in in the browser"));
        } else { return; }
        self.taken = words;
    }

    /// The sound has its key. With the invitation of a friend the browser opens at once, only to agree.
    pub(super) fn after_key(&mut self) {
        self.stop_watching();
        if !self.state.signed_in && is_client(self.state.typed(Field::Client).trim()) { self.act(Action::SignIn); }
        else if !self.state.signed_in && self.helping { self.open_site(); } // the browser is still in front: it goes on there
        else { self.raise(); }
    }

    /// While the user is busy on Spotify's site the window is small, in the corner and above the browser: what to do there stays in sight. After the last step it stands as before. True if it was moved just now.
    pub(super) fn help(&mut self) -> bool {
        let wanted = self.helping && self.state.starting();
        if wanted == self.beside.is_some() { return false; }
        self.state.width = 0.0; // draw anew
        unsafe {
            if wanted {
                let (free, grown) = (window::screen_of(self.window, true), |units: f32| (units * self.scale()).round() as i32);
                let (wide, high, edge) = (grown(HELP.0), grown(HELP.1).min(free.bottom - free.top), grown(12.0));
                self.beside = Some(window::stand(self.window));
                window::put(self.window, RECT { left: free.right - wide - edge, top: (free.bottom - high - edge).max(free.top), right: free.right - edge, bottom: (free.bottom - edge).max(free.top + high) });
            } else if let Some(old) = self.beside.take() { self.helping = false; window::put_back(self.window, old); }
            for order in [Some(HWND_NOTOPMOST), wanted.then_some(HWND_TOPMOST)].into_iter().flatten() { let _ = SetWindowPos(self.window, Some(order), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE); }
        }
        true
    }

    /// The last step is done in Spotify itself: it opens by itself, once.
    pub(super) fn to_spotify(&mut self) { if self.helping && self.state.signed_in && self.state.unpaired && !std::mem::replace(&mut self.led, true) { self.act(Action::OpenSpotify); } }

    /// Brings the window above the browser. Windows does not let a program take the keyboard from another one.
    pub(super) fn raise(&self) {
        if self.demo.is_some() || self.state.mini || !self.state.first || self.beside.is_some() { return; }
        unsafe {
            if IsIconic(self.window).as_bool() { let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE); }
            for order in [HWND_TOPMOST, HWND_NOTOPMOST] { let _ = SetWindowPos(self.window, Some(order), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE); }
        }
    }

    /// Makes the file for a friend, ready to be put into a chat, and opens the page where the friend's account is allowed to use this Spotify app.
    pub(super) fn invite(&mut self) {
        let client = self.settings.client.clone();
        if !is_client(&client) { return; }
        match crate::setup::invitation(&client) {
            Ok(file) if system::copy_file(&file) => {
                self.say(tr!("Файл скопирован: вставь его другу в чат. А на сайте впиши почту его Spotify", "The file is copied: paste it into a chat with your friend. On the site, add the email of their Spotify"));
                system::open(&format!("{SITE}{client}/users"));
            }
            _ => self.say(tr!("Приглашение не получилось, попробуй ещё раз", "The invitation didn't work, try again")),
        }
    }

    /// The mixes that the normal Spotify on this computer has shown are found without any links.
    pub(super) fn find_mixes(&mut self) {
        let user = self.state.me.uri.clone();
        if user.is_empty() || !self.state.signed_in || self.fetched.get("mixes").is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) { return; }
        self.fetched.insert("mixes".into(), Instant::now());
        let (since, renew, known) = (self.state.shelves.seen, self.state.shelves.renewed != mixes::today(), self.state.shelves.mixes.iter().map(|c| c.uri.clone()).collect::<Vec<_>>());
        self.ask(move |api| api.remembered(&user, since, &known, renew), |(cards, seen)| Event::Mixes(cards, seen));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_count_again_when_they_are_copied_again() {
        assert!(is_new("key", "key", "", "key", true)); // it lay in the clipboard before the site was opened
        assert!(!is_new("key", "key", "", "key", false)); // only the window was used again
        assert!(is_new("key", "", "", "key", false));
        assert!(!is_new("key", "", "key", "key", true)); // a browser may tell of one copy twice
    }

    #[test]
    fn copied_words_are_told_apart() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!((of_page(&format!("{SITE}{id}")), of_page(&format!("{SITE}{id}/settings")), of_page(&format!("{SITE}create"))), (Some(id), Some(id), None));
        assert_eq!(of_page(&format!("https://example.com/dashboard/{id}")), None);
        assert!([HOST, &format!("{HOST}/"), &format!("{SITE}soloist")].iter().all(|p| of_site(p) && sure_key(p, "Ab1-Ab1-Ab1-Ab1-Ab1-Ab1")));
        assert!(!sure_key(HOST, id) && !sure_key(&format!("{SITE}{id}"), "Ab1") && !sure_key("", "Ab1") && !of_site("https://developer.spotify.com.example.com") && !of_site(""));
        assert!(like_key("Ab1-Ab1-Ab1-Ab1-Ab1-Ab1") && !like_key(crate::web_api::REDIRECT) && !like_key("just some words that were copied 1") && !like_key("short1"));
    }
}
