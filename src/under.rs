//! What stands under the lines of the lyrics: how a line in foreign letters is read, and what it means.
//! The reading comes from Windows itself; the meaning from the open service MyMemory, which gets nothing but the lines and answers for about 5000 letters a day.
use crate::web_api::encode;
use serde_json::Value;
use std::collections::HashMap;
use windows::Globalization::JapanesePhoneticAnalyzer;
use windows::Win32::Globalization::*;
use windows::core::HSTRING;

const HOST: &str = "https://api.mymemory.translated.net";
const PART: usize = 480; // bytes in one question; the service takes 500

fn kana(c: char) -> bool { ('\u{3041}'..='\u{30ff}').contains(&c) }
fn han(c: char) -> bool { ('\u{4e00}'..='\u{9fff}').contains(&c) || c == '々' }
fn cyrillic(c: char) -> bool { ('\u{400}'..='\u{52f}').contains(&c) }
/// Letters of the Latin alphabet with all their signs, and everything that is no letter.
fn plain(c: char) -> bool { !c.is_alphabetic() || c < '\u{250}' || ('\u{1e00}'..='\u{1eff}').contains(&c) }

/// Windows writes a text in other letters; the names of the ways are ICU's.
fn letters(way: &str, text: &str) -> Option<String> {
    let way: Vec<u16> = way.encode_utf16().collect();
    let mut room: Vec<u16> = text.encode_utf16().collect();
    let (mut count, mut limit) = (room.len() as i32, room.len() as i32);
    room.resize(room.len() * 6 + 32, 0);
    unsafe {
        let mut code = UErrorCode(0);
        let made = utrans_openU(way.as_ptr(), way.len() as i32, UTRANS_FORWARD, std::ptr::null(), 0, std::ptr::null_mut(), &mut code);
        if code.0 > 0 || made.is_null() { return None; }
        utrans_transUChars(made as *const _, room.as_mut_ptr(), &mut count, room.len() as i32, 0, &mut limit, &mut code);
        utrans_close(made);
        (code.0 <= 0).then(|| String::from_utf16_lossy(&room[..count.clamp(0, room.len() as i32) as usize]))
    }
}

/// A line in Japanese as it is said. Windows knows how the signs are read only when Japanese is among its languages; else they stay as they are.
fn japanese(line: &str) -> Option<String> {
    let mut said = String::new();
    if line.chars().any(han) && let Ok(words) = JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(line)) {
        for word in words { let yomi = word.YomiText().map(|y| y.to_string()).unwrap_or_default(); said += &if yomi.is_empty() { word.DisplayText().map(|d| d.to_string()).unwrap_or_default() } else { yomi }; said.push(' '); }
    }
    if said.trim().is_empty() { said = line.into(); }
    letters("Katakana-Latin; Hiragana-Latin", &said)
}

/// How the lines are read, for a reader who knows Latin letters and, if `russian`, the Russian ones. Empty where nothing has to be said.
pub fn readings(lines: &[String], russian: bool) -> Vec<String> {
    let in_japan = lines.iter().any(|l| l.chars().any(kana));
    lines.iter().map(|line| {
        if line.chars().all(|c| plain(c) || russian && cyrillic(c)) { return String::new(); }
        let said = if in_japan && line.chars().any(|c| kana(c) || han(c)) { japanese(line) } else { letters("Any-Latin", line) };
        said.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| s != line).unwrap_or_default()
    }).collect()
}

#[derive(Debug, PartialEq)]
pub enum Refusal { /** for today */ Limit, NoAnswer }

/// The different lines that have to be translated, in parts that fit into one question.
fn parts<'a>(lines: &'a [String], russian: bool) -> Vec<Vec<&'a str>> {
    let (mut parts, mut seen): (Vec<Vec<&str>>, Vec<&str>) = (vec![], vec![]);
    for line in lines.iter().map(|l| l.trim()).filter(|l| l.len() <= PART && l.chars().any(char::is_alphabetic) && !(russian && l.chars().all(|c| !c.is_alphabetic() || cyrillic(c)))) {
        if seen.contains(&line) { continue; }
        seen.push(line);
        match parts.last_mut() { Some(part) if part.iter().map(|l| l.len() + 1).sum::<usize>() + line.len() <= PART => part.push(line), _ => parts.push(vec![line]) }
    }
    parts
}

