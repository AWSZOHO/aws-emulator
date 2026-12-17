// SPDX-License-Identifier: CC0-1.0

//! The primary identifier a resource created through Cloud Control API is given, and where
//! that resource then lives.
//!
//! The rule every case here holds the service to: **the `Identifier` a resource operation
//! reports is the value of the property the resource type's schema points `primaryIdentifier`
//! at, and nothing else — the value the desired state supplies where the schema declares that
//! property writable, and the value the OWNING service MINTS where the schema declares it
//! read-only; the resource it names exists in the store of the service that owns the type, so
//! that service's own API reports it under the same handle. A reference given as JSON may name
//! the primary identifier or any SECONDARY identifier the type's schema declares, and exactly
//! one of them.**
//!
//! The rows differ along what the rule generalises over: where the identifier comes from (the
//! request's own property, an id the owning service draws, an id drawn with the kind of
//! resource stamped into it), the SHAPE the owning service mints it in (seven lowercase
//! alphanumerics for AWS AppConfig, ten for Amazon API Gateway, a prefixed uuid for an agent
//! space), whether the identifier is one property or several joined by the registry's
//! delimiter, and which service owns the resource.
//!
//! Shape source: the `Id` pattern AWS AppConfig's own model publishes (`^[a-z0-9]{4,7}$`) and
//! the width Amazon API Gateway mints an account-held record's id at
//! (`apigateway::state::mint_id`), read from each owning crate rather than restated here.

use serde_json::{json, Value};

use super::emulator::{descriptions, properties_of, text, Emulator, SIGNING_REGION};

/// The pattern AWS AppConfig publishes for an id it mints, as its own model states it.
fn is_appconfig_id(value: &str) -> bool {
    value.len() >= 4
        && value.len() <= 7
        && value
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

/// The width and character class Amazon API Gateway mints an account-held record's id at.
fn is_api_gateway_id(value: &str) -> bool {
    value.len() == 10
        && value
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

#[tokio::test]
async fn an_appconfig_applications_identifier_is_the_id_that_service_minted() {
    let emulator = Emulator::with_appconfig();
    // The rows differ along the model the create carries: the name alone, a name with a
    // description, and a name with tags — none of which may put anything but a minted id in
    // the identifier.
    let rows = [
        ("a name alone", json!({ "Name": "cc-app-plain" })),
        (
            "a name and a description",
            json!({ "Name": "cc-app-described", "Description": "a described application" }),
        ),
        (
            "a name and tags",
            json!({
                "Name": "cc-app-tagged",
                "Tags": [{ "Key": "team", "Value": "platform" }],
            }),
        ),
    ];

    for (case, desired) in rows {
        let identifier = emulator
            .provision("AWS::AppConfig::Application", &desired)
            .await;
        assert!(
            is_appconfig_id(&identifier),
            "case {case:?}: expected the identifier to be the id AWS AppConfig minted, got \
             {identifier:?}"
        );
        // The model reads back under that id, with the id as a property of the resource.
        let model = emulator
            .properties("AWS::AppConfig::Application", &identifier)
            .await;
        assert_eq!(
            model.get("ApplicationId"),
            Some(&Value::from(identifier.clone())),
            "case {case:?}: expected the model to carry the minted id, got {model:?}"
        );
        assert_eq!(
            model.get("Name"),
            desired.get("Name"),
            "case {case:?}: expected the model to carry the name the create asked for, got \
             {model:?}"
        );
        // And the OWNING service holds it under the same id: a create that reported success
        // provisioned a real application.
        let held = emulator
            .appconfig_ok("GET", &format!("/applications/{identifier}"), None)
            .await;
        assert_eq!(
            text(&held, "Name"),
            text(&model, "Name"),
            "case {case:?}: expected AWS AppConfig to hold the application under the reported \
             id, got {held:?}"
        );
    }
}

#[tokio::test]
async fn an_appconfig_environments_identifier_joins_the_ids_of_its_own_schema() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-env-host" }),
        )
        .await;
    // The rows differ along how the model NAMES the application it is under — by the id the
    // create reported and by the name that application answers to, which AWS AppConfig takes
    // either of — and along the rest of the model.
    let rows = [
        (
            "the application named by its minted id",
            json!({ "ApplicationId": application.clone(), "Name": "cc-env-by-id" }),
        ),
        (
            "the application named by its own name",
            json!({ "ApplicationId": "cc-env-host", "Name": "cc-env-by-name" }),
        ),
    ];

    for (case, desired) in rows {
        let identifier = emulator
            .provision("AWS::AppConfig::Environment", &desired)
            .await;
        let (held_application, environment) = identifier
            .split_once('|')
            .unwrap_or_else(|| panic!("case {case:?}: expected two joined ids, got {identifier:?}"));
        assert_eq!(
            held_application, application,
            "case {case:?}: expected the application's minted id, got {held_application:?}"
        );
        assert!(
            is_appconfig_id(environment),
            "case {case:?}: expected the environment's minted id, got {environment:?}"
        );
        let model = emulator
            .properties("AWS::AppConfig::Environment", &identifier)
            .await;
        assert_eq!(
            model.get("EnvironmentId"),
            Some(&Value::from(environment.to_string())),
            "case {case:?}: expected the model to carry the minted environment id, got \
             {model:?}"
        );
    }
}

