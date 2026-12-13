// SPDX-License-Identifier: CC0-1.0

//! What the RESOURCE DATA SYNC operations and the OpsData summary say when they refuse: the
//! wording `CreateResourceDataSync`, `ListResourceDataSync`, `UpdateResourceDataSync` and
//! `DeleteResourceDataSync` answer a sync configuration they cannot serve with, and the
//! wording `GetOpsSummary` answers an aggregator with.
//!
//! Every case goes through the front door a client uses: the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.
//!
//! The rules under test, each over a table whose rows differ along what the rule generalises
//! over — which operation reads the type, which value it carries, which member the
//! configuration leaves out, and which part of an aggregator is missing:
//!
//! * a `SyncType` outside the two a sync carries is refused with the ENUMERATION of those
//!   two, which repeats nothing of the request — one sentence, wherever the type is read;
//! * a configuration missing the member its sync type requires is refused naming that member,
//!   each member in the sentence the service words for it;
//! * an aggregator states each structural rule it broke in that rule's own words, rather than
//!   collapsing them into one catch-all: a range aggregator that defines no range, and an
//!   attribute the type does not define — the absent one reported as the nothing it named.

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{ops_data, resource_data_syncs};

use crate::parameter_store::{call, error_code, error_message, router};

/// The sync type that synchronizes data to an S3 bucket, and the type a request naming none
/// addresses (`CreateResourceDataSync`'s `SyncType` doc).
const TO_DESTINATION: &str = "SyncToDestination";

/// The sync type that aggregates data from a source.
const FROM_SOURCE: &str = "SyncFromSource";

/// The OpsData type whose items are OpsCenter's OpsItems.
const TYPE_OPS_ITEM: &str = "AWS:OpsItem";

/// A destination a create persists.
fn destination() -> Value {
    json!({ "BucketName": "a-bucket", "SyncFormat": "JsonSerDe", "Region": "us-west-2" })
}

/// A source a create persists.
fn source() -> Value {
    json!({
        "SourceType": "SingleAccountMultiRegions",
        "SourceRegions": ["us-west-2"],
        "IncludeFutureRegions": false,
    })
}

/// Assert `response` is the 400 of `code` carrying `expected`.
fn assert_refused(case: &str, status: u16, response: &Value, code: &str, expected: &str) {
    assert_eq!(
        (status, error_code(response).as_str()),
        (400, code),
        "case {case:?}: expected 400 {code}, got {status} with {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE: a `SyncType` outside the two a sync carries is refused with the enumeration of those
/// two, wherever the type is read.
#[tokio::test]
async fn a_sync_type_outside_the_two_is_refused_with_the_enumeration() {
    let router = router();
    let expected = resource_data_syncs::invalid_sync_type_message();

    // (case, the value the request names): a type of the wrong direction, one of the right
    // direction misspelled, a type differing from a real one only in case, and a value that
    // is no type at all — none of them is echoed into the refusal.
    let values = [
        ("a direction nothing synchronizes", "SyncSideways"),
        ("a destination type misspelled", "SyncToElsewhere"),
        ("a real type in another case", "syncfromsource"),
        ("a value naming no type", "nonesuch"),
    ];

    for (case, value) in values {
        // Each operation that READS a sync type answers the one sentence for it.
        let requests: Vec<(&str, &str, Value)> = vec![
            (
                "a listing",
                "ListResourceDataSync",
                json!({ "SyncType": value }),
            ),
            (
                "a delete",
                "DeleteResourceDataSync",
                json!({ "SyncName": "nothing-held", "SyncType": value }),
            ),
            (
                "an update",
                "UpdateResourceDataSync",
                json!({
                    "SyncName": "nothing-held",
                    "SyncType": value,
                    "SyncSource": source(),
                }),
            ),
            (
                "a create",
                "CreateResourceDataSync",
                json!({
                    "SyncName": "a-sync",
                    "SyncType": value,
                    "S3Destination": destination(),
                }),
            ),
        ];
        for (reader, operation, body) in requests {
            let case = format!("{case}, through {reader}");
            let (status, parsed) = call(&router, operation, &body).await;
            assert_refused(
                &case,
                status,
                &parsed,
                "ResourceDataSyncInvalidConfigurationException",
                &expected,
            );
        }
    }
}

/// RULE: a configuration missing the member its sync type requires is refused naming that
/// member, in the sentence the service words for it — and a configuration carrying it is
/// served.
#[tokio::test]
async fn a_configuration_missing_the_member_its_type_requires_names_that_member() {
    let router = router();

    // (case, the create, the sentence the refusal carries, or `None` for a create that is
    // served): each sync type with the member it requires left out, named explicitly and left
    // to the documented default, and each type with that member supplied.
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a source sync carrying no source",
            json!({ "SyncName": "no-source", "SyncType": FROM_SOURCE }),
            Some(resource_data_syncs::member_required_for_sync_type_message(
                "SyncSource",
                FROM_SOURCE,
            )),
        ),
        (
            "a source sync carrying the destination instead",
            json!({
                "SyncName": "source-with-destination",
                "SyncType": FROM_SOURCE,
                "S3Destination": destination(),
            }),
            Some(resource_data_syncs::member_required_for_sync_type_message(
                "SyncSource",
                FROM_SOURCE,
            )),
        ),
        (
            "a destination sync carrying no destination",
            json!({ "SyncName": "no-destination", "SyncType": TO_DESTINATION }),
            Some(resource_data_syncs::parameter_required_message("S3Destination")),
        ),
        (
            "no sync type at all, so the default one, carrying no destination",
            json!({ "SyncName": "default-no-destination" }),
            Some(resource_data_syncs::parameter_required_message("S3Destination")),
        ),
        (
            "a destination sync carrying the source instead",
            json!({
                "SyncName": "destination-with-source",
                "SyncType": TO_DESTINATION,
                "SyncSource": source(),
            }),
            Some(resource_data_syncs::parameter_required_message("S3Destination")),
        ),
        (
            "a source sync carrying its source",
            json!({
                "SyncName": "with-source",
                "SyncType": FROM_SOURCE,
                "SyncSource": source(),
            }),
            None,
        ),
        (
            "a destination sync carrying its destination",
            json!({
                "SyncName": "with-destination",
                "SyncType": TO_DESTINATION,
                "S3Destination": destination(),
            }),
            None,
        ),
    ];

    for (case, body, refusal) in rows {
        let (status, parsed) = call(&router, "CreateResourceDataSync", &body).await;
        match &refusal {
            Some(expected) => assert_refused(
                case,
                status,
                &parsed,
                "ResourceDataSyncInvalidConfigurationException",
                expected,
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {parsed}"
            ),
        }
    }
}

