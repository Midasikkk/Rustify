//! Finds the parts of a song by ear: while it plays for the first time, this program listens to its own sound, notes four times a second how it
//! sounds, and looks for the places where that changes. The sound itself is not kept, only the times of the changes and a coarse curve of the loudness.
use crate::disk::loudness;
use crate::model::{Parts, Position};
use crate::work::{Event, Post};
use std::f32::consts::PI;
use std::sync::{Arc, Mutex};
use windows::Win32::Media::Audio::{*, Endpoints::IAudioMeterInformation};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetCurrentProcessId, SetEvent, CreateEventW, WaitForSingleObject};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::core::{Interface, Ref, Result, implement};

pub const RATE: u32 = 11_025; // samples a second: enough for the harmony and the drums
const WINDOW: usize = 4096;
const STEP: u32 = 250; // milliseconds between two notes
const FEATURES: usize = 21; // 12 tones, 8 bands, the loudness
const REACH: usize = 32; // notes on each side of a place that are compared: 8 seconds
const APART: usize = 32; // notes between two changes
const READ: std::time::Duration = std::time::Duration::from_millis(20); // Windows keeps only 30 ms of this sound, whatever is asked for

/// How loud the song is, five milliseconds a number; 0: not heard yet.
pub type Wave = Arc<Mutex<Vec<u8>>>;
pub const FINE: u32 = 5;
const DRIFT: i64 = 40; // milliseconds by which the clock may be wrong before the sound is put to another place

/// The loudest moment between two times, if at least a half of it was heard.
pub fn loudest(wave: &[u8], from: u32, to: u32) -> Option<u8> {
    let (from, to) = ((from / FINE) as usize, (to / FINE) as usize);
    let part = wave.get(from..to.max(from + 1).min(wave.len()))?;
    if part.is_empty() || part.iter().filter(|l| **l > 0).count() * 2 < part.len() { return None; }
    part.iter().copied().max()
}

/// Whether almost all of a song was heard; `cut` milliseconds of it are never played.
pub fn complete(wave: &[u8], cut: u32) -> bool { !wave.is_empty() && (wave.iter().filter(|l| **l > 0).count() + (cut / FINE) as usize) * 100 >= wave.len() * 90 }

/// Decibels as a number from 1 to 255.
fn level(decibels: f32) -> u8 { ((decibels + 42.0) * 6.6).clamp(1.0, 255.0) as u8 }

/// What plays now, told by the window.
#[derive(Clone, Default)]
pub struct Now { pub uri: String, pub length: u32, pub position: Position, pub playing: bool, pub volume: u8, pub cut: u32, pub known: bool, pub wave: Wave }

type Note = [f32; FEATURES];

struct Song { uri: String, notes: Vec<Option<Note>>, last: usize }

impl Song {
    /// Puts a note in its place. The sound comes in uneven portions, so now and then two notes fall into one place and the next one stays empty.
    fn put(&mut self, place: usize, note: Note) {
        for hole in self.last + 1..place { if place - self.last <= 3 && let Some(hole) = self.notes.get_mut(hole) { hole.get_or_insert(note); } }
        if let Some(empty) = self.notes.get_mut(place) { *empty = Some(note); }
        self.last = place;
    }
    /// Whether almost all of it was heard; `cut` milliseconds of it are never played.
    fn whole(&self, cut: u32) -> bool { (self.notes.iter().flatten().count() + (cut / STEP) as usize) * 100 >= self.notes.len() * 90 }
}

/// Listens until another song plays or this one is known.
pub struct Ear { now: Arc<Mutex<Now>> }
impl Drop for Ear { fn drop(&mut self) { self.now.lock().unwrap().uri.clear(); } }

