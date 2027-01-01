//! Pack loader for Unix platforms without `openat2` and procfs, such as macOS.
//!
//! It opens every entry by its name in the directory that is already open, never by a path, so that no directory swapped for
//! a symbolic link leads it out of the pack. Linux can pin an entry before it knows what it is; here an entry is inspected by
//! name, opened by name, and refused if another object took the name in between.

use std::path::Path;

use rustix::fd::OwnedFd;
use rustix::fs::{self, AtFlags, Mode, OFlags, Stat};

use super::source_rules::{EntryKind, Moment, SourceRules, reached, uninterrupted};
use crate::{BindingError, Limits, ModuleBank};

pub(super) fn load(
    pack: &Path,
    runtime: Option<&Path>,
    limits: Limits,
    mut entries_left: usize,
) -> Result<ModuleBank, BindingError> {
    let mut bank = ModuleBank::new(limits);
    Reader::new(pack, "bots", limits)?.walk_root(&mut bank, &mut entries_left)?;
    if let Some(runtime) = runtime {
        Reader::new(runtime, "game", limits)?.walk_root(&mut bank, &mut entries_left)?;
    }
    Ok(bank)
}

pub(super) struct Reader {
    root: OwnedFd,
    root_stat: Stat,
    rules: SourceRules,
}

impl Reader {
    pub(super) fn new(
        root: &Path,
        namespace: &'static str,
        limits: Limits,
    ) -> Result<Self, BindingError> {
        let rules = SourceRules { namespace, limits };
        let resolved = rules.resolve_root(root)?;
        let root = uninterrupted(|| {
            fs::open(
                &resolved,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::empty(),
            )
        })
        .map_err(|_| rules.error("", "module root cannot be opened without symbolic links"))?;
        let root_stat =
            fs::fstat(&root).map_err(|_| rules.error("", "module root metadata cannot be read"))?;
        Ok(Self {
            root,
            root_stat,
            rules,
        })
    }

    fn walk_root(
        &self,
        bank: &mut ModuleBank,
        entries_left: &mut usize,
    ) -> Result<(), BindingError> {
        self.walk(&self.root, "", 0, bank, entries_left)
    }

    fn walk(
        &self,
        directory: &OwnedFd,
        relative: &str,
        depth: usize,
        bank: &mut ModuleBank,
        entries_left: &mut usize,
    ) -> Result<(), BindingError> {
        self.rules.check_depth(relative, depth)?;
        for name in self.rules.names(directory, relative, entries_left)? {
            let path = self.rules.path(relative, &name)?;
            let stat = self.inspect(directory, &name, &path)?;
            reached(Moment::Inspected, &path);
            match self.rules.entry_kind(&path, &stat)? {
                EntryKind::Directory => {
                    let child = open(directory, &name, OFlags::DIRECTORY).map_err(|_| {
                        self.rules.error(&path, "module directory cannot be opened")
                    })?;
                    self.rules.require_same_object(&path, &child, &stat)?;
                    self.walk(&child, &path, depth + 1, bank, entries_left)?;
                }
                EntryKind::File => self.rules.admit_file(bank, &path, &stat, || {
                    open(directory, &name, OFlags::empty())
                        .map_err(|_| self.rules.error(&path, "module source cannot be opened"))
                })?,
            }
        }
        Ok(())
    }

    /// Describes what has this name in the directory, without following a symbolic link and without opening anything.
    fn inspect(&self, directory: &OwnedFd, name: &str, path: &str) -> Result<Stat, BindingError> {
        let stat = fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|error| {
            self.rules.error(
                path,
                match error {
                    rustix::io::Errno::NOENT => "module source no longer exists",
                    _ => "module source cannot be inspected",
                },
            )
        })?;
        if stat.st_dev != self.root_stat.st_dev {
            return Err(self.rules.error(path, "mount crossings are not allowed"));
        }
        Ok(stat)
    }

    #[cfg(test)]
    pub(super) fn inspect_entry(&self, name: &str) -> Result<EntryKind, BindingError> {
        self.rules
            .entry_kind(name, &self.inspect(&self.root, name, name)?)
    }
}

/// Opens an entry that may have been replaced since it was inspected: a symbolic link is not followed, a FIFO does not block
/// the call, and a terminal does not become the controlling one.
fn open(directory: &OwnedFd, name: &str, kind: OFlags) -> rustix::io::Result<OwnedFd> {
    let flags = OFlags::RDONLY
        | OFlags::NOFOLLOW
        | OFlags::NONBLOCK
        | OFlags::NOCTTY
        | OFlags::CLOEXEC
        | kind;
    uninterrupted(|| fs::openat(directory, name, flags, Mode::empty()))
}
