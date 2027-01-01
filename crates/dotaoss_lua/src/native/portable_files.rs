//! Pack loader for Unix platforms without `openat2` and procfs, such as macOS.
//!
//! It refuses the same sources as the Linux loader, but checks paths instead of pinned descriptors for directories: a
//! process that swaps a directory for a symbolic link during loading can redirect it. Load only packs that no untrusted
//! process can modify.

use std::fs::{DirEntry, FileType, Metadata, OpenOptions};
use std::io::Read as _;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use crate::engine::ModuleNameError;
use crate::{BindingError, Limits, ModuleBank, ModuleName};

const MAX_ENTRIES: usize = 16384;

pub(super) fn load(
    pack: &Path,
    runtime: Option<&Path>,
    limits: Limits,
) -> Result<ModuleBank, BindingError> {
    let mut bank = ModuleBank::new(limits);
    let mut entries = 0;
    Reader::new(pack, "bots", limits)?.walk("", 0, &mut bank, &mut entries)?;
    if let Some(runtime) = runtime {
        Reader::new(runtime, "game", limits)?.walk("", 0, &mut bank, &mut entries)?;
    }
    Ok(bank)
}

struct Reader {
    root: PathBuf,
    limits: Limits,
    namespace: &'static str,
}

impl Reader {
    fn new(root: &Path, namespace: &'static str, limits: Limits) -> Result<Self, BindingError> {
        let mut reader = Self {
            root: PathBuf::new(),
            limits,
            namespace,
        };
        reader.root = std::fs::canonicalize(root)
            .map_err(|_| reader.error("", "module root cannot be resolved"))?;
        Ok(reader)
    }

    fn error(&self, relative: &str, reason: impl Into<String>) -> BindingError {
        BindingError::Source {
            path: format!("{}/{relative}", self.namespace),
            reason: reason.into(),
        }
    }

    fn walk(
        &self,
        relative: &str,
        depth: usize,
        bank: &mut ModuleBank,
        entries: &mut usize,
    ) -> Result<(), BindingError> {
        if depth > ModuleName::MAX_COMPONENTS {
            return Err(self.error(relative, "module directory depth limit exceeded"));
        }
        let remaining = MAX_ENTRIES - *entries;
        let mut children = std::fs::read_dir(self.root.join(relative))
            .map_err(|_| self.error(relative, "module directory cannot be opened"))?
            .take(remaining + 1)
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|_| self.error(relative, "directory entry cannot be read"))?;
        if children.len() > remaining {
            return Err(self.error(relative, "module directory entry limit exceeded"));
        }
        *entries += children.len();
        children.sort_by_key(DirEntry::file_name);
        for child in children {
            let name = child.file_name();
            let Some(name) = name.to_str().filter(|name| !name.starts_with('.')) else {
                continue;
            };
            let path = if relative.is_empty() {
                name.to_owned()
            } else {
                format!("{relative}/{name}")
            };
            if path.len() > ModuleName::MAX_LENGTH + 4 {
                return Err(self.error(&path, "module path limit exceeded"));
            }
            let metadata = std::fs::symlink_metadata(child.path())
                .map_err(|_| self.error(&path, "module source metadata cannot be read"))?;
            if let Some(reason) = refusal(metadata.file_type()) {
                return Err(self.error(&path, reason));
            }
            if metadata.is_dir() {
                self.walk(&path, depth + 1, bank, entries)?;
            } else if let Some(module) = path.strip_suffix(".lua") {
                self.admit_file(bank, &path, module, &metadata)?;
            }
        }
        Ok(())
    }

    fn admit_file(
        &self,
        bank: &mut ModuleBank,
        path: &str,
        module: &str,
        metadata: &Metadata,
    ) -> Result<(), BindingError> {
        let name = match module.parse::<ModuleName>() {
            Ok(name) => name,
            Err(ModuleNameError::Device) => {
                let error = self.error(path, "invalid module name");
                tracing::warn!(%error, "skipping module with reserved device name");
                return Ok(());
            }
            Err(_) => return Err(self.error(path, "invalid module name")),
        };
        let source = self.read_regular(path, metadata)?;
        bank.insert_file(self.namespace, &name, &source)
            .map_err(|error| self.error(path, error.to_string()))
    }

    fn read_regular(&self, relative: &str, before: &Metadata) -> Result<Vec<u8>, BindingError> {
        if before.nlink() > 1 {
            return Err(self.error(relative, "multiple hard links are not allowed"));
        }
        if before.len() > self.limits.module_size as u64 {
            return Err(self.error(relative, "module source limit exceeded"));
        }
        // A FIFO or link swapped in after the checks above neither blocks the open nor is followed.
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(self.root.join(relative))
            .map_err(|_| self.error(relative, "module source cannot be opened"))?;
        let unchanged = |file: &std::fs::File| {
            file.metadata().is_ok_and(|now| {
                now.is_file() && now.nlink() == 1 && identity(&now) == identity(before)
            })
        };
        if !unchanged(&file) {
            return Err(self.error(relative, "module source identity or kind changed"));
        }
        let mut source = Vec::new();
        (&file)
            .take(before.len() + 1)
            .read_to_end(&mut source)
            .map_err(|_| self.error(relative, "module source read failed"))?;
        if source.len() as u64 != before.len() || !unchanged(&file) {
            return Err(self.error(relative, "module source changed while reading"));
        }
        Ok(source)
    }
}

fn refusal(kind: FileType) -> Option<&'static str> {
    if kind.is_dir() || kind.is_file() {
        None
    } else if kind.is_symlink() {
        Some("symbolic links are not allowed")
    } else if kind.is_fifo() {
        Some("FIFO sources are not allowed")
    } else if kind.is_char_device() {
        Some("character device sources are not allowed")
    } else if kind.is_block_device() {
        Some("block device sources are not allowed")
    } else if kind.is_socket() {
        Some("socket sources are not allowed")
    } else {
        Some("unsupported module source kind")
    }
}

fn identity(metadata: &Metadata) -> (u64, u64, u64, i64, i64, i64, i64) {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}
