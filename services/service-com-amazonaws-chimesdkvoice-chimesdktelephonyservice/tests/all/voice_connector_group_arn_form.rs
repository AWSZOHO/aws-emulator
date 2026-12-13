// SPDX-License-Identifier: CC0-1.0

//! The ARN a Voice Connector GROUP carries, end to end over the wire.
//!
//! One rule, pinned over a SET of inputs rather than one recorded request: a group is not
//! pinned to a Region — "You can include Voice Connectors from different AWS Regions in a
//! group" (`smithy_query(query="shape", shape="VoiceConnectorGroup")`) — so its ARN names NO
//! Region: the field between the `chime` namespace and the account id is EMPTY. The per-Region
//! Voice Connector is the contrast: that resource is created in one Region, which its own ARN
//! carries. Every projection of one group reports the one stored ARN, so the create, the read,
//! the update and the listing cannot differ.
//!
//! The rows differ along what the rule generalises over: how much routing a group carries (none,
//! one connector, the documented maximum), the Regions its connectors were created in (one
//! Region, several at once), the operation the ARN is read from (create, read, update, listing),
//! and — for the contrast — each Region a connector may be created in.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle` and
//! `crate::voice_connector_group_deletion`): one shared engine, the service, and the router
//! dispatching signed restJson1 requests to it, so routing, deserialization, the modelled
//! constraints, the handler and the response envelope are all exercised.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{create_group, fetch_group};
use crate::voice_connector_lifecycle::{call, emulator};

/// The account every ARN this emulator mints carries.
/// Source: the shared ARN builder every service derives an ARN through (`::engine::emulator_arn`).
const ACCOUNT_ID: &str = "000000000000";

/// Three Regions a Voice Connector may be created in, so a group can span Regions and a
/// connector's own ARN can be read in more than one.
/// Source: `smithy_query(query="shape", shape="VoiceConnectorAwsRegion")`.
const REGIONS: [&str; 3] = ["us-east-1", "eu-west-1", "ap-northeast-1"];

/// The ARN a group of `id` must report: the namespace, an EMPTY Region field, the account and
/// the `vcg/<id>` resource.
fn expected_group_arn(id: &str) -> String {
    format!("arn:aws:chime::{ACCOUNT_ID}:vcg/{id}")
}

/// The ARN a connector of `id` created in `region` must report: the same namespace and account
/// with that Region in the field a group leaves empty.
fn expected_connector_arn(region: &str, id: &str) -> String {
    format!("arn:aws:chime:{region}:{ACCOUNT_ID}:vc/{id}")
}

/// Create one Voice Connector in `region` and hand back its minted id and the ARN it reported.
async fn create_connector(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    region: &str,
) -> (String, String) {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": name, "AwsRegion": region, "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected HTTP 201 from the connector create, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let connector = created.json(case)["VoiceConnector"].clone();
    let id = connector["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted VoiceConnectorId"))
        .to_string();
    let arn = connector["VoiceConnectorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a derived VoiceConnectorArn"))
        .to_string();
    (id, arn)
}

/// The groups the listing reports, read in one page large enough for every group a row makes.
async fn list_groups(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let listed = call(router, "GET", "/voice-connector-groups?max-results=100", None).await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: expected HTTP 200 from the listing, got {} with body {:?}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    listed.json(case)["VoiceConnectorGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: VoiceConnectorGroups is not a list"))
        .clone()
}

/// RULE: every projection of a group reports the Region-LESS `vcg/<id>` ARN of this account.
#[tokio::test]
async fn a_group_arn_names_no_region_in_every_projection() {
    let router = emulator();

    // One connector per Region, so a group's routing can name connectors of one Region or of
    // several at once.
    let mut connectors = Vec::new();
    for (index, region) in REGIONS.iter().enumerate() {
        let (id, _) = create_connector(
            &router,
            "seeding the routed connectors",
            &format!("arn-connector-{index}"),
            region,
        )
        .await;
        connectors.push(id);
    }

    // Each row: a label and the routing the group is created with.
    let rows: Vec<(String, Value)> = vec![
        (
            "a group that routes to nothing".to_string(),
            json!([]),
        ),
        (
            "a group that routes to one connector of one Region".to_string(),
            json!([{ "VoiceConnectorId": connectors[0], "Priority": 1 }]),
        ),
        (
            "a group that spans every seeded Region".to_string(),
            json!([
                { "VoiceConnectorId": connectors[0], "Priority": 1 },
                { "VoiceConnectorId": connectors[1], "Priority": 2 },
                { "VoiceConnectorId": connectors[2], "Priority": 3 },
            ]),
        ),
    ];

    let mut expected_by_id = Vec::new();
    for (case, routing) in rows {
        let (id, created) = create_group(
            &router,
            &case,
            json!({ "Name": "arn-group", "VoiceConnectorItems": routing.clone() }),
        )
        .await;
        let expected = expected_group_arn(&id);

        assert_eq!(
            created["VoiceConnectorGroupArn"],
            json!(expected),
            "case {case:?}: expected the Region-less ARN {expected:?} from the create, got {created}"
        );
        assert_eq!(
            fetch_group(&router, &case, &id).await["VoiceConnectorGroupArn"],
            json!(expected),
            "case {case:?}: expected the read to report {expected:?}"
        );

        // An update rewrites the group's writable members and leaves the ARN as it stands.
        let updated = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(json!({ "Name": "arn-group-renamed", "VoiceConnectorItems": routing })),
        )
        .await;
        assert_eq!(
            updated.status,
            202,
            "case {case:?}: expected HTTP 202 from the update, got {} with body {:?}",
            updated.status,
            String::from_utf8_lossy(&updated.body)
        );
        assert_eq!(
            updated.json(&case)["VoiceConnectorGroup"]["VoiceConnectorGroupArn"],
            json!(expected),
            "case {case:?}: expected the update to report {expected:?}"
        );

        expected_by_id.push((case, id, expected));
    }

    // And the listing reports the same ARN for every one of them.
    let listed = list_groups(&router, "the listing of every created group").await;
    for (case, id, expected) in expected_by_id {
        let reported = listed
            .iter()
            .find(|group| group["VoiceConnectorGroupId"] == json!(id))
            .unwrap_or_else(|| panic!("case {case:?}: the listing does not report the group {id}"));
        assert_eq!(
            reported["VoiceConnectorGroupArn"],
            json!(expected),
            "case {case:?}: expected the listing to report {expected:?}, got {reported}"
        );
    }
}

/// RULE (the contrast): a Voice Connector IS pinned to one Region, so its own ARN carries the
/// Region it was created in — the field a group's ARN leaves empty.
#[tokio::test]
async fn a_connector_arn_carries_the_region_a_group_arn_leaves_empty() {
    let router = emulator();

    for region in REGIONS {
        let case = format!("a connector created in {region}");
        let (id, arn) = create_connector(&router, &case, "arn-contrast", region).await;
        assert_eq!(
            arn,
            expected_connector_arn(region, &id),
            "case {case:?}: expected the Region-bearing connector ARN, got {arn:?}"
        );

        // The group minted beside it names no Region at all, though its only member is that
        // connector.
        let (group_id, group) = create_group(
            &router,
            &case,
            json!({
                "Name": "arn-contrast-group",
                "VoiceConnectorItems": [{ "VoiceConnectorId": id, "Priority": 1 }],
            }),
        )
        .await;
        assert_eq!(
            group["VoiceConnectorGroupArn"],
            json!(expected_group_arn(&group_id)),
            "case {case:?}: expected the group's ARN to name no Region, got {group}"
        );
    }
}