/// RULE: an aggregator states the structural rule it broke in that rule's own words.
#[tokio::test]
async fn an_aggregator_states_the_structural_rule_it_broke() {
    let router = router();

    // (case, the aggregator, the sentence the refusal carries): a range aggregator with no
    // ranges — named at the top level and nested inside a count — and an attribute the type
    // does not define, both named and left out entirely.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a range aggregator defining no range",
            json!([{
                "AggregatorType": "range",
                "TypeName": TYPE_OPS_ITEM,
                "AttributeName": "Priority",
            }]),
            ops_data::RANGE_AGGREGATOR_WITHOUT_KEYS.to_string(),
        ),
        (
            "a range aggregator whose ranges are an empty map",
            json!([{
                "AggregatorType": "range",
                "TypeName": TYPE_OPS_ITEM,
                "AttributeName": "Status",
                "Values": {},
            }]),
            ops_data::RANGE_AGGREGATOR_WITHOUT_KEYS.to_string(),
        ),
        (
            "a nested range aggregator defining no range",
            json!([{
                "AggregatorType": "count",
                "TypeName": TYPE_OPS_ITEM,
                "AttributeName": "Status",
                "Aggregators": [{
                    "AggregatorType": "range",
                    "TypeName": TYPE_OPS_ITEM,
                    "AttributeName": "Priority",
                }],
            }]),
            ops_data::RANGE_AGGREGATOR_WITHOUT_KEYS.to_string(),
        ),
        (
            "an attribute the type does not define",
            json!([{
                "AggregatorType": "count",
                "TypeName": TYPE_OPS_ITEM,
                "AttributeName": "Colour",
            }]),
            ops_data::undefined_attribute_message(TYPE_OPS_ITEM, "Colour"),
        ),
        (
            "an aggregator naming no attribute at all",
            json!([{ "AggregatorType": "count", "TypeName": TYPE_OPS_ITEM }]),
            ops_data::undefined_attribute_message(TYPE_OPS_ITEM, ops_data::ABSENT_ATTRIBUTE_NAME),
        ),
        (
            "a nested aggregator over an attribute the type does not define",
            json!([{
                "AggregatorType": "count",
                "TypeName": TYPE_OPS_ITEM,
                "AttributeName": "Status",
                "Aggregators": [{
                    "AggregatorType": "count",
                    "TypeName": TYPE_OPS_ITEM,
                    "AttributeName": "Colour",
                }],
            }]),
            ops_data::undefined_attribute_message(TYPE_OPS_ITEM, "Colour"),
        ),
    ];

    for (case, aggregators, expected) in rows {
        let (status, parsed) =
            call(&router, "GetOpsSummary", &json!({ "Aggregators": aggregators })).await;
        assert_refused(
            case,
            status,
            &parsed,
            "InvalidAggregatorException",
            &expected,
        );
    }

    // An aggregator that names both the type and an attribute of it IS the aggregation this
    // service computes, so it is served rather than refused.
    let (status, parsed) = call(
        &router,
        "GetOpsSummary",
        &json!({ "Aggregators": [{
            "AggregatorType": "count",
            "TypeName": TYPE_OPS_ITEM,
            "AttributeName": "Status",
        }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an aggregator naming a type and one of its attributes is served, got {status} with \
         {parsed}"
    );
}
