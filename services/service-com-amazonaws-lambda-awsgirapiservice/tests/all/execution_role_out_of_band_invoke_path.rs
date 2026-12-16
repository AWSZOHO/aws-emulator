// SPDX-License-Identifier: CC0-1.0

//! The WHOLE PATH a create opens when the execution role it names was provisioned OUT OF BAND:
//! a role this emulator's IAM holds no record of, beside a mounted IAM that answers so.
//!
//! RULE: an operation that STORES the execution role a function runs as refuses the write only
//! on what IAM ANSWERED about a role it HOLDS — a stored trust policy that does not let
//! `lambda.amazonaws.com` perform `sts:AssumeRole` on it. A name this account's IAM holds NO
//! role under is not such an answer: an execution role is routinely provisioned outside the
//! client that creates the function, so an absent record is evidence about this emulator's
//! store and not about the role the request named. Such a create is therefore served, and
//! every operation that then addresses the function it created — a synchronous `Invoke` (200
//! carrying the handler's own payload), an `Event` `Invoke` (202 with no payload member), the
//! legacy `InvokeAsync` (202, likewise) and `DeleteFunction` (204, likewise) — is served too,
//! after which the function reads back as absent.
//!
//! What this suite adds to its siblings: `execution_role_provisioned_out_of_band.rs` and
//! `execution_role_refusal_envelope.rs` pin the answer of the WRITE paths over their tables;
//! this one drives the create-then-invoke-then-delete sequence a client actually makes, so a
//! resolution that served the create while some later step still resolved the function against
//! IAM would fail here and pass there.
//!
//! The rows differ along what the rule generalises over — the form of the ARN naming a role no
//! record is held for: at the account root, under a one-segment path, under a nested path,
//! over every character class a role name admits, in another partition, and of ANOTHER account
//! (the case nothing is known about for a second reason). The negative control is the one
//! answer that IS a refusal: a role this account's IAM HOLDS whose trust policy names another
//! service, created through IAM's own `CreateRole`, which must refuse the create and leave
//! nothing behind.
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts them,
//! so every row's role is resolved against the records IAM itself holds — which, for the rows
//! above, is no record at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{given_role, router_with_iam, trust};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, send, zip_file, Answer, ACCOUNT,
};
use crate::synchronous_invoke_run::package;

/// A principal that is not this service, so the role the control row names withholds the
/// assume this service makes.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error that refusal is answered as, and the status the model pins on it.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;

/// The header `Invoke$InvocationType` is bound to
/// (`smithy_query(query="operation", operation="Invoke")`).
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The runtime and handler every row's package is created with.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The handler every row runs: it answers the event's own `say` value, so the payload a
/// synchronous invoke reports is this row's input rather than a constant.
const SOURCE: &str = "def lambda_handler(event, context):\n    \
                      return {'statusCode': 200, 'body': event['say']}\n";

/// One row: the ARN form a create names, and what the row says it is.
struct Row {
    case: &'static str,
    role_arn: String,
    /// What this row's invocations send, which is what the handler must answer back.
    say: &'static str,
}

/// The table: the forms of an ARN naming a role this emulator's IAM holds no record of.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role of this account at the account root, held nowhere",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/invoke-path-out-of-band"),
            say: "root",
        },
        Row {
            case: "a role under the path a console-created execution role is filed at",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/service-role/invoke-path-out-of-band"),
            say: "service-role",
        },
        Row {
            case: "a role under a nested path",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/team/platform/invoke-path-out-of-band"),
            say: "nested",
        },
        Row {
            // Every character class the model's `RoleArn` pattern admits in a role name
            // (`smithy_query(query="shape", shape="RoleArn")`).
            case: "a role name holding every admitted character class",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/a_b-1+2=3,4.5@6"),
            say: "punctuated",
        },
        Row {
            case: "a role of this account in another partition",
            role_arn: format!("arn:aws-us-gov:iam::{ACCOUNT}:role/invoke-path-out-of-band"),
            say: "partition",
        },
        Row {
            case: "another account's role, which this emulator's IAM is not the one to ask about",
            role_arn: "arn:aws:iam::123456789012:role/remote-exec".to_string(),
            say: "cross-account",
        },
    ]
}

/// The create body a row makes: a package whose handler runs, so each invocation below answers
/// what the run produced.
fn create_body(name: &str, role_arn: &str) -> Value {
    json!({
        "FunctionName": name,
        "Role": role_arn,
        "Runtime": RUNTIME,
        "Handler": HANDLER,
        "Timeout": 5,
        "Code": { "ZipFile": zip_file(&package(SOURCE)) },
    })
}

/// `GetFunctionConfiguration` on `name`.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// One invocation of `name`, carrying `event`, under the invocation type `headers` state.
async fn invoke(
    router: &MultiServiceRouter,
    name: &str,
    event: &Value,
    headers: &[(&str, String)],
) -> Answer {
    send(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        headers,
    )
    .await
}

/// Assert that `answer` carries no body member at all: an accepted asynchronous invocation
/// answers the acceptance and nothing of the run.
fn assert_no_body_members(case: &str, answer: &Answer) {
    let text = String::from_utf8_lossy(&answer.body).to_string();
    let members = if answer.body.is_empty() {
        0
    } else {
        serde_json::from_slice::<Value>(&answer.body)
            .ok()
            .and_then(|document| document.as_object().map(serde_json::Map::len))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an empty payload, got {text}");
            })
    };
    assert_eq!(
        members, 0,
        "case {case:?}: expected a payload carrying no members, got {text}"
    );
}

