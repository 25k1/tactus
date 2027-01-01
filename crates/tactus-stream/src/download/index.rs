use super::naming::{Kind, Number, render_path};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tactus_api::Track;

pub const EXTENSIONS: [&str; 3] = ["mp3", "flac", "m4a"];
const MOVING: &str = "tactus-move";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub collection: String,
    pub track: Track,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Index(Vec<Saved>);

impl Index {
    pub fn new(saved: Vec<Saved>) -> Self {
        Self(saved)
    }

    pub fn entries(&self) -> &[Saved] {
        &self.0
    }

    pub fn add(&mut self, collection: &str, track: &Track, path: &Path) {
        self.0.retain(|saved| !(saved.collection == collection && saved.track.id == track.id) && saved.path != path);
        let track = Track { played: false, downloaded: false, chart: None, ..track.clone() };
        self.0.push(Saved { collection: collection.to_owned(), track, path: path.to_path_buf() });
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.iter().any(|saved| saved.track.id == id)
    }

    pub fn file(&self, id: &str) -> Option<&Path> {
        self.0.iter().filter(|saved| saved.track.id == id).map(|saved| saved.path.as_path()).find(|path| path.is_file())
    }

    pub fn retain_existing(&mut self) {
        self.0.retain(|saved| saved.path.is_file());
    }

    fn find(&self, collection: &str, id: &str) -> Option<&Saved> {
        self.0.iter().find(|saved| saved.collection == collection && saved.track.id == id)
    }

    fn owner(&self, path: &Path) -> Option<&str> {
        self.0.iter().find(|saved| saved.path == path).map(|saved| saved.track.id.as_str())
    }
}

