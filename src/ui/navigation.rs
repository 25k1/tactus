use crate::i18n::fl;
use tactus_api::View;

const HISTORY_LIMIT: usize = 100;
const RECENT_LIMIT: usize = 20;

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum Section {
        Search,
        Wave,
        ForYou,
        Home,
        Collection,
        Playlists,
        Radio,
        FmRadio,
        Podcasts,
        Concerts,
        History,
        Queue,
        Lyrics,
        Downloads,
    }
}

impl Section {
    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|section| *section == self).unwrap_or_default()
    }

    pub(crate) fn label(self) -> String {
        match self {
            Section::Search => fl!("nav-search"),
            Section::Wave => fl!("nav-wave"),
            Section::ForYou => fl!("nav-for-you"),
            Section::Home => fl!("nav-home"),
            Section::Collection => fl!("nav-collection"),
            Section::Playlists => fl!("nav-playlists"),
            Section::Radio => fl!("nav-radio"),
            Section::FmRadio => fl!("nav-fm"),
            Section::Podcasts => fl!("nav-podcasts"),
            Section::Concerts => fl!("nav-concerts"),
            Section::History => fl!("nav-history"),
            Section::Queue => fl!("nav-queue"),
            Section::Lyrics => fl!("nav-lyrics"),
            Section::Downloads => fl!("nav-downloads"),
        }
    }

    pub(crate) fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Section::Search => "Ctrl+1",
            Section::Wave => "Ctrl+2",
            Section::ForYou => "Ctrl+3",
            Section::Collection => "Ctrl+4",
            Section::Playlists => "Ctrl+5",
            Section::Radio => "Ctrl+6",
            Section::Podcasts => "Ctrl+7",
            Section::Concerts => "Ctrl+Shift+O",
            Section::FmRadio => "Ctrl+Shift+Q",
            Section::History => "Ctrl+8",
            Section::Queue => "Ctrl+9",
            Section::Lyrics => "Ctrl+0",
            Section::Downloads => "Ctrl+J",
            Section::Home => return None,
        })
    }

    pub(crate) fn view(self, query: &str, city: &str) -> Option<View> {
        Some(match self {
            Section::Search if query.trim().is_empty() => return None,
            Section::Search => View::Search(query.trim().to_owned()),
            Section::Wave => View::Waves,
            Section::ForYou => View::ForYou,
            Section::Home => View::Home,
            Section::Collection => View::Collection,
            Section::Playlists => View::Playlists,
            Section::Radio => View::Radio,
            Section::FmRadio => View::FmRadio,
            Section::Podcasts => View::Podcasts,
            Section::Concerts => View::Concerts(city.to_owned()),
            Section::History => View::History,
            Section::Queue | Section::Lyrics | Section::Downloads => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Location {
    Section(Section),
    View(View),
}

impl Location {
    pub(crate) fn section(&self) -> Option<Section> {
        match self {
            Location::Section(section) => Some(*section),
            Location::View(_) => None,
        }
    }

    pub(crate) fn view(&self, query: &str, city: &str) -> Option<View> {
        match self {
            Location::Section(section) => section.view(query, city),
            Location::View(view) => Some(view.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Spot {
    pub section: usize,
    pub row: usize,
    pub filter: String,
    pub sort: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Visit {
    pub location: Location,
    pub spot: Spot,
}

#[derive(Debug, Default)]
pub(super) struct History {
    visits: Vec<Visit>,
    index: usize,
    recent: Vec<(Location, String)>,
}

impl History {
    pub(super) fn current(&self) -> Option<&Visit> {
        self.visits.get(self.index)
    }

    pub(super) fn remember(&mut self, spot: Spot, title: String) {
        let Some(visit) = self.visits.get_mut(self.index) else {
            return;
        };
        visit.spot = spot;
        let location = visit.location.clone();
        let known = self.recent.iter().position(|(known, _)| *known == location).map(|index| self.recent.remove(index));
        let title = match known {
            Some((_, old)) if title.is_empty() => old,
            _ if title.is_empty() => return,
            _ => title,
        };
        self.recent.insert(0, (location, title));
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Places visited before the current one, newest first, kept apart from back and forward.
    pub(super) fn recent(&self) -> Vec<(Location, String)> {
        let current = self.current().map(|visit| &visit.location);
        self.recent.iter().filter(|(location, _)| Some(location) != current).cloned().collect()
    }

    pub(super) fn push(&mut self, location: Location) -> &Visit {
        if self.current().is_none_or(|visit| visit.location != location) {
            self.visits.truncate(self.index + 1);
            self.visits.push(Visit { location, spot: Spot::default() });
            if self.visits.len() > HISTORY_LIMIT {
                self.visits.remove(0);
            }
            self.index = self.visits.len() - 1;
        }
        &self.visits[self.index]
    }

    pub(super) fn back(&mut self) -> Option<&Visit> {
        self.index = self.index.checked_sub(1)?;
        self.visits.get(self.index)
    }

    pub(super) fn forward(&mut self) -> Option<&Visit> {
        if self.index + 1 >= self.visits.len() {
            return None;
        }
        self.index += 1;
        self.visits.get(self.index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigates_back_and_forward_remembering_rows() {
        let mut history = History::default();
        history.push(Location::Section(Section::Search));
        let spot = Spot { section: 1, row: 7, filter: "abba".into(), sort: 2 };
        history.remember(spot.clone(), "Search".into());
        history.push(Location::View(View::Album("1".into())));
        history.push(Location::View(View::Album("1".into())));
        assert_eq!(history.back().unwrap().spot, spot);
        assert!(history.back().is_none());
        assert_eq!(history.forward().unwrap().location, Location::View(View::Album("1".into())));
        assert!(history.forward().is_none());
        history.back();
        history.push(Location::Section(Section::Radio));
        assert!(history.forward().is_none());
    }

    #[test]
    fn recent_places_survive_going_back_and_branching() {
        let mut history = History::default();
        for location in [
            Location::Section(Section::Search),
            Location::View(View::Album("1".into())),
            Location::Section(Section::Search),
        ] {
            history.push(location.clone());
            history.remember(Spot::default(), format!("{location:?}"));
        }
        history.back();
        history.push(Location::Section(Section::Radio));
        history.remember(Spot::default(), String::new());
        let recent: Vec<Location> = history.recent().into_iter().map(|(location, _)| location).collect();
        assert_eq!(recent, [Location::Section(Section::Search), Location::View(View::Album("1".into()))]);
    }

    #[test]
    fn sections_map_to_views() {
        assert_eq!(Section::Search.view("  ", ""), None);
        assert_eq!(Section::Search.view(" abba ", ""), Some(View::Search("abba".into())));
        assert_eq!(Section::Queue.view("", ""), None);
        assert_eq!(Section::Concerts.view("", "213"), Some(View::Concerts("213".into())));
        assert_eq!(Section::FmRadio.view("", ""), Some(View::FmRadio));
        assert_eq!(Section::ALL.len(), 14);
        assert_eq!(Section::Downloads.index(), 13);
    }
}
