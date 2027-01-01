use super::*;
use crate::i18n::text;
use tactus_api::labels;

pub(crate) fn chart_label(region: &str) -> String {
    labels::chart(region).map_or_else(|| region.to_owned(), text)
}

pub(crate) fn station_category(code: &str) -> String {
    labels::station_category(code).map_or_else(|| code.to_owned(), text)
}

pub(crate) fn released(album: &Album) -> String {
    labels::released(album, text)
}

pub(crate) fn section_label(kind: SectionKind, title: &str) -> String {
    labels::section(kind, title, text)
}
