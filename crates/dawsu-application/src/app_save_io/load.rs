use super::{export_lanes, follow::follow};
use crate::export::transaction::settle;
use crate::{
    Document, Loaded, OutputProblem, lane_name, mixes, pending, project, recovery, roll_back, safe_child, sample_checks, sample_path, sound_sets, sweep,
    unwritten,
};
use dawsu_audio::AudioClip;
use dawsu_editor::transport::BookmarkList;
use dawsu_editor_composer::Composer;
use dawsu_foundation::{SampleIdentity, SongTime, digest::sha256_hex};
use dawsu_hitsounding::Placement;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Shows each sample that took the place of another in the lane of that one, as last saved.
fn bind_lane_slots(composer: &mut Composer, project: Option<&project::Project>, assigned: &BTreeSet<SampleIdentity>) {
    let Some(settings) = project.map(|p| &p.settings) else { return };
    if assigned.is_empty() && settings.lane_slots.is_none() {
        return;
    }
    composer.history.update_external(|hits| {
        for lane in assigned {
            if let SampleIdentity::File(name) = lane
                && let Some(alias) = dawsu_hitsounding::rules::read_sample_file_name(name)
                && !settings.lane_slots.as_ref().is_some_and(|slots| slots.contains_key(&project::lane_key(lane)))
                && !settings.hidden_lanes.as_ref().is_some_and(|hidden| hidden.contains(&project::lane_key(&alias)))
            {
                continue;
            }
            hits.ensure_virtual_lane(lane);
        }
        for (source, slot) in settings.lane_slots.iter().flatten() {
            if let (Some(source), Some(slot)) = (project::lane_identity(source), project::lane_identity(slot)) {
                hits.bind_lane_slot(source, slot);
            }
        }
    });
    composer.lanes = composer.hitsounds().lanes().iter().map(|lane| lane.identity.clone()).collect();
}

