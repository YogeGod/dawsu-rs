//! Drum Kit requests. Only the editor thread may authorize publication or take ownership
//! of prepared samples. The worker keeps the claims until the editor acknowledges the edit.
use crate::{Application, drum_view::DrumView, pending::Pending};
use dawsu_audio::AudioClip;
use dawsu_hitsounding::drum_kit::{self, KitPlan};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, mpsc},
};

mod destination;
mod files;
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/drum_kits/tests/mod.rs"]
mod tests;

#[derive(Clone, Debug)]
pub struct KitEntry {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct KitPreview {
    pub name: String,
    pub rows: usize,
    pub samples: usize,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
}

type Clips = BTreeMap<String, Arc<AudioClip>>;

#[derive(PartialEq, Eq)]
struct Token {
    map: PathBuf,
    generation: u64,
    history: u64,
    drums: u64,
    pending: u64,
    silent: Option<crate::silent_rows::SavedSilentRows>,
    defaults: BTreeMap<String, String>,
    skin_only: bool,
}

struct Preview {
    shown: KitPreview,
    path: PathBuf,
    token: Token,
    source: String,
    plan: KitPlan,
    destination: destination::Stamp,
}

struct Prepared {
    plan: KitPlan,
    pending: Pending,
    clips: Clips,
    reused: BTreeMap<String, String>,
}

impl Prepared {
    fn new(plan: KitPlan, pending: Pending, clips: Clips) -> Self {
        // Hash on the staging worker. Reused files have no new pending claim to remember their bytes.
        let reused = plan.reuse.iter().map(|name| (name.clone(), dawsu_foundation::digest::sha256_hex(&plan.kit.audio[name]))).collect();
        Self { plan, pending, clips, reused }
    }
}

type Reply = mpsc::Sender<Result<(), String>>;
enum Event {
    Library(Vec<KitEntry>),
    Preview(Box<Preview>),
    Publish(Token, Reply),
    Apply(Token, Box<Prepared>, Reply),
    Finished(Result<String, String>),
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Preparing,
    Cancelled,
    Finishing,
}

#[derive(Default)]
pub(crate) struct Jobs {
    library: Vec<KitEntry>,
    preview: Option<Box<Preview>>,
    result: Option<Result<String, String>>,
    rx: Option<mpsc::Receiver<Event>>,
    writing: bool,
    phase: Phase,
}

impl Jobs {
    pub(crate) fn active(&self) -> bool {
        self.rx.is_some()
    }
    pub(crate) fn writing(&self) -> bool {
        self.active() && self.writing
    }

    pub(crate) fn finishing(&self) -> bool {
        self.writing() && self.phase != Phase::Preparing
    }

    fn start(&mut self, writing: bool, work: impl FnOnce(&mpsc::Sender<Event>) -> Result<Event, String> + Send + 'static) -> Result<(), String> {
        if self.active() {
            return Err("Wait for the current Drum Kit job.".into());
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("drum-kit".into())
            .spawn(move || {
                let done = work(&tx).unwrap_or_else(|e| Event::Finished(Err(e)));
                let _ = tx.send(done);
            })
            .map_err(|e| e.to_string())?;
        self.rx = Some(rx);
        self.writing = writing;
        self.phase = Phase::Preparing;
        self.preview = None;
        self.result = None;
        Ok(())
    }
}

fn authorize(tx: &mpsc::Sender<Event>, event: impl FnOnce(Reply) -> Event) -> Result<(), String> {
    let (reply, rx) = mpsc::channel();
    tx.send(event(reply)).map_err(|_| "Drum Kit cancelled.")?;
    rx.recv().map_err(|_| "Drum Kit cancelled.")?
}

const STALE: &str = "The difficulty, sounds or Drum Kit changed. Open the kit again.";

impl Application {
    fn kit_token(&self, drums: &DrumView) -> Result<Token, String> {
        if self.is_busy() || self.jobs.sweep.is_some() || self.save_review_pending() || self.has_disk_write_in_flight() {
            return Err("Wait for the current map job to finish.".into());
        }
        if self.default_hitsound_mode() {
            return Err("Turn off Default Hitsounding before using a Drum Kit.".into());
        }
        if self.is_drum_vst_loading() || self.drum_vst().is_some_and(|v| v.is_enabled()) {
            return Err("Render the instrument to samples and turn off Drum VST3 before using a Drum Kit.".into());
        }
        let doc = self.document().ok_or("Open a difficulty first.")?;
        if doc.composer.history.is_transaction_open() {
            return Err("Finish the current edit before using a Drum Kit.".into());
        }
        let mut defaults = BTreeMap::new();
        if let Some(kit) = drums.kit_for(doc) {
            let table = self.drum_sound_table();
            for row in &kit.preset.rows {
                if let Some(id) = table.row_choice(&kit.preset, row) {
                    defaults.insert(row.id.clone(), crate::lane_name(&id));
                }
            }
        }
        Ok(Token {
            map: doc.path.clone(),
            generation: self.doc_session.document_generation,
            history: doc.composer.history.version(),
            drums: drums.revision(),
            pending: doc.pending.revision(),
            silent: doc.silent_rows.to_save(),
            defaults,
            skin_only: self.skin_sounds_only(),
        })
    }

