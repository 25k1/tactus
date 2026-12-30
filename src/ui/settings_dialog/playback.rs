use super::*;
use tactus_core::settings::{MAX_CROSSFADE, MAX_SPEED, MIN_SPEED, SPEED_PRECISION, round_speed};

pub(super) struct Playback {
    quality: Choice,
    device: Choice,
    devices: Vec<String>,
    speed: SpinCtrlDouble,
    spoken_speed: SpinCtrlDouble,
    crossfade: SpinCtrl,
    device_name: TextCtrl,
    flags: Flags,
}

fn speed_control(panel: &Panel, speed: f32) -> SpinCtrlDouble {
    let control = SpinCtrlDouble::builder(panel)
        .with_range(f64::from(MIN_SPEED), f64::from(MAX_SPEED))
        .with_increment(f64::from(SPEED_PRECISION))
        .with_initial_value(f64::from(speed))
        .build();
    control.set_digits(2);
    control
}

impl Playback {
    pub(super) fn new(notebook: &Notebook, old: &Settings) -> Self {
        let (panel, sizer) = page(notebook, &fl!("settings-playback"));
        let quality = field(&sizer, &panel, &fl!("settings-stream-quality"), false, || {
            quality_choice(&panel, old.stream_quality)
        });
        let devices = tactus_core::audio::devices();
        let names: Vec<String> =
            std::iter::once(fl!("settings-default-device")).chain(devices.iter().cloned()).collect();
        let current = devices.iter().position(|name| *name == old.output_device).map_or(0, |index| index + 1);
        let device = field(&sizer, &panel, &fl!("settings-output-device"), true, || choice(&panel, &names, current));
        let speed = field(&sizer, &panel, &fl!("settings-speed"), false, || speed_control(&panel, old.speed));
        let spoken_speed =
            field(&sizer, &panel, &fl!("settings-spoken-speed"), false, || speed_control(&panel, old.spoken_speed));
        let crossfade = field(&sizer, &panel, &fl!("settings-crossfade"), false, || {
            SpinCtrl::builder(&panel)
                .with_min_value(0)
                .with_max_value(i32::from(MAX_CROSSFADE))
                .with_initial_value(i32::from(old.crossfade))
                .build()
        });
        let flags = Flags::new(
            &panel,
            &sizer,
            old,
            &[
                (fl!("settings-normalize"), |s| &mut s.normalize),
                (fl!("settings-continue-wave"), |s| &mut s.continue_with_wave),
                (fl!("settings-sync-queue"), |s| &mut s.sync_queue),
                (fl!("settings-ynison"), |s| &mut s.ynison),
                (fl!("settings-ynison-quiet"), |s| &mut s.ynison_quiet),
            ],
        );
        let device_name = field(&sizer, &panel, &fl!("settings-device-name"), true, || {
            TextCtrl::builder(&panel).with_value(&old.device_name).build()
        });
        add(
            &sizer,
            &label(&panel, &fl!("settings-ynison-hint", name = tactus_core::player::ynison::default_device_name())),
        );
        panel.set_sizer(sizer, true);
        Self { quality, device, devices, speed, spoken_speed, crossfade, device_name, flags }
    }
}

impl Tab for Playback {
    fn apply(&self, settings: &mut Settings) {
        settings.stream_quality = chosen_quality(&self.quality);
        settings.output_device = selection(&self.device)
            .checked_sub(1)
            .and_then(|index| self.devices.get(index).cloned())
            .unwrap_or_default();
        let unchanged = |control: &SpinCtrlDouble, speed: f32| {
            let chosen = round_speed(control.get_value() as f32);
            if (chosen - round_speed(speed)).abs() < SPEED_PRECISION / 2.0 { speed } else { chosen }
        };
        settings.speed = unchanged(&self.speed, settings.speed);
        settings.spoken_speed = unchanged(&self.spoken_speed, settings.spoken_speed);
        settings.crossfade = u8::try_from(self.crossfade.value()).unwrap_or_default().min(MAX_CROSSFADE);
        self.device_name.get_value().trim().clone_into(&mut settings.device_name);
        self.flags.apply(settings);
    }
}