pub(crate) fn load(
    path: &Path,
    defaults: &Path,
    data_root: &Path,
    cancel: &AtomicBool,
    project_root: Option<&Path>,
    legacy_root: Option<&Path>,
    mut recovery: Option<recovery::RecoveryCopy>,
) -> Result<Loaded, String> {
    let mut document = Document::read_matching(path, recovery.as_ref())?;
    // Unsaved keysounds alone wait until the difficulty is open, which then opens as usual.
    let only_keysounds = recovery.take_if(|copy| copy.only_keysounds());
    if let Some(copy) = &only_keysounds {
        copy.check_name(data_root, &document)?;
    }
    let mapset = document.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
    document.pending = pending::Pending::for_mapset(data_root, &mapset);
    document.presence = Some(
        pending::Presence::enter(data_root, &mapset)
            .map(Arc::new)
            .map_err(|error| format!("Could not record this editing session for the mapset, so nothing was opened: {error}"))?,
    );
    // With no other session on the mapset, claims no record keeps were left by a session that
    // closed without Save or crashed: their numbers are free again.
    if document.presence.as_ref().is_some_and(|presence| !presence.others_live()) {
        // A recovery copy that can't be read may need any claim: none is released.
        if let Some(keep) = recorded_pending(project_root, data_root, &mapset) {
            document.pending.release_stale(&keep);
        }
        // No cleanup is running: a file one left moving aside goes back under its name, and its
        // lane plays it again.
        let back = sweep::put_back_stopped_moves(&mapset);
        if !back.is_empty() {
            if recovery.is_none() {
                document.files = pending::listing(&mapset, &document.pending)?;
            }
            document.composer.history.update_external(|hits| hits.add_folder_samples(&back));
        }
    }
    // After a stopped cleanup is back under its names, so that no sound counts as gone.
    let cut_off = settle::look(data_root, &mapset, if recovery.is_some() { settle::Clear::Restoring } else { settle::Clear::OnOpen });
    let mut warnings = dawsu_hitsounding::rules::compatibility_warnings(&document.file);
    // A recovery copy's pending files come back first, so every hit it restores finds its sound.
    if let Some(copy) = &recovery {
        let overwrites = copy.verified_overwrites(&mapset)?;
        let names = restore_pending(&mut document, copy.pending(), &overwrites, &BTreeSet::new(), &mut warnings);
        if overwrites.iter().any(|name| !document.pending.get(name).is_some_and(|f| f.overwrite)) {
            return Err("A replacement sample could not be recovered. Check its kept copy and other open sessions.".into());
        }
        for name in overwrites {
            let mut file = document.pending.get(&name).unwrap().clone();
            file.recovered_before = copy.replacement_guard(&file.name);
            document.pending.adopt(file);
        }
        document.composer.history.update_external(|hits| hits.add_folder_samples(&names));
    }
    let mut project = project_root.and_then(|root| match project::Project::load(root, legacy_root, &document.path) {
        Ok(project) => Some(project),
        Err(error) => {
            document.project_save_block =
                Some(format!("Save paused because the editor project could not be read. {error}. Restore the project and reopen this difficulty."));
            warnings.push(format!("Session settings unavailable: {error}. The existing project file was kept."));
            None
        }
    });
    // The pending files the last Save left out come back before any hit that plays them.
    let assigned = project.as_ref().map(|p| p.settings.saved_kit_lanes()).unwrap_or_default();
    if let Some(settings) = project.as_ref().map(|p| &p.settings)
        && let Some(kept) = &settings.pending_samples
    {
        let names = restore_pending(&mut document, kept, &settings.pending_overwrites, &assigned, &mut warnings);
        let composer = &mut document.composer;
        composer.history.update_external(|hits| hits.add_folder_samples(&names));
        for lane in composer.history.document().lanes() {
            if !composer.lanes.contains(&lane.identity) {
                composer.lanes.push(lane.identity.clone());
            }
        }
    }
    // The state of the last Save, which Undo goes back to. A copy made after a Save in its own
    // session brings that state along.
    let opens_last_save = recovery.as_ref().is_none_or(|copy| !copy.has_last_save());
    // The records of the last Save go onto a map that osu! saved since while its hits are as read.
    document.saved_circles = project.as_ref().and_then(|project| project.settings.hs_circle_ownership.clone());
    let followed = follow(&mut document, project.as_mut(), opens_last_save);
    if let Some(project) = &project
        && !project.settings.choke_rules.is_empty()
    {
        document.composer.history.update_external(|hits| hits.set_choke_rules(project.settings.choke_rules.clone()));
    }
    let decoded = recovery.is_some().then(|| document.composer.hitsounds().clone());
    if opens_last_save {
        followed.restore_layers(&mut document, project.as_ref(), defaults, recovery.is_some(), &mut warnings);
    }
    let said = warnings.len();
    // What was last written: what the opened file holds, with its restored gains. Loose hits and
    // left-out moments only live in the project.
    if opens_last_save {
        document.written = document.composer.hitsounds().clone();
    }
    if opens_last_save
        && let Some(saved) = project.as_ref().and_then(|p| {
            p.settings
                .gain_recovery
                .as_ref()
                .filter(|record| record.has_collisions())
                .and_then(|record| record.split_loose(document.file.original_bytes()))
                .or(p.settings.unanchored.as_deref())
        })
    {
        let restored = restore_project_hits(&mut document.composer, saved);
        // A recovery copy has these hits itself, so it opens without them, too.
        if recovery.is_none() {
            restored?;
        }
    }
    bind_lane_slots(&mut document.composer, project.as_ref(), &assigned);
    let mut restored_left_out = false;
    if opens_last_save && let Some(record) = project.as_ref().and_then(|p| p.settings.unwritten.as_ref()) {
        match unwritten::restore(&mut document, record) {
            Ok(restored) => {
                restored_left_out = restored;
                warnings.extend(followed.left_out.clone().filter(|_| recovery.is_none()));
            }
            Err(warning) if recovery.is_none() => warnings.push(warning),
            Err(_) => {}
        }
    }
    // Sound set links come back once every hit they name is in place. When the record is of an
    // earlier version of the file, a recovery copy has them already: taken from both, a link
    // would count twice.
    if opens_last_save
        && let Some(project) = project.as_mut()
        && let Some(links) = project.settings.sound_sets.as_mut()
        && (recovery.is_none() || links.for_digest(&sha256_hex(document.file.original_bytes())).is_some())
    {
        let (kept, warning) = sound_sets::restore_links(&mut document, links, followed.step);
        project.kept_links = kept;
        warnings.extend(warning.filter(|_| recovery.is_none()));
    }
    let note = followed.note(&document, project.as_ref(), warnings.len() == said).filter(|_| recovery.is_none());
    warnings.extend(
        note.as_ref().map(|note| if note.title.ends_with('!') { format!("{} {}", note.title, note.body) } else { format!("{}. {}", note.title, note.body) }),
    );
    // A recovery copy is matched against the decoded difficulty. It already holds the
    // loose hits from the project, and its row order and HS mode win over the project's.
    let recovered_view = match (&mut recovery, decoded) {
        (Some(copy), Some(decoded)) => {
            copy.apply(&mut document, &decoded, project.is_some(), cancel)?;
            Some((document.composer.lanes.clone(), document.hs_mode))
        }
        _ => None,
    };
    if let Some(saved) = project.as_ref().and_then(|p| p.settings.bookmarks.as_deref()) {
        document.bookmarks = BookmarkList::default();
        for mark in saved {
            if mark.time.is_finite() && mark.time >= 0.0 {
                document.bookmarks.add(SongTime::from_ms(mark.time), mark.label.clone());
            }
        }
        document.bookmark_override = true;
    }
    document.lane_layout = project.as_ref().and_then(|p| p.settings.lane_layout.clone());
    let hidden = project.as_ref().and_then(|p| p.settings.hidden_lanes.as_ref());
    // What Export wrote for the other difficulties, checked here on the open worker.
    document.export_outputs = export_lanes::verified(data_root, &mapset, &document.files, &document.pending, document.composer.hitsounds().lanes(), &|| {
        cancel.load(Ordering::Relaxed)
    });
    if hidden.is_some() || !document.recovered_outputs.is_empty() || !document.export_outputs.is_empty() {
        // Keep verified output-only files in Add Lane. Preserve explicit layout
        // choices and bindings. restore_hidden_lanes also protects every occupied slot.
        let mut hide: Vec<_> = hidden.into_iter().flatten().filter_map(|key| project::lane_identity(key)).collect();
        let saved: BTreeSet<_> = hide.iter().map(|lane| project::lane_key(lane).to_ascii_lowercase()).collect();
        let hits = document.composer.hitsounds();
        let bound = export_lanes::bound(hits);
        let by_layout = export_lanes::Kept::by_layout(document.lane_layout.as_ref());
        for lane in &document.recovered_outputs {
            if !bound.contains(lane) && !project::lane_key(lane).starts_with("Skin|") && !by_layout.has(lane) {
                hide.push(lane.clone());
            }
        }
        // Without its project nothing tells which rows this difficulty keeps.
        if let Some(project) = &project {
            let kept = export_lanes::Kept::by(&project.settings, hits.lanes());
            hide.extend(document.export_outputs.iter().filter(|lane| !bound.contains(lane) && !kept.has(lane)).cloned());
        }
        document.composer.history.update_external(|hits| {
            hits.restore_hidden_lanes(hide.iter().cloned());
            // Undo of Show must still know the original choice after a session write omits it.
            // Leave occupied and remapped slots under restore_hidden_lanes' protection.
            for lane in &document.export_outputs {
                if hits.lane_slot(lane).is_none() && hits.is_lane_hidden(lane) && saved.contains(&project::lane_key(lane).to_ascii_lowercase()) {
                    hits.hide_lane_by_hand(lane);
                }
            }
        });
    }
    crate::colors::restore_colors_on_open(&mut document, project.as_ref().map(|p| &p.settings));
    // With no saved choice, a diff named as Generate names it ("Hitsounds", "Hitsounds 2") is a
    // Hitsounds diff, so a fresh install opens it as one.
    if project.as_ref().and_then(|p| p.settings.gain_recovery.as_ref()).is_some_and(|r| r.has_collisions()) {
        warnings.push(crate::gain_recovery::DOWNGRADE_WARNING.to_owned());
    }
    let saved_hs = project.as_ref().and_then(|p| {
        if p.settings.gain_recovery.as_ref().is_some_and(|r| r.split_for(document.file.original_bytes())) { Some(true) } else { p.settings.hs_mode }
    });
    document.hs_mode = saved_hs.unwrap_or_else(|| {
        let version = document.version();
        let name = dawsu_hitsounding::generate::HITSOUNDS_VERSION;
        let rest = version.get(..name.len()).filter(|start| start.eq_ignore_ascii_case(name)).map(|_| &version[name.len()..]);
        rest.is_some_and(|rest| rest.is_empty() || rest.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
    });
    document.starter_mode = project.as_ref().and_then(|p| p.settings.starter_mode);
    document.drum_map_json = project.as_ref().and_then(|p| p.settings.drum_map_json.clone());
    document.drum_view_enabled = project.as_ref().and_then(|p| p.settings.drum_view_enabled);
    if let Some(copy) = &recovery {
        crate::drum_view::UnsavedLanes::restore(&mut document, copy.lane_moves());
    }
    let silent_rows = project.as_ref().and_then(|p| p.settings.silent_rows.clone());
    document.silent_rows = crate::silent_rows::SilentRows::opened(silent_rows, document.drum_map_json.as_deref());
    if let Some(mode) = project.as_ref().and_then(|p| p.settings.snap_mode) {
        document.composer.snap_mode = mode.into();
    }
    let has_saved_file = project.as_ref().is_some_and(|p| p.has_saved_file);
    if recovery.is_none() && !has_saved_file && (saved_hs.is_none() || !document.hs_mode) && !document.composer.hitsounds().moments().is_empty() {
        // First open of an existing gameplay difficulty: show only lanes that have hits, or
        // normal-hitnormal index 0 when none has. Snap stays Grid, the default.
        let used: std::collections::BTreeSet<SampleIdentity> =
            document.composer.hitsounds().moments().iter().flat_map(|moment| moment.hits()).cloned().collect();
        let fallback_lane = SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Normal,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        let to_hide: Vec<SampleIdentity> = document
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .map(|lane| lane.identity.clone())
            .filter(|id| if used.is_empty() { id != &fallback_lane } else { !used.contains(id) })
            .collect();
        if !to_hide.is_empty() {
            document.composer.history.update_external(|hits| {
                hits.restore_hidden_lanes(to_hide.iter().cloned());
            });
        }
    }
    if let Some(signatures) = project.as_ref().and_then(|p| p.settings.time_signatures.clone()) {
        document.update_time_signatures(signatures);
    }
    document.export_settings = project.as_ref().and_then(|p| p.settings.export_settings.clone());
    document.export_choices = project.as_ref().and_then(|p| p.settings.export_choices.clone());
    document.export_index_schema = project.as_ref().map(|p| p.settings.export_index_schema.clone()).unwrap_or_default();
    if let Some(layout) = &mut document.lane_layout {
        layout.normalise();
    }
    if let Some((lanes, hs_mode)) = recovered_view {
        document.composer.lanes = lanes;
        document.hs_mode = hs_mode;
    }
    // The moments the last Save left out are listed again before any Save: those put back from
    // the project or a recovery copy, and in HS mode loose hits kept in the project because they
    // never became a circle.
    let loose = || document.composer.hitsounds().moments().iter().any(|m| m.place() == dawsu_hitsounding::Place::NoObject && m.hits().next().is_some());
    if project.is_some() && (restored_left_out || recovery.is_some() || document.hs_mode && loose()) {
        match left_out_on_open(&document, &|| cancel.load(Ordering::Relaxed)) {
            Ok(left_out) => document.left_out = left_out,
            Err(error) => warnings.push(format!("The moments the last Save left out could not be listed: {error}")),
        }
    }
    let folder = document.path.parent().ok_or("Missing folder")?;
    let defaults_list = if defaults.is_dir() { crate::pending::sample_folder(defaults) } else { Vec::new() };
    let mut unique_sources: Vec<(SampleIdentity, Result<PathBuf, String>)> = Vec::new();
    let mut seen_sources = std::collections::HashSet::new();
    for lane in document.composer.hitsounds().lanes() {
        let source = lane.plays_as();
        if seen_sources.insert(source.clone()) {
            let resolved = sample_path(lane, folder, &document.pending, defaults, &defaults_list);
            unique_sources.push((source, resolved));
        }
    }
    let song_path = match document.file.general("AudioFilename") {
        Some(name) => match safe_child(folder, &name) {
            Ok(path) => Some(path),
            Err(e) => {
                warnings.push(format!("Song audio unavailable: {e}"));
                None
            }
        },
        None => None,
    };
    // Check paths and hash audio on the open worker. A saved empty choice can mean Clear.
    let stem_path = project.as_ref().and_then(|p| p.settings.drum_stem_path.as_deref()).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file());
    #[cfg(feature = "stem-separation")]
    let stem_path = stem_path.or_else(|| {
        if project.as_ref().is_some_and(|p| p.has_saved_file) || !dawsu_stems::stems_dir(data_root).is_dir() {
            return None;
        }
        let hash = dawsu_stems::file_sha256_hex(song_path.as_deref()?).ok()?;
        let cached = dawsu_stems::stem_cache_path(data_root, &hash);
        cached.is_file().then_some(cached)
    });
    // For Drums view, which asks before it writes over a sound: read here, not at each edit.
    let others = document.pending.others().clone();
    others.place(data_root, project_root, &document.path);
    let look = std::thread::spawn(move || others.look());
    // Read-only osu! Ranking Criteria checks on the mapset's hitsound files; MP3 and over-48 kHz
    // files are named in the open warnings. Every difficulty's song audio is skipped.
    let (root, files, song) = (folder.to_path_buf(), document.files.clone(), document.file.value("General", "AudioFilename"));
    let audit = std::thread::spawn(move || sample_checks::audit_folder(&root, &files, song.as_deref()));
    type DecodedSamplesMap = (HashMap<SampleIdentity, Arc<AudioClip>>, Vec<(SampleIdentity, String)>, crate::drum_classify::PreparedSounds);
    let samples_mutex: Mutex<DecodedSamplesMap> = Mutex::new((HashMap::with_capacity(unique_sources.len()), Vec::new(), HashMap::new()));

    if !unique_sources.is_empty() {
        let worker_count = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6);
        let next_idx = std::sync::atomic::AtomicUsize::new(0);

        std::thread::scope(|scope| {
            // Decode unique hitsound samples in parallel across worker threads; the song audio
            // and its FFT waveform decode asynchronously after the document opens.
            let sample_workers = worker_count.min(unique_sources.len());
            for _ in 0..sample_workers {
                let sources_ref = &unique_sources;
                let idx_ref = &next_idx;
                let out_ref = &samples_mutex;
                let cancel_ref = &cancel;
                scope.spawn(move || {
                    let mut local_clips = Vec::new();
                    let mut drum_sounds = Vec::new();
                    let mut local_warnings = Vec::new();
                    loop {
                        if cancel_ref.load(Ordering::Relaxed) {
                            break;
                        }
                        let i = idx_ref.fetch_add(1, Ordering::Relaxed);
                        let Some((source, resolved)) = sources_ref.get(i) else {
                            break;
                        };
                        match resolved
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|path| dawsu_audio::decode_with_cancel(path, &|| cancel_ref.load(Ordering::Relaxed)))
                        {
                            Ok(clip) => {
                                if let Ok(path) = resolved {
                                    drum_sounds.push((source.clone(), crate::drum_classify::PreparedSound::new(&clip, path)));
                                }
                                local_clips.push((source.clone(), clip));
                            }
                            // A blank file is meant to be silent.
                            Err(_) if resolved.as_ref().is_ok_and(|path| std::fs::read(path).is_ok_and(|bytes| sample_checks::is_blank_wav(&bytes))) => {}
                            Err(error) => local_warnings.push((source.clone(), error)),
                        }
                    }
                    if let Ok(mut guard) = out_ref.lock() {
                        guard.0.extend(local_clips);
                        guard.1.extend(local_warnings);
                        guard.2.extend(drum_sounds);
                    }
                });
            }
        });
    }

    if cancel.load(Ordering::Relaxed) {
        return Err("Open cancelled".into());
    }
    let (samples, sample_warnings, drum_sounds) = samples_mutex.into_inner().unwrap_or_default();
    for (source, error) in sample_warnings {
        if let SampleIdentity::File(name) = source {
            document.unreadable_samples.insert(name);
        }
        warnings.push(error);
    }
    use sample_checks::SampleHealthIssue::{Mp3ActiveHitsound, SampleRateTooHigh};
    warnings.extend(audit.join().unwrap_or_default().iter().flat_map(|report| {
        report.issues.iter().filter(|issue| matches!(issue, Mp3ActiveHitsound | SampleRateTooHigh { .. })).map(|issue| issue.plain_english(&report.name))
    }));
    // Finish capture on the open worker before the editor can accept an external
    // update. A writer will retry or refuse if the backup could not be made.
    let snapshot_ready = !crate::practice::is_practice_mapset_path(&mapset)
        && match crate::original_snapshot::capture_once(data_root, &mapset) {
            Ok(_) => true,
            Err(error) => {
                warnings.push(format!("Could not back up the original mapset: {error}"));
                false
            }
        };
    let undo_legacy = crate::original_snapshot::undo_legacy(data_root, &mapset);
    let _ = look.join();
    Ok(Loaded {
        checked_save: None,
        snapshot_ready,
        undo_legacy,
        document,
        project,
        song_path,
        stem_path,
        samples,
        drum_sounds,
        warnings,
        note,
        recovery: recovery.or(only_keysounds),
        outgoing_keep: None,
        extra_imported: Vec::new(),
        belongs: crate::open_project::Belongs::Map,
        cut_off,
        moved: Default::default(),
    })
}

