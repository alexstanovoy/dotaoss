//! One table of trees for every directory loader that this platform builds: on Linux both of them.

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use rustix::io::Errno;

#[cfg(target_os = "linux")]
use super::files;
use super::portable_files;
use super::source_rules::{EntryKind, Moment, SourceRules, uninterrupted};
use crate::test_support::{Directory, make_fifo};
use crate::{BindingError, Limits, ModuleBank};

const INSIDE: &str = "return 'inside'";
const OTHER: &str = "return 'other!'";
const OUTSIDE: &str = "return 'outside'";
const MODULE_SIZE: usize = 32;
const ENTRIES: usize = 20;

struct Loader {
    name: &'static str,
    load: fn(&Path, Option<&Path>, Limits, usize) -> Result<ModuleBank, BindingError>,
    inspect_entry: fn(&Path, &str) -> Result<EntryKind, BindingError>,
    /// Which outcome of a [`Change`] is this loader's.
    column: usize,
}

const LOADERS: &[Loader] = &[
    #[cfg(target_os = "linux")]
    Loader {
        name: "files",
        load: files::load,
        inspect_entry: |root, name| {
            files::Reader::new(root, "bots", Limits::DEFAULT)?.inspect_entry(name)
        },
        column: 0,
    },
    Loader {
        name: "portable_files",
        load: portable_files::load,
        inspect_entry: |root, name| {
            portable_files::Reader::new(root, "bots", Limits::DEFAULT)?.inspect_entry(name)
        },
        column: 1,
    },
];

