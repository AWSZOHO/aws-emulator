// SPDX-License-Identifier: CC0-1.0

//! Every customer-managed RUNTIME call this service serves is a management event of the
//! account, recorded as the call is served.
//!
//! THE RULE: every control-plane call an account's APIs serve is a management event of that
//! account, captured in the one event log of the engine whether or not a trail exists, under
//! the `eventSource` the model declares (`awsService.cloudTrailEventSource`,
//! `lambda.amazonaws.com`) and the `eventName` the serving service publishes for the
//! operation, with `readOnly` taken from the operation's OWN semantics — true exactly for the
//! operations the model declares `@readonly` — and the Region and account the call was served
//! for.
//!
//! The rows span the runtime resource's whole surface rather than the one create that
//! motivates it: the four writes (a create, an update, a delete and a restore) and the two
//! `@readonly` reads (one runtime, and the account's runtimes), each driven through the
//! router so routing, the handler and the recorder are all exercised, and each read back out
//! of the shared log `cloudtrail:LookupEvents` serves from.
//!
//! What it does NOT drive, and why that is enough: the CloudTrail READER itself, which is
//! another service and therefore another crate — `core/router/tests/all/`'s
//! `cloudtrail_lambda_core_management_events` reads this service's records back through
//! `LookupEvents`, over the same event source. The class each operation's calls are recorded
//! with is settled in `crate::service::management_events`'s own table; what this suite adds is
//! that a SERVED runtime call really lands in that log, with the name, source, Region,
//! account and `readOnly` the rule requires.
//!
//! The harness (router, request helpers) is the connector suite's, as every suite of this
//! crate uses it.

use serde_json::{json, Value};
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state::management_event_log;

use crate::network_connector_lifecycle::{call, emulator_with_engine, text, Answer, REGION};

/// The URI prefix every customer-managed runtime operation is bound under.
const PREFIX: &str = "/2026-10-01/runtimes";

/// The `eventSource` of every record below: the `awsService.cloudTrailEventSource` this
/// service's model declares (`smithy_query(query="service_info")`).
const LAMBDA_EVENT_SOURCE: &str = "lambda.amazonaws.com";

/// The account every emulated resource and every record belongs to
/// (`engine::EMULATOR_ACCOUNT_ID`), spelled out so a wrong account in the implementation
/// fails here.
const ACCOUNT: &str = "000000000000";

/// One call of the runtime surface: how it is driven, the `eventName` its record must carry,
/// and whether the model declares the operation `@readonly`.
struct Call {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    event_name: &'static str,
    read_only: bool,
}

