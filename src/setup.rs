//! How the program puts itself on a computer and takes itself away again. The one file that is given away is the program itself.
use crate::model::{Field, Input, Install, State};
use crate::store::{Settings, Store};
use crate::system::{self, name};
use crate::update::MINE;
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Downloads, IShellLinkW, PropertiesSystem::IPropertyStore, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, Result, w};

macro_rules! theme { ($name:literal) => { ($name, include_str!(concat!("../themes/", $name, ".ini"))) } }
const THEMES: [(&str, &str); 8] = [theme!("Звёздная ночь"), theme!("Cotton-candy"), theme!("Forest"), theme!("Galaxy"), theme!("Orange"), theme!("Sky"), theme!("Sunrise"), theme!("Violet")];
const NO_WINDOW: u32 = 0x0800_0000;

/// The folder that has the program, its themes and its data: next to the program, or above it while it is being built.
pub fn home() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).find(|p| p.join("themes").join(THEMES[0].0).with_extension("ini").is_file()).map(Path::to_path_buf)
}
/// Whether this is the copy that lies beside its source: it neither installs nor updates itself.
pub fn own(home: &Path) -> bool { home.join("Cargo.toml").exists() }

fn place(variable: &str, rest: &str) -> PathBuf { PathBuf::from(std::env::var_os(variable).unwrap_or_default()).join(rest) }
fn target() -> PathBuf { place("LOCALAPPDATA", "Programs").join(name()) }
fn shortcut() -> PathBuf { place("APPDATA", "Microsoft/Windows/Start Menu/Programs").join(name()).with_extension("lnk") }
fn entry() -> String { format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}", name()) }

fn say(words: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(None, &HSTRING::from(words), &HSTRING::from(name()), style | MB_SETFOREGROUND) } }

/// The folder of an installed copy, as Windows knows it.
fn found() -> Option<PathBuf> { system::noted(&entry(), "InstallLocation").map(PathBuf::from).filter(|p| p.join("Rustify.exe").is_file() && !own(p)) }
/// The window of the installation has a name of its own, so that nobody takes it for the client.
pub fn window_name() -> String { format!("{} Setup", name()) }
fn cache_name() -> String { format!("{} cache", name()) }

/// What the window of the installation begins with.
pub fn plan() -> State {
    let mut state = State { install: Some(Install { found: found().map(|p| p.display().to_string()), desktop: true, ..Default::default() }), ..Default::default() };
    state.inputs.insert(Field::Place, Input::with(&target().to_string_lossy()));
    state
}

/// The program and the songs always get a folder of their own in the chosen one: the uninstaller takes all of it away.
pub fn inside(chosen: &Path, field: Field) -> PathBuf {
    let own = if field == Field::Cache { cache_name() } else { name() };
    if chosen.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&own)) { chosen.into() } else { chosen.join(own) }
}

fn typed(words: &str, field: Field) -> std::result::Result<PathBuf, String> {
    let words = words.trim().trim_matches('"').replace('/', "\\");
    let path = Path::new(&words);
    // `%` would mean something else to the command that takes the folder away
    let plain = path.is_absolute() && !words.contains('%') && path.components().all(|c| !matches!(c, std::path::Component::ParentDir));
    if plain { Ok(inside(path, field)) } else { Err(tr!("Такой папки быть не может, нажми «Обзор»", "This can't be a folder, press Browse").into()) }
}

/// A folder that is empty and can be written to. It is made if it is not there.
fn make(folder: &Path) -> std::result::Result<(), String> {
    if std::fs::read_dir(folder).is_ok_and(|mut f| f.next().is_some()) { return Err(trf!("В папке {} уже есть файлы, выбери другую", "There are already files in {}, choose another folder", folder.display())); }
    let trial = folder.join("trial");
    let good = std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&trial, "")).and_then(|_| std::fs::remove_file(&trial));
    good.map_err(|_| trf!("В папку {} нельзя записать, выбери другую", "Can't write to {}, choose another folder", folder.display()))
}

const INVITATION: &str = "Rustify-invite-";
/// A Client ID as Spotify writes it.
pub fn is_client(words: &str) -> bool { words.len() == 32 && words.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }
/// The Client ID of the friend in the name of the file; a browser may have put a number behind it.
fn invited(file: &Path) -> Option<String> { file.file_name()?.to_str()?.split_once(INVITATION)?.1.get(..32).filter(|w| is_client(w)).map(str::to_string) }

