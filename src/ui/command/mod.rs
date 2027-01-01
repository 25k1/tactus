use super::navigation::Section;
use super::view_model::ItemAction;
use crate::i18n::fl;
use tactus_api::Capabilities;
use tactus_core::hotkey::GlobalAction;
use tactus_core::player::SleepTimer;
use wxdragon::prelude::*;

mod keys;
mod menu;

pub(super) use keys::*;
pub(super) use menu::*;

const COMMAND_BASE: Id = 1000;
const SECTION_BASE: Id = 1100;
const SLEEP_BASE: Id = 1150;
const ACCOUNT_BASE: Id = 1160;
const ACTION_BASE: Id = 1200;
const PLAYLIST_BASE: Id = 1400;

macro_rules! commands {
    (@key) => { None };
    (@key $key:literal) => { Some($key) };
    (@requires) => { Capabilities::NONE };
    (@requires $requires:ident) => { Capabilities::$requires };
    ($($command:ident: $label:literal $(, key $key:literal)? $(, requires $requires:ident)?;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Command {
            $($command,)*
        }

        impl Command {
            const ALL: [Command; [$(stringify!($command)),*].len()] = [$(Command::$command,)*];

            pub(crate) fn label(self) -> String {
                match self {
                    $(Command::$command => fl!($label),)*
                }
            }

            #[cfg(test)]
            fn label_key(self) -> &'static str {
                match self {
                    $(Command::$command => $label,)*
                }
            }

            pub(crate) fn requires(self) -> Capabilities {
                match self {
                    $(Command::$command => commands!(@requires $($requires)?),)*
                }
            }

            fn default_key(self) -> Option<&'static str> {
                match self {
                    $(Command::$command => commands!(@key $($key)?),)*
                }
            }
        }
    };
}