/// What the lines mean in Russian or English; empty where the line is in that language already.
pub fn meanings(agent: &ureq::Agent, base: Option<&str>, lines: &[String], russian: bool) -> Result<Vec<String>, Refusal> {
    let to = if russian { "ru" } else { "en" };
    let mut known: HashMap<&str, String> = HashMap::new();
    for part in parts(lines, russian) {
        let path = format!("{}/get?q={}&langpair=Autodetect%7C{to}", base.unwrap_or(HOST), encode(&part.join("\n")));
        let mut answer = agent.get(path).header("User-Agent", "Rustify").call().map_err(|_| Refusal::NoAnswer)?;
        let code = answer.status().as_u16();
        let answer: Value = answer.body_mut().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if code == 429 || answer["quotaFinished"] == true || answer["responseStatus"] == 429 { return Err(Refusal::Limit); }
        let data = &answer["responseData"];
        if data["detectedLanguage"].as_str().is_some_and(|l| l.starts_with(to)) { continue; }
        let Some(text) = data["translatedText"].as_str().filter(|_| code == 200) else {
            // two languages that are the same are refused with a number of their own
            if code == 200 || code == 403 { continue; }
            return Err(Refusal::NoAnswer);
        };
        let rows: Vec<&str> = text.split('\n').map(str::trim).collect();
        if rows.len() == part.len() { known.extend(part.iter().zip(rows).filter(|(a, b)| !a.eq_ignore_ascii_case(b)).map(|(a, b)| (*a, b.to_string()))); }
    }
    Ok(lines.iter().map(|l| known.get(l.trim()).cloned().unwrap_or_default()).collect())
}

/// Both, one below the other.
pub fn joined(readings: Vec<String>, meanings: Vec<String>) -> Vec<String> { readings.into_iter().zip(meanings).map(|(r, m)| [r, m].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(all: &[&str]) -> Vec<String> { all.iter().map(|l| l.to_string()).collect() }

    #[test]
    fn foreign_letters_are_read() {
        assert_eq!(readings(&lines(&["Hello, señor", "사랑해", "привет", ""]), true), ["", "salanghae", "", ""]);
        assert_eq!(readings(&lines(&["привет"]), false), ["privet"]);
        assert_eq!(readings(&lines(&["しずむ カタカナ"]), true), ["shizumu katakana"]);
        assert!(!readings(&lines(&["空の", "学校"]), true)[1].contains("xué"), "that would be Chinese");
        assert_eq!(readings(&lines(&["学校"]), true), ["xué xiào"]);
    }

    #[test]
    fn questions_are_short_and_not_asked_twice() {
        let song: Vec<String> = (0..40).map(|n| format!("line number {} of the song", n % 30)).collect();
        let parts = parts(&song, true);
        assert_eq!(parts.iter().map(Vec::len).sum::<usize>(), 30);
        assert!(parts.iter().all(|p| p.join("\n").len() <= PART));
        assert!(super::parts(&lines(&["Привет, мир", "♪", ""]), true).is_empty());
        assert_eq!(joined(lines(&["a", "", ""]), lines(&["b", "c", ""])), ["a\nb", "c", ""]);
    }

    /// Asks the real service: cargo test -- --ignored translator_answers
    #[test]
    #[ignore]
    fn translator_answers() {
        let all = meanings(&crate::web_api::agent(), None, &lines(&["Never gonna give you up", "", "Never gonna let you down", "Never gonna give you up"]), true).unwrap();
        println!("{all:?}");
        assert!(all[0] == all[3] && all[1].is_empty() && all[2].chars().any(cyrillic));
    }
}