impl Ear {
    pub fn hears(&self, uri: &str) -> bool { self.now.lock().unwrap().uri == uri }
    pub fn tell(&self, now: Now) { *self.now.lock().unwrap() = now; }
    pub fn listen(now: Now, post: Post) -> Ear {
        let now = Arc::new(Mutex::new(now));
        let shared = now.clone();
        let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            if let Err(error) = hear(&shared, &post) { crate::system::log(&format!("the sound cannot be heard: {error}")); }
        });
        Ear { now }
    }
}

/// `VAD\Process_Loopback` answers on another thread.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(HANDLE);
impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> { unsafe { SetEvent(self.0) } }
}

/// The sound of this process and of the ones it has started, and of nobody else.
pub fn own_sound() -> Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let mut wish = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: GetCurrentProcessId(), ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } } };
        // a PROPVARIANT with a VT_BLOB
        let blob: [usize; 3] = [65, size_of_val(&wish), &raw mut wish as usize];
        let ready = CreateEventW(None, false, false, None)?;
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(ready).into();
        let work = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(blob.as_ptr().cast()), &handler)?;
        WaitForSingleObject(ready, 5000);
        let (mut done, mut client) = (windows::core::HRESULT(0), None);
        work.GetActivateResult(&mut done, &mut client)?;
        let _ = CloseHandle(ready);
        done.ok()?;
        let client: IAudioClient = client.ok_or_else(windows::core::Error::empty)?.cast()?;
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 }; // 3: floating point
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 10_000_000, 0, &format, None)?;
        let capture = client.GetService()?;
        client.Start()?;
        Ok((client, capture))
    }
}

/// Seconds since the first question, for the demonstration.
#[cfg(feature = "demo")]
fn seconds() -> f32 { static BEGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); BEGIN.get_or_init(std::time::Instant::now).elapsed().as_secs_f32() }

/// How loud Soloist is at this moment, 0 to 1. Nothing if that cannot be told: it plays on another device or is muted in the mixer of Windows.
pub fn loud() -> Option<f32> {
    #[cfg(feature = "demo")]
    if std::env::args().any(|a| a == "--sing") { let at = seconds(); return Some(if std::env::args().any(|a| a == "--stuck") && (4.0..22.0).contains(&at) { 0.0 } else { 0.5 }); }
    unsafe {
        let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let sessions = list.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()?.GetSessionEnumerator().ok()?;
        let own = crate::soloist::process();
        let mut loudest = None;
        for n in 0..sessions.GetCount().ok()? {
            let Ok(session) = sessions.GetSession(n) else { continue };
            if own == 0 || session.cast::<IAudioSessionControl2>().and_then(|s| s.GetProcessId()).ok() != Some(own) || session.GetState().ok() != Some(AudioSessionStateActive) { continue; }
            let volume: ISimpleAudioVolume = session.cast().ok()?;
            if volume.GetMute().ok()?.as_bool() || volume.GetMasterVolume().ok()? == 0.0 { return None; }
            let peak = session.cast::<IAudioMeterInformation>().ok()?.GetPeakValue().ok()?;
            loudest = Some(peak.max(loudest.unwrap_or(0.0)));
        }
        loudest
    }
}

/// The devices the sound can go to: id and name.
pub fn outputs() -> Vec<(String, String)> {
    const NAME: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let all = || -> Result<Vec<(String, String)>> {
        unsafe {
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let there = list.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            (0..there.GetCount()?).map(|n| {
                let device = there.Item(n)?;
                let id = device.GetId()?;
                let text = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const _));
                Ok((text, device.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?.to_string()))
            }).collect()
        }
    };
    all().unwrap_or_default()
}

