pub mod equalizer;
#[cfg(test)]
pub mod mock;
mod output;
#[expect(unsafe_code, reason = "binds the sonic C library")]
mod sonic;
mod tempo;

pub use equalizer::{BANDS, Gains, Preset};
pub use output::RodioOutput;
use rodio::Source;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use std::sync::Arc;
use std::time::Duration;
use tactus_api::error::Result;
use tactus_api::{AudioSource, Codec, Loudness};
use tactus_stream::{Buffer, Cancel};

const TARGET_LOUDNESS: f32 = -14.0;
const PEAK_CEILING: f32 = -1.0;
const MAX_BOOST_DB: f32 = 10.0;

pub type Track = Box<dyn Source + Send>;

pub struct Loaded {
    source: Track,
    replay: Option<(Arc<Buffer>, Codec)>,
    cancel: Option<Cancel>,
}

impl Loaded {
    pub fn from_source(source: Track) -> Self {
        Self { source, replay: None, cancel: None }
    }

    fn reload((buffer, codec): (Arc<Buffer>, Codec)) -> Result<Loaded> {
        let opened = tactus_stream::open(&buffer, codec)?;
        Ok(Loaded { source: Box::new(opened.decoder), replay: Some((buffer, codec)), cancel: Some(opened.cancel) })
    }

    pub fn failed(&self) -> bool {
        self.replay.as_ref().is_some_and(|(buffer, _)| buffer.failed())
    }
}

pub type Loader = Arc<dyn Fn(&AudioSource) -> Result<Loaded> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub playing: bool,
    pub at: Duration,
    pub gain: f32,
    pub fade: Duration,
}

impl Start {
    pub fn new(playing: bool, at: Duration, gain: f32) -> Self {
        Self { playing, at, gain, fade: Duration::ZERO }
    }
}

pub trait Output {
    fn start(&mut self, track: Loaded, start: Start) -> Result<()>;
    fn restart(&mut self, start: Start) -> Result<()>;
    fn stop(&mut self);
    fn is_loaded(&self) -> bool;
    fn set_playing(&mut self, playing: bool);
    fn position(&self) -> Duration;
    fn seek(&mut self, position: Duration);
    fn finished(&self) -> bool;
    fn failed(&self) -> bool;
    fn set_volume(&mut self, volume: u8);
    fn set_speed(&mut self, speed: f32);
    fn set_equalizer(&mut self, gains: &Gains);
    fn set_device(&mut self, device: &str) -> Result<()>;
    fn fade_out(&mut self, duration: Duration);
    fn tick(&mut self);
}

pub fn load(source: &AudioSource) -> Result<Loaded> {
    Loaded::reload((tactus_stream::fetch(source)?, source.codec))
}

pub fn loader() -> Loader {
    Arc::new(load)
}

fn names<D: DeviceTrait, E>(devices: std::result::Result<impl Iterator<Item = D>, E>) -> Vec<String> {
    devices.map_or_default(|devices| {
        devices.filter_map(|device| Some(device.description().ok()?.name().to_owned())).collect()
    })
}

pub fn devices() -> Vec<String> {
    names(rodio::cpal::default_host().output_devices())
}

pub fn input_devices() -> Vec<String> {
    names(rodio::cpal::default_host().input_devices())
}

pub fn normalization_gain(loudness: Option<Loudness>) -> f32 {
    let Some(loudness) = loudness else {
        return 1.0;
    };
    let gain_db = (TARGET_LOUDNESS - loudness.integrated).min(PEAK_CEILING - loudness.peak).clamp(-20.0, MAX_BOOST_DB);
    10f32.powf(gain_db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decibels(gain: f32) -> f32 {
        20.0 * gain.log10()
    }

    #[test]
    fn normalizes_loud_and_quiet_tracks() {
        assert_eq!(normalization_gain(None), 1.0);
        let loud = normalization_gain(Some(Loudness { integrated: -8.0, peak: 0.5 }));
        assert!((decibels(loud) + 6.0).abs() < 0.01);
        let quiet = normalization_gain(Some(Loudness { integrated: -24.0, peak: -12.0 }));
        assert!((decibels(quiet) - 10.0).abs() < 0.01);
        let peaky = normalization_gain(Some(Loudness { integrated: -20.0, peak: -3.0 }));
        assert!((decibels(peaky) - 2.0).abs() < 0.01);
    }
}
