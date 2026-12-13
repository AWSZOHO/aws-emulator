// SPDX-License-Identifier: CC0-1.0

//! What a prompt's presigned URL SERVES, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with — with this emulator's own Amazon S3
//! mounted beside Connect on one engine, because a prompt is created from an object of the
//! account's object store and the file it is ingested as is stored in one too.
//!
//! RULE: creating a prompt INGESTS the object its `S3Uri` names — Amazon Connect holds the
//! audio in its own telephony prompt format rather than a pointer to the caller's object —
//! so the file fetched from `GetPromptFile`'s address is a RIFF/WAVE file whose `fmt ` chunk
//! reads `(wFormatTag, nChannels, nSamplesPerSec, nAvgBytesPerSec, nBlockAlign,
//! wBitsPerSample) = (7, 1, 8000, 8000, 1, 8)` — `WAVE_FORMAT_MULAW`, 8 kHz mono 8-bit
//! G.711 mu-law — whatever the source object's own encoding, and whose data chunk holds one
//! mu-law code per sample of that converted signal.
//!
//! The rows differ along what the rule generalises over: the source's sample encoding
//! (unsigned 8-bit PCM, signed 16-bit PCM, and mu-law, which a source may already carry),
//! its channel count (one, two — mixed down), its sample rate (the prompt's own 8 kHz and
//! twice it, taken to 8 kHz) and how many samples it holds. The expected codes are the
//! published G.711 ones for the samples each row holds (ITU-T G.711, the mu-law encoding
//! table: silence is `0xFF`, full positive scale `0x80`, full negative scale `0x00`), written
//! out here rather than computed by anything the emulator uses.
//!
//! Every source object a row reads is staged through Amazon S3's own
//! `CreateBucket`/`PutObject`, and every served file is fetched from the address
//! `GetPromptFile` announced, so what is asserted is what a client holding that address is
//! handed.

use serde_json::json;

use super::harness::{connect_managed, wave_chunk, wave_file, wave_format, Connect};

/// The bucket this suite stages its source objects in.
const BUCKET: &str = "connect-prompt-sources";

/// `WAVE_FORMAT_PCM` and `WAVE_FORMAT_MULAW`: the format tags a staged source is written
/// with, from Microsoft's registered wave format tags.
const WAVE_FORMAT_PCM: u16 = 1;
/// See [`WAVE_FORMAT_PCM`].
const WAVE_FORMAT_MULAW: u16 = 7;

/// The `fmt ` chunk every served prompt file must read as: `WAVE_FORMAT_MULAW`, one channel,
/// 8 kHz, 8000 bytes a second, one byte a block, 8 bits a sample.
const PROMPT_FORMAT: (u16, u16, u32, u32, u16, u16) = (7, 1, 8_000, 8_000, 1, 8);

/// One case: what it is, the source object's bytes, and the mu-law codes the file served at
/// the prompt's address must hold.
struct Row {
    case: &'static str,
    source: Vec<u8>,
    codes: Vec<u8>,
}

/// The class a source object spans: its sample encoding, its channel count, its rate and its
/// length. See this module's header for where the expected codes come from.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The shape a telephony prompt is normally supplied in, and the one the recorded
            // create used: one constant sample above silence, repeated.
            case: "8 kHz mono 8-bit unsigned PCM, one constant sample repeated",
            source: wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0xC0; 512]),
            // 0xC0 as an unsigned 8-bit sample is +64 of 128, which is +16384 of full scale,
            // whose mu-law code is 0x8F.
            codes: vec![0x8F; 512],
        },
        Row {
            case: "8 kHz mono 8-bit unsigned PCM at silence",
            source: wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0x80; 7]),
            codes: vec![0xFF; 7],
        },
        Row {
            case: "8 kHz mono 8-bit unsigned PCM at both full scales",
            source: wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0xFF, 0x00, 0xFF, 0x00]),
            codes: vec![0x80, 0x00, 0x80, 0x00],
        },
        Row {
            case: "8 kHz mono 16-bit signed PCM at silence",
            source: wave_file(WAVE_FORMAT_PCM, 1, 8_000, 16, &[0x00; 128]),
            codes: vec![0xFF; 64],
        },
        Row {
            // The same amplitude as the first row, stated as a 16-bit sample.
            case: "8 kHz two-channel 16-bit PCM, mixed down to one channel",
            source: wave_file(
                WAVE_FORMAT_PCM,
                2,
                8_000,
                16,
                &[0x00, 0x40, 0x00, 0x40].repeat(16),
            ),
            codes: vec![0x8F; 16],
        },
        Row {
            case: "16 kHz mono 8-bit PCM, taken to the prompt's own rate",
            source: wave_file(WAVE_FORMAT_PCM, 1, 16_000, 8, &[0x80; 64]),
            codes: vec![0xFF; 32],
        },
        Row {
            case: "a source already companded, whose codes are the prompt's own",
            source: wave_file(
                WAVE_FORMAT_MULAW,
                1,
                8_000,
                8,
                &[0xFF, 0x80, 0x00, 0x90].repeat(8),
            ),
            codes: [0xFF, 0x80, 0x00, 0x90].repeat(8),
        },
    ]
}

