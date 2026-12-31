use super::*;
use crate::tests::wait;
use dawsu_test_support::Scratch;
use std::fs;
#[test]
fn no_survivor_returns_to_start_without_sweep_and_undo_reopens_created_map() {
    let scratch = Scratch::new("revert-no-survivor");
    let data = scratch.path("data");
    let folder = scratch.path("maps");
    fs::create_dir_all(&folder).unwrap();
    let original = folder.join("A.osu");
    let bytes =
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    fs::write(&original, bytes).unwrap();
    capture_once(&data, &folder).unwrap();
    let path = folder.join("[Hitsounds].osu");
    fs::write(&path, bytes).unwrap();
    record_map(&data, &path, true).unwrap();
    fs::remove_file(original).unwrap();
    let mut app = Application::headless_with_projects(data);
    app.request_open(path.clone());
    wait(&mut app);
    app.begin_preview_revert().unwrap();
    wait(&mut app);
    let generation = app.doc_session.document_generation;
    app.begin_revert_mapset(&[]).unwrap();
    wait(&mut app);
    assert_ne!(generation, app.doc_session.document_generation);
    assert!(!app.shell.status.contains("Reopening"));
    assert!(app.document().is_none() && app.jobs.sweep.is_none() && app.can_undo_revert(), "{:?}", app.shell.error);
    assert!(!path.exists());
    app.begin_undo_mapset_revert().unwrap();
    wait(&mut app);
    assert_eq!(app.document().unwrap().path, path.canonicalize().unwrap());
    assert_eq!(fs::read(path).unwrap(), bytes);
}
#[test]
fn active_created_map_is_set_aside_and_undo_reopens_it() {
    for name in ["[Hitsounds].osu", "[Keysounds].osu"] {
        let scratch = Scratch::new("active-created");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        fs::create_dir_all(&folder).unwrap();
        let original = folder.join("A.osu");
        fs::write(&original, b"original").unwrap();
        capture_once(&data, &folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, b"created").unwrap();
        record_map(&data, &path, true).unwrap();
        let Completion::Preview(view) = run(&data, &path, Request::Preview).unwrap() else { panic!() };
        assert_eq!(view.set_aside, [name]);
        assert_eq!(view.reopen.as_deref(), Some("A.osu"));
        fs::write(&original, b"modified").unwrap();
        assert!(run(&data, &path, Request::Restore(vec![], view)).is_err());
        let Completion::Preview(view) = run(&data, &path, Request::Preview).unwrap() else { panic!() };
        assert!(matches!(run(&data,&path,Request::Restore(vec![],view)),Ok(Completion::Restored(_,Some(p),true)) if p==original));
        assert!(!path.exists());
        assert!(matches!(run(&data,&original,Request::Undo),Ok(Completion::Restored(_,Some(p),false)) if p==path));
        assert_eq!(fs::read(&path).unwrap(), b"created");
    }
}
