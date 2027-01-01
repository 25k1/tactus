use super::naming::safe_file_name;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use tactus_api::Track;
use tactus_api::error::Result;

fn common_folder(files: &[(Track, PathBuf)]) -> Option<PathBuf> {
    let mut folder = files.first()?.1.parent()?.to_path_buf();
    for (_, file) in files {
        while !file.starts_with(&folder) {
            folder = folder.parent()?.to_path_buf();
        }
    }
    Some(folder)
}

fn contents(folder: &Path, files: &[(Track, PathBuf)]) -> String {
    let mut text = String::from("#EXTM3U\n");
    for (track, file) in files {
        let seconds = track.duration_ms.div_ceil(1000);
        let relative = file.strip_prefix(folder).unwrap_or(file);
        let _ = write!(text, "#EXTINF:{seconds},{} - {}\n{}\n", track.artist, track.full_title(), relative.display());
    }
    text
}

pub(super) fn write(title: &str, files: &[(Track, PathBuf)]) -> Result<Option<PathBuf>> {
    let Some(folder) = common_folder(files) else {
        return Ok(None);
    };
    let name = safe_file_name(title);
    let path = folder.join(format!("{}.m3u8", if name.is_empty() { "playlist" } else { &name }));
    std::fs::write(&path, contents(&folder, files))?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::fake::track;

    #[test]
    fn lists_files_relative_to_the_folder_they_share() {
        let root = Path::new("music").join("Liked");
        let files = vec![
            (Track { duration_ms: 61_500, ..track("1") }, root.join("01 Artist - Track 1.mp3")),
            (track("2"), root.join("Artist").join("Track 2.flac")),
        ];
        assert_eq!(common_folder(&files), Some(root.clone()));
        let text = contents(&root, &files);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "#EXTM3U");
        assert_eq!(lines[1], "#EXTINF:62,Artist - Track 1");
        assert_eq!(lines[2], "01 Artist - Track 1.mp3");
        assert_eq!(lines[4], Path::new("Artist").join("Track 2.flac").display().to_string());
        let apart = vec![(track("1"), Path::new("a").join("x.mp3")), (track("2"), Path::new("b").join("y.mp3"))];
        assert_eq!(common_folder(&apart), Some(PathBuf::new()));
        assert_eq!(common_folder(&[]), None);
    }
}
