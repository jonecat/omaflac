use crate::library::track::Track;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use std::path::Path;
use std::process::Command;

struct TempCleanup<'a>(&'a Path, bool);

impl<'a> Drop for TempCleanup<'a> {
    fn drop(&mut self) {
        if !self.1 {
            let _ = std::fs::remove_file(self.0);
        }
    }
}

/// Atomically and safely updates audio file metadata tags on disk.
/// Never mutates or truncates the file in-place. Uses an atomic temporary file
/// and atomic rename (identical to AudioFile's safe tagging pattern).
pub fn write_tags_to_file(track: &Track) -> Result<(), String> {
    if !track.path.exists() {
        return Err("Audio file does not exist on disk".to_string());
    }

    let ext = track
        .path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    // Avoid rewriting raw 1-bit DSD streams via stream copy if unsupported
    if ext == "dff" || ext == "dsd" || ext == "dsf" {
        return Ok(());
    }

    let parent_dir = match track.path.parent() {
        Some(p) => p,
        None => return Err("Invalid parent directory".to_string()),
    };

    let rand_id = rand::random::<u64>();
    let temp_path = parent_dir.join(format!(
        ".omaflac_tagtmp_{}_{}.{}",
        std::process::id(),
        rand_id,
        ext
    ));

    let mut guard = TempCleanup(&temp_path, false);
    let mut success = false;

    // Check for ffmpeg binary
    let ffmpeg_candidates = ["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "ffmpeg"];
    let mut ffmpeg_path = None;
    for cand in &ffmpeg_candidates {
        if Path::new(cand).is_file() || *cand == "ffmpeg" {
            ffmpeg_path = Some(*cand);
            break;
        }
    }

    // Try FFmpeg first (standard bit-perfect stream copy without re-encoding audio)
    if ext != "ape" {
        if let Some(ff) = ffmpeg_path {
            let mut cmd = Command::new(ff);
            cmd.arg("-y")
                .arg("-v")
                .arg("error")
                .arg("-i")
                .arg(&track.path)
                .arg("-c")
                .arg("copy");

            if !track.title.is_empty() {
                cmd.arg("-metadata").arg(format!("title={}", track.title));
            }
            if !track.artist.is_empty() {
                cmd.arg("-metadata").arg(format!("artist={}", track.artist));
            }
            if !track.album.is_empty() {
                cmd.arg("-metadata").arg(format!("album={}", track.album));
            }
            if let Some(ref aa) = track.album_artist {
                cmd.arg("-metadata").arg(format!("album_artist={}", aa));
            } else {
                cmd.arg("-metadata").arg("album_artist=");
            }
            if let Some(ref g) = track.genre {
                cmd.arg("-metadata").arg(format!("genre={}", g));
            } else {
                cmd.arg("-metadata").arg("genre=");
            }
            if let Some(tn) = track.track_number {
                cmd.arg("-metadata").arg(format!("track={}", tn));
            } else {
                cmd.arg("-metadata").arg("track=");
            }
            if let Some(dn) = track.disc_number {
                cmd.arg("-metadata").arg(format!("disc={}", dn));
            } else {
                cmd.arg("-metadata").arg("disc=");
            }
            if let Some(y) = track.year {
                if y > 0 {
                    cmd.arg("-metadata").arg(format!("date={}", y));
                } else {
                    cmd.arg("-metadata").arg("date=");
                }
            } else {
                cmd.arg("-metadata").arg("date=");
            }

            cmd.arg(&temp_path);

            if let Ok(status) = cmd.status() {
                if status.success() {
                    if let Ok(meta) = std::fs::metadata(&temp_path) {
                        let orig_size = std::fs::metadata(&track.path).map(|m| m.len()).unwrap_or(0);
                        // Ensure output file is valid and not truncated
                        if meta.len() > 1000 && (orig_size == 0 || meta.len() >= orig_size / 2) {
                            success = true;
                        }
                    }
                }
            }
        }
    }

    // Fallback if FFmpeg was unavailable or failed: copy original to temp_path, modify tags with lofty
    if !success {
        let _ = std::fs::remove_file(&temp_path);
        if std::fs::copy(&track.path, &temp_path).is_ok() {
            if let Ok(mut tagged_file) = Probe::open(&temp_path).and_then(|pr| pr.read()) {
                let has_prim = tagged_file.primary_tag_mut().is_some();
                let tag = if has_prim {
                    tagged_file.primary_tag_mut()
                } else {
                    tagged_file.first_tag_mut()
                };

                if let Some(tag) = tag {
                    tag.set_title(track.title.clone());
                    tag.set_artist(track.artist.clone());
                    tag.set_album(track.album.clone());
                    if let Some(ref g) = track.genre {
                        tag.set_genre(g.clone());
                    }
                    if let Some(ref aa) = track.album_artist {
                        tag.insert_text(lofty::tag::ItemKey::AlbumArtist, aa.clone());
                    }
                    if let Some(n) = track.track_number {
                        tag.set_track(n);
                    }
                    if let Some(d) = track.disc_number {
                        tag.set_disk(d);
                    }
                    if let Some(y) = track.year {
                        if y > 0 {
                            tag.set_year(y);
                        }
                    }
                }
                if tagged_file.save_to_path(&temp_path, WriteOptions::default()).is_ok() {
                    if let Ok(meta) = std::fs::metadata(&temp_path) {
                        let orig_size = std::fs::metadata(&track.path).map(|m| m.len()).unwrap_or(0);
                        if meta.len() > 1000 && (orig_size == 0 || meta.len() >= orig_size / 2) {
                            success = true;
                        }
                    }
                }
            }
        }
    }

    if success {
        match std::fs::rename(&temp_path, &track.path) {
            Ok(_) => {
                guard.1 = true; // successfully replaced original file
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&temp_path);
                Err(format!("Failed to atomically replace file: {}", e))
            }
        }
    } else {
        let _ = std::fs::remove_file(&temp_path);
        Err("Failed to safely write audio tags".to_string())
    }
}
