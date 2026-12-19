// SPDX-License-Identifier: CC0-1.0

//! What a trail holds when a call configures event aggregation with a `Templates`
//! list that names a template more than once, driven end to end over the wire
//! through the shared harness (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: `AggregationConfiguration$Templates` is a list of the
//! `Template` enum — "a list of aggregation templates that can be used to configure
//! event aggregation"
//! (`smithy_query(query="shape",shape="AggregationConfiguration")`) — so a template
//! is either configured or not and naming it again configures nothing further: what
//! the trail holds, and therefore what the write's own answer and every later read
//! report, is the DISTINCT templates the request named, in the order it first named
//! each.
//!
//! The rows span what the rule generalises over: how many distinct templates are
//! named (one, two, every value the enum admits), in which order they are first
//! named (the catalog's order and its reverse, so the answer follows the request
//! rather than the model's declaration order), how often each is repeated (not at
//! all, twice, cycling), and how long the submitted list is (from one entry to the
//! modelled maximum of 50).
//!
//! Both halves of the pair are asserted on every row — the write's echo and the
//! read — plus the STORED record, since a read-side filter over a list stored
//! unnormalised would answer the first two and leave the registry wrong.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::{Emulator, HOME_REGION};

/// The trail every row configures.
const TRAIL_NAME: &str = "template-set-trail";

/// The most entries a `Templates` list may carry: the member is modelled
/// `@length(min: 1, max: 50)`
/// (`smithy_query(query="shape",shape="AggregationConfiguration")`).
const MAX_TEMPLATES: usize = 50;

/// One aggregation configuration, as the wire carries it.
fn aggregation(templates: &[String]) -> Value {
    json!({
        "Templates": templates,
        "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
    })
}

/// `count` entries taken by cycling `templates`, which is how a caller repeats a
/// template set up to a length.
fn cycled(templates: &[&str], count: usize) -> Vec<String> {
    (0..count)
        .map(|index| templates[index % templates.len()].to_string())
        .collect()
}

/// Create the trail every row configures.
async fn create_trail(emulator: &Emulator) {
    emulator
        .call_in(
            "CreateTrail",
            HOME_REGION,
            &json!({ "Name": TRAIL_NAME, "S3BucketName": "configuration-bucket" }),
        )
        .await
        .expect_ok("CreateTrail");
}

/// The templates the trail's stored record holds.
fn stored_templates(emulator: &Emulator) -> Vec<Vec<String>> {
    let state = emulator.state();
    let store = state.lock();
    store
        .trails
        .get(&(TRAIL_NAME.to_string(), HOME_REGION.to_string()))
        .expect("the trail every row configures is in the registry")
        .aggregation_configurations
        .iter()
        .map(|configuration| configuration.templates.clone())
        .collect()
}

/// The rows: the case, the `Templates` list the request carries, and the templates
/// the trail is configured with.
fn rows() -> Vec<(String, Vec<String>, Vec<String>)> {
    // The catalog the rows below are written against, from the model's `Template`
    // enum; the rule is stated over its values, so a value added to it is covered by
    // the rows that span the whole catalog rather than by a row naming it.
    assert_eq!(
        TEMPLATE_VALUES.len(),
        3,
        "Template is modelled with three values, got {TEMPLATE_VALUES:?}"
    );
    let first = TEMPLATE_VALUES[0];
    let middle = TEMPLATE_VALUES[1];
    let last = TEMPLATE_VALUES[TEMPLATE_VALUES.len() - 1];
    let every: Vec<&str> = TEMPLATE_VALUES.to_vec();
    let reversed: Vec<&str> = TEMPLATE_VALUES.iter().rev().copied().collect();
    let distinct = |templates: &[&str]| -> Vec<String> {
        templates.iter().map(|value| value.to_string()).collect()
    };

    vec![
        (
            format!("one entry, {first}"),
            cycled(&[first], 1),
            distinct(&[first]),
        ),
        (
            format!("{middle} named twice"),
            cycled(&[middle], 2),
            distinct(&[middle]),
        ),
        (
            format!("{last} at the modelled maximum of {MAX_TEMPLATES} entries"),
            cycled(&[last], MAX_TEMPLATES),
            distinct(&[last]),
        ),
        (
            format!("{last} then {first}, each named twice"),
            vec![
                last.to_string(),
                first.to_string(),
                last.to_string(),
                first.to_string(),
            ],
            distinct(&[last, first]),
        ),
        (
            "every template, each named once".to_string(),
            cycled(&every, every.len()),
            distinct(&every),
        ),
        (
            format!("every template cycled to {MAX_TEMPLATES} entries"),
            cycled(&every, MAX_TEMPLATES),
            distinct(&every),
        ),
        (
            format!("every template cycled from {last}, to {MAX_TEMPLATES} entries"),
            cycled(&reversed, MAX_TEMPLATES),
            distinct(&reversed),
        ),
        (
            format!("{middle} named {MAX_TEMPLATES} times beside the others once"),
            {
                let mut templates = vec![middle.to_string(); MAX_TEMPLATES - 2];
                templates.push(first.to_string());
                templates.push(last.to_string());
                templates
            },
            distinct(&[middle, first, last]),
        ),
    ]
}

