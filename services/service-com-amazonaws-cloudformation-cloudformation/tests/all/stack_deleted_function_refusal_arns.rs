// SPDX-License-Identifier: CC0-1.0

//! What AWS Lambda answers for a function a stack's DELETION removed, read back through that
//! service's own wire once the stack reports `DELETE_COMPLETE`.
//!
//! RULE: a stack deletion removes the resources it provisioned from the services that OWN
//! them, so AWS Lambda holds no record of the function the template declared and refuses every
//! call naming it with the modelled `ResourceNotFoundException` (httpError 404,
//! `smithy_query(query="operation", operation="Invoke")`) worded `Function not found: `
//! followed by the ARN THAT CALL names in the endpoint's Region — and which ARN that is
//! depends on what the call does with the function:
//!
//! * a SYNCHRONOUS `Invoke` resolves a version to run for its caller — `Qualifier`
//!   "specif[ies] a version or alias to invoke a published version of the function" and an
//!   invocation naming none runs the unpublished version, which such an invocation reports back
//!   as its `ExecutedVersion` — so its ARN always CARRIES a qualifier: the one the request
//!   named, and `$LATEST` where it named none;
//! * every call that merely LOOKS the function up (`GetFunction`, `GetFunctionConfiguration`),
//!   and an asynchronous invocation, which is queued and handed on rather than run for the
//!   caller, names the ARN the request ADDRESSED: the qualifier the request named, and no
//!   qualifier at all where it named none.
//!
//! Why it matters: a deploy pipeline tears a stack down and then asserts the estate is gone.
//! Because the status and the error code are the same on both sides of that distinction, a
//! refusal that names the wrong resource identity is silent until the message is compared — and
//! a client re-deriving which version it invoked from the refusal reads an identity AWS never
//! reports for that call.
//!
//! The rows differ along what the rule generalises over: WHICH call is made (the two invocation
//! types and the two reads), which qualifier is named (none, the unpublished version named
//! explicitly, a published version the function really had, a version it never had, the alias
//! it carried, an alias it never carried), where that qualifier travels (the `Qualifier` query
//! parameter and the `name:qualifier` form of `FunctionName`), and the documented `FunctionName`
//! form the request addresses the function by (bare name, full ARN, partial ARN, the
//! `function:` prefix form). Two controls keep the table honest: while the stack holds the
//! function, Lambda's own read reports it and none of these calls is refused as not found; and
//! the qualifiers a row names were really there to be removed, because this suite publishes the
//! version and creates the alias through Lambda's own wire before the stack is deleted.
//!
//! Nothing here sleeps for a span the emulator owes: every wait is a poll for the CONDITION
//! under a generous bound, and no case asserts how long anything took.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::hotswapped_function_code::lambda;
use crate::implicit_log_group_collision::refusal;
use crate::stack_declared_function_identity::{trust_policy, STATE_ACTIVE};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, describe_stack, form_encode, member,
    router_with_engine, xml_text, ACCOUNT_ID, REGION,
};

/// The stack this suite deploys and then deletes, and the logical ids its template declares.
const STACK: &str = "deleted-function-refusals";
const FUNCTION_LOGICAL_ID: &str = "Worker";
const ROLE_LOGICAL_ID: &str = "WorkerRole";

/// The `FunctionName` the declaration states, so the ARN every refusal below is expected to
/// name is the one built from a name the template fixes rather than one the stack minted.
const FUNCTION: &str = "deleted-stack-worker";

/// The runtime and handler the function is declared with, and the inline source it carries —
/// a Python handler of `index.handler` is `index.py`.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";
const SOURCE: &str = "def handler(event, context):\n    return {'ok': True}\n";

/// The version this suite publishes through Lambda's own wire before the stack is deleted, and
/// the alias it then points at it: qualifiers that really resolved while the function was held.
const PUBLISHED_VERSION: &str = "1";
const ALIAS: &str = "live";

/// A version the function never had and an alias it never carried, so a row names a qualifier
/// that resolved to nothing even before the deletion.
const ABSENT_VERSION: &str = "7";
const ABSENT_ALIAS: &str = "never-pointed";

/// The unpublished version's own label, which a synchronous invocation naming no qualifier
/// resolves to. Source: the `Qualifier` member's documentation on `Invoke` and the
/// `ExecutedVersion` such an invocation reports.
const LATEST: &str = "$LATEST";

