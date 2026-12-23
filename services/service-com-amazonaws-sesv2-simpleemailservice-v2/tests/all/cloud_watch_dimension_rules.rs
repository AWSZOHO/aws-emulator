// SPDX-License-Identifier: CC0-1.0

//! The rules a CloudWatch event destination's dimension configurations are held to, end to
//! end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in [`crate::configuration_sets`], so routing,
//! the constraint walk, the handler, the store and serialization are all exercised.
//!
//! The rule these cases pin: a CloudWatch destination publishes its events under exactly
//! the dimensions it DECLARES, so a declaration naming more dimensions than one destination
//! may, or a dimension whose `DimensionName` or `DefaultDimensionValue` is outside the
//! character set or past the length ceiling that member states, is refused
//! `BadRequestException` (HTTP 400) and NOTHING is written: the event-destination name
//! stays free for a later legal create, a destination that already existed keeps the
//! definition it held, and a read of the set reports only the destinations that satisfied
//! the rules.
//!
//! The member rules come from the model:
//! `smithy_query(query="doc",shape="DimensionName")` — "It can only contain ASCII letters
//! (a-z, A-Z), numbers (0-9), underscores (_), or dashes (-)" and "It can contain no more
//! than 255 characters" — and `smithy_query(query="doc",shape="DefaultDimensionValue")`,
//! which states the same two criteria for the default value. Beyond that prose, the
//! dimension names Amazon SES itself publishes a send under are spelled with a colon
//! (`ses:configuration-set`), and a default value may also carry an at sign or a period, so
//! those are accepted.
//!
//! The tables below span what the rule generalises over: how many dimensions a destination
//! declares (one, the ceiling, one past it, far past it), which member carries the
//! offending value, what is wrong with it (a character outside the set, the empty value, a
//! length past the ceiling), where in `DimensionConfigurations` the offending entry sits,
//! and which operation carried the definition (the create of a destination and the update
//! of one).

use serde_json::{json, Value};

use crate::configuration_set_event_destinations::{
    create_set, reported_destination, reported_names, EventDestinations,
};
use crate::configuration_sets::{Reply, Ses};

/// The update of an event destination, over the shared harness: the one call of this
/// surface the shared [`EventDestinations`] trait does not carry.
trait UpdateDestination {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply;
}

impl UpdateDestination for Ses {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/event-destinations/{name}"),
            Some(json!({"EventDestination": definition})),
        )
        .await
    }
}

/// The configuration set every case attaches its destinations to.
const SET: &str = "events";

/// How many dimensions ONE CloudWatch destination may declare: the ceiling a destination
/// past it is refused naming.
const MAX_DIMENSIONS: usize = 10;

/// The longest a `DimensionName` may be ("It can contain no more than 255 characters",
/// `smithy_query(query="doc",shape="DimensionName")`).
const MAX_DIMENSION_NAME: usize = 255;

/// The longest a `DefaultDimensionValue` may be ("It can contain no more than 255
/// characters", `smithy_query(query="doc",shape="DefaultDimensionValue")`).
const MAX_DEFAULT_DIMENSION_VALUE: usize = 255;

/// One `CloudWatchDimensionConfiguration`: all three members, each of which the shape
/// requires (`smithy_query(query="shape",shape="CloudWatchDimensionConfiguration")`).
fn dimension(name: &str, value: &str) -> Value {
    json!({
        "DimensionName": name,
        "DimensionValueSource": "MESSAGE_TAG",
        "DefaultDimensionValue": value,
    })
}

/// `count` legal dimension configurations, named apart.
fn dimensions(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| dimension(&format!("d{index:02}"), "none"))
        .collect()
}

/// An `EventDestinationDefinition` publishing to CloudWatch under `declared`.
fn definition(declared: Vec<Value>) -> Value {
    json!({
        "Enabled": false,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": declared},
    })
}

