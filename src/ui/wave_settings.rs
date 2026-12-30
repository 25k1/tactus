use super::dialogs::caption;
use super::widgets::*;
use crate::i18n::fl;
use tactus_api::WaveSettings;
use tactus_api::wave::{chosen_option, chosen_seeds, wave_settings_or_built_in};
use wxdragon::prelude::*;

pub(super) fn edit(parent: &Frame, options: Option<&WaveSettings>, current: &[String]) -> Option<Vec<String>> {
    let settings = wave_settings_or_built_in(options, crate::i18n::text);
    let title = caption(&fl!("menu-wave-settings"));
    let dialog = Dialog::builder(parent, title.trim_end_matches('…')).build();
    let sizer = column();
    let choices: Vec<Choice> = settings
        .iter()
        .map(|setting| {
            let labels: Vec<String> = setting.options.iter().map(|option| option.name.clone()).collect();
            let name = if setting.name.is_empty() { setting.key.clone() } else { setting.name.clone() };
            field(&sizer, &dialog, &name, true, || choice(&dialog, &labels, chosen_option(setting, current)))
        })
        .collect();
    sizer.add(&label(&dialog, &fl!("wave-settings-hint")), 0, SizerFlag::Expand | SizerFlag::All, 8);
    let buttons = row();
    let ok = Button::builder(&dialog).with_id(ID_OK).with_label(&fl!("dialog-ok")).build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&fl!("dialog-cancel")).build();
    buttons.add(&ok, 0, SizerFlag::All, 6);
    buttons.add(&cancel, 0, SizerFlag::All, 6);
    sizer.add_sizer(&buttons, 0, SizerFlag::AlignRight | SizerFlag::All, 6);
    dialog.set_sizer_and_fit(sizer, true);
    dialog.set_escape_id(ID_CANCEL);
    ok.set_default();
    if let Some(first) = choices.first() {
        first.set_focus();
    }
    let accepted = dialog.show_modal() == ID_OK;
    let seeds = chosen_seeds(&settings, choices.iter().map(selection));
    dialog.destroy();
    accepted.then_some(seeds)
}
