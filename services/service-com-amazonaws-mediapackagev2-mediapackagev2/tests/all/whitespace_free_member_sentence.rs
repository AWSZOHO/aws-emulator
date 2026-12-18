// SPDX-License-Identifier: CC0-1.0

//! The sentence mediapackagev2 refuses a member that may hold NO whitespace with.
//!
//! Two shapes of this model are `@pattern "^[\S]+$"` — `EntityTag`, the concurrency
//! precondition every conditional write takes, and `IdempotencyToken`, the client token
//! every create takes — and that pattern admits every character except whitespace. The
//! refusal for such a member therefore states the whitespace it forbids ("Member must not
//! contain any whitespace") rather than the regex itself: the regex is an internal detail
//! a caller can act on nothing with, while "no whitespace" is the repair.
//!
//! The rule is asserted over a TABLE rather than over one request: every operation of the
//! surface that takes one of those two members, crossed with values that differ in HOW the
//! whitespace sits in them (one space, several, a tab, and a value on the member's declared
//! maximum length). Both members travel in a request header, whose surrounding spaces are
//! not part of the value, so every row carries its whitespace INSIDE the value.
//!
//! The other side of the rule is asserted too: the same member with a whitespace-free value
//! is not refused this way, so the sentence is about the whitespace and not about the
//! member being present. The last test walks the whole conditional-cancel path — read the
//! ETag, be refused for a whitespace-bearing one, then cancel with the real one.

use serde_json::{json, Value};

use crate::channel_lifecycle::{error_type, Emulator};
use crate::rejection_rule_and_negative_paths::{epoch_seconds_from_now, harvest_body};

/// The hierarchy every row addresses. Nothing in the rule depends on these names, which is
/// part of what the table asserts.
const GROUP: &str = "ws-group";
const CHANNEL: &str = "ws-chan";
const ENDPOINT: &str = "ws-endpoint";
const MANIFEST: &str = "index";
const JOB: &str = "ws-job";

/// The header `EntityTag` is bound to on every conditional write (`ETag`, model member
/// `httpHeader: x-amzn-update-if-match`).
const ETAG_HEADER: &str = "x-amzn-update-if-match";

/// The header `IdempotencyToken` is bound to on every create (`ClientToken`, model member
/// `httpHeader: x-amzn-client-token`).
const TOKEN_HEADER: &str = "x-amzn-client-token";

/// The `Message` of an error envelope.
fn message(body: &Value) -> &str {
    body.get("Message").and_then(Value::as_str).unwrap_or("")
}

/// The `ValidationExceptionType` of an error envelope.
fn validation_type(body: &Value) -> &str {
    body.get("ValidationExceptionType")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The whole sentence a whitespace-bearing value of `member` is refused with.
fn expected_sentence(member: &str) -> String {
    format!(
        "Validation error encountered at request.{member}: Member must not contain any \
         whitespace. Check the value you specified in your request and then try again"
    )
}

/// One operation that takes a member whose pattern admits no whitespace: how it is
/// addressed, the header the member travels in, and the member path its refusal names.
struct MemberCase {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    header: &'static str,
    member: &'static str,
}

/// Values that carry whitespace, differing in how much of it and where.
///
/// `EntityTag` and `IdempotencyToken` are `@length 1..256`, so the last row sits on that
/// published maximum with the whitespace in the middle of it.
fn whitespace_values() -> Vec<(String, String)> {
    let padded = format!("{}{}{}", "a".repeat(127), ' ', "b".repeat(128));
    assert_eq!(padded.chars().count(), 256, "the long row sits on the maximum");
    vec![
        ("one space inside the value".to_string(), "abc def".to_string()),
        (
            "several spaces inside the value".to_string(),
            "abc   def".to_string(),
        ),
        ("a tab inside the value".to_string(), "abc\tdef".to_string()),
        (
            "a value repeated with a space between the copies".to_string(),
            "GlfT4u+ GlfT4u+".to_string(),
        ),
        (
            "whitespace inside a value of the maximum length".to_string(),
            padded,
        ),
    ]
}

/// The group, channel, origin endpoint and harvest job the rows address.
async fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let (status, body) = emulator.create_group(GROUP, json!({})).await;
    assert_eq!(status, 200, "setup: CreateChannelGroup got {status} {body}");
    let (status, body) = emulator.create_channel(GROUP, CHANNEL, json!({})).await;
    assert_eq!(status, 200, "setup: CreateChannel got {status} {body}");
    let (status, body) = emulator
        .create_endpoint(
            GROUP,
            CHANNEL,
            ENDPOINT,
            json!({
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": MANIFEST}],
            }),
        )
        .await;
    assert_eq!(status, 200, "setup: CreateOriginEndpoint got {status} {body}");
    let (status, body) = create_job(&emulator, JOB).await;
    assert_eq!(status, 200, "setup: CreateHarvestJob got {status} {body}");
    emulator
}

