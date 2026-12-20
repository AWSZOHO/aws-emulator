// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a MAP's VALUES broke, and the member AppConfig states it at.
//!
//! RULE: a constraint a model declares on a map's VALUE shape is reported at the MAP MEMBER,
//! stating that shape's WHOLE declared constraint set nested inside `Map value must satisfy
//! constraint: [ … ]` and quoting the map the request carried — so one offending map is ONE
//! validation error however many of its entries, or of one entry's constraints, were broken.
//! A map the model marks `@sensitive` is quoted nowhere: its clause names the member and the
//! requirement alone, because quoting the map there would disclose exactly what the mark
//! withholds.
//!
//! The rows span what the rule generalises over: which map and which operation carries it,
//! whether the model MARKS that map, which bound of the value shape the entry broke (the
//! ceiling, the floor), how many entries of one map broke a constraint, and a map's clause
//! stated beside another member's. Every bound is the model's own, read with `smithy_query`
//! and named per row.

use serde_json::{json, Value};

use crate::appconfig_workflow::{json_call, router, Answer};

/// `smithy_query(query="shape", shape="DynamicParameterMap")`: the map `StartDeployment`
/// carries its dynamic extension parameters in is `@sensitive`, and its values target
/// `StringWithLengthBetween1And2048`.
const DYNAMIC_VALUE_SET: &str = "[Member must have length less than or equal to 2048, \
                                 Member must have length greater than or equal to 1]";

/// `smithy_query(query="shape", shape="TagMap")`: an unmarked map whose values target
/// `TagValue`, `@length` 0..256.
const TAG_VALUE_SET: &str = "[Member must have length less than or equal to 256, \
                             Member must have length greater than or equal to 0]";

/// `smithy_query(query="shape", shape="ParameterValueMap")`: an unmarked map whose values
/// target the same shape the dynamic parameters' do.
const PARAMETER_VALUE_SET: &str = DYNAMIC_VALUE_SET;

/// The clause a grouped refusal states at `member`, quoting `map` when the model does not
/// mark it and nothing at all when it does.
fn clause(member: &str, map: Option<&str>, value_set: &str) -> String {
    let stated_value = match map {
        Some(map) => format!("Value '{map}' at"),
        None => "Value at".to_string(),
    };
    format!("{stated_value} '{member}' failed to satisfy constraint: Map value must satisfy constraint: {value_set}")
}

/// One request breaking a constraint of a map's values, and the whole message its refusal
/// must state.
struct Grouped {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    message: String,
}

/// A value exactly `length` characters long: the filler a row sends for a value past its
/// bound.
fn filler(length: usize) -> String {
    "v".repeat(length)
}

/// Every constraint a map's values break is stated at the map member, over the value
/// shape's whole set, once per offending map.
#[tokio::test]
async fn a_map_values_constraint_is_stated_at_the_map_member() {
    let router = router();
    let deployments = "/applications/app/environments/env/deployments".to_string();
    // The body a `StartDeployment` row carries beside its dynamic parameters: the three
    // members the operation requires, each inside its own constraints, so a row is refused
    // for the map alone.
    let deployment_body = |dynamic: Value| {
        json!({
            "DeploymentStrategyId": "AppConfig.AllAtOnce",
            "ConfigurationProfileId": "abcd123",
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": dynamic,
        })
    };
    let past_the_ceiling = filler(2049);
    let over_long_tag = filler(257);

    let rows: Vec<Grouped> = vec![
        Grouped {
            case: "a marked map whose value is past its ceiling",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({ "ext#limit": past_the_ceiling })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "a marked map whose value is under its floor",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({ "ext#limit": "" })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "two entries of one marked map, which is still one validation error",
            method: "POST",
            uri: deployments.clone(),
            body: deployment_body(json!({
                "ext#limit": past_the_ceiling,
                "ext#floor": "",
            })),
            message: format!(
                "1 validation error detected: {}",
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
        Grouped {
            case: "an unmarked map, whose clause quotes the map the request carried",
            method: "POST",
            uri: "/applications".to_string(),
            body: json!({ "Name": "grouped", "Tags": { "team": over_long_tag } }),
            message: format!(
                "1 validation error detected: {}",
                clause(
                    "tags",
                    Some(&format!("{{team={over_long_tag}}}")),
                    TAG_VALUE_SET
                )
            ),
        },
        Grouped {
            case: "an unmarked map on another operation",
            method: "POST",
            uri: "/extensionassociations".to_string(),
            body: json!({
                "ExtensionIdentifier": "ext",
                "ResourceIdentifier": "arn:aws:appconfig:us-east-1:000000000000:application/abcd123",
                "Parameters": { "limit": past_the_ceiling },
            }),
            message: format!(
                "1 validation error detected: {}",
                clause(
                    "parameters",
                    Some(&format!("{{limit={past_the_ceiling}}}")),
                    PARAMETER_VALUE_SET
                )
            ),
        },
        Grouped {
            case: "a map's clause beside another member's, which is two validation errors",
            method: "POST",
            uri: deployments,
            body: json!({
                "DeploymentStrategyId": "AppConfig.AllAtOnce",
                "ConfigurationProfileId": "abcd123",
                "ConfigurationVersion": "1",
                "Description": filler(1025),
                "DynamicExtensionParameters": { "ext#limit": past_the_ceiling },
            }),
            message: format!(
                "2 validation errors detected: Value '{}' at 'description' failed to satisfy \
                 constraint: Member must have length less than or equal to 1024; {}",
                filler(1025),
                clause("dynamicExtensionParameters", None, DYNAMIC_VALUE_SET)
            ),
        },
    ];

    for row in &rows {
        let answer = json_call(&router, row.method, &row.uri, &row.body).await;
        let case = row.case;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, row.message,
            "case {case:?}: expected the message {:?}, got {actual:?}",
            row.message
        );
    }
}

/// A marked map's value never reaches the refusal, whichever member of the request carried
/// it: the clause states the member and the requirement, and the submitted bytes appear
/// nowhere in the body.
#[tokio::test]
async fn a_marked_maps_value_is_never_quoted() {
    let router = router();
    let secret = filler(2049);
    let answer = json_call(
        &router,
        "POST",
        "/applications/app/environments/env/deployments",
        &json!({
            "DeploymentStrategyId": "AppConfig.AllAtOnce",
            "ConfigurationProfileId": "abcd123",
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": { "ext#limit": secret },
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        400,
        "expected the modelled refusal's 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let body = String::from_utf8_lossy(&answer.body).to_string();
    assert!(
        !body.contains(&secret[..64]),
        "a marked map's value must not be quoted anywhere in the refusal, got {body:?}"
    );
}

/// The refusal's message, in the member this service's model declares for it.
fn message_of(answer: &Answer) -> Option<String> {
    answer.string("Message")
}
