// SPDX-License-Identifier: CC0-1.0

//! The names this service holds NO workgroup under, driven end to end over the same router
//! the emulator boots (awsJson1_1, `x-amz-target: AmazonAthena.CreateWorkGroup`), so every
//! assertion is about what an SDK client observes.
//!
//! THE RULE UNDER TEST: Athena keeps the names of its DuckDB engine line for itself, so a
//! `CreateWorkGroup` naming one of them — in ANY case, the request's name being compared
//! without regard to it — is refused HTTP 400 `InvalidRequestException` with the fixed
//! sentence `WorkGroup name is not supported` and registers nothing: a read of that name
//! afterwards answers the miss every name this account holds no workgroup under answers
//! (`WorkGroup is not found.`), and the account's workgroup listing never reports it. Every
//! other name the modelled `WorkGroupName` pattern admits is created as before.
//!
//! The rows differ along what the rule generalises over: WHICH reserved name is asked for
//! (each one the service keeps), the CASE it is spelled in (lower, upper, mixed and the
//! capitalisation the engine version itself is published under), and — on the other side of
//! the rule — names that merely resemble a reserved one (one with a suffix, one with a
//! prefix, the hyphen moved) which are created normally.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{self, ERROR_CODE_INVALID_INPUT};

use crate::harness::{assert_refusal, call, router};

/// The sentence such a create is refused with, written out HERE rather than read off the
/// service's own constant: what this suite pins is the TEXT a client compares, so a change of
/// that constant has to fail this suite rather than travel through it.
const NAME_NOT_SUPPORTED: &str = "WorkGroup name is not supported";

/// The sentence a read of a name this account holds no workgroup under is refused with.
const NOT_FOUND: &str = "WorkGroup is not found.";

/// Every spelling of one reserved name this suite asks for: the name as the service keeps it,
/// upper case, and the mixed case a client that typed the engine's own capitalisation sends.
fn spellings(reserved: &str) -> Vec<String> {
    let mut mixed: Vec<char> = reserved.chars().collect();
    for (index, character) in mixed.iter_mut().enumerate() {
        if index % 2 == 0 {
            *character = character.to_ascii_uppercase();
        }
    }
    vec![
        reserved.to_string(),
        reserved.to_ascii_uppercase(),
        mixed.into_iter().collect(),
        // The capitalisation Athena publishes the engine version itself under, which is the
        // one a client reading that catalog would type.
        reserved.replace("duckdb", "DuckDB"),
    ]
}

/// The names the account's listing reports.
async fn listed_names(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let (status, listed) = call(router, "ListWorkGroups", &json!({ "MaxResults": 50 })).await;
    assert_eq!(
        status, 200,
        "the account's workgroups must list, got {status} with {listed:?}"
    );
    listed["WorkGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["Name"].as_str().map(str::to_string))
        .collect()
}

/// RULE: a create naming a reserved name, in any case, is refused and registers nothing.
#[tokio::test]
async fn a_reserved_name_is_refused_and_registers_no_work_group() {
    let router = router();

    for reserved in state::RESERVED_WORK_GROUP_NAMES {
        for name in spellings(reserved) {
            let (status, refused) = call(
                &router,
                "CreateWorkGroup",
                &json!({
                    "Name": name,
                    "Configuration": { "EngineVersion": { "SelectedEngineVersion": "DuckDB" } },
                }),
            )
            .await;
            assert_refusal(
                &name,
                status,
                &refused,
                ERROR_CODE_INVALID_INPUT,
                NAME_NOT_SUPPORTED,
            );

            // Nothing was registered under it: the read answers the miss, and the listing
            // reports no such workgroup.
            let (status, read) = call(&router, "GetWorkGroup", &json!({ "WorkGroup": name })).await;
            assert_refusal(&name, status, &read, ERROR_CODE_INVALID_INPUT, NOT_FOUND);
            let listed = listed_names(&router).await;
            assert!(
                !listed.iter().any(|held| held.eq_ignore_ascii_case(&name)),
                "case {name:?}: expected the listing to report no such workgroup, got {listed:?}"
            );
        }
    }
}

/// RULE: only those names are reserved — a name that merely RESEMBLES one is created like
/// any other, and reads back as the workgroup it created.
#[tokio::test]
async fn a_name_that_only_resembles_a_reserved_one_is_created() {
    let router = router();

    // (case, the name) — each one inside the modelled `WorkGroupName` pattern
    // `^[a-zA-Z0-9._-]{1,128}$`, and none of them a reserved name.
    let rows: &[(&str, &str)] = &[
        ("a reserved name with a suffix", "duckdb-analytics"),
        ("a reserved name with a prefix", "my-duckdb"),
        ("the hyphen moved", "athena-duck-db"),
        ("the family name alone", "duck"),
        ("a name of its own", "analytics-team"),
    ];

    for (case, name) in rows {
        let (status, created) = call(&router, "CreateWorkGroup", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be accepted, got {status} with {created:?}"
        );
        assert_eq!(
            created,
            json!({}),
            "case {case:?}: a create reports no member, got {created:?}"
        );
        let (status, read) = call(&router, "GetWorkGroup", &json!({ "WorkGroup": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created workgroup must read back, got {status} with {read:?}"
        );
        assert_eq!(
            read["WorkGroup"]["Name"],
            Value::from(*name),
            "case {case:?}: expected the workgroup's own name back, got {read:?}"
        );
    }
}
