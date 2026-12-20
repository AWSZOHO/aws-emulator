// SPDX-License-Identifier: CC0-1.0

//! Which sentence a replayed `LookupEvents` marker is refused with, over the two classes
//! CloudTrail tells apart.
//!
//! A lookup marker is sealed over two independent things: the EVENT SET the lookup reads —
//! `EventCategory`, which "specifies the event category" and whose absence means "no
//! Insights events are returned", so the two categories are two different sets rather than
//! two filters over one — and the FILTER the lookup narrows that set with (the Region, the
//! lookup attributes, the window).
//!
//! RULE: a readable marker that does not continue the lookup it is sent with is refused
//! `InvalidNextTokenException` (HTTP 400) and the sentence of its class: a marker sealed
//! over a DIFFERENT event category names a page of a set this lookup never walks and is
//! refused with the invalid-pagination-token sentence, while a marker of the SAME category
//! sent with another filter is refused with the token/request-mismatch sentence. A value
//! that is no marker at all keeps the unreadable-marker sentence, and a marker sent with
//! the parameters that minted it still serves the next page.
//!
//! Each row varies what the rule generalises over — which filter minted the marker, and
//! which part of the request the replay changed — so what is asserted is the SPLIT between
//! the classes rather than one request of one of them.

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status every client refusal of this service carries.
const REFUSED_STATUS: u16 = 400;

/// The error code every `NextToken` refusal of a lookup carries.
const INVALID_NEXT_TOKEN: &str = "InvalidNextTokenException";

/// The sentence for a marker replayed against another EVENT CATEGORY.
const INVALID_MARKER: &str = "The pagination token included in this request is invalid. This \
     can occur if you are reusing a pagination token (also known as a NextToken) from a \
     different request. Try running the request again to get a new pagination token.";

/// The sentence for a marker of this event set replayed with another FILTER.
const MISMATCHED_MARKER: &str = "Your pagination token does not match your request";

/// The sentence for a value that is no marker of this service at all.
const UNREADABLE_MARKER: &str = "Can't decrypt marker";

/// The destination bucket every trail in this suite is pointed at.
const BUCKET: &str = "category-seal-bucket";

/// Record enough served calls that a one-event page has a boundary to mint a marker at.
async fn record_events(emulator: &Emulator) {
    for name in ["seal-one", "seal-two", "seal-three"] {
        emulator
            .call(
                "CreateTrail",
                &json!({ "Name": name, "S3BucketName": BUCKET }),
            )
            .await
            .expect_ok("CreateTrail for the event history");
    }
}

/// The marker a one-event page of `request` hands back.
async fn marker_for(emulator: &Emulator, case: &str, request: &Value) -> String {
    let mut first_page = request.clone();
    first_page["MaxResults"] = json!(1);
    emulator
        .call("LookupEvents", &first_page)
        .await
        .expect_ok(case)
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a page boundary issues a marker"))
        .to_string()
}

