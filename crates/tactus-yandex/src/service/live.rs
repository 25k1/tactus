use super::*;

fn report<T>(what: &str, result: Result<T>, size: impl Fn(&T) -> usize) {
    match result {
        Ok(value) => eprintln!("{what}: {}", size(&value)),
        Err(error) => eprintln!("{what}: ERROR {error}"),
    }
}

fn sections(page: &Page) -> usize {
    page.sections.len()
}

#[test]
#[ignore = "calls the live Yandex Music API with a real token"]
fn anonymous_reads() {
    let service = YandexService::new("", None).unwrap();
    let search = service.page(&View::Search("Metallica".into())).unwrap();
    assert!(!search.sections.is_empty());
    let rock = service.page(&View::Search("rock".into())).unwrap();
    let kinds: Vec<String> =
        rock.sections.iter().map(|section| format!("{:?}:{}", section.kind, section.items.len())).collect();
    println!("search sections: {}", kinds.join(" "));
    let album = search
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find_map(|item| match item {
            Item::Album(album) => Some(album.id.clone()),
            _ => None,
        })
        .unwrap();
    let tracks = service.page(&View::Album(album)).unwrap().tracks();
    assert!(!tracks.is_empty());
    report("lyrics", service.lyrics(&tracks[0].id), |lyrics| lyrics.as_ref().map_or(0, |lyrics| lyrics.lines.len()));
    for view in [
        View::Radio,
        View::Artist("3121".into()),
        View::Tag("rock".into()),
        View::Track("1710808".into()),
        View::Chart("world".into()),
        View::Chart("albums".into()),
        View::Chart("podcasts".into()),
        View::User("music-blog".into()),
        View::Genre("58e3c0796ebb3476087d190b".into()),
        View::Category("AUDIOBOOKS_MENU".into()),
        View::Category("audibooks_fiction".into()),
        View::Label("6074020".into()),
    ] {
        report(&format!("{view:?}"), service.page(&view), sections);
    }
    report("search page 1", service.more(&View::Search("Metallica".into()), SectionKind::Tracks, 1), |paged| {
        paged.items.len() * 100 + usize::from(paged.next.is_some())
    });
    report("artist tracks page 1", service.more(&View::Artist("3121".into()), SectionKind::Tracks, 1), |paged| {
        paged.items.len()
    });
    report(
        "genre new albums page 1",
        service.more(&View::Genre("58e3c0796ebb3476087d190b".into()), SectionKind::GenreReleases, 1),
        |paged| paged.items.len() * 100 + usize::from(paged.next.is_some()),
    );
    report(
        "playlist by login",
        service.find_playlist(&PlaylistLink::Owner { owner: "yamusic-podcast".into(), kind: 1104 }),
        |key| usize::from(key.owner == "970829816"),
    );
    for (view, kind, page) in [
        (View::Genre("58e3c0796ebb3476087d190b".into()), SectionKind::Artists, 1),
        (View::Genre("58e3c0796ebb3476087d190b".into()), SectionKind::Playlists, 0),
        (View::Label("6074020".into()), SectionKind::Albums, 1),
        (View::Artist("3121".into()), SectionKind::Discography, 0),
    ] {
        report(&format!("more {view:?} {kind:?} {page}"), service.more(&view, kind, page), |paged| {
            paged.items.len() * 100 + usize::from(paged.next.is_some())
        });
    }
    report("trailer", service.trailer(&Target::Artist("3121".into())), Vec::len);
    report("suggestions", service.suggestions("metal"), |value| value.texts.len());
    report("track info", service.track_info("1710808"), |value| value.artists.len() * 100 + value.credits.len());
    report("device code", crate::auth::request_device_code(), |value| value.user_code.len());
}

