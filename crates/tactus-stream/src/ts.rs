const PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// MPEG-1 and MPEG-2 audio, which generated streams use, and ADTS AAC, which FM radio uses.
const AUDIO_STREAMS: [u8; 3] = [0x03, 0x04, 0x0f];
/// How far behind the live edge playback starts, in segments, as the HLS spec advises.
const LIVE_EDGE: usize = 3;

#[derive(Default)]
pub(crate) struct Demuxer {
    pmt: Option<u16>,
    audio: Option<u16>,
}

fn section(payload: &[u8], start: bool) -> Option<&[u8]> {
    if !start {
        return None;
    }
    let pointer = usize::from(*payload.first()?);
    let table = payload.get(1 + pointer..)?;
    let length = usize::from(u16::from_be_bytes([*table.get(1)?, *table.get(2)?]) & 0x0fff);
    table.get(..(3 + length).min(table.len()))
}

fn without_id3(mut data: &[u8]) -> &[u8] {
    while let [b'I', b'D', b'3', _, _, flags, size @ ..] = data
        && let Some(size) = size.get(..4)
        && size.iter().all(|byte| byte & 0x80 == 0)
    {
        let length = size.iter().fold(0, |total, byte| (total << 7) | usize::from(*byte));
        let footer = if flags & 0x10 != 0 { 10 } else { 0 };
        data = data.get(10 + length + footer..).unwrap_or_default();
    }
    data
}

impl Demuxer {
    pub(crate) fn segment(&mut self, data: &[u8], output: &mut Vec<u8>) {
        if data.first() == Some(&SYNC) {
            self.push(data, output);
        } else {
            output.extend_from_slice(without_id3(data));
        }
    }

    pub(crate) fn push(&mut self, data: &[u8], output: &mut Vec<u8>) {
        for packet in data.as_chunks::<PACKET>().0.iter().filter(|packet| packet[0] == SYNC) {
            let pid = u16::from_be_bytes([packet[1], packet[2]]) & 0x1fff;
            let start = packet[1] & 0x40 != 0;
            let control = (packet[3] >> 4) & 0x3;
            if control & 0x1 == 0 {
                continue;
            }
            let offset = if control & 0x2 != 0 { 5 + usize::from(packet[4]) } else { 4 };
            let Some(payload) = packet.get(offset..) else {
                continue;
            };
            if pid == 0 {
                self.read_pat(section(payload, start));
            } else if Some(pid) == self.pmt {
                self.read_pmt(section(payload, start));
            } else if Some(pid) == self.audio {
                output.extend_from_slice(if start { pes_payload(payload) } else { payload });
            }
        }
    }

    fn read_pat(&mut self, table: Option<&[u8]>) {
        let Some(entries) = table.and_then(|table| table.get(8..table.len().saturating_sub(4))) else {
            return;
        };
        self.pmt = entries
            .as_chunks::<4>()
            .0
            .iter()
            .find(|entry| u16::from_be_bytes([entry[0], entry[1]]) != 0)
            .map(|entry| u16::from_be_bytes([entry[2], entry[3]]) & 0x1fff);
    }

    fn read_pmt(&mut self, table: Option<&[u8]>) {
        let Some(table) = table.filter(|table| table.len() >= 12) else {
            return;
        };
        let info = usize::from(u16::from_be_bytes([table[10], table[11]]) & 0x0fff);
        let end = table.len().saturating_sub(4);
        let mut position = 12 + info;
        while position + 5 <= end {
            let kind = table[position];
            let pid = u16::from_be_bytes([table[position + 1], table[position + 2]]) & 0x1fff;
            let extra = usize::from(u16::from_be_bytes([table[position + 3], table[position + 4]]) & 0x0fff);
            if AUDIO_STREAMS.contains(&kind) {
                self.audio = Some(pid);
                return;
            }
            position += 5 + extra;
        }
    }
}

fn pes_payload(payload: &[u8]) -> &[u8] {
    if payload.len() < 9 || payload[..3] != [0, 0, 1] {
        return payload;
    }
    payload.get(9 + usize::from(payload[8])..).unwrap_or_default()
}

fn resolve(base: &str, line: &str) -> String {
    reqwest::Url::parse(base).and_then(|base| base.join(line)).map_or_else(|_| line.to_owned(), String::from)
}

