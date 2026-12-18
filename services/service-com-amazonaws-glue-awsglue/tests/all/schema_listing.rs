// SPDX-License-Identifier: CC0-1.0

//! `ListSchemas`: the schema sets this endpoint holds.
//!
//! RULE: the operation "returns a list of schemas with minimal details", so it reports every
//! schema set the store holds — the same records `CreateSchema` wrote and `GetSchema` reads
//! back, member for member — one `MaxResults`-sized page at a time with a `NextToken` that
//! resumes the walk and is honoured only where this endpoint issued it, scoped to the
//! registry a `RegistryId` names and to every registry at once when the request names none,
//! leaving out a set in the `DELETING` status, and answering the EMPTY list when the store
//! holds none.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how many registries and sets are
//! stored, the page size asked for (including each published bound and a size past the stored
//! count), how the listing is scoped (unscoped, by registry name, by registry ARN), which
//! members each stored set carries, the status it is in, the Region the listing is served in,
//! and the shape of the continuation token handed back.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, ComAmazonawsGlueAwsglueState, DEFAULT_REGISTRY_NAME, REGISTRY_STATUS_DELETING,
    SCHEMA_STATUS_AVAILABLE, SCHEMA_STATUS_DELETING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, call_in_region, emulator, emulator_on, error_code, error_message, ok,
    ACCOUNT_ID, REGION};

/// The page size a request that names no `MaxResults` is served.
///
/// Source: `smithy_query operation=ListSchemas` — `MaxResults` is documented "Maximum number
/// of results required per page. If the value is not supplied, this will be defaulted to 25
/// per page".
const DEFAULT_PAGE_SIZE: usize = 25;

/// The published bounds of `MaxResults` (`MaxResultsNumber`, range 1..100), from the same
/// call.
const MIN_MAX_RESULTS: i32 = 1;
const MAX_MAX_RESULTS: i32 = 100;

/// A second registry, so a row can address one other than the registry a create defaults to.
const OTHER_REGISTRY: &str = "analytics-registry";

/// How far ahead a row that seeds a DRAINING registry puts the instant the clock owes its
/// removal at: far past any run of this suite, so what the row asserts is the listing leaving
/// a draining record out and never the suite racing the settle the listing performs.
const WELL_PAST_THIS_SUITE: Duration = Duration::from_secs(3_600);

/// One listed schema set as a row names it: the registry holding it, then the set's own
/// name — which together are the order the listing reports them in.
type ListedSet = (String, String);

/// One row of the scoping table: the case, the request it sends, and the sets it must list.
type ScopeRow<'a> = (&'a str, Value, Vec<ListedSet>);

/// One row of the draining table: the case, the sets put into `DELETING`, whether the second
/// registry is draining, and the sets that must still be listed across every registry.
type DrainingRow<'a> = (&'a str, &'a [&'a str], bool, &'a [(&'a str, &'a str)]);

/// The ARN of registry `name` as the endpoint of `region` mints it.
fn registry_arn(region: &str, name: &str) -> String {
    format!("arn:aws:glue:{region}:{ACCOUNT_ID}:registry/{name}")
}

/// The ARN of schema set `schema` of registry `registry`, as the endpoint of `region` mints
/// it.
fn schema_arn(region: &str, registry: &str, schema: &str) -> String {
    format!("arn:aws:glue:{region}:{ACCOUNT_ID}:schema/{registry}/{schema}")
}

/// Create one registry.
async fn given_registry(router: &MultiServiceRouter, name: &str) {
    ok(router, "CreateRegistry", &json!({ "RegistryName": name })).await;
}

/// Create one schema set inside `registry`, with the description the row asks for.
async fn given_schema(
    router: &MultiServiceRouter,
    registry: &str,
    name: &str,
    description: Option<&str>,
) {
    let mut body = json!({
        "RegistryId": { "RegistryName": registry },
        "SchemaName": name,
        "DataFormat": "AVRO",
    });
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    ok(router, "CreateSchema", &body).await;
}

