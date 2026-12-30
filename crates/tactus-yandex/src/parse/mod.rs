use serde_json::Value;
use std::collections::HashSet;
pub(crate) use tactus_api::json::Json;
use tactus_api::model::*;

mod account;
mod catalog;
mod discovery;
mod entity;
mod feed;
mod genre;
mod playback;
mod search;

pub(crate) use account::*;
pub(crate) use catalog::*;
pub(crate) use discovery::*;
pub(crate) use entity::*;
pub(crate) use feed::*;
pub(crate) use genre::*;
pub(crate) use playback::*;
pub(crate) use search::*;

pub(crate) fn result(value: &Value) -> &Value {
    value.get("result").unwrap_or(value)
}

pub(crate) fn cover(uri: &str) -> String {
    if uri.is_empty() {
        return String::new();
    }
    let uri = uri.replace("%%", "400x400");
    let uri = uri.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("//");
    format!("https://{uri}")
}

fn names(artists: &[Value]) -> String {
    artists.iter().map(|artist| artist.text("name")).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(", ")
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty() && value != "0").then_some(value)
}

pub(crate) fn collect<T>(values: &[Value], parse: fn(&Value) -> Option<T>) -> Vec<T> {
    values.iter().filter_map(parse).collect()
}

fn item_of(kind: &str, value: &Value) -> Option<Item> {
    match kind {
        "track" | "ugc_track" | "podcast_episode" => track(value).map(Item::Track),
        "album" | "podcast" => album(value).map(Item::Album),
        "artist" => artist(value).map(Item::Artist),
        "playlist" => playlist(value).map(Item::Playlist),
        "wave" => wave_station(value),
        _ => None,
    }
}

fn items<T>(values: &[Value], parse: fn(&Value) -> Option<T>, wrap: fn(T) -> Item) -> Vec<Item> {
    values.iter().filter_map(parse).map(wrap).collect()
}

fn track_items(values: &[Value]) -> Vec<Item> {
    tracks(values).into_iter().map(Item::Track).collect()
}

fn unique(items: Vec<Item>) -> Vec<Item> {
    let mut unique: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    unique
}

fn push(sections: &mut Vec<Section>, kind: SectionKind, title: &str, items: Vec<Item>) {
    push_paged(sections, kind, title, items, None);
}

fn push_paged(sections: &mut Vec<Section>, kind: SectionKind, title: &str, items: Vec<Item>, more: Option<u32>) {
    if !items.is_empty() {
        sections.push(Section::new(kind, title, items).with_more(more));
    }
}

fn next_page(page: u32, per_page: u64, total: u64, shown: usize) -> Option<u32> {
    (shown > 0 && (u64::from(page) + 1) * per_page.max(1) < total).then_some(page + 1)
}

#[cfg(test)]
use testing::*;

#[cfg(test)]
mod testing {
    use super::*;

    pub(super) fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    pub(super) fn section(page: &Page, kind: SectionKind) -> Option<&Section> {
        page.sections.iter().find(|section| section.kind == kind)
    }

    pub(super) fn kinds(page: &Page) -> Vec<SectionKind> {
        page.sections.iter().map(|section| section.kind).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_cover_urls() {
        assert_eq!(cover("avatars.yandex.net/get/1/%%"), "https://avatars.yandex.net/get/1/400x400");
        assert_eq!(cover(""), "");
    }
}