#[test]
#[ignore = "calls the live Yandex Music API with a real token"]
fn signed_in_reads() {
    let saved = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/data/token");
    let Some(token) = std::env::var("TACTUS_TOKEN").ok().or_else(|| std::fs::read_to_string(saved).ok()) else {
        eprintln!("no saved sign-in");
        return;
    };
    let service = YandexService::new(token.trim(), None).unwrap();
    report("library", service.library(), |library| library.liked_tracks.len());
    report("settings", service.account_settings(), Vec::len);
    report("wheel", service.wheel(), Vec::len);
    report("recap slides", service.recap(), Vec::len);
    report("account details", service.account_details(), |details| {
        usize::from(!details.region.is_empty()) + details.alerts.len()
    });
    report("playlists", service.playlists(), Vec::len);
    for view in [
        View::Waves,
        View::ForYou,
        View::Collection,
        View::Playlists,
        View::Podcasts,
        View::Category("kids".into()),
        View::Category("kids:fairytales".into()),
        View::History,
        View::Concerts(String::new()),
        View::Concerts("2".into()),
        View::Album("18031896".into()),
        View::Playlist(PlaylistKey::new(103372440, 1565)),
        View::SearchHistory,
        View::Home,
        View::PlaylistSearch(PlaylistKey::new(103372440, 1565), "love".into()),
    ] {
        report(&format!("{view:?}"), service.page(&view), |page| {
            page.sections.len() * 100
                + page
                    .sections
                    .iter()
                    .position(|section| section.kind == SectionKind::Similar)
                    .map_or(0, |index| index + 1)
        });
    }
    for (view, kind, page) in [
        (View::ForYou, SectionKind::NewReleases, 1),
        (View::ForYou, SectionKind::NewPlaylists, 0),
        (View::Podcasts, SectionKind::Podcasts, 1),
    ] {
        report(&format!("more {view:?} {kind:?} {page}"), service.more(&view, kind, page), |paged| {
            paged.items.len() * 100 + usize::from(paged.next.is_some())
        });
    }
    report("concert locations", service.concert_locations(), Vec::len);
    report("continue listening", service.continue_listening(), |track| usize::from(track.is_some()));
    report("progress", service.sync_progress(""), |sync| sync.streams.len());
    if let Ok(page) = service.page(&View::Podcasts) {
        let kinds: Vec<String> =
            page.sections.iter().map(|section| format!("{:?}:{}", section.kind, section.items.len())).collect();
        eprintln!("podcasts sections: {}", kinds.join(" "));
    }
    report("signed track info", service.track_info("1710808"), |value| value.artists.len() * 100 + value.credits.len());
    report("world chart positions", service.page(&View::Chart("world".into())), |page| {
        page.tracks().iter().filter(|track| track.chart.is_some()).count()
    });
    if let Ok(page) = service.page(&View::ForYou) {
        let kinds: Vec<String> =
            page.sections.iter().map(|section| format!("{:?}:{}", section.kind, section.items.len())).collect();
        eprintln!("for you sections: {}", kinds.join(" "));
    }
    report("artist facts", service.page(&View::Artist("3121".into())), |page| match &page.subject {
        Some(Item::Artist(artist)) => artist.listeners as usize,
        _ => 0,
    });
    report("queue", service.active_queue(), |queue| queue.as_ref().map_or(0, |queue| queue.track_ids.len()));
    let chart = service.page(&View::ForYou).map_or_default(|page| page.tracks());
    let lyrics = chart.iter().take(10).find_map(|track| service.lyrics(&track.id).ok().flatten());
    eprintln!(
        "lyrics: {} lines, synced {}",
        lyrics.as_ref().map_or(0, |lyrics| lyrics.lines.len()),
        lyrics.as_ref().is_some_and(Lyrics::synced)
    );
    report("source", service.audio_source("1710808", Quality::Lossless), |source| source.url.len());
    report("wave", service.start_wave(&["user:onyourwave".into()]), |batch| batch.tracks.len());
}

#[test]
#[ignore = "calls the live Yandex Music API with a real token"]
#[cfg(feature = "ynison")]
fn ynison_link() {
    let saved = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/data/token");
    let Some(token) = std::env::var("TACTUS_TOKEN").ok().or_else(|| std::fs::read_to_string(saved).ok()) else {
        eprintln!("no saved sign-in");
        return;
    };
    let identity = crate::ynison::Identity { id: "7ac0be5e7e57".into(), title: "Tactus test".into() };
    let link = crate::ynison::Link::start(token.trim().to_owned(), identity, false);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut states = 0;
    while std::time::Instant::now() < deadline {
        for event in link.take() {
            eprintln!("ynison event: {event:?}");
            assert!(!matches!(event, crate::ynison::Incoming::Unavailable(_)), "ynison refused the link");
            states += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    eprintln!("ynison: {states} events in 8 s");
}

#[test]
#[ignore = "calls the live Yandex Music API with a real token"]
fn fm_radio_plays() {
    use tactus_stream::Source;
    let saved = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/data/token");
    let Some(token) = std::env::var("TACTUS_TOKEN").ok().or_else(|| std::fs::read_to_string(saved).ok()) else {
        eprintln!("no saved sign-in");
        return;
    };
    let service = YandexService::new(token.trim(), None).unwrap();
    let page = service.page(&View::FmRadio).unwrap();
    let sizes: Vec<usize> = page.sections.iter().map(|section| section.items.len()).collect();
    eprintln!("fm sections: {sizes:?}");
    let Some(Item::Station(station)) = page.sections.first().and_then(|section| section.items.first()) else {
        panic!("no FM stations");
    };
    let source = service.audio_source(&station.seed, Quality::High).unwrap();
    assert!(source.url.contains(".m3u8"));
    let buffer = tactus_stream::fetch(&source).unwrap();
    let decoder = tactus_stream::decode(buffer.reader(), source.codec).unwrap();
    // Past the three segments playback starts with, so the live playlist has to be reloaded.
    let wanted = decoder.sample_rate().get() as usize * usize::from(decoder.channels().get()) * 25;
    let samples = decoder.take(wanted).count();
    eprintln!("{}: {samples} of {wanted} samples", station.name);
    assert_eq!(samples, wanted);
}