#[derive(Clone, Copy, Debug)]
enum Outcome {
    /// These modules and no others.
    Loads(&'static [(&'static str, &'static str)]),
    Refuses(&'static str),
    /// Refused or loaded as it was, for it depends on how finely the file system dates a rename.
    NeverLeavesThePack,
}
use Outcome::{Loads, NeverLeavesThePack, Refuses};

/// Where a case builds its pack, with what lies beside it on the same file system.
#[derive(Clone)]
struct Tree {
    pack: PathBuf,
    outside: PathBuf,
    spare: PathBuf,
}

impl Tree {
    fn new(directory: &Directory) -> Self {
        let tree = Self {
            pack: directory.path().join("pack"),
            outside: directory.path().join("outside"),
            spare: directory.path().join("spare"),
        };
        for root in [&tree.pack, &tree.outside, &tree.spare] {
            fs::create_dir(root).expect("fixture directory");
        }
        write(&tree.outside, "m.lua", OUTSIDE);
        tree
    }

    /// Takes an entry out of the pack, so that something else can have its name.
    fn vacate(&self, name: &str) -> PathBuf {
        let path = self.pack.join(name);
        fs::rename(&path, self.spare.join("vacated")).expect("move out of the pack");
        path
    }
}

fn write(directory: &Path, name: &str, source: &str) {
    let path = directory.join(name);
    fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    fs::write(path, source).expect("fixture source");
}

fn fill(directory: &Path, count: usize) {
    for index in 0..count {
        write(directory, &format!("{index}.txt"), "");
    }
}

fn nest(directory: &Path, depth: usize) {
    fs::create_dir_all(directory.join(vec!["d"; depth].join("/"))).expect("nested directories");
}

type PlannedChange = (Moment, &'static str, Box<dyn FnOnce()>);
thread_local! {
    static PLANNED: RefCell<Option<PlannedChange>> = const { RefCell::new(None) };
}

/// The loaders call this between two looks at the tree.
pub(super) fn reached(moment: Moment, path: &str) {
    let due = PLANNED.with_borrow_mut(|planned| {
        planned.take_if(|(when, place, _)| *when == moment && *place == path)
    });
    if let Some((.., change)) = due {
        change();
    }
}

fn check(loader: &Loader, case: &str, expected: Outcome, loaded: Result<ModuleBank, BindingError>) {
    let context = format!("{} / {case}", loader.name);
    if let Ok(bank) = &loaded {
        assert!(
            !bank
                .sources()
                .values()
                .any(|source| source == OUTSIDE.as_bytes()),
            "{context}: a source from outside the pack was loaded"
        );
    }
    match expected {
        Loads(modules) => {
            let bank = loaded.unwrap_or_else(|error| panic!("{context}: {error}"));
            let found: Vec<_> = bank
                .sources()
                .iter()
                .map(|(name, source)| (name.as_str(), std::str::from_utf8(source).expect("text")))
                .collect();
            assert_eq!(found, modules, "{context}");
        }
        Refuses(reason) => {
            let error = loaded.expect_err(&context);
            assert_eq!(
                error.to_string(),
                format!("module source {reason}"),
                "{context}"
            );
        }
        NeverLeavesThePack => {}
    }
}

fn limits() -> Limits {
    Limits::DEFAULT.with_module_size(MODULE_SIZE)
}

type Build = fn(&Tree);

const TREES: &[(&str, Build, Outcome)] = &[
    (
        "modules of nested directories",
        |tree| {
            write(&tree.pack, "a.lua", INSIDE);
            write(&tree.pack, "sub/b.lua", OTHER);
            write(&tree.pack, "readme.txt", "no module");
        },
        Loads(&[("bots/a", INSIDE), ("bots/sub/b", OTHER)]),
    ),
    (
        "a symbolic link to a file",
        |tree| symlink(tree.outside.join("m.lua"), tree.pack.join("m.lua")).expect("link"),
        Refuses(r#""bots/m.lua": symbolic links are not allowed"#),
    ),
    (
        "a symbolic link to a directory",
        |tree| symlink(&tree.outside, tree.pack.join("sub")).expect("link"),
        Refuses(r#""bots/sub": symbolic links are not allowed"#),
    ),
    (
        "a dangling symbolic link that names no module",
        |tree| symlink("nowhere", tree.pack.join("note.txt")).expect("link"),
        Refuses(r#""bots/note.txt": symbolic links are not allowed"#),
    ),
    (
        "a FIFO",
        |tree| make_fifo(&tree.pack.join("m.lua")),
        Refuses(r#""bots/m.lua": FIFO sources are not allowed"#),
    ),
    (
        "two names of one module, of which the first is reported",
        |tree| {
            write(&tree.pack, "b.lua", INSIDE);
            fs::hard_link(tree.pack.join("b.lua"), tree.pack.join("a.lua")).expect("hard link");
        },
        Refuses(r#""bots/a.lua": multiple hard links are not allowed"#),
    ),
    (
        "two names of a file that is no module",
        |tree| {
            write(&tree.pack, "a.txt", INSIDE);
            fs::hard_link(tree.pack.join("a.txt"), tree.pack.join("b.txt")).expect("hard link");
        },
        Loads(&[]),
    ),
    (
        "hidden entries of every kind",
        |tree| {
            write(&tree.pack, ".m.lua", INSIDE);
            write(&tree.pack, "._m.lua", INSIDE);
            write(&tree.pack, ".git/m.lua", INSIDE);
            symlink(&tree.outside, tree.pack.join(".link")).expect("link");
        },
        Loads(&[]),
    ),
    // Apple's file systems refuse to create such a name.
    #[cfg(not(target_vendor = "apple"))]
    (
        "a name that is not UTF-8",
        |tree| {
            use std::os::unix::ffi::OsStrExt as _;
            let name = std::ffi::OsStr::from_bytes(b"\xff.lua");
            fs::write(tree.pack.join(name), INSIDE).expect("source");
        },
        Loads(&[]),
    ),
    (
        "a name that Windows reserves for a device",
        |tree| {
            write(&tree.pack, "con.lua", INSIDE);
            write(&tree.pack, "m.lua", INSIDE);
        },
        Loads(&[("bots/m", INSIDE)]),
    ),
    (
        "a name that no module can have",
        |tree| write(&tree.pack, "m\n.lua", INSIDE),
        Refuses(r#""bots/m\n.lua": invalid module name"#),
    ),
    (
        "a source as large as the limit",
        |tree| write(&tree.pack, "m.lua", "--------------------------------"),
        Loads(&[("bots/m", "--------------------------------")]),
    ),
    (
        "a source larger than the limit",
        |tree| write(&tree.pack, "m.lua", "---------------------------------"),
        Refuses(r#""bots/m.lua": module source limit exceeded"#),
    ),
    (
        "directories as deep as the limit",
        |tree| nest(&tree.pack, 16),
        Loads(&[]),
    ),
    (
        "directories deeper than the limit",
        |tree| nest(&tree.pack, 17),
        Refuses(
            r#""bots/d/d/d/d/d/d/d/d/d/d/d/d/d/d/d/d/d": module directory depth limit exceeded"#,
        ),
    ),
    (
        "as many entries as the limit",
        |tree| fill(&tree.pack, ENTRIES),
        Loads(&[]),
    ),
    (
        "more entries than the limit, one of them hidden",
        |tree| {
            fill(&tree.pack, ENTRIES);
            write(&tree.pack, ".hidden", "");
        },
        Refuses(r#""bots/": module directory entry limit exceeded"#),
    ),
    (
        "more entries than the limit, over several directories",
        |tree| {
            fill(&tree.pack.join("a"), ENTRIES / 2);
            fill(&tree.pack.join("b"), ENTRIES / 2);
        },
        Refuses(r#""bots/b": module directory entry limit exceeded"#),
    ),
];

#[test]
fn every_loader_admits_and_refuses_the_same_trees() {
    for loader in LOADERS {
        for &(case, build, expected) in TREES {
            let directory = Directory::new();
            let tree = Tree::new(&directory);
            build(&tree);
            let loaded = (loader.load)(&tree.pack, None, limits(), ENTRIES);
            check(loader, case, expected, loaded);
        }
    }
}

/// Another process changes the tree at a moment of the loading.
struct Change {
    name: &'static str,
    when: (Moment, &'static str),
    change: Build,
    /// Of `files`, then of `portable_files`.
    expected: [Outcome; 2],
}

/// Each case starts with the modules `m` and `sub/m`.
const CHANGES: &[Change] = &[
    Change {
        name: "an inspected directory gives way to a link",
        when: (Moment::Inspected, "sub"),
        change: |tree| symlink(&tree.outside, tree.vacate("sub")).expect("link"),
        expected: [
            Refuses(r#""bots/sub/m.lua": symbolic links are not allowed"#),
            Refuses(r#""bots/sub": module directory cannot be opened"#),
        ],
    },
    Change {
        name: "a listed directory gives way to a link",
        when: (Moment::Listed, "sub"),
        change: |tree| symlink(&tree.outside, tree.vacate("sub")).expect("link"),
        expected: [
            Refuses(r#""bots/sub/m.lua": symbolic links are not allowed"#),
            Loads(&[("bots/m", INSIDE), ("bots/sub/m", INSIDE)]),
        ],
    },
    Change {
        name: "the listed root gives way to a link",
        when: (Moment::Listed, ""),
        change: |tree| {
            fs::rename(&tree.pack, tree.spare.join("vacated")).expect("move the pack");
            symlink(&tree.outside, &tree.pack).expect("link");
        },
        expected: [Loads(&[("bots/m", INSIDE), ("bots/sub/m", INSIDE)]); 2],
    },
    Change {
        name: "an inspected directory gives way to another",
        when: (Moment::Inspected, "sub"),
        change: |tree| {
            write(&tree.spare, "sub/m.lua", OTHER);
            fs::rename(tree.spare.join("sub"), tree.vacate("sub")).expect("move into the pack");
        },
        expected: [
            Loads(&[("bots/m", INSIDE), ("bots/sub/m", OTHER)]),
            Refuses(r#""bots/sub": module source identity or kind changed"#),
        ],
    },
    Change {
        name: "an inspected source gives way to a link",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| symlink(tree.outside.join("m.lua"), tree.vacate("m.lua")).expect("link"),
        expected: [
            NeverLeavesThePack,
            Refuses(r#""bots/m.lua": module source cannot be opened"#),
        ],
    },
    Change {
        name: "an inspected source gives way to a FIFO",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| make_fifo(&tree.vacate("m.lua")),
        expected: [
            NeverLeavesThePack,
            Refuses(r#""bots/m.lua": module source identity or kind changed"#),
        ],
    },
    Change {
        name: "an inspected source gives way to another",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| {
            write(&tree.spare, "m.lua", OTHER);
            fs::rename(tree.spare.join("m.lua"), tree.vacate("m.lua")).expect("move into the pack");
        },
        expected: [
            NeverLeavesThePack,
            Refuses(r#""bots/m.lua": module source identity or kind changed"#),
        ],
    },
    Change {
        name: "a listed source disappears",
        when: (Moment::Listed, ""),
        change: |tree| drop(tree.vacate("m.lua")),
        expected: [Refuses(r#""bots/m.lua": module source no longer exists"#); 2],
    },
    Change {
        name: "an inspected source gets a second name",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| {
            fs::hard_link(tree.pack.join("m.lua"), tree.spare.join("m.lua")).expect("hard link");
        },
        expected: [Refuses(r#""bots/m.lua": multiple hard links are not allowed"#); 2],
    },
    Change {
        name: "an inspected source grows",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| write(&tree.pack, "m.lua", "return 'inside and more'"),
        expected: [Refuses(r#""bots/m.lua": module source changed while reading"#); 2],
    },
    Change {
        name: "an inspected source shrinks",
        when: (Moment::Inspected, "m.lua"),
        change: |tree| write(&tree.pack, "m.lua", ""),
        expected: [Refuses(r#""bots/m.lua": module source changed while reading"#); 2],
    },
    Change {
        name: "a read source is rewritten with as many bytes",
        when: (Moment::Read, "m.lua"),
        change: |tree| {
            write(&tree.pack, "m.lua", OTHER);
            // Not left to the clock of the file system, which may date both versions alike.
            let source = fs::File::open(tree.pack.join("m.lua")).expect("source");
            let epoch = rustix::fs::Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            let times = rustix::fs::Timestamps {
                last_access: epoch,
                last_modification: epoch,
            };
            rustix::fs::futimens(&source, &times).expect("times");
        },
        expected: [Refuses(r#""bots/m.lua": module source changed while reading"#); 2],
    },
    Change {
        name: "a read source gets a second name",
        when: (Moment::Read, "m.lua"),
        change: |tree| {
            fs::hard_link(tree.pack.join("m.lua"), tree.spare.join("m.lua")).expect("hard link");
        },
        expected: [Refuses(r#""bots/m.lua": multiple hard links are not allowed"#); 2],
    },
];

#[test]
fn a_tree_changed_while_it_is_loaded_never_leads_out_of_the_pack() {
    for loader in LOADERS {
        for case in CHANGES {
            let directory = Directory::new();
            let tree = Tree::new(&directory);
            write(&tree.pack, "m.lua", INSIDE);
            write(&tree.pack, "sub/m.lua", INSIDE);
            let (moment, path) = case.when;
            let (change, changed) = (case.change, tree.clone());
            PLANNED.set(Some((moment, path, Box::new(move || change(&changed)))));
            let loaded = (loader.load)(&tree.pack, None, limits(), ENTRIES);
            assert!(
                PLANNED.take().is_none(),
                "{} / {}: the change was not made",
                loader.name,
                case.name
            );
            check(loader, case.name, case.expected[loader.column], loaded);
        }
    }
}

#[test]
fn a_root_is_reached_through_links_but_must_be_a_directory() {
    let directory = Directory::new();
    let tree = Tree::new(&directory);
    write(&tree.pack, "m.lua", INSIDE);
    let at = |name: &str| directory.path().join(name);
    symlink(directory.path(), at("alias")).expect("link");
    symlink(&tree.pack, at("link")).expect("link");
    for loader in LOADERS {
        for (root, expected) in [
            // As `/tmp` and `/var` are on macOS.
            ("alias/pack", Loads(&[("bots/m", INSIDE)])),
            ("link", Loads(&[("bots/m", INSIDE)])),
            (
                "pack/m.lua",
                Refuses(r#""bots/": module root cannot be opened without symbolic links"#),
            ),
            (
                "missing",
                Refuses(r#""bots/": module root cannot be resolved"#),
            ),
        ] {
            let loaded = (loader.load)(&at(root), None, limits(), ENTRIES);
            check(loader, root, expected, loaded);
        }
    }
}

#[test]
fn the_pack_and_the_runtime_root_share_one_entry_limit() {
    let directory = Directory::new();
    let tree = Tree::new(&directory);
    fill(&tree.pack, ENTRIES / 2);
    fill(&tree.spare, ENTRIES / 2);
    for loader in LOADERS {
        let load = || (loader.load)(&tree.pack, Some(&tree.spare), limits(), ENTRIES);
        check(loader, "as many as the limit", Loads(&[]), load());
        write(&tree.spare, "one_more.txt", "");
        check(
            loader,
            "one more",
            Refuses(r#""game/": module directory entry limit exceeded"#),
            load(),
        );
        fs::remove_file(tree.spare.join("one_more.txt")).expect("remove");
    }
}

#[test]
fn a_file_system_mounted_below_the_root_is_refused() {
    // Linux has procfs here, which its loader itself needs; other systems have their devices on a file system of their own.
    let mounted = if cfg!(target_os = "linux") {
        "proc"
    } else {
        "dev"
    };
    for loader in LOADERS {
        let error = (loader.inspect_entry)(Path::new("/"), mounted).expect_err(loader.name);
        assert_eq!(
            error.to_string(),
            format!(r#"module source "bots/{mounted}": mount crossings are not allowed"#),
            "{}",
            loader.name
        );
    }
}

fn rules() -> SourceRules {
    SourceRules {
        namespace: "bots",
        limits: limits(),
    }
}

#[test]
fn a_source_without_a_counted_link_is_read() {
    let directory = Directory::new();
    write(directory.path(), "m.lua", INSIDE);
    let path = directory.path().join("m.lua");
    let file = fs::File::open(&path).expect("source");
    fs::remove_file(&path).expect("remove its only name");
    let mut stat = rustix::fs::fstat(&file).expect("metadata");
    // Not every kernel reports the removal, and some file systems never count links.
    stat.st_nlink = 0;
    let mut bank = ModuleBank::new(limits());
    rules()
        .admit_file(&mut bank, "m.lua", &stat, || Ok(file.into()))
        .expect("a file system that counts no links has no second name to hide");
    assert_eq!(bank.sources()["bots/m"], INSIDE.as_bytes());
}

#[test]
fn a_source_larger_than_the_limit_is_refused_before_it_is_opened() {
    let directory = Directory::new();
    write(directory.path(), "m.lua", &"-".repeat(MODULE_SIZE + 1));
    let stat = rustix::fs::stat(directory.path().join("m.lua")).expect("metadata");
    let error = rules()
        .admit_file(&mut ModuleBank::new(limits()), "m.lua", &stat, || {
            panic!("the source was opened")
        })
        .expect_err("too large");
    assert_eq!(
        error.to_string(),
        r#"module source "bots/m.lua": module source limit exceeded"#
    );
}

#[test]
fn sockets_and_devices_are_named_and_refused() {
    let (socket, _peer) = std::os::unix::net::UnixStream::pair().expect("socket");
    for (stat, reason) in [
        (rustix::fs::fstat(&socket), "socket"),
        (rustix::fs::stat("/dev/null"), "character device"),
    ] {
        let error = rules()
            .entry_kind("m.lua", &stat.expect("metadata"))
            .expect_err(reason);
        assert_eq!(
            error.to_string(),
            format!(r#"module source "bots/m.lua": {reason} sources are not allowed"#)
        );
    }
}

#[test]
fn a_path_longer_than_any_module_name_is_refused() {
    let directory = "d".repeat(200);
    assert!(rules().path(&directory, &"m".repeat(59)).is_ok());
    let error = rules()
        .path(&directory, &"m".repeat(60))
        .expect_err("261 bytes");
    assert!(error.to_string().ends_with("module path limit exceeded"));
}

#[test]
fn an_interrupted_call_is_repeated_a_bounded_number_of_times() {
    let mut interruptions = 8;
    let recovered = uninterrupted(|| match interruptions {
        0 => Ok("done"),
        _ => {
            interruptions -= 1;
            Err(Errno::INTR)
        }
    });
    assert_eq!(recovered, Ok("done"));

    let mut calls = 0;
    let given_up: rustix::io::Result<()> = uninterrupted(|| {
        calls += 1;
        Err(Errno::INTR)
    });
    assert_eq!((given_up, calls), (Err(Errno::INTR), 9));
}
