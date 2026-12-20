//! Atomic file and replay outputs that replace their destination only after every write succeeds.
use std::{
    fs::{File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use dotaoss_replay::writer::ReplayWriter;

static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(0);

/// A temporary output file renamed onto its destination only on [`Self::commit`].
///
/// Dropping without committing removes the temporary file and leaves any existing destination
/// untouched.
pub struct AtomicOutput {
    temporary: PathBuf,
    destination: PathBuf,
    file: Option<BufWriter<File>>,
}

impl AtomicOutput {
    pub fn create(destination: &Path) -> io::Result<Self> {
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let temporary = parent.join(format!(
            ".dotaoss-output-{}-{}",
            std::process::id(),
            NEXT_OUTPUT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        Ok(Self {
            temporary,
            destination: destination.to_owned(),
            file: Some(BufWriter::new(file)),
        })
    }

    fn take_file(&mut self) -> io::Result<File> {
        let writer = self
            .file
            .take()
            .ok_or_else(|| io::Error::other("atomic output file already taken"))?;
        writer.into_inner().map_err(io::IntoInnerError::into_error)
    }

    pub fn commit(mut self) -> io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            file.flush()?;
        }
        drop(self.file.take());
        let result = std::fs::rename(&self.temporary, &self.destination);
        if result.is_ok() {
            self.temporary.clear();
        }
        result
    }

    pub fn write_atomic(
        path: &Path,
        write: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut output = Self::create(path)?;
        write(&mut output)?;
        output.commit()
    }
}

/// An atomic replay destination paired with its [`ReplayWriter`].
///
/// The destination can only be published through [`Self::commit`], which consumes and finishes the
/// writer first so an unfinished or truncated stream can never replace the target file.
pub struct ReplayOutput(AtomicOutput);

impl ReplayOutput {
    pub fn create(
        destination: &Path,
        max_bytes: Option<u64>,
        trailer: bool,
        keyframes: bool,
    ) -> io::Result<(Self, ReplayWriter)> {
        let mut output = AtomicOutput::create(destination)?;
        let file = output.take_file()?;
        let writer = ReplayWriter::from_file(file, max_bytes, trailer, keyframes)?;
        Ok((Self(output), writer))
    }

    /// Finishes `writer` and atomically publishes the file when `publish` is true and no records
    /// were truncated. On failure or when `publish` is false, the temporary file is removed and
    /// any existing destination file is left untouched.
    pub fn commit(self, writer: ReplayWriter, publish: bool) -> io::Result<()> {
        let finished = writer.finish_checked();
        if !publish {
            return Ok(());
        }
        if let Err(cause) = finished {
            return Err(io::Error::other(format!(
                "recording failed ({cause}); recording was not published"
            )));
        }
        self.0.commit()
    }
}

impl Write for AtomicOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("atomic output file is closed"))?
            .write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("atomic output file is closed"))?
            .flush()
    }
}

impl Drop for AtomicOutput {
    fn drop(&mut self) {
        drop(self.file.take());
        if self.temporary.as_os_str().is_empty() {
            return;
        }
        if let Err(err) = std::fs::remove_file(&self.temporary)
            && err.kind() != io::ErrorKind::NotFound
        {
            #[cfg(all(feature = "cli", not(target_arch = "wasm32")))]
            tracing::warn!(
                path = %self.temporary.display(),
                error = %err,
                "failed to remove temporary output file"
            );
            #[cfg(not(all(feature = "cli", not(target_arch = "wasm32"))))]
            let _ = err;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_write_preserves_destination_and_leaves_no_partial_output() {
        let root = std::env::temp_dir().join(format!("atomic-output-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("summary.json");
        std::fs::write(&path, b"previous").unwrap();
        let result = AtomicOutput::write_atomic(&path, |writer| {
            writer.write_all(b"partial")?;
            Err(io::Error::other("injected write failure"))
        });
        assert_eq!(result.unwrap_err().to_string(), "injected write failure");
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn recording_replaces_the_symlink_without_following_it() {
        let root = std::env::temp_dir().join(format!("atomic-link-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let victim = root.join("victim");
        let path = root.join("recording");
        std::fs::write(&victim, b"unchanged").unwrap();
        std::os::unix::fs::symlink(&victim, &path).unwrap();
        AtomicOutput::write_atomic(&path, |writer| writer.write_all(b"recording")).unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"unchanged");
        assert_eq!(std::fs::read(&path).unwrap(), b"recording");
        assert!(!path.is_symlink());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(victim).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn capped_replay_output_leaves_destination_untouched_and_removes_temporary() {
        let root = std::env::temp_dir().join(format!("replay-output-cap-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("match.drp");
        std::fs::write(&path, b"previous-replay").unwrap();

        let (output, mut writer) = ReplayOutput::create(&path, Some(48), false, false).unwrap();
        let ping = dotaoss_proto::ReplayRecord::Msg(dotaoss_proto::ServerMsg::Ping);
        for _ in 0..32 {
            writer.record(&ping);
        }
        let err = output
            .commit(writer, true)
            .expect_err("capped recording must not publish");
        assert!(
            err.to_string().contains("size cap"),
            "underlying cap cause must be preserved: {err}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"previous-replay");
        assert_eq!(
            std::fs::read_dir(&root).unwrap().count(),
            1,
            "temporary file must be cleaned up on cap failure"
        );

        let (output, mut writer) = ReplayOutput::create(&path, None, false, false).unwrap();
        writer.record(&ping);
        output.commit(writer, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"previous-replay");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);

        let (output, mut writer) = ReplayOutput::create(&path, None, false, false).unwrap();
        writer.record(&ping);
        output.commit(writer, true).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&dotaoss_proto::encode_preamble(
            dotaoss_proto::REPLAY_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        )));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
