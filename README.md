# Rustify

**English** · [Русский](README.ru.md)

A lightweight Spotify client for Windows. Written in Rust with no browser inside: it opens instantly, uses about 100 MB of memory while playing and barely touches the CPU.

[![Rustify is now on your phone too: Rustify for Android](assets/screens/en/android.png)](https://github.com/Midasikkk/Rustify-Android)

![A playlist, a cover that moves with the music, and lyrics](assets/screens/en/playlist.png)

**[Download the latest version](https://github.com/Midasikkk/Rustify/releases/latest/download/Rustify-Setup.exe)** · [All versions and what's new](https://github.com/Midasikkk/Rustify/releases)

## Features

- Playlists, search, liked songs, queue, shuffle, repeat. Songs you have played stay in the cache and are not downloaded again
- Lyrics that light up word by word, in the window or full screen
- Under the lyrics, if you like: a translation, and Japanese, Korean and other scripts in Latin letters
- A cover and a starry sky that move with the music
- Skip parts of a song: mark the start and the end, and Rustify jumps over them from then on
- Edit your playlists: drag and drop, multi-select, duplicate search, undo with Ctrl+Z
- Create and delete playlists, save albums, follow artists and podcasts
- Podcasts go on where you stopped, with jumps of 15 and 30 seconds
- New releases of your artists on the home page
- Sleep timer: after some minutes or after this song, with a slow fade
- In mixes and search, songs you already have are marked, even in another version (slowed, sped up, remix)
- Your own files: drop music into the window, change its title and cover
- [Rustify for Android](https://github.com/Midasikkk/Rustify-Android) connects with one code: friends, skipped parts, the queue and your own files with their titles and covers are shared. A file that you add on one device appears on the other by itself, and your own file that plays on the phone is shown in Discord too. The files go through the friends' server: up to 50 MB each, deleted there as soon as the other device has them, or after a week
- When a phone or another device plays, Rustify shows its song and controls it, and the skipped parts are jumped over there too
- Home page: what you listened to lately on any device (Spotify's own mixes too), your playlists, top artists and songs, saved albums, and mixes made for you every day from similar music (the names of your top artists are looked up in Deezer's open catalogue, without any account). Spotify's personal mixes (Daily Mix, Discover Weekly) are found automatically if the regular Spotify is on this computer: only the addresses of the mixes are read from its files
- Profile: press your picture at the top to see your top artists and songs for a month, half a year or a year, and who you follow. Friends are there too: exchange a short code once and see at once what each other plays, on the home page too. Friends are off until you turn them on; then your name, your picture and the current song go to a small server (its code is in `server`), and turning them off deletes everything there. The loudness picture of songs you have heard goes there too, without your name: it is common to everybody and stays, so the window for skipping parts is drawn at once.
- Your own statistics: how long you listened in a week, a month, a year, and what you played most. Track lists have a column with your plays
- Listen together with a friend: the same song at the same place, press the dots beside them
- "Listening to Rustify" status in Discord, for your own files only or for all music
- Hotkeys that work over games, pause with a fade, a narrow always-on-top player
- English and Russian, switched with one button at the top
- Eight themes and an editor for your own: the whole window changes while you pick a color
- Send your theme to a friend as one line of text
- The cross minimizes to the tray and the music goes on, this can be switched off

![Full screen](assets/screens/cinema.png)

![Settings](assets/screens/en/settings.png)

## Requirements

- Windows 10 or 11, 64-bit
- Spotify Premium
- Your own Spotify Soloist key from the [Spotify developer site](https://developer.spotify.com/dashboard/soloist), and your own app there or an invitation from a friend who already has Rustify. All of it is free and needed only once
- The regular Spotify app, if possible: Rustify takes its fonts and icons from there. Without it, built-in replacements are used

## Installation

1. Download [Rustify-Setup.exe](https://github.com/Midasikkk/Rustify/releases/latest/download/Rustify-Setup.exe) and run it. The program is not signed, so Windows may show a warning: "More info" → "Run anyway". The install window lets you choose the program folder, where cached music is kept, a desktop shortcut and starting with Windows
2. Press "Open the site", create a Soloist key and copy it: Rustify stays in the corner above the browser and fills it in by itself. The key stays on your computer
3. If you installed Rustify from a friend's invitation file, just agree to the login in the browser. If not, the page for a new app opens by itself: Rustify shows what to fill in, the main thing is `http://127.0.0.1:8989/login` in the Redirect URIs field (already copied). Copy the Client ID, the login starts by itself
   You can invite a friend in the settings, on the "App" tab: Rustify makes a file for them and opens the page where you add the email of their Spotify. Spotify allows up to five people for one app
4. Spotify on this computer opens by itself. There or in Spotify on a phone in the same network, press the devices icon and choose Rustify. You only do this once: this is how Spotify lets Rustify play music

When a new version is out, a red line "Update available" appears at the top. Click it to see in a few lines what's new; press "Install" and Rustify updates itself. You can uninstall it like any other program, in Windows "Apps".

If Rustify ever closes because of an error, a window offers to send a report. It contains the error and the end of the log, without keys or song titles.

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual C++ build tools.

```
cargo test
cargo build --release
```

To see the window without an account: `cargo run --profile quick --features demo -- --sing`.

## Credits

Rustify is not affiliated with Spotify. The music is played by Spotify's own engine, which the program downloads from Spotify's servers on first launch. Spotify's fonts and icons are not stored here and are not distributed with the program.

The starry sky and the theme colors are based on the StarryNight theme from [spicetify-themes](https://github.com/spicetify/spicetify-themes) (MIT). Replacement icons: [Phosphor Icons](https://phosphoricons.com) (MIT). Lyrics: [LRCLIB](https://lrclib.net). Translations: [MyMemory](https://mymemory.translated.net). GTA radio mod: [GTA-VI-Spotify-Radio](https://github.com/c4k3ss/GTA-VI-Spotify-Radio) (MIT).