/// The pending files a record still lists for this mapset: the project of any of its
/// difficulties, or a recovery copy not yet restored. Lowercased names. `None` when a recovery
/// copy can't be read: it could list any name. A difficulty that osu! renamed counts under its old name.
pub(crate) fn recorded_pending(project_root: Option<&Path>, data_root: &Path, mapset: &Path) -> Option<BTreeSet<String>> {
    let gone = project_root.map(|root| crate::project_file::moved::gone_difficulties(root, data_root, mapset));
    pending_in(project_root, data_root, mapset, gone.unwrap_or_default())
}

/// [`recorded_pending`] with only these of the difficulties that are gone.
pub(super) fn pending_in(project_root: Option<&Path>, data_root: &Path, mapset: &Path, gone: Vec<PathBuf>) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let entries = std::fs::read_dir(mapset).map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    if let Some(root) = project_root {
        for map in entries.iter().chain(&gone).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))) {
            if let Ok(project) = project::Project::load(root, None, map) {
                names.extend(project.settings.pending_samples.iter().flatten().map(|file| file.name.to_ascii_lowercase()));
            }
        }
    }
    for copy in recovery::mapset_copies(data_root, mapset).ok()? {
        names.extend(copy.pending().iter().map(|file| file.name.to_ascii_lowercase()));
    }
    Some(names)
}

