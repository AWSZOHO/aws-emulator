// SPDX-License-Identifier: CC0-1.0

//! A `KeyPhrase$Score` is the key-phrase detector's confidence in THAT phrase of THAT
//! document, so every path that runs the detector over one document reports ONE answer.
//!
//! The modelled member is "the level of confidence that Amazon Comprehend has in the
//! accuracy of the detection"
//! (`smithy_query(query="shape",shape="KeyPhrase",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! so it comes from the analysis of the phrase it stands beside. A document is analysed
//! by the same detector whichever operation submitted it — on its own
//! (`DetectKeyPhrases`), inside a batch (`BatchDetectKeyPhrases`) or as one input
//! document of an asynchronous run (`StartKeyPhrasesDetectionJob`, whose output
//! documentation describes "a compressed archive that contains the output of the
//! operation") — so all three report the same phrases with the same offsets AND the same
//! confidences, and therefore rank the document's phrases alike. A confidence filled from
//! a source shared across shapes or paths instead of from the phrase shows up here: the
//! lists stop agreeing, or the ranking a client reads off `Score` differs between the
//! path that scored the document and the path that re-scored it.
//!
//! This suite is what the synchronous confidence suites beside it do not cover: the
//! ASYNCHRONOUS run's archive is read back and compared, phrase for phrase, with the
//! single-document and the batched answer for the same text.
//!
//! One rule, asserted over a table whose rows differ along what it generalises over: how
//! many phrases the document holds (none, one, several), whether it repeats one of them,
//! how long they are, and which analyser reads the document (the part-of-speech chunker
//! reads `en`; every other code the modelled `LanguageCode` enum admits is read by the
//! content-run extractor, so `de` is a row).
//!
//! No assertion compares a number with a recorded answer: every one is a relation between
//! answers this emulator computed.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio` carries
// no `time` feature, so there is no timer driver. It is safe here only because every call
// below is awaited sequentially on a current-thread runtime with nothing in the
// background, and it only paces a poll loop that waits for a CONDITION.
use std::io::Read;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::comprehend_client::{create_bucket_payload, Comprehend};

/// The bucket each run's input and output live in.
const BUCKET: &str = "key-phrase-one-answer-bucket";

/// Longest the suite waits for the clock to owe a job its terminal status. Generous
/// beside the submission and processing spans the service walks, so a loaded host does
/// not decide the outcome.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between two reads of a job's status.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// One document the rule is read over.
struct Row {
    case: &'static str,
    /// The `LanguageCode` the document is submitted with, which is what decides the
    /// analyser that reads it.
    language: &'static str,
    /// The document itself, written on ONE line: the asynchronous run submits the rows
    /// of one language as a `ONE_DOC_PER_LINE` input, where one line is one document.
    document: &'static str,
    /// The fewest phrases the document yields. Zero for a document the extractor finds
    /// no candidate in, which yields an EMPTY list rather than an invented phrase.
    least_phrases: usize,
}

const DOCUMENTS: &[Row] = &[
    Row {
        case: "several phrases of differing length",
        language: "en",
        document: "The quarterly compliance report covers the migration budget and the gate.",
        least_phrases: 2,
    },
    Row {
        case: "a document that returns to one of its phrases",
        language: "en",
        document:
            "The new laptop screen is broken. Send a replacement screen for the laptop, quickly.",
        least_phrases: 2,
    },
    Row {
        case: "a bare name beside determiner-opened phrases",
        language: "en",
        document: "Boston closed the departure lounge and the gate.",
        least_phrases: 2,
    },
    Row {
        case: "a document holding no content word",
        language: "en",
        document: "the and of to a an is are it",
        least_phrases: 0,
    },
    Row {
        case: "a german document the content-run extractor reads",
        language: "de",
        document: "Der Quartalsbericht nennt den Haushalt und das Protokoll.",
        least_phrases: 2,
    },
    Row {
        case: "a german document that writes one phrase twice",
        language: "de",
        document: "Der Bericht, der genaue Bericht.",
        least_phrases: 2,
    },
];

/// The language codes the rows above are read in, in table order.
const LANGUAGES: &[&str] = &["en", "de"];

/// One phrase as the comparison reads it: the span the detector reported and the
/// confidence it reported beside it.
///
/// `Score` is modelled as a float, so the wire carries ONE single-precision value and two
/// paths reporting the same computed confidence agree at that width; it is narrowed here
/// rather than compared as a JSON number so the comparison is the member's own precision
/// and not the width a particular encoder happened to print.
type Phrase = (String, i64, i64, f32);

