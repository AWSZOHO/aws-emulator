// SPDX-License-Identifier: CC0-1.0

//! How this registry states a value outside the enumerated type a LIST member's elements
//! come from, over the wire.
//!
//! The rule under test: a list of enumerated OPTIONS is a SET of choices rather than a
//! list of values each naming something, so no element of it is a value the registry
//! resolves anything by — the clause names the LIST member and nests the value set each
//! element has to come from in the collection form `Member must satisfy constraint: [ … ]`.
//! A list whose values the registry DOES resolve keeps the other half of the rule: it is
//! refused one value at a time, under the singular of the list's name, with nothing
//! nested.

use serde_json::{json, Value};

use crate::wire::call;

/// `RCTAppliedFor`'s whole value set as the clause states it: the values are held in a hash
/// table keyed on each value's own text and that table is what is enumerated, so the stated
/// order is not the model's declaration order
/// (`smithy_query(query="shape", shape="RCTAppliedFor")` gives
/// `[REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]`).
const APPLIED_FOR_SET: &str = "[REPLICATION, PULL_THROUGH_CACHE, CREATE_ON_PUSH]";

/// The whole clause, written out literally — the service builds exactly this from the
/// request and the model, so computing it from the implementation would assert nothing.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// The constraint an element of an enumerated list fails, nested in the collection form.
fn nested_enum_constraint(set: &str) -> String {
    format!("Member must satisfy constraint: [Member must satisfy enum value set: {set}]")
}

/// The clause the answer to `request` carries, asserted to be a refused parameter.
async fn refused_clause(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "InvalidParameterException",
        "case {case:?}: expected InvalidParameterException, got {:?}",
        answer.body
    );
    answer.message().to_string()
}

/// An element outside the list's enumerated type is refused at the LIST member with the
/// value set nested.
///
/// The rows differ along what the rule generalises over: which operation carries the list,
/// how the value is wrong (a value of no scenario, a real one differently cased, a real one
/// with a suffix, the empty string), how many elements the list carries and WHICH of them
/// offends — the clause carries neither the position nor the value, so none of that may
/// reach it.
#[tokio::test]
async fn an_element_outside_an_enumerated_list_is_refused_at_the_list_member() {
    let expected = clause("appliedFor", &nested_enum_constraint(APPLIED_FOR_SET));
    // (case, the appliedFor list sent)
    let lists: Vec<(&str, Value)> = vec![
        ("a value of no scenario", json!(["NOT_A_SCENARIO"])),
        ("a real value in lower case", json!(["replication"])),
        ("a real value with a suffix", json!(["REPLICATION_V2"])),
        ("the empty string", json!([""])),
        (
            "the SECOND element, so no position reaches the clause",
            json!(["CREATE_ON_PUSH", "NOT_A_SCENARIO"]),
        ),
        (
            "the last of a list naming every scenario first",
            json!([
                "REPLICATION",
                "PULL_THROUGH_CACHE",
                "CREATE_ON_PUSH",
                "NOT_A_SCENARIO"
            ]),
        ),
    ];

    let router = crate::wire::emulator();
    for (case, applied_for) in lists {
        // Both operations that carry the list, so the clause belongs to the member rather
        // than to one operation.
        for operation in [
            "CreateRepositoryCreationTemplate",
            "UpdateRepositoryCreationTemplate",
        ] {
            let case = format!("{case} on {operation}");
            let message = refused_clause(
                &router,
                &case,
                operation,
                &json!({"prefix": "team/app", "appliedFor": applied_for}),
            )
            .await;
            assert_eq!(
                message, expected,
                "case {case:?}: expected the clause {expected:?}, got {message:?}"
            );
        }
    }
}

/// The other half of the rule, so the nesting is the enumerated list's and not every
/// list's: a list whose values the registry RESOLVES is refused one value at a time, under
/// the singular of the list's name and with nothing nested, and the enumerated list's own
/// `@length` — a constraint the COLLECTION itself failed, which no element broke — is
/// stated as the collection's requirement with nothing nested either.
#[tokio::test]
async fn a_list_whose_values_the_registry_resolves_is_refused_one_value_at_a_time() {
    let router = crate::wire::emulator();

    let message = refused_clause(
        &router,
        "an element of a list the registry resolves",
        "DescribeRepositories",
        &json!({"repositoryNames": ["well-formed", "ALSO-Upper"]}),
    )
    .await;
    assert!(
        message.starts_with("Invalid parameter at 'repositoryName' failed to satisfy constraint:"),
        "a value the registry resolves must be refused under the singular of the list's \
         name, got {message:?}"
    );
    assert!(
        !message.contains("Member must satisfy constraint: ["),
        "a value the registry resolves must nest nothing, got {message:?}"
    );

    // A required list member left out is the member's own requirement: there is no element
    // to state a value set for.
    let message = refused_clause(
        &router,
        "the enumerated list left out",
        "CreateRepositoryCreationTemplate",
        &json!({"prefix": "team/app"}),
    )
    .await;
    assert_eq!(
        message,
        clause("appliedFor", "Member must not be null"),
        "a missing list is the member's own requirement, got {message:?}"
    );
}