/// The two terminal stack statuses this suite drives the stack through.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The refusal AWS Lambda answers for a function it holds no record of: the error code the
/// model declares, the HTTP status it carries, and the fixed text of its message — whose one
/// variable part is the ARN the call names.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_PREFIX: &str = "Function not found: ";

/// How often a poll looks again, and how many times it looks: 400 looks 25 ms apart is ten
/// seconds of looking past an instant the emulator has already been told is due, which is
/// generous on a loaded host while still noticing the settled status as soon as it holds.
const LOOK_AGAIN: Duration = Duration::from_millis(25);
const LOOKS: usize = 400;

/// The template: the execution role AWS Lambda assumes, and the function declared with it.
fn template() -> String {
    json!({
        "Resources": {
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {"AssumeRolePolicyDocument": trust_policy()},
            },
            FUNCTION_LOGICAL_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Role": {"Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"]},
                    "Code": {"ZipFile": SOURCE},
                },
            },
        },
    })
    .to_string()
}

/// The unqualified ARN of the declared function in this endpoint's Region, as every ARN this
/// emulator emits spells one.
fn function_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:{FUNCTION}")
}

/// What one call of the table DOES with the function it names, which is what decides whether
/// the refusal names the version the call resolved or the identifier it addressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Called {
    /// `Invoke` with no invocation type, and with `RequestResponse` — the type that RUNS the
    /// function for its caller.
    Synchronously,
    /// `Invoke` with `Event`: queued and handed on, so no version is resolved for the caller.
    Asynchronously,
    /// `GetFunction`: a lookup of the function.
    LookedUp,
    /// `GetFunctionConfiguration`: the other lookup of the same resource.
    Configured,
}

/// One row: the call made, how it addresses the function, where its qualifier travels, and the
/// qualifier the ARN in the refusal must carry.
struct Row {
    case: &'static str,
    called: Called,
    /// The `FunctionName` path label.
    reference: String,
    /// The `Qualifier` query parameter the request carries, if any.
    qualifier: Option<&'static str>,
    /// The qualifier the refused ARN must carry, and `None` for a refusal that names the
    /// unqualified ARN.
    names: Option<&'static str>,
    /// Whether this row's call resolved something while the stack still held the function, so
    /// the control taken before the deletion covers it.
    resolved_before_the_delete: bool,
}

