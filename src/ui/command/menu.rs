use super::*;

pub(crate) const PLAYLIST_LIMIT: usize = 300;
pub(crate) const ACCOUNT_LIMIT: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuId {
    Command(Command),
    Section(Section),
    Action(ItemAction),
    Playlist(usize),
    Sleep(SleepChoice),
    Account(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SleepChoice {
    Off,
    Timer(SleepTimer),
    Custom,
}

impl SleepChoice {
    pub(crate) const ALL: [SleepChoice; 9] = [
        SleepChoice::Off,
        SleepChoice::Timer(SleepTimer::Minutes(15)),
        SleepChoice::Timer(SleepTimer::Minutes(30)),
        SleepChoice::Timer(SleepTimer::Minutes(45)),
        SleepChoice::Timer(SleepTimer::Minutes(60)),
        SleepChoice::Timer(SleepTimer::Minutes(90)),
        SleepChoice::Timer(SleepTimer::EndOfTrack),
        SleepChoice::Timer(SleepTimer::EndOfQueue),
        SleepChoice::Custom,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|choice| *choice == self).unwrap_or_default()
    }

    fn label(self) -> String {
        match self {
            SleepChoice::Off => fl!("sleep-off"),
            SleepChoice::Timer(SleepTimer::Minutes(minutes)) => fl!("sleep-minutes", minutes = minutes),
            SleepChoice::Timer(SleepTimer::EndOfTrack) => fl!("sleep-end-of-track"),
            SleepChoice::Timer(SleepTimer::EndOfQueue) => fl!("sleep-end-of-queue"),
            SleepChoice::Custom => fl!("sleep-custom"),
        }
    }
}

impl MenuId {
    pub(crate) fn id(self) -> Id {
        match self {
            MenuId::Command(command) => command.id(),
            MenuId::Section(section) => SECTION_BASE + section.index() as Id,
            MenuId::Action(action) => ACTION_BASE + action.index() as Id,
            MenuId::Playlist(index) => PLAYLIST_BASE + index as Id,
            MenuId::Sleep(choice) => SLEEP_BASE + choice.index() as Id,
            MenuId::Account(index) => ACCOUNT_BASE + index as Id,
        }
    }

    pub(crate) fn from_id(id: Id) -> Option<MenuId> {
        let offset = |base: Id| usize::try_from(id - base).ok();
        match id {
            id if id >= PLAYLIST_BASE => {
                offset(PLAYLIST_BASE).filter(|index| *index < PLAYLIST_LIMIT).map(MenuId::Playlist)
            }
            id if id >= ACTION_BASE => {
                offset(ACTION_BASE).and_then(|index| ItemAction::ALL.get(index)).copied().map(MenuId::Action)
            }
            id if id >= ACCOUNT_BASE => {
                offset(ACCOUNT_BASE).filter(|index| *index < ACCOUNT_LIMIT).map(MenuId::Account)
            }
            id if id >= SLEEP_BASE => {
                offset(SLEEP_BASE).and_then(|index| SleepChoice::ALL.get(index)).copied().map(MenuId::Sleep)
            }
            id if id >= SECTION_BASE => {
                offset(SECTION_BASE).and_then(|index| Section::ALL.get(index)).copied().map(MenuId::Section)
            }
            id if id >= COMMAND_BASE => {
                offset(COMMAND_BASE).and_then(|index| Command::ALL.get(index)).copied().map(MenuId::Command)
            }
            _ => None,
        }
    }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&&")
}

pub(crate) fn menu_text(label: String, key: Option<String>) -> String {
    match key {
        Some(key) => format!("{label}\t{key}"),
        None => label,
    }
}

pub(crate) fn command_menu(keys: &Keymap, commands: &[Option<Command>], available: Capabilities) -> Menu {
    let menu = Menu::builder().build();
    for command in commands {
        match command {
            Some(command) if !available.contains(command.requires()) => {}
            Some(command) => {
                let kind = if *command == Command::Shuffle { ItemKind::Check } else { ItemKind::Normal };
                let text = menu_text(command.label(), keys.key(Binding::Command(*command)));
                menu.append(command.id(), &text, "", kind);
            }
            None => {
                menu.append_separator();
            }
        }
    }
    menu
}

pub(crate) const PLAYER_MENU: [Option<Command>; 26] = {
    use Command::*;
    [
        Some(PlayPause),
        Some(Stop),
        Some(Previous),
        Some(Next),
        None,
        Some(Like),
        Some(Dislike),
        Some(Wave),
        Some(Similar),
        Some(AddToPlaylist),
        Some(Download),
        None,
        Some(NowPlaying),
        Some(TrackInfo),
        Some(GoToAlbum),
        Some(GoToArtist),
        Some(CopyLink),
        None,
        Some(SpeedDown),
        Some(SpeedUp),
        Some(SpeedReset),
        Some(Shuffle),
        Some(Repeat),
        None,
        Some(PlayerControls),
        Some(MiniPlayer),
    ]
};

pub(crate) struct AccountMenu {
    pub labels: Vec<String>,
    pub active: Option<usize>,
    pub capabilities: Capabilities,
}

fn account_menu(keys: &Keymap, accounts: &AccountMenu) -> Menu {
    use Command::*;
    let menu = Menu::builder().build();
    for (index, label) in accounts.labels.iter().enumerate().take(ACCOUNT_LIMIT) {
        let key = keys.key(Binding::Account(index));
        menu.append(MenuId::Account(index).id(), &menu_text(escape(label), key), "", ItemKind::Radio);
        menu.check_item(MenuId::Account(index).id(), accounts.active == Some(index));
    }
    if !accounts.labels.is_empty() {
        menu.append_separator();
    }
    let signed_in = accounts.active.is_some();
    let shown =
        |command: &Command| (signed_in || *command == AddAccount) && accounts.capabilities.contains(command.requires());
    for command in ACCOUNT_COMMANDS.into_iter().filter(shown) {
        menu.append(
            command.id(),
            &menu_text(command.label(), keys.key(Binding::Command(command))),
            "",
            ItemKind::Normal,
        );
    }
    menu
}

const ACCOUNT_COMMANDS: [Command; 8] = [
    Command::AddAccount,
    Command::SwitchAccount,
    Command::RenameAccount,
    Command::AccountOptions,
    Command::AccountDetails,
    Command::Recap,
    Command::FamilyInvite,
    Command::SignOut,
];

/// The commands of each menu by title key, in order; `None` is a separator. The Accounts menu also lists the
/// accounts, the Go menu starts with the sections and the Playback menu ends with the sleep timer.
fn menu_layout() -> [(&'static str, Vec<Option<Command>>); 7] {
    use Command::*;
    [
        (
            "menu-file",
            vec![
                Some(NewPlaylist),
                Some(OpenLink),
                None,
                Some(Settings),
                Some(PromoCode),
                None,
                Some(Hide),
                Some(Quit),
            ],
        ),
        (
            "menu-edit",
            vec![
                Some(Undo),
                None,
                Some(SelectAll),
                Some(FocusFilter),
                None,
                Some(MoveUp),
                Some(MoveDown),
                Some(Remove),
                None,
                Some(Find),
                Some(Listen),
            ],
        ),
        (
            "menu-playback",
            vec![
                Some(PlayPause),
                Some(Stop),
                Some(Next),
                Some(Previous),
                None,
                Some(SeekForward),
                Some(SeekBack),
                Some(VolumeUp),
                Some(VolumeDown),
                None,
                Some(SpeedUp),
                Some(SpeedDown),
                Some(SpeedReset),
                None,
                Some(Shuffle),
                Some(Repeat),
                None,
                Some(ContinueListening),
                Some(OnAir),
                None,
                Some(Devices),
                Some(PlayerControls),
                Some(MiniPlayer),
            ],
        ),
        (
            "menu-waves",
            vec![
                Some(MyWave),
                Some(LastWave),
                Some(LikeWave),
                Some(SpinWheel),
                None,
                Some(NewJointWave),
                None,
                Some(WaveSettings),
                Some(ResetLastWave),
            ],
        ),
        (
            "menu-track",
            vec![
                Some(NowPlaying),
                Some(SpeakNowPlaying),
                Some(TrackInfo),
                None,
                Some(Like),
                Some(Dislike),
                Some(AddToPlaylist),
                Some(Download),
                Some(CancelDownloads),
                None,
                Some(Wave),
                Some(Similar),
                Some(GoToAlbum),
                Some(GoToArtist),
                Some(CopyLink),
            ],
        ),
        (
            "menu-go",
            [Back, Forward, RecentPlaces, Refresh, NextPane, FocusSearch, SearchHistory, OpenUser].map(Some).to_vec(),
        ),
        (
            "menu-help",
            vec![
                Some(Shortcuts),
                Some(VoiceHelp),
                None,
                Some(OpenDataFolder),
                Some(OpenLog),
                None,
                Some(CheckUpdates),
                Some(About),
            ],
        ),
    ]
}

pub(crate) fn menu_bar(keys: &Keymap, accounts: &AccountMenu) -> MenuBar {
    let mut bar = MenuBar::builder();
    for (title, commands) in menu_layout() {
        let menu = command_menu(keys, &commands, accounts.capabilities);
        match title {
            "menu-playback" => {
                let sleep = Menu::builder().build();
                for choice in SleepChoice::ALL {
                    sleep.append(MenuId::Sleep(choice).id(), &choice.label(), "", ItemKind::Normal);
                }
                menu.append_separator();
                menu.append_submenu(sleep, &fl!("menu-sleep"), "");
            }
            "menu-go" => {
                for (position, section) in Section::ALL.into_iter().enumerate() {
                    let text = menu_text(escape(&section.label()), keys.key(Binding::Section(section)));
                    menu.insert(position, MenuId::Section(section).id(), &text, "", ItemKind::Normal);
                }
                menu.insert_separator(Section::ALL.len());
            }
            _ => {}
        }
        bar = bar.append(menu, &crate::i18n::text(title));
        if title == "menu-file" {
            bar = bar.append(account_menu(keys, accounts), &fl!("menu-accounts"));
        }
    }
    bar.build()
}

pub(super) fn plain(label: &str) -> String {
    label.replace("&&", "\0").replace('&', "").replace('\0', "&").trim_end_matches('…').to_owned()
}

pub(crate) fn shortcuts(keys: &Keymap, global: &[(GlobalAction, String)]) -> String {
    let line = |label: &str, key: &str| format!("{}: {key}", plain(label));
    let mut lines: Vec<String> =
        Binding::all().into_iter().filter_map(|binding| Some(line(&binding.label(), &keys.key(binding)?))).collect();
    if !global.is_empty() {
        lines.push(String::new());
        lines.push(fl!("shortcuts-global"));
        lines.extend(global.iter().map(|(action, key)| line(&Command::from_global(*action).label(), key)));
    }
    lines.push(String::new());
    lines.push(fl!("shortcuts-list"));
    lines.extend(LIST_KEYS.iter().map(|(key, command)| line(&command.label(), key)));
    lines.push(line(&fl!("shortcut-jump"), "1–9"));
    lines.join("\r\n")
}

pub(crate) fn searchable(keys: &Keymap) -> Vec<(String, MenuId)> {
    let sleep = plain(&fl!("menu-sleep"));
    Binding::all()
        .into_iter()
        .map(|binding| {
            let label = match keys.key(binding) {
                Some(key) => format!("{} ({key})", binding.label()),
                None => binding.label(),
            };
            (label, binding.menu_id())
        })
        .chain(
            SleepChoice::ALL.into_iter().map(|choice| (format!("{sleep}: {}", choice.label()), MenuId::Sleep(choice))),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use i18n_embed::unic_langid::LanguageIdentifier;

    fn mnemonic(label: &str) -> Option<char> {
        let mut chars = label.chars();
        while let Some(c) = chars.next() {
            if c == '&' {
                match chars.next() {
                    Some('&') => {}
                    next => return next.map(|c| c.to_lowercase().next().unwrap_or(c)),
                }
            }
        }
        None
    }

    #[test]
    fn every_menu_has_unique_mnemonics_in_every_language() {
        let mut menus: Vec<(&str, Vec<&str>)> = menu_layout()
            .iter()
            .map(|(title, commands)| (*title, commands.iter().flatten().map(|command| command.label_key()).collect()))
            .collect();
        menus
            .iter_mut()
            .find(|(title, _)| *title == "menu-playback")
            .into_iter()
            .for_each(|(_, keys)| keys.push("menu-sleep"));
        menus.push(("menu-accounts", ACCOUNT_COMMANDS.map(Command::label_key).to_vec()));
        let titles: Vec<&str> = menus.iter().map(|(title, _)| *title).collect();
        menus.push(("menu bar", titles));
        menus.push(("player menu", PLAYER_MENU.iter().flatten().map(|command| command.label_key()).collect()));
        let mut problems = Vec::new();
        for code in ["en", "ka", "ru"] {
            let loader = crate::i18n::LOADER.select_languages(&[&code.parse::<LanguageIdentifier>().unwrap()]);
            for (menu, keys) in &menus {
                let mut seen: Vec<(char, &str)> = Vec::new();
                for key in keys {
                    match mnemonic(&loader.get(key)) {
                        None => problems.push(format!("{code} {menu}: {key} has no mnemonic")),
                        Some(letter) => match seen.iter().find(|(used, _)| *used == letter) {
                            Some((_, other)) => {
                                problems.push(format!("{code} {menu}: {key} and {other} share &{letter}"));
                            }
                            None => seen.push((letter, key)),
                        },
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn menu_ids_round_trip() {
        for command in Command::ALL {
            assert_eq!(MenuId::from_id(command.id()), Some(MenuId::Command(command)));
        }
        for section in Section::ALL {
            assert_eq!(MenuId::from_id(MenuId::Section(section).id()), Some(MenuId::Section(section)));
        }
        for action in ItemAction::ALL {
            assert_eq!(MenuId::from_id(MenuId::Action(action).id()), Some(MenuId::Action(action)));
        }
        assert_eq!(MenuId::from_id(MenuId::Playlist(5).id()), Some(MenuId::Playlist(5)));
        for choice in SleepChoice::ALL {
            assert_eq!(MenuId::from_id(MenuId::Sleep(choice).id()), Some(MenuId::Sleep(choice)));
        }
        assert!(SLEEP_BASE + (SleepChoice::ALL.len() as Id) < ACTION_BASE);
        assert_eq!(MenuId::from_id(5), None);
        assert!(Command::ALL.len() < (SECTION_BASE - COMMAND_BASE) as usize);
    }

    #[test]
    fn shortcuts_list_every_accelerator() {
        let text = shortcuts(&Keymap::default(), &[(GlobalAction::PlayPause, "Ctrl+Alt+Shift+P".into())]);
        assert!(text.contains("F1") && text.contains("Ctrl+Alt+Shift+P"));
        assert!(text.contains("Ctrl+Shift+9") && text.contains("Delete"));
        assert!(!text.contains('&'));
        assert_eq!(plain("Rock && &roll…"), "Rock & roll");
    }
}
