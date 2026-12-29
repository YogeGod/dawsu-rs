use dawsu_timing_session::Session;
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub fn open(profile: &Path, path: &Path) -> Result<Session, String> {
    let mut session = Session::silent(profile.to_owned());
    session.open(path.to_owned());
    let start = Instant::now();
    loop {
        session.poll();
        if let Some(reason) = session.error.take() {
            return Err(reason);
        }
        if session.song.is_some() {
            session.cancel();
            return Ok(session);
        }
        if start.elapsed() > Duration::from_secs(120) {
            return Err(format!("Open timed out. {}", session.message));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn save(session: &mut Session, path: &Path) -> Result<(), String> {
    session.save_as_osu(path.to_owned(), "作者".into(), "星".into());
    session.flush()?;
    session.error.take().map_or(Ok(()), Err)
}