fn hear(shared: &Mutex<Now>, post: &Post) -> Result<()> {
    let first = shared.lock().unwrap().clone();
    let mut song = Song { uri: first.uri, notes: vec![None; (first.length / STEP) as usize + 1], last: 0 };
    let (client, capture) = own_sound()?;
    let fourier = Fourier::new(WINDOW);
    let (mut sound, mut fresh, mut told) = (vec![0f32; WINDOW], 0usize, 0);
    let hop = (RATE * STEP / 1000) as usize;
    let mut on = true;
    let grain = (RATE * FINE) as f32 / 1000.0; // samples in one number of the fine curve
    let mut end: Option<i64> = None; // the moment of the song at which the last sample was heard
    loop {
        let mut came = 0;
        if on { for _ in 0..5 { std::thread::sleep(READ); came += read(&capture, &mut sound)?; } fresh += came; } else { std::thread::sleep(std::time::Duration::from_millis(500)); }
        let now = shared.lock().unwrap().clone();
        if now.uri != song.uri { break; }
        if now.playing != on { on = now.playing; unsafe { if on { client.Start()? } else { client.Stop()? } } }
        if !on { end = None; continue; }
        let at = now.position.now(sky::now_ms() as u64, now.length);
        // the samples follow each other without a gap, only the clock trembles: so the place goes on from the last one
        if now.playing && now.volume > 0 && at > 0 {
            let guess = end.map(|e| e + came as i64 * 1000 / RATE as i64).filter(|g| (g - at as i64).abs() < DRIFT).map_or(at as i64, |g| g + (at as i64 - g) / 16);
            end = Some(guess);
            let (new, mut wave) = (&sound[sound.len() - came..], now.wave.lock().unwrap());
            for (n, piece) in new.chunks(grain as usize).enumerate() {
                let ms = guess - ((came as f32 - n as f32 * grain.floor()) * 1000.0 / RATE as f32) as i64;
                let loud = (piece.iter().map(|s| s * s).sum::<f32>() / piece.len() as f32).sqrt() / loudness(now.volume) as f32;
                if ms >= 0 && let Some(place) = wave.get_mut((ms / FINE as i64) as usize) { *place = level(20.0 * loud.max(1e-6).log10()); }
            }
        } else { end = None; }
        if now.known {
            // the parts were found another time, only the fine curve is missing
            fresh = 0;
            let from = sound.len() - WINDOW;
            sound.drain(..from);
            if complete(&now.wave.lock().unwrap(), now.cut) { post.send(Event::Heard(song.uri.clone())); break; }
            continue;
        }
        while fresh >= hop {
            fresh -= hop;
            let end = sound.len() - fresh;
            let middle = ((fresh + WINDOW / 2) as u64 * 1000 / RATE as u64) as u32;
            if now.playing && now.volume > 0 && at > middle { song.put(((at - middle) / STEP) as usize, fourier.note(&sound[end - WINDOW..end], loudness(now.volume) as f32)); }
        }
        sound.drain(..sound.len() - WINDOW - fresh);
        // what is known already is shown while the song goes on
        let known = song.notes.iter().flatten().count();
        let whole = song.whole(now.cut);
        if known >= told + 60 || whole {
            told = known;
            post.send(Event::Parts(song.uri.clone(), parts(&song.notes), whole));
            if whole { break; }
        }
    }
    unsafe { let _ = client.Stop(); }
    Ok(())
}

/// Takes what has come since the last time.
pub fn read(capture: &IAudioCaptureClient, sound: &mut Vec<f32>) -> Result<usize> {
    let before = sound.len();
    unsafe {
        while capture.GetNextPacketSize()? > 0 {
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 { sound.resize(sound.len() + count as usize, 0.0); } else { sound.extend_from_slice(std::slice::from_raw_parts(data.cast::<f32>(), count as usize)); }
            capture.ReleaseBuffer(count)?;
        }
    }
    Ok(sound.len() - before)
}

/// Looks at `size` samples at a time, a power of two.
pub struct Fourier { turns: Vec<(f32, f32)>, shape: Vec<f32> }

impl Fourier {
    pub fn new(size: usize) -> Fourier {
        let turn = |i: usize| 2.0 * PI * i as f32 / size as f32;
        Fourier { turns: (0..size / 2).map(|i| (turn(i).cos(), -turn(i).sin())).collect(), shape: (0..size).map(|i| 0.5 - 0.5 * turn(i).cos()).collect() }
    }

