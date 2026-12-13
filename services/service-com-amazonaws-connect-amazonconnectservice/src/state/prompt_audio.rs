// SPDX-License-Identifier: CC0-1.0

//! The prompt FILE itself: the audio artifact an INGESTED prompt is stored as, and the
//! reading of the source object it is converted from.
//!
//! One concern, so one file. A prompt is created FROM an object of the account's own
//! Amazon S3 ("The URI for the S3 bucket where the prompt is stored",
//! `CreatePrompt$S3Uri`), and what the service then holds is not that object: the audio is
//! INGESTED, so what a prompt's download address serves is the file this service stored in
//! the telephony audio format an instance plays a prompt from — 8 kHz, one channel, one
//! ITU-T G.711 mu-law code per sample (`WAVE_FORMAT_MULAW`), whatever the encoding of the
//! source object. The conversion is this module's whole subject; where the converted file
//! is stored and how its address is announced is [`super::prompts`].
//!
//! The pieces are the maintained ones rather than hand-rolled: the source object's RIFF/WAVE
//! container and its linear PCM and IEEE-float sample encodings are read by `hound`, and the
//! companding itself — both directions of it — is `audio-codec-algorithms`' implementation of
//! G.711. What is written here is only what neither does: the two G.711 encodings a SOURCE
//! object may already carry, which `hound`'s reader does not accept (it reads linear PCM and
//! IEEE float), and the mu-law container this service writes, which `hound`'s writer does not
//! produce (it writes those same two encodings).

use ::std::io::Cursor;

/// The sample rate of Amazon Connect's prompt audio format: 8 kHz, the rate of a telephony
/// channel.
pub const PROMPT_SAMPLE_RATE: u32 = 8_000;

/// The channel count of that format: one, a mono prompt, however many channels the source
/// object carries.
pub const PROMPT_CHANNELS: u16 = 1;

/// The width of one sample of that format: 8 bits, which is one G.711 code.
pub const PROMPT_BITS_PER_SAMPLE: u16 = 8;

/// `WAVE_FORMAT_MULAW`: the format tag a RIFF/WAVE file carries G.711 mu-law audio under,
/// from Microsoft's registered wave format tags. The tag Connect's prompt files are written
/// with, and one of the two a source object may already be companded in.
pub const WAVE_FORMAT_MULAW: u16 = 7;

/// `WAVE_FORMAT_ALAW`: the same, for G.711 A-law — the other companded encoding a source
/// object may carry.
const WAVE_FORMAT_ALAW: u16 = 6;

/// The media type a RIFF/WAVE file is served under, which the stored prompt file declares so
/// a client fetching it is told what it was handed.
pub const PROMPT_FILE_MEDIA_TYPE: &str = "audio/wav";

/// The container the file is written in, and the form within it: the four-character codes
/// RIFF lays a WAVE file out with.
const RIFF_ID: &[u8; 4] = b"RIFF";
/// See [`RIFF_ID`].
const WAVE_FORM: &[u8; 4] = b"WAVE";
/// See [`RIFF_ID`].
const FMT_CHUNK_ID: &[u8; 4] = b"fmt ";
/// See [`RIFF_ID`].
const FACT_CHUNK_ID: &[u8; 4] = b"fact";
/// See [`RIFF_ID`].
const DATA_CHUNK_ID: &[u8; 4] = b"data";

/// The length a `fmt ` chunk of a NON-PCM wave format carries: the sixteen bytes every
/// `fmt ` chunk has plus the two-byte `cbSize` count of the extension that follows it, which
/// RIFF/WAVE requires of every format other than linear PCM and this file has none of (so
/// `cbSize` is zero).
const NON_PCM_FMT_CHUNK_BYTES: u32 = 18;

/// The length of the `fact` chunk RIFF/WAVE requires beside such a format: the one four-byte
/// count of samples the file holds.
const FACT_CHUNK_BYTES: u32 = 4;

/// One source object's audio, as this module reads it: the samples it holds, interleaved,
/// in the linear 16-bit domain the companding is computed over.
#[derive(Debug)]
struct SourceSignal {
    /// The rate the samples were taken at.
    sample_rate: u32,
    /// How many channels one frame of `samples` holds.
    channels: u16,
    /// The samples themselves, channel-interleaved.
    samples: Vec<i16>,
}