/// The program itself under a name that carries the Client ID, so that a friend needs no Spotify app of their own.
pub fn invitation(client: &str) -> std::io::Result<PathBuf> {
    let folder = if cfg!(feature = "demo") { std::env::temp_dir() } else { crate::disk::known(&FOLDERID_Downloads).unwrap_or_else(std::env::temp_dir) };
    let file = folder.join(format!("{INVITATION}{client}.exe"));
    std::fs::copy(std::env::current_exe()?, &file)?;
    Ok(file)
}

/// Puts the program where the user wants it, or a newer one in the place of an older, and starts it.
pub fn install(plan: &Install, place: &str, cache: &str) -> std::result::Result<(), String> {
    let old = plan.found.as_ref().map(PathBuf::from);
    let home = match &old { Some(home) => home.clone(), None => typed(place, Field::Place)? };
    let cache = if old.is_some() || cache.trim().is_empty() { None } else { Some(typed(cache, Field::Cache)?) };
    if old.is_none() {
        if cache.as_ref().is_some_and(|c| home.starts_with(c) || c.starts_with(&home)) { return Err(tr!("Программа и кэш должны лежать в разных папках", "The program and the cache need different folders").into()); }
        make(&home)?;
        if let Some(cache) = &cache { make(cache)?; }
    }
    close_client();
    if !system::alone(75) { return Err(tr!("Закрой Rustify и попробуй ещё раз", "Close Rustify and try again").into()); }
    let program = home.join("Rustify.exe");
    let put = || -> std::io::Result<()> {
        let aside = home.join("Rustify.old.exe");
        let _ = std::fs::remove_file(&aside);
        let _ = std::fs::rename(&program, &aside);
        std::fs::copy(std::env::current_exe()?, &program)?;
        let friend = invited(&std::env::current_exe()?);
        if old.is_some() && let Some(friend) = &friend {
            let store = Store { folder: home.join("data") };
            let settings = store.settings();
            if settings.client.is_empty() { store.keep_settings(&Settings { guest: true, client: friend.clone(), ..settings }); }
        }
        if old.is_none() {
            let store = Store { folder: home.join("data") };
            store.keep_settings(&Settings { english: crate::words::english(), guest: friend.is_some(), client: friend.unwrap_or_default(), ..Default::default() });
            if let Some(cache) = &cache { std::fs::create_dir_all(home.join("soloist"))?; std::fs::write(home.join("soloist").join(crate::soloist::CACHE), cache.display().to_string())?; }
        }
        refresh(&home)?;
        link(&program, &home, &shortcut()).map_err(std::io::Error::other)?;
        if old.is_none() {
            if plan.desktop && let Some(desktop) = on_desktop() { let _ = link(&program, &home, &desktop); }
            if plan.autostart { system::autostart_of(&program); }
        }
        Command::new(&program).current_dir(&home).spawn().map(|_| ())
    };
    put().map_err(|e| trf!("Rustify не установился: {e}", "Rustify was not installed: {e}"))
}

fn close_client() { unsafe { if let Ok(window) = FindWindowW(&HSTRING::from(name()), None) { let _ = PostMessageW(Some(window), WM_CLOSE, Default::default(), Default::default()); } } }

/// The shortcut on the desktop, which may lie in OneDrive.
fn on_desktop() -> Option<PathBuf> { Some(crate::disk::known(&FOLDERID_Desktop)?.join(name()).with_extension("lnk")) }

/// After the installation and after every change of the version: the themes and the line in the list of programs.
pub fn refresh(home: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(home.join("Rustify.old.exe"));
    let mark = home.join("data/version.txt");
    if std::fs::read_to_string(&mark).is_ok_and(|v| v == MINE) { return Ok(()); }
    std::fs::create_dir_all(home.join("data"))?;
    write_themes(home)?;
    let program = home.join("Rustify.exe").display().to_string();
    for (key, value) in [("DisplayName", name()), ("DisplayVersion", MINE.into()), ("DisplayIcon", program.clone()), ("InstallLocation", home.display().to_string()), ("UninstallString", format!("\"{program}\" --uninstall"))] {
        system::note(&entry(), key, &value);
    }
    // Windows remembers the icon of the shortcut, also for the taskbar, until it is told to look again
    for old in [Some(shortcut()), on_desktop()].into_iter().flatten().filter(|l| l.exists()) { let _ = link(&home.join("Rustify.exe"), home, &old); }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None); }
    std::fs::write(mark, MINE)
}

/// Whether a theme comes with the program: a new version writes it anew.
pub fn is_ours(theme: &str) -> bool { THEMES.iter().any(|t| t.0 == theme) }
fn write_themes(home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home.join("themes"))?;
    for (name, text) in THEMES { std::fs::write(home.join("themes").join(name).with_extension("ini"), text)?; }
    Ok(())
}