#[tokio::test]
async fn a_repeated_template_configures_the_distinct_template_set() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;
    let arn = trail_arn(HOME_REGION, TRAIL_NAME);

    for (case, submitted, configured) in rows() {
        assert!(
            submitted.len() <= MAX_TEMPLATES,
            "case {case:?}: the row submits at most {MAX_TEMPLATES} entries, got {}",
            submitted.len()
        );
        let expected = json!({
            "TrailARN": arn,
            "AggregationConfigurations": [aggregation(&configured)],
        });

        let written = emulator
            .call_in(
                "PutEventConfiguration",
                HOME_REGION,
                &json!({
                    "TrailName": TRAIL_NAME,
                    "AggregationConfigurations": [aggregation(&submitted)],
                }),
            )
            .await;
        assert_eq!(
            written.expect_ok(&case),
            &expected,
            "case {case:?}: the write must report the configured template set \
             ({expected:?}), got {:?}",
            written.body
        );

        let read = emulator
            .call_in(
                "GetEventConfiguration",
                HOME_REGION,
                &json!({ "TrailName": TRAIL_NAME }),
            )
            .await;
        assert_eq!(
            read.expect_ok(&case),
            &expected,
            "case {case:?}: the read must report the configured template set \
             ({expected:?}), got {:?}",
            read.body
        );

        let stored = stored_templates(&emulator);
        assert_eq!(
            stored,
            vec![configured.clone()],
            "case {case:?}: the trail must HOLD the configured template set ({configured:?}), \
             got {stored:?}"
        );
    }
}

#[tokio::test]
async fn configuring_the_distinct_set_again_changes_nothing() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;

    // Normalising is idempotent: configuring a trail with the set a repeated list
    // configured leaves the trail holding that same set.
    for (case, submitted, configured) in rows() {
        emulator
            .call_in(
                "PutEventConfiguration",
                HOME_REGION,
                &json!({
                    "TrailName": TRAIL_NAME,
                    "AggregationConfigurations": [aggregation(&submitted)],
                }),
            )
            .await
            .expect_ok(&case);
        let again = emulator
            .call_in(
                "PutEventConfiguration",
                HOME_REGION,
                &json!({
                    "TrailName": TRAIL_NAME,
                    "AggregationConfigurations": [aggregation(&configured)],
                }),
            )
            .await;
        again.expect_ok(&case);
        let stored = stored_templates(&emulator);
        assert_eq!(
            stored,
            vec![configured.clone()],
            "case {case:?}: configuring the distinct set again must leave {configured:?}, \
             got {stored:?}"
        );
    }
}

#[tokio::test]
async fn a_templates_list_outside_the_modelled_bounds_is_refused() {
    let emulator = Emulator::new();
    create_trail(&emulator).await;
    let first = TEMPLATE_VALUES[0];

    // The published bounds of the member, and one entry past each: repeating a
    // template is not a way around the length the model admits, so a list over the
    // maximum is refused on its length even though its distinct set is tiny.
    let cases: Vec<(String, Vec<String>, bool)> = vec![
        ("no entries".to_string(), Vec::new(), false),
        (
            "one entry, the modelled minimum".to_string(),
            cycled(&[first], 1),
            true,
        ),
        (
            format!("{MAX_TEMPLATES} entries, the modelled maximum"),
            cycled(TEMPLATE_VALUES, MAX_TEMPLATES),
            true,
        ),
        (
            format!("{} entries, one past the maximum", MAX_TEMPLATES + 1),
            cycled(TEMPLATE_VALUES, MAX_TEMPLATES + 1),
            false,
        ),
    ];

    for (case, submitted, accepted) in cases {
        let reply = emulator
            .call_in(
                "PutEventConfiguration",
                HOME_REGION,
                &json!({
                    "TrailName": TRAIL_NAME,
                    "AggregationConfigurations": [aggregation(&submitted)],
                }),
            )
            .await;
        if accepted {
            reply.expect_ok(&case);
        } else {
            reply.expect_error(&case, 400, "ValidationException");
        }
    }
}