/// A harvest job whose window ends far enough ahead that the job is still cancellable.
async fn create_job(emulator: &Emulator, name: &str) -> (u16, Value) {
    let start = epoch_seconds_from_now(60.0);
    let mut body = harvest_body(start, start + 3600.0, &[MANIFEST]);
    body["HarvestJobName"] = json!(name);
    emulator
        .call(
            "POST",
            &format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint/{ENDPOINT}/harvestJob"),
            Some(body),
        )
        .await
}

/// Every operation of this surface that takes an `EntityTag` or an `IdempotencyToken`.
/// `suffix` makes each create row address a name of its own, so a repeated row is a create
/// and not a collision.
fn member_cases(suffix: &str) -> Vec<MemberCase> {
    let channel_path = format!("/channelGroup/{GROUP}/channel/{CHANNEL}/");
    let endpoint_path =
        format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint/{ENDPOINT}");
    let start = epoch_seconds_from_now(60.0);
    let mut job_body = harvest_body(start, start + 3600.0, &[MANIFEST]);
    job_body["HarvestJobName"] = json!(format!("job-{suffix}"));
    vec![
        MemberCase {
            operation: "CancelHarvestJob",
            method: "PUT",
            path: format!("{endpoint_path}/harvestJob/{JOB}"),
            body: None,
            header: ETAG_HEADER,
            member: "eTag",
        },
        MemberCase {
            operation: "UpdateChannel",
            method: "PUT",
            path: channel_path,
            body: Some(json!({"Description": "updated"})),
            header: ETAG_HEADER,
            member: "eTag",
        },
        MemberCase {
            operation: "UpdateChannelGroup",
            method: "PUT",
            path: format!("/channelGroup/{GROUP}"),
            body: Some(json!({"Description": "updated"})),
            header: ETAG_HEADER,
            member: "eTag",
        },
        MemberCase {
            operation: "UpdateOriginEndpoint",
            method: "PUT",
            path: endpoint_path.clone(),
            body: Some(json!({
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": MANIFEST}],
            })),
            header: ETAG_HEADER,
            member: "eTag",
        },
        MemberCase {
            operation: "CreateChannelGroup",
            method: "POST",
            path: "/channelGroup".to_string(),
            body: Some(json!({"ChannelGroupName": format!("group-{suffix}")})),
            header: TOKEN_HEADER,
            member: "clientToken",
        },
        MemberCase {
            operation: "CreateChannel",
            method: "POST",
            path: format!("/channelGroup/{GROUP}/channel"),
            body: Some(json!({"ChannelName": format!("chan-{suffix}")})),
            header: TOKEN_HEADER,
            member: "clientToken",
        },
        MemberCase {
            operation: "CreateOriginEndpoint",
            method: "POST",
            path: format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint"),
            body: Some(json!({
                "OriginEndpointName": format!("ep-{suffix}"),
                "ContainerType": "TS",
                "HlsManifests": [{"ManifestName": MANIFEST}],
            })),
            header: TOKEN_HEADER,
            member: "clientToken",
        },
        MemberCase {
            operation: "CreateHarvestJob",
            method: "POST",
            path: format!("{endpoint_path}/harvestJob"),
            body: Some(job_body),
            header: TOKEN_HEADER,
            member: "clientToken",
        },
    ]
}

