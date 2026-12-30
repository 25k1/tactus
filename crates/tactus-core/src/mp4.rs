const FLAC_MARKER: &[u8] = b"fLaC";
const AUDIO_SAMPLE_ENTRY: usize = 28;
const FULL_BOX: usize = 4;

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32_at(data, 0)? as usize;
        let kind = data.get(4..8)?;
        let (header, size) = match size {
            0 => (8, data.len()),
            1 => (16, usize::try_from(u64_at(data, 8)?).ok()?),
            size => (8, size),
        };
        let body = data.get(header..size)?;
        let kind_and_body = (kind, body);
        data = &data[size..];
        Some(kind_and_body)
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    boxes(data).find_map(|(found, body)| (found == kind).then_some(body))
}

fn path<'a>(data: &'a [u8], kinds: &[&[u8]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(data, |data, kind| child(data, kind))
}

fn flac_metadata(stsd: &[u8]) -> Option<&[u8]> {
    let entries = stsd.get(FULL_BOX + 4..)?;
    let entry = child(entries, FLAC_MARKER)?;
    let dfla = child(entry.get(AUDIO_SAMPLE_ENTRY..)?, b"dfLa")?;
    dfla.get(FULL_BOX..)
}

fn sample_sizes(stsz: &[u8]) -> Option<Vec<usize>> {
    let fixed = u32_at(stsz, FULL_BOX)? as usize;
    let count = u32_at(stsz, FULL_BOX + 4)? as usize;
    if fixed != 0 {
        return Some(vec![fixed; count]);
    }
    (0..count).map(|index| u32_at(stsz, FULL_BOX + 8 + index * 4).map(|size| size as usize)).collect()
}

fn chunk_offsets(stbl: &[u8]) -> Option<Vec<usize>> {
    if let Some(stco) = child(stbl, b"stco") {
        let count = u32_at(stco, FULL_BOX)? as usize;
        return (0..count).map(|index| u32_at(stco, FULL_BOX + 4 + index * 4).map(|offset| offset as usize)).collect();
    }
    let co64 = child(stbl, b"co64")?;
    let count = u32_at(co64, FULL_BOX)? as usize;
    (0..count).map(|index| usize::try_from(u64_at(co64, FULL_BOX + 4 + index * 8)?).ok()).collect()
}

fn samples_per_chunk(stsc: &[u8], chunks: usize) -> Option<Vec<usize>> {
    let count = u32_at(stsc, FULL_BOX)? as usize;
    let runs: Vec<(usize, usize)> = (0..count)
        .map(|index| {
            let at = FULL_BOX + 4 + index * 12;
            Some((u32_at(stsc, at)? as usize, u32_at(stsc, at + 4)? as usize))
        })
        .collect::<Option<_>>()?;
    Some(
        (1..=chunks)
            .map(|chunk| runs.iter().rev().find(|(first, _)| *first <= chunk).map_or(0, |(_, samples)| *samples))
            .collect(),
    )
}

pub(crate) fn flac_from_mp4(data: &[u8]) -> Option<Vec<u8>> {
    let trak = boxes(child(data, b"moov")?).find_map(|(kind, body)| {
        let stbl = path(body, &[b"mdia", b"minf", b"stbl"])?;
        (kind == b"trak" && flac_metadata(child(stbl, b"stsd")?).is_some()).then_some(stbl)
    })?;
    let metadata = flac_metadata(child(trak, b"stsd")?)?;
    let sizes = sample_sizes(child(trak, b"stsz")?)?;
    let offsets = chunk_offsets(trak)?;
    let per_chunk = samples_per_chunk(child(trak, b"stsc")?, offsets.len())?;
    let mut flac = Vec::with_capacity(FLAC_MARKER.len() + metadata.len() + sizes.iter().sum::<usize>());
    flac.extend_from_slice(FLAC_MARKER);
    flac.extend_from_slice(metadata);
    let mut sizes = sizes.into_iter();
    for (offset, count) in offsets.into_iter().zip(per_chunk) {
        let mut at = offset;
        for size in sizes.by_ref().take(count) {
            let end = at.checked_add(size)?;
            flac.extend_from_slice(data.get(at..end)?);
            at = end;
        }
    }
    Some(flac)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        std::fs::read("../tactus-stream/tests/fixtures/sine.m4a").unwrap()
    }

    #[test]
    fn remuxes_flac_in_mp4_to_native_flac() {
        let flac = flac_from_mp4(&fixture()).unwrap();
        assert_eq!(&flac[..4], FLAC_MARKER);
        let decoder =
            rodio::Decoder::builder().with_data(std::io::Cursor::new(flac)).with_hint("flac").build().unwrap();
        let samples = decoder.count();
        assert!((88_000..=88_400).contains(&samples), "{samples} samples");
    }

    #[test]
    fn rejects_other_data() {
        assert_eq!(flac_from_mp4(b"ID3\x04\0\0\0\0\0\0"), None);
        assert_eq!(flac_from_mp4(&[]), None);
    }

    #[test]
    fn survives_truncated_files() {
        let data = fixture();
        for cut in [10, 100, 1000, data.len() / 2] {
            let _ = flac_from_mp4(&data[..cut]);
        }
    }
}
