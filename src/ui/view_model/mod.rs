use super::navigation::{Location, Section};
use crate::i18n::fl;
use tactus_api::format_duration;
use tactus_api::{
    AlbumKind, Artist, ChartPosition, Item, Page, PlaylistKey, Relation, SectionKind, Target, Track, TrackInfo, Trend,
    View,
};
use tactus_core::download::{Download, DownloadState};
use tactus_core::player::{PageState, Player, SleepTimer};

mod actions;
mod content;
mod details;
mod labels;
mod list;

pub(super) use actions::*;
pub(super) use content::*;
pub(super) use details::*;
pub(super) use labels::*;
pub(super) use list::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Entry {
    Item(Item),
    Download(Download),
}

impl Entry {
    pub(super) fn item(&self) -> Option<&Item> {
        match self {
            Entry::Item(item) => Some(item),
            Entry::Download(_) => None,
        }
    }

    pub(super) fn track(&self) -> Option<&Track> {
        match self {
            Entry::Item(Item::Track(track)) => Some(track),
            Entry::Download(download) => Some(&download.track),
            Entry::Item(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub origin: usize,
    pub entry: Entry,
}

pub(super) fn join_present(parts: impl IntoIterator<Item = String>, separator: &str) -> String {
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(separator)
}

/// Each release's notes under its version, with the generated CHANGELOG headings translated.
pub(super) fn release_notes(notes: &[tactus_core::update::Notes]) -> String {
    let heading = |title: &str| {
        Some(match title {
            "App" => fl!("update-notes-app"),
            "Winamp plugins" => fl!("update-notes-winamp"),
            "Breaking changes" => fl!("update-notes-breaking"),
            "Added" => fl!("update-notes-added"),
            "Fixed" => fl!("update-notes-fixed"),
            "Performance" => fl!("update-notes-performance"),
            _ => return None,
        })
    };
    let sections: Vec<String> = notes
        .iter()
        .filter(|notes| !notes.text.trim().is_empty())
        .map(|notes| {
            let title = fl!("update-notes-version", version = notes.version.as_str());
            format!("{title}\n\n{}", tactus_core::update::plain_text(&notes.text, heading))
        })
        .collect();
    sections.join("\n\n")
}

pub(super) fn windows_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub(super) fn item_title(item: &Item) -> Option<String> {
    Some(match item {
        Item::Chart(chart) => chart_label(&chart.region),
        item => item.title(),
    })
    .filter(|title| !title.is_empty())
}

#[cfg(test)]
use testing::*;

#[cfg(test)]
mod testing {
    use super::*;
    pub(super) use tactus_api::fake::track;
    pub(super) use tactus_api::{Album, Playlist};
    pub(super) use tactus_core::settings::Settings;

    pub(super) fn player() -> Player {
        Player::new(Settings::default(), tactus_core::player::providers())
    }

    pub(super) fn actions(player: &Player, item: Item, context: ListContext) -> Vec<ItemAction> {
        item_actions(player, &Entry::Item(item), &context).into_iter().flatten().collect()
    }
}