/// Takes back listed pending files whose kept copies still match; names each one that can't be.
fn restore_pending(
    document: &mut Document,
    list: &[pending::PendingSample],
    overwrites: &std::collections::BTreeSet<String>,
    assigned: &BTreeSet<SampleIdentity>,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let mut names = Vec::new();
    for file in list {
        if document.pending.get(&file.name).is_some() {
            continue;
        }
        let overwrite = overwrites.contains(&file.name.to_ascii_lowercase());
        match document.pending.restore_with_overwrite(&file.name, &file.sha256, overwrite) {
            Ok(_) => names.push(file.name.clone()),
            // An unused row has no hit to make Save notice the lost sample. Rebuilding
            // the pending list without it would discard the only reference to its digest.
            Err(error) if super::kit_samples::assigned_file(assigned, &file.name) => {
                let message = format!("Save paused to protect the Drum Kit. {error} Restore the original sample and reopen this difficulty.");
                document.project_save_block.get_or_insert_with(|| message.clone());
                warnings.push(message);
            }
            Err(error) => warnings.push(format!("{error} Its lane plays the skin's sound.")),
        }
    }
    names
}

pub(crate) fn project_hits(document: &Document) -> Vec<project::ProjectHit> {
    let mut saved = Vec::new();
    for (group, moment) in document.composer.hitsounds().moments().iter().filter(|m| m.place() == dawsu_hitsounding::Place::NoObject).enumerate() {
        for lane in moment.hits() {
            let key = project::lane_key(lane);
            saved.push(project::ProjectHit {
                group: Some(group),
                default_volume: moment.has_hit_volume_overrides().then(|| moment.volume()),
                lane: key,
                time: moment.time().ms(),
                volume: Some(moment.hit_volume(lane)),
            });
        }
    }
    saved
}