/// RULE (above): every row's create is served, and the function it created serves the
/// synchronous invoke, both asynchronous entry points and the teardown delete, after which it
/// is gone.
#[tokio::test]
async fn a_function_created_under_an_out_of_band_role_serves_its_whole_path() {
    let (router, engine) = router_with_iam();

    for (index, row) in rows().iter().enumerate() {
        let name = format!("invoke-path-out-of-band-{index}");
        let created = create_function(&router, &create_body(&name, &row.role_arn)).await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: expected 201 from CreateFunction, got {} {}",
            row.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let stored = created.string("Role");
        assert_eq!(
            stored.as_deref(),
            Some(row.role_arn.as_str()),
            "case {:?}: expected the function to run as the role the request named, got \
             {stored:?}",
            row.case
        );

        // "When you create a function, Lambda provisions an instance of the function": the
        // clock-owed `Pending` -> `Active` move is brought forward rather than waited out.
        make_activation_due(&engine);

        // Synchronous: the answer is what the run produced for THIS row's event.
        let event = json!({ "say": row.say });
        let synchronous = invoke(
            &router,
            &name,
            &event,
            &[(INVOCATION_TYPE_HEADER, "RequestResponse".to_string())],
        )
        .await;
        assert_eq!(
            synchronous.status,
            200,
            "case {:?}: expected 200 from a synchronous Invoke, got {} {}",
            row.case,
            synchronous.status,
            String::from_utf8_lossy(&synchronous.body)
        );
        let answered: Value = serde_json::from_slice(&synchronous.body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: expected a JSON payload ({error}), got {}",
                row.case,
                String::from_utf8_lossy(&synchronous.body)
            )
        });
        assert_eq!(
            answered,
            json!({ "statusCode": 200, "body": row.say }),
            "case {:?}: expected the handler's own document, got {answered}",
            row.case
        );

        // Asynchronous: accepted, with no payload at all.
        let queued = invoke(
            &router,
            &name,
            &event,
            &[(INVOCATION_TYPE_HEADER, "Event".to_string())],
        )
        .await;
        assert_eq!(
            queued.status,
            202,
            "case {:?}: expected 202 from an Event Invoke, got {} {}",
            row.case,
            queued.status,
            String::from_utf8_lossy(&queued.body)
        );
        assert_no_body_members(row.case, &queued);

        // The legacy invoke-async route: accepted, likewise.
        let legacy = send(
            &router,
            "POST",
            &format!("/2014-11-13/functions/{name}/invoke-async"),
            "application/json",
            serde_json::to_vec(&event).expect("the event serializes"),
            &[],
        )
        .await;
        assert_eq!(
            legacy.status,
            202,
            "case {:?}: expected 202 from InvokeAsync, got {} {}",
            row.case,
            legacy.status,
            String::from_utf8_lossy(&legacy.body)
        );
        assert_no_body_members(row.case, &legacy);

        // Teardown: the delete of an existing function answers no content, and the function is
        // then absent.
        let deleted = json_call(
            &router,
            "DELETE",
            &format!("/2015-03-31/functions/{name}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            deleted.status,
            204,
            "case {:?}: expected 204 from DeleteFunction, got {} {}",
            row.case,
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );
        assert_no_body_members(row.case, &deleted);
        let gone = read_configuration(&router, &name).await;
        assert_eq!(
            gone.status,
            404,
            "case {:?}: expected the deleted function to read back as absent, got {} {}",
            row.case,
            gone.status,
            String::from_utf8_lossy(&gone.body)
        );
    }
}

/// RULE (the negative control): the one answer that IS a refusal still refuses the very same
/// create — a role this account's IAM HOLDS whose trust policy names another service — and
/// leaves no function to invoke or delete.
#[tokio::test]
async fn a_held_role_that_withholds_this_service_refuses_the_same_create() {
    let (router, _engine) = router_with_iam();
    let withholding = given_role(
        &router,
        "a held role whose trust policy names another service",
        "invoke-path-withholding",
        &trust("Allow", OTHER_PRINCIPAL),
    )
    .await;

    let name = "invoke-path-withheld";
    let refused = create_function(&router, &create_body(name, &withholding)).await;
    let body = String::from_utf8_lossy(&refused.body).to_string();
    assert_eq!(
        refused.status, REFUSAL_STATUS,
        "case \"a held role withholding this service\": expected HTTP {REFUSAL_STATUS}, got {} \
         {body}",
        refused.status
    );
    let code = refused.error_code();
    assert_eq!(
        code, INVALID_PARAMETER,
        "case \"a held role withholding this service\": expected the error code \
         {INVALID_PARAMETER:?}, got {code:?}: {body}"
    );
    let message = refused.string("message").or_else(|| refused.string("Message"));
    assert_eq!(
        message.as_deref(),
        Some(NOT_ASSUMABLE),
        "case \"a held role withholding this service\": expected {NOT_ASSUMABLE:?}, got \
         {message:?}"
    );

    let gone = read_configuration(&router, name).await;
    assert_eq!(
        gone.status,
        404,
        "case \"a held role withholding this service\": a refused create must leave no function \
         behind, got {} {}",
        gone.status,
        String::from_utf8_lossy(&gone.body)
    );

    // And nothing to invoke: the function the refused create would have made is not there.
    let invoked = invoke(
        &router,
        name,
        &json!({ "say": "withheld" }),
        &[(INVOCATION_TYPE_HEADER, "RequestResponse".to_string())],
    )
    .await;
    assert_eq!(
        invoked.status,
        404,
        "case \"a held role withholding this service\": expected the invoke of a function that \
         was never created to be refused, got {} {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
}
