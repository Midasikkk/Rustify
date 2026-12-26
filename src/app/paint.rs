//! The editor of the themes. What is painted is seen in the whole window at once and is kept as soon as the mouse lets go;
//! the themes of the program stay as they are, a change makes a copy.
use super::*;
use crate::theme::{free_name, from_hex, from_hsv, hex, to_hsv};

impl App {
    fn theme_file(&self, name: &str) -> PathBuf { self.folder.join("themes").join(format!("{name}.ini")) }
    fn theme_names(&self) -> Vec<String> { std::fs::read_dir(self.folder.join("themes")).into_iter().flatten().flatten().filter_map(|f| Some(f.file_name().to_str()?.strip_suffix(".ini")?.to_string())).collect() }
    /// Writes beside the file first: the window reads it as soon as it changes.
    pub(super) fn keep_theme(&mut self, name: &str, theme: &Theme) {
        if self.demo.is_some() { return; } // the demonstration has no themes of its own
        let (part, file) = (self.theme_file(name).with_extension("part"), self.theme_file(name));
        if std::fs::write(&part, theme.text()).and_then(|_| std::fs::rename(&part, &file)).is_err() { self.say(tr!("Тема не записалась, проверь папку с темами", "The theme wasn't saved, check the themes folder")); }
    }

    pub(super) fn paint(&mut self, action: Action) {
        match action {
            Action::Paint | Action::NewTheme => {
                let (from, theme) = (self.settings.theme.clone(), self.theme.clone());
                let own = !crate::setup::is_ours(&from) && action == Action::Paint;
                let shown = if own { from.clone() } else { free_name(if crate::setup::is_ours(&from) { tr!("Моя тема", "My theme") } else { &from }, &self.theme_names()) };
                self.state.inputs.insert(Field::Theme, Input::with(&shown));
                self.state.setup.paint = Some(Paint { from: (from.clone(), theme.clone()), name: own.then_some(from), hsv: [0.0; 3], part: 0, theme });
                self.hold(0);
                (self.scroll_to, self.state.scroll) = (0.0, 0.0);
                if action == Action::NewTheme { self.painted(); }
            }
            Action::PaintPart(n) => self.hold(n),
            Action::PaintStars => { if let Some(paint) = &mut self.state.setup.paint { paint.theme.stars = !paint.theme.stars; } self.show_paint(); self.painted(); }
            Action::PaintDone => { self.name_theme(); self.close_paint(); }
            Action::PaintBack => {
                let Some(paint) = self.state.setup.paint.take() else { return };
                if let Some(name) = paint.name.filter(|name| *name != paint.from.0 && self.demo.is_none()) { let _ = std::fs::remove_file(self.theme_file(&name)); }
                if !crate::setup::is_ours(&paint.from.0) { self.keep_theme(&paint.from.0, &paint.from.1); }
                self.settings.theme = paint.from.0;
                self.close_paint();
            }
            Action::SendTheme(name) => if let Some((_, theme)) = self.state.setup.themes.iter().find(|t| t.0 == name) {
                system::copy(&crate::theme::code(&name, theme));
                self.say(tr!("Код темы скопирован, отправь его другу", "The theme code is copied, send it to your friend"));
            },
            Action::TakeTheme => {
                let Some((name, theme)) = crate::theme::from_code(&system::paste()) else { return self.say(tr!("Сначала скопируй код темы, который прислали", "First copy the theme code you were sent")) };
                // it is here already
                let old = self.state.setup.themes.iter().find(|t| t.1 == theme).map(|t| t.0.clone());
                let name = old.unwrap_or_else(|| { let name = free_name(&name, &self.theme_names()); self.keep_theme(&name, &theme); name });
                self.settings.theme = name.clone();
                self.close_paint();
                self.say(&trf!("Тема «{}» добавлена", "The theme \"{}\" is added", name));
            }
            Action::DropTheme(name) => {
                if crate::setup::is_ours(&name) || self.demo.is_some() { return; }
                let Some(old) = std::fs::read_to_string(self.theme_file(&name)).ok().and_then(|t| Theme::parse(&t).ok()) else { return };
                if std::fs::remove_file(self.theme_file(&name)).is_err() { return self.say(tr!("Тема не удалилась", "The theme couldn't be deleted")); }
                self.done.push(edit::Done::Theme(name, old));
                self.settings.theme = Settings::default().theme;
                self.state.setup.paint = None;
                self.close_paint();
                self.say(tr!("Тема удалена. Ctrl+Z вернёт её", "The theme is deleted. Ctrl+Z brings it back"));
            }
            _ => {}
        }
    }