/// A shortcut, in the Start menu or on the desktop. It carries the name by which Windows knows the media card and the button in the taskbar.
fn link(program: &Path, home: &Path, place: &Path) -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.SetWorkingDirectory(&HSTRING::from(home))?;
        link.SetDescription(&HSTRING::from(tr!("Музыка из Spotify", "Music from Spotify")))?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &name().as_str().into())?;
        store.Commit()?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(place), true)
    }
}

/// `--uninstall`: everything goes, with the songs in the cache and the sign-in.
pub fn remove(home: &Path) {
    // only a folder that was made for the program is taken away
    let same = |a: &Path, b: &str| a.to_string_lossy().eq_ignore_ascii_case(b);
    if own(home) || !found().is_some_and(|f| same(&f, &home.to_string_lossy())) || !home.file_name().is_some_and(|n| same(Path::new(n), &name())) { return; }
    if say(tr!("Удалить Rustify вместе с входом и музыкой в кэше?", "Remove Rustify together with your login and the cached music?"), MB_YESNO | MB_ICONQUESTION) != IDYES { return; }
    let cache = crate::soloist::cache(&home.join("soloist"));
    close_client();
    let _ = system::alone(300);
    if cache.file_name().is_some_and(|n| same(Path::new(n), &cache_name())) {
        for _ in 0..20 { if std::fs::remove_dir_all(&cache).is_ok() || !cache.exists() { break; } std::thread::sleep(std::time::Duration::from_millis(200)); }
    }
    system::autostart(Some(false));
    system::keep_secret(&name(), "");
    system::forget(&entry());
    for link in [Some(shortcut()), on_desktop()].into_iter().flatten() { let _ = std::fs::remove_file(link); }
    // the program itself can only be deleted when it has ended
    let command = format!("/d /q /c \"for /l %i in (1,1,20) do (if exist \"{0}\" (ping -n 2 127.0.0.1 >nul & rmdir /s /q \"{0}\"))\"", home.display());
    let _ = Command::new("cmd.exe").raw_arg(command).current_dir(std::env::temp_dir()).creation_flags(NO_WINDOW).spawn();
}

const FAMILIES: [(&str, [&str; 2]); 2] = [("SpotifyMixUI", ["Regular", "Bold"]), ("SpotifyMixUITitle", ["Bold", "Extrabold"])];
const SCRIPTS: [&str; 6] = ["", "-Cyrl", "-Grek", "-Hebr", "-Arab", "-Thai"];

/// The folder of the Spotify of this computer: the one from its site, or the one from the Microsoft Store.
fn spotify() -> Option<PathBuf> {
    let usual = place("APPDATA", "Spotify");
    if usual.join("Apps").is_dir() { return Some(usual); }
    package(w!("SpotifyAB.SpotifyMusic_zpdnekdrzrea0")).filter(|p| p.join("Apps").is_dir())
}

