use super::wait_group;
use crate::output_log::{create_log, open_root};
use anyhow::Result;
use panda_core::{Cancel, Emit, Event};
use panda_core::{
    ToolDetails, ToolOutput,
    sdk::{ShellOutcome, ToolFailure},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const TAIL_BYTES: usize = 64 * 1024;
const LIVE_BYTES: usize = 1_100_000;

#[derive(Default)]
struct Capture {
    tail: VecDeque<u8>,
    log: Option<io::Result<(String, File)>>,
    live_bytes: usize,
}

impl Capture {
    fn append(&mut self, bytes: &[u8], root: &File, emit: &mut Emit) {
        let excess = (self.tail.len() + bytes.len()).saturating_sub(TAIL_BYTES);
        if excess > 0 && self.log.is_none() {
            self.log = Some(create_log(root, "shell", |file| {
                let (first, second) = self.tail.as_slices();
                file.write_all(first)?;
                file.write_all(second)
            }));
        }
        if let Some(Ok((_, file))) = &mut self.log
            && let Err(err) = file.write_all(bytes)
        {
            self.log = Some(Err(err));
        }
        self.tail.drain(..excess.min(self.tail.len()));
        self.tail
            .extend(&bytes[bytes.len().saturating_sub(TAIL_BYTES)..]);
        let n = bytes.len().min(LIVE_BYTES - self.live_bytes);
        if n > 0 {
            emit(Event::ToolOutput(
                String::from_utf8_lossy(&bytes[..n]).into_owned(),
            ));
            self.live_bytes += n;
        }
    }

    fn finish(
        mut self,
        status: Result<std::process::ExitStatus>,
        cancelled: bool,
        elapsed: Duration,
    ) -> Result<ToolOutput> {
        let output = String::from_utf8_lossy(self.tail.make_contiguous()).into_owned();
        let truncated = self.log.is_some();
        let (note, full_output_path) = match self.log {
            None => (String::new(), None),
            Some(Ok((path, _))) => (
                format!("\n[Output truncated to the last 64 KiB]\nFull output: {path}"),
                Some(path),
            ),
            Some(Err(e)) => (
                format!("\n[Output truncated; could not save full log: {e}]"),
                None,
            ),
        };
        let outcome = ShellOutcome {
            output,
            exit_code: status.as_ref().ok().and_then(|s| s.code()),
            cancelled,
            truncated,
            elapsed_ms: Some(elapsed.as_millis() as u64),
            full_output_path,
        };
        match status {
            Ok(s) if s.success() => Ok(ToolOutput {
                text: if truncated {
                    format!("command {s}\n{}{note}", outcome.output)
                } else {
                    outcome.output.clone()
                },
                images: vec![],
                details: Some(ToolDetails::Shell { outcome }),
            }),
            Ok(s) => Err(ToolFailure {
                diagnostic: format!("command {s}\n{}{note}", outcome.output),
                details: ToolDetails::Shell { outcome },
            }
            .into()),
            Err(e) if cancelled => Err(ToolFailure {
                diagnostic: format!("{e}\n{}{note}", outcome.output),
                details: ToolDetails::Shell { outcome },
            }
            .into()),
            Err(e) => Err(anyhow::anyhow!("{e}\n{}{note}", outcome.output)),
        }
    }
}

fn drain_buffered(
    mut reader: impl Read,
    buf: &mut [u8],
    capture: &mut Capture,
    root: &File,
    emit: &mut Emit,
) -> io::Result<()> {
    loop {
        match reader.read(buf) {
            Ok(0) => break,
            Ok(n) => capture.append(&buf[..n], root, emit),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

pub(super) fn run(
    mut proc: Command,
    root: &Path,
    timeout: Duration,
    cancel: &Cancel,
    emit: &mut Emit,
) -> Result<ToolOutput> {
    let root = open_root(root)?;
    // A single pipe preserves the order of stdout/stderr writes in the log.
    let (mut reader, writer) = io::pipe()?;
    rustix::io::ioctl_fionbio(&reader, true)?;
    cancel.check()?;
    let started = std::time::Instant::now();
    let child = proc
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()?;
    drop(proc);
    let mut capture = Capture::default();
    let mut buf = [0; 16 * 1024];
    let status = wait_group(child, timeout, cancel, || match reader.read(&mut buf) {
        Ok(n) => {
            capture.append(&buf[..n], &root, emit);
            Ok(n > 0)
        }
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(false)
        }
        Err(err) => Err(err.into()),
    });
    // Include writes made just before exit. Only drain bytes already in the
    // kernel pipe; an inherited descriptor cannot keep this call alive.
    let remaining = rustix::io::ioctl_fionread(&reader)?;
    drain_buffered(reader.take(remaining), &mut buf, &mut capture, &root, emit)?;
    capture.finish(status, cancel.check().is_err(), started.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn capture_matches_the_byte_stream_across_chunk_boundaries(
            pattern in prop::collection::vec(any::<u8>(), 1..128),
            size in (TAIL_BYTES - 1024)..(TAIL_BYTES * 2),
            chunk in 1usize..8192
        ) {
            let dir = tempfile::tempdir()?;
            let root = File::open(dir.path())?;
            let bytes: Vec<_> = pattern.into_iter().cycle().take(size).collect();
            let mut capture = Capture::default();
            for part in bytes.chunks(chunk) {
                capture.append(part, &root, &mut |_| {});
            }
            prop_assert_eq!(capture.tail.make_contiguous(), &bytes[size.saturating_sub(TAIL_BYTES)..]);
            match capture.log {
                Some(log) => {
                    let (path, _) = log?;
                    prop_assert!(size > TAIL_BYTES);
                    prop_assert_eq!(std::fs::read(dir.path().join(path))?, bytes);
                }
                None => {
                    prop_assert!(size <= TAIL_BYTES);
                    prop_assert!(!dir.path().join(".panda").exists());
                }
            }
        }
    }

    #[test]
    fn log_directory_symlink_cannot_redirect_a_write() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        std::os::unix::fs::symlink(outside.path(), root.path().join(".panda"))?;
        assert!(create_log(&File::open(root.path())?, "shell", |_| Ok(())).is_err());
        assert_eq!(outside.path().read_dir()?.count(), 0);
        Ok(())
    }

    struct ScriptedReader(VecDeque<io::Result<&'static [u8]>>);

    impl Read for ScriptedReader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some(Ok(chunk)) => {
                    let n = chunk.len().min(out.len());
                    out[..n].copy_from_slice(&chunk[..n]);
                    Ok(n)
                }
                Some(Err(err)) => Err(err),
            }
        }
    }

    #[test]
    fn drain_buffered_retries_eintr_and_stops_on_would_block() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = File::open(dir.path())?;
        let reader = ScriptedReader(VecDeque::from([
            Err(io::Error::from(io::ErrorKind::Interrupted)),
            Ok(b"hello ".as_slice()),
            Err(io::Error::from(io::ErrorKind::Interrupted)),
            Ok(b"world".as_slice()),
            Err(io::Error::from(io::ErrorKind::WouldBlock)),
            Ok(b"unreachable".as_slice()),
        ]));
        let mut capture = Capture::default();
        let mut buf = [0; 64];
        drain_buffered(reader, &mut buf, &mut capture, &root, &mut |_| {})?;
        assert_eq!(capture.tail.make_contiguous(), b"hello world");
        Ok(())
    }

    #[test]
    fn drain_buffered_propagates_other_io_errors() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = File::open(dir.path())?;
        let reader = ScriptedReader(VecDeque::from([
            Ok(b"partial".as_slice()),
            Err(io::Error::from(io::ErrorKind::Other)),
        ]));
        let mut capture = Capture::default();
        let mut buf = [0; 64];
        let err = drain_buffered(reader, &mut buf, &mut capture, &root, &mut |_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert_eq!(capture.tail.make_contiguous(), b"partial");
        Ok(())
    }
}
