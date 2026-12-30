use crate::session;
use tactus_api::WaveSetting;
use tactus_api::wave::{chosen_option, chosen_seeds, wave_settings_or_built_in};
use tactus_winamp::text::{self, text};
use tactus_winamp::ui::controls;
use tactus_winamp::ui::dialog::{self, CANCEL, Layout, OK, Page};
use tactus_winamp::winamp;
use windows_sys::Win32::Foundation::HWND;

const WIDTH: i32 = 360;
const FIRST_CHOICE: u16 = 100;

struct WaveSettings {
    settings: Vec<WaveSetting>,
    seeds: Vec<String>,
    choices: Vec<HWND>,
}

impl Page for WaveSettings {
    fn build(&mut self, layout: &mut Layout) -> HWND {
        self.choices = self
            .settings
            .iter()
            .zip(FIRST_CHOICE..)
            .map(|(setting, id)| {
                let choice = layout.line(&setting.name, |parent| controls::combo(parent, id));
                let names: Vec<String> = setting.options.iter().map(|option| option.name.clone()).collect();
                controls::fill_combo(choice, &names, chosen_option(setting, &self.seeds));
                choice
            })
            .collect();
        layout.note(&text("wave-settings-hint"));
        layout.buttons(&[(OK, &text("dialog-ok")), (CANCEL, &text("dialog-cancel"))]);
        self.choices.first().copied().unwrap_or_default()
    }

    fn accept(&mut self, dialog: HWND) -> bool {
        let chosen = self.choices.iter().map(|choice| controls::combo_selection(*choice).unwrap_or(usize::MAX));
        let seeds = chosen_seeds(&self.settings, chosen);
        let Some(session) = session::get() else {
            return true;
        };
        match session.store().update_settings(|settings| settings.wave_seeds = seeds) {
            Ok(()) => true,
            Err(error) => {
                winamp::message(dialog, &text::error(&error));
                false
            }
        }
    }
}

pub(crate) fn show(owner: HWND) {
    let Some(session) = session::get() else {
        return;
    };
    let mut page = WaveSettings {
        settings: wave_settings_or_built_in(None, text),
        seeds: session.store().settings().wave_seeds,
        choices: Vec::new(),
    };
    dialog::show(owner, &text::plain(&text("winamp-wave-settings")).replace('…', ""), WIDTH, &mut page);
}
