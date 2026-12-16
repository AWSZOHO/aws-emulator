// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the EventBridge event bus a SageMaker Partner AI App
//! publishes its alert events to: `PartnerAppConfig$EventBridgeConfiguration`, the member
//! this crate's upstream model gained.
//!
//! The RULES, each over a TABLE of inputs rather than one call:
//!
//! * a partner app's `ApplicationConfig` is stored and replayed by the reader exactly as
//!   the request carried it, member for member — the event bus the app publishes to beside
//!   the admin users, the arguments and the group patterns — because the configuration is
//!   held as the one typed record the create was given rather than copied member by member;
//! * "If you don't specify this parameter, the app publishes to the default event bus in
//!   your account" (`smithy_query(query="doc",shape="PartnerAppConfig",
//!   member="EventBridgeConfiguration")`), so an app created without one reports no event
//!   bus at all rather than a name this service invented for it;
//! * a bus name outside the member's modelled constraints — `EventBusName` is `len 1..256`,
//!   pattern `^[/\.\-_A-Za-z0-9]+$`
//!   (`smithy_query(query="shape",shape="PartnerAppEventBridgeConfiguration")`), and the
//!   member's own doc says "Specify the name, not the ARN" — is refused HTTP 400
//!   `ValidationException` at the boundary, with no app stored.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what these tests exercise
//! is what a real SDK client gets. The account's AWS Marketplace subscription is granted in
//! the one shared store (`subscribe`), as `tests/all/partner_app_creation.rs` explains: no
//! operation this service models grants one.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, str_field, Emulator};
use crate::partner_app_creation::{create_body, subscribe, PARTNER_APP_TYPES};

/// The app type every case below is subscribed to and created for: the one the member's own
/// doc names ("Supported only for Comet apps"), checked against the modelled
/// `PartnerAppType` members so a model that renames it fails the case.
const EVENT_BUS_APP_TYPE: &str = "comet";

/// An `ApplicationConfig` naming `bus` as the event bus, beside the configuration members
/// an app carries anyway, so the new member is asserted as part of the whole record rather
/// than alone.
fn config_with_bus(bus: &str) -> Value {
    json!({
        "AdminUsers": ["admin@example.com"],
        "Arguments": {"ingest": "enabled"},
        "AssignedGroupPatterns": ["ml-*"],
        "EventBridgeConfiguration": {"EventBusName": bus},
    })
}

/// The ARNs `ListPartnerApps` reports, so a refusal can be shown to have stored nothing.
async fn listed_arns(emulator: &Emulator) -> Vec<String> {
    let body = emulator.ok("ListPartnerApps", &json!({})).await;
    body.get("Summaries")
        .and_then(Value::as_array)
        .map(|page| {
            page.iter()
                .map(|summary| str_field(summary, "Arn"))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the event bus an app publishes alert events to is stored and replayed exactly as
/// the request carried it, beside every other member of the application configuration.
#[tokio::test]
async fn the_event_bus_an_app_publishes_to_reads_back_as_created() {
    assert!(
        PARTNER_APP_TYPES.contains(&EVENT_BUS_APP_TYPE),
        "the model declares no {EVENT_BUS_APP_TYPE:?} among the partner app types \
         {PARTNER_APP_TYPES:?}"
    );

    // Rows span the bus names `EventBusName` admits: its one-character lower bound, the
    // default bus every account holds, each character class the pattern allows, and the
    // 256-character upper bound.
    let longest = format!("bus-{}", "n".repeat(252));
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name the member admits", "a".to_string()),
        ("the account's default bus", "default".to_string()),
        ("digits alone", "90210".to_string()),
        (
            "every character class the pattern admits",
            "sec-ops.alerts_bus/1".to_string(),
        ),
        ("the longest name the member admits", longest),
    ];

    for (index, (case, bus)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        subscribe(&emulator, &[EVENT_BUS_APP_TYPE]);

        let name = format!("EventBusApp{index}");
        let config = config_with_bus(&bus);
        let body = create_body(
            &name,
            EVENT_BUS_APP_TYPE,
            &json!({ "ApplicationConfig": config.clone() }),
        );
        let (status, created) = emulator.call("CreatePartnerApp", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {bus:?} is a modelled event bus name, got {status} with {created}"
        );

        // Read back through the implemented reader, so what is asserted is the STORED
        // configuration rather than anything the create answered.
        let arn = str_field(&created, "Arn");
        let described = emulator
            .ok("DescribePartnerApp", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            described.get("ApplicationConfig"),
            Some(&config),
            "case {case:?}: the whole application configuration must read back as created, \
             got {described}"
        );
    }
}

/// RULE: an app created without an EventBridge configuration reports none — it publishes to
/// the account's default event bus, which is not a name this service reports for it.
#[tokio::test]
async fn an_app_created_with_no_event_bus_reports_none() {
    // Rows span the shapes an application configuration can take while naming no bus: no
    // configuration member at all, an empty one, and one carrying every OTHER member.
    let rows: [(&str, Value); 3] = [
        ("no ApplicationConfig member at all", json!({})),
        (
            "an empty configuration",
            json!({ "ApplicationConfig": {} }),
        ),
        (
            "every member but the event bus",
            json!({ "ApplicationConfig": {
                "AdminUsers": ["admin@example.com"],
                "Arguments": {"ingest": "enabled"},
                "AssignedGroupPatterns": ["ml-*"],
            }}),
        ),
    ];

    for (index, (case, extras)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        subscribe(&emulator, &[EVENT_BUS_APP_TYPE]);

        let name = format!("NoEventBusApp{index}");
        let created = emulator
            .ok(
                "CreatePartnerApp",
                &create_body(&name, EVENT_BUS_APP_TYPE, &extras),
            )
            .await;
        let arn = str_field(&created, "Arn");
        let described = emulator
            .ok("DescribePartnerApp", &json!({ "Arn": arn }))
            .await;
        let reported = described
            .get("ApplicationConfig")
            .and_then(|config| config.get("EventBridgeConfiguration"));
        assert!(
            reported.is_none(),
            "case {case:?}: an app created with no event bus reports none, got {described}"
        );
    }
}

/// RULE: a bus name outside the member's modelled constraints is refused at the boundary
/// with HTTP 400 `ValidationException`, and no app is stored for it.
#[tokio::test]
async fn an_event_bus_name_outside_the_modelled_constraints_is_refused() {
    // Rows span the ways a name can fall outside the member: below its length bound, past
    // it, each character the pattern excludes, and the ARN the doc says not to send.
    let too_long = "b".repeat(257);
    let rows: Vec<(&str, String)> = vec![
        ("the empty name, below the length bound", String::new()),
        ("one character past the length bound", too_long),
        ("a name carrying a space", "alert bus".to_string()),
        ("a name carrying a colon", "alert:bus".to_string()),
        (
            "the bus ARN, where the member takes the name",
            "arn:aws:events:us-east-1:000000000000:event-bus/alerts".to_string(),
        ),
    ];

    for (index, (case, bus)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        subscribe(&emulator, &[EVENT_BUS_APP_TYPE]);

        let name = format!("RefusedEventBusApp{index}");
        let body = create_body(
            &name,
            EVENT_BUS_APP_TYPE,
            &json!({ "ApplicationConfig": config_with_bus(&bus) }),
        );
        let (status, refused) = emulator.call("CreatePartnerApp", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {bus:?} is outside EventBusName, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused}"
        );
        let stored = listed_arns(&emulator).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused create stores no app, got {stored:?}"
        );
    }
}