/// The `(RegistryName, SchemaName)` of every entry of one answer, in the order the service
/// reported them.
fn listed_pairs(page: &Value) -> Vec<ListedSet> {
    page["Schemas"]
        .as_array()
        .unwrap_or_else(|| panic!("Schemas must be a list, got {page}"))
        .iter()
        .map(|entry| {
            (
                entry["RegistryName"]
                    .as_str()
                    .unwrap_or_else(|| panic!("SchemaListItem.RegistryName is a string, got {entry}"))
                    .to_string(),
                entry["SchemaName"]
                    .as_str()
                    .unwrap_or_else(|| panic!("SchemaListItem.SchemaName is a string, got {entry}"))
                    .to_string(),
            )
        })
        .collect()
}

/// Walk every page the service hands out for `base`, following its own `NextToken`, and
/// return the entries in the order they were reported.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    base: &Value,
    page_size: Option<i32>,
    limit: usize,
) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = base.clone();
        if let Some(size) = page_size {
            request["MaxResults"] = json!(size);
        }
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let page = ok(router, "ListSchemas", &request).await;
        let entries = page["Schemas"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: Schemas must be a list, got {page}"))
            .clone();
        let expected_page = page_size
            .and_then(|size| usize::try_from(size).ok())
            .unwrap_or(DEFAULT_PAGE_SIZE);
        assert!(
            entries.len() <= expected_page,
            "case {case:?}: a page must hold at most {expected_page} entries, got {}",
            entries.len()
        );
        listed.extend(entries);
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            listed.len() <= limit,
            "case {case:?}: the walk must terminate, got {} entries for {limit} schema sets",
            listed.len()
        );
    }
    listed
}