fn rows() -> Vec<Row> {
    vec![
        // The synchronous invocation: the ARN always carries the version it resolved.
        Row {
            case: "a synchronous invocation of the bare name with no qualifier",
            called: Called::Synchronously,
            reference: FUNCTION.to_string(),
            qualifier: None,
            names: Some(LATEST),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation naming the unpublished version in Qualifier",
            called: Called::Synchronously,
            reference: FUNCTION.to_string(),
            qualifier: Some(LATEST),
            names: Some(LATEST),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation of the published version, in Qualifier",
            called: Called::Synchronously,
            reference: FUNCTION.to_string(),
            qualifier: Some(PUBLISHED_VERSION),
            names: Some(PUBLISHED_VERSION),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation of the published version, inside the FunctionName",
            called: Called::Synchronously,
            reference: format!("{FUNCTION}:{PUBLISHED_VERSION}"),
            qualifier: None,
            names: Some(PUBLISHED_VERSION),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation of the alias the function carried",
            called: Called::Synchronously,
            reference: FUNCTION.to_string(),
            qualifier: Some(ALIAS),
            names: Some(ALIAS),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation of a version the function never had",
            called: Called::Synchronously,
            reference: format!("{FUNCTION}:{ABSENT_VERSION}"),
            qualifier: None,
            names: Some(ABSENT_VERSION),
            resolved_before_the_delete: false,
        },
        Row {
            case: "a synchronous invocation of an alias the function never carried",
            called: Called::Synchronously,
            reference: FUNCTION.to_string(),
            qualifier: Some(ABSENT_ALIAS),
            names: Some(ABSENT_ALIAS),
            resolved_before_the_delete: false,
        },
        Row {
            case: "a synchronous invocation addressed by the full function ARN, no qualifier",
            called: Called::Synchronously,
            reference: function_arn(),
            qualifier: None,
            names: Some(LATEST),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation addressed by the partial ARN, qualified in Qualifier",
            called: Called::Synchronously,
            reference: format!("{ACCOUNT_ID}:function:{FUNCTION}"),
            qualifier: Some(PUBLISHED_VERSION),
            names: Some(PUBLISHED_VERSION),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a synchronous invocation addressed by the function: prefix form",
            called: Called::Synchronously,
            reference: format!("function:{FUNCTION}"),
            qualifier: None,
            names: Some(LATEST),
            resolved_before_the_delete: true,
        },
        // The asynchronous invocation: nothing is resolved for the caller, so the ARN is the
        // one the request addressed.
        Row {
            case: "an asynchronous invocation of the bare name with no qualifier",
            called: Called::Asynchronously,
            reference: FUNCTION.to_string(),
            qualifier: None,
            names: None,
            resolved_before_the_delete: true,
        },
        Row {
            case: "an asynchronous invocation of the published version, in Qualifier",
            called: Called::Asynchronously,
            reference: FUNCTION.to_string(),
            qualifier: Some(PUBLISHED_VERSION),
            names: Some(PUBLISHED_VERSION),
            resolved_before_the_delete: true,
        },
        Row {
            case: "an asynchronous invocation of the alias, inside the FunctionName",
            called: Called::Asynchronously,
            reference: format!("{FUNCTION}:{ALIAS}"),
            qualifier: None,
            names: Some(ALIAS),
            resolved_before_the_delete: true,
        },
        // The lookups: the same reading of what the request addressed.
        Row {
            case: "a lookup of the bare name with no qualifier",
            called: Called::LookedUp,
            reference: FUNCTION.to_string(),
            qualifier: None,
            names: None,
            resolved_before_the_delete: true,
        },
        Row {
            case: "a lookup of the published version, in Qualifier",
            called: Called::LookedUp,
            reference: FUNCTION.to_string(),
            qualifier: Some(PUBLISHED_VERSION),
            names: Some(PUBLISHED_VERSION),
            resolved_before_the_delete: true,
        },
        Row {
            case: "a lookup addressed by the full function ARN, no qualifier",
            called: Called::LookedUp,
            reference: function_arn(),
            qualifier: None,
            names: None,
            resolved_before_the_delete: true,
        },
        Row {
            case: "a configuration read of the bare name with no qualifier",
            called: Called::Configured,
            reference: FUNCTION.to_string(),
            qualifier: None,
            names: None,
            resolved_before_the_delete: true,
        },
        Row {
            case: "a configuration read of the alias the function carried, in Qualifier",
            called: Called::Configured,
            reference: FUNCTION.to_string(),
            qualifier: Some(ALIAS),
            names: Some(ALIAS),
            resolved_before_the_delete: true,
        },
    ]
}

/// The URI one row's call is bound to: the operation's path with the `FunctionName` label
/// percent-encoded the way a non-greedy `@httpLabel` is sent, and the `Qualifier` query
/// parameter where the row names one there.
fn uri_of(row: &Row) -> String {
    let base = format!("/2015-03-31/functions/{}", form_encode(&row.reference));
    let path = match row.called {
        Called::Synchronously | Called::Asynchronously => format!("{base}/invocations"),
        Called::LookedUp => base,
        Called::Configured => format!("{base}/configuration"),
    };
    match row.qualifier {
        Some(qualifier) => format!("{path}?Qualifier={qualifier}"),
        None => path,
    }
}

/// Make one row's call and answer the HTTP status with the error code and message its body
/// carried (both empty on an answer that is no refusal).
async fn answered(router: &MultiServiceRouter, row: &Row) -> (u16, String, String) {
    let (method, body, headers): (&str, &[u8], &[(&str, &str)]) = match row.called {
        Called::Synchronously => (
            "POST",
            b"{}",
            &[("x-amz-invocation-type", "RequestResponse")],
        ),
        Called::Asynchronously => ("POST", b"{}", &[("x-amz-invocation-type", "Event")]),
        Called::LookedUp | Called::Configured => ("GET", b"", &[]),
    };
    let answer = lambda(router, method, &uri_of(row), body, headers).await;
    let (code, message) = refusal(&answer.body);
    (answer.status, code, message)
}