    fn check_kit(&self, drums: &DrumView, token: &Token) -> Result<(), String> {
        if &self.kit_token(drums)? != token {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub fn drum_kits(&self) -> &[KitEntry] {
        &self.jobs.async_jobs.drum_kits.library
    }
    pub fn drum_kit_busy(&self) -> bool {
        self.jobs.async_jobs.drum_kits.active()
    }
    pub fn drum_kit_preview(&self) -> Option<&KitPreview> {
        self.jobs.async_jobs.drum_kits.preview.as_ref().map(|p| &p.shown)
    }
    pub fn take_drum_kit_result(&mut self) -> Option<Result<String, String>> {
        self.jobs.async_jobs.drum_kits.result.take()
    }

    pub fn refresh_drum_kits(&mut self) {
        if self.drum_kit_busy() || self.drum_kit_preview().is_some() {
            return;
        }
        let folder = self.data_root().join("drum-kits");
        let jobs = &mut self.jobs.async_jobs.drum_kits;
        if let Err(e) = jobs.start(false, move |_| files::list(&folder).map(Event::Library)) {
            jobs.result = Some(Err(e))
        }
        self.bump_view_revision();
    }

    pub fn save_drum_kit(&mut self, drums: &DrumView, name: String, portable: Option<PathBuf>) -> Result<(), String> {
        let token = self.kit_token(drums)?;
        let kit = files::capture(self, drums, name.trim().to_owned(), &token)?;
        let destination = destination::Destination::new(self)?;
        let folder = self.data_root().join("drum-kits");
        self.jobs.async_jobs.drum_kits.start(true, move |tx| {
            let (name, bytes) = files::encode(kit, &destination)?;
            let (message, entries) = files::save(&folder, portable, &name, &bytes, || authorize(tx, |reply| Event::Publish(token, reply)))?;
            if let Some(entries) = entries {
                let _ = tx.send(Event::Library(entries));
            }
            Ok(Event::Finished(Ok(message)))
        })?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn open_drum_kit(&mut self, drums: &DrumView, path: PathBuf) -> Result<(), String> {
        let token = self.kit_token(drums)?;
        let destination = destination::Destination::new(self)?;
        self.jobs.async_jobs.drum_kits.start(false, move |_| {
            let preview = destination.preview(path, token)?;
            Ok(Event::Preview(Box::new(preview)))
        })?;
        self.bump_view_revision();
        Ok(())
    }

    pub fn confirm_drum_kit(&mut self, drums: &DrumView) -> Result<(), String> {
        let preview = self.jobs.async_jobs.drum_kits.preview.take().ok_or("Preview the Drum Kit first.")?;
        self.bump_view_revision();
        self.check_kit(drums, &preview.token)?;
        let destination = destination::Destination::new(self)?;
        self.jobs.async_jobs.drum_kits.start(true, move |tx| destination.stage(*preview, tx))
    }

    pub fn cancel_drum_kit(&mut self) {
        let jobs = &mut self.jobs.async_jobs.drum_kits;
        jobs.preview = None;
        if jobs.active() && jobs.phase == Phase::Preparing {
            jobs.phase = Phase::Cancelled;
        }
        self.bump_view_revision();
    }

    pub fn poll_drum_kit(&mut self, drums: &mut DrumView) {
        let jobs = &mut self.jobs.async_jobs.drum_kits;
        if jobs.preview.as_ref().is_some_and(|p| p.token.generation != self.doc_session.document_generation) {
            jobs.preview = None;
            jobs.result = Some(Err(STALE.into()));
            self.bump_view_revision();
            return;
        }
        let Some(rx) = jobs.rx.as_ref() else { return };
        let event = match rx.try_recv() {
            Ok(event) => event,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Event::Finished(Err("Drum Kit worker stopped.".into())),
        };
        // Temporarily detach our own job so the normal edit guards still reject other jobs.
        let rx = jobs.rx.take();
        let cancelled = jobs.phase == Phase::Cancelled;
        // Once the editor answers, the worker can publish or release its claims without another poll.
        if matches!(&event, Event::Publish(..) | Event::Apply(..)) {
            jobs.phase = Phase::Finishing;
        }
        let mut terminal = true;
        match event {
            Event::Library(entries) => {
                jobs.library = entries;
                terminal = !jobs.writing;
            }
            Event::Finished(result) => jobs.result = Some(result),
            Event::Preview(preview) => {
                if !cancelled {
                    match self.check_kit(drums, &preview.token) {
                        Ok(()) => self.jobs.async_jobs.drum_kits.preview = Some(preview),
                        Err(e) => self.jobs.async_jobs.drum_kits.result = Some(Err(e)),
                    }
                }
            }
            Event::Publish(token, reply) => {
                terminal = false;
                if !cancelled {
                    let _ = reply.send(self.check_kit(drums, &token));
                }
            }
            Event::Apply(token, prepared, reply) => {
                terminal = false;
                if !cancelled {
                    let result = self
                        .check_kit(drums, &token)
                        .and_then(|()| drums.apply_full_kit(self, prepared.plan, prepared.pending, prepared.clips, prepared.reused));
                    let _ = reply.send(result);
                }
            }
        }
        if !terminal {
            self.jobs.async_jobs.drum_kits.rx = rx;
        }
        self.bump_view_revision();
    }
}