    /// The strength of every frequency.
    pub fn spectrum(&self, sound: &[f32]) -> Vec<f32> {
        let size = self.shape.len();
        let bits = size.trailing_zeros();
        let mut v: Vec<(f32, f32)> = (0..size).map(|i| { let j = i.reverse_bits() >> (usize::BITS - bits); (sound[j] * self.shape[j], 0.0) }).collect();
        let mut half = 1;
        while half < size {
            for start in (0..size).step_by(half * 2) {
                for i in 0..half {
                    let (c, s) = self.turns[i * (size / 2 / half)];
                    let (a, b) = (v[start + i], v[start + i + half]);
                    let b = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                    (v[start + i], v[start + i + half]) = ((a.0 + b.0, a.1 + b.1), (a.0 - b.0, a.1 - b.1));
                }
            }
            half *= 2;
        }
        v[..size / 2].iter().map(|c| c.0.hypot(c.1)).collect()
    }

    /// How a moment sounds.
    fn note(&self, sound: &[f32], volume: f32) -> Note {
        let loud = (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt() / volume;
        if loud < 1e-5 { let mut silence = [0.0; FEATURES]; silence[20] = -100.0; return silence; }
        let spectrum = self.spectrum(sound);
        let mut note = [0f32; FEATURES];
        let mut bands = [1e-9f32; 8];
        for (i, strength) in spectrum.iter().enumerate().skip(1) {
            let hertz = i as f32 * RATE as f32 / WINDOW as f32;
            if (110.0..1800.0).contains(&hertz) { note[((12.0 * (hertz / 440.0).log2()).round() as i32).rem_euclid(12) as usize] += strength; }
            bands[((hertz / 43.0).log2().max(0.0) as usize).min(7)] += strength * strength;
        }
        let length = note.iter().map(|t| t * t).sum::<f32>().sqrt().max(1e-9);
        for tone in &mut note[..12] { *tone /= length; }
        let mean = bands.iter().map(|b| b.ln()).sum::<f32>() / 8.0;
        for (i, band) in bands.iter().enumerate() { note[12 + i] = band.ln() - mean; }
        note[20] = 20.0 * loud.log10();
        note
    }
}

fn notes(sound: &[f32]) -> Vec<Option<Note>> {
    let (fourier, hop) = (Fourier::new(WINDOW), (RATE * STEP / 1000) as usize);
    (0..sound.len() / hop).map(|i| { let middle = i * hop; if middle < WINDOW / 2 || middle + WINDOW / 2 > sound.len() { None } else { Some(fourier.note(&sound[middle - WINDOW / 2..middle + WINDOW / 2], 1.0)) } }).collect()
}

/// The sound of a file, all of it.
fn decoded(file: &std::path::Path) -> Result<Vec<f32>> {
    use windows::Win32::Media::MediaFoundation::*;
    let mut sound = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let reader = MFCreateSourceReaderFromURL(&windows::core::HSTRING::from(file), None)?;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        let first = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetCurrentMediaType(first, None, &kind)?;
        let now = reader.GetCurrentMediaType(first)?;
        let (rate, channels) = (now.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, now.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.max(1) as usize);
        let every = rate as f32 / RATE as f32;
        let (mut sum, mut many, mut place) = (0.0, 0.0, 0.0f32);
        loop {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(first, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { break; }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            for frame in std::slice::from_raw_parts(data.cast::<f32>(), length as usize / 4).chunks_exact(channels) {
                sum += frame.iter().sum::<f32>() / channels as f32; many += 1.0; place += 1.0;
                if place >= every { while place >= every { place -= every; sound.push(sum / many); } (sum, many) = (0.0, 0.0); }
            }
            buffer.Unlock()?;
        }
    }
    Ok(sound)
}

/// The whole picture of a file at once, and its parts: nobody has to hear it first.
pub fn whole(file: &std::path::Path, length: u32) -> Option<(Parts, Vec<u8>)> {
    let sound = decoded(file).inspect_err(|e| crate::system::log(&format!("the picture of a file: {e}"))).ok().filter(|s| !s.is_empty())?;
    let grain = RATE as f32 * FINE as f32 / 1000.0;
    let wave = (0..(length / FINE) as usize).map(|n| {
        let piece = sound.get((n as f32 * grain) as usize..((n + 1) as f32 * grain) as usize).unwrap_or(&[]);
        level(10.0 * (piece.iter().map(|s| s * s).sum::<f32>() / piece.len().max(1) as f32).max(1e-12).log10())
    }).collect();
    Some((parts(&notes(&sound)), wave))
}

/// A coarser picture for other devices: a number for every tenth of a second. As text one letter each, from '0' (silence) to 'o'.
pub const COARSE: u32 = 100;
pub fn coarse(wave: &[u8]) -> Vec<u8> { wave.chunks((COARSE / FINE) as usize).map(|c| c.iter().copied().max().unwrap_or(0)).collect() }
pub fn letters(coarse: &[u8]) -> String { coarse.iter().map(|l| (b'0' + l / 4) as char).collect() }
pub fn numbers(letters: &str) -> Vec<u8> { letters.bytes().map(|l| l.saturating_sub(b'0').min(63) * 4).collect() }

/// The places where the song changes, and a bar of loudness for every second.
fn parts(notes: &[Option<Note>]) -> Parts {
    let per_second = 1000 / STEP as usize;
    let loud = notes.chunks(per_second).map(|c| { let known: Vec<f32> = c.iter().flatten().map(|n| n[20]).collect(); if known.is_empty() { 0 } else { level(known.iter().sum::<f32>() / known.len() as f32) } }).collect();
    let known: Vec<&Note> = notes.iter().flatten().collect();
    if known.len() < 4 * REACH { return Parts { marks: vec![], loud }; }
    // every feature counts from its own middle and in its own steps
    let count = known.len() as f32;
    let mut middle = [0f32; FEATURES];
    let mut spread = [0f32; FEATURES];
    for f in 0..FEATURES {
        middle[f] = known.iter().map(|n| n[f].max(-60.0)).sum::<f32>() / count;
        spread[f] = (known.iter().map(|n| (n[f].max(-60.0) - middle[f]).powi(2)).sum::<f32>() / count).sqrt().max(1e-3);
    }
    let weight = |f: usize| match f { 0..12 => 0.29, 12..20 => 0.35, _ => 1.0 }; // the harmony, the colour and the loudness are worth about the same
    let points: Vec<Option<Note>> = notes.iter().map(|n| n.map(|n| {
        let mut p = [0f32; FEATURES];
        for f in 0..FEATURES { p[f] = ((n[f].max(-60.0) - middle[f]) / spread[f]).clamp(-3.0, 3.0) * weight(f); }
        let length = p.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
        p.map(|x| x / length)
    })).collect();
    // how alike two moments are that lie less than 2 × REACH apart
    let wide = 2 * REACH;
    let like: Vec<f32> = (0..points.len()).flat_map(|i| (0..wide).map(move |d| (i, i + d))).map(|(i, j)| match (&points[i], points.get(j)) { (Some(a), Some(Some(b))) => a.iter().zip(b).map(|(a, b)| a * b).sum(), _ => 0.0 }).collect();
    // a change: both sides are alike in themselves and unlike each other
    let fade: Vec<f32> = (0..wide).map(|i| { let x = (i as f32 + 0.5 - REACH as f32) / REACH as f32; (-2.0 * x * x).exp() }).collect();
    let change: Vec<f32> = (0..points.len()).map(|t| {
        if t < 20 || t + 20 > points.len() { return 0.0; }
        let mut sum = 0.0;
        for i in 0..wide { for j in i..wide {
            let (Some(a), b) = ((t + i).checked_sub(REACH), t + j) else { continue };
            if b - REACH >= points.len() { continue; }
            sum += like[a * wide + j - i] * fade[i] * fade[j] * if (i < REACH) == (j < REACH) { 1.0 } else { -1.0 };
        } }
        sum
    }).collect();
    let mean = change.iter().sum::<f32>() / change.len() as f32;
    let step = (change.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / change.len() as f32).sqrt();
    let marks = (0..change.len()).filter(|&t| change[t] > mean + 0.35 * step && change[t] > 0.0 && (t.saturating_sub(APART)..(t + APART).min(change.len())).all(|o| change[o] < change[t] || o == t)).map(|t| t as u32 * STEP).collect();
    Parts { marks, loud }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a tone, then silence, then the tone muted in the mixer; quiet, but it needs a device.
    #[test]
    #[ignore]
    fn tells_sound_from_silence() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            crate::soloist::set_process(GetCurrentProcessId());
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = list.GetDefaultAudioEndpoint(eRender, eMultimedia).unwrap();
            let volume = device.Activate::<IAudioSessionManager>(CLSCTX_ALL, None).unwrap().GetSimpleAudioVolume(None, 0).unwrap();
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
            let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 20_000_000, 0, &format, None).unwrap();
            let out: IAudioRenderClient = client.GetService().unwrap();
            assert_eq!(loud(), None);
            let put = |strength: f32| { // half a second
                let sound = std::slice::from_raw_parts_mut(out.GetBuffer(RATE / 2).unwrap().cast::<f32>(), RATE as usize / 2);
                for (n, s) in sound.iter_mut().enumerate() { *s = strength * (n as f32 * 0.1).sin(); }
                out.ReleaseBuffer(RATE / 2, 0).unwrap();
            };
            let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
            put(0.005); put(0.0); put(0.005);
            client.Start().unwrap();
            wait(300);
            let begin = std::time::Instant::now();
            let tone = loud();
            println!("asked in {:?}", begin.elapsed());
            wait(500);
            let silence = loud();
            volume.SetMute(true, std::ptr::null()).unwrap();
            wait(400);
            let muted = loud();
            volume.SetMute(false, std::ptr::null()).unwrap();
            println!("{tone:?} {silence:?} {muted:?}");
            assert!(tone.unwrap() > 0.0 && silence == Some(0.0) && muted.is_none());
        }
    }

    #[test]
    fn the_fine_curve_knows_what_was_heard() {
        let wave = [vec![9u8; 90], vec![0; 10]].concat();
        assert_eq!((loudest(&wave, 0, 50), loudest(&wave, 440, 500), loudest(&wave, 460, 500), loudest(&wave, 900, 950)), (Some(9), None, None, None));
        assert!(complete(&wave, 0) && !complete(&wave[20..], 0) && complete(&wave[20..], 50) && !complete(&[], 0));
    }

    /// Tones with a beat, `seconds` long.
    fn music(tones: &[f32], loud: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize).map(|i| { let t = i as f32 / RATE as f32; tones.iter().map(|f| (2.0 * PI * f * t).sin()).sum::<f32>() * loud * (1.0 - (t * 2.0).fract() * 0.7) }).collect()
    }
    #[test]
    fn a_file_is_known_at_once() {
        // two seconds of silence and two of a tone, 8000 samples a second
        let sound: Vec<u8> = (0..32_000).flat_map(|n| if n < 16_000 { 0i16 } else { ((n as f32 * 0.3).sin() * 16_000.0) as i16 }.to_le_bytes()).collect();
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        for (n, bytes) in [(8000u32, 4), (16_000, 4), (2, 2), (16, 2)] { file.extend(&n.to_le_bytes()[..bytes]); }
        file.extend(b"data"); file.extend((sound.len() as u32).to_le_bytes()); file.extend(&sound);
        let size = (file.len() as u32 - 8).to_le_bytes(); file[4..8].copy_from_slice(&size);
        let path = std::env::temp_dir().join(format!("rustify-{}.wav", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let (parts, wave) = whole(&path, 4000).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((wave.len(), complete(&wave, 0), parts.loud.len()), (800, true, 4));
        assert!(wave[100] == 1 && wave[600] > 150, "{} {}", wave[100], wave[600]);
        let coarse = coarse(&wave);
        assert_eq!((coarse.len(), numbers(&letters(&coarse))[30]), (40, coarse[30] / 4 * 4));
        assert!(whole(std::path::Path::new("nothing.mp3"), 4000).is_none());
    }

    #[test]
    fn uneven_portions_leave_no_holes() {
        let mut song = Song { uri: String::new(), notes: vec![None; 100], last: 0 };
        for ms in (0..22_000u32).step_by(250) { song.put(((ms + ms / 250 % 3 * 100) / STEP) as usize, [1.0; FEATURES]); }
        assert_eq!(song.notes.iter().take(87).flatten().count(), 87);
        assert!(!song.whole(0) && song.whole(1000));
        song.put(95, [1.0; FEATURES]); // somebody has jumped there: what lies between was not heard
        assert!(song.notes[90].is_none());
    }

    #[test]
    fn a_tone_is_found_in_the_spectrum() {
        let strength = Fourier::new(WINDOW).spectrum(&music(&[440.0], 0.5, 1.0)[..WINDOW]);
        let top = (0..strength.len()).max_by(|a, b| strength[*a].total_cmp(&strength[*b])).unwrap();
        assert_eq!(top, (440.0 * WINDOW as f32 / RATE as f32).round() as usize);
    }

    #[test]
    fn changes_are_found_where_they_are() {
        let (verse, chorus) = ([220.0, 261.6, 329.6], [174.6, 440.0, 1046.5, 2093.0]);
        let song = [music(&verse, 0.05, 20.0), music(&chorus, 0.15, 16.0), music(&verse, 0.05, 24.0), music(&chorus, 0.15, 20.0)].concat();
        let marks = parts(&notes(&song)).marks;
        assert_eq!(marks.len(), 3, "{marks:?}");
        for (mark, real) in marks.iter().zip([20_000u32, 36_000, 60_000]) { assert!(mark.abs_diff(real) <= 500, "{marks:?}"); }
        assert_eq!(parts(&[None; 100]).marks, Vec::<u32>::new());
    }
}

/// With the real sound of Windows, a tone that nobody can hear: 66 dB below the loudest.
#[cfg(test)]
mod real {
    use super::*;

    /// The parts of real songs, to look at: RUSTIFY_SONGS = a folder with files.
    #[test]
    #[ignore = "needs songs"]
    fn parts_of_songs() {
        for file in std::fs::read_dir(std::env::var("RUSTIFY_SONGS").unwrap()).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "mp3")) {
            let sound = decoded(&file.path()).unwrap();
            let begin = std::time::Instant::now();
            let notes = notes(&sound);
            let heard = begin.elapsed();
            let parts = parts(&notes);
            println!("{} {}:{:02} ({heard:?} + {:?})\n  {}\n  {}", file.file_name().to_string_lossy(), sound.len() / RATE as usize / 60, sound.len() / RATE as usize % 60, begin.elapsed() - heard,
                parts.marks.iter().map(|m| format!("{}:{:04.1} ", m / 60_000, (m % 60_000) as f32 / 1000.0)).collect::<String>(),
                parts.loud.chunks(3).map(|c| [' ', '.', ':', '-', '=', '+', '*', '#', '@'][c.iter().map(|l| *l as usize).sum::<usize>() / c.len() / 29]).collect::<String>());
        }
    }

    #[test]
    #[ignore = "needs a sound device"]
    fn the_fine_curve_is_in_its_place() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let file = std::env::temp_dir().join(format!("rustify-wave-{}.wav", std::process::id()));
        let chunk = |name: &[u8], body: &[u8]| [name, &(body.len() as u32).to_le_bytes(), body].concat();
        let format = [1u32 << 16 | 1, 44_100, 88_200, 16 << 16 | 2].map(u32::to_le_bytes).concat();
        // nobody hears it: a tenth of a second of a very quiet tone in every second
        let tone: Vec<u8> = (0..44_100 * 8).flat_map(|i| (((i as f32 * 2.0 * PI * 1000.0 / 44_100.0).sin() * if i % 44_100 < 4_410 { 16.0 } else { 0.0 }) as i16).to_le_bytes()).collect();
        std::fs::write(&file, chunk(b"RIFF", &[b"WAVE".to_vec(), chunk(b"fmt ", &format), chunk(b"data", &tone)].concat())).unwrap();
        let sound = crate::disk::FileSound::start(&file, 0, 100, |_| ()).unwrap();
        let wave = Wave::new(Mutex::new(vec![0; 8000 / FINE as usize]));
        let now = |uri: &str| { let ms = sound.position().unwrap_or(0); Now { uri: uri.into(), length: 8000, position: Position { ms, at: sky::now_ms() as u64, moving: true }, playing: true, volume: 10, cut: 0, known: true, wave: wave.clone() } };
        let (post, _inbox) = Post::new(Default::default());
        let ear = Ear::listen(now("a"), post);
        for _ in 0..56 { std::thread::sleep(std::time::Duration::from_millis(125)); ear.tell(now("a")); }
        drop((ear, sound));
        std::fs::remove_file(&file).unwrap();
        let wave = wave.lock().unwrap();
        let begins: Vec<i32> = (3..7).map(|s| { let from = s * 200 - 100; (from..from + 200).find(|n| wave[*n] > 40).map_or(-1, |n| n as i32 * FINE as i32 - s as i32 * 1000) }).collect();
        println!("the tones begin {begins:?} ms beside their places");
        assert!(begins.iter().all(|b| b.abs() < 100));
    }

    #[test]
    #[ignore = "needs a sound device"]
    fn hears_itself_and_nobody_else() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let file = std::env::temp_dir().join(format!("rustify-ear-{}.wav", std::process::id()));
        let chunk = |name: &[u8], body: &[u8]| [name, &(body.len() as u32).to_le_bytes(), body].concat();
        let format = [1u32 << 16 | 1, 44_100, 88_200, 16 << 16 | 2].map(u32::to_le_bytes).concat();
        let tone: Vec<u8> = (0..44_100 * 4).flat_map(|i| (((i as f32 * 2.0 * PI * 1000.0 / 44_100.0).sin() * 16.0) as i16).to_le_bytes()).collect();
        std::fs::write(&file, chunk(b"RIFF", &[b"WAVE".to_vec(), chunk(b"fmt ", &format), chunk(b"data", &tone)].concat())).unwrap();
        let (_client, capture) = own_sound().unwrap();
        let sound = crate::disk::FileSound::start(&file, 0, 100, |_| ()).unwrap();
        let mut heard = Vec::new();
        for _ in 0..75 { std::thread::sleep(READ); read(&capture, &mut heard).unwrap(); } // it takes a moment until the first sound comes
        let (begin, before) = (std::time::Instant::now(), heard.len());
        for _ in 0..75 { std::thread::sleep(READ); read(&capture, &mut heard).unwrap(); }
        let share = (heard.len() - before) as f32 / begin.elapsed().as_secs_f32() / RATE as f32;
        assert!((0.95..1.05).contains(&share), "{share} of the sound has come");
        drop(sound);
        std::fs::remove_file(&file).unwrap();
        let strength = Fourier::new(WINDOW).spectrum(&heard[heard.len() - WINDOW..]);
        let top = (0..strength.len()).max_by(|a, b| strength[*a].total_cmp(&strength[*b])).unwrap();
        println!("{} samples, the strongest {} Hz with {}", heard.len(), top as f32 * RATE as f32 / WINDOW as f32, strength[top]);
        assert!((top as i32 - (1000 * WINDOW as i32 / RATE as i32)).abs() <= 1);
    }
}
