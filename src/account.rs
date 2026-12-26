//! What Soloist keeps of the playback settings of the Spotify account: how the songs follow each other. The file `user_settings` is a protobuf list of entries
//! (1: whose, 2: which setting, 3: its value, 4: when it was changed), and the later change wins against the copy on Spotify's side, as for the quality.
use std::path::{Path, PathBuf};

const GAPLESS: u64 = 9;
const CROSSFADE: u64 = 10;
const LENGTH: u64 = 11; // of the crossfade, in milliseconds

/// How long the songs flow into each other (0: not at all), and whether there is no break between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow { pub flow: u32, pub gapless: bool }

fn number(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*at)?;
        *at += 1;
        n |= ((byte & 0x7f) as u64) << shift;
        if byte < 128 { return Some(n); }
    }
    None
}
fn put(out: &mut Vec<u8>, mut n: u64) { while n >= 128 { out.push(n as u8 | 0x80); n >>= 7; } out.push(n as u8); }
/// One field: a number (wire 0) or bytes (wire 2).
fn field(out: &mut Vec<u8>, name: u64, wire: u64, n: u64, bytes: &[u8]) {
    put(out, name << 3 | wire);
    if wire == 0 { put(out, n); } else { put(out, bytes.len() as u64); out.extend_from_slice(bytes); }
}
/// The fields of a message: name, number, bytes. Nothing if it looks different.
fn fields(b: &[u8]) -> Option<Vec<(u64, u64, &[u8])>> {
    let (mut at, mut all) = (0, vec![]);
    while at < b.len() {
        let key = number(b, &mut at)?;
        let n = number(b, &mut at)?;
        match key & 7 {
            0 => all.push((key >> 3, n, &b[..0])),
            2 => { let end = at.checked_add(n as usize)?; all.push((key >> 3, 0, b.get(at..end)?)); at = end; }
            _ => return None,
        }
    }
    Some(all)
}
fn part<'a>(all: &[(u64, u64, &'a [u8])], name: u64) -> Option<(u64, &'a [u8])> { all.iter().find(|f| f.0 == name).map(|f| (f.1, f.2)) }

/// The value of a setting: its first field.
fn value(file: &[u8], which: u64) -> Option<u64> {
    fields(file)?.iter().find_map(|e| { let e = fields(e.2)?; (part(&e, 2)?.0 == which).then(|| fields(part(&e, 3)?.1)?.first().map(|v| v.1))? })
}

fn read_from(file: &[u8]) -> Follow {
    let on = value(file, CROSSFADE) == Some(1);
    Follow { flow: if on { value(file, LENGTH).unwrap_or(5000) as u32 } else { 0 }, gapless: value(file, GAPLESS) != Some(0) }
}

/// The file with a setting changed or added. `kind` is the field of the value: 2 a yes or no, 3 a number.
fn with(file: &[u8], which: u64, kind: u64, n: u64, now: u64) -> Option<Vec<u8>> {
    let (mut out, mut there) = (vec![], false);
    let entry = |whose: &[u8]| {
        let (mut entry, mut held) = (vec![], vec![]);
        field(&mut held, kind, 0, n, &[]);
        field(&mut entry, 1, 2, 0, whose);
        field(&mut entry, 2, 0, which, &[]);
        field(&mut entry, 3, 2, 0, &held);
        field(&mut entry, 4, 0, now, &[]);
        entry
    };
    for (name, _, bytes) in fields(file)? {
        let e = fields(bytes)?;
        if part(&e, 2).is_some_and(|k| k.0 == which) { there = true; field(&mut out, name, 2, 0, &entry(part(&e, 1)?.1)); } else { field(&mut out, name, 2, 0, bytes); }
    }
    if !there { field(&mut out, 1, 2, 0, &entry(&[0x0a, 0])); }
    Some(out)
}

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(folder.join("data/cache/Users")).into_iter().flatten().flatten().map(|u| u.path().join("user_settings"))
}

pub fn read(folder: &Path) -> Follow { files(folder).find_map(|f| std::fs::read(f).ok()).map_or(Follow { flow: 0, gapless: true }, |f| read_from(&f)) }

/// Only while Soloist does not run. It is the setting of the account: the other devices get it too.
pub fn write(folder: &Path, follow: Follow, now: u64) {
    for path in files(folder) {
        let Ok(old) = std::fs::read(&path) else { continue };
        let was = read_from(&old);
        let mut new = Some(old.clone());
        if was.gapless != follow.gapless { new = new.and_then(|f| with(&f, GAPLESS, 2, follow.gapless as u64, now)); }
        if was.flow != follow.flow {
            new = new.and_then(|f| with(&f, CROSSFADE, 2, (follow.flow > 0) as u64, now));
            if follow.flow > 0 { new = new.and_then(|f| with(&f, LENGTH, 3, follow.flow as u64, now)); }
        }
        if let Some(new) = new.filter(|n| *n != old) { let _ = std::fs::write(path, new); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_changed_and_added_and_the_rest_stays() {
        let file = with(&[], 6, 2, 1, 5).unwrap();
        assert_eq!(read_from(&file), Follow { flow: 0, gapless: true });
        let file = with(&with(&with(&file, CROSSFADE, 2, 1, 6).unwrap(), LENGTH, 3, 3000, 6).unwrap(), GAPLESS, 2, 0, 6).unwrap();
        assert_eq!(read_from(&file), Follow { flow: 3000, gapless: false });
        let file = with(&file, LENGTH, 3, 12_000, 1_790_645_245_550).unwrap();
        assert_eq!((read_from(&file).flow, value(&file, 6), fields(&file).unwrap().len()), (12_000, Some(1), 4));
        assert_eq!(with(&[1, 2, 3], 6, 2, 1, 5), None, "another kind of file is left alone");
    }
}
