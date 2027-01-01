//! What both directory loaders hold a pack to, and how they read a source once it is open.
//!
//! The loaders differ in how they reach a file: `files` pins every entry with `openat2` and reopens it through procfs,
//! `portable_files` goes from one open directory to the next.

use std::path::{Path, PathBuf};

use rustix::fd::OwnedFd;
use rustix::fs::{self, Dir, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use crate::engine::ModuleNameError;
use crate::{BindingError, Limits, ModuleBank, ModuleName};

#[cfg(test)]
pub(super) use super::loader_tests::reached;

/// The most entries that the directories of a pack and of its runtime root hold together.
pub(super) const MAX_ENTRIES: usize = 16384;
const MAX_INTERRUPTS: usize = 8;

/// A moment between two looks at the tree, when another process may have changed it. The tests change it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moment {
    /// A directory was listed. Its entries are inspected next.
    Listed,
    /// An entry was inspected. It is opened next.
    Inspected,
    /// A source was read. It is compared with what was inspected next.
    Read,
}

#[cfg(not(test))]
pub(super) fn reached(_: Moment, _: &str) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryKind {
    Directory,
    File,
}

pub(super) struct SourceRules {
    pub namespace: &'static str,
    pub limits: Limits,
}

impl SourceRules {
    /// Names the source by its logical path: no diagnostic tells where the pack is installed.
    pub fn error(&self, relative: &str, reason: impl Into<String>) -> BindingError {
        BindingError::Source {
            path: format!("{}/{relative}", self.namespace),
            reason: reason.into(),
        }
    }

    /// The root may be reached through symbolic links, as `/tmp` is on macOS; what is below it may not.
    pub fn resolve_root(&self, root: &Path) -> Result<PathBuf, BindingError> {
        std::fs::canonicalize(root).map_err(|_| self.error("", "module root cannot be resolved"))
    }

    pub fn check_depth(&self, relative: &str, depth: usize) -> Result<(), BindingError> {
        if depth > ModuleName::MAX_COMPONENTS {
            return Err(self.error(relative, "module directory depth limit exceeded"));
        }
        Ok(())
    }

