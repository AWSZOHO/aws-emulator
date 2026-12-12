// SPDX-License-Identifier: CC0-1.0

//! Two rules of the function WRITES, end to end over HTTP.
//!
//! FIRST RULE: a write that would store a .zip deployment package has to NAME a source for the
//! code — the inline bytes, or an Amazon S3 location — and one that names none at all is refused
//! `InvalidParameterValueException` (HTTP 400) with AWS's fixed sentence
//! [`NO_CODE_SOURCE`], which carries no part of the request: not the member, not the package
//! type and not the call. The function is left exactly as it was, so the package it serves is
//! still the one it had.
//!
//! SECOND RULE: a member whose own `@pattern` admits the EMPTY VALUE beside an ARN
//! (`smithy_query(query="shape", shape="KMSKeyArn")`) names no resource when a request carries
//! that value, so stating it CLEARS what the function held — and a read of the configuration
//! afterwards reports no such member at all, exactly as a function nobody ever configured one
//! on reports none. A request that OMITS the member asks for no change to it. Storing the empty
//! string instead would leave a client reading a configuration that claims a key whose ARN is
//! the empty string: it could not tell such a function from one on a customer managed key, and
//! could not tell that the key it used to name is out of use.
//!
//! The rows differ along what each rule generalises over: which operation states the write
//! (`CreateFunction` and `UpdateFunctionCode` for the first rule, `CreateFunction` and
//! `UpdateFunctionConfiguration` for the second), which members the request carries beside the
//! one under test, and — for the second — whether the member is stated with a key, with the
//! empty value, or not at all, over the whole set-then-clear-then-set cycle.
//!
//! Every row drives the real operations over HTTP and reads the result back through the real
//! `GetFunctionConfiguration` and `GetFunction`, so an answer nothing persisted fails.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_update_due, package_bytes, router_on, zip_file, Answer, ROLE,
};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The modelled 400 both rules' refusals carry
/// (`smithy_query(query="operation", operation="CreateFunction,UpdateFunctionCode")` binds
/// `InvalidParameterValueException`, `@httpError(400)`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// AWS's fixed sentence for a .zip write that names no source for the function's code. Written
/// out here rather than read from the implementation, so a wrong constant there cannot make
/// this pass.
const NO_CODE_SOURCE: &str = "Please provide a source for function code.";

/// A customer managed key ARN, satisfying the member's own pattern. No key service is mounted
/// beside Lambda here, so nothing is resolved about it: what these rows are about is which
/// value is STORED and which is reported back.
const CUSTOMER_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// A second one, so a row can REPLACE the key rather than only set and clear it.
const OTHER_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/99999999-8888-7777-6666-555555555555";

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The `CreateFunction` body of a .zip function named `name`, with `extra` merged in.
fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let (Some(members), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (member, value) in extra {
            members.insert(member.clone(), value.clone());
        }
    }
    body
}

/// Create the function `name`, asserting it was really created.
async fn created(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let answer = create_function(router, &create_body(name, extra)).await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: expected 201 from CreateFunction, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer.json()
}

/// The function's STORED configuration, read back through `GetFunctionConfiguration`.
async fn configuration(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let read = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: the configuration read must be served, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()
}

/// RULE: a .zip write naming no source for the code at all is refused with AWS's fixed
/// sentence, and nothing is written.
#[tokio::test]
async fn a_write_that_names_no_code_source_is_refused_with_aws_s_sentence() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "code-source-required";
    created(&router, "the function the updates are stated on", name, json!({})).await;
    let first = configuration(&router, "setup", name).await;
    let digest = first
        .get("CodeSha256")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("setup: the created function must report a CodeSha256: {first}"));

    // (case, the method, the path, the body that names no code source)
    let update_uri = format!("{FUNCTIONS_URI}/{name}/code");
    let rows: Vec<(&str, &str, String, Value)> = vec![
        (
            "an update carrying no code member at all",
            "PUT",
            update_uri.clone(),
            json!({}),
        ),
        (
            "an update carrying only members beside the package",
            "PUT",
            update_uri.clone(),
            json!({ "Publish": false, "DryRun": false }),
        ),
        (
            "an update naming an architecture and no package",
            "PUT",
            update_uri.clone(),
            json!({ "Architectures": ["arm64"] }),
        ),
        (
            "a create whose Code names nothing",
            "POST",
            FUNCTIONS_URI.to_string(),
            json!({
                "FunctionName": "code-source-missing-on-create",
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": {},
            }),
        ),
    ];

    for (case, method, uri, body) in &rows {
        make_update_due(&engine);
        let answer = json_call(&router, method, uri, body).await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected the modelled 400, got {} {} {}",
            answer.status,
            answer.error_code(),
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            message(&answer),
            NO_CODE_SOURCE,
            "case {case:?}: expected AWS's fixed sentence, got {:?}",
            message(&answer)
        );
    }

    // Nothing was written by any of them: the function still serves the package it was
    // created with, and the create that named nothing left no function behind.
    let held = configuration(&router, "after the refusals", name).await;
    assert_eq!(
        held.get("CodeSha256").and_then(Value::as_str),
        Some(digest.as_str()),
        "the refused updates must leave the function's package as it was, got {held}"
    );
    let absent = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/code-source-missing-on-create/configuration"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (absent.status, absent.error_code().as_str()),
        (404, "ResourceNotFoundException"),
        "a refused create must store no function, got {} {}",
        absent.status,
        String::from_utf8_lossy(&absent.body)
    );
}