pub fn with_extension(path: &Path, extension: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Batch<'a> {
    pub kind: Kind,
    pub collection: &'a str,
    pub title: &'a str,
    pub tracks: &'a [Track],
    pub folder: &'a Path,
    pub pattern: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Fetch(PathBuf),
    Keep(PathBuf),
    Move { from: PathBuf, to: PathBuf },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Planned {
    pub track: Track,
    pub number: Option<Number>,
    pub step: Step,
}

pub(super) fn plan(batch: &Batch<'_>, index: &Index, exists: impl Fn(&Path) -> bool) -> Vec<Planned> {
    let total = batch.tracks.len();
    batch
        .tracks
        .iter()
        .enumerate()
        .map(|(position, track)| {
            let number = (batch.kind != Kind::Tracks).then(|| Number::of(position, total));
            let target = render_path(batch.folder, batch.pattern, track, number, batch.title);
            let step = step(batch.collection, track, &target, index, &exists);
            Planned { track: track.clone(), number, step }
        })
        .collect()
}

fn step(collection: &str, track: &Track, target: &Path, index: &Index, exists: &impl Fn(&Path) -> bool) -> Step {
    if let Some(saved) = index.find(collection, &track.id).filter(|saved| exists(&saved.path)) {
        let extension = saved.path.extension().and_then(|extension| extension.to_str()).unwrap_or(EXTENSIONS[0]);
        let to = with_extension(target, extension);
        return if saved.path == to { Step::Keep(to) } else { Step::Move { from: saved.path.clone(), to } };
    }
    EXTENSIONS
        .iter()
        .map(|extension| with_extension(target, extension))
        .find(|path| exists(path) && index.owner(path).is_none_or(|owner| owner == track.id))
        .map_or_else(|| Step::Fetch(target.to_path_buf()), Step::Keep)
}

pub(super) fn settle(planned: &mut [Planned]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut parked = Vec::new();
    for (position, item) in planned.iter_mut().enumerate() {
        let Step::Move { from, .. } = &item.step else {
            continue;
        };
        let park = with_extension(from, MOVING);
        match std::fs::rename(from, &park) {
            Ok(()) => parked.push((position, park)),
            Err(error) => {
                problems.push(format!("renaming {}: {error}", from.display()));
                item.step = Step::Keep(from.clone());
            }
        }
    }
    for (position, park) in parked {
        let Step::Move { from, to } = planned[position].step.clone() else {
            continue;
        };
        let moved = if to.exists() {
            Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
        } else {
            to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&park, &to))
        };
        planned[position].step = match moved {
            Ok(()) => Step::Keep(to),
            Err(error) => {
                problems.push(format!("renaming {} to {}: {error}", from.display(), to.display()));
                match std::fs::rename(&park, &from) {
                    Ok(()) => Step::Keep(from),
                    Err(_) => Step::Keep(park),
                }
            }
        };
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::fake::track;

    fn batch<'a>(tracks: &'a [Track], folder: &'a Path) -> Batch<'a> {
        Batch {
            kind: Kind::Playlist,
            collection: "liked",
            title: "Liked",
            tracks,
            folder,
            pattern: "{playlist}/{number} {title}",
        }
    }

    #[test]
    fn appends_extensions_to_names_with_dots() {
        assert_eq!(with_extension(Path::new("a/Mr. Brightside"), "mp3"), Path::new("a/Mr. Brightside.mp3"));
    }

    #[test]
    fn fetches_new_tracks_keeps_known_ones_and_renumbers_moved_ones() {
        let folder = Path::new("music");
        let tracks = [track("new"), track("1"), track("2")];
        let mut index = Index::default();
        let liked = folder.join("Liked");
        index.add("liked", &tracks[1], &liked.join("01 Track 1.mp3"));
        index.add("liked", &tracks[2], &liked.join("03 Track 2.flac"));
        index.add("album", &tracks[0], &folder.join("Artist").join("Track new.mp3"));
        let planned = plan(&batch(&tracks, folder), &index, |_| true);
        let steps: Vec<Step> = planned.into_iter().map(|planned| planned.step).collect();
        assert_eq!(
            steps,
            [
                Step::Keep(liked.join("01 Track new.mp3")),
                Step::Move { from: liked.join("01 Track 1.mp3"), to: liked.join("02 Track 1.mp3") },
                Step::Keep(liked.join("03 Track 2.flac")),
            ]
        );
    }

    #[test]
    fn leaves_files_of_other_tracks_alone() {
        let folder = Path::new("music");
        let tracks = [track("1")];
        let mut index = Index::default();
        let taken = folder.join("Liked").join("01 Track 1.mp3");
        index.add("liked", &track("9"), &taken);
        let planned = plan(&batch(&tracks, folder), &index, |path| path == taken);
        assert_eq!(planned[0].step, Step::Fetch(folder.join("Liked").join("01 Track 1")));
        assert_eq!(planned[0].number, Some(Number { value: 1, width: 2 }));
        let planned = plan(&batch(&tracks, folder), &Index::default(), |_| false);
        assert!(matches!(planned[0].step, Step::Fetch(_)));
    }

    #[test]
    fn settles_renames_even_when_tracks_swap_numbers() {
        let folder = std::env::temp_dir().join(format!("tactus-settle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (first, second, blocked) = (folder.join("01 A.mp3"), folder.join("02 B.mp3"), folder.join("x.mp3"));
        std::fs::write(&first, "a").unwrap();
        std::fs::write(&second, "b").unwrap();
        std::fs::write(&blocked, "x").unwrap();
        std::fs::write(folder.join("taken.mp3"), "t").unwrap();
        let moved = |from: &Path, to: &Path| Planned {
            track: track("1"),
            number: None,
            step: Step::Move { from: from.to_path_buf(), to: to.to_path_buf() },
        };
        let mut planned = [moved(&first, &second), moved(&second, &first), moved(&blocked, &folder.join("taken.mp3"))];
        let problems = settle(&mut planned);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "a");
        assert_eq!(planned[0].step, Step::Keep(second.clone()));
        assert_eq!(planned[2].step, Step::Keep(blocked.clone()));
        assert_eq!((problems.len(), std::fs::read_to_string(&blocked).unwrap().as_str()), (1, "x"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn remembers_one_file_per_track_and_collection() {
        let mut index = Index::default();
        index.add("a", &track("1"), Path::new("x.mp3"));
        index.add("a", &track("1"), Path::new("y.mp3"));
        index.add("b", &track("1"), Path::new("z.mp3"));
        index.add("c", &track("2"), Path::new("z.mp3"));
        assert_eq!(index.entries().len(), 2);
        assert!(index.has("1") && index.has("2") && !index.has("3"));
    }
}