    /// The names in an open directory that may belong to sources, sorted, so that no file system decides which of several
    /// errors is reported. Every entry counts towards the limit, whether its name is among them or not.
    pub fn names(
        &self,
        directory: &OwnedFd,
        relative: &str,
        entries_left: &mut usize,
    ) -> Result<Vec<String>, BindingError> {
        // Listing takes a descriptor of its own: it moves the position, and `directory` may be open as a mere path.
        let listed = uninterrupted(|| {
            fs::openat(
                directory,
                ".",
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::empty(),
            )
        })
        .map_err(|_| self.error(relative, "module directory cannot be opened"))?;
        let entries = Dir::new(listed)
            .map_err(|_| self.error(relative, "module directory cannot be read"))?;
        let mut names = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|_| self.error(relative, "directory entry cannot be read"))?;
            let name = entry.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            *entries_left = entries_left
                .checked_sub(1)
                .ok_or_else(|| self.error(relative, "module directory entry limit exceeded"))?;
            if let Ok(name) = name.to_str()
                && !name.starts_with('.')
            {
                names.push(name.to_owned());
            }
        }
        names.sort_unstable();
        reached(Moment::Listed, relative);
        Ok(names)
    }

    pub fn path(&self, relative: &str, name: &str) -> Result<String, BindingError> {
        let path = if relative.is_empty() {
            name.to_owned()
        } else {
            format!("{relative}/{name}")
        };
        if path.len() > ModuleName::MAX_LENGTH + ".lua".len() {
            return Err(self.error(&path, "module path limit exceeded"));
        }
        Ok(path)
    }

    pub fn entry_kind(&self, relative: &str, stat: &Stat) -> Result<EntryKind, BindingError> {
        let refusal = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => return Ok(EntryKind::Directory),
            FileType::RegularFile => return Ok(EntryKind::File),
            FileType::Symlink => "symbolic links are not allowed",
            FileType::Fifo => "FIFO sources are not allowed",
            FileType::CharacterDevice => "character device sources are not allowed",
            FileType::BlockDevice => "block device sources are not allowed",
            FileType::Socket => "socket sources are not allowed",
            _ => "unsupported module source kind",
        };
        Err(self.error(relative, refusal))
    }

    /// Admits the regular file that `before` describes, if its name is a module's. `open` opens that file for reading.
    pub fn admit_file(
        &self,
        bank: &mut ModuleBank,
        path: &str,
        before: &Stat,
        open: impl FnOnce() -> Result<OwnedFd, BindingError>,
    ) -> Result<(), BindingError> {
        let Some(module) = path.strip_suffix(".lua") else {
            return Ok(());
        };
        let name = match module.parse::<ModuleName>() {
            Ok(name) => name,
            Err(ModuleNameError::Device) => {
                let error = self.error(path, "invalid module name");
                tracing::warn!(%error, "skipping module with reserved device name");
                return Ok(());
            }
            Err(_) => return Err(self.error(path, "invalid module name")),
        };
        self.require_single_link(path, before)?;
        let size = usize::try_from(before.st_size)
            .map_err(|_| self.error(path, "module source size cannot be represented"))?;
        if size > self.limits.module_size {
            return Err(self.error(path, "module source limit exceeded"));
        }
        let source = self.read(path, &open()?, before, size)?;
        bank.insert_file(self.namespace, &name, &source)
            .map_err(|error| self.error(path, error.to_string()))
    }

    /// Reads a source that must stay the object that `before` describes, unchanged, until its last byte is read.
    fn read(
        &self,
        path: &str,
        file: &OwnedFd,
        before: &Stat,
        size: usize,
    ) -> Result<Vec<u8>, BindingError> {
        let opened = self.require_same_object(path, file, before)?;
        self.require_single_link(path, &opened)?;
        let limit = size
            .checked_add(1)
            .ok_or_else(|| self.error(path, "module source limit exceeded"))?;
        let source =
            read_bounded(file, limit).map_err(|_| self.error(path, "module source read failed"))?;
        reached(Moment::Read, path);
        let after =
            fs::fstat(file).map_err(|_| self.error(path, "read source metadata cannot be read"))?;
        self.require_single_link(path, &after)?;
        if source.len() != size || !unchanged(before, &after) {
            return Err(self.error(path, "module source changed while reading"));
        }
        Ok(source)
    }

    /// What was opened must be what was inspected, not something that took its name in between.
    pub fn require_same_object(
        &self,
        path: &str,
        opened: &OwnedFd,
        before: &Stat,
    ) -> Result<Stat, BindingError> {
        let now = fs::fstat(opened)
            .map_err(|_| self.error(path, "opened source metadata cannot be read"))?;
        if !same_object(before, &now)
            || FileType::from_raw_mode(before.st_mode) != FileType::from_raw_mode(now.st_mode)
        {
            return Err(self.error(path, "module source identity or kind changed"));
        }
        Ok(now)
    }

    /// Another name may be outside the pack. File systems that count no links report none, which is not a second name.
    fn require_single_link(&self, path: &str, stat: &Stat) -> Result<(), BindingError> {
        if stat.st_nlink > 1 {
            return Err(self.error(path, "multiple hard links are not allowed"));
        }
        Ok(())
    }
}

fn same_object(a: &Stat, b: &Stat) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

fn unchanged(a: &Stat, b: &Stat) -> bool {
    same_object(a, b)
        && a.st_size == b.st_size
        && a.st_mtime == b.st_mtime
        && a.st_mtime_nsec == b.st_mtime_nsec
        && a.st_ctime == b.st_ctime
        && a.st_ctime_nsec == b.st_ctime_nsec
}

fn read_bounded(file: &OwnedFd, limit: usize) -> rustix::io::Result<Vec<u8>> {
    let mut source = Vec::with_capacity(limit);
    let mut buffer = [0u8; 8192];
    while source.len() < limit {
        let wanted = buffer.len().min(limit - source.len());
        match uninterrupted(|| rustix::io::read(file, &mut buffer[..wanted]))? {
            0 => break,
            count => source.extend_from_slice(&buffer[..count]),
        }
    }
    Ok(source)
}

/// Repeats a system call that a signal interrupted, a bounded number of times.
pub(super) fn uninterrupted<T>(
    mut call: impl FnMut() -> rustix::io::Result<T>,
) -> rustix::io::Result<T> {
    for _ in 0..MAX_INTERRUPTS {
        match call() {
            Err(Errno::INTR) => {}
            result => return result,
        }
    }
    call()
}