/// RULE: each of those calls is recorded once, under its published name, with the modelled
/// `readOnly`, in the Region and account it was served for.
#[tokio::test]
async fn every_runtime_call_is_recorded_as_a_management_event() {
    let (router, engine) = emulator_with_engine();
    let name = "audited.runtime";

    let calls = vec![
        Call {
            case: "the create",
            method: "POST",
            uri: PREFIX.to_string(),
            body: Some(json!({ "Name": name, "Description": "audited" })),
            event_name: "CreateRuntime",
            read_only: false,
        },
        Call {
            case: "the read of one runtime",
            method: "GET",
            uri: format!("{PREFIX}/{name}"),
            body: None,
            event_name: "GetRuntime",
            read_only: true,
        },
        Call {
            case: "the list over the account's runtimes",
            method: "GET",
            uri: PREFIX.to_string(),
            body: None,
            event_name: "ListRuntimes",
            read_only: true,
        },
        Call {
            case: "the update",
            method: "PUT",
            uri: format!("{PREFIX}/{name}"),
            body: Some(json!({ "Description": "audited again" })),
            event_name: "UpdateRuntime",
            read_only: false,
        },
        Call {
            case: "the delete",
            method: "DELETE",
            uri: format!("{PREFIX}/{name}"),
            body: None,
            event_name: "DeleteRuntime",
            read_only: false,
        },
        Call {
            case: "the restore",
            method: "POST",
            uri: format!("{PREFIX}/{name}/restore"),
            body: None,
            event_name: "RestoreRuntime",
            read_only: false,
        },
    ];

    for served in &calls {
        let answer: Answer = call(&router, served.method, &served.uri, served.body.clone()).await;
        assert!(
            answer.status < 300,
            "case {:?}: the call under test must be SERVED before its record is asked for, got \
             {} with {:?}",
            served.case,
            answer.status,
            answer.body
        );
    }

    let log = management_event_log(&*engine).expect("the shared engine holds the account's log");
    let log = log.lock();
    for served in &calls {
        let recorded: Vec<&::service_common::management_events::ManagementEvent> = log
            .iter()
            .filter(|event| event.call.event_name == served.event_name)
            .collect();
        assert_eq!(
            recorded.len(),
            1,
            "case {:?}: expected exactly one record of {}, got {}",
            served.case,
            served.event_name,
            recorded.len()
        );
        let call = &recorded[0].call;
        assert_eq!(
            call.event_source, LAMBDA_EVENT_SOURCE,
            "case {:?}: expected the event source {LAMBDA_EVENT_SOURCE}, got {:?}",
            served.case, call.event_source
        );
        assert_eq!(
            call.read_only, served.read_only,
            "case {:?}: expected readOnly {}, got {}",
            served.case, served.read_only, call.read_only
        );
        assert_eq!(
            call.aws_region, REGION,
            "case {:?}: expected the Region the call was served in ({REGION}), got {:?}",
            served.case, call.aws_region
        );
        assert_eq!(
            call.account_id, ACCOUNT,
            "case {:?}: expected the account the call was served for, got {:?}",
            served.case, call.account_id
        );
    }
}

/// RULE, the other half: a call this service REFUSES as not implemented is no management
/// event, and a refused call that WAS served is recorded with the error it answered — so a
/// reader can tell a refusal from a success without re-making the call.
///
/// The rows are the refusals this fix's own rules produce: a runtime this account does not
/// hold, and a pagination token the service never issued.
#[tokio::test]
async fn a_refused_runtime_call_is_recorded_with_the_error_it_answered() {
    let (router, engine) = emulator_with_engine();

    let rows = [
        (
            "a read of a runtime this account does not hold",
            "GET",
            format!("{PREFIX}/absent.runtime"),
            "GetRuntime",
            "ResourceNotFoundException",
        ),
        (
            "a listing resumed at a token the service never issued",
            "GET",
            format!("{PREFIX}?nextToken=not-a-token"),
            "ListRuntimes",
            "InvalidParameterValueException",
        ),
    ];

    for (case, method, uri, event_name, expected_code) in &rows {
        let answer = call(&router, method, uri, None).await;
        assert!(
            (400..500).contains(&answer.status),
            "case {case:?}: expected a client refusal, got {} with {:?}",
            answer.status,
            answer.body
        );
        let answered = text(&answer.body, "/__type");
        assert!(
            answered.ends_with(expected_code),
            "case {case:?}: expected the error code {expected_code}, got {answered:?}"
        );

        let log = management_event_log(&*engine).expect("the shared engine holds the log");
        let log = log.lock();
        let recorded = log
            .iter()
            .rfind(|event| event.call.event_name == *event_name)
            .unwrap_or_else(|| panic!("case {case:?}: a served call of {event_name} is recorded"));
        let code = recorded.call.error_code.clone().unwrap_or_default();
        assert!(
            code.ends_with(expected_code),
            "case {case:?}: expected the record to carry the error code {expected_code}, got \
             {code:?}"
        );
        assert!(
            recorded
                .call
                .error_message
                .as_deref()
                .is_some_and(|message| !message.is_empty()),
            "case {case:?}: expected the record to carry the sentence the caller was answered \
             with, got {:?}",
            recorded.call.error_message
        );
    }
}
