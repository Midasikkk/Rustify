//! Colours of a theme: a small text file, one `key = value` in a line, `;` starts a remark.
pub type Rgb = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Theme { pub sky_top: Rgb, pub sky_bottom: Rgb, pub stars: bool, pub text: Rgb, pub subtext: Rgb, pub button: Rgb, pub card: Rgb, pub row: Rgb }

impl Default for Theme {
    fn default() -> Theme {
        Theme { sky_top: [0, 0, 0], sky_bottom: [0x14, 0x2b, 0x44], stars: true, text: [255; 3], subtext: [0xad, 0xb5, 0xbd], button: [0xff, 0xf3, 0xc4], card: [0x15, 0x22, 0x38], row: [0x8f, 0xbc, 0xff] }
    }
}

impl Theme {
    /// The colours one after another, as the editor shows them.
    pub fn colors(&self) -> [Rgb; 7] { [self.sky_top, self.sky_bottom, self.text, self.subtext, self.button, self.card, self.row] }
    pub fn color_mut(&mut self, n: usize) -> &mut Rgb { [&mut self.sky_top, &mut self.sky_bottom, &mut self.text, &mut self.subtext, &mut self.button, &mut self.card, &mut self.row].into_iter().nth(n).unwrap() }
    /// The file of this theme.
    pub fn text(&self) -> String {
        let mut text = String::from(tr!("; тема Rustify. Изменения видны сразу после сохранения\n", "; a Rustify theme. Changes are seen as soon as the file is saved\n"));
        for (key, color) in ["sky_top", "sky_bottom", "text", "subtext", "button", "card", "row"].iter().zip(self.colors()) { text += &format!("{key} = {}\n", hex(color)); }
        text + if self.stars { "stars = on\n" } else { "stars = off\n" }
    }

    /// A key that is missing keeps the colour of the starry night. The error names the line.
    pub fn parse(text: &str) -> Result<Theme, String> {
        let mut theme = Theme::default();
        for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split(';').next().unwrap().trim();
            if line.is_empty() { continue; }
            let wrong = |what: &str| trf!("строка {}: {what}", "line {}: {what}", number + 1);
            let (key, value) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())).ok_or_else(|| wrong(tr!("нужно «ключ = значение»", "\"key = value\" expected")))?;
            let place = match key {
                "sky_top" => &mut theme.sky_top, "sky_bottom" => &mut theme.sky_bottom, "text" => &mut theme.text, "subtext" => &mut theme.subtext,
                "button" => &mut theme.button, "card" => &mut theme.card, "row" => &mut theme.row,
                "stars" => { theme.stars = match value { "on" => true, "off" => false, _ => return Err(wrong(tr!("у stars бывает on или off", "stars can be on or off"))) }; continue; }
                _ => return Err(wrong(&trf!("не знаю «{key}»", "unknown \"{key}\""))),
            };
            *place = from_hex(value).ok_or_else(|| wrong(&trf!("«{value}» не похоже на цвет", "\"{value}\" doesn't look like a color")))?;
        }
        Ok(theme)
    }
}

const CODE: &str = "rustify:theme:";

/// A theme as a line that can be sent to somebody: the colours, whether there are stars, the name.
pub fn code(name: &str, theme: &Theme) -> String { format!("{CODE}{}{}:{name}", theme.colors().map(hex).concat(), theme.stars as u8) }

/// Finds such a line in what was copied, also with other words around it.
pub fn from_code(text: &str) -> Option<(String, Theme)> {
    let rest = &text[text.find(CODE)? + CODE.len()..];
    let (numbers, name) = rest.lines().next()?.split_once(':')?;
    if numbers.len() != 43 || !numbers.is_ascii() { return None; }
    let mut theme = Theme { stars: match &numbers[42..] { "0" => false, "1" => true, _ => return None }, ..Theme::default() };
    for n in 0..7 { *theme.color_mut(n) = from_hex(&numbers[n * 6..n * 6 + 6])?; }
    Some((name.trim().into(), theme))
}

pub fn hex(color: Rgb) -> String { format!("{:02x}{:02x}{:02x}", color[0], color[1], color[2]) }
pub fn from_hex(words: &str) -> Option<Rgb> {
    let hex = words.trim().trim_start_matches('#');
    let number = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6 && !hex.starts_with('+'))?;
    Some([(number >> 16) as u8, (number >> 8) as u8, number as u8])
}

