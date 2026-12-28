//! The command line tool as a real program: its exit codes, what it writes where, and what only shows in a program with a
//! manifest of its own.
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use furl_engine::archive::other::crc32;
use furl_tests::handmade::{Member, member, zip};
use furl_tests::{Scratch, files_in, in_old_letters, load, make, save};

/// Exit code, output, complaints.
fn furl(folder: &Path, args: &[impl AsRef<OsStr>]) -> (i32, String, String) {
    let mut program = Command::new(env!("CARGO_BIN_EXE_furl"));
    let done = program.args(args).current_dir(folder).output().unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).expect("what goes to a file is UTF-8");
    (done.status.code().unwrap(), text(done.stdout), text(done.stderr))
}

#[test]
fn everyday_use() {
    let s = Scratch::new("cli");
    save(s.join("in/one.txt"), "one");
    save(s.join("in/deep/zwei Käfer 🐞.txt"), "two");
    save(s.join("more.txt"), "more");
    for name in ["a.furl", "a.zip", "a.7z", "a.tar.gz"] {
        if name == "a.7z" && !furl_tests::with_7zip() {
            continue;
        }
        let run = |args: &[&str]| furl(s.path(), args);
        assert_eq!(run(&["a", name, "in"]).0, 0, "{name}: create");
        assert_eq!(run(&["a", name, "more.txt", "-q"]), (0, String::new(), String::new()), "{name}: add");
        let (code, list, _) = run(&["l", name]);
        assert_eq!(code, 0, "{name}: list");
        for there in ["in/one.txt", "in/deep/zwei Käfer 🐞.txt", "more.txt", "3 files"] {
            assert!(list.contains(there), "{name} does not list {there}: {list}");
        }
        assert_eq!(run(&["t", name]).0, 0, "{name}: test");
        assert_eq!(run(&["d", name, "in/one.txt"]).0, 0, "{name}: delete");
        assert_eq!(run(&["x", name, "-o", "out", "-y"]).0, 0, "{name}: extract");
        let there = files_in(&s.join("out"));
        let names: Vec<&str> = there.keys().map(|k| &k[..]).collect();
        assert_eq!(names, ["in/deep/zwei Käfer 🐞.txt", "more.txt"], "{name}");
        furl_tests::remove_all(&s.join("out")).unwrap();
    }
}

#[test]
fn exit_codes() {
    let s = Scratch::new("cli-codes");
    let run = |args: &[&str]| furl(s.path(), args);
    let version = run(&["--version"]);
    assert_eq!((version.0, version.2.is_empty()), (0, true));
    assert!(version.1.contains(env!("CARGO_PKG_VERSION")), "{}", version.1);
    let help = run(&["--help"]);
    assert!(help.0 == 0 && help.1.contains("furl x <archive>"));
    let ends = help.1.matches("\r\n").count();
    assert_eq!(ends, if cfg!(windows) { help.1.lines().count() } else { 0 }, "lines end as the system expects it");
    assert!(help.1.lines().all(|line| line.chars().count() <= 120), "{}", help.1);
    assert_eq!(help.1.contains("-sfx"), cfg!(windows), "{}", help.1);
    assert_eq!(run(&["fold", "a.furl"]).0, 2, "a command that does not exist");
    assert_eq!(run(&["a", "a.furl", "--wrong"]).0, 2, "an option that does not exist");
    assert_eq!(run(&["a", "a.furl", "Cargo.toml", "-t", "many"]).0, 2, "a number that is none");
    let (code, out, complaint) = run(&["t", "missing.furl"]);
    assert!(code == 1 && out.is_empty() && complaint.contains("missing.furl"), "{code}, {out}, {complaint}");
    save(s.join("bad.furl"), "this is no archive");
    assert_eq!(run(&["t", "bad.furl"]).0, 1);
    assert_eq!(run(&["a", "a.furl", "missing.txt"]).0, 1);
}

/// Nobody can be asked here, as in a script. Then only -y replaces what is there.
#[test]
fn files_that_are_there_already() {
    let s = Scratch::new("cli-there");
    let run = |args: &[&str]| furl(s.path(), args);
    save(s.join("a.txt"), "packed");
    assert_eq!(run(&["a", "a.furl", "a.txt"]).0, 0);
    let mine = s.join("out/a.txt");
    for (more, code, stays) in [(&[][..], 1, true), (&["-q"], 1, true), (&["-s"], 0, true), (&["-y"], 0, false)] {
        save(&mine, "mine");
        let (c, _, complaint) = run(&[&["x", "a.furl", "-o", "out"][..], more].concat());
        assert_eq!((c, complaint.contains("-y")), (code, code == 1), "{more:?}: {complaint}");
        assert_eq!(load(&mine), if stays { &b"mine"[..] } else { b"packed" }, "{more:?}");
    }
    assert_eq!(run(&["x", "a.furl", "-o", "fresh"]).0, 0, "nothing in the way");
}

