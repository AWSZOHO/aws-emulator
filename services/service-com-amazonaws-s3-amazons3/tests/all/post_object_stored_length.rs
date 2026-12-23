// SPDX-License-Identifier: CC0-1.0

//! What a browser-form upload really STORED, read back the way a client checks one: the
//! length of the object the `POST` created.
//!
//! The rule under test: **the browser-form upload stores exactly the bytes of the form's
//! `file` part and nothing of the `multipart/form-data` framing around it, so every place
//! Amazon S3 states that object's length states the attached file's own byte count — the
//! `Content-Length` of a later `HeadObject` ("retrieves metadata from an object without
//! returning the object itself ... the response is identical to the `GET` response except
//! that there is no response body", `smithy_query(query="doc",shape="HeadObject")`), the
//! bytes a `GetObject` answers, and the `size` the creation's EventBridge `Object Created`
//! detail carries beside its `reason` `POST Object` (Amazon S3 User Guide, *Using
//! EventBridge*; Amazon S3 API Reference, *POST Object*).**
//!
//! Why this is a suite of its own: the other form-upload suites read the stored object back
//! through `GetObject` alone ([`super::post_object_form_upload`]) and pin the creation's
//! `reason` for one payload ([`super::post_object_form_upload`],
//! [`super::object_event_reason_routing_across_regions`]). An automated upload path checks a
//! `POST` by HEADing the key it named and comparing the length it posted, which is the
//! member this suite pins — and the length is where multipart framing leaks: a stored object
//! one `CRLF`, one delimiter line or one trailing boundary too long is a `GET` that still
//! answers 200.
//!
//! The rows are what the rule generalises over — the PAYLOAD: none at all, one byte, bytes
//! carrying `CRLF` line ends, bytes whose lines open with the two hyphens a part delimiter
//! opens with (legal data, and the class a naive splitter cuts in the wrong place), and a
//! multi-kibibyte file. Each row submits the field order a browser form and an automated
//! poster both write — `key` first and the file last — and every wait is on the DELIVERY,
//! never on the clock.

use serde_json::json;

use super::object_event_notifications::{queue_arn, Answer, Destination, Emulator};
use super::post_object_form_upload::{
    authentication_fields, form_document, form_media_type, permissive_policy_over,
};

/// The bucket whose two creation paths this suite posts to, the queues its events reach and
/// the rule that routes them.
const BUCKET: &str = "post-length-read-back";
const NATIVE_QUEUE: &str = "post-length-native-queue";
const BUS_QUEUE: &str = "post-length-bus-queue";
const RULE: &str = "post-length-reason";

/// The name the browser states for the attached file. The key is the form's own `key` field,
/// so the filename is only what the part announces.
const FILE_NAME: &str = "report.bin";

/// The `source`, `detail-type` and `reason` Amazon S3 publishes a form upload's creation
/// under — spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make this suite pass.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";
const POST_REASON: &str = "POST Object";

/// One row: the case, the key the form names, and the bytes it attaches.
struct Posted {
    case: &'static str,
    key: &'static str,
    bytes: Vec<u8>,
}

/// `POST /<bucket>/` — one browser-form upload of `bytes` at `key`, carrying the
/// presentation that authenticates a form (the `policy` and the four fields that sign it)
/// and asking for the `201` the form's own `success_action_status` names.
async fn post_form(emulator: &Emulator, key: &str, bytes: &[u8]) -> Answer {
    let mut fields: Vec<(String, String)> = vec![
        ("key".to_string(), key.to_string()),
        ("success_action_status".to_string(), "201".to_string()),
    ];
    fields.extend(authentication_fields(&permissive_policy_over(&[
        "key",
        "success_action_status",
    ])));
    let submitted: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let media_type = form_media_type();
    emulator
        .send(
            "s3",
            "POST",
            &format!("/{BUCKET}/"),
            &[("content-type", media_type.as_str())],
            form_document(
                &submitted,
                Some((FILE_NAME, bytes, Some("application/octet-stream"))),
            ),
        )
        .await
}

/// `HEAD /<bucket>/<key>` — `HeadObject`, which is how a poster checks what its `POST`
/// stored.
async fn head_object(emulator: &Emulator, key: &str) -> Answer {
    emulator
        .send("s3", "HEAD", &format!("/{BUCKET}/{key}"), &[], Vec::new())
        .await
}

/// `GET /<bucket>/<key>` — `GetObject`, the second reader the stored bytes are held against.
async fn get_object(emulator: &Emulator, key: &str) -> Answer {
    emulator
        .send("s3", "GET", &format!("/{BUCKET}/{key}"), &[], Vec::new())
        .await
}