/// RULE: the sentence a replayed marker is refused with is decided by WHICH seal the replay
/// broke — the event category, or the filter inside it.
#[tokio::test]
async fn a_marker_replayed_into_another_event_category_is_refused_as_an_invalid_token() {
    let emulator = Emulator::new();
    record_events(&emulator).await;

    // The filters a marker is minted over: a named-event filter, and the unfiltered lookup.
    // The rule is about the seal, not about the filter that happens to be under it.
    let minted: Vec<(&str, Value)> = vec![
        (
            "a marker minted by an EventName lookup",
            json!({ "LookupAttributes": [
                { "AttributeKey": "EventName", "AttributeValue": "CreateTrail" },
            ] }),
        ),
        ("a marker minted by an unfiltered lookup", json!({})),
    ];

    for (mint_case, mint_request) in &minted {
        let issued = marker_for(&emulator, mint_case, mint_request).await;

        // (case, the token the replay sends, the parameters it sends it with, the sentence)
        let mut rows: Vec<(String, String, Value, &str)> = vec![
            (
                format!("{mint_case}, replayed with the Insights category"),
                issued.clone(),
                {
                    let mut replay = mint_request.clone();
                    replay["EventCategory"] = json!("insight");
                    replay
                },
                INVALID_MARKER,
            ),
            (
                // The category is the OUTER seal: a replay that changes it and the filter
                // broke the category seal first, so it is still that class.
                format!("{mint_case}, replayed with the Insights category and another filter"),
                issued.clone(),
                json!({
                    "EventCategory": "insight",
                    "LookupAttributes": [
                        { "AttributeKey": "ReadOnly", "AttributeValue": "true" },
                    ],
                }),
                INVALID_MARKER,
            ),
            (
                format!("{mint_case}, replayed with another attribute value"),
                issued.clone(),
                json!({ "LookupAttributes": [
                    { "AttributeKey": "EventName", "AttributeValue": "GetTrailStatus" },
                ] }),
                MISMATCHED_MARKER,
            ),
            (
                format!("{mint_case}, replayed with another attribute key"),
                issued.clone(),
                json!({ "LookupAttributes": [
                    { "AttributeKey": "ReadOnly", "AttributeValue": "false" },
                ] }),
                MISMATCHED_MARKER,
            ),
            (
                format!("{mint_case}, replayed with a window bound added"),
                issued.clone(),
                {
                    let mut replay = mint_request.clone();
                    replay["StartTime"] = json!(1_700_000_000i64);
                    replay
                },
                MISMATCHED_MARKER,
            ),
            (
                format!("{mint_case}, truncated to half its length"),
                issued[..issued.len() / 2].to_string(),
                mint_request.clone(),
                UNREADABLE_MARKER,
            ),
        ];
        // A filtered marker also has the "filter dropped" replay; the unfiltered one does
        // not, since there is nothing to drop.
        if mint_request.get("LookupAttributes").is_some() {
            rows.push((
                format!("{mint_case}, replayed with every attribute dropped"),
                issued.clone(),
                json!({}),
                MISMATCHED_MARKER,
            ));
        }

        for (case, token, parameters, expected) in &rows {
            let mut request = json!({ "MaxResults": 1, "NextToken": token });
            if let Some(members) = parameters.as_object() {
                for (member, value) in members {
                    request[member] = value.clone();
                }
            }
            let reply = emulator.call("LookupEvents", &request).await;
            reply.expect_error(case, REFUSED_STATUS, INVALID_NEXT_TOKEN);
            assert_eq!(
                reply.message(),
                *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }

        // The contrast that makes the rows above refusals of a BROKEN seal and not of
        // paging itself: the same marker, sent with the parameters that minted it, serves
        // the next page.
        let mut continued = mint_request.clone();
        continued["MaxResults"] = json!(1);
        continued["NextToken"] = json!(issued);
        let reply = emulator.call("LookupEvents", &continued).await;
        let events = reply
            .expect_ok(mint_case)
            .get("Events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            events.len(),
            1,
            "case {mint_case:?}: the marker sent with its own parameters must serve the \
             next page, got {:?}",
            reply.body
        );
    }
}

/// RULE: the category seal is about the SET a lookup reads, not about the Region it reads
/// it in — a marker replayed in another Region states the same category and is refused as a
/// filter mismatch.
#[tokio::test]
async fn a_marker_replayed_in_another_region_is_refused_as_a_filter_mismatch() {
    let emulator = Emulator::new();
    record_events(&emulator).await;

    let issued = marker_for(&emulator, "the home-Region lookup", &json!({})).await;

    for region in ["us-west-2", "eu-west-1", "ap-southeast-2"] {
        let reply = emulator
            .call_in(
                "LookupEvents",
                region,
                &json!({ "MaxResults": 1, "NextToken": issued }),
            )
            .await;
        let case = format!("the {HOME_REGION} marker replayed in {region}");
        reply.expect_error(&case, REFUSED_STATUS, INVALID_NEXT_TOKEN);
        assert_eq!(
            reply.message(),
            MISMATCHED_MARKER,
            "case {case:?}: expected {MISMATCHED_MARKER:?}, got {:?}",
            reply.message()
        );
    }
}
