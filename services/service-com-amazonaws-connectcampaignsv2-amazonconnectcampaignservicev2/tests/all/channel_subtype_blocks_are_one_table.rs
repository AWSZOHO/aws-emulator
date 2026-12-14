// SPDX-License-Identifier: CC0-1.0

//! The ONE table that says which `ChannelSubtypeConfig` block a `ChannelSubtype`
//! catalog value names, driven end to end over the wire through an operation that
//! READS the table and the operation that TAKES a block out of it.
//!
//! A campaign's configured channels are the channels its stored `channelSubtypeConfig`
//! holds a block for, and that one statement of which member carries which channel's
//! block serves every call that asks about one:
//!
//! * `ListCampaigns` derives `CampaignSummary$channelSubtypes` from it;
//! * `PutOutboundRequestBatch` weighs the channel each request asks for against it, so
//!   a request for a channel the campaign holds no block for is the per-request
//!   `InvalidInput` failure and nothing is buffered for it;
//! * `DeleteCampaignChannelSubtypeConfig` takes the block the named channel's row
//!   points at out of it, and keeps a campaign's LAST block by the same emptiness test
//!   every writer of the member decides by.
//!
//! So a channel one call has removed is a channel no reader reports and no batch
//! dials, over a table spanning the whole `ChannelSubtype` catalog
//! (`CHANNEL_SUBTYPE_VALUES`, taken from the model): each row removes a different
//! channel from a campaign configured for every one of them, and every channel is then
//! asked about through both readers.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::CHANNEL_SUBTYPE_VALUES;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::CHANNEL_SUBTYPE_REQUIRED_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, create_campaign_with, describe_campaign, drive_lifecycle, error_code,
    listed_channel_subtypes, onboard_instance, router,
};

/// A `channelSubtypeConfig` configuring EVERY channel of the catalog, each block in the
/// minimal form its own shape requires: `outboundMode` and `defaultOutboundConfig` on
/// every block, `connectContactFlowId` on `TelephonyOutboundConfig`,
/// `connectSourcePhoneNumberArn` with `wisdomTemplateArn` on `SmsOutboundConfig` and
/// `WhatsAppOutboundConfig`, and `connectSourceEmailAddress` with `wisdomTemplateArn` on
/// `EmailOutboundConfig`.
fn every_channel_config() -> Value {
    json!({
        "telephony": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
        },
        "sms": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {
                "connectSourcePhoneNumberArn":
                    "arn:aws:connect:us-west-2:000000000000:phone-number/p-1",
                "wisdomTemplateArn": "arn:aws:wisdom:us-west-2:000000000000:template/t-1"
            }
        },
        "email": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {
                "connectSourceEmailAddress": "campaigns@example.com",
                "wisdomTemplateArn": "arn:aws:wisdom:us-west-2:000000000000:template/t-2"
            }
        },
        "whatsApp": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {
                "connectSourcePhoneNumberArn":
                    "arn:aws:connect:us-west-2:000000000000:phone-number/p-2",
                "wisdomTemplateArn": "arn:aws:wisdom:us-west-2:000000000000:template/t-3"
            }
        }
    })
}

/// The `channelSubtypeParameters` an outbound request for the channel
/// `channel_subtype` names carries, with every member the union member's own shape
/// marks `@required`: `destinationPhoneNumber` with `attributes` on
/// `TelephonyChannelSubtypeParameters`, `destinationPhoneNumber` with
/// `templateParameters` on the SMS and WhatsApp ones, and `destinationEmailAddress` with
/// `templateParameters` on `EmailChannelSubtypeParameters`.
fn request_parameters(channel_subtype: &str) -> Value {
    match channel_subtype {
        "TELEPHONY" => json!({
            "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
        }),
        "SMS" => json!({
            "sms": {"destinationPhoneNumber": "+15555550101", "templateParameters": {}}
        }),
        "EMAIL" => json!({
            "email": {
                "destinationEmailAddress": "someone@example.com",
                "templateParameters": {}
            }
        }),
        "WHATSAPP" => json!({
            "whatsApp": {"destinationPhoneNumber": "+15555550102", "templateParameters": {}}
        }),
        other => panic!("{other} is not a ChannelSubtype value"),
    }
}

