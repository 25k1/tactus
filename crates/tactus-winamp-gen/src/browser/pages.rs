use tactus_api::{Item, Page, Paged, Section, SectionKind, Track, View};
use tactus_winamp::text;

pub(super) const PLACES: [(&str, View); 11] = [
    ("nav-wave", View::Waves),
    ("nav-for-you", View::ForYou),
    ("nav-home", View::Home),
    ("nav-collection", View::Collection),
    ("nav-playlists", View::Playlists),
    ("nav-podcasts", View::Podcasts),
    ("nav-radio", View::Radio),
    ("nav-fm", View::FmRadio),
    ("nav-history", View::History),
    ("nav-concerts", View::Concerts(String::new())),
    ("section-search-history", View::SearchHistory),
];

const RECENT_LIMIT: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub view: View,
    pub title: String,
    pub page: Option<Page>,
    pub section: usize,
    pub item: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Navigation {
    stack: Vec<Place>,
    ahead: Vec<Place>,
    recent: Vec<(View, String)>,
    ticket: u64,
}

impl Navigation {
    pub(super) fn root(&mut self, view: View, title: String) -> u64 {
        self.stack.clear();
        self.push(view, title)
    }

    pub(super) fn push(&mut self, view: View, title: String) -> u64 {
        self.ahead.clear();
        self.stack.push(Place { view, title, page: None, section: 0, item: 0 });
        self.abandon();
        self.ticket
    }

    pub(super) fn abandon(&mut self) {
        self.ticket += 1;
    }

    pub(super) fn awaits(&self, ticket: u64, view: &View) -> bool {
        ticket == self.ticket && self.current().is_some_and(|place| place.view == *view)
    }

    pub(super) fn back(&mut self) -> bool {
        if self.stack.len() < 2 {
            return false;
        }
        self.ahead.extend(self.stack.pop());
        true
    }

    /// Returns to the place Back left, with its page and selection as they were.
    pub(super) fn forward(&mut self) -> bool {
        let Some(place) = self.ahead.pop() else {
            return false;
        };
        self.stack.push(place);
        true
    }

    pub(super) fn can_go_back(&self) -> bool {
        self.stack.len() > 1
    }

    pub(super) fn clear(&mut self) {
        *self = Navigation::default();
    }

    /// Pages visited before, newest first, without the one on screen.
    pub(super) fn recent(&self) -> Vec<(View, String)> {
        let current = self.current().map(|place| &place.view);
        self.recent.iter().filter(|(view, _)| Some(view) != current).cloned().collect()
    }

    pub(super) fn place(&self) -> Option<usize> {
        let root = &self.stack.first()?.view;
        PLACES.iter().position(|(_, view)| view == root)
    }

    pub(super) fn current(&self) -> Option<&Place> {
        self.stack.last()
    }

    pub(super) fn title(&self) -> String {
        self.current().map_or_default(|place| place.title.clone())
    }

    pub(super) fn current_mut(&mut self) -> Option<&mut Place> {
        self.stack.last_mut()
    }

    pub(super) fn loaded(&mut self, ticket: u64, view: &View, mut page: Page) -> bool {
        if !self.awaits(ticket, view) {
            return false;
        }
        let Some(place) = self.stack.last_mut() else {
            return false;
        };
        page.sections.retain(|section| !section.items.is_empty());
        if !page.title.is_empty() {
            place.title.clone_from(&page.title);
        }
        place.section = place.section.min(page.sections.len().saturating_sub(1));
        place.page = Some(page);
        let visited = (place.view.clone(), place.title.clone());
        self.recent.retain(|(known, _)| *known != visited.0);
        self.recent.insert(0, visited);
        self.recent.truncate(RECENT_LIMIT);
        true
    }

    pub(super) fn section(&self) -> Option<&Section> {
        let place = self.current()?;
        place.page.as_ref()?.sections.get(place.section)
    }

    pub(super) fn item(&self) -> Option<&Item> {
        self.section()?.items.get(self.current()?.item)
    }

    pub(super) fn select_section(&mut self, index: usize) {
        if let Some(place) = self.current_mut() {
            place.section = index;
            place.item = 0;
        }
    }

    pub(super) fn select_item(&mut self, index: usize) {
        if let Some(place) = self.current_mut() {
            place.item = index;
        }
    }

    /// The tracks among the `shown` rows of the section, and where the selected item falls among them.
    pub(super) fn tracks_from_selection(&self, shown: &[usize]) -> (Vec<Track>, usize) {
        let Some(section) = self.section() else {
            return (Vec::new(), 0);
        };
        let item = self.current().map_or(0, |place| place.item);
        let visible = || shown.iter().filter_map(|index| section.items.get(*index));
        let start = shown
            .iter()
            .take_while(|index| **index != item)
            .filter(|index| section.items.get(**index).is_some_and(|item| item.track().is_some()))
            .count();
        (visible().filter_map(Item::track).cloned().collect(), start)
    }

