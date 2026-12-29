//! The copy in `pamuso/` is Nisico's code byte for byte. `pamuso.lock` holds the commit and its `git ls-tree -r`.

use dawsu_test_support::sha256_hex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

type Files = BTreeMap<String, Vec<u8>>;

fn collect(root: &Path, dir: &Path, files: &mut Files) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            collect(root, &path, files);
        } else {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
            files.insert(name, fs::read(&path).unwrap());
        }
    }
}

/// What differs between the files and the lock. pamuso's repository names a file by the SHA-256 of
/// `blob <size>`, a zero byte and the content.
fn differences(files: &Files, lock: &str) -> Vec<String> {
    let mut expected: BTreeMap<&str, &str> = lock
        .lines()
        .skip(1)
        .map(|line| {
            let (info, name) = line.split_once('\t').unwrap();
            (name, info.rsplit(' ').next().unwrap())
        })
        .collect();
    let mut out = Vec::new();
    for (name, content) in files {
        let id = sha256_hex(&[format!("blob {}\0", content.len()).as_bytes(), content].concat());
        match expected.remove(name.as_str()) {
            None => out.push(format!("extra: {name}")),
            Some(locked) if locked != id => out.push(format!("changed: {name}")),
            Some(_) => {}
        }
    }
    out.extend(expected.keys().map(|name| format!("missing: {name}")));
    out
}

#[test]
fn the_copy_of_pamuso_is_untouched() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lock = fs::read_to_string(root.join("pamuso.lock")).unwrap();
    assert!(lock.lines().next().unwrap().strip_prefix("commit ").is_some_and(|id| id.len() == 64));
    let mut files = Files::new();
    collect(&root.join("pamuso"), &root.join("pamuso"), &mut files);
    assert_eq!(differences(&files, &lock), Vec::<String>::new());

    let mut changed = files.clone();
    changed.get_mut("src/reader.c").unwrap()[100] ^= 1;
    assert_eq!(differences(&changed, &lock), ["changed: src/reader.c"]);
    let license = files.remove("LICENSE").unwrap();
    files.insert("src/new.c".into(), license);
    assert_eq!(differences(&files, &lock), ["extra: src/new.c", "missing: LICENSE"]);
}
