//! Threads for everything that takes time. What they find comes back to the window as an `Event`.
use crate::assets::PictureKey;
use crate::model::*;
use crate::panel::Press;
use crate::soloist::{Command, Heard, Playback};
use crate::web_api::ApiError;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, mpsc::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WAKE: u32 = WM_APP + 1; // says that there are events
pub const PLACE: u32 = WM_APP + 2; // the window has another size
pub const BEAT: u32 = WM_APP + 3; // the music sounds different now

type Reply<T> = Result<T, ApiError>;

pub enum Event {
    Picture(PictureKey, Option<Vec<u8>>), Sound(Heard), Files(HashMap<String, PathBuf>),
    /// The file with this number has come to its end, or could not be played.
    FileDone(usize, bool),
    Lyrics(String, Lyrics), Parts(String, Parts, bool), Heard(String), Themes, Update, Idle, Press(Press),
    Me(Reply<Card>), Covers(String, Vec<(String, String)>), Playlists(Reply<Vec<Card>>), Recent(Reply<(Vec<Track>, Vec<Card>)>), Shelves(Reply<Shelves>), Fresh(Reply<Vec<Card>>), /** the numbers of what was listened to here, for a span */ Counted(usize, crate::stats::Summary), /** what stands under the lyrics of a song */ Under(String, Vec<String>, Option<crate::under::Refusal>), Released(Reply<Vec<Card>>), /** the address it had here, and Spotify's */ ReleaseIs(String, Reply<Option<String>>), Mixes(Vec<Card>, u64), List(String, u32, Reply<List>), Artist(String, Reply<(Card, Vec<Card>)>), Found(Reply<Found>),
    Saved(String, Reply<(bool, Option<HashSet<String>>)>), Named(String, Reply<Track>), Devices(Reply<Vec<Device>>), SignedIn(Reply<bool>), Started(Reply<()>), Steered(Command, Reply<()>), There(Box<Playback>),
    /// Files were dropped into the window while this list was open; a picture was chosen for a cover.
    Taken(crate::own::Taken, Option<String>), Cover(String, Option<(String, Vec<u8>)>), // for which file; its address in the net, if it has one
    /// A folder was chosen for this field of the installation; it has ended.
    Picked(crate::model::Field, PathBuf), Installed(Result<(), String>),
    /// Whether something is in the user's library; it was put there or taken out; a playlist was made for these songs, or deleted.
    Kept(String, Reply<bool>), KeptNow(String, bool, Reply<()>), Made(Vec<String>, Reply<Card>), Dropped(String, Reply<()>),
    /// A list was changed on Spotify's side.
    Changed(String, Reply<()>, Change),
    /// What was done to the songs of a playlist here is done there too: its new snapshot.
    Edited(String, Reply<String>),
    /// The page of the user: what was played most in this span, and the artists that are followed.
    Tops(usize, Reply<Tops>), Followed(Reply<Vec<Card>>),
    /// What the server of the friends has answered, and what it was told.
    /// The picture of a song: of a file all of it, else the coarse one that somebody has heard already.
    Pictured(String, crate::model::Parts, Vec<u8>), Curve(String, Option<crate::model::Curve>),
    Looks(Vec<(String, Option<(String, String)>)>), Carried(std::collections::BTreeMap<PathBuf, bool>, Box<crate::carry::Carried>),
    RowTold(Option<crate::friends::Row>, bool),
    Friends(crate::friends::Ask, Option<crate::friends::Told>, Option<serde_json::Value>),
    /// What it tells by itself; nothing while it cannot be reached.
    Circle(Option<serde_json::Value>),
}

/// Sends events to the window from any thread.
#[derive(Clone)]
pub struct Post { events: Sender<Event>, window: isize }

impl Post {
    pub fn new(window: HWND) -> (Post, Receiver<Event>) { let (events, inbox) = channel(); (Post { events, window: window.0 as isize }, inbox) }
    pub fn send(&self, event: Event) {
        if self.events.send(event).is_ok() { unsafe { let _ = PostMessageW(Some(HWND(self.window as _)), WAKE, WPARAM(0), LPARAM(0)); } }
    }
}

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Line { jobs: VecDeque<Job>, closed: bool }

/// A few threads that take jobs from one line: the oldest first, or the newest first for what is only wanted while it is seen.
pub struct Pool { line: Arc<(Mutex<Line>, Condvar)>, newest_first: bool }

impl Pool {
    pub fn new(threads: usize, newest_first: bool) -> Pool {
        let line = Arc::new((Mutex::new(Line::default()), Condvar::new()));
        for _ in 0..threads {
            let line = line.clone();
            let _ = std::thread::Builder::new().stack_size(512 << 10).spawn(move || {
                unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                loop {
                    let mut now = line.1.wait_while(line.0.lock().unwrap(), |l| l.jobs.is_empty() && !l.closed).unwrap();
                    let Some(job) = now.jobs.pop_front() else { break };
                    drop(now);
                    job();
                }
            });
        }
        Pool { line, newest_first }
    }
    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        let mut line = self.line.0.lock().unwrap();
        if self.newest_first { line.jobs.push_front(Box::new(job)) } else { line.jobs.push_back(Box::new(job)) }
        self.line.1.notify_one();
    }
}
impl Drop for Pool { fn drop(&mut self) { self.line.0.lock().unwrap().closed = true; self.line.1.notify_all(); } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_seen_now_comes_first() {
        for (newest_first, wanted) in [(true, vec![0, 3, 2, 1]), (false, vec![0, 1, 2, 3])] {
            let pool = Pool::new(1, newest_first);
            let ((go, gate), (tell, done)) = (channel::<()>(), channel());
            let first = tell.clone();
            let (began, begin) = channel();
            pool.run(move || { began.send(()).unwrap(); gate.recv().unwrap(); first.send(0).unwrap(); });
            begin.recv().unwrap(); // the only thread is busy: the others wait in the line
            for n in 1..4 { let tell = tell.clone(); pool.run(move || tell.send(n).unwrap()); }
            go.send(()).unwrap();
            assert_eq!((0..4).map(|_| done.recv().unwrap()).collect::<Vec<_>>(), wanted);
        }
    }
}
