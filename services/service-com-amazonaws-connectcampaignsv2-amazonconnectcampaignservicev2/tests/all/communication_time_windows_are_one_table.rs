// SPDX-License-Identifier: CC0-1.0

//! The ONE table that says which `CommunicationTimeConfig` member carries the time
//! window of which `CommunicationTimeConfigType` catalog value, driven end to end over
//! the wire through an operation that WALKS the table and the operation that TAKES a
//! window out of it.
//!
//! Each case drives real HTTP through the router the production entrypoint serves, so
//! the wire protocol, the modelled constraints and the handlers are exercised together.
//! The one statement of which member holds which channel's window serves every call that
//! asks about one, and both of the things asked of it answer about the same channel:
//!
//! * the writers of the member (`CreateCampaign` and `UpdateCampaignCommunicationTime`)
//!   weigh each window's `dailyHours` keys against the model's `DayOfWeek` catalog, under
//!   the member name the table states — the first and only line of defence for a map KEY,
//!   so a day the model does not model is HTTP 400 `ValidationException` naming the
//!   failing entry under `communicationTimeConfig.<member>.openHours.dailyHours` and
//!   nothing is stored;
//! * `DeleteCampaignCommunicationTime` takes the window the named channel's row points at
//!   out of the config, so `DescribeCampaign` stops projecting that member and projects
//!   every other part of the config unchanged.
//!
//! So a channel the writers weigh is the channel the removal empties, over a table
//! spanning the whole `CommunicationTimeConfigType` catalog
//! (`COMMUNICATION_TIME_CONFIG_TYPE_VALUES`, taken from the model): each row names a
//! different channel, and the rows are pinned to the model's own members and catalog by
//! [`the_window_members_this_suite_names_are_the_models`], so a window
//! `CommunicationTimeConfig` gains — or a catalog value that comes to name one — fails
//! here rather than being weighed by one half and removed by the other.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    COMMUNICATION_TIME_CONFIG_TYPE_VALUES, DAY_OF_WEEK_VALUES,
};

use super::common::{call, create_campaign_with, describe_campaign, error_code, router, Harness};

/// The region every case signs for: one region holds every record a case reads, and
/// nothing in the rule under test is region-dependent.
const REGION: &str = "us-east-1";

/// A `dailyHours` key the model's `DayOfWeek` catalog does not hold, so a window
/// carrying it is the bad request the walk refuses.
const OFF_CATALOG_DAY: &str = "FUNDAY";

/// The `CommunicationTimeConfig` member that carries the window of one
/// `CommunicationTimeConfigType` value, as the model names it.
///
/// Source: the `CommunicationTimeConfig` shape, whose per-channel members are
/// `telephony`, `sms`, `email` and `whatsApp`
/// (`smithy_query(query="shape", shape="CommunicationTimeConfig")`), pinned to
/// `smithy-model/` by [`the_window_members_this_suite_names_are_the_models`].
fn member_of(config_type: &str) -> &'static str {
    match config_type {
        "EMAIL" => "email",
        "SMS" => "sms",
        "TELEPHONY" => "telephony",
        "WHATSAPP" => "whatsApp",
        other => panic!("{other} is not a CommunicationTimeConfigType value"),
    }
}

/// A well-formed `TimeWindow` opening `day`, whose times are `Iso8601Time`
/// (`^T\d{2}:\d{2}$`).
fn window(day: &str) -> Value {
    json!({
        "openHours": {
            "dailyHours": {day: [{"startTime": "T09:00", "endTime": "T17:00"}]}
        }
    })
}

/// A `communicationTimeConfig` opening a window for every channel of the catalog, each
/// on a different day of the model's own `DayOfWeek` catalog — so a projection tells the
/// channels' windows apart.
fn every_channel_config() -> Value {
    let mut config = json!({"localTimeZoneConfig": {"defaultTimeZone": "UTC"}});
    for (index, channel) in COMMUNICATION_TIME_CONFIG_TYPE_VALUES.iter().enumerate() {
        config[member_of(channel)] = window(DAY_OF_WEEK_VALUES[index % DAY_OF_WEEK_VALUES.len()]);
    }
    config
}

