use std::ffi::c_int;
use tactus_winamp::Winamp;
use tactus_winamp::sdk::{InModule, OutModule};

macro_rules! call {
    ($function:expr, $fallback:expr $(, $argument:expr)*) => {
        match $function {
            // SAFETY: each function pointer comes from Winamp with the signature the SDK declares, and the call passes arguments of those types.
            Some(function) => unsafe { function($($argument),*) },
            None => $fallback,
        }
    };
}

#[derive(Clone, Copy)]
pub(crate) struct Host(*mut InModule);

// SAFETY: Host only points at the MODULE static, which lives as long as the DLL; see the Sync note on Exported.
unsafe impl Send for Host {}

impl Host {
    pub(crate) fn get() -> Self {
        Self(crate::MODULE.get())
    }

    fn module(&self) -> &InModule {
        // SAFETY: MODULE is a static, so the pointer is always valid, and Winamp doesn't write it after init.
        unsafe { &*self.0 }
    }

    pub(crate) fn winamp(&self) -> Winamp {
        Winamp::new(self.module().main_window)
    }

    pub(crate) fn output(&self) -> Option<Output> {
        let output = self.module().out;
        (!output.is_null()).then_some(Output(output))
    }

    pub(crate) fn visual_init(&self, latency: c_int, rate: c_int) {
        call!(self.module().sa_vsa_init, (), latency, rate);
    }

    pub(crate) fn visual_deinit(&self) {
        call!(self.module().sa_vsa_deinit, ());
    }

    pub(crate) fn visual_info(&self, rate: c_int, channels: c_int) {
        call!(self.module().vsa_set_info, (), rate, channels);
    }

    pub(crate) fn info(&self, kilobits: c_int, kilohertz: c_int, stereo: bool) {
        call!(self.module().set_info, (), kilobits, kilohertz, c_int::from(stereo), 1);
    }

    pub(crate) fn add_pcm(&self, samples: &mut [u8], channels: usize, bits: u8, time: c_int) {
        let module = self.module();
        let (data, channels, bits) = (samples.as_mut_ptr().cast(), channels as c_int, c_int::from(bits));
        call!(module.sa_add_pcm, (), data, channels, bits, time);
        call!(module.vsa_add_pcm, (), data, channels, bits, time);
    }

    pub(crate) fn dsp_active(&self) -> bool {
        call!(self.module().dsp_is_active, 0) != 0
    }

    /// Runs the DSP over packed samples of `bits` bits; the buffer must leave room for DSPs that add frames.
    pub(crate) fn process(&self, samples: &mut [u8], frames: usize, channels: usize, rate: u32, bits: u8) -> usize {
        if !self.dsp_active() {
            return frames;
        }
        let (data, count) = (samples.as_mut_ptr().cast(), frames as c_int);
        let produced = call!(
            self.module().dsp_do_samples,
            count,
            data,
            count,
            c_int::from(bits),
            channels as c_int,
            rate as c_int
        );
        (produced.max(0) as usize).min(samples.len() / (channels * usize::from(bits / 8)))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Output(*mut OutModule);

// SAFETY: the input SDK has the decode thread call the output plugin, and Winamp keeps that plugin loaded while it plays.
unsafe impl Send for Output {}

impl Output {
    fn module(&self) -> &OutModule {
        // SAFETY: the pointer was non-null when taken, and Winamp keeps the output module loaded during playback.
        unsafe { &*self.0 }
    }

    pub(crate) fn open(&self, rate: c_int, channels: c_int, bits: u8) -> c_int {
        call!(self.module().open, -1, rate, channels, c_int::from(bits), -1, -1)
    }

    pub(crate) fn close(&self) {
        call!(self.module().close, ());
    }

    pub(crate) fn write(&self, samples: &[u8]) {
        call!(self.module().write, 0, samples.as_ptr().cast_mut().cast(), samples.len() as c_int);
    }

    pub(crate) fn can_write(&self) -> usize {
        call!(self.module().can_write, 0).max(0) as usize
    }

    pub(crate) fn is_playing(&self) -> bool {
        call!(self.module().is_playing, 0) != 0
    }

    pub(crate) fn pause(&self, paused: bool) {
        call!(self.module().pause, 0, c_int::from(paused));
    }

    pub(crate) fn set_volume(&self, volume: c_int) {
        call!(self.module().set_volume, (), volume);
    }

    pub(crate) fn set_pan(&self, pan: c_int) {
        call!(self.module().set_pan, (), pan);
    }

    pub(crate) fn flush(&self, time: c_int) {
        call!(self.module().flush, (), time);
    }

    pub(crate) fn output_time(&self) -> c_int {
        call!(self.module().output_time, 0)
    }

    pub(crate) fn written_time(&self) -> c_int {
        call!(self.module().written_time, 0)
    }
}