#[tokio::test]
async fn a_whitespace_bearing_value_is_refused_with_the_whitespace_sentence() {
    let emulator = seeded().await;
    for (index, (what, value)) in whitespace_values().into_iter().enumerate() {
        for case in member_cases(&format!("ws-{index}")) {
            let label = format!("{} with {what}", case.operation);
            let (status, body) = emulator
                .call_with_headers(
                    case.method,
                    &case.path,
                    case.body.clone(),
                    &[(case.header, value.as_str())],
                )
                .await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status} {body}"
            );
            assert_eq!(
                error_type(&body),
                "ValidationException",
                "case {label:?}: expected a ValidationException, got {body}"
            );
            assert_eq!(
                validation_type(&body),
                "MEMBER_DOES_NOT_MATCH_PATTERN",
                "case {label:?}: expected MEMBER_DOES_NOT_MATCH_PATTERN, got {body}"
            );
            let expected = expected_sentence(case.member);
            assert_eq!(
                message(&body),
                expected,
                "case {label:?}: expected the message {expected:?}, got {:?}",
                message(&body)
            );
            // The sentence states the requirement, not the model's own regex, and does not
            // echo what the caller sent.
            for leak in ["\\S", "regular expression", value.as_str()] {
                assert!(
                    !message(&body).contains(leak),
                    "case {label:?}: the message must not carry {leak:?}, got {:?}",
                    message(&body)
                );
            }
        }
    }
}

#[tokio::test]
async fn a_whitespace_free_value_of_the_same_member_is_not_refused_that_way() {
    let emulator = seeded().await;
    // Whitespace-free values of the same members, differing in length and character set:
    // whatever each operation then answers, none of them may be the whitespace refusal.
    let long = "z".repeat(256);
    let clean = ["abc", "GlfT4u+", long.as_str(), "0", "a-b_c.d/e"];
    for (index, value) in clean.into_iter().enumerate() {
        for case in member_cases(&format!("clean-{index}")) {
            let label = format!("{} with a whitespace-free value", case.operation);
            let (status, body) = emulator
                .call_with_headers(case.method, &case.path, case.body.clone(), &[(case.header, value)])
                .await;
            assert_ne!(
                message(&body),
                expected_sentence(case.member),
                "case {label:?}: a value with no whitespace must not earn the whitespace \
                 refusal, got {status} {body}"
            );
            assert_ne!(
                validation_type(&body),
                "MEMBER_DOES_NOT_MATCH_PATTERN",
                "case {label:?}: a value the pattern admits must not be refused for it, got \
                 {status} {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_refused_cancel_leaves_the_job_cancellable_with_its_real_etag() {
    let emulator = seeded().await;
    let job_path =
        format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint/{ENDPOINT}/harvestJob/{JOB}");

    let (status, read) = emulator.call("GET", &job_path, None).await;
    assert_eq!(status, 200, "GetHarvestJob expected 200, got {status} {read}");
    let etag = read["ETag"].as_str().unwrap_or_default().to_string();
    assert!(!etag.is_empty(), "GetHarvestJob must report an ETag, got {read}");
    let status_before = read["Status"].as_str().unwrap_or_default().to_string();

    // The recorded shape of a whitespace-bearing precondition: the real tag, twice, with a
    // space between the copies.
    let (status, body) = emulator
        .call_with_headers(
            "PUT",
            &job_path,
            None,
            &[(ETAG_HEADER, &format!("{etag} {etag}"))],
        )
        .await;
    assert_eq!(status, 400, "the refused cancel expected 400, got {status} {body}");
    assert_eq!(
        message(&body),
        expected_sentence("eTag"),
        "the refused cancel must state the whitespace requirement, got {:?}",
        message(&body)
    );

    // The refusal wrote nothing: the job still holds the status and the tag it had.
    let (status, read) = emulator.call("GET", &job_path, None).await;
    assert_eq!(status, 200, "GetHarvestJob expected 200, got {status} {read}");
    assert_eq!(
        read["ETag"].as_str(),
        Some(etag.as_str()),
        "the refused cancel must leave the ETag alone, got {read}"
    );
    assert_eq!(
        read["Status"].as_str(),
        Some(status_before.as_str()),
        "the refused cancel must leave the status alone, got {read}"
    );

    // And the same call with the tag the read reported is served.
    let (status, body) = emulator
        .call_with_headers("PUT", &job_path, None, &[(ETAG_HEADER, &etag)])
        .await;
    assert_eq!(status, 200, "the cancel expected 200, got {status} {body}");
    let (status, read) = emulator.call("GET", &job_path, None).await;
    assert_eq!(status, 200, "GetHarvestJob expected 200, got {status} {read}");
    assert_eq!(
        read["Status"].as_str(),
        Some("CANCELLED"),
        "the cancelled job must report CANCELLED, got {read}"
    );
}