#[tokio::test]
async fn a_rest_apis_identifier_is_the_id_api_gateway_minted() {
    let emulator = Emulator::with_apigateway();
    // The rows differ along the model: the name alone, and a name with the description and
    // the binary media types an api's own record carries.
    let rows = [
        ("a name alone", json!({ "Name": "cc-api-plain" })),
        (
            "a name, a description and binary media types",
            json!({
                "Name": "cc-api-configured",
                "Description": "a configured api",
                "BinaryMediaTypes": ["image/png"],
            }),
        ),
    ];

    for (case, desired) in rows {
        let identifier = emulator
            .provision("AWS::ApiGateway::RestApi", &desired)
            .await;
        assert!(
            is_api_gateway_id(&identifier),
            "case {case:?}: expected the identifier to be the id API Gateway minted, got \
             {identifier:?}"
        );
        let model = emulator
            .properties("AWS::ApiGateway::RestApi", &identifier)
            .await;
        assert_eq!(
            model.get("RestApiId"),
            Some(&Value::from(identifier.clone())),
            "case {case:?}: expected the model to carry the minted id, got {model:?}"
        );
        assert!(
            model
                .get("RootResourceId")
                .and_then(Value::as_str)
                .is_some_and(is_api_gateway_id),
            "case {case:?}: expected the api's root resource to be reported, got {model:?}"
        );
        // And the OWNING service holds it under the same id.
        let held = emulator
            .apigateway_ok("GET", &format!("/restapis/{identifier}"))
            .await;
        assert_eq!(
            text(&held, "id"),
            identifier,
            "case {case:?}: expected API Gateway to hold the api under the reported id, got \
             {held:?}"
        );
    }
}

#[tokio::test]
async fn a_key_pairs_identifier_is_the_name_the_request_supplied() {
    let emulator = Emulator::with_ec2();
    // The rows differ along the model the create carries and along the NAME's form: a plain
    // name, a name carrying the punctuation a key pair name admits, and a name with tags.
    let rows = [
        ("a plain name", json!({ "KeyName": "cc-key-plain" })),
        (
            "a name carrying punctuation",
            json!({ "KeyName": "cc.key-with_punctuation" }),
        ),
        (
            "a name and tags",
            json!({
                "KeyName": "cc-key-tagged",
                "Tags": [{ "Key": "team", "Value": "platform" }],
            }),
        ),
    ];

    for (case, desired) in rows {
        let name = text(&desired, "KeyName");
        let identifier = emulator.provision("AWS::EC2::KeyPair", &desired).await;
        assert_eq!(
            identifier, name,
            "case {case:?}: expected the identifier to be the KeyName the request supplied, \
             got {identifier:?}"
        );
        let model = emulator.properties("AWS::EC2::KeyPair", &identifier).await;
        assert!(
            model
                .get("KeyPairId")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with("key-")),
            "case {case:?}: expected the id Amazon EC2 assigned to be reported, got {model:?}"
        );
        // And Amazon EC2 holds it: a create that reported success provisioned a real key
        // pair, which that service's own read reports under the same name.
        let (status, body) = emulator
            .ec2("DescribeKeyPairs", &[("KeyName.1", &name)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ec2:DescribeKeyPairs expected HTTP 200, got {status} with body \
             {body:?}"
        );
        assert!(
            body.contains(&format!("<keyName>{name}</keyName>")),
            "case {case:?}: expected Amazon EC2 to report the key pair, got {body:?}"
        );
    }
}