/// Every phrase of one `KeyPhrases` list, in report order.
fn listed(case: &str, path: &str, phrases: &Value) -> Vec<Phrase> {
    let array = phrases.as_array().unwrap_or_else(|| {
        panic!("case {case:?}, {path}: expected a KeyPhrases array, got {phrases}")
    });
    array
        .iter()
        .map(|phrase| {
            let score = phrase["Score"].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}, {path}: expected a KeyPhrase.Score, got {phrase}")
            });
            assert!(
                score > 0.0 && score < 1.0,
                "case {case:?}, {path}: a key phrase is a detection and never a certainty, \
                 so expected its confidence strictly inside (0, 1), got {phrase}"
            );
            (
                phrase["Text"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}, {path}: expected a KeyPhrase.Text, got {phrase}")
                    })
                    .to_string(),
                phrase["BeginOffset"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}, {path}: expected a BeginOffset, got {phrase}")
                }),
                phrase["EndOffset"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}, {path}: expected an EndOffset, got {phrase}")
                }),
                score as f32,
            )
        })
        .collect()
}

/// The document's phrases ordered the way a client picking the top-N reads them: by
/// descending confidence, the report order breaking a tie.
fn ranking(phrases: &[Phrase]) -> Vec<&str> {
    let mut ranked: Vec<(usize, &Phrase)> = phrases.iter().enumerate().collect();
    ranked.sort_by(|(left_at, left), (right_at, right)| {
        right
            .3
            .total_cmp(&left.3)
            .then_with(|| left_at.cmp(right_at))
    });
    ranked
        .into_iter()
        .map(|(_, phrase)| phrase.0.as_str())
        .collect()
}

/// Create `BUCKET`, so a run's reads and writes have somewhere to go.
async fn create_bucket(comprehend: &Comprehend) {
    let (status, body) = comprehend
        .s3("PUT", &format!("/{BUCKET}"), create_bucket_payload().as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "CreateBucket {BUCKET}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// Write one object.
async fn put_object(comprehend: &Comprehend, key: &str, body: &str) {
    let (status, response) = comprehend
        .s3("PUT", &format!("/{BUCKET}/{key}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "PutObject {key}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&response)
    );
}

/// The JSON documents the `output.tar.gz` at `archive` holds: it is gunzipped, its single
/// `output` member is read, and each line of it is parsed.
fn archive_entries(case: &str, archive: &[u8]) -> Vec<Value> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let mut body = String::new();
    for entry in tar
        .entries()
        .unwrap_or_else(|error| panic!("case {case:?}: the output archive is not a tar: {error}"))
    {
        let mut entry = entry
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable archive entry: {error}"));
        entry
            .read_to_string(&mut body)
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable archive member: {error}"));
    }
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("case {case:?}: output line {line:?} is not JSON: {error}")
            })
        })
        .collect()
}

/// Run one key-phrases job over `documents` (one per line of one input object) and return
/// the output archive's entries, in archive order.
async fn job_entries(comprehend: &Comprehend, language: &str, documents: &[&str]) -> Vec<Value> {
    let case = language;
    put_object(
        comprehend,
        &format!("in-{language}/corpus.txt"),
        &documents.join("\n"),
    )
    .await;
    let submitted = comprehend
        .ok(
            "StartKeyPhrasesDetectionJob",
            &json!({
                "JobName": format!("key-phrases-one-answer-{language}"),
                "LanguageCode": language,
                "InputDataConfig": {
                    "S3Uri": format!("s3://{BUCKET}/in-{language}/"),
                    "InputFormat": "ONE_DOC_PER_LINE",
                },
                "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/out-{language}/") },
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
            }),
        )
        .await;
    let job_id = submitted["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JobId, got {submitted}"))
        .to_string();

    // Wait for the CONDITION the archive's location depends on — the terminal status the
    // clock owes the run — rather than for a span of time.
    let started = Instant::now();
    let properties = loop {
        let described = comprehend
            .ok("DescribeKeyPhrasesDetectionJob", &json!({ "JobId": &job_id }))
            .await;
        let properties = described["KeyPhrasesDetectionJobProperties"].clone();
        let status = properties["JobStatus"].as_str().unwrap_or_default().to_string();
        if status == "COMPLETED" {
            break properties;
        }
        assert!(
            !matches!(status.as_str(), "FAILED" | "STOPPED"),
            "case {case:?}: expected the run to COMPLETE, got {properties}"
        );
        assert!(
            started.elapsed() < SETTLE_TIMEOUT,
            "case {case:?}: the run never reached a terminal status, last read \
             {properties}"
        );
        sleep(POLL_PAUSE);
    };

    let location = properties["OutputDataConfig"]["S3Uri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the archive's location, got {properties}"))
        .to_string();
    let key = location
        .strip_prefix(&format!("s3://{BUCKET}/"))
        .unwrap_or_else(|| panic!("case {case:?}: expected an archive inside {BUCKET}, got {location}"))
        .to_string();
    let (status, archive) = comprehend.s3("GET", &format!("/{BUCKET}/{key}"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reported output archive must be readable, got {status}"
    );
    archive_entries(case, &archive)
}