fn uris(playlist: &str) -> impl Iterator<Item = &str> {
    playlist.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn tag<'a>(playlist: &'a str, name: &str) -> Option<&'a str> {
    playlist.lines().find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
}

/// The highest-bandwidth variant of a master playlist, or None for a media playlist.
pub(crate) fn best_variant(playlist: &str, base: &str) -> Option<String> {
    let mut best: Option<(u64, &str)> = None;
    let mut lines = playlist.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(attributes) = line.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let bandwidth = attributes
            .split(',')
            .find_map(|attribute| attribute.strip_prefix("BANDWIDTH="))
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let Some(uri) = lines.find(|line| !line.is_empty() && !line.starts_with('#')) else {
            break;
        };
        if best.is_none_or(|(known, _)| bandwidth > known) {
            best = Some((bandwidth, uri));
        }
    }
    best.map(|(_, uri)| resolve(base, uri))
}

#[derive(Debug, PartialEq)]
pub(crate) struct MediaPlaylist {
    /// The media sequence number of the first segment.
    pub first: u64,
    pub segments: Vec<String>,
    pub target: std::time::Duration,
    /// Whether the playlist is complete; a live one keeps growing and has to be reloaded.
    pub ended: bool,
}

impl MediaPlaylist {
    pub(crate) fn parse(playlist: &str, base: &str) -> Self {
        let number = |name| tag(playlist, name).and_then(|value| value.trim().parse::<f64>().ok());
        Self {
            first: number("#EXT-X-MEDIA-SEQUENCE").map_or(0, |value| value as u64),
            segments: uris(playlist).map(|uri| resolve(base, uri)).collect(),
            target: std::time::Duration::from_secs_f64(number("#EXT-X-TARGETDURATION").unwrap_or(5.0).clamp(1.0, 30.0)),
            ended: playlist.lines().any(|line| line.trim() == "#EXT-X-ENDLIST"),
        }
    }

    /// The sequence number to start from: the start of a complete playlist, or near the live edge.
    pub(crate) fn start(&self) -> u64 {
        let skipped = if self.ended { 0 } else { self.segments.len().saturating_sub(LIVE_EDGE) };
        self.first + skipped as u64
    }