#[tokio::test]
async fn an_agent_spaces_identifier_is_the_id_minted_in_the_form_the_type_carries() {
    let emulator = Emulator::new();
    // The rows differ along the model: the name alone, and a name with a description.
    let rows = [
        ("a name alone", json!({ "Name": "cc-space-plain" })),
        (
            "a name and a description",
            json!({ "Name": "cc-space-described", "Description": "a described space" }),
        ),
    ];

    for (case, desired) in rows {
        let identifier = emulator
            .provision("AWS::SecurityAgent::AgentSpace", &desired)
            .await;
        let drawn = identifier.strip_prefix("as-").unwrap_or_else(|| {
            panic!("case {case:?}: expected a minted id of the type's own form, got {identifier:?}")
        });
        assert!(
            drawn.len() == 36 && drawn.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
            "case {case:?}: expected the drawn half of the id, got {drawn:?}"
        );
        let model = emulator
            .properties("AWS::SecurityAgent::AgentSpace", &identifier)
            .await;
        assert_eq!(
            model.get("AgentSpaceId"),
            Some(&Value::from(identifier.clone())),
            "case {case:?}: expected the model to carry the minted id, got {model:?}"
        );
    }
}

#[tokio::test]
async fn a_secondary_identifier_names_the_resource_only_as_json() {
    let emulator = Emulator::with_appconfig();
    let identifier = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-secondary-app" }),
        )
        .await;

    // The schema's secondary identifier, given as JSON: it names the same resource as the
    // primary one.
    let (status, body) = emulator
        .get(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-secondary-app" }).to_string(),
        )
        .await;
    assert_eq!(
        status, 200,
        "a secondary identifier as JSON must resolve, got {status} with body {body:?}"
    );
    assert_eq!(
        text(&body["ResourceDescription"], "Identifier"),
        identifier,
        "a secondary identifier must name the same resource as the primary one, got {body:?}"
    );

    // The same value as a PLAIN STRING is the type's PRIMARY identifier, so what it resolves
    // to is whatever the owning service's own read makes of it — not a second way to name the
    // resource through this API.
    //
    // And a JSON object naming TWO identifiers names none: "you must specify exactly one".
    let (status, body) = emulator
        .get(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-secondary-app", "ApplicationId": identifier }).to_string(),
        )
        .await;
    assert_eq!(
        status, 400,
        "two identifiers in one reference must be refused, got {status} with body {body:?}"
    );
}

#[tokio::test]
async fn a_listing_reports_what_the_types_list_handler_answers() {
    let emulator = Emulator::with_scheduler();
    // A type whose list handler enumerates IDENTITIES: the listing carries the primary
    // identifier alone, and the rest of the model is read with `GetResource`.
    let space = emulator
        .provision(
            "AWS::SecurityAgent::AgentSpace",
            &json!({ "Name": "cc-listed-space", "Description": "listed" }),
        )
        .await;
    let listed = emulator.list("AWS::SecurityAgent::AgentSpace", None, None).await;
    let row = descriptions(&listed)
        .into_iter()
        .find(|description| text(description, "Identifier") == space)
        .unwrap_or_else(|| panic!("expected the listing to report the space, got {listed:?}"));
    assert_eq!(
        properties_of(&row),
        json!({ "AgentSpaceId": space }),
        "expected the listing to carry the primary identifier alone, got {row:?}"
    );
    let read = emulator
        .properties("AWS::SecurityAgent::AgentSpace", &space)
        .await;
    assert_eq!(
        read.get("Description"),
        Some(&Value::from("listed")),
        "expected the read to carry the rest of the model, got {read:?}"
    );

    // A type whose list handler reads an owning API that answers the WHOLE record: the
    // listing carries what that handler got, which is the model the read reports.
    let group = emulator
        .provision(
            "AWS::Scheduler::ScheduleGroup",
            &json!({ "Name": "cc-listed-group" }),
        )
        .await;
    let listed = emulator.list("AWS::Scheduler::ScheduleGroup", None, None).await;
    let row = descriptions(&listed)
        .into_iter()
        .find(|description| text(description, "Identifier") == group)
        .unwrap_or_else(|| panic!("expected the listing to report the group, got {listed:?}"));
    let read = emulator
        .properties("AWS::Scheduler::ScheduleGroup", &group)
        .await;
    assert_eq!(
        properties_of(&row),
        read,
        "expected the listing and the read to agree about the group, got {row:?}"
    );
    assert_eq!(
        read.get("Arn"),
        Some(&Value::from(
            ::service_com_amazonaws_scheduler_awschronosservice::state::schedule_group_arn(
                SIGNING_REGION,
                &group,
            )
        )),
        "expected the ARN EventBridge Scheduler builds for the group, got {read:?}"
    );
    assert_eq!(
        read.get("State"),
        Some(&Value::from("ACTIVE")),
        "expected the state EventBridge Scheduler reports for a live group, got {read:?}"
    );
}