/// A `communicationTimeConfig` whose ONLY window is the one `config_type` names, opening
/// `day`.
fn one_channel_config(config_type: &str, day: &str) -> Value {
    let mut config = json!({"localTimeZoneConfig": {"defaultTimeZone": "UTC"}});
    config[member_of(config_type)] = window(day);
    config
}

/// `UpdateCampaignCommunicationTime` for `id`, carrying `config`.
async fn update_time(router: &Harness, id: &str, config: &Value) -> (u16, Value) {
    call(
        router,
        REGION,
        "POST",
        &format!("/v2/campaigns/{id}/communication-time"),
        &json!({"communicationTimeConfig": config}),
    )
    .await
}

/// `CreateCampaign` carrying `config`, built here rather than through the shared fixture
/// because these cases expect the create to be REFUSED and the fixture asserts it
/// succeeded.
async fn create_with_config(
    router: &Harness,
    instance: &str,
    name: &str,
    config: &Value,
) -> (u16, Value) {
    call(
        router,
        REGION,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": name,
            "connectInstanceId": instance,
            // `outboundMode` and `defaultOutboundConfig` are both required by the model.
            "channelSubtypeConfig": {
                "telephony": {
                    "outboundMode": {"agentless": {}},
                    "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
                }
            },
            "communicationTimeConfig": config,
        }),
    )
    .await
}

/// `DeleteCampaignCommunicationTime` for `id` and the channel `config_type` names.
async fn delete_window(router: &Harness, id: &str, config_type: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "DELETE",
        &format!("/v2/campaigns/{id}/communication-time?config={config_type}"),
        &Value::Null,
    )
    .await
}

/// Assert `response` is the modelled refusal of the `dailyHours` map at `path`.
fn assert_refused_at(case: &str, status: u16, response: &Value, path: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {response}"
    );
    assert!(
        error_code(response).ends_with("ValidationException"),
        "case {case:?}: expected ValidationException, got {}",
        error_code(response)
    );
    let message = response["message"].as_str().unwrap_or("<no message>");
    assert!(
        message.contains(&format!("at '{path}'")),
        "case {case:?}: expected the refusal to name the member at {path:?}, got {message:?}"
    );
}

/// The channel whose window a call removes is the channel whose `dailyHours` keys the
/// writers weigh — asserted per `CommunicationTimeConfigType` catalog value, through both
/// writers of the member and through the removal, against the SAME member of the stored
/// config.
#[tokio::test]
async fn the_channel_a_removal_empties_is_the_channel_the_writers_weigh() {
    let router = router();
    let instance = "communication-time-one-table-instance";

    for target in COMMUNICATION_TIME_CONFIG_TYPE_VALUES {
        let member = member_of(target);
        let case = format!("{target}, carried by {member}");
        let created = every_channel_config();
        let id = create_campaign_with(
            &router,
            REGION,
            instance,
            &format!("communication-time-one-table-{target}"),
            json!({"communicationTimeConfig": created.clone()}),
        )
        .await;

        // The writers' half: a day outside the catalog in THIS channel's window is
        // refused under this channel's member name, by both operations that set the
        // member, and neither stores it.
        let bad = one_channel_config(target, OFF_CATALOG_DAY);
        // The path a refusal names the off-catalog KEY at: the window's member name
        // comes from the table under test, and the key itself is the map entry that
        // failed (`<map>.<key>.member`, the form this service names a map KEY by).
        let path =
            format!("communicationTimeConfig.{member}.openHours.dailyHours.{OFF_CATALOG_DAY}.member");
        let (status, body) = update_time(&router, &id, &bad).await;
        assert_refused_at(
            &format!("UpdateCampaignCommunicationTime: {case}"),
            status,
            &body,
            &path,
        );
        let (status, body) =
            create_with_config(&router, instance, &format!("born-{target}"), &bad).await;
        assert_refused_at(&format!("CreateCampaign: {case}"), status, &body, &path);
        let campaign = describe_campaign(&router, REGION, &id, &case).await;
        assert_eq!(
            campaign["communicationTimeConfig"], created,
            "case {case:?}: expected the refusals to leave the stored config alone, got {:?}",
            campaign["communicationTimeConfig"]
        );

        // The removal's half: the call takes out the window THAT member holds, and
        // nothing else — every other channel's window and the required time zone stay.
        let (status, body) = delete_window(&router, &id, target).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCampaignCommunicationTime expected 200, got {status} {body}"
        );
        let campaign = describe_campaign(&router, REGION, &id, &case).await;
        let mut remaining = created.clone();
        remaining
            .as_object_mut()
            .expect("a configuration object")
            .remove(member);
        assert_eq!(
            campaign["communicationTimeConfig"], remaining,
            "case {case:?}: expected the removal to leave {remaining}, got {:?}",
            campaign["communicationTimeConfig"]
        );

        // Both halves still answer about that same channel once its window is gone: the
        // walk refuses an off-catalog day sent for it, and a well-formed window for it is
        // taken and read back.
        let (status, body) = update_time(&router, &id, &bad).await;
        assert_refused_at(
            &format!("UpdateCampaignCommunicationTime after the removal: {case}"),
            status,
            &body,
            &path,
        );
        let restored = one_channel_config(target, DAY_OF_WEEK_VALUES[0]);
        let (status, body) = update_time(&router, &id, &restored).await;
        assert_eq!(
            status, 200,
            "case {case:?}: restoring the window expected 200, got {status} {body}"
        );
        let campaign = describe_campaign(&router, REGION, &id, &case).await;
        assert_eq!(
            campaign["communicationTimeConfig"], restored,
            "case {case:?}: expected the restored window read back as {restored}, got {:?}",
            campaign["communicationTimeConfig"]
        );
    }
}

