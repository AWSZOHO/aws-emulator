// SPDX-License-Identifier: CC0-1.0

//! The CEILING this service reads an ARN-valued parameter of an event source mapping in, and
//! the sentence a longer value is refused with.
//!
//! The rule, one level above the recorded case (a `ListEventSourceMappings` whose
//! `EventSourceArn` was an Amazon S3 ARN padded past 1600 characters):
//!
//! > An `EventSourceArn` of more than 1600 characters is refused 400
//! > `InvalidParameterValueException` with the fixed sentence naming that ceiling followed by
//! > the value the request carried, and that refusal comes BEFORE anything reads what the
//! > value names — so a value past the ceiling is answered the same way whether or not its
//! > vendor is one a mapping can poll, while a value at or under the ceiling is read for what
//! > it names exactly as before.
//!
//! The member's own modelled bound is far wider
//! (`smithy_query(query="shape", shape="Arn")`: `@length(min 0, max 10000)`), which is why
//! such a value reaches the service at all.
//!
//! The rows differ along what the rule generalises over: the OPERATION the value arrived at
//! (the listing that filters by source, in a query parameter, and the create that wires a
//! mapping to one, in a request body), WHERE the value sits relative to the ceiling (one
//! under it, AT it, one past it, far past it, and at the member's own modelled maximum), and
//! WHICH vendor the ARN names (one no mapping can poll, and one every mapping can).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{json_call, router_on, Answer, ACCOUNT, REGION};
use crate::refusal_clause_order_and_grammar::{given_function, text};

/// The status every refusal here carries, and the error shape it names
/// (`smithy_query(query="operation", operation="ListEventSourceMappings")`: `httpError` 400).
const REFUSAL_STATUS: u16 = 400;
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The ceiling under test, as this service publishes it
/// (`service_com_amazonaws_lambda_awsgirapiservice::state::ARN_PARAMETER_MAX_LENGTH`).
const ARN_MAX_LENGTH: usize = 1600;

/// The function the create rows name, so a refusal is about the ARN and not about a function
/// that is not there.
const FUNCTION: &str = "arn-ceiling-probe";

/// The whole sentence a value past the ceiling is refused with.
fn past_the_ceiling(arn: &str) -> String {
    format!("Invalid event source uuid: ARNs must be at most {ARN_MAX_LENGTH}: {arn}")
}

/// The `message` of a refusal.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| text(answer))
}

/// An ARN of a vendor NO mapping can poll, padded to `length` characters: the recorded shape
/// of the refused value.
fn unpollable_arn(length: usize) -> String {
    let prefix = "arn:aws:s3:::probe-";
    format!("{prefix}{}", "a".repeat(length.saturating_sub(prefix.len())))
}

/// An ARN of a vendor EVERY mapping can poll — a queue of this account and Region — padded to
/// `length` characters, so the ceiling is read before the source is.
fn pollable_arn(length: usize) -> String {
    let prefix = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:probe-");
    format!("{prefix}{}", "q".repeat(length.saturating_sub(prefix.len())))
}

/// `ListEventSourceMappings` filtered by `arn`, which carries it in a query parameter.
async fn listed_by(router: &MultiServiceRouter, arn: &str) -> Answer {
    let uri = format!("/2015-03-31/event-source-mappings?EventSourceArn={arn}");
    json_call(router, "GET", &uri, &Value::Null).await
}

/// `CreateEventSourceMapping` onto `arn`, which carries it in the request body.
async fn created_onto(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "POST",
        "/2015-03-31/event-source-mappings",
        &json!({ "FunctionName": FUNCTION, "EventSourceArn": arn }),
    )
    .await
}

/// RULE: a value past the ceiling is refused with the sentence naming it, through either
/// operation that reads the member and whatever the ARN names.
#[tokio::test]
async fn an_event_source_arn_past_the_published_ceiling_is_refused_for_that_ceiling() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router: MultiServiceRouter = router_on(&engine);
    given_function(&engine, &router, FUNCTION).await;

    // The member's own modelled maximum, the widest value that reaches the service at all
    // (`smithy_query(query="shape", shape="Arn")`). A BODY that large is past the request
    // quota of the create ("Request must be smaller than 5120 bytes"), so that length is
    // driven through the listing alone, which carries the value in the URI.
    let modelled_maximum = 10_000;
    let lengths = [
        ("one character past the ceiling", ARN_MAX_LENGTH + 1, true),
        ("far past the ceiling", ARN_MAX_LENGTH * 2, true),
        ("at the member's own modelled maximum", modelled_maximum, false),
    ];
    for (form, length, through_the_create) in lengths {
        for (named, arn) in [
            ("an ARN of a vendor no mapping polls", unpollable_arn(length)),
            ("an ARN of a vendor every mapping polls", pollable_arn(length)),
        ] {
            let mut answers = vec![("ListEventSourceMappings", listed_by(&router, &arn).await)];
            if through_the_create {
                answers.push(("CreateEventSourceMapping", created_onto(&router, &arn).await));
            }
            for (operation, answer) in answers {
                let case = format!("{operation} with {named} {form}");
                assert_eq!(
                    answer.status,
                    REFUSAL_STATUS,
                    "case {case:?}: expected {REFUSAL_STATUS}, got {} {}",
                    answer.status,
                    text(&answer)
                );
                assert!(
                    answer.error_code().contains(INVALID_PARAMETER),
                    "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                    answer.error_code()
                );
                let expected = past_the_ceiling(&arn);
                let reported = message(&answer);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

/// RULE (the other side of the bound): a value AT the ceiling or under it is read for what it
/// NAMES, so it is never told it is too long — the unpollable vendor is refused as the source
/// it is not, and the pollable one is not refused for its length.
#[tokio::test]
async fn an_event_source_arn_within_the_ceiling_is_read_for_what_it_names() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router: MultiServiceRouter = router_on(&engine);
    given_function(&engine, &router, FUNCTION).await;

    for (form, length) in [
        ("one character under the ceiling", ARN_MAX_LENGTH - 1),
        ("at the ceiling", ARN_MAX_LENGTH),
    ] {
        for (named, arn) in [
            ("an ARN of a vendor no mapping polls", unpollable_arn(length)),
            ("an ARN of a vendor every mapping polls", pollable_arn(length)),
        ] {
            for (operation, answer) in [
                ("ListEventSourceMappings", listed_by(&router, &arn).await),
                ("CreateEventSourceMapping", created_onto(&router, &arn).await),
            ] {
                let case = format!("{operation} with {named} {form}");
                let reported = message(&answer);
                assert!(
                    !reported.contains("ARNs must be at most"),
                    "case {case:?}: a value within the ceiling must not be refused for its \
                     length, got HTTP {} {reported:?}",
                    answer.status
                );
            }
        }
    }
}