/// What opens it. Links that begin with `spotify:` may belong to another program.
pub fn spotify_app() -> Option<String> {
    let usual = place("APPDATA", "Spotify").join("Spotify.exe");
    if usual.is_file() { return Some(usual.display().to_string()); }
    spotify().map(|_| "shell:AppsFolder\\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into())
}

/// Where a program from the Microsoft Store lies.
fn package(family: PCWSTR) -> Option<PathBuf> {
    unsafe {
        let (mut count, mut size) = (0, 0);
        let _ = GetPackagesByPackageFamily(family, &mut count, None, &mut size, None);
        if count == 0 { return None; }
        let (mut names, mut text) = (vec![PWSTR::null(); count as usize], vec![0u16; size as usize]);
        GetPackagesByPackageFamily(family, &mut count, Some(names.as_mut_ptr()), &mut size, Some(PWSTR(text.as_mut_ptr()))).ok().ok()?;
        let (mut path, mut size) = (vec![0u16; 1024], 1024);
        GetPackagePathByFullName(names[0], &mut size, Some(PWSTR(path.as_mut_ptr()))).ok().ok()?;
        path.truncate(size.saturating_sub(1) as usize);
        Some(PathBuf::from(String::from_utf16(&path).ok()?))
    }
}

const MARKS: &str = include_str!("../assets/icon-marks.txt");
/// The name of this list of icons. While it stays the same, a new version does not search again.
fn list() -> String { format!("{:016x}", mark(MARKS.as_bytes())) }

/// Takes the fonts and the icons from the Spotify of this computer. They belong to Spotify and are never given away with the program.
pub fn looks(home: &Path) {
    let out = home.join("assets/spotify");
    let fonts = !out.join("SpotifyMixUI-Regular.ttf").exists();
    let icons = !std::fs::read_to_string(out.join("icons.txt")).is_ok_and(|t| t.lines().next() == Some(&list()));
    if !fonts && !icons { return; }
    let Some(spotify) = spotify() else { return };
    let unpacked = home.join("data/spotify");
    let mut from = spotify.join("Apps/xpui");
    if !from.is_dir() {
        let archive = spotify.join("Apps/xpui.spa");
        if !archive.is_file() || std::fs::create_dir_all(&unpacked).is_err() { return; }
        let tar = place("SystemRoot", "System32/tar.exe");
        let _ = Command::new(tar).arg("-xf").arg(archive).arg("-C").arg(&unpacked).args(["fonts/SpotifyMixUI*", "*.js"]).creation_flags(NO_WINDOW).status();
        from = unpacked.clone();
    }
    if fonts { system::log(&format!("fonts of Spotify: {:?}", take_fonts(&from.join("fonts"), &out))); }
    if icons { system::log(&format!("icons of Spotify: {:?}", take_icons(&spotify, &from, &out))); }
    let _ = std::fs::remove_dir_all(&unpacked);
}

fn take_fonts(from: &Path, out: &Path) -> Result<()> {
    let all = || -> Result<()> {
        std::fs::create_dir_all(out)?;
        // the one that is looked for above comes last: then all of them are there
        for (family, weights) in FAMILIES.iter().rev() { for script in SCRIPTS.iter().rev() { for weight in weights.iter().rev() {
            let name = format!("{family}{script}-{weight}");
            std::fs::write(out.join(&name).with_extension("ttf"), unpack(&std::fs::read(from.join(name).with_extension("woff2"))?)?)?;
        } } }
        Ok(())
    };
    let done = all();
    if done.is_err() { for file in std::fs::read_dir(out).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "ttf")) { let _ = std::fs::remove_file(file.path()); } }
    done
}

/// Writes the icons that are found, under the name of the list by which they were looked for; how many of how many drawings.
/// What was found by an earlier list stays, what is not there is drawn with a free icon.
fn take_icons(spotify: &Path, scripts: &Path, out: &Path) -> std::io::Result<(usize, usize)> {
    let marks: Vec<(&str, u64)> = MARKS.lines().filter_map(|l| { let (icon, mark) = l.rsplit_once('\t')?; Some((icon, u64::from_str_radix(mark, 16).ok()?)) }).collect();
    let wanted: HashSet<u64> = marks.iter().map(|m| m.1).collect();
    let mut found = HashMap::new();
    let mut search = |file: &Path, wide| if let Ok(bytes) = std::fs::read(file) { drawings(&bytes, wide, |path| { let mark = mark(path); if wanted.contains(&mark) { found.entry(mark).or_insert_with(|| String::from_utf8_lossy(path).into_owned()); } }) };
    // most of its program lies ready-made in the snapshot, the rest in scripts
    search(&spotify.join("v8_context_snapshot.bin"), true);
    for file in std::fs::read_dir(scripts)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "js")) { search(&file.path(), false); }
    let name = |line: &str| line.split('\t').next().unwrap_or_default().to_string();
    // an icon of several drawings counts only as a whole
    let broken: HashSet<String> = marks.iter().filter(|m| !found.contains_key(&m.1)).map(|m| name(m.0)).collect();
    let mut lines: Vec<String> = marks.iter().filter(|m| !broken.contains(&name(m.0))).map(|(icon, mark)| format!("{icon}\t{}", found[mark])).collect();
    let count = (lines.len(), marks.len());
    lines.extend(std::fs::read_to_string(out.join("icons.txt")).unwrap_or_default().lines().filter(|l| broken.contains(&name(l))).map(String::from));
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("icons.txt"), format!("{}\n{}\n", list(), lines.join("\n")))?;
    Ok(count)
}

/// Everything in a file that looks like the path of a drawing ("M8 1.85..."), in letters of one byte or of two.
fn drawings(bytes: &[u8], wide: bool, mut each: impl FnMut(&[u8])) {
    let step = 1 + wide as usize;
    let letter = |i: usize| bytes.get(i).copied().filter(|b| (b.is_ascii_alphanumeric() || b" .,-".contains(b)) && (!wide || bytes.get(i + 1) == Some(&0)));
    let mut i = 0;
    while i < bytes.len() {
        if !matches!(letter(i), Some(b'M' | b'm')) { i += 1; continue; }
        let path: Vec<u8> = (i..).step_by(step).map_while(letter).collect();
        i += path.len() * step;
        each(&path);
    }
}

