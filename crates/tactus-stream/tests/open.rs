use tactus_api::Codec;
use tactus_stream::{Buffer, Source};

#[test]
fn decodes_flac_in_mp4() {
    let buffer = Buffer::complete(std::fs::read("tests/fixtures/sine.m4a").unwrap());
    let opened = tactus_stream::open(&buffer, Codec::FlacMp4).unwrap();
    assert_eq!(opened.decoder.sample_rate().get(), 44_100);
    assert_eq!(opened.decoder.channels().get(), 2);
    let samples = opened.decoder.count();
    assert!((88_000..=88_400).contains(&samples), "{samples} samples");
}

fn streaminfo(bits: u8) -> [u8; 34] {
    let mut block = [0; 34];
    let field = bits - 1;
    block[12] = field >> 4;
    block[13] = (field & 0x0F) << 4;
    block
}

#[test]
fn reads_the_bit_depth_of_flac_in_mp4_and_plain_flac() {
    let mp4 = std::fs::read("tests/fixtures/sine.m4a").unwrap();
    assert_eq!(tactus_stream::source_bits(&mp4), Some(16));
    let mut flac = b"fLaC\0\0\0\x22".to_vec();
    flac.extend(streaminfo(24));
    assert_eq!(tactus_stream::source_bits(&flac), Some(24));
    assert_eq!(tactus_stream::source_bits(b"ID3\x04 mp3 data"), None);
    assert_eq!(tactus_stream::source_bits(b"fLaC\0\0"), None);
}

#[test]
fn the_head_holds_only_what_arrived() {
    let buffer = Buffer::complete(b"abcdef".to_vec());
    assert_eq!(buffer.head(4), b"abcd");
    assert_eq!(buffer.head(64), b"abcdef");
}