/// Read the stack until the operation in flight on it is no longer in progress, pulling the
/// instant each transition is owed at into the past first: what is waited for is the CONDITION,
/// and the emulator's own settling is what produces it.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
) -> String {
    for _ in 0..LOOKS {
        settle_the_store(router, engine).await;
        let (code, body) = describe_stack(router, stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks({stack:?}) must answer 200, got {code} {body}"
        );
        if !xml_text(&body, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS")
        {
            return body;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: {stack:?} never reported a settled status")
}

/// Poll AWS Lambda's own read of the function until it reports the state it takes calls in.
///
/// "During this time, you can't invoke or modify the function" (`CreateFunction`): a freshly
/// created function settles into `Active` at an instant Lambda records, so the write below
/// waits for that CONDITION rather than for a span.
async fn wait_until_active(router: &MultiServiceRouter, case: &str) {
    for _ in 0..LOOKS {
        let answer = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            b"",
            &[],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected AWS Lambda to hold {FUNCTION:?}, got {} with {}",
            answer.status, answer.body
        );
        if answer.body.get("State").and_then(Value::as_str) == Some(STATE_ACTIVE) {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: {FUNCTION:?} never reported {STATE_ACTIVE}")
}

/// RULE: the function a stack's deletion removed is refused by AWS Lambda with the ARN the
/// CALL names — the version a synchronous invocation resolved, and the identifier every other
/// call addressed.
#[tokio::test]
async fn a_function_a_stack_delete_removed_is_refused_with_the_arn_each_call_names() {
    let case = "a declared function and its execution role removed by DeleteStack";
    let (router, engine) = router_with_engine();

    let (code, body) = create_stack(&router, STACK, &template(), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} {body}"
    );
    let stack_id = xml_text(&body, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: the create published no StackId in {body}"));
    let described = settled(&router, &engine, case, &stack_id).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the stack to deploy, got {described}"
    );

    // The qualifiers the table names were really there to be removed: the version is published
    // and the alias created through AWS Lambda's own wire, on the function the stack
    // provisioned, once that function reports the state such a write is served in.
    wait_until_active(&router, case).await;
    let published = lambda(
        &router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/versions"),
        b"{}",
        &[],
    )
    .await;
    assert_eq!(
        published.status, 201,
        "case {case:?}: PublishVersion({FUNCTION:?}) must succeed, got {} with {}",
        published.status, published.body
    );
    assert_eq!(
        published.body.get("Version").and_then(Value::as_str),
        Some(PUBLISHED_VERSION),
        "case {case:?}: expected the first published version, got {}",
        published.body
    );
    let aliased = lambda(
        &router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/aliases"),
        json!({"Name": ALIAS, "FunctionVersion": PUBLISHED_VERSION})
            .to_string()
            .as_bytes(),
        &[],
    )
    .await;
    assert_eq!(
        aliased.status, 201,
        "case {case:?}: CreateAlias({ALIAS:?}) must succeed, got {} with {}",
        aliased.status, aliased.body
    );

    // The CONTROL taken while the stack holds the function: none of the calls whose qualifier
    // resolves is refused as not found, so no row below passes against a service that refuses
    // every call.
    for row in rows().iter().filter(|row| row.resolved_before_the_delete) {
        let (status, code, message) = answered(&router, row).await;
        assert_ne!(
            code, RESOURCE_NOT_FOUND,
            "case {:?}: the held function must not be refused as not found, got {status} \
             {code} {message:?}",
            row.case
        );
    }

    let (code, body) = call(&router, "DeleteStack", &[member("StackName", &stack_id)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack must be accepted, got {code} {body}"
    );
    let described = settled(&router, &engine, case, &stack_id).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(DELETE_COMPLETE),
        "case {case:?}: expected the deletion to remove what the stack held, got {described}"
    );

    for row in rows() {
        let expected = match row.names {
            Some(qualifier) => format!("{NOT_FOUND_PREFIX}{}:{qualifier}", function_arn()),
            None => format!("{NOT_FOUND_PREFIX}{}", function_arn()),
        };
        let (status, code, message) = answered(&router, &row).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {:?}: expected the modelled {NOT_FOUND_STATUS}, got {status} {code} \
             {message:?}",
            row.case
        );
        assert_eq!(
            code, RESOURCE_NOT_FOUND,
            "case {:?}: expected {RESOURCE_NOT_FOUND}, got {code} {message:?}",
            row.case
        );
        assert_eq!(
            message, expected,
            "case {:?}: expected {expected:?}, got {message:?}",
            row.case
        );
    }
}
