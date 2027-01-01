use std::os::fd::AsRawFd;
use std::path::Path;

use rustix::fd::OwnedFd;
use rustix::fs::{self, Mode, OFlags, ResolveFlags};

use super::source_rules::{EntryKind, Moment, SourceRules, reached};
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
    proc: OwnedFd,
    rules: SourceRules,
}

impl Reader {
    pub(super) fn new(
        root: &Path,
        namespace: &'static str,
        limits: Limits,
    ) -> Result<Self, BindingError> {
        let rules = SourceRules { namespace, limits };
        let root = fs::openat2(
            fs::CWD,
            rules.resolve_root(root)?,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
        )
        .map_err(|_| rules.error("", "module root cannot be opened without symbolic links"))?;
        let proc = fs::open(
            "/proc/self/fd",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map_err(|_| rules.error("", "trusted descriptor directory cannot be opened"))?;
        if fs::fstatfs(&proc)
            .map_err(|_| rules.error("", "descriptor filesystem metadata cannot be read"))?
            .f_type
            != fs::PROC_SUPER_MAGIC
        {
            return Err(rules.error("", "descriptor directory is not procfs"));
        }
        Ok(Self { root, proc, rules })
    }

    fn walk_root(
        &self,
        bank: &mut ModuleBank,
        entries_left: &mut usize,
    ) -> Result<(), BindingError> {
        self.walk(&self.root, "", 0, bank, entries_left)
    }

    fn pin(&self, relative: &str) -> Result<OwnedFd, BindingError> {
        // O_PATH classifies without invoking a device's open operation. No descendant mount or symlink is crossed.
        fs::openat2(
            &self.root,
            relative,
            OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_XDEV,
        )
        .map_err(|error| {
            self.rules.error(
                relative,
                match error {
                    rustix::io::Errno::LOOP => "symbolic links are not allowed",
                    rustix::io::Errno::XDEV => "mount crossings are not allowed",
                    rustix::io::Errno::NOENT => "module source no longer exists",
                    _ => "module source cannot be inspected",
                },
            )
        })
    }

    fn walk(
        &self,
        pinned: &OwnedFd,
        relative: &str,
        depth: usize,
        bank: &mut ModuleBank,
        entries_left: &mut usize,
    ) -> Result<(), BindingError> {
        self.rules.check_depth(relative, depth)?;
        for name in self.rules.names(pinned, relative, entries_left)? {
            let path = self.rules.path(relative, &name)?;
            let pinned = self.pin(&path)?;
            let stat = fs::fstat(&pinned).map_err(|_| {
                self.rules
                    .error(&path, "module source metadata cannot be read")
            })?;
            reached(Moment::Inspected, &path);
            match self.rules.entry_kind(&path, &stat)? {
                EntryKind::Directory => self.walk(&pinned, &path, depth + 1, bank, entries_left)?,
                EntryKind::File => self
                    .rules
                    .admit_file(bank, &path, &stat, || self.reopen(&path, &pinned))?,
            }
        }
        Ok(())
    }

    /// Reopens the pinned inode, never its replaceable source name. The O_PATH descriptor stays alive throughout.
    fn reopen(&self, relative: &str, pinned: &OwnedFd) -> Result<OwnedFd, BindingError> {
        fs::openat(
            &self.proc,
            pinned.as_raw_fd().to_string(),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
        )
        .map_err(|_| {
            self.rules
                .error(relative, "pinned module source cannot be reopened")
        })
    }

    #[cfg(test)]
    pub(super) fn inspect_entry(&self, name: &str) -> Result<EntryKind, BindingError> {
        let stat = fs::fstat(self.pin(name)?).expect("pinned metadata");
        self.rules.entry_kind(name, &stat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_named_and_rejected_using_only_pinned_metadata() {
        let reader = Reader::new(Path::new("/dev"), "bots", Limits::DEFAULT)
            .expect("device directory metadata");
        let pinned = fs::open(
            "/dev/null",
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("O_PATH device metadata");
        let stat = fs::fstat(&pinned).expect("device metadata");
        let error = reader
            .rules
            .entry_kind("null", &stat)
            .expect_err("devices never reach a readable open");
        assert_eq!(
            error.to_string(),
            r#"module source "bots/null": character device sources are not allowed"#
        );
    }
}
