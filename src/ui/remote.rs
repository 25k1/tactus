use super::view_model::{self, download_state};
use super::*;
use tactus_api::View;
use tactus_core::remote::{RemoteCommand, snapshot};

impl Ui {
    pub(super) fn handle_remote(self: &Rc<Self>, command: RemoteCommand) {
        let Ok(mut player) = self.player.try_borrow_mut() else { return };
        let unhandled = player.apply_remote(command);
        drop(player);
        self.apply_events();
        match unhandled {
            Some(RemoteCommand::Toggle) => self.execute(Command::PlayPause),
            Some(RemoteCommand::Voice { text }) => self.voice_text(&text),
            Some(RemoteCommand::Search { query }) => {
                self.browser.search.change_value(&query);
                self.run_remote_search();
            }
            Some(RemoteCommand::Download) => self.execute(Command::Download),
            Some(RemoteCommand::SpeakNowPlaying) => self.execute(Command::SpeakNowPlaying),
            Some(RemoteCommand::Show) => self.raise_window(),
            Some(RemoteCommand::Hide) => self.hide_window(),
            _ => {}
        }
    }

    fn run_remote_search(self: &Rc<Self>) {
        let query = self.browser.search.get_value();
        self.navigate(Location::Section(Section::Search), false);
        self.act(|player| player.load(&View::Search(query.trim().to_owned()), true));
        self.render(Some(0), Some(0));
    }

    fn serving(&self) -> bool {
        self.remote_server.borrow().is_some()
    }

    pub(super) fn publish_status(&self) {
        if self.serving() {
            let player = self.player.borrow();
            self.remote_hub.publish_status(snapshot::status(&player, view_model::now_playing(&player).as_deref()));
        }
    }

    pub(super) fn publish_queue(&self) {
        if self.serving() {
            self.remote_hub.publish_queue(snapshot::queue(&self.player.borrow()));
        }
    }

    pub(super) fn publish_lyrics(&self) {
        if self.serving() {
            self.remote_hub.publish_lyrics(snapshot::lyrics(&self.player.borrow()));
        }
    }

    pub(super) fn publish_downloads(&self) {
        if self.serving() {
            self.remote_hub.broadcast("downloads", snapshot::downloads(&self.player.borrow(), download_state));
        }
    }
}
