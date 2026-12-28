//! Naming, recovery and publication of pending takes.

use super::{repair_wav_header, RecorderError, WavHeader};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_RECORDING_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredRecording {
    pub path: PathBuf,
    pub header: WavHeader,
    pub modified: Option<SystemTime>,
}

/// Scan a pending directory and repair every recoverable .wav.part file.
/// Invalid files are ignored and left in place for an explicit decision.
pub fn scan_pending_recordings(
    directory: impl AsRef<Path>,
) -> Result<Vec<RecoveredRecording>, RecorderError> {
    let directory = directory.as_ref();
    let mut recovered = Vec::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(recovered),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_none_or(|name| !name.ends_with(".wav.part"))
        {
            continue;
        }
        let Ok(header) = repair_wav_header(&path) else {
            continue;
        };
        let modified = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok());
        recovered.push(RecoveredRecording {
            path,
            header,
            modified,
        });
    }
    recovered.sort_by_key(|entry| std::cmp::Reverse(entry.modified));
    Ok(recovered)
}

pub fn pending_recording_dir(directory: impl AsRef<Path>) -> PathBuf {
    directory.as_ref().join("pending")
}

pub(super) fn recording_id() -> String {
    let sequence = NEXT_RECORDING_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{nanos:016x}-{sequence:08x}")
}

/// Pick a path without overwriting an existing file. extension may contain a
/// compound suffix such as wav.part.
pub fn unique_recording_path(
    directory: impl AsRef<Path>,
    stem: &str,
    extension: &str,
) -> Result<PathBuf, RecorderError> {
    let directory = directory.as_ref();
    if stem.trim().is_empty() || extension.trim().is_empty() {
        return Err(RecorderError::InvalidPath("recording name is empty".into()));
    }
    fs::create_dir_all(directory)?;
    for suffix in 0_u32..=u32::MAX {
        let name = if suffix == 0 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({suffix}).{extension}")
        };
        let path = directory.join(name);
        if !path.exists() {
            return Ok(path);
        }
    }
    Err(RecorderError::InvalidPath(
        "could not find a unique recording name".into(),
    ))
}

/// Render {date}/{time} and strip characters invalid on Windows or unsafe as
/// a path component.
pub fn render_recording_filename(template: &str, time: SystemTime) -> String {
    let date_time = utc_names(
        time.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    );
    let rendered = template
        .replace("{date}", &date_time.0)
        .replace("{time}", &date_time.1);
    let safe: String = rendered
        .chars()
        .map(|character| match character {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' | '/' | '\\' => '-',
            character if character.is_control() => '-',
            character => character,
        })
        .collect();
    let safe = safe.trim().trim_matches('.').to_owned();
    if safe.is_empty() {
        "Recording".into()
    } else {
        safe
    }
}

pub fn default_recording_filename(time: SystemTime) -> String {
    render_recording_filename("Recording {date} {time}", time)
}

// Compact Gregorian conversion from Unix days, avoiding a date/time
// dependency for filename generation.
fn utc_names(seconds: u64) -> (String, String) {
    let days = seconds / 86_400;
    let day_seconds = seconds % 86_400;
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!("{hour:02}-{minute:02}-{second:02}"),
    )
}

fn prepare_destination<'a>(
    source: &Path,
    destination: &'a Path,
) -> Result<&'a Path, RecorderError> {
    if source == destination {
        return Err(RecorderError::InvalidPath(
            "recording source and destination are identical".into(),
        ));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| RecorderError::InvalidPath("destination has no parent".into()))?;
    fs::create_dir_all(parent)?;
    Ok(parent)
}

/// Copy a recording to a new file, keeping the pending source intact.
pub fn copy_recording_preserving_source(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<(), RecorderError> {
    let source = source.as_ref();
    let destination = destination.as_ref();
    prepare_destination(source, destination)?;
    let mut input = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    if let Err(error) = io::copy(&mut input, &mut output).and_then(|_| output.flush()) {
        drop(output);
        let _ = fs::remove_file(destination);
        return Err(error.into());
    }
    Ok(())
}

/// Replace a user-selected recording destination without touching the source
/// until the replacement is complete. The payload is copied to a sibling
/// temporary file, flushed to the filesystem, and then renamed into place.
/// Keeping the temporary beside the destination also keeps the replacement on
/// one filesystem, which makes the final rename atomic on Unix.
pub fn replace_recording_preserving_source(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<(), RecorderError> {
    let source = source.as_ref();
    let destination = destination.as_ref();
    let parent = prepare_destination(source, destination)?;
    let (temporary, mut output) = temporary_destination_file(parent, destination)?;
    let result: io::Result<()> = (|| {
        let mut input = File::open(source)?;
        io::copy(&mut input, &mut output)?;
        output.flush()?;
        output.sync_all()?;
        Ok(())
    })();
    drop(output);
    if let Err(error) = result.and_then(|_| replace_destination(&temporary, destination)) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

fn temporary_destination_file(
    parent: &Path,
    destination: &Path,
) -> Result<(PathBuf, File), RecorderError> {
    let file_name = destination
        .file_name()
        .ok_or_else(|| RecorderError::InvalidPath("destination has no file name".into()))?;
    for _ in 0..128 {
        let mut temporary_name = file_name.to_os_string();
        temporary_name.push(format!(".qpwgraph-{}.tmp", recording_id()));
        let temporary = parent.join(temporary_name);
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(RecorderError::InvalidPath(
        "could not allocate a temporary recording destination".into(),
    ))
}

#[cfg(not(target_os = "windows"))]
fn replace_destination(temporary: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(temporary, destination)
}

#[cfg(target_os = "windows")]
fn replace_destination(temporary: &Path, destination: &Path) -> io::Result<()> {
    if !destination.exists() {
        return fs::rename(temporary, destination);
    }

    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = destination.file_name().unwrap_or_default();
    let mut backup = None;
    for _ in 0..128 {
        let mut backup_name = file_name.to_os_string();
        backup_name.push(format!(".qpwgraph-backup-{}.tmp", recording_id()));
        let candidate = parent.join(backup_name);
        if !candidate.exists() {
            backup = Some(candidate);
            break;
        }
    }
    let backup = backup.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a temporary recording backup",
        )
    })?;
    fs::rename(destination, &backup)?;
    match fs::rename(temporary, destination) {
        Ok(()) => {
            let _ = fs::remove_file(backup);
            Ok(())
        }
        Err(error) => {
            let _ = fs::rename(&backup, destination);
            Err(error)
        }
    }
}

pub fn copy_recording(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<(), RecorderError> {
    let source = source.as_ref();
    replace_recording_preserving_source(source, destination)?;
    // The destination is the user's saved recording. If cleanup is denied,
    // keep reporting Save success rather than claiming that the destination
    // was not written; the leftover .part remains recoverable on the next
    // startup.
    let _ = fs::remove_file(source);
    Ok(())
}
