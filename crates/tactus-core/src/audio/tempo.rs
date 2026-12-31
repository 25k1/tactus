use super::sonic::Sonic;
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

const CHUNK_FRAMES: usize = 1024;
const NORMAL: f32 = 1.0;

#[derive(Clone, Debug)]
pub(super) struct Speed(Arc<AtomicU32>);

impl Default for Speed {
    fn default() -> Self {
        Self::new(NORMAL)
    }
}

impl Speed {
    pub(super) fn new(value: f32) -> Self {
        Self(Arc::new(AtomicU32::new(value.to_bits())))
    }

    pub(super) fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub(super) fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

const NO_SEEK: u64 = u64::MAX;

/// A seek the audio thread carries out on its next sample. Seeking a stream that is still downloading waits for
/// the data, so it must not happen on the thread that asked for it.
#[derive(Clone, Debug)]
pub(super) struct PendingSeek(Arc<AtomicU64>);

impl Default for PendingSeek {
    fn default() -> Self {
        Self(Arc::new(AtomicU64::new(NO_SEEK)))
    }
}

impl PendingSeek {
    pub(super) fn request(&self, position: Duration) {
        let millis = u64::try_from(position.as_millis()).unwrap_or(NO_SEEK - 1).min(NO_SEEK - 1);
        self.0.store(millis, Ordering::Release);
    }

    fn take(&self) -> Option<Duration> {
        if self.0.load(Ordering::Relaxed) == NO_SEEK {
            return None;
        }
        let millis = self.0.swap(NO_SEEK, Ordering::Acquire);
        (millis != NO_SEEK).then(|| Duration::from_millis(millis))
    }
}

fn is_normal(speed: f32) -> bool {
    (speed - NORMAL).abs() < 0.01
}

pub(super) struct Tempo<S> {
    inner: S,
    speed: Speed,
    position_ms: Arc<AtomicU64>,
    pending: PendingSeek,
    sonic: Option<Sonic>,
    channels: ChannelCount,
    rate: SampleRate,
    consumed: u64,
    input: Vec<Sample>,
    output: Vec<Sample>,
    cursor: usize,
    flushed: bool,
}

impl<S: Source> Tempo<S> {
    /// Starts at `start` by seeking on the first sample; until then the position already reads `start`.
    pub(super) fn new(
        inner: S,
        speed: Speed,
        position_ms: Arc<AtomicU64>,
        start: Duration,
        pending: PendingSeek,
    ) -> Self {
        let (channels, rate) = (inner.channels(), inner.sample_rate());
        let mut tempo = Self {
            inner,
            speed,
            position_ms,
            pending,
            sonic: None,
            channels,
            rate,
            consumed: 0,
            input: Vec::with_capacity(CHUNK_FRAMES * usize::from(channels.get())),
            output: Vec::new(),
            cursor: 0,
            flushed: false,
        };
        tempo.reset(Duration::ZERO);
        if !start.is_zero() {
            tempo.pending.request(start);
            tempo.position_ms.store(u64::try_from(start.as_millis()).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
        tempo
    }

    fn seek_pending(&mut self) {
        if let Some(position) = self.pending.take()
            && self.try_seek(position).is_err()
        {
            self.publish();
        }
    }

    fn reset(&mut self, position: Duration) {
        self.sonic = Sonic::new(self.rate.get(), self.channels.get());
        self.consumed = (position.as_secs_f64() * f64::from(self.rate.get())) as u64 * u64::from(self.channels.get());
        self.output.clear();
        self.cursor = 0;
        self.flushed = false;
        self.publish();
    }

    fn publish(&self) {
        let frames = self.consumed / u64::from(self.channels.get());
        self.position_ms.store(frames * 1000 / u64::from(self.rate.get()), Ordering::Relaxed);
    }

    fn take_input(&mut self) -> Option<Sample> {
        let sample = self.inner.next()?;
        self.consumed += 1;
        if self.consumed.is_multiple_of(u64::from(self.channels.get()) * 256) {
            self.publish();
        }
        Some(sample)
    }

    fn drain(&mut self) -> bool {
        self.cursor = 0;
        self.sonic.as_mut().is_some_and(|sonic| sonic.read(&mut self.output))
    }

    fn refill(&mut self, speed: f32) -> bool {
        let channels = usize::from(self.channels.get());
        loop {
            self.input.clear();
            while self.input.len() < CHUNK_FRAMES * channels
                && let Some(sample) = self.take_input()
            {
                self.input.push(sample);
            }
            let Some(sonic) = self.sonic.as_mut() else {
                return false;
            };
            sonic.set_speed(speed);
            if !self.input.is_empty() {
                sonic.write(&self.input);
            } else if !self.flushed {
                sonic.flush();
                self.flushed = true;
            }
            if self.drain() {
                return true;
            }
            if self.input.is_empty() {
                return false;
            }
        }
    }
}

impl<S: Source> Iterator for Tempo<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.seek_pending();
        if let Some(sample) = self.output.get(self.cursor) {
            self.cursor += 1;
            return Some(*sample);
        }
        let speed = self.speed.get();
        let normal = is_normal(speed) || self.sonic.is_none();
        if if normal { self.drain() } else { self.refill(speed) } {
            return self.next();
        }
        let sample = if normal { self.take_input() } else { None };
        if sample.is_none() {
            self.publish();
        }
        sample
    }
}

impl<S: Source> Source for Tempo<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(position)?;
        self.reset(position);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::source::SineWave;

    fn played(speed: f32, seconds: f32) -> (usize, u64) {
        let position = Arc::new(AtomicU64::new(0));
        let source = SineWave::new(440.0).take_duration(Duration::from_secs_f32(seconds));
        let tempo = Tempo::new(source, Speed::new(speed), position.clone(), Duration::ZERO, PendingSeek::default());
        let count = tempo.count();
        (count, position.load(Ordering::Relaxed))
    }

    #[test]
    fn seeks_on_the_audio_thread_and_reports_the_target_at_once() {
        let position = Arc::new(AtomicU64::new(0));
        let pending = PendingSeek::default();
        let source = SineWave::new(440.0).take_duration(Duration::from_secs(10));
        let mut tempo = Tempo::new(source, Speed::new(1.0), position.clone(), Duration::from_secs(4), pending.clone());
        assert_eq!(position.load(Ordering::Relaxed), 4000);
        let remaining = tempo.by_ref().count();
        assert!(remaining.abs_diff(6 * 48_000) < 16, "{remaining}");
        assert_eq!(position.load(Ordering::Relaxed), 10_000);

        let source = SineWave::new(440.0).take_duration(Duration::from_secs(10));
        let mut tempo = Tempo::new(source, Speed::new(1.0), position.clone(), Duration::ZERO, pending.clone());
        tempo.next();
        pending.request(Duration::from_secs(9));
        let remaining = tempo.count();
        assert!(remaining.abs_diff(48_000) < 16, "{remaining}");
        assert!(pending.take().is_none());
    }

    #[test]
    fn normal_speed_passes_audio_through() {
        let (samples, position) = played(1.0, 1.0);
        assert_eq!(samples, 48_000);
        assert_eq!(position, 1000);
    }

    #[test]
    fn double_speed_halves_the_output_and_keeps_media_time() {
        let (samples, position) = played(2.0, 1.0);
        assert!((22_000..=26_000).contains(&samples), "{samples}");
        assert_eq!(position, 1000);
    }

    #[test]
    fn slow_speed_stretches_the_output() {
        let (samples, _) = played(0.5, 1.0);
        assert!((94_000..=98_000).contains(&samples), "{samples}");
    }
}