    pub(super) fn extend(&mut self, view: &View, kind: SectionKind, paged: Paged) -> usize {
        let Some(place) = self.stack.last_mut().filter(|place| place.view == *view) else {
            return 0;
        };
        let Some(section) = place.page.as_mut().and_then(|page| page.sections.iter_mut().find(|s| s.kind == kind))
        else {
            return 0;
        };
        section.extend(paged)
    }
}

pub(super) fn section_names(page: &Page) -> Vec<String> {
    page.sections.iter().map(|section| format!("{} ({})", text::section(section), section.items.len())).collect()
}

/// The items whose row text holds every word of the filter, by their index in the section.
pub(super) fn matching(items: &[Item], filter: &str) -> Vec<usize> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    (0..items.len())
        .filter(|index| {
            let text = row(&items[*index]).join(" ").to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .collect()
}

pub(super) fn row(item: &Item) -> [String; 3] {
    let length = match item {
        Item::Track(track) if track.duration_ms > 0 => tactus_api::format_duration(track.duration_ms),
        _ => String::new(),
    };
    [text::title(item), text::details(item), length]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Item {
        Item::Track(Track { id: id.into(), ..Track::default() })
    }

    fn page() -> Page {
        Page {
            title: "Album".into(),
            sections: vec![
                Section::new(
                    SectionKind::Tracks,
                    "",
                    vec![track("1"), Item::Link(tactus_api::Link::default()), track("2")],
                ),
                Section::new(SectionKind::Similar, "", vec![]),
            ],
            ..Page::default()
        }
    }

    #[test]
    fn keeps_a_back_stack_and_drops_empty_sections() {
        let mut navigation = Navigation::default();
        navigation.root(View::Waves, "Waves".into());
        assert!(!navigation.can_go_back());
        let ticket = navigation.push(View::Album("5".into()), "…".into());
        assert!(!navigation.loaded(ticket, &View::Album("6".into()), page()));
        assert!(navigation.loaded(ticket, &View::Album("5".into()), page()));
        let place = navigation.current().unwrap();
        assert_eq!((place.title.as_str(), place.page.as_ref().unwrap().sections.len()), ("Album", 1));
        assert_eq!(navigation.title(), "Album");
        assert!(navigation.back());
        assert_eq!(navigation.current().unwrap().view, View::Waves);
        assert!(!navigation.back());
        assert!(navigation.forward());
        assert_eq!(navigation.title(), "Album");
        assert!(!navigation.forward());
        navigation.back();
        navigation.push(View::Artist("7".into()), "Artist".into());
        assert!(!navigation.forward());
    }

    #[test]
    fn plays_tracks_from_the_selected_one() {
        let mut navigation = Navigation::default();
        let ticket = navigation.root(View::Album("5".into()), String::new());
        navigation.loaded(ticket, &View::Album("5".into()), page());
        navigation.select_item(2);
        let (tracks, start) = navigation.tracks_from_selection(&[0, 1, 2]);
        assert_eq!((tracks.len(), start, tracks[start].id.as_str()), (2, 1, "2"));
        let (tracks, start) = navigation.tracks_from_selection(&[2]);
        assert_eq!((tracks.len(), start), (1, 0));
    }

    #[test]
    fn filters_rows_by_every_word() {
        let items = [
            Item::Track(Track {
                id: "1".into(),
                title: "Blue Monday".into(),
                artist: "New Order".into(),
                ..Track::default()
            }),
            Item::Track(Track {
                id: "2".into(),
                title: "Blue Hotel".into(),
                artist: "Chris Isaak".into(),
                ..Track::default()
            }),
        ];
        assert_eq!(matching(&items, ""), [0, 1]);
        assert_eq!(matching(&items, "blue ORDER"), [0]);
        assert_eq!(matching(&items, "red"), Vec::<usize>::new());
    }

    #[test]
    fn drops_pages_that_come_back_after_moving_on() {
        let mut navigation = Navigation::default();
        let first = navigation.root(View::Waves, "Waves".into());
        navigation.abandon();
        assert!(!navigation.loaded(first, &View::Waves, page()));
        let second = navigation.root(View::Waves, "Waves".into());
        assert!(!navigation.loaded(first, &View::Waves, page()));
        assert!(navigation.loaded(second, &View::Waves, page()));
    }

    #[test]
    fn knows_the_place_a_page_was_opened_from() {
        let mut navigation = Navigation::default();
        assert_eq!(navigation.place(), None);
        navigation.root(View::ForYou, "For you".into());
        navigation.push(View::Album("5".into()), "Album".into());
        assert_eq!(navigation.place(), Some(1));
        navigation.root(View::Search("x".into()), "x".into());
        assert_eq!(navigation.place(), None);
    }

    #[test]
    fn remembers_recent_places_without_the_current_one() {
        let mut navigation = Navigation::default();
        let ticket = navigation.root(View::Waves, "Waves".into());
        navigation.loaded(ticket, &View::Waves, page());
        let ticket = navigation.push(View::Album("5".into()), "…".into());
        navigation.loaded(ticket, &View::Album("5".into()), page());
        assert_eq!(navigation.recent(), [(View::Waves, "Album".into())]);
        navigation.back();
        assert_eq!(navigation.recent(), [(View::Album("5".into()), "Album".into())]);
    }
}