/// What Save would leave out of the opened difficulty, without rendering any sample mix.
fn left_out_on_open(document: &Document, cancel: &dyn Fn() -> bool) -> Result<Vec<roll_back::LeftOut>, String> {
    let hits = document.composer.hitsounds();
    // Save adds green lines in HS mode too, so this lists what that Save would leave out.
    let placement = Placement::GreenLines;
    let inputs = roll_back::Inputs {
        base: &document.compile_base,
        drawn: hits,
        written: &document.written,
        hs: document.hs_mode,
        owned: &document.owned_hs_circles,
        loose_in_project: true,
        roll_back: true,
    };
    let root = document.path.parent().ok_or("Missing mapset folder")?;
    roll_back::compile_with_roll_back(
        &inputs,
        &|problem| mixes::can_render(problem, placement),
        &mut |pass, effective, mixable| mix_stand_in(pass, effective, &mixable, root, &document.pending, cancel),
        cancel,
        &mut |_, _| {},
    )
    .map(|rolled| rolled.left_out)
}

/// Save's mix compile without rendering: each moment Save would mix gets one sample at a custom
/// index no timing line holds, as a mix file has an index of its own. Compile then refuses what
/// Save's mix compile would refuse, such as a slider node whose green line another lookup reads.
fn mix_stand_in(
    pass: &crate::Pass,
    effective: &dawsu_hitsounding::Hitsounds,
    mixable: &[dawsu_hitsounding::SaveProblem],
    root: &Path,
    pending: &pending::Pending,
    cancel: &dyn Fn() -> bool,
) -> Result<Result<dawsu_osu_format::OsuFile, Vec<dawsu_hitsounding::SaveProblem>>, String> {
    if mixable.is_empty() {
        return Ok(Ok(pass.out.clone()));
    }
    let files = pending::listing(root, pending)?;
    let mut target = match dawsu_hitsounding::decompile(&pass.out, &files, cancel, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(target) => target,
        dawsu_hitsounding::Decompiled::Cancelled => return Err("Save check cancelled".into()),
        dawsu_hitsounding::Decompiled::UnsupportedMode { .. } => return Ok(Ok(pass.out.clone())),
    };
    target.set_body_volumes_beside_mixes(effective, mixable);
    let unused = pass.out.timing_points().iter().map(|point| point.sample_index().unwrap_or(0).max(0) as u32).max().unwrap_or(0) + 1;
    let lane = SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(unused),
    };
    for problem in mixable {
        if let Some(id) = target.moments().iter().position(|moment| moment.place() == problem.place) {
            // The mix plays at the volume of its loudest sound.
            let dawsu_hitsounding::ProblemKind::NeedsSampleMix(layers) = &problem.kind else { continue };
            let volume = layers.iter().map(|(_, volume)| *volume).max().unwrap_or(100);
            target.set_moment_state(dawsu_hitsounding::MomentId(id), volume, [(lane.clone(), volume)]);
        }
    }
    match crate::tick_sounds::compile_mix(&pass.out, &target, Placement::GreenLines, cancel) {
        dawsu_hitsounding::Compiled::Done { file, problems } if problems.is_empty() => Ok(Ok(file)),
        dawsu_hitsounding::Compiled::Done { problems, .. } => Ok(Err(problems)),
        dawsu_hitsounding::Compiled::Cancelled => Err("Save check cancelled".into()),
    }
}

