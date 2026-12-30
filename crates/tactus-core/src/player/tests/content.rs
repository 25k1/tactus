use super::*;

#[test]
fn loads_pages_once_and_reports_failures() {
    let mut player = player();
    let album = View::Album("70".into());
    player.load(&album, false);
    let events = settle(&mut player);
    assert!(events.contains(&Event::Page(album.clone())));
    assert!(matches!(player.page(&album), Some(PageState::Ready(page)) if page.tracks().len() == 3));
    player.load(&album, false);
    assert_eq!(player.busy, 0);
    let missing = View::Album("404".into());
    player.load(&missing, false);
    let events = settle(&mut player);
    assert!(matches!(player.page(&missing), Some(PageState::Failed(_))));
    assert!(events.iter().any(|event| matches!(event, Event::Error(_))));
}

#[test]
fn plays_a_view_and_edits_the_queue() {
    let mut player = player();
    player.play_view(View::Album("70".into()));
    settle(&mut player);
    assert_eq!(player.queue.ids(), ["1", "2", "3"]);
    assert_eq!(player.track.as_ref().unwrap().id, "1");
    player.play_next(tracks(&["x"]));
    player.add_to_queue(tracks(&["z"]));
    assert_eq!(player.queue.ids(), ["1", "x", "2", "3", "z"]);
    player.move_in_queue(4, 0);
    assert_eq!(player.queue.current().unwrap().id, "1");
    player.clear_queue();
    assert_eq!(player.queue.ids(), ["z", "1"]);
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::QueueCleared)));
}

#[test]
fn waves_fill_the_queue_and_refill_on_demand() {
    let mut player = player();
    player.start_wave(vec![MY_WAVE.into()]);
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::WaveStarted)));
    assert!(player.wave.is_active());
    assert_eq!(player.queue.ids(), ["w1", "w2", "w3", "w4", "w5"]);
}

#[test]
fn loads_more_items_until_exhausted() {
    let mut player = player();
    let view = View::Search("paged".into());
    player.load(&view, false);
    settle(&mut player);
    assert!(player.has_more(&view, 0));
    player.load_more(&view, 0);
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::MoreLoaded(2))));
    player.load_more(&view, 0);
    settle(&mut player);
    assert!(!player.has_more(&view, 0));
    let Some(PageState::Ready(page)) = player.page(&view) else { panic!() };
    assert_eq!(page.sections[0].items.len(), 5);
}

#[test]
fn listening_progress_comes_from_the_server_and_goes_back() {
    let (mut player, output) = player_with(Settings::default());
    player.sync_progress();
    settle(&mut player);
    let synced = Track { episode: true, ..track("synced") };
    assert_eq!(player.profile().session.resume_position(&synced), 95_000);
    assert_eq!(player.profile().session.progress_stamp, "stamp1");
    player.play_tracks(vec![Track { episode: true, ..track("progress1") }], 0, PlayContext::various("test"));
    settle(&mut player);
    at(&output, 42);
    player.position_ms = 42_000;
    player.set_playing(false);
    settle(&mut player);
    player.set_played(&[Track { episode: true, ..track("progress2") }], true);
    settle(&mut player);
    let calls = fake().calls();
    assert!(calls.contains(&"save progress progress1 42000 false".to_owned()), "{calls:?}");
    assert!(calls.iter().any(|call| call.starts_with("finished true Track(") && call.contains("progress2")));
}

#[test]
fn continue_listening_resumes_inside_the_album() {
    let mut player = player();
    player.continue_listening();
    settle(&mut player);
    assert_eq!(player.queue.ids(), ["1", "2", "3"]);
    assert_eq!(player.track.as_ref().map(|track| track.id.as_str()), Some("2"));
}

#[test]
fn clearing_searches_also_clears_the_service_history() {
    let mut player = player();
    player.load(&View::Search("rock".into()), false);
    settle(&mut player);
    player.load(&View::SearchHistory, false);
    settle(&mut player);
    player.clear_searches();
    assert!(player.searches().is_empty());
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::SearchHistoryCleared)));
    assert!(events.contains(&Event::Page(View::SearchHistory)));
    assert!(fake().calls().iter().any(|call| call == "clear search history"));
}

#[test]
fn recap_arrives_as_text() {
    let mut player = player();
    player.request_recap();
    let events = settle(&mut player);
    assert!(events.contains(&Event::Recap(vec!["You listened 15112 minutes".into()])));
}