/// The dimension configurations the set reports for the destination named `name`, or an
/// empty list when it reports no such destination.
async fn reported_dimensions(ses: &Ses, set: &str, name: &str) -> Vec<Value> {
    reported_destination(ses, set, name)
        .await
        .and_then(|destination| {
            destination
                .pointer("/CloudWatchDestination/DimensionConfigurations")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default()
}

/// Assert `refused` is the modelled refusal of an illegal dimension declaration, worded
/// `message`.
fn assert_refused(case: &str, refused: &Reply, message: &str) {
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_eq!(
        refused.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {:?}",
        refused.error_code()
    );
    assert_eq!(
        refused.message(),
        message,
        "case {case:?}: expected the refusal to be worded {message:?}, got {:?}",
        refused.message()
    );
}

#[tokio::test]
async fn a_destination_declaring_more_dimensions_than_it_may_is_refused_and_stores_nothing() {
    // The rows span how many dimensions the declaration carries: the ceiling itself and
    // one under it are admitted, one past it and far past it are refused with the same
    // sentence, which names the ceiling and no value of the request.
    let too_many =
        format!("CloudWatch destinations cannot have more than {MAX_DIMENSIONS} dimensions.");
    let rows: [(&str, usize, Option<&str>); 5] = [
        ("one dimension", 1, None),
        ("one under the ceiling", MAX_DIMENSIONS - 1, None),
        ("exactly the ceiling", MAX_DIMENSIONS, None),
        ("one past the ceiling", MAX_DIMENSIONS + 1, Some(&too_many)),
        ("far past the ceiling", MAX_DIMENSIONS * 3, Some(&too_many)),
    ];

    for (case, count, refusal) in rows {
        let ses = Ses::new();
        create_set(&ses, SET).await;
        // A destination the update can address, declaring one legal dimension.
        assert_eq!(
            ses.create_destination(SET, "held", definition(dimensions(1)))
                .await
                .status,
            200,
            "case {case:?}: the addressed destination must be created first"
        );

        let created = ses
            .create_destination(SET, "new", definition(dimensions(count)))
            .await;
        let updated = ses
            .update_destination(SET, "held", definition(dimensions(count)))
            .await;

        match refusal {
            None => {
                for (operation, reply) in [("the create", &created), ("the update", &updated)] {
                    assert_eq!(
                        reply.status, 200,
                        "case {case:?} on {operation}: expected HTTP 200, got {} {:?}",
                        reply.status,
                        reply.message()
                    );
                }
                // The accepted declaration is stored whole, so the count is what the read
                // reports.
                for name in ["new", "held"] {
                    assert_eq!(
                        reported_dimensions(&ses, SET, name).await.len(),
                        count,
                        "case {case:?}: expected {name:?} to report {count} dimensions, got {:?}",
                        reported_dimensions(&ses, SET, name).await
                    );
                }
            }
            Some(message) => {
                assert_refused(&format!("{case} on the create"), &created, message);
                assert_refused(&format!("{case} on the update"), &updated, message);
                // The refused create took no name, and the refused update left the
                // destination it addressed exactly as it was.
                assert_eq!(
                    reported_names(&ses, SET).await,
                    vec!["held".to_string()],
                    "case {case:?}: a refused call must store no destination, got {:?}",
                    reported_names(&ses, SET).await
                );
                assert_eq!(
                    reported_dimensions(&ses, SET, "held").await,
                    dimensions(1),
                    "case {case:?}: a refused update must leave the stored dimensions alone, \
                     got {:?}",
                    reported_dimensions(&ses, SET, "held").await
                );
            }
        }
    }
}

/// One row of the per-member table: the dimension a destination declares, and the refusal
/// the two members' rules answer for it — `None` where the dimension satisfies both.
struct MemberCase {
    case: String,
    name: String,
    value: String,
    refusal: Option<String>,
}

/// The rows: every form of a legal dimension this service admits, and every way one of the
/// two members can be outside its own rule.
fn member_cases() -> Vec<MemberCase> {
    let legal = |case: &str, name: &str, value: &str| MemberCase {
        case: case.to_string(),
        name: name.to_string(),
        value: value.to_string(),
        refusal: None,
    };
    let bad_name = |case: &str, name: &str| MemberCase {
        case: case.to_string(),
        name: name.to_string(),
        value: "none".to_string(),
        refusal: Some(format!(
            "Invalid dimension name <{name}>: only alphanumeric ASCII characters, \"_\", and \
             \"-\" are allowed."
        )),
    };
    let bad_value = |case: &str, value: &str| MemberCase {
        case: case.to_string(),
        name: "campaign".to_string(),
        value: value.to_string(),
        refusal: Some(format!(
            "Invalid default value <{value}> for dimension <campaign>: only alphanumeric ASCII \
             characters, \"_\", \"@\", \".\", and \"-\" are allowed."
        )),
    };
    let name_at_the_ceiling = "N".repeat(MAX_DIMENSION_NAME);
    let name_past_the_ceiling = "N".repeat(MAX_DIMENSION_NAME + 1);
    let value_at_the_ceiling = "v".repeat(MAX_DEFAULT_DIMENSION_VALUE);
    let value_past_the_ceiling = "v".repeat(MAX_DEFAULT_DIMENSION_VALUE + 1);
    vec![
        // Each character class the two members admit, and the ceilings themselves.
        legal("letters, digits, an underscore and a dash", "team_id-9", "none"),
        legal(
            "the dimension name Amazon SES publishes a send under",
            "ses:configuration-set",
            "none",
        ),
        legal("a single character", "d", "v"),
        legal("a default value carrying an at sign and a period", "sender", "no-reply@example.com"),
        legal("the name at its ceiling", &name_at_the_ceiling, "none"),
        legal("the default value at its ceiling", "campaign", &value_at_the_ceiling),
        // A character outside the name's set, the empty name, and one past its ceiling.
        bad_name("a period in the name", "team.id"),
        bad_name("a space in the name", "team id"),
        bad_name("an at sign in the name", "team@id"),
        bad_name("a non-ASCII letter in the name", "kampagné"),
        bad_name("the empty name", ""),
        MemberCase {
            case: "the name one past its ceiling".to_string(),
            name: name_past_the_ceiling.clone(),
            value: "none".to_string(),
            refusal: Some(format!(
                "Dimension name <{name_past_the_ceiling}> exceeds the maximum length \
                 <{MAX_DIMENSION_NAME}>."
            )),
        },
        // A character outside the default value's set, the empty value, and one past its
        // ceiling.
        bad_value("a space in the default value", "spring sale"),
        bad_value("an exclamation mark in the default value", "none!"),
        bad_value("a non-ASCII letter in the default value", "vår"),
        bad_value("the empty default value", ""),
        MemberCase {
            case: "the default value one past its ceiling".to_string(),
            name: "campaign".to_string(),
            value: value_past_the_ceiling.clone(),
            refusal: Some(format!(
                "Default value <{value_past_the_ceiling}> for dimension <campaign> exceeds the \
                 maximum length <{MAX_DEFAULT_DIMENSION_VALUE}>."
            )),
        },
    ]
}

#[tokio::test]
async fn a_dimensions_name_and_default_value_are_held_to_their_members_own_rules() {
    for row in member_cases() {
        // The rows below span where the offending entry sits and how many entries the
        // declaration carries, so the answer depends on neither.
        let placements: [(&str, Vec<Value>); 3] = [
            ("the only dimension", vec![dimension(&row.name, &row.value)]),
            (
                "the first of several dimensions",
                vec![
                    dimension(&row.name, &row.value),
                    dimension("cohort", "none"),
                ],
            ),
            (
                "the last of several dimensions",
                vec![
                    dimension("cohort", "none"),
                    dimension("segment", "none"),
                    dimension(&row.name, &row.value),
                ],
            ),
        ];

        for (placement, declared) in placements {
            let case = format!("{} as {placement}", row.case);
            let ses = Ses::new();
            create_set(&ses, SET).await;
            assert_eq!(
                ses.create_destination(SET, "held", definition(dimensions(1)))
                    .await
                    .status,
                200,
                "case {case:?}: the addressed destination must be created first"
            );

            let created = ses
                .create_destination(SET, "new", definition(declared.clone()))
                .await;
            let updated = ses
                .update_destination(SET, "held", definition(declared.clone()))
                .await;

            match &row.refusal {
                None => {
                    for (operation, reply) in [("the create", &created), ("the update", &updated)] {
                        assert_eq!(
                            reply.status, 200,
                            "case {case:?} on {operation}: expected HTTP 200, got {} {:?}",
                            reply.status,
                            reply.message()
                        );
                    }
                    // A legal declaration is stored exactly as it was declared.
                    assert_eq!(
                        reported_dimensions(&ses, SET, "new").await,
                        declared,
                        "case {case:?}: expected the declaration to be reported whole, got {:?}",
                        reported_dimensions(&ses, SET, "new").await
                    );
                }
                Some(message) => {
                    assert_refused(&format!("{case} on the create"), &created, message);
                    assert_refused(&format!("{case} on the update"), &updated, message);
                    assert_eq!(
                        reported_names(&ses, SET).await,
                        vec!["held".to_string()],
                        "case {case:?}: a refused call must store no destination, got {:?}",
                        reported_names(&ses, SET).await
                    );
                    assert_eq!(
                        reported_dimensions(&ses, SET, "held").await,
                        dimensions(1),
                        "case {case:?}: a refused update must leave the stored dimensions \
                         alone, got {:?}",
                        reported_dimensions(&ses, SET, "held").await
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_refused_declaration_leaves_the_name_free_for_a_legal_create() {
    // A refusal takes no name, so the same name can be created again with a declaration
    // that satisfies the rules — the create/retry flow a client runs after a validation
    // error. The rows span what the first, refused declaration was wrong about.
    let illegal: [(&str, Vec<Value>); 4] = [
        ("one dimension past the ceiling", dimensions(MAX_DIMENSIONS + 1)),
        (
            "a dimension name outside the character set",
            vec![dimension("team.id", "none")],
        ),
        (
            "a dimension name past its ceiling",
            vec![dimension(&"N".repeat(MAX_DIMENSION_NAME + 1), "none")],
        ),
        (
            "a default value past its ceiling",
            vec![dimension(
                "campaign",
                &"v".repeat(MAX_DEFAULT_DIMENSION_VALUE + 1),
            )],
        ),
    ];

    for (case, declared) in illegal {
        let ses = Ses::new();
        create_set(&ses, SET).await;
        let name = "metrics-wide";

        let refused = ses.create_destination(SET, name, definition(declared)).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected the illegal create to be refused, got {} {:?}",
            refused.status,
            refused.message()
        );
        // Nothing was stored, so the set reports no destination at all.
        assert!(
            reported_names(&ses, SET).await.is_empty(),
            "case {case:?}: expected the refused create to store nothing, got {:?}",
            reported_names(&ses, SET).await
        );

        let legal = dimensions(MAX_DIMENSIONS);
        let created = ses
            .create_destination(SET, name, definition(legal.clone()))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the legal create under the same name to answer HTTP 200, \
             got {} {:?}",
            created.status,
            created.message()
        );
        assert!(
            created.is_empty_body(),
            "case {case:?}: expected an empty body from the legal create, got {:?}",
            created.message()
        );
        // The destination the set holds is the one the ACCEPTED create declared, dimension
        // for dimension.
        assert_eq!(
            reported_dimensions(&ses, SET, name).await,
            legal,
            "case {case:?}: expected the stored destination to report the accepted \
             declaration, got {:?}",
            reported_dimensions(&ses, SET, name).await
        );
    }
}