    /// The segments from sequence number `next` on, with their numbers.
    pub(crate) fn from(&self, next: u64) -> impl Iterator<Item = (u64, &str)> {
        (self.first..)
            .zip(&self.segments)
            .filter(move |(number, _)| *number >= next)
            .map(|(number, uri)| (number, uri.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(pid: u16, start: bool, payload: &[u8]) -> Vec<u8> {
        let mut packet = vec![SYNC, ((pid >> 8) as u8) | if start { 0x40 } else { 0 }, pid as u8];
        let stuffing = PACKET - 4 - payload.len();
        if stuffing == 0 {
            packet.push(0x10);
        } else {
            packet.push(0x30);
            packet.push((stuffing - 1) as u8);
            if stuffing > 1 {
                packet.push(0);
                packet.extend(std::iter::repeat_n(0xff, stuffing - 2));
            }
        }
        packet.extend_from_slice(payload);
        packet
    }

    fn table(id: u8, body: &[u8]) -> Vec<u8> {
        let length = (body.len() + 5 + 4) as u16;
        let mut table = vec![0, id, 0xb0 | (length >> 8) as u8, length as u8, 0, 1, 0xc1, 0, 0];
        table.extend_from_slice(body);
        table.extend_from_slice(&[0; 4]);
        table
    }

    fn stream() -> Vec<u8> {
        let pat = table(0, &[0, 1, 0xef, 0xff]);
        let pmt = table(2, &[0xe1, 0x00, 0xf0, 0x00, 0x15, 0xe1, 0x01, 0xf0, 0x00, 0x03, 0xe1, 0x00, 0xf0, 0x00]);
        let mut data = packet(0, true, &pat);
        data.extend(packet(0x0fff, true, &pmt));
        data.extend(packet(0x101, true, b"\0\0\x01\xbd\0\0\x80\0\0id3"));
        data.extend(packet(0x100, true, &[b"\0\0\x01\xc0\0\0\x80\x80\x05aaaaa".as_slice(), b"MP3-1"].concat()));
        data.extend(packet(0x100, false, b"MP3-2"));
        data
    }

    #[test]
    fn extracts_mpeg_audio_from_transport_stream() {
        let mut demuxer = Demuxer::default();
        let mut output = Vec::new();
        demuxer.push(&stream(), &mut output);
        assert_eq!(output, b"MP3-1MP3-2");
        let mut more = Vec::new();
        demuxer.push(&packet(0x100, true, b"\0\0\x01\xc0\0\0\x80\0\0MP3-3"), &mut more);
        assert_eq!(more, b"MP3-3");
    }

    #[test]
    fn extracts_aac_from_transport_stream() {
        let pat = table(0, &[0, 1, 0xef, 0xff]);
        let pmt = table(2, &[0xe1, 0x00, 0xf0, 0x00, 0x0f, 0xe1, 0x02, 0xf0, 0x00]);
        let mut data = packet(0, true, &pat);
        data.extend(packet(0x0fff, true, &pmt));
        data.extend(packet(0x102, true, b"\0\0\x01\xc0\0\0\x80\0\0ADTS"));
        let mut output = Vec::new();
        Demuxer::default().push(&data, &mut output);
        assert_eq!(output, b"ADTS");
    }

    #[test]
    fn takes_packed_audio_after_its_id3_tags() {
        let adts = [0xff, 0xf1, 0x50, 0x80, 0x01, 0x7f, 0xfc, 1, 2, 3];
        let mut segment = b"ID3\x04\x00\x00\x00\x00\x00\x03PRI".to_vec();
        segment.extend_from_slice(b"ID3\x04\x00\x10\x00\x00\x00\x01X3DI\x04\x00\x10\x00\x00\x00\x01");
        segment.extend_from_slice(&adts);
        let mut output = Vec::new();
        Demuxer::default().segment(&segment, &mut output);
        assert_eq!(output, adts);
        let mut plain = Vec::new();
        Demuxer::default().segment(&adts, &mut plain);
        assert_eq!(plain, adts);
        let mut transport = Vec::new();
        Demuxer::default().segment(&stream(), &mut transport);
        assert!(!transport.is_empty());
    }

    #[test]
    fn ignores_garbage() {
        let mut demuxer = Demuxer::default();
        let mut output = Vec::new();
        demuxer.push(&[0u8; PACKET * 2], &mut output);
        demuxer.push(&[SYNC, 0, 0], &mut output);
        assert!(output.is_empty());
    }

    #[test]
    fn reads_complete_playlists_from_the_start() {
        let playlist =
            "#EXTM3U\n#EXTINF:4.9,static\n00001.ts\n\n#EXTINF:4.9\nhttps://cdn.example/x.ts\n#EXT-X-ENDLIST\n";
        let parsed = MediaPlaylist::parse(playlist, "https://host/stream/00000.m3u8");
        assert_eq!(parsed.segments, ["https://host/stream/00001.ts", "https://cdn.example/x.ts"]);
        assert!(parsed.ended);
        assert_eq!(parsed.start(), 0);
    }

    #[test]
    fn joins_live_playlists_near_their_edge() {
        let playlist = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:100\n#EXT-X-TARGETDURATION:5\na.ts\nb.ts\nc.ts\nd.ts\ne.ts\n";
        let parsed = MediaPlaylist::parse(playlist, "https://host/live/index.m3u8?sign=1");
        assert!(!parsed.ended);
        assert_eq!(parsed.target, std::time::Duration::from_secs(5));
        assert_eq!(parsed.start(), 102);
        let next: Vec<(u64, &str)> = parsed.from(104).collect();
        assert_eq!(next, [(104, "https://host/live/e.ts")]);
    }

    #[test]
    fn picks_the_richest_variant() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\n/live/a3.m3u8?x=1\n\
                      #EXT-X-STREAM-INF:BANDWIDTH=192000,CODECS=\"mp4a.40.2\"\n/live/a4.m3u8?x=1\n";
        assert_eq!(
            best_variant(master, "https://strm.example/live/master.m3u8").as_deref(),
            Some("https://strm.example/live/a4.m3u8?x=1")
        );
        assert_eq!(best_variant("#EXTM3U\n#EXTINF:5,\na.ts\n", "https://strm.example/x.m3u8"), None);
    }
}