commands! {
    NewPlaylist: "menu-new-playlist", key "Ctrl+N";
    OpenLink: "menu-open-link", key "Ctrl+O";
    PromoCode: "menu-promo-code", requires PROMO_CODES;
    AddAccount: "menu-add-account";
    SwitchAccount: "menu-switch-account", key "Ctrl+Shift+T";
    RenameAccount: "menu-rename-account";
    AccountOptions: "menu-account-options";
    AccountDetails: "menu-account-details", requires ACCOUNT_SETTINGS;
    FamilyInvite: "menu-family-invite", requires ACCOUNT_SETTINGS;
    Recap: "menu-recap", requires RECAP;
    SignOut: "menu-sign-out";
    Settings: "menu-settings", key "Ctrl+,";
    Hide: "menu-hide", key "Ctrl+M";
    Quit: "menu-quit", key "Ctrl+Q";
    PlayPause: "menu-play-pause", key "Ctrl+P";
    Stop: "menu-stop", key "Ctrl+.";
    Next: "menu-next", key "Ctrl+F";
    Previous: "menu-previous", key "Ctrl+B";
    SeekForward: "menu-forward", key "Ctrl+Shift+F";
    SeekBack: "menu-back", key "Ctrl+Shift+B";
    VolumeUp: "menu-volume-up", key "Ctrl+Up";
    VolumeDown: "menu-volume-down", key "Ctrl+Down";
    SpeedUp: "menu-speed-up", key "Ctrl+Shift+Up";
    SpeedDown: "menu-speed-down", key "Ctrl+Shift+Down";
    SpeedReset: "menu-speed-reset", key "Ctrl+Shift+0";
    Shuffle: "menu-shuffle", key "Ctrl+H";
    Repeat: "menu-repeat", key "Ctrl+R";
    NowPlaying: "menu-now-playing", key "Ctrl+I";
    SpeakNowPlaying: "menu-speak-now-playing", key "Ctrl+Shift+N";
    TrackInfo: "menu-track-info", key "Ctrl+Shift+I";
    Like: "menu-like", key "Ctrl+L";
    Dislike: "menu-dislike", key "Ctrl+Shift+L", requires DISLIKE;
    AddToPlaylist: "menu-add-to-playlist", key "Ctrl+Shift+P";
    Download: "menu-download", key "Ctrl+D", requires DOWNLOAD;
    CancelDownloads: "menu-cancel-downloads", requires DOWNLOAD;
    Wave: "menu-radio", key "Ctrl+Shift+W", requires WAVE;
    MyWave: "menu-my-wave", requires WAVE;
    WaveSettings: "menu-wave-settings", key "Ctrl+Shift+V", requires WAVE;
    LastWave: "menu-last-wave", key "Ctrl+Shift+Y", requires WAVE;
    ContinueListening: "menu-continue-listening", key "Ctrl+Shift+J", requires PODCASTS;
    OnAir: "menu-on-air";
    LikeWave: "menu-like-wave", key "Ctrl+Shift+X", requires WAVE;
    NewJointWave: "menu-new-joint-wave", requires WAVE;
    SpinWheel: "menu-spin-wheel", requires WAVE;
    ResetLastWave: "menu-reset-last-wave", requires WAVE;
    Similar: "menu-similar", key "Ctrl+Shift+S";
    GoToAlbum: "menu-go-to-album", key "Ctrl+Shift+A";
    GoToArtist: "menu-go-to-artist", key "Ctrl+Shift+R";
    CopyLink: "menu-copy-link", key "Ctrl+Shift+C";
    Back: "menu-go-back", key "Alt+Left";
    Forward: "menu-go-forward", key "Alt+Right";
    RecentPlaces: "menu-recent-places", key "F7";
    Refresh: "menu-refresh", key "F5";
    NextPane: "menu-next-pane", key "F6";
    FocusSearch: "menu-focus-search", key "Ctrl+E";
    SearchHistory: "menu-search-history", key "Ctrl+Shift+G", requires SEARCH_HISTORY;
    FocusFilter: "menu-focus-filter", key "Ctrl+Shift+E";
    OpenUser: "menu-open-user", key "Ctrl+Shift+U";
    MoveUp: "menu-move-up", key "Alt+Up";
    MoveDown: "menu-move-down", key "Alt+Down";
    Remove: "menu-remove";
    Shortcuts: "menu-shortcuts", key "F1";
    OpenDataFolder: "menu-open-data-folder";
    OpenLog: "menu-open-log";
    CheckUpdates: "menu-check-updates";
    About: "menu-about";
    Undo: "menu-undo", key "Ctrl+Z";
    SelectAll: "menu-select-all", key "Ctrl+A";
    Find: "menu-find-command", key "Ctrl+Shift+K";
    Devices: "menu-devices", key "Ctrl+Shift+D";
    PlayerControls: "menu-player-controls", key "Ctrl+Shift+H";
    MiniPlayer: "menu-mini-player", key "Ctrl+Shift+M";
    Listen: "menu-listen";
    VoiceHelp: "menu-voice-help";
    ToggleWindow: "tray-show";
}

impl Command {
    pub(crate) fn id(self) -> Id {
        COMMAND_BASE + Self::ALL.iter().position(|command| *command == self).unwrap_or_default() as Id
    }

    pub(crate) fn from_global(action: GlobalAction) -> Command {
        match action {
            GlobalAction::PlayPause => Command::PlayPause,
            GlobalAction::Stop => Command::Stop,
            GlobalAction::Next => Command::Next,
            GlobalAction::Previous => Command::Previous,
            GlobalAction::SeekForward => Command::SeekForward,
            GlobalAction::SeekBack => Command::SeekBack,
            GlobalAction::VolumeUp => Command::VolumeUp,
            GlobalAction::VolumeDown => Command::VolumeDown,
            GlobalAction::Like => Command::Like,
            GlobalAction::Dislike => Command::Dislike,
            GlobalAction::Wave => Command::Wave,
            GlobalAction::NowPlaying => Command::SpeakNowPlaying,
            GlobalAction::ShowWindow => Command::ToggleWindow,
            GlobalAction::Voice => Command::Listen,
        }
    }
}
