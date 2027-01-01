use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use std::sync::{LazyLock, OnceLock};
use tactus_api::error::{Error, ErrorKind};
use tactus_api::labels;
use tactus_api::{Item, Section};
use unic_langid::LanguageIdentifier;

const SOURCES: [(&str, &str); 3] = [
    ("en", include_str!("../../../i18n/en/tactus.ftl")),
    ("ru", include_str!("../../../i18n/ru/tactus.ftl")),
    ("ka", include_str!("../../../i18n/ka/tactus.ftl")),
];

type Bundle = FluentBundle<FluentResource>;

static LANGUAGE: OnceLock<&'static str> = OnceLock::new();
static BUNDLES: LazyLock<Vec<(&'static str, Bundle)>> =
    LazyLock::new(|| SOURCES.iter().filter_map(|(code, source)| Some((*code, bundle(code, source)?))).collect());

fn bundle(code: &str, source: &str) -> Option<Bundle> {
    let language: LanguageIdentifier = code.parse().ok()?;
    let resource = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| resource);
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    bundle.set_use_isolating(false);
    bundle.add_resource(resource).ok()?;
    Some(bundle)
}

pub fn system_language() -> &'static str {
    // SAFETY: GetUserDefaultUILanguage takes no arguments.
    let language = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff;
    match language {
        0x19 | 0x23 | 0x3f => "ru",
        0x37 => "ka",
        _ => "en",
    }
}

pub fn set_language(code: &'static str) {
    let _ = LANGUAGE.set(code);
}

fn format_in(code: &str, key: &str, arguments: Option<&FluentArgs<'_>>) -> Option<String> {
    let (_, bundle) = BUNDLES.iter().find(|(known, _)| *known == code)?;
    let pattern = bundle.get_message(key)?.value()?;
    let mut errors = Vec::new();
    Some(bundle.format_pattern(pattern, arguments, &mut errors).into_owned())
}

fn format(key: &str, arguments: Option<&FluentArgs<'_>>) -> String {
    let language = LANGUAGE.get().copied().unwrap_or("en");
    format_in(language, key, arguments).or_else(|| format_in("en", key, arguments)).unwrap_or_else(|| key.to_owned())
}

/// A message in one language, for checks that cover every translation.
pub fn text_in(code: &str, key: &str) -> Option<String> {
    format_in(code, key, None)
}

pub fn language_name(code: &str) -> String {
    format_in(code, "language-name", None).unwrap_or_else(|| code.to_owned())
}

pub fn text(key: &str) -> String {
    format(key, None)
}

pub fn text_with(key: &str, arguments: &[(&str, &str)]) -> String {
    let mut values = FluentArgs::new();
    for (name, value) in arguments {
        values.set(*name, *value);
    }
    format(key, Some(&values))
}

/// Formats a message whose `$count` picks the plural form.
pub fn text_count(key: &str, count: u64) -> String {
    text_count_with(key, count, &[])
}

/// Formats a message whose `$count` picks the plural form, with more arguments.
pub fn text_count_with(key: &str, count: u64, arguments: &[(&str, &str)]) -> String {
    text_counts(key, &[("count", count)], arguments)
}

pub fn text_counts(key: &str, counts: &[(&str, u64)], arguments: &[(&str, &str)]) -> String {
    let mut values = FluentArgs::new();
    for (name, count) in counts {
        values.set(*name, *count);
    }
    for (name, value) in arguments {
        values.set(*name, *value);
    }
    format(key, Some(&values))
}

pub fn plain(text: &str) -> String {
    text.split('\t').next().unwrap_or_default().replace('&', "")
}

pub fn error(error: &Error) -> String {
    match error.kind() {
        ErrorKind::Other => text_with("error-other", &[("detail", &error.to_string())]),
        kind => text(kind.label_key()),
    }
}

fn station_category(code: &str) -> String {
    labels::station_category(code).map_or_else(|| code.to_owned(), text)
}

pub fn section(section: &Section) -> String {
    labels::section(section.kind, &section.title, text)
}

pub fn chart(region: &str) -> String {
    labels::chart(region).map_or_else(|| region.to_owned(), text)
}

fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

fn count(count: u32) -> String {
    if count == 0 { String::new() } else { text_count("tracks-count", u64::from(count)) }
}

pub fn title(item: &Item) -> String {
    match item {
        Item::Chart(chart_item) => chart(&chart_item.region),
        item => item.title(),
    }
}

pub fn details(item: &Item) -> String {
    match item {
        Item::Track(track) => joined(&[&track.artist, &track.album]),
        Item::Album(album) => {
            let released = labels::released(album, text);
            joined(&[&text(album.kind.label_key()), &album.artist, &released, &count(album.track_count)])
        }
        Item::Artist(artist) => joined(&[&text("kind-artist"), &artist.genres]),
        Item::Playlist(playlist) => joined(&[&text("kind-playlist"), &playlist.owner, &count(playlist.track_count)]),
        Item::Station(station) => joined(&[&text("kind-station"), &station_category(&station.category)]),
        Item::Concert(concert) => joined(&[&concert.city, &concert.place, &concert.date]),
        Item::Link(link) => link.url.clone(),
        Item::Tag(_) | Item::Genre(_) | Item::Category(_) | Item::Chart(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_every_language_with_plurals() {
        assert_eq!(BUNDLES.iter().map(|(code, _)| *code).collect::<Vec<_>>(), ["en", "ru", "ka"]);
        let count = |code: &str, count: u64| {
            let mut values = FluentArgs::new();
            values.set("count", count);
            format_in(code, "tracks-count", Some(&values))
        };
        assert_eq!(count("ru", 3).as_deref(), Some("3 трека"));
        assert_eq!(count("en", 1).as_deref(), Some("1 track"));
    }

    #[test]
    fn every_plugin_message_exists_in_every_language() {
        for (code, bundle) in BUNDLES.iter() {
            let keys = [
                "winamp-menu",
                "winamp-enqueue",
                "tracks-count",
                "winamp-settings",
                "winamp-language",
                "winamp-language-automatic",
                "winamp-account",
                "winamp-hotkeys",
                "winamp-hotkeys-help",
                "winamp-open-in-browser",
                "winamp-general-missing",
                "winamp-browser-signed-out",
                "winamp-settings-button",
                "winamp-what-playing",
                "winamp-playing",
                "winamp-paused",
                "winamp-stopped",
                "winamp-time-of",
                "winamp-playlist-empty",
                "action-track-info",
                "menu-copy-link",
                "notice-link-copied",
                "dialog-ok",
                "dialog-cancel",
                "dialog-close",
                "language-name",
            ];
            for key in keys {
                assert!(bundle.has_message(key), "{code} is missing {key}");
            }
        }
    }

    #[test]
    fn albums_say_their_release_date() {
        let album = tactus_api::Album {
            artist: "Queen".into(),
            year: 2011,
            release_date: "2011-01-02".into(),
            track_count: 2,
            ..tactus_api::Album::default()
        };
        assert_eq!(details(&Item::Album(album)), "Album, Queen, 2 January 2011, 2 tracks");
    }

    #[test]
    fn counts_pages_with_several_sections() {
        let said = |code: &str| {
            let mut values = FluentArgs::new();
            values.set("title", "History");
            values.set("count", 35);
            values.set("sections", 1);
            format_in(code, "page-loaded-sections", Some(&values))
        };
        assert_eq!(said("en").as_deref(), Some("History: 35 items in 1 section"));
        assert_eq!(said("ru").as_deref(), Some("History: 35 элементов в 1 разделе"));
        assert_eq!(
            text_counts("page-loaded-sections", &[("count", 1), ("sections", 10)], &[("title", "H")]),
            "H: 1 item in 10 sections"
        );
    }

    #[test]
    fn fills_arguments_and_strips_mnemonics() {
        assert_eq!(text_with("status-signed-in", &[("name", "beka")]), "Signed in as beka");
        assert_eq!(plain("Remove from &queue\tDelete"), "Remove from queue");
        assert_eq!(text("no-such-key"), "no-such-key");
        assert_eq!(language_name("ru"), "Русский");
    }
}