/// RULE: a form upload stores exactly the bytes of its `file` part, so `HeadObject` reports
/// that byte count as the object's `Content-Length`, `GetObject` answers those same bytes,
/// and the creation's `Object Created` envelope reports the same `size` under the `reason` of
/// a form upload.
#[tokio::test]
async fn a_form_upload_stores_exactly_the_bytes_of_its_file_part() {
    let emulator = Emulator::new();
    emulator.create_bucket(BUCKET).await;

    // The bucket's own notification configuration is here for the `EventBridgeConfiguration`
    // beside it, which is what "enables delivery of events to Amazon EventBridge": its queue
    // destination names an event no upload is, so the only thing that reaches the queue below
    // is what the BUS delivered.
    let _native = emulator.create_queue(NATIVE_QUEUE).await;
    let bus = emulator.create_queue(BUS_QUEUE).await;
    let native_arn = queue_arn(NATIVE_QUEUE);
    emulator
        .put_notification(
            BUCKET,
            &Destination::queue(&native_arn),
            &["s3:ObjectRemoved:Delete"],
            &[],
            true,
        )
        .await;

    // One rule pinning this bucket's form-upload creations, exactly as an application that
    // tells the two creation APIs apart writes it.
    emulator
        .events(
            "PutRule",
            &json!({
                "Name": RULE,
                "EventPattern": json!({
                    "source": [S3_SOURCE],
                    "detail-type": [OBJECT_CREATED],
                    "detail": { "bucket": { "name": [BUCKET] }, "reason": [POST_REASON] },
                })
                .to_string(),
            }),
        )
        .await;
    let targeted = emulator
        .events(
            "PutTargets",
            &json!({
                "Rule": RULE,
                "Targets": [{ "Id": "the-queue", "Arn": queue_arn(BUS_QUEUE) }],
            }),
        )
        .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "every target of the reason-scoped rule must be accepted, got {targeted}"
    );

    let rows: Vec<Posted> = vec![
        Posted {
            case: "a file carrying no bytes at all",
            key: "lengths/empty.bin",
            bytes: Vec::new(),
        },
        Posted {
            case: "a file of one byte",
            key: "lengths/one.bin",
            bytes: b"x".to_vec(),
        },
        Posted {
            case: "a file whose bytes carry CRLF line ends",
            key: "lengths/crlf.bin",
            bytes: b"first\r\nsecond\r\n".to_vec(),
        },
        Posted {
            case: "a file whose lines open with the two hyphens a part delimiter opens with",
            key: "lengths/hyphens.bin",
            bytes: b"--not-a-delimiter\r\n--nor-is-this--\r\n".to_vec(),
        },
        Posted {
            case: "a multi-kibibyte file",
            key: "lengths/large.bin",
            // A byte pattern whose period does not divide the payload, so a copy that lost or
            // repeated a run of it reads back differently rather than identically.
            bytes: (0..4096u32)
                .map(|index| u8::try_from(index % 251).unwrap_or_default())
                .collect(),
        },
    ];

    for row in &rows {
        let Posted { case, key, bytes } = row;
        let posted = post_form(&emulator, key, bytes).await;
        assert_eq!(
            posted.status,
            201,
            "case {case:?}: the upload must answer the status the form asked for, got {} with \
             {}",
            posted.status,
            posted.text()
        );

        let expected_length = bytes.len().to_string();
        let headed = head_object(&emulator, key).await;
        assert_eq!(
            headed.status,
            200,
            "case {case:?}: HeadObject on the posted key must answer 200, got {}",
            headed.status
        );
        assert_eq!(
            headed.header("content-length"),
            Some(expected_length.clone()),
            "case {case:?}: expected HeadObject to report the posted length {expected_length}, \
             got {:?}",
            headed.header("content-length")
        );
        assert!(
            headed.bytes().is_empty(),
            "case {case:?}: HeadObject answers no body, got {} byte(s)",
            headed.bytes().len()
        );

        let read = get_object(&emulator, key).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetObject on the posted key must answer 200, got {}",
            read.status
        );
        assert!(
            read.bytes() == bytes.as_slice(),
            "case {case:?}: expected the stored object to be the {} byte(s) the form attached, \
             got {} byte(s)",
            bytes.len(),
            read.bytes().len()
        );

        let envelope = emulator.delivered(&bus).await.unwrap_or_else(|| {
            panic!("case {case:?}: the rule pinning {POST_REASON:?} must receive the creation")
        });
        for (pointer, expected) in [
            ("/source", json!(S3_SOURCE)),
            ("/detail-type", json!(OBJECT_CREATED)),
            ("/detail/reason", json!(POST_REASON)),
            ("/detail/bucket/name", json!(BUCKET)),
            ("/detail/object/key", json!(key)),
        ] {
            let actual = envelope
                .pointer(pointer)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} of the creation's envelope to be {expected}, \
                 got {actual} in {envelope}"
            );
        }
        assert_eq!(
            envelope.pointer("/detail/object/size").and_then(|size| size.as_u64()),
            u64::try_from(bytes.len()).ok(),
            "case {case:?}: expected the envelope to report the posted length {}, got {envelope}",
            bytes.len()
        );
    }
}