/// FNV-1a, as in tools/icon_marks.py.
fn mark(path: &[u8]) -> u64 { path.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)) }

/// A font from the form for web pages to the one for Windows.
fn unpack(woff2: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let stream = write.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, woff2.as_ptr() as _, woff2.len() as u32)?;
        let size = stream.GetFileSize()?;
        let (mut start, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut start, 0, size, &mut context)?;
        let font = std::slice::from_raw_parts(start as *const u8, size as usize).to_vec();
        stream.ReleaseFileFragment(context);
        Ok(font)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_friend_is_known_by_the_name_of_the_file() {
        let id = "0123456789abcdef0123456789abcdef";
        for name in [format!("Rustify-invite-{id}.exe"), format!("Rustify-invite-{id} (1).exe")] { assert_eq!(invited(&Path::new("C:/Downloads").join(name)), Some(id.into())); }
        for name in ["Rustify-Setup.exe", "Rustify-invite-.exe", "Rustify-invite-кто-то-там-очень-длинное-имя.exe"] { assert_eq!(invited(Path::new(name)), None); }
    }

    #[test]
    fn drawings_are_found_in_both_kinds_of_letters() {
        let path = b"M8 1.85.77.694H6.095V1.488q1.046-.077";
        let wide = [b"\x07x\0\"\0".to_vec(), path.iter().flat_map(|b| [*b, 0]).collect(), b"\"\0".to_vec()].concat();
        for (bytes, is_wide) in [([b"d:\"", &path[..], b"\"}"].concat(), false), (wide, true)] {
            let mut found = Vec::new();
            drawings(&bytes, is_wide, |p| found.push(p.to_vec()));
            assert_eq!(found, [path.to_vec()]);
        }
        assert_eq!(mark(b"a"), 0xaf63_dc4c_8601_ec8c); // the known value of FNV-1a
        assert_ne!(mark(b"M0 0"), mark(b"M0 1"));
    }

    #[test]
    #[ignore = "needs the calculator of Windows"]
    fn a_program_from_the_store_has_a_folder() { assert!(package(w!("Microsoft.WindowsCalculator_8wekyb3d8bbwe")).unwrap().join("AppxManifest.xml").is_file()); }

    #[test]
    fn a_program_that_is_not_there_has_no_folder() { assert_eq!(package(w!("Nobody.Nothing_0000000000000")), None); }

    #[test]
    fn the_program_gets_a_folder_of_its_own() {
        let at = |words: &str, field| typed(words, field).map(|p| p.display().to_string());
        assert_eq!(at("D:\\Games", Field::Place), Ok("D:\\Games\\Rustify".into()));
        assert_eq!(at(" \"D:\\Games\\rustify\" ", Field::Place), Ok("D:\\Games\\rustify".into()));
        assert_eq!(at("D:\\", Field::Cache), Ok("D:\\Rustify cache".into()));
        for wrong in ["", "Games", "\\Games", "D:Games", "D:\\a\\..\\b", "D:\\%TEMP%"] { assert!(at(wrong, Field::Place).is_err(), "{wrong}"); }
    }

    #[test]
    fn a_folder_with_files_is_left_alone() {
        let folder = std::env::temp_dir().join(format!("rustify-make-{}", std::process::id()));
        assert_eq!(make(&folder.join("new")), Ok(()));
        assert!(folder.join("new").is_dir() && make(&folder.join("new")).is_ok());
        assert!(make(&folder).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn every_theme_is_given_away() {
        let mut files: Vec<String> = std::fs::read_dir("themes").unwrap().map(|f| f.unwrap().path().file_stem().unwrap().to_str().unwrap().to_string()).collect();
        let mut inside: Vec<String> = THEMES.iter().map(|t| t.0.to_string()).collect();
        (files.sort(), inside.sort());
        assert_eq!(files, inside);
    }

    #[test]
    fn a_new_version_renews_its_own_themes_only() {
        let home = std::env::temp_dir().join(format!("rustify-themes-{}", std::process::id()));
        std::fs::create_dir_all(home.join("themes")).unwrap();
        std::fs::write(home.join("themes/Sky.ini"), "old").unwrap();
        std::fs::write(home.join("themes/Mine.ini"), "mine").unwrap();
        write_themes(&home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("themes/Mine.ini")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(home.join("themes/Sky.ini")).unwrap(), include_str!("../themes/Sky.ini"));
        std::fs::remove_dir_all(home).unwrap();
    }
}