pub(crate) fn restore_project_hits(composer: &mut Composer, saved: &[project::ProjectHit]) -> Result<(), String> {
    if saved.is_empty() {
        return Ok(());
    }
    let mut hits = composer.hitsounds().clone();
    let mut anchored = HashMap::new();
    for m in hits.moments() {
        for lane in m.hits() {
            anchored.entry((m.time().ms().to_bits(), lane.clone(), m.hit_volume(lane))).and_modify(|count| *count += 1).or_insert(1usize);
        }
    }
    let mut groups = HashMap::new();
    let mut voices = HashMap::new();
    for hit in saved {
        let lane = project::lane_identity(&hit.lane).ok_or_else(|| format!("Cannot restore project hit on lane {}", hit.lane))?;
        let volume = hit.volume.unwrap_or(100).clamp(0, 100);
        let time = hit.time.to_bits();
        if hit.default_volume.is_none()
            && let Some(count) = anchored.get_mut(&(time, lane.clone(), volume))
            && *count > 0
        {
            *count -= 1;
            continue;
        }
        // Legacy rows have no moment identifier. Co-timed lanes share volume;
        // repeated voices on the same lane need distinct moments.
        let group = hit.group.unwrap_or_else(|| {
            let voice = voices.entry((time, volume, lane.clone())).or_insert(0);
            let index = *voice;
            *voice += 1;
            index
        });
        let default = hit.default_volume.unwrap_or(volume).clamp(0, 100);
        let moment = groups.entry((time, default, group)).or_insert_with(|| hits.add_moment(SongTime::from_ms(hit.time), default));
        hits.add_hit_with_volume(*moment, lane, volume);
    }
    let tempo = std::mem::take(&mut composer.tempo);
    let inherit_moment_volume = composer.inherit_moment_volume;
    let insert_volume = composer.insert_volume;
    *composer = Composer::new(hits);
    composer.tempo = tempo;
    composer.inherit_moment_volume = inherit_moment_volume;
    composer.insert_volume = insert_volume;
    Ok(())
}