/// Connect and Amazon S3 on one engine, with an instance created and the bucket this suite
/// stages its source objects in held — handing back the emulator and that instance.
async fn staged() -> (Connect, String) {
    let connect = Connect::with_object_store();
    let (instance_id, _) = connect.create_instance(connect_managed("prompt-audio")).await;
    connect
        .s3_ok("the bucket", "PUT", &format!("/{BUCKET}"), &[])
        .await;
    (connect, instance_id)
}

/// Create the prompt `name` from the object `key` of [`BUCKET`] and hand back the file the
/// address `GetPromptFile` announces for it serves.
async fn served_prompt_file(
    connect: &Connect,
    instance_id: &str,
    case: &str,
    name: &str,
    key: &str,
) -> Vec<u8> {
    let created = connect
        .create_prompt(
            instance_id,
            json!({ "Name": name, "S3Uri": format!("s3://{BUCKET}/{key}") }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the create is served, got {} {}",
        created.status, created.body
    );
    let prompt_id = created.body["PromptId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create answers a PromptId, got {}", created.body));

    let announced = connect.get_prompt_file(instance_id, prompt_id).await;
    assert_eq!(
        announced.status, 200,
        "case {case:?}: the announcement is served, got {} {}",
        announced.status, announced.body
    );
    let url = announced.body["PromptPresignedUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the announcement carries an address, got {}",
                announced.body
            )
        });

    let (status, bytes) = connect.fetch(url).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the announced address is served, got {status} {}",
        String::from_utf8_lossy(&bytes)
    );
    bytes
}

/// RULE: whatever the source object's encoding, the file the prompt's address serves is a
/// RIFF/WAVE file in Amazon Connect's prompt audio format, holding the mu-law code of every
/// sample of the converted signal.
#[tokio::test]
async fn every_source_encoding_is_served_as_the_connect_prompt_format() {
    let (connect, instance_id) = staged().await;
    for (index, row) in rows().into_iter().enumerate() {
        let key = format!("sources/{index}.wav");
        connect
            .s3_ok(row.case, "PUT", &format!("/{BUCKET}/{key}"), &row.source)
            .await;
        let served =
            served_prompt_file(&connect, &instance_id, row.case, &format!("prompt-{index}"), &key)
                .await;

        let format = wave_format(&served);
        assert_eq!(
            format,
            Some(PROMPT_FORMAT),
            "case {:?}: expected the prompt audio format {PROMPT_FORMAT:?}, got {format:?}",
            row.case
        );
        let data = wave_chunk(&served, b"data").map(<[u8]>::to_vec);
        assert_eq!(
            data.as_deref(),
            Some(row.codes.as_slice()),
            "case {:?}: expected {} mu-law codes {:02X?}, got {:?}",
            row.case,
            row.codes.len(),
            &row.codes[..row.codes.len().min(8)],
            data.as_ref()
                .map(|codes| codes[..codes.len().min(8)].to_vec()),
        );
    }
}