/// A channel the config holds no window for is a 200 that removes nothing, whichever
/// channel it is — the same table answering that there is nothing in that member to take
/// out, so the config the writers stored survives the call untouched.
#[tokio::test]
async fn a_channel_with_no_window_is_removed_from_nothing() {
    let router = router();
    let instance = "communication-time-one-table-empty-instance";

    for target in COMMUNICATION_TIME_CONFIG_TYPE_VALUES {
        let case = format!("remove {target} from a config that opens no window for it");
        // A config opening every channel EXCEPT the one the row removes.
        let mut created = every_channel_config();
        created
            .as_object_mut()
            .expect("a configuration object")
            .remove(member_of(target));
        let id = create_campaign_with(
            &router,
            REGION,
            instance,
            &format!("communication-time-one-table-empty-{target}"),
            json!({"communicationTimeConfig": created.clone()}),
        )
        .await;

        for attempt in ["first", "repeated"] {
            let (status, body) = delete_window(&router, &id, target).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the {attempt} removal expected 200, got {status} {body}"
            );
            let campaign = describe_campaign(&router, REGION, &id, &case).await;
            assert_eq!(
                campaign["communicationTimeConfig"], created,
                "case {case:?}: expected the {attempt} removal to leave {created}, got {:?}",
                campaign["communicationTimeConfig"]
            );
        }
    }
}

/// The rows this suite is built from are the model's: every member of
/// `CommunicationTimeConfig` that targets a `TimeWindow` is a channel the suite names,
/// and every `CommunicationTimeConfigType` value names one of them.
///
/// This is what makes the suite above a statement about the WHOLE table rather than about
/// four members that happen to exist today: a window the structure gains, or a catalog
/// value that comes to name one, fails here.
#[test]
fn the_window_members_this_suite_names_are_the_models() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    let model: Value = serde_json::from_str(&text).expect("the service's Smithy model is JSON");
    let shape =
        |name: &str| model["shapes"][format!("com.amazonaws.connectcampaignsv2#{name}")].clone();

    let members = shape("CommunicationTimeConfig")["members"].clone();
    let members = members
        .as_object()
        .unwrap_or_else(|| panic!("CommunicationTimeConfig declares members, got {members}"));
    let mut window_members: Vec<&str> = members
        .iter()
        .filter(|(_, member)| {
            member["target"].as_str() == Some("com.amazonaws.connectcampaignsv2#TimeWindow")
        })
        .map(|(name, _)| name.as_str())
        .collect();
    window_members.sort_unstable();

    let mut named: Vec<&str> = COMMUNICATION_TIME_CONFIG_TYPE_VALUES
        .iter()
        .map(|config_type| member_of(config_type))
        .collect();
    named.sort_unstable();
    assert_eq!(
        window_members, named,
        "case \"the per-channel windows of CommunicationTimeConfig\": expected the suite to \
         name {window_members:?}, got {named:?}"
    );
}