/// The Amazon Connect prompt file the source object `source` is ingested as: a RIFF/WAVE
/// file of 8 kHz mono 8-bit G.711 mu-law codes, one code per sample of the converted signal.
///
/// `None` when `source` holds no audio this emulator can read, which is nothing to ingest:
/// the prompt's address then serves nothing rather than the un-converted source bytes.
///
/// The conversion is the three steps the format's own shape asks for, in order: the source's
/// channels are mixed down to the one channel a prompt has, the mono signal is taken to the
/// 8 kHz the format is sampled at, and each sample of it is companded to its mu-law code. A
/// source already at 8 kHz in one channel therefore keeps its sample count exactly, each
/// sample becoming the code of that sample.
#[must_use]
pub fn prompt_file(source: &[u8]) -> Option<Vec<u8>> {
    let signal = source_signal(source)?;
    let mono = mono_frames(&signal.samples, signal.channels);
    let resampled = at_prompt_rate(&mono, signal.sample_rate);
    Some(mulaw_wave(&mulaw_codes(&resampled)))
}

/// The audio `bytes` holds, read through the maintained RIFF/WAVE reader, or — for the two
/// G.711 encodings that reader does not accept — through [`companded_signal`].
fn source_signal(bytes: &[u8]) -> Option<SourceSignal> {
    let Ok(mut reader) = ::hound::WavReader::new(Cursor::new(bytes)) else {
        return companded_signal(bytes);
    };
    let spec = reader.spec();
    if spec.channels == 0 {
        return None;
    }
    let samples: Vec<i16> = match spec.sample_format {
        ::hound::SampleFormat::Int => reader
            .samples::<i32>()
            .map(|sample| sample.ok().map(|value| linear16_of_int(value, spec.bits_per_sample)))
            .collect::<Option<Vec<i16>>>()?,
        ::hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|sample| sample.ok().map(linear16_of_float))
            .collect::<Option<Vec<i16>>>()?,
    };
    Some(SourceSignal {
        sample_rate: spec.sample_rate,
        channels: spec.channels,
        samples,
    })
}

/// The audio a COMPANDED source holds: a RIFF/WAVE file whose `fmt ` chunk states G.711
/// mu-law or A-law, each of whose data bytes is one code, expanded back to the linear 16-bit
/// domain by the same G.711 implementation the write path compands with.
///
/// `None` for anything else, including a file of any other format tag: the formats the
/// maintained reader accepts are read by it, so a file reaching here and carrying neither
/// companded tag is one nothing here can read.
fn companded_signal(bytes: &[u8]) -> Option<SourceSignal> {
    let fmt = wave_chunk(bytes, FMT_CHUNK_ID)?;
    let format_tag = u16::from_le_bytes(fmt.get(0..2)?.try_into().ok()?);
    let channels = u16::from_le_bytes(fmt.get(2..4)?.try_into().ok()?);
    let sample_rate = u32::from_le_bytes(fmt.get(4..8)?.try_into().ok()?);
    if channels == 0 {
        return None;
    }
    let data = wave_chunk(bytes, DATA_CHUNK_ID)?;
    let samples: Vec<i16> = match format_tag {
        WAVE_FORMAT_MULAW => data
            .iter()
            .map(|code| ::audio_codec_algorithms::decode_ulaw(*code))
            .collect(),
        WAVE_FORMAT_ALAW => data
            .iter()
            .map(|code| ::audio_codec_algorithms::decode_alaw(*code))
            .collect(),
        _ => return None,
    };
    Some(SourceSignal {
        sample_rate,
        channels,
        samples,
    })
}

/// The body of the first chunk of the RIFF/WAVE file `bytes` whose identifier is `id`, or
/// `None` when the bytes are no RIFF/WAVE file or carry no such chunk.
///
/// The walk is the container's own: each chunk is an identifier, its length, and that many
/// bytes, padded to an even length. A length that runs past the end of the file is read as
/// far as the file goes, which is a truncated object rather than a different format.
fn wave_chunk<'a>(bytes: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
    if bytes.get(0..4)? != RIFF_ID || bytes.get(8..12)? != WAVE_FORM {
        return None;
    }
    let mut offset = 12;
    while let (Some(chunk_id), Some(length)) = (bytes.get(offset..offset + 4), bytes.get(offset + 4..offset + 8)) {
        let length = usize::try_from(u32::from_le_bytes(length.try_into().ok()?)).ok()?;
        let start = offset + 8;
        if chunk_id == id {
            return Some(&bytes[start..start.checked_add(length)?.min(bytes.len())]);
        }
        offset = start.checked_add(length)?.checked_add(length % 2)?;
    }
    None
}