/// What one step of the key cycle states for `KMSKeyArn`, and what the configuration must
/// report afterwards.
struct KeyStep {
    /// What makes this step its own case.
    case: &'static str,
    /// The value the request states for the member, or `None` for a request that omits it.
    stated: Option<&'static str>,
    /// The key the configuration must report afterwards, or `None` when it must report no
    /// `KMSKeyArn` member at all.
    reported: Option<&'static str>,
}

/// RULE: the empty value names no key, so stating it clears the function's key and the
/// configuration then reports no `KMSKeyArn` member; omitting the member changes nothing.
#[tokio::test]
async fn an_empty_environment_key_clears_the_one_the_function_held() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "env-key-cycle";
    created(
        &router,
        "a function created with no key at all",
        name,
        json!({ "Environment": { "Variables": { "PLAIN": "value" } } }),
    )
    .await;
    let created_configuration = configuration(&router, "a function created with no key", name).await;
    assert!(
        created_configuration.get("KMSKeyArn").is_none(),
        "a function created with no key must report no KMSKeyArn member, got \
         {created_configuration}"
    );

    let steps = [
        KeyStep {
            case: "a customer key applied to a function that held none",
            stated: Some(CUSTOMER_KEY),
            reported: Some(CUSTOMER_KEY),
        },
        KeyStep {
            case: "an update that omits the member",
            stated: None,
            reported: Some(CUSTOMER_KEY),
        },
        KeyStep {
            case: "another customer key replacing it",
            stated: Some(OTHER_KEY),
            reported: Some(OTHER_KEY),
        },
        KeyStep {
            case: "the empty value, which names no key",
            stated: Some(""),
            reported: None,
        },
        KeyStep {
            case: "the empty value again, on a function that holds no key",
            stated: Some(""),
            reported: None,
        },
        KeyStep {
            case: "a customer key applied after the clear",
            stated: Some(CUSTOMER_KEY),
            reported: Some(CUSTOMER_KEY),
        },
    ];

    for step in &steps {
        make_update_due(&engine);
        let mut body = json!({ "Description": step.case });
        if let Some(stated) = step.stated {
            body["KMSKeyArn"] = json!(stated);
        }
        let answer = json_call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &body,
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {:?}: expected the update to be served, got {} {}",
            step.case,
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        // The answer and the stored record have to agree, so both are asserted: a write that
        // reported one thing and persisted another fails here.
        let answered = answer.json();
        assert_eq!(
            answered.get("KMSKeyArn").and_then(Value::as_str),
            step.reported,
            "case {:?}: expected the update's own answer to report {:?}, got {answered}",
            step.case,
            step.reported
        );
        let held = configuration(&router, step.case, name).await;
        assert_eq!(
            held.get("KMSKeyArn").and_then(Value::as_str),
            step.reported,
            "case {:?}: expected the stored configuration to report {:?}, got {held}",
            step.case,
            step.reported
        );
        // The variables the function holds are untouched by the key cycle, so the clear is
        // about the key and nothing else.
        assert_eq!(
            held.pointer("/Environment/Variables/PLAIN")
                .and_then(Value::as_str),
            Some("value"),
            "case {:?}: the function's variables must be left as they were, got {held}",
            step.case
        );
    }

    // The same reading on a CREATE, so the rule is not one operation's: a function created
    // with the empty value holds no key, and one created with a key holds it.
    for (case, stated, reported) in [
        ("a create stating the empty value", "", None),
        (
            "a create stating a customer key",
            CUSTOMER_KEY,
            Some(CUSTOMER_KEY),
        ),
    ] {
        let name = format!("env-key-created-{}", reported.map_or("none", |_| "key"));
        let answered = created(&router, case, &name, json!({ "KMSKeyArn": stated })).await;
        assert_eq!(
            answered.get("KMSKeyArn").and_then(Value::as_str),
            reported,
            "case {case:?}: expected the create's own answer to report {reported:?}, got \
             {answered}"
        );
        let held = configuration(&router, case, &name).await;
        assert_eq!(
            held.get("KMSKeyArn").and_then(Value::as_str),
            reported,
            "case {case:?}: expected the stored configuration to report {reported:?}, got {held}"
        );
        // The whole-function read projects the same configuration, so no reader of it sees an
        // empty key where the configuration read sees none.
        let whole = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}"),
            &Value::Null,
        )
        .await;
        let reported_whole = whole.json();
        assert_eq!(
            reported_whole
                .pointer("/Configuration/KMSKeyArn")
                .and_then(Value::as_str),
            reported,
            "case {case:?}: expected GetFunction to report {reported:?}, got {reported_whole}"
        );
    }
}
