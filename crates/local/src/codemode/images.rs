use super::{MAX_CALLS, MAX_IMAGE_URL_BYTES};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use panda_core::ImagePosition;
use std::{fs::File, io::Write};

struct Entry {
    url: String,
    ext: &'static str,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Selected {
    entries: Vec<Entry>,
    bytes: usize,
}

fn contents(url: &str) -> Result<(&'static str, Vec<u8>)> {
    let (mime, data) = url
        .strip_prefix("data:")
        .and_then(|v| v.split_once(";base64,"))
        .context("expected a local image data URL")?;
    let bytes = STANDARD.decode(data).context("invalid image base64")?;
    ensure!(
        bytes.len() <= crate::files::MAX_IMAGE_BYTES,
        "image exceeds 8 MiB"
    );
    let detected = panda_coding::image_mime_type(&bytes)
        .filter(|&detected| detected == mime)
        .context("unsupported image or MIME mismatch")?;
    Ok((detected, bytes))
}

impl Selected {
    pub fn push(&mut self, url: String) -> Result<()> {
        ensure!(
            self.bytes + url.len() <= MAX_IMAGE_URL_BYTES && self.entries.len() < MAX_CALLS,
            "Codemode image budget exceeded"
        );
        let (mime, bytes) = contents(&url)?;
        let ext = mime
            .strip_prefix("image/")
            .context("unsupported image or MIME mismatch")?;
        self.bytes += url.len();
        self.entries.push(Entry { url, ext, bytes });
        Ok(())
    }

    pub fn finish(
        self,
        root: &File,
        automatic: Vec<String>,
        offsets: &[usize],
        preview: &super::Preview,
    ) -> Result<(Vec<String>, Vec<ImagePosition>)> {
        ensure!(
            offsets.len() == self.entries.len(),
            "invalid image output positions"
        );
        if self.entries.is_empty() {
            return Ok((automatic, vec![]));
        }
        let mut urls = Vec::with_capacity(self.entries.len());
        let mut positions = Vec::with_capacity(self.entries.len());
        for (entry, &offset) in self.entries.into_iter().zip(offsets) {
            let (label, _) =
                crate::output_log::create_artifact(root, "codemode", entry.ext, |f| {
                    f.write_all(&entry.bytes)
                })?;
            urls.push(entry.url);
            positions.push(ImagePosition {
                offset: preview.offset(offset),
                label,
            });
        }
        Ok((urls, positions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aggregate_emitted_image_budget_is_independent_of_read_count() {
        let mut bytes = vec![0; 5 * 1024 * 1024];
        bytes[..6].copy_from_slice(b"GIF89a");
        let url = format!("data:image/gif;base64,{}", STANDARD.encode(&bytes));
        let mut selected = Selected::default();
        selected.push(url.clone()).unwrap();
        assert!(
            selected
                .push(url)
                .unwrap_err()
                .to_string()
                .contains("budget")
        );
        assert_eq!(selected.entries.len(), 1);
    }

    #[test]
    fn finish_writes_cached_decoded_bytes_without_redecoding() {
        let dir = tempfile::tempdir().unwrap();
        let root = File::open(dir.path()).unwrap();
        let mut bytes = vec![0u8; 32];
        bytes[..6].copy_from_slice(b"GIF89a");
        let url = format!("data:image/gif;base64,{}", STANDARD.encode(&bytes));
        let mut selected = Selected::default();
        selected.push(url.clone()).unwrap();
        assert_eq!(selected.entries[0].ext, "gif");
        assert_eq!(selected.entries[0].bytes, bytes);

        let preview = super::super::Preview {
            text: "hello".into(),
            omitted: None,
        };
        let (urls, positions) = selected
            .finish(&root, vec!["unused".into()], &[5], &preview)
            .unwrap();
        assert_eq!(urls, vec![url]);
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0].offset, 5);
        assert!(positions[0].label.ends_with(".gif"));
        assert_eq!(
            std::fs::read(dir.path().join(&positions[0].label)).unwrap(),
            bytes
        );
    }
}
