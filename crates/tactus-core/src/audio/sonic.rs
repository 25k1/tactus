use sonic_rs_sys::{
    sonicCreateStream, sonicDestroyStream, sonicFlushStream, sonicReadFloatFromStream, sonicSamplesAvailable,
    sonicSetSpeed, sonicStreamStruct, sonicWriteFloatToStream,
};
use std::ptr::NonNull;

pub(super) struct Sonic {
    stream: NonNull<sonicStreamStruct>,
    channels: usize,
}

// SAFETY: a sonic stream is plain heap state with no thread affinity, and Sonic owns it exclusively.
unsafe impl Send for Sonic {}

impl Sonic {
    pub(super) fn new(rate: u32, channels: u16) -> Option<Self> {
        // SAFETY: sonicCreateStream only takes integers and returns null on failure, which is checked below.
        let stream = unsafe { sonicCreateStream(i32::try_from(rate).ok()?, i32::from(channels)) };
        NonNull::new(stream).map(|stream| Self { stream, channels: usize::from(channels.max(1)) })
    }

    pub(super) fn set_speed(&mut self, speed: f32) {
        // SAFETY: the stream is alive and exclusively borrowed while `self` is.
        unsafe { sonicSetSpeed(self.stream.as_ptr(), speed) };
    }

    pub(super) fn write(&mut self, samples: &[f32]) {
        let frames = i32::try_from(samples.len() / self.channels).unwrap_or(i32::MAX);
        if frames > 0 {
            // SAFETY: `samples` holds at least `frames * channels` floats, which is all sonic reads.
            unsafe { sonicWriteFloatToStream(self.stream.as_ptr(), samples.as_ptr(), frames) };
        }
    }

    pub(super) fn flush(&mut self) {
        // SAFETY: the stream is alive and exclusively borrowed while `self` is.
        unsafe { sonicFlushStream(self.stream.as_ptr()) };
    }

    pub(super) fn read(&mut self, output: &mut Vec<f32>) -> bool {
        // SAFETY: the stream is alive and exclusively borrowed while `self` is.
        let available = unsafe { sonicSamplesAvailable(self.stream.as_ptr()) }.max(0);
        output.clear();
        if available == 0 {
            return false;
        }
        output.resize(available as usize * self.channels, 0.0);
        // SAFETY: `output` was resized to `available * channels` floats, which is the most sonic writes.
        let read = unsafe { sonicReadFloatFromStream(self.stream.as_ptr(), output.as_mut_ptr(), available) };
        output.truncate(read.clamp(0, available) as usize * self.channels);
        !output.is_empty()
    }
}

impl Drop for Sonic {
    fn drop(&mut self) {
        // SAFETY: the stream came from sonicCreateStream and is destroyed only here, once.
        unsafe { sonicDestroyStream(self.stream.as_ptr()) };
    }
}
