use crate::session::{self, Session};
use crate::wave;
use tactus_api::error::Result;
use tactus_api::{Relation, Target, Track, View};
use tactus_winamp::SavedAccount;
use tactus_winamp::sdk::COMMAND_NEXT;
use tactus_winamp::text::text_with;
use tactus_winamp::ui::controls;
use tactus_winamp::winamp::State;
use tactus_winamp::{speech, text, tracks};

fn notice(relation: Relation, on: bool) -> &'static str {
    match (relation, on) {
        (Relation::Like, true) => "notice-liked",
        (Relation::Like, false) => "notice-unliked",
        (Relation::Dislike, true) => "notice-disliked",
        (Relation::Dislike, false) => "notice-undisliked",
    }
}

pub(crate) fn toggle(session: &'static Session, target: &Target, relation: Relation) -> Result<bool> {
    let on = !session.state().library.has(target, relation);
    session.service()?.set_relation(target, relation, on)?;
    session.state().library.apply(target, relation, on);
    if let Target::Track(track) = target {
        wave::relation_changed(session, &track.id, relation, on);
    }
    speech::say(text::text(notice(relation, on)));
    Ok(on)
}

fn with_current(action: impl FnOnce(&'static Session, String)) {
    let Some(session) = session::get() else {
        return;
    };
    match session.winamp.current_track_id() {
        Some(id) if tactus_api::is_live(&id) => speech::say(text::text("live-unavailable")),
        Some(id) => action(session, id),
        None => speech::say(text::text("winamp-not-yandex")),
    }
}

fn toggle_current(relation: Relation) {
    with_current(|session, id| {
        session::run(move || {
            let target = Target::Track(session.connection.track(&id)?);
            let on = toggle(session, &target, relation)?;
            let skip = relation == Relation::Dislike && on;
            if skip && session.winamp.current_track_id().as_deref() == Some(id.as_str()) {
                session.winamp.command(COMMAND_NEXT);
            }
            Ok(())
        });
    });
}

pub(crate) fn like_current() {
    toggle_current(Relation::Like);
}

pub(crate) fn dislike_current() {
    toggle_current(Relation::Dislike);
}

pub(crate) fn wave_from_current() {
    with_current(|_, id| wave::start(vec![format!("track:{id}")]));
}

pub(crate) fn copy_current_link() {
    with_current(|session, id| {
        let link = tracks::web_link(&Track { id, ..Track::default() });
        controls::copy(session.winamp.window(), &link);
        speech::say(text::text("notice-link-copied"));
    });
}

pub(crate) fn download_current() {
    with_current(|session, id| {
        session::run(move || {
            let track = session.connection.track(&id)?;
            crate::downloads::start(session, crate::downloads::Collection::tracks(), vec![track])
        });
    });
}

pub(crate) fn show_current() {
    with_current(|session, id| {
        let title = session.winamp.title(session.winamp.index()).unwrap_or_default();
        crate::browser::show_view(View::Track(id), title);
    });
}

pub(crate) fn next_account() {
    let Some(session) = session::get() else {
        return;
    };
    let Some(account) = session.connection.next_account() else {
        return speech::say(text::text("winamp-no-other-accounts"));
    };
    switch_account(session, &account);
}

pub(crate) fn switch_account(session: &'static Session, account: &SavedAccount) {
    let name = account.name.clone();
    let switched = session.switch_to(account, move || {
        crate::browser::account_changed();
        speech::say(text_with("status-signed-in", &[("name", &name)]));
    });
    if let Err(error) = switched {
        tactus_winamp::log::write(&error);
        speech::say(text::error(&error));
    }
}

pub(crate) fn my_wave() {
    let Some(session) = session::get() else {
        return;
    };
    let chosen = session.store().settings().wave_seeds;
    wave::start(std::iter::once(tactus_api::MY_WAVE.to_owned()).chain(chosen).collect());
}

fn describe(state: State, title: &str, position_ms: i64, length_ms: i64) -> String {
    let time = |milliseconds: i64| tactus_api::format_duration(milliseconds.max(0) as u64);
    let elapsed = if length_ms > 0 {
        text_with("winamp-time-of", &[("position", &time(position_ms)), ("length", &time(length_ms))])
    } else {
        time(position_ms)
    };
    match state {
        State::Playing => text_with("winamp-playing", &[("title", title), ("time", &elapsed)]),
        State::Paused => text_with("winamp-paused", &[("title", title), ("time", &elapsed)]),
        State::Stopped => text_with("winamp-stopped", &[("title", title)]),
    }
}

pub(crate) fn say_now_playing() {
    let Some(session) = session::get() else {
        return;
    };
    let winamp = session.winamp;
    let message = match winamp.title(winamp.index()).filter(|_| !winamp.is_empty()) {
        Some(title) => describe(winamp.state(), &title, winamp.position_ms(), winamp.length_ms()),
        None => text::text("winamp-playlist-empty"),
    };
    speech::say(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_current_track_and_position() {
        assert_eq!(describe(State::Playing, "Кино - Блюз", 83_000, 225_000), "Now playing: Кино - Блюз, 1:23 of 3:45");
        assert_eq!(describe(State::Paused, "Intro", 5_000, -1), "Paused: Intro, 0:05");
        assert_eq!(describe(State::Stopped, "Intro", -1, 60_000), "Stopped: Intro");
    }
}