/// A left-out part on the problem list. A slider body's row names its volume, so it reads apart
/// from its head's row at the same time.
pub(crate) fn left_out_problem(entry: &roll_back::LeftOut, path: &Path) -> OutputProblem {
    let problem = OutputProblem::new(&entry.problem, path, path);
    match entry.part {
        roll_back::Part::Body(_) => problem.with_message(body_description(&entry.problem.kind)),
        _ => problem,
    }
}

fn body_description(problem: &dawsu_hitsounding::ProblemKind) -> &'static str {
    use dawsu_hitsounding::ProblemKind::*;
    match problem {
        NeedsGreenLine => "The slider body volume needs a green line that the output mode does not allow.",
        LookupWindowTaken => "The slider body volume needs a green line, but another timing line or hit is too close to place it safely.",
        BodyVolumeNeedsHead => "The slider body volume conflicts with its head.",
        _ => "This slider can't hold the slider body volume or sounds as drawn.",
    }
}

/// Why a hit cannot be written as drawn, in one sentence.
pub fn problem_description(problem: &dawsu_hitsounding::ProblemKind, time: f64) -> String {
    use dawsu_hitsounding::ProblemKind::*;
    if let SliderSoundOnHit(lane) = problem {
        return format!(
            "At {time:.0} ms a slider sound ({}) is on a hit. osu! plays slider sounds only on a slider body. Remove it from the hit.",
            lane_name(lane),
        );
    }
    if let SoundUnavailable(lane) = problem {
        return format!("The sound file of {} is missing or cannot be read.", lane_name(lane));
    }
    match problem {
        NoObject => "This hit has no object. Enable HS mode or Generate a hitsound difficulty.",
        NeedsSampleMix(layers) if layers.is_empty() => {
            "This object has no hits left, and osu! always plays a sound here. Its old sound stays in the difficulty."
        }
        NeedsSampleMix(_) => "This hit needs a sample mix that the current Save mode cannot write.",
        NeedsGreenLine => "This hit needs a green line that the output mode does not allow.",
        LookupWindowTaken => "Another timing line or hit is too close to place the green line needed by this hit.",
        LineRefused => "This object cannot hold the requested change.",
        BodyVolumeNeedsHead => "The slider body volume conflicts with its head.",
        SliderSoundOnHit(_) | SoundUnavailable(_) => unreachable!("described above"),
    }
    .into()
}

