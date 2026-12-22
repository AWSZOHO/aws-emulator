// SPDX-License-Identifier: CC0-1.0

//! A campaign whose buffer is AT its ceiling still answers a repeated `clientToken` with
//! the id the request it still holds was given.
//!
//! Both batch operations are documented idempotent, so the token is resolved against the
//! campaign's buffer ahead of EVERY per-request refusal the repeated submission's own
//! values would earn — the channel-configuration check and the expiration check, which
//! `repeated_batch_answers_the_pending_token.rs` pins, and the buffer-ceiling check this
//! suite pins, which no case reached before: a buffer holding
//! `MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN` requests takes no further request, yet a repeat
//! asks it to take none — the request is already there and will still be placed, so
//! reporting the repeat as a per-request failure would describe a request the store
//! holds.
//!
//! The cases drive real HTTP through the router the production entrypoint serves, over a
//! table spanning what the rule generalises over at that ceiling: which refusal a FRESH
//! submission of the repeated values earns there (the ceiling itself, an expiration the
//! clock has passed, a channel the campaign is no longer configured for), on both batch
//! operations, whose ceiling refusals carry each model's own code
//! (`FailureCode$BufferLimitExceeded` for the dial batch,
//! `ProfileOutboundRequestFailureCode$Conflict` for the profile one). Every case carries a
//! fresh `clientToken` beside the repeat in the same batch, so each pins the other
//! direction too: at the ceiling a submission the campaign holds nothing for is still
//! refused.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State,
    MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN,
};

use super::common::{
    call, create_campaign_with, drive_lifecycle, instant, router_with_engine, two_channel_config,
    Harness,
};

/// How many requests one batch carries while a case fills a buffer: the largest each
/// model's own list admits (source: `OutboundRequestList` `@length` 1..25 and
/// `ProfileOutboundRequestList` `@length` 1..20), so a fill is the fewest calls the API
/// allows.
const DIAL_BATCH_MAX: usize = 25;
const PROFILE_BATCH_MAX: usize = 20;

/// The shared telephony-and-SMS config with the telephony block taken OUT — the campaign a
/// pending telephony request is no longer configured for, which
/// `UpdateCampaignChannelSubtypeConfig` writes while the campaign is still `Running`.
fn sms_only_config() -> Value {
    let mut config = two_channel_config();
    let members = config
        .as_object_mut()
        .expect("the shared two-channel config is an object");
    members.remove("telephony");
    Value::Object(members.clone())
}

/// One telephony dial request: `clientToken` and the `expirationTime` `offset_secs` from
/// now, with every member `TelephonyChannelSubtypeParameters` marks `@required`.
fn dial_request(client_token: &str, offset_secs: f64) -> Value {
    json!({
        "clientToken": client_token,
        "expirationTime": instant(offset_secs),
        "channelSubtypeParameters": {
            "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
        },
    })
}

/// One profile outbound request: `clientToken` with a `profileId` the member's modelled
/// `^[a-f0-9]{32}$` pattern admits, and the `expirationTime` `offset_secs` from now when
/// the row carries one at all (the member is optional).
fn profile_request(client_token: &str, offset_secs: Option<f64>) -> Value {
    let mut request = json!({
        "clientToken": client_token,
        "profileId": "0123456789abcdef0123456789abcdef",
    });
    if let Some(offset_secs) = offset_secs {
        request["expirationTime"] = Value::String(instant(offset_secs));
    }
    request
}