/// The real `Furl.sfx`, if it lies beside the program: `build.ps1` and the tests on GitHub put it there.
#[test]
fn archives_that_unpack_themselves() {
    let module = Path::new(env!("CARGO_BIN_EXE_furl")).with_file_name("Furl.sfx");
    if !module.exists() {
        return println!("There is no {}", module.display());
    }
    let s = Scratch::new("cli-self");
    save(s.join("in/one.txt"), "one");
    save(s.join("in/deep/zwei Käfer 🐞.txt"), "two");
    save(s.join("more.txt"), "more");
    let run = |args: &[&str]| furl(s.path(), args);
    let start = |name: &str, args: &[&str]| {
        let mut program = Command::new(s.join(name)).args(args).current_dir(s.path()).spawn().unwrap();
        for _ in 0..1200 {
            if let Some(done) = program.try_wait().unwrap() {
                return done.code().unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        _ = program.kill(); // perhaps it shows a message, which nobody will close
        panic!("{name} {args:?} does not come to an end");
    };
    assert_eq!(run(&["a", "a.furl.exe", "in", "more.txt", "-c", "Hello"]).0, 0);
    assert_eq!(run(&["a", "-sfx", "b.furl", "in", "--open", "in\\ONE.txt", "-p", "secret"]).0, 0);
    assert!(s.join("b.furl.exe").exists() && !s.join("b.furl").exists());
    // a whole name that somebody has typed stays, others get the usual end
    assert_eq!(run(&["a", "-sfx", "c", "in", "-q"]).0 + run(&["a", "-sfx", "My setup.EXE", "in", "-q"]).0, 0);
    assert!(s.join("c.furl.exe").exists() && s.join("My setup.EXE").exists());
    assert_eq!(start("My setup.EXE", &["-s", "-o", "mine"]), 0);
    let about = run(&["i", "a.furl.exe"]).1;
    assert!(about.contains("Furl, self-extracting") && about.contains("Hello"), "{about}");
    let about = run(&["i", "b.furl.exe", "-p", "secret"]).1;
    assert!(about.contains("in/one.txt when it has unpacked itself"), "{about}");
    assert_eq!(run(&["t", "a.furl.exe"]).0, 0);

    // several things get a folder of their own, a single one brings its own along
    assert_eq!(start("a.furl.exe", &["-s"]), 0);
    let names = |folder: &str| files_in(&s.join(folder)).into_keys().collect::<Vec<_>>();
    assert_eq!(names("a"), ["in/deep/zwei Käfer 🐞.txt", "in/one.txt", "more.txt"]);
    assert_eq!(start("a.furl.exe", &["/s", "-omore.txt\\below"]), 1, "where no folder can be");
    assert_eq!(start("a.furl.exe", &["-odd", "-s", "-what"]), 2, "a switch that does not exist");
    assert_eq!(start("b.furl.exe", &["-s", "-o", "to"]), 3, "no password");
    assert_eq!(start("b.furl.exe", &["-s", "-o", "to", "-pwrong"]), 3, "a wrong one");
    assert!(!s.join("to").exists());
    assert_eq!(start("b.furl.exe", &["-s", "-d", "to here", "-p", "secret"]), 0);
    assert_eq!(names("to here"), ["in/deep/zwei Käfer 🐞.txt", "in/one.txt"]);

    // it is still a program when something has changed, and does not pass over damage
    assert_eq!(run(&["d", "a.furl.exe", "in/one.txt"]).0, 0);
    assert_eq!(start("a.furl.exe", &["-s", "-o", "again"]), 0);
    assert_eq!(names("again"), ["in/deep/zwei Käfer 🐞.txt", "more.txt"]);
    let mut bytes = furl_tests::load(s.join("a.furl.exe"));
    let at = std::fs::metadata(&module).unwrap().len() as usize + 70;
    bytes[at] ^= 1;
    save(s.join("bad.furl.exe"), bytes);
    assert_eq!(start("bad.furl.exe", &["-s", "-o", "bad"]), 1);
    // what is no archive that unpacks itself does not become one
    std::fs::copy(&module, s.join("plain.exe")).unwrap();
    assert_eq!(run(&["a", "plain.exe", "more.txt"]).0, 1);
    assert_eq!(furl_tests::load(s.join("plain.exe")), furl_tests::load(&module));
    assert_eq!(run(&["a", "x.furl", "in", "--open", "in/one.txt"]).0, 2);
}

/// Old programs wrote names in the letters of the command line, and passwords in those of Windows. Neither the manifest nor
/// anything else in the program may change what these are.
#[test]
fn archives_of_old_programs() {
    let s = Scratch::new("cli-old");
    let name = b"\x84\x94\x81.txt"; // äöü.txt in most of Europe and in America
    save(s.join("old.zip"), zip(&[Member { flags: 0, ..member(name, "x") }]));
    let (code, list, _) = furl(s.path(), &["l", "old.zip"]);
    assert!(code == 0 && list.contains(&in_old_letters(name)), "{list}");
    assert_eq!(crc32(0, b"x"), 0x8cdc_1683);

    save(s.join("in.txt"), "secret");
    let password = "Straße";
    let options = furl_engine::CreateOptions { password: password.into(), ..Default::default() };
    make(s.join("locked.zip"), &[s.join("in.txt").into()], &options).unwrap();
    assert_eq!(furl(s.path(), &["t", "locked.zip", "-p", password]).0, 0, "a password with a letter beyond ASCII");
    assert_eq!(furl(s.path(), &["t", "locked.zip", "-p", "Strasse"]).0, 1, "a wrong password");
}

/// Snapshots from the command line, from the first one to the last one that is left.
#[test]
fn snapshots() {
    let s = Scratch::new("cli-snapshots");
    let run = |args: &[&str]| furl(s.path(), args);
    save(s.join("in/one.txt"), "one");
    save(s.join("in/deep/zwei Käfer 🐞.txt"), "two");
    let (code, out, _) = run(&["s", "diary", "in", "-c", "the beginning"]);
    assert!(code == 0 && out.contains("diary.furl: version 1: 2 files"), "{out}");
    save(s.join("in/one.txt"), "one, but longer");
    std::fs::remove_dir_all(s.join("in/deep")).unwrap();
    assert_eq!(run(&["s", "diary.furl", "in", "-q"]), (0, String::new(), String::new()));
    save(s.join("in/three.txt"), "three");
    assert_eq!(run(&["s", "diary.furl", "in", "--read-all"]).0, 0);
    let (code, list, _) = run(&["v", "diary.furl"]);
    assert!(code == 0 && list.lines().count() == 4 && list.contains("the beginning"), "{list}");
    let about = run(&["i", "diary.furl"]).1;
    assert!(about.contains("Versions   3, this is number 3") && about.contains("2 files"), "{about}");

    let names = |folder: &str| files_in(&s.join(folder)).into_keys().collect::<Vec<_>>();
    assert_eq!(run(&["x", "diary.furl", "-o", "latest"]).0, 0);
    assert_eq!(names("latest"), ["in/one.txt", "in/three.txt"]);
    assert_eq!(run(&["x", "diary.furl", "-v", "1", "-o", "first"]).0, 0);
    assert_eq!(names("first"), ["in/deep/zwei Käfer 🐞.txt", "in/one.txt"]);
    assert!(run(&["l", "diary.furl", "-v", "2"]).1.contains("1 files"));
    assert_eq!((run(&["t", "diary.furl"]).0, run(&["t", "diary.furl", "-v", "2"]).0), (0, 0));
    let (code, _, complaint) = run(&["l", "diary.furl", "-v", "9"]);
    assert!(code == 1 && complaint.contains("There is no version 9"), "{complaint}");

    // what is added or deleted in the usual way makes a version as well
    save(s.join("more.txt"), "more");
    assert_eq!(run(&["a", "diary.furl", "more.txt"]).0 + run(&["d", "diary.furl", "in/one.txt"]).0, 0);
    assert_eq!(run(&["x", "diary.furl", "-o", "changed"]).0, 0);
    assert_eq!(names("changed"), ["in/three.txt", "more.txt"]);

    let (code, out, _) = run(&["f", "diary.furl", "2-3"]);
    assert!(code == 0 && out.contains("3 versions left"), "{out}");
    for (args, code) in [
        (&["f", "diary.furl", "2"][..], 1), // it has gone already
        (&["f", "diary.furl", "x"], 2),
        (&["f", "diary.furl"], 2),
        (&["f", "diary.furl", "1-9"], 1), // one has to stay
        (&["s", "diary.furl"], 2),
        (&["s", "diary.furl", "in", "-v", "0"], 2),
        (&["s", "diary.furl", "missing"], 1),
        (&["s", "diary.zip", "in"], 1),
        (&["v", "missing.furl"], 1),
    ] {
        assert_eq!(run(args).0, code, "{args:?}");
    }
    let (code, out, _) = run(&["s", "diary.furl", "in", "--keep", "1"]);
    assert!(code == 0 && out.contains("1 versions left"), "{out}");
    assert_eq!(run(&["t", "diary.furl"]).0, 0);
    // an ordinary archive has no versions, but it can begin
    assert_eq!((run(&["a", "plain.furl", "in"]).0, run(&["v", "plain.furl"]).0), (0, 1));
    assert_eq!((run(&["s", "plain.furl", "more.txt"]).0, run(&["v", "plain.furl"]).0), (0, 0));
    assert!(run(&["l", "plain.furl", "-v", "1"]).1.contains("in/three.txt"));
}

/// A source that is not there, like a drive that is not plugged in, is no reason to forget what it had. Found by the audit of 1.5.1, where `--keep 1` left
/// nothing.
#[test]
fn a_source_that_is_missing() {
    let s = Scratch::new("cli-missing");
    let run = |args: &[&str]| furl(s.path(), args);
    let latest = || {
        let to = s.fresh();
        assert_eq!(run(&["x", "h.furl", "-o", to.to_str().unwrap()]).0, 0);
        files_in(&to).into_iter().map(|(name, data)| (name, String::from_utf8(data).unwrap())).collect::<Vec<_>>()
    };
    let is = |have: Vec<(String, String)>, want: &[(&str, &str)]| {
        let want: Vec<_> = want.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(have, want);
    };
    save(s.join("data/deep/main.txt"), "the last good copy");
    save(s.join("notes.txt"), "notes");
    assert_eq!(run(&["s", "h.furl", "data", "notes.txt"]).0, 0);
    std::fs::rename(s.join("data"), s.join("offline")).unwrap();
    save(s.join("notes.txt"), "new notes");
    let (code, _, complaint) = run(&["s", "h.furl", "data", "notes.txt", "--keep", "1"]);
    assert!(
        code == 1 && complaint.contains("skipped: data") && complaint.contains("all versions are kept"),
        "{complaint}"
    );
    is(latest(), &[("data/deep/main.txt", "the last good copy"), ("notes.txt", "new notes")]);
    assert_eq!(run(&["l", "h.furl", "-v", "1"]).0, 0, "the version before has been forgotten");
    // all of it missing
    std::fs::remove_file(s.join("notes.txt")).unwrap();
    assert_eq!(run(&["s", "h.furl", "data", "notes.txt", "--keep", "1"]).0, 1);
    is(latest(), &[("data/deep/main.txt", "the last good copy"), ("notes.txt", "new notes")]);
    // it is there again, and what has been deleted in it is gone; then old versions go as usual
    std::fs::rename(s.join("offline"), s.join("data")).unwrap();
    std::fs::remove_dir_all(s.join("data/deep")).unwrap();
    save(s.join("data/other.txt"), "other");
    save(s.join("notes.txt"), "newer");
    let (code, out, complaint) = run(&["s", "h.furl", "data", "notes.txt", "--keep", "1"]);
    assert!(code == 0 && out.contains("1 versions left"), "{out}{complaint}");
    is(latest(), &[("data/other.txt", "other"), ("notes.txt", "newer")]);
    // who no longer names something wants it gone
    assert_eq!(run(&["s", "h.furl", "notes.txt"]).0, 0);
    is(latest(), &[("notes.txt", "newer")]);
}

/// An ordinary archive already has a good copy when it begins keeping versions.
#[test]
fn first_snapshot_with_a_missing_input() {
    let s = Scratch::new("cli-convert-missing");
    let run = |args: &[&str]| furl(s.path(), args);
    save(s.join("data/deep/a"), "original");
    assert_eq!(run(&["a", "h.furl", "data"]).0, 0);
    std::fs::rename(s.join("data"), s.join("away")).unwrap();
    assert_eq!(run(&["s", "h.furl", "data", "--keep", "1"]).0, 1);
    for version in ["1", "2"] {
        assert_eq!(run(&["x", "h.furl", "-v", version, "-o", version]).0, 0);
        assert_eq!(files_in(&s.join(version)), furl_tests::files([("data/deep/a", "original")]));
    }
}

/// The best match for the rest of a snapshot may be older than the last good copy of a locked folder.
#[cfg(windows)]
#[test]
fn snapshots_with_locked_children() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    let s = Scratch::new("cli-locked");
    let run = |args: &[&str]| furl(s.path(), args);
    let note = "src/notes/data.txt";
    let other = "src/other.txt";
    for (first, locked, prior, expected) in [("a", note, "1", "original"), ("s", "src/notes", "2", "latest")] {
        let archive = &format!("{first}.furl");
        save(s.join(other), "other");
        save(s.join(note), "original");
        assert_eq!(run(&[first, archive, "src"]).0, 0);
        if first == "s" {
            std::fs::remove_file(s.join(other)).unwrap();
            save(s.join(note), "latest");
            assert_eq!(run(&["s", archive, "src"]).0, 0);
            save(s.join(other), "other");
        }
        let lock = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(s.join(locked))
            .unwrap();
        let (code, _, complaint) = run(&["s", archive, "src", "--read-all", "--keep", "1"]);
        drop(lock);
        assert_eq!(code, 1, "{complaint}");
        let to = s.fresh();
        assert_eq!(run(&["x", archive, "-o", to.to_str().unwrap()]).0, 0);
        assert_eq!(files_in(&to), furl_tests::files([(note, expected), (other, "other")]), "{locked}");
        assert!(complaint.contains("all versions are kept"), "{complaint}");
        let to = s.fresh();
        assert_eq!(run(&["x", archive, "-v", prior, "-o", to.to_str().unwrap()]).0, 0);
        assert_eq!(load(to.join(note)), expected.as_bytes());
        assert_eq!(run(&["s", archive, "src", "--keep", "1"]).0, 0);
        assert_eq!(run(&["v", archive]).1.lines().count(), 2);
        assert_eq!(run(&["t", archive]).0, 0);
    }
}

/// What a link leads to can be on a drive that is not plugged in: then the last good copy stays, and so do the versions before. A link that has never led
/// anywhere, or a file that nobody could ever read, must not keep old versions for ever.
#[test]
fn versions_and_links_to_nothing() {
    use furl_tests::system::{keep_away_from, link_to};
    let s = Scratch::new("cli-dead-links");
    let run = |args: &[&str]| furl(s.path(), args);
    let versions = |archive: &str| run(&["v", archive]).1.lines().count() - 1;
    save(s.join("drive/file"), "a file");
    save(s.join("drive/folder/deep/more"), "in a folder");
    save(s.join("in/own"), "own");
    if furl_engine::archive::io::HAS_LINKS || !link_to(&s.join("drive/file"), &s.join("in/to a file")) {
        return println!("Links go into archives as links here, or nobody may make any");
    }
    assert!(link_to(&s.join("drive/folder"), &s.join("in/to a folder")));
    let all = [("in/own", "own"), ("in/to a file", "a file"), ("in/to a folder/deep/more", "in a folder")];
    assert_eq!(run(&["s", "h.furl", "in"]).0, 0);
    std::fs::rename(s.join("drive"), s.join("unplugged")).unwrap();
    for (archive, left, want) in [("h.furl", 3, &all[..]), ("new.furl", 1, &all[..1])] {
        for _ in 0..2 {
            let (code, _, complaint) = run(&["s", archive, "in", "--keep", "1"]);
            let told = complaint.matches("What this link leads to was not found.").count();
            assert_eq!((code, told), (1, 2), "{complaint}");
            assert_eq!(complaint.contains("all versions are kept"), archive == "h.furl", "{complaint}");
            let to = s.fresh();
            assert_eq!(run(&["x", archive, "-o", to.to_str().unwrap()]).0, 0);
            assert_eq!(files_in(&to), furl_tests::files(want.iter().copied()), "{archive}");
        }
        assert_eq!(versions(archive), left, "{archive}");
    }
    // it is there again
    std::fs::rename(s.join("unplugged"), s.join("drive")).unwrap();
    assert_eq!((run(&["s", "h.furl", "in", "--keep", "1"]).0, versions("h.furl")), (0, 1));
    // one that somebody has made lead back does not have what it had, and that is no gap
    std::fs::remove_dir(s.join("in/to a folder")).unwrap();
    assert!(link_to(s.path(), &s.join("in/to a folder")));
    let (code, _, complaint) = run(&["s", "h.furl", "in", "--keep", "1"]);
    assert!(code == 1 && complaint.contains("leads back to a folder that it lies in"), "{complaint}");
    let to = s.fresh();
    assert_eq!(run(&["x", "h.furl", "-o", to.to_str().unwrap()]).0, 0);
    assert_eq!((files_in(&to), versions("h.furl")), (furl_tests::files(all[..2].iter().copied()), 1));
    std::fs::remove_dir(s.join("in/to a folder")).unwrap();
    // one that somebody else has always had open, until it could be read once
    save(s.join("in/locked"), "locked");
    for (is_known, left) in [(false, 1), (true, 2)] {
        if is_known {
            assert_eq!(run(&["s", "h.furl", "in", "--keep", "1"]).0, 0);
        }
        let Some(_lock) = keep_away_from(&s.join("in/locked")) else { return };
        let (code, _, complaint) = run(&["s", "h.furl", "in", "--read-all", "--keep", "1"]);
        assert!(code == 1 && complaint.contains("skipped: in\\locked"), "{complaint}");
        assert_eq!((complaint.contains("all versions are kept"), versions("h.furl")), (is_known, left), "{complaint}");
    }
}

#[test]
fn a_copy_beside_a_locked_file() {
    let s = Scratch::new("cli-locked-copy");
    let run = |args: &[&str]| furl(s.path(), args);
    let bytes = vec![42; 3000];
    save(s.join("src/first"), &bytes);
    assert_eq!(run(&["s", "h.furl", "src"]).0, 0);
    save(s.join("src/second"), &bytes);
    let Some(_locked) = furl_tests::system::keep_away_from(&s.join("src/first")) else { return };
    let (code, _, complaint) = run(&["s", "h.furl", "src", "--read-all", "--keep", "1"]);
    assert!(code == 1 && complaint.contains("all versions are kept"), "{complaint}");
    assert_eq!(run(&["x", "h.furl", "-o", "out"]).0, 0);
    assert_eq!(files_in(&s.join("out")), furl_tests::files([("src/first", &bytes), ("src/second", &bytes)]));
}

/// Names from an old version say nothing about the latest one, which is what deleting changes.
#[test]
fn versions_can_only_be_read() {
    let s = Scratch::new("cli-read-only");
    let run = |args: &[&str]| furl(s.path(), args);
    save(s.join("in/first.txt"), "1");
    assert_eq!(run(&["s", "h.furl", "in"]).0, 0);
    std::fs::rename(s.join("in/first.txt"), s.join("in/second.txt")).unwrap();
    assert_eq!(run(&["s", "h.furl", "in"]).0, 0);
    let before = load(s.join("h.furl"));
    for args in [
        &["d", "h.furl", "in"][..],
        &["a", "h.furl", "in"],
        &["s", "h.furl", "in"],
        &["f", "h.furl", "2"],
        &["v", "h.furl"],
    ] {
        let (code, _, complaint) = run(&[args, &["-v", "1"]].concat());
        assert!(code == 2 && complaint.contains("-v is only for"), "{args:?}: {code}, {complaint}");
        assert!(load(s.join("h.furl")) == before, "{args:?} has changed the archive");
    }
    for command in ["x", "l", "t", "i"] {
        assert_eq!(run(&[command, "h.furl", "-v", "1"]).0, 0, "{command}");
    }
}

/// Whether a file was named or found in a folder makes no difference.
#[test]
fn what_is_left_out() {
    let s = Scratch::new("cli-exclude");
    let run = |args: &[&str]| furl(s.path(), args);
    for name in ["root.tmp", "keep.txt", "sub/child.tmp", "sub/keep.txt", "build/out.txt"] {
        save(s.join(name), name);
    }
    let all = ["root.tmp", "keep.txt", "sub", "build", "-x", "*.tmp", "-x", "build"];
    for (command, archive) in [("a", "a.furl"), ("a", "a.zip"), ("s", "h.furl")] {
        assert_eq!(run(&[&[command, archive][..], &all].concat()).0, 0, "{archive}");
        let to = s.fresh();
        assert_eq!(run(&["x", archive, "-o", to.to_str().unwrap()]).0, 0, "{archive}");
        assert_eq!(files_in(&to).into_keys().collect::<Vec<_>>(), ["keep.txt", "sub/keep.txt"], "{archive}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn colliding_apfs_names_keep_both_contents() {
    let s = Scratch::new("cli-apfs");
    let run = |args: &[&str]| furl(s.path(), args);
    let (one, two) = ("Maße.txt", "Maẞe.txt");
    // On default APFS, writing the second spelling would overwrite the
    // first before Furl even runs. Import both names from a ZIP instead.
    save(s.join("case.zip"), zip(&[member(one, "one"), member(two, "two")]));
    assert_eq!(run(&["x", "case.zip", "-o", "result"]).0, 0);
    let mut contents: Vec<_> = files_in(&s.join("result")).into_values().collect();
    contents.sort();
    assert_eq!(contents, [b"one".to_vec(), b"two".to_vec()]);
}

#[cfg(not(target_os = "macos"))]
/// Windows lets these names stand side by side even though Unicode lowercases both to the same thing.
#[test]
fn distinct_names_stay_distinct() {
    let s = Scratch::new("cli-distinct");
    let run = |args: &[&str]| furl(s.path(), args);
    let (one, two) = ("Maße.txt", "Maẞe.txt");
    save(s.join(one), "one");
    save(s.join(two), "two");
    assert_eq!(run(&["a", "both.furl", one, two]).0, 0);
    assert_eq!(run(&["x", "both.furl", one, "-o", "first"]).0, 0);
    assert_eq!(files_in(&s.join("first")), furl_tests::files([(one, "one")]));
    assert_eq!(run(&["d", "both.furl", one]).0, 0);
    assert_eq!(run(&["a", "some.zip", one, two, "-x", "M*ße.txt"]).0, 0);
    for archive in ["both.furl", "some.zip"] {
        let to = s.fresh();
        assert_eq!(run(&["x", archive, "-o", to.to_str().unwrap()]).0, 0);
        assert_eq!(files_in(&to), furl_tests::files([(two, "two")]));
    }
}

#[test]
fn folders_without_entries() {
    let s = Scratch::new("cli-implicit");
    let run = |args: &[&str]| furl(s.path(), args);
    let docs = if cfg!(windows) { "docs" } else { "Docs" };
    let contents = [("Docs/a", "one"), ("Docs/sub/b", "two"), ("Docs2/c", "three"), ("other", "four")];
    let members = contents.map(|(name, data)| member(name, data));
    save(s.join("tree.zip"), zip(&members));
    assert_eq!(run(&["x", "tree.zip", docs, "-o", "first"]).0, 0);
    assert_eq!(files_in(&s.join("first")), furl_tests::files(contents[..2].iter().copied()));
    assert_eq!(run(&["d", "tree.zip", "Doc"]).0, 1);
    assert_eq!(run(&["d", "tree.zip", "Docs/"]).0, 0);
    assert_eq!(run(&["x", "tree.zip", "-o", "left"]).0, 0);
    assert_eq!(files_in(&s.join("left")), furl_tests::files(contents[2..].iter().copied()));
}

#[test]
fn a_file_in_place_of_a_folder() {
    let s = Scratch::new("cli-file-in-the-way");
    let run = |args: &[&str]| furl(s.path(), args);
    std::fs::create_dir(s.join("photos")).unwrap();
    let folder = s.join("photos");
    furl_engine::archive::io::set_folder_times(&folder, 132_444_736_000_000_000).unwrap();
    #[cfg(windows)]
    furl_tests::system::set_attributes(&folder, true, false);
    save(s.join("out/photos"), "mine");
    let before = furl_tests::look(&s.join("out"));
    for name in ["work.furl", "work.zip"] {
        assert_eq!(run(&["a", name, "photos"]).0, 0);
        let (code, _, complaint) = run(&["x", name, "-s", "-o", "out"]);
        assert_eq!(furl_tests::look(&s.join("out")), before);
        assert!(code == 1 && complaint.contains("photos"), "{complaint}");
        assert_eq!(run(&["x", name, "-o", "out/photos"]).0, 1);
    }
}

/// Images of disks that lie in files. Real drives are for people.
#[test]
fn images() {
    let s = Scratch::new("cli-images");
    let run = |args: &[&str]| furl(s.path(), args);
    let volumes = concat!(env!("CARGO_MANIFEST_DIR"), "/../furl-tests/tests/images/volumes.furl");
    assert_eq!(run(&["x", volumes]).0, 0);
    let (code, out, _) = run(&["m", "backup", "small clusters.img", "large sectors.img"]);
    assert!(code == 0 && out.contains("small clusters.vhdx: 6.29 MB, of which 2."), "{out}");
    assert!(out.contains("pagefile.sys (358.4 KB)") && out.contains("backup.furl: version 1: 2 files"), "{out}");
    let (code, out, _) = run(&["image", "backup.furl", "large sectors.img"]);
    assert!(code == 0 && out.contains("backup.furl: version 2: 1 files"), "{out}");
    assert_eq!((run(&["t", "backup.furl"]).0, run(&["x", "backup.furl", "-v", "1", "-o", "first"]).0), (0, 0));
    let names: Vec<String> = files_in(&s.join("first")).into_keys().collect();
    assert_eq!(names, ["large sectors.vhdx", "small clusters.vhdx"]);
    std::fs::create_dir_all(s.join("folder")).unwrap();
    for (args, code) in [
        (&["m", "backup.furl"][..], 2),
        (&["m", "backup.furl", "folder"], 1),
        (&["m", "backup.furl", "missing.vhdx"], 1),
        (&["m", "backup.zip", "large sectors.img"], 1),
    ] {
        assert_eq!(run(args).0, code, "{args:?}");
    }
    assert_eq!(run(&["v", "backup.furl"]).1.lines().count(), 3, "what did not work is no version");
}

/// Somebody ends the program at any moment. All versions that were there before are still there and complete, and it can go on.
#[test]
fn killed_at_any_moment() {
    use furl_engine::{Archive, open, open_version};
    let s = Scratch::new("cli-killed");
    let mut c = furl_tests::Content::new("cli-killed");
    let never = furl_engine::StopToken::new();
    let archive = s.join("a.furl");
    for i in 0..60 {
        let size = c.rng.size(150_000);
        save(s.join(format!("in/{}/{i}.dat", i % 7)), c.any(size));
    }
    let list = |a: &dyn Archive| a.entries().iter().map(|e| (e.path.clone(), e.checksum)).collect::<Vec<_>>();
    let start = std::time::Instant::now();
    assert_eq!(furl(s.path(), &["s", "a.furl", "in"]).0, 0);
    let mut usual = start.elapsed().as_micros() as usize;
    let mut known = std::collections::BTreeMap::from([(1, list(&*open(&archive, "", &never).unwrap()))]);
    let (mut killed, mut done) = (0, 0);
    for round in 0..furl_tests::or_long(40, 600) {
        let before = std::fs::read(&archive).unwrap();
        for _ in 0..3 {
            let path = s.join(format!("in/{}/{}.dat", c.rng.below(7), c.rng.below(70)));
            let size = c.rng.size(100_000);
            save(path, c.any(size));
        }
        let some = known.keys().copied().filter(|_| c.rng.one_in(2)).collect::<Vec<u32>>();
        let forgets = known.len() > 4 && some.len() < known.len() && !some.is_empty() && c.rng.one_in(2);
        let mut args = vec![if forgets { "f" } else { "s" }.to_string(), "a.furl".into(), "-q".into()];
        if forgets {
            args.extend(some.iter().map(u32::to_string))
        } else {
            args.push("in".into())
        }
        let mut program = Command::new(env!("CARGO_BIN_EXE_furl")).args(&args).current_dir(s.path()).spawn().unwrap();
        let start = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_micros(c.rng.below(usual + usual / 3) as u64));
        let ended = program.try_wait().unwrap();
        _ = program.kill();
        assert!(ended.is_none_or(|e| e.success()), "round {round}: {args:?}");
        let code = program.wait().unwrap();
        if ended.is_some() {
            (done, usual) = (done + 1, (usual + start.elapsed().as_micros() as usize) / 2);
        } else {
            killed += usize::from(!code.success());
        }
        let what = format!("round {round}, {args:?}, {code:?}");
        let a = open(&archive, "", &never).unwrap_or_else(|e| panic!("{what}: {e}"));
        a.test(furl_engine::NO_PROGRESS, &never).unwrap_or_else(|e| panic!("{what}: {e}"));
        let there: Vec<u32> = a.info().versions.iter().map(|v| v.number).collect();
        drop(a);
        let all: Vec<u32> = known.keys().copied().collect();
        if forgets {
            let rest: Vec<u32> = all.iter().copied().filter(|n| !some.contains(n)).collect();
            assert!(there == all || there == rest, "{what}: {there:?} of {all:?}");
            known.retain(|n, _| there.contains(n));
        } else {
            assert!(
                there.starts_with(&all) && there.len() <= all.len() + 1,
                "{what}: {there:?}, and there were {all:?}"
            );
        }
        for n in there {
            let now = list(&*open_version(&archive, "", n, &never).unwrap());
            assert_eq!(*known.entry(n).or_insert_with(|| now.clone()), now, "{what}: version {n}");
        }
        if code.success() && !forgets {
            assert!(
                known.len() == all.len() + 1 && std::fs::read(&archive).unwrap() != before,
                "{what}: nothing has come of it"
            );
        }
    }
    println!("killed {killed} times, came to an end {done} times");
    assert!(killed > 5, "it was never killed, so this says nothing");
    assert_eq!(furl(s.path(), &["s", "a.furl", "in"]).0, 0);
    assert_eq!(furl(s.path(), &["f", "a.furl", "--keep", "1"]).0, 0);
    let size = std::fs::metadata(&archive).unwrap().len();
    assert_eq!(furl(s.path(), &["s", "fresh.furl", "in"]).0, 0);
    let best = std::fs::metadata(s.join("fresh.furl")).unwrap().len();
    assert!(size < best + best / 2 + 5000, "{size} bytes are left, and {best} would do");
}