/// A colour as its hue, how full it is and how bright, each from 0 to 1.
pub fn to_hsv(color: Rgb) -> [f32; 3] {
    let [r, g, b] = color.map(|c| c as f32 / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let far = high - low;
    let hue = if far == 0.0 { 0.0 } else if high == r { ((g - b) / far).rem_euclid(6.0) } else if high == g { (b - r) / far + 2.0 } else { (r - g) / far + 4.0 };
    [hue / 6.0, if high == 0.0 { 0.0 } else { far / high }, high]
}
pub fn from_hsv([h, s, v]: [f32; 3]) -> Rgb {
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + h * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

/// A name that Windows takes for a file and that none of `taken` has; a number is put behind it if needed.
pub fn free_name(wanted: &str, taken: &[String]) -> String {
    let name: String = wanted.chars().filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c)).take(40).collect();
    let name = name.trim().trim_end_matches('.').trim_end();
    let system = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str()) || name.len() == 4 && ["com", "lpt"].iter().any(|p| name.to_lowercase().starts_with(p));
    let name = if name.is_empty() || system { tr!("Моя тема", "My theme") } else { name };
    let free = |name: &str| !taken.iter().any(|t| t.to_lowercase() == name.to_lowercase());
    if free(name) { return name.into(); }
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let bare = if bare.is_empty() { name } else { bare };
    (2..).map(|n| format!("{bare} {n}")).find(|name| free(name)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_is_written_as_it_is_read() {
        let mut theme = Theme { stars: false, ..Theme::default() };
        for n in 0..7 { *theme.color_mut(n) = [n as u8, 200, 255 - n as u8]; }
        assert_eq!(theme.colors()[3], [3, 200, 252]);
        assert_eq!(Theme::parse(&theme.text()), Ok(theme));
    }

    #[test]
    fn a_theme_goes_to_a_friend() {
        let theme = Theme { stars: false, button: [1, 2, 250], ..Theme::default() };
        let words = format!("лови тему: {}  \r\nкрутая", code("Закат: 2", &theme));
        assert_eq!(from_code(&words), Some(("Закат: 2".into(), theme.clone())));
        for bad in ["", "rustify:theme:", "rustify:theme:12:x", &code("x", &theme).replace("0102fa", "zzzzzz"), &code("x", &theme)[..50], "rustify:theme:жжжжжжжжжжжжжжжжжжжжжж:x"] { assert_eq!(from_code(bad), None, "{bad}"); }
    }

    #[test]
    fn colours_go_there_and_back() {
        for color in [[0, 0, 0], [255; 3], [255, 0, 0], [0, 255, 0], [0, 0, 255], [18, 43, 68], [255, 243, 196], [120, 0, 119], [7, 7, 8]] {
            assert_eq!(from_hsv(to_hsv(color)), color);
            assert_eq!(from_hex(&hex(color)), Some(color));
        }
        assert_eq!(from_hsv([1.0, 1.0, 1.0]), [255, 0, 0]);
        assert_eq!((from_hex(" #Ff8000 "), from_hex("fff"), from_hex("+12345"), from_hex("жжж")), (Some([255, 128, 0]), None, None, None));
    }

    #[test]
    fn names_of_files_are_free() {
        let taken = ["Sky".to_string(), "Sky 2".into(), "7".into()];
        assert_eq!(["Mine", "sky", "Sky 2", " a/b? ", "", "nul", "COM1", "7", "..."].map(|n| free_name(n, &taken)), ["Mine", "sky 3", "Sky 3", "ab", "Моя тема", "Моя тема", "Моя тема", "7 2", "Моя тема"]);
    }

    #[test]
    fn theme_base_values() {
        assert_eq!(Theme::parse(include_str!("../themes/Звёздная ночь.ini")), Ok(Theme::default()));
        for file in std::fs::read_dir("themes").unwrap() { Theme::parse(&std::fs::read_to_string(file.unwrap().path()).unwrap()).unwrap(); }
    }

    #[test]
    fn theme_bad_colour_names_line() {
        assert_eq!(Theme::parse("text = ffffff\n\nbutton = zzz ; x"), Err("строка 3: «zzz» не похоже на цвет".into()));
        assert_eq!(Theme::parse("text ffffff"), Err("строка 1: нужно «ключ = значение»".into()));
        assert_eq!(Theme::parse("stars = maybe"), Err("строка 1: у stars бывает on или off".into()));
    }

    #[test]
    fn theme_missing_key_uses_base() {
        let theme = Theme::parse("\u{feff}; only the sky\nsky_bottom = #ff0000\nstars = off").unwrap();
        assert_eq!(theme, Theme { sky_bottom: [255, 0, 0], stars: false, ..Theme::default() });
    }
}
