//! The lost clips: dictations whose speech came back empty, or failed, kept as
//! WAV in `~/.whispy/v2-lost/` so the bench can replay them instead of them
//! being gone (`keep_lost_audio`, on by default).
//!
//! They are the user's voice: the folder is 0700 and each clip 0600, like the
//! journal and the settings, and the folder is bounded. A clip older than
//! [`MAX_AGE_MS`] is deleted, then the oldest beyond [`MAX_CLIPS`], each time a
//! clip is kept and once at launch.

use std::fs::{self, OpenOptions};
use std::io::BufWriter;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::log;

/// At most this many clips are kept, the newest.
pub const MAX_CLIPS: usize = 50;

/// No clip is kept longer than 30 days.
pub const MAX_AGE_MS: u128 = 30 * 24 * 60 * 60 * 1000;

/// Writes `samples` as `lost-<now_ms>.wav` in `directory`, readable by its
/// owner only from the first byte, then bounds the folder.
pub fn keep(
    directory: &Path,
    samples: &[f32],
    now_ms: u128,
) -> Result<PathBuf, whispy_core::Error> {
    fs::create_dir_all(directory)?;
    let path = directory.join(format!("lost-{now_ms}.wav"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    whispy_core::audio::write_wav_to(BufWriter::new(file), samples)?;
    tidy(directory, now_ms);
    Ok(path)
}

/// Locks the folder and its clips to their owner, and deletes the clips past
/// the bounds. Files not named `lost-<millis>.wav` are left alone. Best effort:
/// a failure is logged, never raised.
pub fn tidy(directory: &Path, now_ms: u128) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    set_mode(directory, 0o700);
    let mut clips: Vec<(u128, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stamp = path
                .file_name()?
                .to_str()?
                .strip_prefix("lost-")?
                .strip_suffix(".wav")?
                .parse()
                .ok()?;
            Some((stamp, path))
        })
        .collect();
    // Newest first: the ones past the count are the oldest.
    clips.sort_by_key(|clip| std::cmp::Reverse(clip.0));
    for (rank, (stamp, path)) in clips.iter().enumerate() {
        if rank >= MAX_CLIPS || now_ms.saturating_sub(*stamp) > MAX_AGE_MS {
            if let Err(error) = fs::remove_file(path) {
                log::line(&format!(
                    "could not delete the old lost clip {}: {error}",
                    path.display()
                ));
            }
        } else {
            // A clip kept before the folder was private.
            set_mode(path, 0o600);
        }
    }
}

fn set_mode(path: &Path, mode: u32) {
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::testing::temp_dir;

    const DAY_MS: u128 = 24 * 60 * 60 * 1000;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_kept_clip_is_private_in_a_private_folder() {
        let directory = temp_dir("lost-private").join("v2-lost");
        let path = keep(&directory, &[0.1; 1600], 1_000).unwrap();
        assert_eq!(path, directory.join("lost-1000.wav"));
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&directory), 0o700);
        assert_eq!(whispy_core::audio::read_wav(&path).unwrap().len(), 1600);
    }

    #[test]
    fn clips_kept_before_are_locked_at_launch() {
        let directory = temp_dir("lost-relock");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        let old = directory.join("lost-1000.wav");
        fs::write(&old, b"").unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o644)).unwrap();
        tidy(&directory, 2_000);
        assert_eq!(mode(&old), 0o600);
        assert_eq!(mode(&directory), 0o700);
    }

    #[test]
    fn only_the_newest_clips_are_kept() {
        let directory = temp_dir("lost-count");
        for stamp in 1..=MAX_CLIPS as u128 {
            fs::write(directory.join(format!("lost-{stamp}.wav")), b"").unwrap();
        }
        keep(&directory, &[0.1; 160], 1_000).unwrap();
        let left = names(&directory);
        assert_eq!(left.len(), MAX_CLIPS);
        assert!(!left.contains(&"lost-1.wav".to_string()), "the oldest went");
        assert!(left.contains(&"lost-2.wav".to_string()));
        assert!(left.contains(&"lost-1000.wav".to_string()));
    }

    #[test]
    fn a_clip_older_than_thirty_days_is_deleted() {
        let directory = temp_dir("lost-age");
        let now = 100 * DAY_MS;
        let stale = now - 30 * DAY_MS - 1;
        let fresh = now - 30 * DAY_MS;
        fs::write(directory.join(format!("lost-{stale}.wav")), b"").unwrap();
        fs::write(directory.join(format!("lost-{fresh}.wav")), b"").unwrap();
        fs::write(directory.join("notes.txt"), b"").unwrap();
        tidy(&directory, now);
        assert_eq!(
            names(&directory),
            vec![format!("lost-{fresh}.wav"), "notes.txt".to_string()]
        );
    }

    #[test]
    fn a_missing_folder_is_left_missing() {
        let directory = temp_dir("lost-missing").join("v2-lost");
        tidy(&directory, 1_000);
        assert!(!directory.exists());
    }
}