/// Whether `PutOutboundRequestBatch` took a one-request batch for the channel
/// `channel_subtype` names: the batch itself is always a 200, and the request lands in
/// `successfulRequests` for a channel the campaign is configured for and in
/// `failedRequests` for one it is not.
async fn batch_takes_channel(
    router: &MultiServiceRouter,
    region: &str,
    id: &str,
    channel_subtype: &str,
    token: &str,
    case: &str,
) -> bool {
    let (status, body) = call(
        router,
        region,
        "PUT",
        &format!("/v2/campaigns/{id}/outbound-requests"),
        &json!({
            "outboundRequests": [{
                "clientToken": token,
                "expirationTime": "2099-01-01T00:00:00Z",
                "channelSubtypeParameters": request_parameters(channel_subtype)
            }]
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutOutboundRequestBatch expected 200, got {status} {body}"
    );
    let successful = body["successfulRequests"]
        .as_array()
        .map_or(0, Vec::len);
    let failed = body["failedRequests"].as_array().map_or(0, Vec::len);
    assert_eq!(
        (successful + failed),
        1,
        "case {case:?}: expected the one request reported exactly once, got {body}"
    );
    if failed == 1 {
        assert_eq!(
            body["failedRequests"][0]["failureCode"].as_str(),
            Some("InvalidInput"),
            "case {case:?}: expected the InvalidInput failure code, got {body}"
        );
    }
    successful == 1
}

/// Removing one channel's block takes that channel out of what EVERY reader of the
/// table sees: `ListCampaigns` stops reporting it and `PutOutboundRequestBatch` stops
/// taking requests for it, while every other channel is still reported and still
/// dialled — over a row per `ChannelSubtype` catalog value.
#[tokio::test]
async fn a_removed_channel_is_a_channel_no_reader_reports_and_no_batch_dials() {
    let region = "us-west-2";
    let router = router();
    let instance = "channel-subtype-table-instance";
    onboard_instance(&router, region, instance).await;
    let catalog: Vec<String> = CHANNEL_SUBTYPE_VALUES
        .iter()
        .map(|value| (*value).to_string())
        .collect();

    for target in CHANNEL_SUBTYPE_VALUES {
        let case = format!("remove {target} from a campaign configured for every channel");
        // One campaign per row, configured for every channel of the catalog and
        // started, so a request for any of them is one a dialling campaign weighs.
        let id = create_campaign_with(
            &router,
            region,
            instance,
            &format!("channel-subtype-table-{target}"),
            json!({"channelSubtypeConfig": every_channel_config()}),
        )
        .await;
        drive_lifecycle(&router, region, &id, &["start"], &case).await;

        let listed = listed_channel_subtypes(&router, region, &id, &case).await;
        assert_eq!(
            listed, catalog,
            "case {case:?}: expected the created campaign to report {catalog:?}, got {listed:?}"
        );
        for channel in CHANNEL_SUBTYPE_VALUES {
            let token = format!("before-{target}-{channel}");
            let taken = batch_takes_channel(&router, region, &id, channel, &token, &case).await;
            assert!(
                taken,
                "case {case:?}: expected a {channel} request to be taken before the removal, \
                 got it refused"
            );
        }

        let (status, body) = call(
            &router,
            region,
            "DELETE",
            &format!("/v2/campaigns/{id}/channel-subtype-config?channelSubtype={target}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCampaignChannelSubtypeConfig expected 200, got {status} {body}"
        );

        let surviving: Vec<String> = catalog
            .iter()
            .filter(|channel| channel.as_str() != *target)
            .cloned()
            .collect();
        let listed = listed_channel_subtypes(&router, region, &id, &case).await;
        assert_eq!(
            listed, surviving,
            "case {case:?}: expected ListCampaigns to report {surviving:?}, got {listed:?}"
        );
        let campaign = describe_campaign(&router, region, &id, &case).await;
        let projected = campaign["channelSubtypeConfig"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a stored config, got {campaign}"));
        for channel in CHANNEL_SUBTYPE_VALUES {
            let token = format!("after-{target}-{channel}");
            let taken = batch_takes_channel(&router, region, &id, channel, &token, &case).await;
            assert_eq!(
                taken,
                channel != target,
                "case {case:?}: expected a {channel} request to be \
                 {} after the removal, got the opposite",
                if channel == target { "refused" } else { "taken" }
            );
            // Which blocks the record still carries is what both readers answered from,
            // so the projection is asked for the same channel: the member the removal
            // took out is the member the readers no longer see.
            //
            // Source: the `ChannelSubtypeConfig` shape, whose per-channel members are
            // `telephony`, `sms`, `email` and `whatsApp`.
            let member = match *channel {
                "EMAIL" => "email",
                "SMS" => "sms",
                "TELEPHONY" => "telephony",
                "WHATSAPP" => "whatsApp",
                other => panic!("{other} is not a ChannelSubtype value"),
            };
            assert_eq!(
                projected.contains_key(member),
                channel != target,
                "case {case:?}: expected the stored config to {} a {member} block, got {campaign}",
                if channel == target { "hold no" } else { "hold" }
            );
        }
    }
}

/// The LAST block a campaign holds is kept by the shared emptiness test, not by a count
/// of the channels a reader reports: with every other channel already removed, the
/// removal of the one block left is refused with the fixed sentence and writes nothing,
/// so the campaign still reports — and still dials — that one channel.
#[tokio::test]
async fn the_last_block_is_kept_whichever_channel_it_is() {
    let region = "eu-west-1";

    for last in CHANNEL_SUBTYPE_VALUES {
        // One store per row, so the campaign under test is the one the readers answer
        // about.
        let router = router();
        let instance = "channel-subtype-table-last-instance";
        onboard_instance(&router, region, instance).await;
        let case = format!("{last} the last block");
        let id = create_campaign_with(
            &router,
            region,
            instance,
            "channel-subtype-table-last",
            json!({"channelSubtypeConfig": every_channel_config()}),
        )
        .await;
        drive_lifecycle(&router, region, &id, &["start"], &case).await;

        for channel in CHANNEL_SUBTYPE_VALUES.iter().filter(|value| *value != last) {
            let (status, body) = call(
                &router,
                region,
                "DELETE",
                &format!("/v2/campaigns/{id}/channel-subtype-config?channelSubtype={channel}"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: removing {channel} expected 200, got {status} {body}"
            );
        }

        // The removal that would leave the campaign configured for no channel at all.
        for attempt in ["first", "repeated"] {
            let (status, body) = call(
                &router,
                region,
                "DELETE",
                &format!("/v2/campaigns/{id}/channel-subtype-config?channelSubtype={last}"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the {attempt} removal of the last block expected 400, \
                 got {status} {body}"
            );
            assert!(
                error_code(&body).ends_with("ValidationException"),
                "case {case:?}: the {attempt} removal expected ValidationException, got {}",
                error_code(&body)
            );
            assert_eq!(
                body["message"].as_str(),
                Some(CHANNEL_SUBTYPE_REQUIRED_MESSAGE),
                "case {case:?}: the {attempt} removal expected the fixed sentence, got {:?}",
                body["message"]
            );
        }

        let listed = listed_channel_subtypes(&router, region, &id, &case).await;
        assert_eq!(
            listed,
            vec![(*last).to_string()],
            "case {case:?}: expected the kept channel still reported, got {listed:?}"
        );
        let taken = batch_takes_channel(
            &router,
            region,
            &id,
            last,
            &format!("kept-{last}"),
            &case,
        )
        .await;
        assert!(
            taken,
            "case {case:?}: expected a {last} request to still be taken, got it refused"
        );
    }
}