/// Every stored schema set is listed, in registry-then-schema order, and the pages
/// concatenate to exactly the list an unpaged call reports — including the store that holds
/// none, which answers the empty list rather than a refusal.
#[tokio::test]
async fn every_stored_schema_set_is_listed_and_the_pages_concatenate() {
    // (case, how many registries hold sets, how many sets each holds, the page size asked
    //  for)
    let rows: &[(&str, usize, usize, Option<i32>)] = &[
        ("no schema sets at all", 0, 0, None),
        ("one set in one registry, no page size", 1, 1, None),
        (
            "the smallest page the model accepts",
            1,
            4,
            Some(MIN_MAX_RESULTS),
        ),
        ("a page smaller than the stored count", 3, 3, Some(2)),
        ("a page larger than the stored count", 2, 2, Some(50)),
        (
            "the largest page the model accepts",
            2,
            3,
            Some(MAX_MAX_RESULTS),
        ),
    ];

    for (case, registries, per_registry, page_size) in rows {
        let router = emulator();
        // Created out of name order, so the listing's own order is what is asserted.
        let mut expected: Vec<(String, String)> = Vec::new();
        for registry_index in (0..*registries).rev() {
            let registry = format!("registry-{registry_index:02}");
            given_registry(&router, &registry).await;
            for schema_index in (0..*per_registry).rev() {
                let schema = format!("schema-{schema_index:02}");
                given_schema(&router, &registry, &schema, None).await;
                expected.push((registry.clone(), schema));
            }
        }
        expected.sort();

        let listed = walk(&router, case, &json!({}), *page_size, expected.len()).await;
        let pairs: Vec<(String, String)> = listed
            .iter()
            .map(|entry| {
                (
                    entry["RegistryName"].as_str().unwrap_or_default().to_string(),
                    entry["SchemaName"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            pairs, expected,
            "case {case:?}: expected every stored schema set in registry-then-schema order, \
             got {pairs:?}"
        );

        // The pages concatenate to the list ONE call reports when it is asked for more than
        // the store holds.
        let unpaged = ok(&router, "ListSchemas", &json!({ "MaxResults": MAX_MAX_RESULTS })).await;
        assert_eq!(
            listed_pairs(&unpaged),
            expected,
            "case {case:?}: the pages must concatenate to the unpaged list, got {unpaged}"
        );

        // A set the listing reports is the one `GetSchema` resolves, member for member: one
        // record, two reads.
        for entry in &listed {
            let registry = entry["RegistryName"].as_str().unwrap_or_default();
            let schema = entry["SchemaName"].as_str().unwrap_or_default();
            let read = ok(
                &router,
                "GetSchema",
                &json!({
                    "SchemaId": { "RegistryName": registry, "SchemaName": schema },
                }),
            )
            .await;
            for member in [
                "RegistryName",
                "SchemaName",
                "SchemaArn",
                "Description",
                "SchemaStatus",
                "CreatedTime",
                "UpdatedTime",
            ] {
                assert_eq!(
                    entry.get(member),
                    read.get(member),
                    "case {case:?}: the listed {member} of {registry}/{schema} must be what \
                     GetSchema reports, got {entry} and {read}"
                );
            }
        }
    }
}

/// A request that names no `MaxResults` is served the documented default page, and the token
/// it carries resumes the walk over the rest.
#[tokio::test]
async fn a_request_naming_no_page_size_is_served_the_documented_default_page() {
    let router = emulator();
    let stored = DEFAULT_PAGE_SIZE + 3;
    let expected: Vec<(String, String)> = (0..stored)
        .map(|index| (DEFAULT_REGISTRY_NAME.to_string(), format!("schema-{index:02}")))
        .collect();
    for (_, schema) in &expected {
        given_schema(&router, DEFAULT_REGISTRY_NAME, schema, None).await;
    }

    let first = ok(&router, "ListSchemas", &json!({})).await;
    let pairs = listed_pairs(&first);
    assert_eq!(
        pairs.len(),
        DEFAULT_PAGE_SIZE,
        "case no MaxResults: expected the documented default page of {DEFAULT_PAGE_SIZE}, got \
         {} entries",
        pairs.len()
    );
    assert_eq!(
        pairs,
        expected[..DEFAULT_PAGE_SIZE].to_vec(),
        "case no MaxResults: expected the first page in name order, got {pairs:?}"
    );
    let token = first.get("NextToken").and_then(Value::as_str).unwrap_or_else(|| {
        panic!("case no MaxResults: a truncated listing carries a token, got {first}")
    });

    let second = ok(&router, "ListSchemas", &json!({ "NextToken": token })).await;
    assert_eq!(
        listed_pairs(&second),
        expected[DEFAULT_PAGE_SIZE..].to_vec(),
        "case the continuation call: expected the rest of the schema sets, got {second}"
    );
    assert!(
        second.get("NextToken").is_none(),
        "case the last page: the last segment carries no token, got {second}"
    );
}

/// A listed schema set carries the minimal details of the record the create stored: the
/// `Description` it sent (and none when it sent none), the status of a set this store holds,
/// the ARN minted from the serving Region and both names, and two timestamps that agree
/// because nothing has updated it.
#[tokio::test]
async fn a_listed_schema_set_carries_the_members_the_create_stored() {
    let router = emulator();

    // The rows differ along which members the stored set carries and over the character
    // classes and lengths the name's pattern admits.
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("described", "aaa-described", Some("payments, versioned")),
        ("no Description", "bbb-bare", None),
        // `DescriptionString` is length 0..2048, so "" is a description the model admits and
        // is not the same input as sending none.
        ("an empty Description", "ccc-empty", Some("")),
        (
            "every character class the name pattern admits",
            "ddd_schema-01$dev#north.east",
            Some("punctuation the pattern admits"),
        ),
        // The lower published bound on `SchemaRegistryNameString`'s length.
        ("a name of the shortest admitted length", "e", None),
    ];

    for (_, name, description) in rows {
        given_schema(&router, DEFAULT_REGISTRY_NAME, name, *description).await;
    }

    let listed = walk(&router, "the members", &json!({}), None, rows.len()).await;
    assert_eq!(
        listed.len(),
        rows.len(),
        "case the members: expected {} schema sets, got {listed:?}",
        rows.len()
    );

    // The rows were created in name order, which is the order the listing reports.
    for ((case, name, description), entry) in rows.iter().zip(listed.iter()) {
        assert_eq!(
            entry.get("SchemaName").and_then(Value::as_str),
            Some(*name),
            "case {case:?}: expected SchemaName {name}, got {entry}"
        );
        assert_eq!(
            entry.get("RegistryName").and_then(Value::as_str),
            Some(DEFAULT_REGISTRY_NAME),
            "case {case:?}: expected the registry holding it, got {entry}"
        );
        assert_eq!(
            entry.get("SchemaArn").and_then(Value::as_str),
            Some(schema_arn(REGION, DEFAULT_REGISTRY_NAME, name).as_str()),
            "case {case:?}: expected the schema set's ARN, got {entry}"
        );
        assert_eq!(
            entry.get("Description").and_then(Value::as_str),
            *description,
            "case {case:?}: the stored Description must be reported, got {entry}"
        );
        assert_eq!(
            entry.get("SchemaStatus").and_then(Value::as_str),
            Some(SCHEMA_STATUS_AVAILABLE),
            "case {case:?}: a schema set this store holds is available, got {entry}"
        );
        let created = entry
            .get("CreatedTime")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: CreatedTime must be reported, got {entry}"));
        assert!(
            ::aws_smithy_types::DateTime::from_str(
                created,
                ::aws_smithy_types::date_time::Format::DateTime,
            )
            .is_ok(),
            "case {case:?}: expected a date-time CreatedTime, got {created:?}"
        );
        assert_eq!(
            entry.get("UpdatedTime").and_then(Value::as_str),
            Some(created),
            "case {case:?}: nothing has updated the schema set, got {entry}"
        );
    }
}

/// A `RegistryId` scopes the listing to the sets of THAT registry, whichever member it
/// addresses the registry by; naming none lists the sets across every registry.
#[tokio::test]
async fn a_registry_id_scopes_the_listing_to_that_registrys_sets() {
    let router = emulator();
    given_registry(&router, OTHER_REGISTRY).await;
    for schema in ["orders", "payments"] {
        given_schema(&router, DEFAULT_REGISTRY_NAME, schema, None).await;
    }
    for schema in ["clicks", "sessions"] {
        given_schema(&router, OTHER_REGISTRY, schema, None).await;
    }

    let everything: Vec<(String, String)> = vec![
        (OTHER_REGISTRY.to_string(), "clicks".to_string()),
        (OTHER_REGISTRY.to_string(), "sessions".to_string()),
        (DEFAULT_REGISTRY_NAME.to_string(), "orders".to_string()),
        (DEFAULT_REGISTRY_NAME.to_string(), "payments".to_string()),
    ];

    // (case, the RegistryId sent, the sets that must be listed)
    let rows: Vec<ScopeRow<'_>> = vec![
        ("no RegistryId at all", json!({}), everything.clone()),
        (
            "the default registry by name",
            json!({ "RegistryId": { "RegistryName": DEFAULT_REGISTRY_NAME } }),
            vec![
                (DEFAULT_REGISTRY_NAME.to_string(), "orders".to_string()),
                (DEFAULT_REGISTRY_NAME.to_string(), "payments".to_string()),
            ],
        ),
        (
            "another registry by name",
            json!({ "RegistryId": { "RegistryName": OTHER_REGISTRY } }),
            vec![
                (OTHER_REGISTRY.to_string(), "clicks".to_string()),
                (OTHER_REGISTRY.to_string(), "sessions".to_string()),
            ],
        ),
        (
            "a registry by ARN",
            json!({ "RegistryId": { "RegistryArn": registry_arn(REGION, OTHER_REGISTRY) } }),
            vec![
                (OTHER_REGISTRY.to_string(), "clicks".to_string()),
                (OTHER_REGISTRY.to_string(), "sessions".to_string()),
            ],
        ),
    ];

    for (case, base, expected) in rows {
        // Asserted one entry per page too, so the token resumes within the scoped set rather
        // than over every record the store holds.
        for page_size in [None, Some(MIN_MAX_RESULTS)] {
            let listed = walk(&router, case, &base, page_size, everything.len()).await;
            let pairs: Vec<(String, String)> = listed
                .iter()
                .map(|entry| {
                    (
                        entry["RegistryName"].as_str().unwrap_or_default().to_string(),
                        entry["SchemaName"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                pairs, expected,
                "case {case:?} at MaxResults {page_size:?}: expected the scoped sets, got \
                 {pairs:?}"
            );
        }
    }

    // A registry holding no set at all answers the EMPTY list rather than a refusal.
    given_registry(&router, "zzz-empty-registry").await;
    let empty = ok(
        &router,
        "ListSchemas",
        &json!({ "RegistryId": { "RegistryName": "zzz-empty-registry" } }),
    )
    .await;
    assert_eq!(
        listed_pairs(&empty),
        Vec::<(String, String)>::new(),
        "case a registry holding no set: expected the empty list, got {empty}"
    );
}

/// A `RegistryId` that resolves to a registry this endpoint holds none of is the modelled
/// `EntityNotFoundException` stating the address the listing resolved by, and one that
/// addresses no registry at all is the modelled `InvalidInputException`.
#[tokio::test]
async fn a_registry_id_that_names_no_registry_is_refused() {
    let router = emulator();
    given_schema(&router, DEFAULT_REGISTRY_NAME, "payments", None).await;

    // (case, the RegistryId sent, the error the refusal carries, the whole Message it earns)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "a registry nothing created",
            json!({ "RegistryName": "absent-registry" }),
            "EntityNotFoundException",
            messages::registry_not_found_at(Some("absent-registry"), None),
        ),
        (
            "the registry name in another casing",
            json!({ "RegistryName": "Default-Registry" }),
            "EntityNotFoundException",
            messages::registry_not_found_at(Some("Default-Registry"), None),
        ),
        (
            "the ARN of a registry this endpoint holds none of",
            json!({ "RegistryArn": registry_arn(REGION, "absent-registry") }),
            "EntityNotFoundException",
            messages::registry_not_found_at(None, Some(&registry_arn(REGION, "absent-registry"))),
        ),
        (
            "the ARN of a registry of another Region",
            json!({ "RegistryArn": registry_arn("eu-west-1", DEFAULT_REGISTRY_NAME) }),
            "EntityNotFoundException",
            messages::registry_not_found_at(
                None,
                Some(&registry_arn("eu-west-1", DEFAULT_REGISTRY_NAME)),
            ),
        ),
        (
            "a wrapper carrying neither member",
            json!({}),
            "InvalidInputException",
            "At least one of registryName or registryArn has to be provided.".to_string(),
        ),
        (
            "a wrapper carrying both members",
            json!({
                "RegistryName": DEFAULT_REGISTRY_NAME,
                "RegistryArn": registry_arn(REGION, DEFAULT_REGISTRY_NAME),
            }),
            "InvalidInputException",
            "One of registryName or registryArn has to be provided, both cannot be provided."
                .to_string(),
        ),
        (
            "a value that is no Glue registry ARN",
            json!({ "RegistryArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/sales/orders") }),
            "InvalidInputException",
            messages::parameter_value_not_valid("registryArn"),
        ),
    ];

    for (case, registry_id, expected_code, expected_message) in rows {
        let (status, body) = call(&router, "ListSchemas", &json!({ "RegistryId": registry_id })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains(expected_code),
            "case {case:?}: expected {expected_code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {case:?}: expected the refusal to state the address resolved by, got {body}"
        );
    }
}

/// A `NextToken` this endpoint did not issue for THIS listing names no position, so it is
/// refused rather than resolved against a name that happens to sort somewhere.
#[tokio::test]
async fn a_continuation_token_this_listing_did_not_issue_is_refused() {
    let router = emulator();
    given_registry(&router, OTHER_REGISTRY).await;
    for schema in ["aaa-orders", "bbb-payments", "ccc-refunds"] {
        given_schema(&router, DEFAULT_REGISTRY_NAME, schema, None).await;
        given_schema(&router, OTHER_REGISTRY, schema, None).await;
    }

    // A token the UNSCOPED listing issued, and one a listing of a single registry issued:
    // each resumes its own listing and neither resumes the other's.
    let unscoped = ok(&router, "ListSchemas", &json!({ "MaxResults": 1 })).await;
    let unscoped_token = unscoped
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the unscoped listing must hand back a token, got {unscoped}"))
        .to_string();
    let scoped = ok(
        &router,
        "ListSchemas",
        &json!({ "RegistryId": { "RegistryName": OTHER_REGISTRY }, "MaxResults": 1 }),
    )
    .await;
    let scoped_token = scoped
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the scoped listing must hand back a token, got {scoped}"))
        .to_string();

    // (case, the request the token is sent on, the token)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a plain schema name",
            json!({}),
            "aaa-orders".to_string(),
        ),
        ("the empty string", json!({}), String::new()),
        (
            "a value that is no handle at all",
            json!({}),
            "!!!!".to_string(),
        ),
        (
            // A token of the shape a client would assemble: base64 of a JSON cursor.
            "a plausible token of another service's shape",
            json!({}),
            "eyJvZmZzZXQiOiAxfQ==".to_string(),
        ),
        (
            "an issued token with its last character dropped",
            json!({}),
            unscoped_token[..unscoped_token.len() - 1].to_string(),
        ),
        (
            "the shape of an issued token, all zero",
            json!({}),
            "0".repeat(unscoped_token.len()),
        ),
        (
            "a token issued for another registry's listing",
            json!({}),
            scoped_token.clone(),
        ),
        (
            "a token issued for the listing across every registry",
            json!({ "RegistryId": { "RegistryName": OTHER_REGISTRY } }),
            unscoped_token.clone(),
        ),
        (
            "a token issued for one registry, sent on another's listing",
            json!({ "RegistryId": { "RegistryName": DEFAULT_REGISTRY_NAME } }),
            scoped_token.clone(),
        ),
    ];

    for (case, base, token) in rows {
        let mut body = base.clone();
        body["NextToken"] = json!(token);
        let (status, answered) = call(&router, "ListSchemas", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answered}"
        );
        assert!(
            error_code(&answered).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {answered}"
        );
        assert_eq!(
            error_message(&answered),
            messages::pagination_token_not_valid(&token),
            "case {case:?}: expected the registry's own sentence, got {answered}"
        );
    }

    // Each issued token DOES resume the listing it was issued for.
    let resumed = ok(
        &router,
        "ListSchemas",
        &json!({ "NextToken": unscoped_token, "MaxResults": 1 }),
    )
    .await;
    assert_eq!(
        listed_pairs(&resumed),
        vec![(OTHER_REGISTRY.to_string(), "bbb-payments".to_string())],
        "case the unscoped token: expected the set after the first page, got {resumed}"
    );
    let resumed_scope = ok(
        &router,
        "ListSchemas",
        &json!({
            "RegistryId": { "RegistryName": OTHER_REGISTRY },
            "NextToken": scoped_token,
            "MaxResults": 1,
        }),
    )
    .await;
    assert_eq!(
        listed_pairs(&resumed_scope),
        vec![(OTHER_REGISTRY.to_string(), "bbb-payments".to_string())],
        "case the scoped token: expected the set after the first page, got {resumed_scope}"
    );
}

