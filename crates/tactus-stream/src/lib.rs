#![forbid(unsafe_code)]

mod buffer;
pub mod download;
mod mp4;
mod tags;
mod ts;

pub use buffer::{Buffer, Cancel, Reader};
pub use rodio::{Decoder, Source};
use std::sync::Arc;
use tactus_api::error::{Error, Result};
use tactus_api::{AudioSource, Codec};

pub struct Opened {
    pub decoder: Decoder<Reader>,
    pub cancel: Cancel,
}

pub fn fetch(source: &AudioSource) -> Result<Arc<Buffer>> {
    if let Some(path) = source.url.strip_prefix("file:") {
        return Ok(Buffer::complete(std::fs::read(path)?));
    }
    let client = tactus_net::client_for(source.proxy.as_ref());
    let buffer = Buffer::fetch(source.url.clone(), client.clone());
    if matches!(source.codec, Codec::FlacMp4 | Codec::Aac) {
        buffer.fetch_tail(source.url.clone(), client);
    }
    Ok(buffer)
}

pub fn open(buffer: &Arc<Buffer>, codec: Codec) -> Result<Opened> {
    let reader = buffer.reader();
    let cancel = reader.cancel();
    Ok(Opened { decoder: decode(reader, codec)?, cancel })
}

const STREAMINFO_BITS: usize = 12;

/// The bit depth a FLAC stream was mastered at, read from its STREAMINFO block in plain FLAC or in the
/// `dfLa` box of FLAC in MP4; rodio hands out floats and does not say.
pub fn source_bits(head: &[u8]) -> Option<u8> {
    let streaminfo = if let Some(rest) = head.strip_prefix(b"fLaC") {
        rest.get(4..)?
    } else {
        let at = head.windows(4).position(|window| window == b"dfLa")?;
        head.get(at + 12..)?
    };
    let [high, low] = [*streaminfo.get(STREAMINFO_BITS)?, *streaminfo.get(STREAMINFO_BITS + 1)?];
    Some((((high & 1) << 4) | (low >> 4)) + 1)
}

pub fn decode(reader: Reader, codec: Codec) -> Result<Decoder<Reader>> {
    let start = reader.start();
    // rodio panics when symphonia's MP4 reader gets a seekable stream without a length, and live radio can't seek.
    let seekable = (start.length.is_some() || !start.is_mp4) && !start.live;
    let mut builder = Decoder::builder().with_data(reader).with_hint(codec.extension()).with_seekable(seekable);
    if let Some(length) = start.length {
        builder = builder.with_byte_len(length);
    }
    builder.build().map_err(|error| Error::Audio(error.to_string()))
}