/// One sample of a `bits`-wide linear PCM source, in the 16-bit domain the companding is
/// computed over: a narrower sample is widened and a wider one is narrowed, so the sample's
/// position between silence and full scale is what carries over rather than its raw number.
fn linear16_of_int(value: i32, bits: u16) -> i16 {
    let scaled = match bits {
        0..=8 => value << 8,
        9..=16 => value,
        17..=24 => value >> 8,
        _ => value >> 16,
    };
    scaled.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// One sample of an IEEE-float source in that same domain: a float sample is full scale at
/// ±1, so it is scaled by the full scale of a 16-bit sample and held to it.
fn linear16_of_float(value: f32) -> i16 {
    let scaled = f64::from(value) * f64::from(i16::MAX);
    scaled.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

/// The source's frames mixed down to ONE channel: each frame's channels averaged, which is
/// the mono signal of that frame. A source already in one channel is its own mono signal.
///
/// A trailing partial frame — fewer samples than the channel count — is not a frame of the
/// source at all and is left out.
fn mono_frames(samples: &[i16], channels: u16) -> Vec<i16> {
    let channels = usize::from(channels);
    if channels <= 1 {
        return samples.to_vec();
    }
    samples
        .chunks_exact(channels)
        .map(|frame| {
            let sum: i32 = frame.iter().copied().map(i32::from).sum();
            // The mean of values in the 16-bit range is in that range, so this narrows
            // exactly.
            (sum / channels as i32) as i16
        })
        .collect()
}

/// The most samples one ingested prompt file holds: the emulator's own bound on the
/// conversion, for the reason [`super::prompts::MAX_PROMPT_SOURCE_BYTES`] bounds the read —
/// a source that DECLARES a very low sample rate would otherwise be stretched to the prompt's
/// 8 kHz without limit, so a small object could ask for an unbounded file. One code per byte
/// of the largest source the service reads, which at 8 kHz is over an hour of audio.
pub const MAX_PROMPT_CODES: usize = super::prompts::MAX_PROMPT_SOURCE_BYTES;

/// How many samples the prompt format holds the stretch of time `frames` samples at
/// `source_rate` cover: the same duration at [`PROMPT_SAMPLE_RATE`], held to
/// [`MAX_PROMPT_CODES`].
fn prompt_sample_count(frames: usize, source_rate: u32) -> usize {
    if source_rate == 0 {
        return frames.min(MAX_PROMPT_CODES);
    }
    let count = (frames as u64 * u64::from(PROMPT_SAMPLE_RATE) + u64::from(source_rate) / 2)
        / u64::from(source_rate);
    usize::try_from(count)
        .unwrap_or(MAX_PROMPT_CODES)
        .min(MAX_PROMPT_CODES)
}

/// The mono signal `frames`, sampled at `source_rate`, taken to the [`PROMPT_SAMPLE_RATE`]
/// the prompt format is sampled at: the same stretch of time, as many samples as that rate
/// holds it in ([`prompt_sample_count`]), each read off the source signal at the instant it
/// falls on (linearly interpolated between the two source samples around it).
///
/// A source already at that rate is returned sample for sample, so nothing is recomputed for
/// the rate a telephony prompt is normally supplied in.
fn at_prompt_rate(frames: &[i16], source_rate: u32) -> Vec<i16> {
    if source_rate == PROMPT_SAMPLE_RATE || source_rate == 0 || frames.is_empty() {
        return frames.to_vec();
    }
    let count = prompt_sample_count(frames.len(), source_rate);
    let last = frames.len() - 1;
    let step = f64::from(source_rate) / f64::from(PROMPT_SAMPLE_RATE);
    (0..count)
        .map(|index| {
            let position = index as f64 * step;
            let left = (position.floor() as usize).min(last);
            let right = (left + 1).min(last);
            let fraction = position - position.floor();
            let value =
                f64::from(frames[left]) * (1.0 - fraction) + f64::from(frames[right]) * fraction;
            // Interpolating between two samples of the 16-bit range stays in that range.
            value.round() as i16
        })
        .collect()
}

/// The G.711 mu-law code of every sample of `frames`, computed by the maintained
/// implementation of that companding.
fn mulaw_codes(frames: &[i16]) -> Vec<u8> {
    frames
        .iter()
        .map(|sample| ::audio_codec_algorithms::encode_ulaw(*sample))
        .collect()
}

/// The RIFF/WAVE file carrying `codes`: `WAVE_FORMAT_MULAW`, one channel, 8 kHz, 8 bits and
/// one byte per block, which is Amazon Connect's prompt audio format.
///
/// Written here rather than by the maintained writer, which writes linear PCM and IEEE float
/// only. The layout is the container's own: the `fmt ` chunk carries the `cbSize` a non-PCM
/// format requires ([`NON_PCM_FMT_CHUNK_BYTES`]) and is followed by the `fact` chunk such a
/// format requires, counting the samples the file holds; the data chunk declares its true
/// length and is padded to the even length RIFF chunks have.
fn mulaw_wave(codes: &[u8]) -> Vec<u8> {
    let data_bytes = u32::try_from(codes.len()).unwrap_or(u32::MAX);
    let padding = usize::from(codes.len() % 2 == 1);
    let byte_rate = PROMPT_SAMPLE_RATE * u32::from(PROMPT_CHANNELS) * u32::from(block_align());
    let riff_bytes = WAVE_FORM.len() as u32
        + (8 + NON_PCM_FMT_CHUNK_BYTES)
        + (8 + FACT_CHUNK_BYTES)
        + (8 + data_bytes + padding as u32);

    let mut file = Vec::with_capacity(codes.len() + 64);
    file.extend_from_slice(RIFF_ID);
    file.extend_from_slice(&riff_bytes.to_le_bytes());
    file.extend_from_slice(WAVE_FORM);

    file.extend_from_slice(FMT_CHUNK_ID);
    file.extend_from_slice(&NON_PCM_FMT_CHUNK_BYTES.to_le_bytes());
    file.extend_from_slice(&WAVE_FORMAT_MULAW.to_le_bytes());
    file.extend_from_slice(&PROMPT_CHANNELS.to_le_bytes());
    file.extend_from_slice(&PROMPT_SAMPLE_RATE.to_le_bytes());
    file.extend_from_slice(&byte_rate.to_le_bytes());
    file.extend_from_slice(&block_align().to_le_bytes());
    file.extend_from_slice(&PROMPT_BITS_PER_SAMPLE.to_le_bytes());
    // `cbSize`: this format carries no extension.
    file.extend_from_slice(&0u16.to_le_bytes());

    file.extend_from_slice(FACT_CHUNK_ID);
    file.extend_from_slice(&FACT_CHUNK_BYTES.to_le_bytes());
    file.extend_from_slice(&data_bytes.to_le_bytes());

    file.extend_from_slice(DATA_CHUNK_ID);
    file.extend_from_slice(&data_bytes.to_le_bytes());
    file.extend_from_slice(codes);
    file.extend_from_slice(&vec![0u8; padding]);
    file
}

/// How many bytes one frame of the prompt format takes: one code per channel, each a byte.
fn block_align() -> u16 {
    PROMPT_CHANNELS * (PROMPT_BITS_PER_SAMPLE / 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `fmt ` chunk fields a reader of the written file unpacks: the format tag, the
    /// channel count, the sample rate, the byte rate, the block alignment and the sample
    /// width.
    fn fmt_of(file: &[u8]) -> (u16, u16, u32, u32, u16, u16) {
        let fmt = wave_chunk(file, FMT_CHUNK_ID).expect("the file carries a fmt chunk");
        let u16_at = |at: usize| u16::from_le_bytes(fmt[at..at + 2].try_into().expect("two bytes"));
        let u32_at = |at: usize| u32::from_le_bytes(fmt[at..at + 4].try_into().expect("four bytes"));
        (u16_at(0), u16_at(2), u32_at(4), u32_at(8), u16_at(12), u16_at(14))
    }

    /// A RIFF/WAVE file of `samples`, written with `format_tag`, `channels` and
    /// `sample_rate`, each sample `bits_per_sample` wide — the source objects the rows below
    /// are ingested from, laid out as the container lays them out.
    fn wave(format_tag: u16, channels: u16, sample_rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block_align = channels * (bits / 8);
        let mut file = Vec::new();
        file.extend_from_slice(RIFF_ID);
        file.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        file.extend_from_slice(WAVE_FORM);
        file.extend_from_slice(FMT_CHUNK_ID);
        file.extend_from_slice(&16u32.to_le_bytes());
        file.extend_from_slice(&format_tag.to_le_bytes());
        file.extend_from_slice(&channels.to_le_bytes());
        file.extend_from_slice(&sample_rate.to_le_bytes());
        file.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
        file.extend_from_slice(&block_align.to_le_bytes());
        file.extend_from_slice(&bits.to_le_bytes());
        file.extend_from_slice(DATA_CHUNK_ID);
        file.extend_from_slice(&(data.len() as u32).to_le_bytes());
        file.extend_from_slice(data);
        file
    }

    /// The data chunk of a written prompt file.
    fn data_of(file: &[u8]) -> Vec<u8> {
        wave_chunk(file, DATA_CHUNK_ID)
            .expect("the file carries a data chunk")
            .to_vec()
    }

    /// RULE: whatever the source encoding, the ingested file is 8 kHz mono 8-bit mu-law —
    /// the one format tuple — and holds one mu-law code per sample of the converted signal.
    ///
    /// The rows differ along what the rule generalises over: the source's sample encoding
    /// (unsigned 8-bit PCM, signed 16-bit PCM, 24-bit PCM, IEEE float, and both G.711
    /// companded encodings), its channel count, and its sample rate.
    #[test]
    fn every_source_encoding_is_ingested_as_the_one_prompt_format() {
        /// One case: what it is, the source file, and how many codes the ingested file holds.
        type Row = (&'static str, Vec<u8>, usize);
        let rows: Vec<Row> = vec![
            (
                "unsigned 8-bit PCM at the prompt's own rate",
                wave(1, 1, 8_000, 8, &[0x80; 64]),
                64,
            ),
            (
                "signed 16-bit PCM at the prompt's own rate",
                wave(1, 1, 8_000, 16, &[0x00; 128]),
                64,
            ),
            (
                "24-bit PCM at the prompt's own rate",
                wave(1, 1, 8_000, 24, &[0x00; 96]),
                32,
            ),
            (
                "IEEE float at the prompt's own rate",
                wave(3, 1, 8_000, 32, &[0x00; 128]),
                32,
            ),
            (
                "a mu-law source, already companded",
                wave(WAVE_FORMAT_MULAW, 1, 8_000, 8, &[0xFF; 40]),
                40,
            ),
            (
                "an A-law source",
                wave(WAVE_FORMAT_ALAW, 1, 8_000, 8, &[0xD5; 40]),
                40,
            ),
            (
                "two channels, mixed down to one",
                wave(1, 2, 8_000, 16, &[0x00; 128]),
                32,
            ),
            (
                "twice the prompt's rate, taken to it",
                wave(1, 1, 16_000, 8, &[0x80; 64]),
                32,
            ),
            (
                "a rate a recording is made at, taken to the prompt's",
                wave(1, 1, 44_100, 16, &[0x00; 882]),
                80,
            ),
            (
                "an odd number of codes, whose chunk is padded",
                wave(1, 1, 8_000, 8, &[0x80; 7]),
                7,
            ),
        ];
        for (case, source, codes) in rows {
            let file = prompt_file(&source)
                .unwrap_or_else(|| panic!("case {case:?}: the source is ingested, got nothing"));
            let actual = fmt_of(&file);
            assert_eq!(
                actual,
                (
                    WAVE_FORMAT_MULAW,
                    PROMPT_CHANNELS,
                    PROMPT_SAMPLE_RATE,
                    PROMPT_SAMPLE_RATE,
                    1,
                    PROMPT_BITS_PER_SAMPLE
                ),
                "case {case:?}: expected the prompt format tuple, got {actual:?}"
            );
            let data = data_of(&file);
            assert_eq!(
                data.len(),
                codes,
                "case {case:?}: expected {codes} mu-law codes, got {}",
                data.len()
            );
        }
    }

    /// RULE, at the published G.711 anchors: silence companded is `0xFF`, full positive
    /// scale is `0x80` and full negative scale is `0x00` (ITU-T G.711, the mu-law encoding
    /// table) — so an 8-bit source whose samples are one constant value is ingested as that
    /// value's own code repeated, and a 16-bit source at full scale as the codes of its
    /// bounds.
    #[test]
    fn the_codes_are_the_companding_of_the_sources_own_samples() {
        /// One case: what it is, the source file and the codes the ingested file holds.
        type Row = (&'static str, Vec<u8>, Vec<u8>);
        let rows: Vec<Row> = vec![
            (
                "8-bit silence, which is the mid-point of an unsigned sample",
                wave(1, 1, 8_000, 8, &[0x80; 4]),
                vec![0xFF; 4],
            ),
            (
                "16-bit silence",
                wave(1, 1, 8_000, 16, &[0x00; 8]),
                vec![0xFF; 4],
            ),
            (
                "16-bit full positive and full negative scale",
                wave(
                    1,
                    1,
                    8_000,
                    16,
                    &[0xFF, 0x7F, 0x00, 0x80, 0xFF, 0x7F, 0x00, 0x80],
                ),
                vec![0x80, 0x00, 0x80, 0x00],
            ),
            (
                "8-bit full positive and full negative scale",
                wave(1, 1, 8_000, 8, &[0xFF, 0x00, 0xFF, 0x00]),
                vec![0x80, 0x00, 0x80, 0x00],
            ),
            (
                "a mu-law source, whose codes come back as themselves",
                wave(WAVE_FORMAT_MULAW, 1, 8_000, 8, &[0xFF, 0x80, 0x00, 0x90]),
                vec![0xFF, 0x80, 0x00, 0x90],
            ),
        ];
        for (case, source, expected) in rows {
            let file = prompt_file(&source)
                .unwrap_or_else(|| panic!("case {case:?}: the source is ingested, got nothing"));
            let actual = data_of(&file);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:02X?}, got {actual:02X?}"
            );
        }
    }

    /// RULE: the converted signal covers the SAME stretch of time as the source, held to the
    /// bound this emulator converts within — so a source declaring a very low rate cannot ask
    /// for an unbounded file.
    ///
    /// The rows span the rate (the prompt's own, above it, below it, a rate a recording is
    /// made at, and none at all), with the ratio that reaches the bound and one past it.
    #[test]
    fn the_converted_signal_covers_the_sources_own_stretch_of_time() {
        let rows: [(&str, usize, u32, usize); 7] = [
            ("the prompt's own rate", 64, 8_000, 64),
            ("twice the prompt's rate", 64, 16_000, 32),
            ("a rate a recording is made at", 441, 44_100, 80),
            ("half the prompt's rate", 64, 4_000, 128),
            ("no rate at all", 64, 0, 64),
            (
                "a ratio just under the bound",
                MAX_PROMPT_CODES / 8_000,
                1,
                (MAX_PROMPT_CODES / 8_000) * 8_000,
            ),
            (
                "a ratio past the bound",
                MAX_PROMPT_CODES,
                1,
                MAX_PROMPT_CODES,
            ),
        ];
        for (case, frames, source_rate, expected) in rows {
            let actual = prompt_sample_count(frames, source_rate);
            assert_eq!(
                actual, expected,
                "case {case:?} ({frames} frames at {source_rate} Hz): expected {expected}, got \
                 {actual}"
            );
        }
    }

    /// RULE: an object holding no audio this emulator can read is nothing to ingest —
    /// including one truncated, one whose chunk lengths run past its end, and one carrying a
    /// format nothing here reads. The bound on how MUCH is read is the read's own
    /// (`state::prompts::MAX_PROMPT_SOURCE_BYTES`); the walk itself never recurses.
    #[test]
    fn an_object_that_holds_no_readable_audio_is_not_ingested() {
        let mut another_form = wave(1, 1, 8_000, 16, &[0x00; 8]);
        another_form[8..12].copy_from_slice(b"AVI ");
        let mut short_fmt = wave(WAVE_FORMAT_MULAW, 1, 8_000, 8, &[0x00; 8]);
        short_fmt.truncate(20);
        let mut no_data = wave(WAVE_FORMAT_MULAW, 1, 8_000, 8, &[0x00; 8]);
        no_data.truncate(36);
        let rows: [(&str, Vec<u8>); 7] = [
            ("no bytes at all", Vec::new()),
            (
                "a truncated RIFF header",
                b"RIFF$\x00\x00\x00WAVEfmt ".to_vec(),
            ),
            ("another container entirely", b"ID3\x04\x00\x00\x00".to_vec()),
            ("a RIFF file of another form", another_form),
            (
                "a wave format nothing here reads",
                wave(0x0011, 1, 8_000, 4, &[0x00; 16]),
            ),
            ("a fmt chunk the file ends inside", short_fmt),
            ("a file carrying no data chunk at all", no_data),
        ];
        for (case, source) in rows {
            let actual = prompt_file(&source);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no ingested file, got {:?} bytes",
                actual.map(|file| file.len())
            );
        }
    }
}