    fn close_paint(&mut self) {
        (self.state.setup.paint, self.state.focus) = (None, None);
        self.keep_settings();
        self.read_theme();
        self.fill_setup();
    }

    /// Takes one of the colours into the hand.
    fn hold(&mut self, n: usize) {
        let Some(paint) = &mut self.state.setup.paint else { return };
        let color = paint.theme.colors()[n];
        (paint.part, paint.hsv) = (n, to_hsv(color));
        self.state.inputs.insert(Field::Hex, Input::with(&hex(color)));
    }

    /// The mouse is in the square of the shades or on the line of the hues.
    pub(super) fn color(&mut self, bar: Bar, at: (f32, f32)) {
        let Some(paint) = &mut self.state.setup.paint else { return };
        if bar == Bar::Hue { paint.hsv[0] = at.0; } else { (paint.hsv[1], paint.hsv[2]) = (at.0, 1.0 - at.1); }
        let color = from_hsv(paint.hsv);
        *paint.theme.color_mut(paint.part) = color;
        self.state.inputs.insert(Field::Hex, Input::with(&hex(color)));
        self.show_paint();
    }

    pub(super) fn hex_typed(&mut self) {
        let Some((color, paint)) = from_hex(self.state.typed(Field::Hex)).zip(self.state.setup.paint.as_mut()) else { return };
        *paint.theme.color_mut(paint.part) = color;
        paint.hsv = to_hsv(color);
        self.show_paint();
        self.painted();
    }

    /// The whole window takes the colours at once, without the slow change to another theme.
    fn show_paint(&mut self) {
        let Some(paint) = &self.state.setup.paint else { return };
        self.theme = paint.theme.clone();
        if let Some(seen) = &mut self.seen { seen.theme = self.theme.clone(); }
        self.dirty = true;
        let _ = self.place();
    }

    /// Keeps what was painted. The first change gives a theme of the program a file of its own.
    pub(super) fn painted(&mut self) {
        let Some(paint) = &self.state.setup.paint else { return };
        let name = paint.name.clone().unwrap_or_else(|| free_name(self.state.typed(Field::Theme), &self.theme_names()));
        let theme = paint.theme.clone();
        self.keep_theme(&name, &theme);
        if let Some(paint) = &mut self.state.setup.paint { paint.name = Some(name.clone()); }
        if self.settings.theme != name { self.settings.theme = name; self.keep_settings(); }
    }

    /// The name that was typed becomes the one of the file.
    pub(super) fn name_theme(&mut self) {
        let Some(old) = self.state.setup.paint.as_ref().and_then(|p| p.name.clone()) else { return };
        let taken: Vec<String> = self.theme_names().into_iter().filter(|n| *n != old).collect();
        let name = free_name(self.state.typed(Field::Theme), &taken);
        self.state.inputs.insert(Field::Theme, Input::with(&name));
        if name == old || self.demo.is_some() || std::fs::rename(self.theme_file(&old), self.theme_file(&name)).is_err() { return; }
        if let Some(paint) = &mut self.state.setup.paint { paint.name = Some(name.clone()); }
        self.settings.theme = name;
        self.keep_settings();
    }
}