/// What one batch answered: `(clientToken, id)` per successful request and
/// `(clientToken, failureCode, id)` per failed one. A batch reporting each request on its
/// own is HTTP 200 whatever those reports say.
#[allow(clippy::type_complexity)]
async fn submit(
    router: &Harness,
    region: &str,
    campaign: &str,
    suffix: &str,
    member: &str,
    requests: Vec<Value>,
    case: &str,
) -> (
    Vec<(String, String)>,
    Vec<(String, String, Option<String>)>,
) {
    let mut body = serde_json::Map::new();
    body.insert(member.to_string(), Value::Array(requests));
    let (status, response) = call(
        router,
        region,
        "PUT",
        &format!("/v2/campaigns/{campaign}{suffix}"),
        &Value::Object(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a batch reporting each request on its own is still HTTP 200, got \
         {status} {response}"
    );
    let text_at = |entry: &Value, member: &str| -> String {
        entry
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or("<absent>")
            .to_string()
    };
    let entries = |member: &str| -> Vec<Value> {
        response
            .get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let successful = entries("successfulRequests")
        .iter()
        .map(|entry| (text_at(entry, "clientToken"), text_at(entry, "id")))
        .collect();
    let failed = entries("failedRequests")
        .iter()
        .map(|entry| {
            (
                text_at(entry, "clientToken"),
                text_at(entry, "failureCode"),
                entry
                    .get("id")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
            )
        })
        .collect();
    (successful, failed)
}

/// The id a batch reported for `client_token`, asserting it was reported as taken at all.
fn taken_id(successful: &[(String, String)], client_token: &str, case: &str) -> String {
    successful
        .iter()
        .find(|(token, _)| token == client_token)
        .map(|(_, id)| id.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {client_token:?} reported as taken, got {successful:?}")
        })
}

/// How many requests the campaign's dial buffer holds, and the id it holds under
/// `client_token`.
fn dial_buffer(
    engine: &engine::InMemoryEngine,
    region: &str,
    campaign: &str,
    client_token: &str,
) -> (usize, Option<String>) {
    let state = engine.state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>();
    let store = state.lock();
    let stored = store
        .campaign(region, campaign)
        .expect("the campaign under test");
    (
        stored.outbound_requests.len(),
        stored
            .outbound_requests
            .get(client_token)
            .map(|request| request.id.clone()),
    )
}

/// How many requests the campaign's profile buffer holds, and the id it holds under
/// `client_token`.
fn profile_buffer(
    engine: &engine::InMemoryEngine,
    region: &str,
    campaign: &str,
    client_token: &str,
) -> (usize, Option<String>) {
    let state = engine.state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>();
    let store = state.lock();
    let stored = store
        .campaign(region, campaign)
        .expect("the campaign under test");
    (
        stored.profile_outbound_requests.len(),
        stored
            .profile_outbound_requests
            .get(client_token)
            .map(|request| request.id.clone()),
    )
}

/// One repeat submitted to a campaign whose buffer is AT its ceiling: the
/// `expirationTime` offset the repeat carries, whether the channel it was taken for is
/// still configured by then, and the code a FRESH token carrying those same values earns
/// there.
#[derive(Debug, Clone, Copy)]
struct Repeat {
    case: &'static str,
    telephony_configured: bool,
    repeat_expiration_secs: f64,
    fresh_failure_code: &'static str,
}

/// Each row differs along what the rule generalises over at the ceiling: which refusal the
/// repeated values earn a token the campaign holds nothing for — the ceiling itself, an
/// expiration already passed, or a channel the campaign is no longer configured for.
const DIAL_REPEATS: &[Repeat] = &[
    Repeat {
        case: "a byte-identical repeat into a full buffer",
        telephony_configured: true,
        repeat_expiration_secs: 3_600.0,
        fresh_failure_code: "BufferLimitExceeded",
    },
    Repeat {
        case: "a repeat into a full buffer carrying an expiration the clock has passed",
        telephony_configured: true,
        repeat_expiration_secs: -3_600.0,
        fresh_failure_code: "InvalidInput",
    },
    Repeat {
        case: "a repeat into a full buffer whose channel was de-configured meanwhile",
        telephony_configured: false,
        repeat_expiration_secs: 3_600.0,
        fresh_failure_code: "InvalidInput",
    },
    Repeat {
        case: "a repeat into a full buffer, de-configured and expired at once",
        telephony_configured: false,
        repeat_expiration_secs: -3_600.0,
        fresh_failure_code: "InvalidInput",
    },
];

/// A dial buffer at `MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN` answers a repeated token with the
/// id its pending request was given, while a fresh token submitting the same values is
/// refused on those values' own merits.
#[tokio::test]
async fn a_full_dial_buffer_still_answers_its_pending_token() {
    let region = "us-west-2";
    let instance = "full-buffer-answers-pending-token";
    let (router, engine) = router_with_engine();
    let case = "filling the dial buffer to its ceiling";

    let campaign = create_campaign_with(
        &router,
        region,
        instance,
        "full-dial-buffer",
        json!({"channelSubtypeConfig": two_channel_config()}),
    )
    .await;
    drive_lifecycle(&router, region, &campaign, &["start"], case).await;

    // The submission the campaign accepts and keeps, then enough further requests to
    // leave the buffer holding exactly its ceiling.
    let (successful, failed) = submit(
        &router,
        region,
        &campaign,
        "/outbound-requests",
        "outboundRequests",
        vec![dial_request("pending", 3_600.0)],
        case,
    )
    .await;
    assert!(
        failed.is_empty(),
        "case {case:?}: the first submission is for a configured channel inside its \
         expiration, got {successful:?} / {failed:?}"
    );
    let accepted_id = taken_id(&successful, "pending", case);

    let mut taken = 1;
    while taken < MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN {
        let batch: Vec<Value> = (taken
            ..(taken + DIAL_BATCH_MAX).min(MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN))
            .map(|slot| dial_request(&format!("fill-{slot}"), 3_600.0))
            .collect();
        taken += batch.len();
        let (_, failed) = submit(
            &router,
            region,
            &campaign,
            "/outbound-requests",
            "outboundRequests",
            batch,
            case,
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {case:?}: every request up to the ceiling is taken, got {failed:?} at \
             {taken} taken"
        );
    }
    let (held, pending_id) = dial_buffer(&engine, region, &campaign, "pending");
    assert_eq!(
        held, MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN,
        "case {case:?}: expected the buffer at its ceiling, got {held}"
    );

    for (row, repeat) in DIAL_REPEATS.iter().enumerate() {
        let case = format!("{} (row {row})", repeat.case);
        // A repeat stores nothing, so every row meets the same full buffer; the
        // campaign's configuration is written afresh per row, since
        // `UpdateCampaignChannelSubtypeConfig` declares no invalid-state error and is
        // served while the campaign is Running.
        let config = if repeat.telephony_configured {
            two_channel_config()
        } else {
            sms_only_config()
        };
        let (status, body) = call(
            &router,
            region,
            "POST",
            &format!("/v2/campaigns/{campaign}/channel-subtype-config"),
            &json!({"channelSubtypeConfig": config}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the channel-subtype config to be written while the \
             campaign is Running, got {status} {body}"
        );

        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/outbound-requests",
            "outboundRequests",
            vec![
                dial_request("pending", repeat.repeat_expiration_secs),
                dial_request(&format!("fresh-{row}"), repeat.repeat_expiration_secs),
            ],
            &case,
        )
        .await;
        assert_eq!(
            taken_id(&successful, "pending", &case),
            accepted_id,
            "case {case:?}: a pending request answers its token with the id it was given, \
             got {successful:?} / {failed:?}"
        );
        assert_eq!(
            failed,
            vec![(
                format!("fresh-{row}"),
                repeat.fresh_failure_code.to_string(),
                None
            )],
            "case {case:?}: a fresh token submitting these values is refused with the \
             modelled code and no dial id, got {failed:?}"
        );

        // And the repeat stored nothing further: the buffer still holds exactly the
        // requests it took, the repeated one under the id it was taken with.
        let (held, repeated_id) = dial_buffer(&engine, region, &campaign, "pending");
        assert_eq!(
            held, MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN,
            "case {case:?}: expected the buffer still at its ceiling, got {held}"
        );
        assert_eq!(
            repeated_id, pending_id,
            "case {case:?}: expected the repeated request still buffered as it was taken, \
             got {repeated_id:?}"
        );
    }
}

/// `PutProfileOutboundRequestBatch` holds to the same rule at the same ceiling, over the
/// forms its OPTIONAL `expirationTime` lets a repeat take, and refuses a fresh token there
/// with its own model's conflict code.
#[tokio::test]
async fn a_full_profile_buffer_still_answers_its_pending_token() {
    let region = "eu-west-1";
    let instance = "full-profile-buffer-answers-pending-token";
    let (router, engine) = router_with_engine();
    let case = "filling the profile buffer to its ceiling";

    let campaign = create_campaign_with(
        &router,
        region,
        instance,
        "full-profile-buffer",
        json!({}),
    )
    .await;
    drive_lifecycle(&router, region, &campaign, &["start"], case).await;

    let (successful, failed) = submit(
        &router,
        region,
        &campaign,
        "/profile-outbound-requests",
        "profileOutboundRequests",
        vec![profile_request("pending", Some(3_600.0))],
        case,
    )
    .await;
    assert!(
        failed.is_empty(),
        "case {case:?}: the first submission is inside its expiration, got {successful:?} \
         / {failed:?}"
    );
    let accepted_id = taken_id(&successful, "pending", case);

    let mut taken = 1;
    while taken < MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN {
        let batch: Vec<Value> = (taken
            ..(taken + PROFILE_BATCH_MAX).min(MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN))
            .map(|slot| profile_request(&format!("fill-{slot}"), Some(3_600.0)))
            .collect();
        taken += batch.len();
        let (_, failed) = submit(
            &router,
            region,
            &campaign,
            "/profile-outbound-requests",
            "profileOutboundRequests",
            batch,
            case,
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {case:?}: every request up to the ceiling is taken, got {failed:?} at \
             {taken} taken"
        );
    }
    let (held, pending_id) = profile_buffer(&engine, region, &campaign, "pending");
    assert_eq!(
        held, MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN,
        "case {case:?}: expected the profile buffer at its ceiling, got {held}"
    );

    // (case, the expiration offset the repeat carries, the code a FRESH token carrying it
    // earns at the ceiling)
    let rows: &[(&str, Option<f64>, &str)] = &[
        (
            "a byte-identical repeat into a full profile buffer",
            Some(3_600.0),
            "Conflict",
        ),
        (
            "a repeat into a full profile buffer carrying no expiration at all",
            None,
            "Conflict",
        ),
        (
            "a repeat into a full profile buffer carrying a passed expiration",
            Some(-3_600.0),
            "InvalidInput",
        ),
    ];

    for (row, (case, offset_secs, fresh_failure_code)) in rows.iter().enumerate() {
        let case = format!("{case} (row {row})");
        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/profile-outbound-requests",
            "profileOutboundRequests",
            vec![
                profile_request("pending", *offset_secs),
                profile_request(&format!("fresh-{row}"), *offset_secs),
            ],
            &case,
        )
        .await;
        assert_eq!(
            taken_id(&successful, "pending", &case),
            accepted_id,
            "case {case:?}: a pending profile request answers its token with the id it was \
             given, got {successful:?} / {failed:?}"
        );
        assert_eq!(
            failed,
            vec![(
                format!("fresh-{row}"),
                (*fresh_failure_code).to_string(),
                None
            )],
            "case {case:?}: a fresh token submitting these values is refused with the \
             modelled code and no id, got {failed:?}"
        );
        let (held, repeated_id) = profile_buffer(&engine, region, &campaign, "pending");
        assert_eq!(
            held, MAX_OUTBOUND_REQUESTS_PER_CAMPAIGN,
            "case {case:?}: expected the profile buffer still at its ceiling, got {held}"
        );
        assert_eq!(
            repeated_id, pending_id,
            "case {case:?}: expected the repeated profile request still buffered under the \
             id it was taken with, got {repeated_id:?}"
        );
    }
}
