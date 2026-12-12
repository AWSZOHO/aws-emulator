// SPDX-License-Identifier: CC0-1.0

//! The WHOLE ENVELOPE a function write that places the function on a capacity provider this
//! account does not hold is refused with, and the store such a refusal leaves untouched.
//!
//! RULE: a write that places a function on a capacity provider RESOLVES the
//! `CapacityProviderArn` it carries — the model marks it as a reference to
//! `AWS::Lambda::CapacityProvider` — against the providers this account holds before it
//! stores anything, and a reference that resolves to none is answered with the modelled
//! `ResourceNotFoundException` WHOLE: HTTP 404, the error shape's name in the
//! `x-amzn-errortype` header, the `User` class of fault in the body's `Type` member, and the
//! provider's not-found sentence in its message — leaving no function record behind and no
//! changed placement on an existing one. A reference that resolves is served instead, and a
//! served answer names no error shape and no class of fault at all.
//!
//! What this suite adds to `crate::capacity_provider_reference_resolution`, which pins the
//! sentence and the status of the same refusal over the same references, is the rest of that
//! envelope — the bound `x-amzn-errortype` header, which a client's SDK reads the error shape
//! out of, and the absence of the class on a served answer — and the evidence from the STORE
//! rather than from a later read: the refused create persisted no function at all, and the
//! refused update left the stored configuration running on the provider it already ran on.
//!
//! The references are that suite's own table, shared rather than copied, so both suites judge
//! one class: whether this account holds a provider under the name the reference carries
//! (held, never created, created and deleted) crossed with which Region, account and
//! partition the reference names. Both write paths that accept the member drive it.

use std::sync::Arc;

use service_com_amazonaws_lambda_awsgirapiservice::state::{
    configured_capacity_provider, ComAmazonawsLambdaAwsgirapiserviceState,
};

use crate::capacity_provider_reference_resolution::{
    create_managed_function, given_provider, rows, update_capacity_provider,
};
use crate::capacity_provider_refusal_envelope::errortype;
use crate::function_lifecycle::{make_update_due, router_on, Answer};

/// The error shape the model declares for a reference that resolves to nothing
/// (`smithy_query(query="operation",operation="CreateFunction,UpdateFunctionConfiguration")`:
/// `ResourceNotFoundException`, `httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The class of fault a request the CALLER can fix is reported under, as the `Type` member of
/// this service's error shapes spells it.
const USER_FAULT: &str = "User";

/// The response header a refusal names its error shape in.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The refusal sentence an answer carries, under either casing this service's error shapes
/// spell the member with.
fn sentence(answer: &Answer) -> Option<String> {
    answer
        .string("Message")
        .or_else(|| answer.string("message"))
}

/// The body text of an answer, for an assertion message.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The not-found sentence a write naming `reference` is refused with: two fixed clauses
/// around the one variable part, which is the reference the REQUEST carried.
fn not_found_sentence(reference: &str) -> String {
    format!(
        "Capacity provider not found: {reference}. Check that the ARN is correct and the \
         capacity provider exists in this Region."
    )
}

/// Assert the whole envelope `answer` carries for the unresolvable `reference`.
fn assert_refused_whole(case: &str, operation: &str, answer: &Answer, reference: &str) {
    let expected = not_found_sentence(reference);
    assert_eq!(
        (
            answer.status,
            errortype(answer),
            answer.string("Type"),
            sentence(answer),
        ),
        (
            404,
            RESOURCE_NOT_FOUND.to_string(),
            Some(USER_FAULT.to_string()),
            Some(expected.clone()),
        ),
        "case {case:?} at {operation}: expected 404 {RESOURCE_NOT_FOUND} / {USER_FAULT} / \
         {expected:?}, got {} {}",
        answer.status,
        text(answer),
    );
}

/// Assert that `answer` is a SERVED answer at `status`: no error shape, no class of fault.
fn assert_served(case: &str, operation: &str, answer: &Answer, status: u16) {
    assert_eq!(
        (
            answer.status,
            answer.header(ERROR_TYPE_HEADER),
            answer.string("Type"),
        ),
        (status, None, None),
        "case {case:?} at {operation}: expected HTTP {status} naming no error shape and no \
         class of fault, got {} {}",
        answer.status,
        text(answer),
    );
}

/// Whether this account's store holds a function under `name` — what says a refused create
/// persisted nothing.
fn holds_function(engine: &Arc<engine::InMemoryEngine>, name: &str) -> bool {
    engine
        .state::<ComAmazonawsLambdaAwsgirapiserviceState>()
        .lock()
        .functions
        .contains_key(name)
}

/// The capacity provider the STORED unpublished configuration of `name` runs on, or `None`
/// when it runs on none (and when no function of that name is stored at all).
fn stored_reference(engine: &Arc<engine::InMemoryEngine>, name: &str) -> Option<String> {
    engine
        .state::<ComAmazonawsLambdaAwsgirapiserviceState>()
        .lock()
        .functions
        .get(name)
        .and_then(|record| configured_capacity_provider(&record.config).map(str::to_string))
}

/// RULE (above), on the CREATE: the reference is resolved before anything is stored, so a
/// reference naming no provider of this account earns the whole 404 envelope and leaves the
/// store with no function in it, while a reference that resolves is served and stored.
#[tokio::test]
async fn a_create_naming_an_absent_capacity_provider_is_refused_whole_and_stores_nothing() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("placement-envelope-create-{index}");

        let created = create_managed_function(&router, &name, Some(&reference)).await;
        if row.resolves {
            assert_served(case, "CreateFunction", &created, 201);
            assert_eq!(
                stored_reference(&engine, &name).as_deref(),
                Some(reference.as_str()),
                "case {case:?}: expected the served create to store the placement it named",
            );
            continue;
        }

        assert_refused_whole(case, "CreateFunction", &created, &reference);
        assert!(
            !holds_function(&engine, &name),
            "case {case:?}: a refused create must persist no function, yet the store holds \
             {name:?}",
        );
    }
}

/// RULE (above), on the UPDATE: the same reference is resolved before the stored
/// configuration is rewritten, so the refusal carries the same whole envelope and the stored
/// placement is the one the function already ran on.
#[tokio::test]
async fn an_update_naming_an_absent_capacity_provider_is_refused_whole_and_changes_nothing() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("placement-envelope-update-{index}");

        // A function that runs on no capacity provider at all, which the update below asks to
        // place on one.
        let created = create_managed_function(&router, &name, None).await;
        assert_served(case, "the setup CreateFunction", &created, 201);
        make_update_due(&engine);

        let updated = update_capacity_provider(&router, &name, &reference).await;
        if row.resolves {
            assert_served(case, "UpdateFunctionConfiguration", &updated, 200);
            assert_eq!(
                stored_reference(&engine, &name).as_deref(),
                Some(reference.as_str()),
                "case {case:?}: expected the served update to store the placement it named",
            );
            continue;
        }

        assert_refused_whole(case, "UpdateFunctionConfiguration", &updated, &reference);
        assert_eq!(
            stored_reference(&engine, &name),
            None,
            "case {case:?}: a refused update must leave the stored placement as it was",
        );
    }
}