#[cfg(test)]
mod open_audit_tests {
    use crate::Application;
    use crate::tests::open;

    const MAP: &str = "osu file format v14\n[General]\nAudioFilename: SONG\nMode:0\n[Metadata]\nVersion:VERSION\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

    #[test]
    fn zero_bank_notice_is_nonblocking_and_opens_as_soft() {
        let scratch = dawsu_test_support::Scratch::new("open-zero-bank");
        let path = scratch.path("Test [Normal].osu");
        let source = MAP.replace("4,1,0,100", "4,0,0,100");
        std::fs::write(&path, &source).unwrap();
        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, path.clone());
        assert!(app.warnings().iter().any(|w| w.contains("Soft in osu!stable")), "{:?}", app.warnings());
        let hits = app.document().unwrap().composer.hitsounds();
        let cues = dawsu_hitsounding::cue_list(hits, &[], &[]);
        assert!(matches!(cues[0].sample(), dawsu_foundation::SampleIdentity::Standard { set: dawsu_foundation::SampleSet::Soft, .. }));
        assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    }

    #[test]
    fn open_warns_about_an_mp3_hitsound_but_never_about_any_difficultys_song_audio() {
        let scratch = dawsu_test_support::Scratch::new("open-audit-mp3");
        let normal = scratch.path("Artist - Song (Mapper) [Normal].osu");
        std::fs::write(&normal, MAP.replace("SONG", "song_a.mp3").replace("VERSION", "Normal")).unwrap();
        let hard = scratch.path("Artist - Song (Mapper) [Hard].osu");
        std::fs::write(&hard, MAP.replace("SONG", "song_b.mp3").replace("VERSION", "Hard")).unwrap();
        for name in ["song_a.mp3", "song_b.mp3", "soft-hitclap.mp3"] {
            std::fs::write(scratch.path(name), b"not real mp3 data").unwrap();
        }
        let before = std::fs::read(scratch.path("soft-hitclap.mp3")).unwrap();

        let mut app = Application::headless();
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, normal);

        let mp3 = |w: &&String| w.contains("is an MP3");
        assert!(app.warnings().iter().filter(mp3).any(|w| w.contains("soft-hitclap.mp3") && w.contains("WAV or OGG")), "{:?}", app.warnings());
        assert!(!app.warnings().iter().filter(mp3).any(|w| w.contains("song_a.mp3") || w.contains("song_b.mp3")), "{:?}", app.warnings());
        assert_eq!(std::fs::read(scratch.path("soft-hitclap.mp3")).unwrap(), before, "open never edits files");
    }
}
