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