/// A schema set in the `DELETING` status is left out of the results, as is every set of a
/// registry a delete is draining — and the records around them are listed as before.
#[tokio::test]
async fn a_schema_set_or_registry_a_delete_is_draining_is_not_listed() {
    // (case, the sets put into DELETING, whether the other registry is draining, the sets
    //  that must still be listed across every registry)
    let rows: &[DrainingRow<'_>] = &[
        (
            "nothing is draining",
            &[],
            false,
            &[
                (OTHER_REGISTRY, "aaa-orders"),
                (OTHER_REGISTRY, "bbb-payments"),
                (DEFAULT_REGISTRY_NAME, "aaa-orders"),
                (DEFAULT_REGISTRY_NAME, "bbb-payments"),
            ],
        ),
        (
            "the first set of a registry is draining",
            &["aaa-orders"],
            false,
            &[
                (OTHER_REGISTRY, "bbb-payments"),
                (DEFAULT_REGISTRY_NAME, "aaa-orders"),
                (DEFAULT_REGISTRY_NAME, "bbb-payments"),
            ],
        ),
        (
            "every set of a registry is draining",
            &["aaa-orders", "bbb-payments"],
            false,
            &[
                (DEFAULT_REGISTRY_NAME, "aaa-orders"),
                (DEFAULT_REGISTRY_NAME, "bbb-payments"),
            ],
        ),
        (
            "the registry itself is draining",
            &[],
            true,
            &[
                (DEFAULT_REGISTRY_NAME, "aaa-orders"),
                (DEFAULT_REGISTRY_NAME, "bbb-payments"),
            ],
        ),
    ];

    for (case, draining, registry_draining, expected) in rows {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = emulator_on(engine.clone());
        given_registry(&router, OTHER_REGISTRY).await;
        for registry in [DEFAULT_REGISTRY_NAME, OTHER_REGISTRY] {
            for schema in ["aaa-orders", "bbb-payments"] {
                given_schema(&router, registry, schema, None).await;
            }
        }
        // `DeleteSchema` is still a scaffold, so the status a delete would set is set on the
        // store the listing reads rather than through that operation.
        {
            let state = engine.state::<ComAmazonawsGlueAwsglueState>();
            let mut store = state.lock();
            for schema in *draining {
                store
                    .schema_mut(OTHER_REGISTRY, schema)
                    .unwrap_or_else(|| panic!("case {case:?}: {schema} was created"))
                    .status = SCHEMA_STATUS_DELETING.to_string();
            }
            if *registry_draining {
                // `DeleteRegistry` records both the status and the instant the clock owes the
                // removal at; the instant is put well ahead so the record is still draining
                // for every call this row makes.
                let registry = store
                    .registry_mut(OTHER_REGISTRY)
                    .unwrap_or_else(|| panic!("case {case:?}: {OTHER_REGISTRY} was created"));
                registry.status = REGISTRY_STATUS_DELETING.to_string();
                registry.removed_at = SystemTime::now().checked_add(WELL_PAST_THIS_SUITE);
            }
        }

        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(registry, schema)| ((*registry).to_string(), (*schema).to_string()))
            .collect();
        // Asserted one entry per page too, so the token resumes within the listed set rather
        // than over every record the store holds.
        for page_size in [None, Some(MIN_MAX_RESULTS)] {
            let listed = walk(&router, case, &json!({}), page_size, 4).await;
            let pairs: Vec<(String, String)> = listed
                .iter()
                .map(|entry| {
                    (
                        entry["RegistryName"].as_str().unwrap_or_default().to_string(),
                        entry["SchemaName"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                pairs, expected,
                "case {case:?} at MaxResults {page_size:?}: a draining record must not be \
                 listed, got {pairs:?}"
            );
        }

        // A listing SCOPED to the draining registry reports the sets it still holds, and a
        // listing scoped to a registry whose own delete is draining is refused as a miss.
        let (status, scoped) = call(
            &router,
            "ListSchemas",
            &json!({ "RegistryId": { "RegistryName": OTHER_REGISTRY } }),
        )
        .await;
        if *registry_draining {
            assert_eq!(
                status, 400,
                "case {case:?}: a listing of a draining registry is refused, got {status} with \
                 {scoped}"
            );
            assert!(
                error_code(&scoped).contains("EntityNotFoundException"),
                "case {case:?}: expected EntityNotFoundException, got {scoped}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {scoped}"
            );
            let scoped_expected: Vec<(String, String)> = expected
                .iter()
                .filter(|(registry, _)| registry == OTHER_REGISTRY)
                .cloned()
                .collect();
            assert_eq!(
                listed_pairs(&scoped),
                scoped_expected,
                "case {case:?}: the scoped listing must leave out a draining set, got {scoped}"
            );
        }
    }
}

/// The listing reports what the store holds NOW, and reports it without changing which sets
/// a later caller sees: two listings in a row agree and the store is left exactly as the
/// creates made it.
#[tokio::test]
async fn the_listing_reports_what_the_store_holds_and_changes_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());
    for schema in ["kept-one", "kept-two", "removed"] {
        given_schema(&router, DEFAULT_REGISTRY_NAME, schema, None).await;
    }

    let before = listed_pairs(&ok(&router, "ListSchemas", &json!({})).await);
    assert_eq!(
        before.len(),
        3,
        "case before the record is dropped: expected every stored set, got {before:?}"
    );

    {
        let state = engine.state::<ComAmazonawsGlueAwsglueState>();
        let mut store = state.lock();
        store
            .registry_mut(DEFAULT_REGISTRY_NAME)
            .expect("the default registry the creates materialised")
            .schemas
            .remove("removed");
    }

    let after = listed_pairs(&ok(&router, "ListSchemas", &json!({})).await);
    assert_eq!(
        after,
        vec![
            (DEFAULT_REGISTRY_NAME.to_string(), "kept-one".to_string()),
            (DEFAULT_REGISTRY_NAME.to_string(), "kept-two".to_string()),
        ],
        "case after the record is dropped: a set the store no longer holds must not be listed, \
         got {after:?}"
    );

    let again = ok(&router, "ListSchemas", &json!({})).await;
    assert_eq!(
        listed_pairs(&again),
        after,
        "case listed twice: a listing must change nothing, got {again}"
    );

    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let store = state.lock();
    let stored: Vec<String> = store
        .registry(DEFAULT_REGISTRY_NAME)
        .expect("the default registry")
        .schemas
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        stored,
        vec!["kept-one".to_string(), "kept-two".to_string()],
        "case after two listings: the store holds exactly what the creates made, got {stored:?}"
    );
}

/// A schema set lives in one per-account namespace, so the listing of another Region's
/// endpoint reports the same sets — each with an ARN minted for the Region the call is served
/// in, as every other schema-registry read mints it.
#[tokio::test]
async fn the_listing_mints_each_arn_for_the_serving_region() {
    let router = emulator();
    for schema in ["aaa-orders", "bbb-payments"] {
        given_schema(&router, DEFAULT_REGISTRY_NAME, schema, None).await;
    }

    for region in [REGION, "eu-west-1", "ap-southeast-2"] {
        let (status, page) = call_in_region(&router, region, "ListSchemas", &json!({})).await;
        assert_eq!(
            status, 200,
            "case region {region}: expected 200, got {status} with {page}"
        );
        let arns: Vec<String> = page["Schemas"]
            .as_array()
            .unwrap_or_else(|| panic!("case region {region}: Schemas is a list, got {page}"))
            .iter()
            .map(|entry| entry["SchemaArn"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            arns,
            vec![
                schema_arn(region, DEFAULT_REGISTRY_NAME, "aaa-orders"),
                schema_arn(region, DEFAULT_REGISTRY_NAME, "bbb-payments"),
            ],
            "case region {region}: expected each ARN minted for the serving Region, got {arns:?}"
        );
    }
}
