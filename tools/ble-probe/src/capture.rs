//! Capture files: `ble-<timestamp>.jsonl` under a capture directory.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};

/// Append-only writer for one scan capture.
pub struct CaptureWriter {
    path: PathBuf,
    file: BufWriter<File>,
}

impl CaptureWriter {
    /// Opens (creating if needed) the capture for `at` inside `dir`.
    pub fn create(dir: &Path, at: DateTime<Utc>) -> Result<Self> {
        fs::create_dir_all(dir)
            .with_context(|| format!("failed to create capture directory {}", dir.display()))?;
        let path = dir.join(format!("ble-{}.jsonl", at.format("%Y%m%dT%H%M%SZ")));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("failed to open capture {}", path.display()))?;
        Ok(Self {
            path,
            file: BufWriter::new(file),
        })
    }

    /// The file this writer appends to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one JSON line and flushes it, so a killed scan keeps what it already saw.
    pub fn append_line(&mut self, line: &str) -> Result<()> {
        writeln!(self.file, "{line}")
            .with_context(|| format!("failed to write capture {}", self.path.display()))?;
        self.file
            .flush()
            .with_context(|| format!("failed to flush capture {}", self.path.display()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ble-probe-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn names_the_capture_after_the_utc_start_time() {
        let dir = temp_dir("name");
        let at = DateTime::from_timestamp(1_767_225_600, 0).unwrap();

        let writer = CaptureWriter::create(&dir, at).unwrap();
        let name = writer.path().file_name().unwrap().to_str().unwrap();

        assert_eq!(name, "ble-20260101T000000Z.jsonl");
        assert_eq!(writer.path().parent(), Some(dir.as_path()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn appends_lines_that_survive_the_writer() {
        let dir = temp_dir("append");
        let at = DateTime::from_timestamp(1_767_225_600, 0).unwrap();

        {
            let mut writer = CaptureWriter::create(&dir, at).unwrap();
            writer.append_line("{\"n\":1}").unwrap();
            writer.append_line("{\"n\":2}").unwrap();
        }
        // A second run started within the same second keeps writing to the same file.
        {
            let mut writer = CaptureWriter::create(&dir, at).unwrap();
            writer.append_line("{\"n\":3}").unwrap();
        }

        let contents = fs::read_to_string(dir.join("ble-20260101T000000Z.jsonl")).unwrap();
        assert_eq!(contents, "{\"n\":1}\n{\"n\":2}\n{\"n\":3}\n");
        fs::remove_dir_all(dir).unwrap();
    }
}