#[tokio::test]
async fn one_document_carries_one_set_of_key_phrase_confidences_on_every_path() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;

    for language in LANGUAGES {
        let rows: Vec<&Row> = DOCUMENTS
            .iter()
            .filter(|row| row.language == *language)
            .collect();
        let texts: Vec<&str> = rows.iter().map(|row| row.document).collect();

        let batched = comprehend
            .ok(
                "BatchDetectKeyPhrases",
                &json!({ "TextList": texts, "LanguageCode": language }),
            )
            .await;
        let results = batched["ResultList"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("language {language:?}: expected a ResultList, got {batched}"));
        assert_eq!(
            results.len(),
            texts.len(),
            "language {language:?}: one result per submitted document, got {batched}"
        );

        let entries = job_entries(&comprehend, language, &texts).await;
        assert_eq!(
            entries.len(),
            texts.len(),
            "language {language:?}: one output entry per analysed document, got {entries:?}"
        );

        for (position, row) in rows.iter().enumerate() {
            let case = row.case;
            let single = comprehend
                .ok(
                    "DetectKeyPhrases",
                    &json!({ "Text": row.document, "LanguageCode": language }),
                )
                .await;
            let alone = listed(case, "DetectKeyPhrases", &single["KeyPhrases"]);
            let in_batch = listed(
                case,
                "BatchDetectKeyPhrases",
                &results[position]["KeyPhrases"],
            );
            let in_job = listed(
                case,
                "StartKeyPhrasesDetectionJob",
                &entries[position]["KeyPhrases"],
            );

            assert_eq!(
                alone, in_batch,
                "case {case:?}: a document's phrases carry the detector's own confidences, \
                 so the batched fan-out reports the single-document answer for the same \
                 text, got {in_batch:?} against {alone:?}"
            );
            assert_eq!(
                alone, in_job,
                "case {case:?}: the asynchronous run analyses the document with the same \
                 detector, so its archive reports the single-document answer for the same \
                 text, got {in_job:?} against {alone:?}"
            );
            assert_eq!(
                ranking(&alone),
                ranking(&in_job),
                "case {case:?}: a client ranks phrases by Score to pick the top ones, so \
                 every path ranks this document's phrases alike, got {in_job:?} against \
                 {alone:?}"
            );
        }
    }
}

#[tokio::test]
async fn two_phrases_of_one_document_are_ranked_by_their_own_evidence() {
    let comprehend = Comprehend::new();

    for row in DOCUMENTS {
        let case = row.case;
        let single = comprehend
            .ok(
                "DetectKeyPhrases",
                &json!({ "Text": row.document, "LanguageCode": row.language }),
            )
            .await;
        let reported = listed(case, "DetectKeyPhrases", &single["KeyPhrases"]);
        // A document the extractor finds no candidate in yields no phrase at all, which
        // is the row that proves nothing is invented to score.
        if row.least_phrases == 0 {
            assert!(
                reported.is_empty(),
                "case {case:?}: a document holding no content word has no key phrase to \
                 report a confidence for, got {reported:?}"
            );
            continue;
        }
        assert!(
            reported.len() >= row.least_phrases,
            "case {case:?}: expected at least {} of the document's phrases, got \
             {reported:?}",
            row.least_phrases
        );

        // Two spans the document writes DIFFERENTLY are two detections resting on their
        // own material, so they are not reported with one value: a value standing for two
        // unrelated spans is a constant of the scorer rather than this document's own
        // analysis, and it is what leaves the ranking a client reads undefined.
        let mut spellings: Vec<(&str, String)> = Vec::new();
        for (text, _, _, score) in &reported {
            if !spellings.iter().any(|(seen, _)| *seen == text.as_str()) {
                // Every digit the wire carries, so two spans scored off one value are
                // read as the one value they share.
                spellings.push((text.as_str(), format!("{score:.12}")));
            }
        }
        for (left_at, (left, left_score)) in spellings.iter().enumerate() {
            for (right, right_score) in spellings.iter().skip(left_at + 1) {
                assert!(
                    left_score != right_score,
                    "case {case:?}: {left:?} and {right:?} are two detections of their own \
                     material, so expected two confidences rather than the one value \
                     {left_score}, got {reported:?}"
                );
            }
        }
    }
}
