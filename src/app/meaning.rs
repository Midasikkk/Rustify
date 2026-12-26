//! The translation and the reading under the lyrics.
use super::*;
use crate::under::{self, Refusal};

impl App {
    pub(super) fn under_menu(&mut self) {
        self.open_menu(vec![(tr!("Под строками показывать", "Show under the lines"), "", false, Action::Nothing), (tr!("Перевод на русский", "Translation into English"), "microphone16", self.settings.meaning, Action::Under(true)), (tr!("Чтение латиницей", "Reading in Latin letters"), "pencil16", self.settings.reading, Action::Under(false))]);
    }
    pub(super) fn switch_under(&mut self, meaning: bool) {
        let on = if meaning { &mut self.settings.meaning } else { &mut self.settings.reading };
        *on = !*on;
        self.keep_settings();
        self.worn_out = false;
        self.state.under.clear();
        self.find_under();
    }

    /// Asks for what is wanted under the lines of the song that plays. What was translated once stays on the disk.
    pub(super) fn find_under(&mut self) {
        let (meaning, reading) = (self.settings.meaning, self.settings.reading);
        self.state.under_on = meaning || reading;
        let lines: Vec<String> = match &self.state.lyrics { Lyrics::Timed(lines) => lines.iter().map(Line::text).collect(), Lyrics::Plain(lines) => lines.clone(), _ => return };
        let Some(uri) = self.state.now.track.as_ref().map(|t| t.uri.clone()).filter(|_| self.state.under_on) else { return };
        let (agent, store, post, russian, tired) = (self.agent.clone(), self.store.clone(), self.post.clone(), !crate::words::english(), self.worn_out);
        let base = if cfg!(feature = "demo") { std::env::var("RUSTIFY_API").ok() } else { None };
        self.net.run(move || {
            let readings = if reading { under::readings(&lines, russian) } else { vec![String::new(); lines.len()] };
            let place = if russian { "meanings" } else { "meanings en" };
            let mut refusal = None;
            let kept: Option<Vec<String>> = store.read::<Vec<String>>(place, &uri).filter(|m| m.len() == lines.len());
            let meanings = match kept {
                _ if !meaning => vec![],
                Some(kept) => kept,
                None if tired => vec![],
                None => match under::meanings(&agent, base.as_deref(), &lines, russian) { Ok(found) => { store.keep(place, &uri, &found); found } Err(no) => { refusal = Some(no); vec![] } },
            };
            let meanings = if meanings.is_empty() { vec![String::new(); lines.len()] } else { meanings };
            post.send(Event::Under(uri, under::joined(readings, meanings), refusal));
        });
    }

    pub(super) fn under_came(&mut self, uri: &str, under: Vec<String>, refusal: Option<Refusal>) {
        match refusal {
            Some(Refusal::Limit) => if !std::mem::replace(&mut self.worn_out, true) { self.say(tr!("Бесплатный перевод на сегодня закончился, завтра продолжится", "The free translation is used up for today, it goes on tomorrow")); },
            Some(Refusal::NoAnswer) => self.say(tr!("Переводчик не ответил", "The translator didn't answer")),
            None => {}
        }
        if self.state.now.track.as_ref().is_some_and(|t| t.uri == uri) && self.state.under_on { self.state.under = if under.iter().all(String::is_empty) { vec![] } else { under }; }
    }
}
