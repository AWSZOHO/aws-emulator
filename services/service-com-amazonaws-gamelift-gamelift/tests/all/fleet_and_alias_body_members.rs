// SPDX-License-Identifier: CC0-1.0

//! The shape of the values a fleet body and an alias body report:
//!
//! * `Alias$AliasArn` leaves the account-id segment empty, the form the model spells out;
//! * every `Timestamp` member of these bodies is rendered in Unix time as milliseconds,
//!   the form every one of them documents.
//!
//! The harness (`GameLift`, `REGION`, `anywhere_fleet`, `ec2_fleet`, `create_fleet`) is
//! the one `hosting_loop` already drives the production dispatch path with, the alias
//! helpers are `aliases`', and `describe_fleet` is `fleet_body_fidelity`'s.

use serde_json::{json, Value};

use super::aliases::{alias_arn, create_alias, simple_routing};
use super::fleet_body_fidelity::describe_fleet;
use super::hosting_loop::{anywhere_fleet, create_fleet, ec2_fleet, GameLift, REGION};

/// How many fractional digits a serialized timestamp carries, trailing zeros aside.
fn fractional_digits(value: &Value) -> usize {
    let rendered = value.to_string();
    rendered
        .split_once('.')
        .map_or(0, |(_whole, fraction)| fraction.trim_end_matches('0').len())
}

/// Every `member` of `body` is reported, and rendered in Unix time as milliseconds — so
/// no more than three fractional digits.
fn assert_millisecond_timestamps(label: &str, body: &Value, members: &[&str]) {
    for member in members {
        let value = &body[*member];
        assert!(
            value.is_number(),
            "case {label:?}: {member} must be reported, got {value}"
        );
        let digits = fractional_digits(value);
        assert!(
            digits <= 3,
            "case {label:?}: {member} is reported in Unix time as milliseconds, so it carries \
             at most 3 fractional digits, got {value} with {digits}"
        );
    }
}

/// `Alias$AliasArn`: "Format is
/// `arn:aws:gamelift:<region>::alias/alias-a1234567-b8c9-0d1e-2fa3-b45c6d7e8912`. In a
/// GameLift alias ARN, the resource ID matches the alias ID value" — the account-id
/// segment is EMPTY, so an alias ARN this service mints is the value a client can split,
/// compare against an ARN it was given earlier, and round-trip back into a request.
///
/// The rows differ along the routing strategy the alias carries and the Region the
/// request is signed for, since the Region is the ARN's one variable segment.
#[tokio::test]
async fn an_alias_arn_leaves_the_account_segment_empty() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("alias-arn-target")).await;

    let cases = vec![
        ("a simple alias", REGION, simple_routing(&fleet_id)),
        (
            "a terminal alias",
            REGION,
            json!({"Type": "TERMINAL", "Message": "this game version has retired"}),
        ),
        (
            "an alias created in another Region",
            "eu-central-1",
            json!({"Type": "TERMINAL", "Message": "retired here too"}),
        ),
    ];

    for (label, region, routing_strategy) in cases {
        let created = gamelift
            .ok_in(
                region,
                "CreateAlias",
                json!({"Name": label, "RoutingStrategy": routing_strategy}),
            )
            .await;
        let alias = created["Alias"].clone();
        let alias_id = alias["AliasId"]
            .as_str()
            .expect("CreateAlias must report an AliasId")
            .to_string();
        let arn = alias["AliasArn"].as_str().unwrap_or_default().to_string();

        let segments: Vec<&str> = arn.split(':').collect();
        assert_eq!(
            segments.len(),
            6,
            "case {label:?}: an ARN carries the six ARN segments, got {arn:?}"
        );
        assert_eq!(
            segments.as_slice(),
            [
                "arn",
                "aws",
                "gamelift",
                region,
                "",
                format!("alias/{alias_id}").as_str()
            ],
            "case {label:?}: the alias ARN must be arn:aws:gamelift:<region>::alias/<alias id>, \
             got {arn:?}"
        );

        // Every later read of the alias reports the same ARN, and the ARN selects the
        // alias it names.
        let described = gamelift
            .ok_in(region, "DescribeAlias", json!({"AliasId": &arn}))
            .await;
        assert_eq!(
            described["Alias"], alias,
            "case {label:?}: an alias selected by its own ARN must be the created record, got {}",
            described["Alias"]
        );
    }

    // The ARN the documented format rebuilds from the id is the one the alias reports.
    let alias = create_alias(
        &gamelift,
        json!({"Name": "rebuilt-arn", "RoutingStrategy": simple_routing(&fleet_id)}),
    )
    .await;
    let alias_id = alias["AliasId"]
        .as_str()
        .expect("CreateAlias must report an AliasId")
        .to_string();
    assert_eq!(
        alias["AliasArn"],
        json!(alias_arn(&alias_id)),
        "the alias ARN must be the documented format, got {}",
        alias["AliasArn"]
    );
}

/// Every `Timestamp` member of a fleet body and an alias body documents the one rendering
/// — `FleetAttributes$CreationTime`, `$TerminationTime`, `Alias$CreationTime` and
/// `$LastUpdatedTime` all read "Format is a number expressed in Unix time as milliseconds
/// (for example `1469498468.057`)" — so each is reported to the millisecond and no finer,
/// whatever precision the host clock reads an instant at.
///
/// The rows differ along the body the member sits in and the path that produced it: a
/// create and a read of each, for a fleet of each compute type and for an alias.
#[tokio::test]
async fn fleet_and_alias_timestamps_are_reported_in_unix_milliseconds() {
    let gamelift = GameLift::new();
    let fleet_members = ["CreationTime", "TerminationTime"];

    for (label, request) in [
        (
            "Anywhere fleet",
            anywhere_fleet("millisecond-anywhere", &["custom-millisecond"]),
        ),
        ("managed EC2 fleet", ec2_fleet("millisecond-ec2")),
    ] {
        let created = gamelift.ok("CreateFleet", request).await;
        let attributes = created["FleetAttributes"].clone();
        let fleet_id = attributes["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();
        assert_millisecond_timestamps(
            &format!("{label} (CreateFleet)"),
            &attributes,
            &fleet_members,
        );
        let described = describe_fleet(&gamelift, &fleet_id).await;
        assert_millisecond_timestamps(
            &format!("{label} (DescribeFleetAttributes)"),
            &described,
            &fleet_members,
        );
        assert_eq!(
            described["CreationTime"], attributes["CreationTime"],
            "case {label:?}: a read reports the instant the create reported, got {described}"
        );
    }

    let alias_members = ["CreationTime", "LastUpdatedTime"];
    let alias = create_alias(
        &gamelift,
        json!({
            "Name": "millisecond-alias",
            "RoutingStrategy": {"Type": "TERMINAL", "Message": "retired"},
        }),
    )
    .await;
    let alias_id = alias["AliasId"]
        .as_str()
        .expect("CreateAlias must report an AliasId")
        .to_string();
    assert_millisecond_timestamps("alias (CreateAlias)", &alias, &alias_members);
    let described = gamelift
        .ok("DescribeAlias", json!({"AliasId": &alias_id}))
        .await;
    assert_millisecond_timestamps("alias (DescribeAlias)", &described["Alias"], &alias_members);
    // An alias nothing has updated reads back the instants its create reported.
    for member in alias_members {
        assert_eq!(
            described["Alias"][member], alias[member],
            "an unmodified alias reports the {member} its create reported, got {}",
            described["Alias"]
        );
    }
}