/// RULE: the ingested file is the PROMPT's, for as long as the prompt is — deleting the
/// prompt withdraws the audio this service stored for it, so the address its reads announced
/// serves nothing afterwards and the prompt itself reads back as this service's not-found.
#[tokio::test]
async fn deleting_a_prompt_withdraws_the_audio_it_was_ingested_as() {
    let (connect, instance_id) = staged().await;
    let source = wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0xC0; 24]);
    connect
        .s3_ok("the source", "PUT", &format!("/{BUCKET}/farewell.wav"), &source)
        .await;
    let created = connect
        .create_prompt(
            &instance_id,
            json!({ "Name": "farewell", "S3Uri": format!("s3://{BUCKET}/farewell.wav") }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the create is served, got {} {}",
        created.status, created.body
    );
    let prompt_id = created.body["PromptId"]
        .as_str()
        .expect("a create answers a PromptId")
        .to_string();
    let announced = connect.get_prompt_file(&instance_id, &prompt_id).await;
    let url = announced.body["PromptPresignedUrl"]
        .as_str()
        .expect("the announcement carries an address")
        .to_string();
    let (status, served) = connect.fetch(&url).await;
    assert_eq!(
        (status, wave_chunk(&served, b"data").map(<[u8]>::to_vec)),
        (200, Some(vec![0x8F; 24])),
        "the live prompt is served its ingested audio, got {status} and {} bytes",
        served.len()
    );

    let deleted = connect
        .send_answer(
            "DELETE",
            &format!("/prompts/{instance_id}/{prompt_id}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "the delete is served, got {} {}",
        deleted.status, deleted.body
    );

    // Nothing is served at the address any more, and the prompt is gone from this service's
    // own reads.
    let (status, answered) = connect.fetch(&url).await;
    assert_eq!(
        status,
        404,
        "the withdrawn file is served no more, got {status} {}",
        String::from_utf8_lossy(&answered)
    );
    let read = connect
        .send_answer("GET", &format!("/prompts/{instance_id}/{prompt_id}"), None)
        .await;
    assert_eq!(
        (read.status, read.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "the deleted prompt reads back as not found, got {} {}",
        read.status,
        read.body
    );
    let again = connect
        .send_answer(
            "DELETE",
            &format!("/prompts/{instance_id}/{prompt_id}"),
            None,
        )
        .await;
    assert_eq!(
        (again.status, again.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "a prompt this instance no longer holds cannot be deleted again, got {} {}",
        again.status,
        again.body
    );
}

/// RULE: the ingested file is the prompt's OWN — two prompts of one instance created from
/// different source objects are each served the audio they were created from, and the source
/// object itself is left exactly as the caller staged it.
#[tokio::test]
async fn each_prompt_is_served_its_own_ingested_file_and_the_source_is_untouched() {
    let (connect, instance_id) = staged().await;
    let quiet = wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0x80; 32]);
    let loud = wave_file(WAVE_FORMAT_PCM, 1, 8_000, 8, &[0xC0; 48]);
    connect
        .s3_ok("the quiet source", "PUT", &format!("/{BUCKET}/quiet.wav"), &quiet)
        .await;
    connect
        .s3_ok("the loud source", "PUT", &format!("/{BUCKET}/loud.wav"), &loud)
        .await;

    let served_quiet = served_prompt_file(
        &connect,
        &instance_id,
        "the quiet prompt",
        "hold-quiet",
        "quiet.wav",
    )
    .await;
    let served_loud = served_prompt_file(
        &connect,
        &instance_id,
        "the loud prompt",
        "hold-loud",
        "loud.wav",
    )
    .await;

    assert_eq!(
        wave_chunk(&served_quiet, b"data").map(<[u8]>::to_vec),
        Some(vec![0xFF; 32]),
        "the quiet prompt is served its own audio, got {:?} bytes",
        wave_chunk(&served_quiet, b"data").map(<[u8]>::len)
    );
    assert_eq!(
        wave_chunk(&served_loud, b"data").map(<[u8]>::to_vec),
        Some(vec![0x8F; 48]),
        "the loud prompt is served its own audio, got {:?} bytes",
        wave_chunk(&served_loud, b"data").map(<[u8]>::len)
    );

    // Ingesting reads the caller's object; it never rewrites it.
    let (status, staged_again) = connect
        .s3_fetch("GET", &format!("/{BUCKET}/loud.wav"), &[])
        .await;
    assert_eq!(
        (status, staged_again.as_slice()),
        (200, loud.as_slice()),
        "the source object is left as it was staged, got {status} and {} bytes",
        staged_again.len()
    );
}
