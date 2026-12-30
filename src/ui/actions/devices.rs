use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceAction {
    PlayHere,
    MoveThere,
    Toggle,
    Next,
    Previous,
    Back,
    Forward,
    Faster,
    Slower,
    Repeat,
    Shuffle,
    Queue,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueueAction {
    Play,
    Remove,
    Up,
    Down,
}

fn plain(text: String) -> String {
    text.replace('&', "")
}

impl DeviceAction {
    fn label(self, device: &str, modes: Option<(bool, tactus_core::player::queue::Repeat)>) -> String {
        let (shuffle, repeat) = modes.unwrap_or_default();
        match self {
            DeviceAction::PlayHere => fl!("device-play-here"),
            DeviceAction::MoveThere => fl!("device-move-there", device = device),
            DeviceAction::Toggle => plain(fl!("menu-play-pause")),
            DeviceAction::Next => plain(fl!("menu-next")),
            DeviceAction::Previous => plain(fl!("menu-previous")),
            DeviceAction::Back => plain(fl!("menu-back")),
            DeviceAction::Forward => plain(fl!("menu-forward")),
            DeviceAction::Faster => plain(fl!("menu-speed-up")),
            DeviceAction::Slower => plain(fl!("menu-speed-down")),
            DeviceAction::Repeat => fl!("device-repeat", mode = bar::repeat_label(repeat)),
            DeviceAction::Shuffle if shuffle => fl!("device-shuffle-off"),
            DeviceAction::Shuffle => fl!("device-shuffle-on"),
            DeviceAction::Queue => fl!("device-queue"),
        }
    }
}

impl QueueAction {
    const ALL: [QueueAction; 4] = [QueueAction::Play, QueueAction::Remove, QueueAction::Up, QueueAction::Down];

    fn label(self) -> String {
        match self {
            QueueAction::Play => fl!("device-queue-play"),
            QueueAction::Remove => fl!("device-queue-remove"),
            QueueAction::Up => fl!("device-queue-up"),
            QueueAction::Down => fl!("device-queue-down"),
        }
    }
}

impl Ui {
    pub(super) fn show_devices(self: &Rc<Self>) {
        let title = fl!("menu-devices").replace('&', "");
        let (enabled, devices, active, own, problem) = {
            let player = self.player.borrow();
            (
                player.settings.ynison,
                player.devices().to_vec(),
                player.active_device().map(str::to_owned),
                player.device_id().to_owned(),
                player.ynison_problem().map(str::to_owned),
            )
        };
        if !enabled {
            return dialogs::warn(&self.frame, &fl!("devices-disabled"), &title);
        }
        if devices.is_empty() {
            let message =
                problem.map_or_else(|| fl!("devices-none"), |problem| fl!("devices-problem", problem = problem));
            return dialogs::warn(&self.frame, &message, &title);
        }
        let labels: Vec<String> = devices
            .iter()
            .map(|device| {
                let mut label = format!("{} ({})", device.title, device.kind);
                if active.as_deref() == Some(device.id.as_str()) {
                    label.push_str(&fl!("device-active"));
                }
                if device.id == own {
                    label.push_str(&fl!("device-this"));
                }
                label
            })
            .collect();
        let Some(index) = dialogs::choose(&self.frame, &fl!("devices-prompt"), &title, &labels) else {
            return;
        };
        let device = &devices[index];
        let is_active = active.as_deref() == Some(device.id.as_str());
        let actions: Vec<DeviceAction> = match (device.id == own, is_active) {
            (true, _) => Vec::new(),
            (false, true) => vec![
                DeviceAction::PlayHere,
                DeviceAction::Toggle,
                DeviceAction::Next,
                DeviceAction::Previous,
                DeviceAction::Back,
                DeviceAction::Forward,
                DeviceAction::Faster,
                DeviceAction::Slower,
                DeviceAction::Repeat,
                DeviceAction::Shuffle,
                DeviceAction::Queue,
            ],
            (false, false) => vec![DeviceAction::MoveThere],
        };
        if actions.is_empty() {
            return;
        }
        let modes = self.player.borrow().remote_modes();
        let names: Vec<String> = actions.iter().map(|action| action.label(&device.title, modes)).collect();
        let Some(choice) = dialogs::choose(&self.frame, &device.title, &title, &names) else {
            return;
        };
        let id = device.id.clone();
        self.act(|player| match actions[choice] {
            DeviceAction::PlayHere => player.play_here(),
            DeviceAction::MoveThere => player.move_to(&id),
            DeviceAction::Toggle => player.remote_toggle(),
            DeviceAction::Next => player.remote_skip(true),
            DeviceAction::Previous => player.remote_skip(false),
            DeviceAction::Back => player.remote_seek(false),
            DeviceAction::Forward => player.remote_seek(true),
            DeviceAction::Faster => player.remote_speed(true),
            DeviceAction::Slower => player.remote_speed(false),
            DeviceAction::Repeat => player.remote_repeat(),
            DeviceAction::Shuffle => player.remote_shuffle(),
            DeviceAction::Queue => {}
        });
        if actions[choice] == DeviceAction::Queue {
            self.show_remote_queue(&device.title);
        }
    }

    fn show_remote_queue(self: &Rc<Self>, device: &str) {
        let title = fl!("menu-devices").replace('&', "");
        let (mut labels, playing) = self.player.borrow().remote_queue();
        if labels.is_empty() {
            return dialogs::warn(&self.frame, &fl!("device-queue-empty", device = device), &title);
        }
        if let Some(label) = playing.and_then(|index| labels.get_mut(index)) {
            label.push_str(&fl!("device-active"));
        }
        let Some(index) = dialogs::choose(&self.frame, &fl!("device-queue"), device, &labels) else {
            return;
        };
        let names: Vec<String> = QueueAction::ALL.iter().map(|action| action.label()).collect();
        let Some(choice) = dialogs::choose(&self.frame, &labels[index], device, &names) else {
            return;
        };
        let last = labels.len() - 1;
        self.act(|player| match QueueAction::ALL[choice] {
            QueueAction::Play => player.remote_play_item(index),
            QueueAction::Remove => player.remote_remove(index),
            QueueAction::Up if index > 0 => player.remote_move(index, index - 1),
            QueueAction::Down if index < last => player.remote_move(index, index + 1),
            QueueAction::Up | QueueAction::Down => {}
        });
    }
}
