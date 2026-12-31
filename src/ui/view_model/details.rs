use super::*;

pub(crate) fn now_playing(player: &Player) -> Option<String> {
    let track = player.track.as_ref()?;
    let station = tactus_core::announce::format_track(&player.settings.track_format, track);
    Some(match on_air(player) {
        Some(song) => fl!("now-playing-on-air", station = station, song = song),
        None => station,
    })
}

pub(crate) fn on_air(player: &Player) -> Option<String> {
    let song = player.on_air.as_ref()?;
    Some(tactus_core::announce::format_track(&player.settings.track_format, song))
}

pub(crate) fn position(player: &Player) -> String {
    let duration = player.track.as_ref().map_or(0, |track| track.duration_ms);
    format!("{} / {}", format_duration(player.position_ms), format_duration(duration))
}

pub(crate) fn now_playing_details(player: &Player) -> String {
    let Some(track) = &player.track else {
        return fl!("now-playing-nothing");
    };
    let mut lines = vec![track.full_title(), track.artist.clone()];
    if !track.album.is_empty() {
        lines.push(track.album.clone());
    }
    if let Some(song) = on_air(player) {
        lines.push(fl!("details-on-air", song = song));
    }
    lines.push(position(player));
    lines.push(if player.playing { fl!("state-playing") } else { fl!("state-paused") });
    if let Some(remaining) = player.sleep_remaining() {
        lines.push(fl!("sleep-remaining", time = format_duration(remaining.as_millis() as u64)));
    } else if let Some(timer) = player.sleep_timer() {
        lines.push(match timer {
            SleepTimer::EndOfQueue => fl!("notice-sleep-end-of-queue"),
            _ => fl!("notice-sleep-end-of-track"),
        });
    }
    lines.join("\n")
}

pub(crate) fn account_details(details: &tactus_api::AccountDetails) -> String {
    let yes_no = |value: bool| if value { fl!("info-yes") } else { fl!("info-no") };
    let subscription = match (details.subscription_until.as_str(), details.renews) {
        ("", _) => String::new(),
        (until, true) => fl!("account-renews", date = until),
        (until, false) => fl!("account-ends", date = until),
    };
    let fields = [
        (fl!("account-name"), details.name.clone()),
        (fl!("account-login"), details.login.clone()),
        (fl!("account-region"), details.region.clone()),
        (fl!("account-plus"), yes_no(details.plus)),
        (fl!("account-subscription"), subscription),
        (fl!("account-child"), yes_no(details.child)),
        (fl!("account-available"), yes_no(details.available)),
        (fl!("account-alerts"), details.alerts.join(", ")),
    ];
    fields
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

pub(crate) fn track_info(info: &TrackInfo, link: Option<String>) -> String {
    let track = &info.track;
    let yes_no = |value: bool| if value { fl!("info-yes") } else { fl!("info-no") };
    let lyrics = match (info.synced_lyrics, info.lyrics) {
        (true, _) => fl!("info-lyrics-synced"),
        (false, true) => fl!("info-lyrics-text"),
        _ => fl!("info-no"),
    };
    let fields = [
        (fl!("info-title"), track.title.clone()),
        (fl!("info-version"), track.version.clone()),
        (fl!("info-artists"), info.artists.join(", ")),
        (fl!("info-album"), track.album.clone()),
        (fl!("info-album-type"), info.album_type.clone()),
        (fl!("info-year"), if track.year > 0 { track.year.to_string() } else { String::new() }),
        (fl!("info-release-date"), info.release_date.clone()),
        (fl!("info-genre"), track.genre.clone()),
        (fl!("info-duration"), format_duration(track.duration_ms)),
        (fl!("info-labels"), info.labels.join(", ")),
        (fl!("info-explicit"), yes_no(track.explicit)),
        (fl!("info-lyrics"), lyrics),
        (fl!("info-published"), track.published.clone()),
        (fl!("info-isrc"), track.isrc.clone()),
        (fl!("info-disclaimer"), info.disclaimer.clone()),
        (fl!("info-link"), link.unwrap_or_default()),
    ];
    fields
        .into_iter()
        .chain(info.credits.iter().cloned())
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn artist_facts(artist: &Artist) -> String {
    let facts = [
        (artist.listeners > 0).then(|| fl!("artist-listeners", count = artist.listeners)),
        (artist.likes > 0).then(|| fl!("artist-likes", count = artist.likes)),
        (!artist.countries.is_empty()).then(|| artist.countries.clone()),
        (artist.since > 0).then(|| fl!("artist-since", year = artist.since)),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(". ")
}

pub(crate) fn describe(page: &Page) -> String {
    let facts = match &page.subject {
        Some(Item::Artist(artist)) => artist_facts(artist),
        _ => String::new(),
    };
    windows_lines(&join_present([facts, page.description.trim().to_owned()], "\n\n"))
}
