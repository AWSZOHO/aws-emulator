// SPDX-License-Identifier: CC0-1.0

//! WHICH RESOURCE a universal target's invocation is authorized over when the request
//! addresses a function AT a version or an alias: end to end over the real
//! `MultiServiceRouter`, with Lambda, Amazon SQS and IAM mounted beside EventBridge
//! Scheduler on ONE engine, so the decision is asserted where a client observes it — in
//! the invocation Lambda holds and in the message the schedule's dead-letter queue does.
//!
//! RULE: at each occurrence EventBridge Scheduler makes the call its universal
//! `Target$Arn` names under `Target$RoleArn`, and that call is subject to the IAM action
//! the invoked operation publishes over the resource its REQUEST names. AWS Lambda's
//! `Invoke` names "the Lambda function, version, or alias": the qualifier may be appended
//! to any form of `FunctionName` ("you can append a version number or alias to any of the
//! formats") or stated in the request's own `Qualifier` member ("specify a version or
//! alias to invoke a published version of the function"), and either way the resource
//! `lambda:InvokeFunction` is taken on is the version or the alias the request addressed —
//! so an execution role scoped to one alias admits exactly the invocations that address
//! that alias, and every other invocation of the same function is withheld and reported to
//! `Target$DeadLetterConfig$Arn`.
//!
//! The rows span what the rule generalises over: WHERE the request writes the qualifier
//! (the request's own member, appended to the function's ARN, appended to its bare name,
//! nowhere at all), the kind of qualifier (the granted alias, and the published version
//! behind it — a resource of its own, which a grant on the alias does not cover), and the
//! form the function is named by.
//!
//! Nothing here waits for a fixed span: each wait watches for the CONDITION it expects
//! until a generous deadline.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::dead_letter_delivery::{body_document, messages_once, PATIENCE};
use crate::per_schedule_target_input::{
    emulator_with_lambda, given_function, invoked_payloads, invoked_payloads_once, lambda,
    FUNCTIONS_URI, INVOKE_FUNCTION,
};
use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, given_queue, scheduler, seconds_from_now,
    POLL_INTERVAL, REGION,
};
use crate::wire_harness::account_id;

/// The universal target every row names: AWS Lambda's `Invoke`, under the SDK service id
/// and that SDK's own lowerCamelCase name for the operation.
const INVOKE_TARGET: &str = "arn:aws:scheduler:::aws-sdk:lambda:invoke";

/// The `InvocationType` every row's request names, so each admitted call is one Lambda
/// QUEUES and holds for the function.
const EVENT_INVOCATION: &str = "Event";

/// The IAM action the write of a dead-letter report is authorized by.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The error code AWS's authorization layer answers a withheld Lambda call with, in the
/// modern form that service's front door spells it in.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The alias the execution role is scoped to.
const ALIAS: &str = "blue";

/// How far ahead of the clock every schedule below states its one occurrence.
const OCCURRENCE_IN: u64 = 6;

/// The function the rows invoke.
const FUNCTION: &str = "alias-scoped-invokee";

/// WHERE a row's request writes the qualifier it addresses the function at.
#[derive(Debug, Clone)]
enum Qualified {
    /// Appended to the function's own ARN.
    OnTheArn(String),
    /// Appended to its bare name.
    OnTheName(String),
    /// Stated in the request's own `Qualifier` member, beside the function's ARN.
    InTheMember(String),
    /// Nowhere: the request addresses the function itself.
    Nowhere,
}

/// One row: where the qualifier is written, and whether the alias-scoped role admits the
/// call it addresses.
struct Row {
    case: &'static str,
    qualified: Qualified,
    /// The resource the access request is over, as a refusal of it names one — `None` for
    /// a call the role admits.
    withheld_on: Option<String>,
}

/// The ARN Lambda holds the function under, which is the resource an unqualified
/// invocation of it is authorized over.
fn function_arn() -> String {
    format!(
        "arn:aws:lambda:{REGION}:{}:function:{FUNCTION}",
        account_id()
    )
}

/// The rows, built here because each names the account's own function ARN.
fn rows(published: &str) -> Vec<Row> {
    let function = function_arn();
    vec![
        Row {
            // The recorded case: the alias stated in the request's own member.
            case: "the alias stated in the request's own qualifier member",
            qualified: Qualified::InTheMember(ALIAS.to_string()),
            withheld_on: None,
        },
        Row {
            case: "the same alias appended to the function's ARN",
            qualified: Qualified::OnTheArn(ALIAS.to_string()),
            withheld_on: None,
        },
        Row {
            case: "the same alias appended to the function's bare name",
            qualified: Qualified::OnTheName(ALIAS.to_string()),
            withheld_on: None,
        },
        Row {
            // A published version is a resource of its own, so a grant written for the
            // alias over it does not authorize addressing the version directly.
            case: "the published version the alias points at, stated in the member",
            qualified: Qualified::InTheMember(published.to_string()),
            withheld_on: Some(format!("{function}:{published}")),
        },
        Row {
            case: "the function itself, which the role is not scoped to",
            qualified: Qualified::Nowhere,
            withheld_on: Some(function),
        },
    ]
}

impl Row {
    /// `Target$Input`: the request the occurrence makes of the invoked operation, with
    /// this row's own payload so the invocation it queued is told from the others'.
    fn input(&self, payload: &str) -> String {
        let function = function_arn();
        let mut request = json!({
            "InvocationType": EVENT_INVOCATION,
            "Payload": payload,
        });
        let members = request.as_object_mut().expect("the request is an object");
        match &self.qualified {
            Qualified::OnTheArn(qualifier) => {
                members.insert(
                    "FunctionName".to_string(),
                    json!(format!("{function}:{qualifier}")),
                );
            }
            Qualified::OnTheName(qualifier) => {
                members.insert(
                    "FunctionName".to_string(),
                    json!(format!("{FUNCTION}:{qualifier}")),
                );
            }
            Qualified::InTheMember(qualifier) => {
                members.insert("FunctionName".to_string(), json!(function));
                members.insert("Qualifier".to_string(), json!(qualifier));
            }
            Qualified::Nowhere => {
                members.insert("FunctionName".to_string(), json!(function));
            }
        }
        request.to_string()
    }
}

/// Publish a version of `FUNCTION` and put the alias over it, and answer the version
/// number Lambda minted — the version an invocation of the alias resolves to.
async fn given_published_alias(router: &MultiServiceRouter, case: &str) -> String {
    let (status, published) = lambda(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/versions"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: PublishVersion answered {status} {published}"
    );
    let version = published["Version"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Version in {published}"))
        .to_string();
    let (status, alias) = lambda(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/aliases"),
        Some(json!({ "Name": ALIAS, "FunctionVersion": version })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateAlias answered {status} {alias}"
    );
    version
}

/// The QUALIFIER Lambda holds each queued invocation of `FUNCTION` against, keyed by the
/// payload that invocation carried — which is what tells WHICH version or alias of the
/// function the admitted call addressed.
fn invoked_qualifiers(engine: &Arc<engine::InMemoryEngine>) -> BTreeMap<String, String> {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let store = state.lock();
    let mut held: BTreeMap<String, String> = BTreeMap::new();
    if let Some(record) = store.functions.get(FUNCTION) {
        for entry in &record.async_invocations {
            held.insert(
                String::from_utf8_lossy(&entry.payload).to_string(),
                entry.version.clone(),
            );
        }
    }
    held
}

/// Every row: the alias-scoped execution role admits exactly the invocations that address
/// that alias — whichever place the request wrote the qualifier in — and every other
/// invocation of the same function is withheld and reported to the dead-letter queue,
/// naming the resource the request addressed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_alias_scoped_role_admits_the_invocations_that_address_that_alias() {
    let suite = "a universal invocation addressed at an alias";
    let (emulator, engine) = emulator_with_lambda();
    given_function(&emulator, suite, FUNCTION).await;
    let published = given_published_alias(&emulator, suite).await;
    let alias_arn = format!("{}:{ALIAS}", function_arn());
    let (dead_letter_url, dead_letter_arn) =
        given_queue(&emulator, suite, "alias-scoped-dlq").await;
    // The role may invoke the ALIAS and nothing else of the function, and may always write
    // the report of a withheld call.
    let role = given_execution_role_granting(
        &emulator,
        suite,
        "alias-scoped-role",
        &[
            (INVOKE_FUNCTION, alias_arn.as_str()),
            (SEND_MESSAGE, dead_letter_arn.as_str()),
        ],
    )
    .await;

    let occurrence = seconds_from_now(OCCURRENCE_IN);
    let rows = rows(&published);
    let mut written: Vec<(&Row, String, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let payload = json!({ "row": index }).to_string();
        let input = row.input(&payload);
        let name = format!("alias-scoped-{index}");
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(json!({
                "ScheduleExpression": format!("at({})", at_expression_body(occurrence)),
                "ScheduleExpressionTimezone": "UTC",
                "FlexibleTimeWindow": { "Mode": "OFF" },
                "State": "ENABLED",
                "Target": {
                    "Arn": INVOKE_TARGET,
                    "RoleArn": role,
                    "Input": input,
                    // A withheld call is the invocation's last attempt whatever the policy
                    // admits; the policy is stated so the report is of one that retried
                    // nothing.
                    "RetryPolicy": { "MaximumRetryAttempts": 0 },
                    "DeadLetterConfig": { "Arn": dead_letter_arn },
                },
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateSchedule answered {status} {created}",
            row.case
        );
        let schedule_arn = created["ScheduleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ScheduleArn in {created}", row.case))
            .to_string();
        written.push((row, payload, input, schedule_arn));
    }

    // The invocations Lambda holds are exactly the admitted rows' payloads.
    let admitted: BTreeSet<String> = written
        .iter()
        .filter(|(row, ..)| row.withheld_on.is_none())
        .map(|(_, payload, ..)| payload.clone())
        .collect();
    let held = invoked_payloads_once(&engine, FUNCTION, admitted.len()).await;
    assert_eq!(
        held, admitted,
        "case {suite:?}: expected exactly the admitted rows' invocations, got {held:?}"
    );

    // Each admitted invocation is held against the ALIAS it addressed, whichever place
    // the request wrote the qualifier in — the one resource the role is scoped to.
    let qualifiers = invoked_qualifiers(&engine);
    for (row, payload, ..) in written.iter().filter(|(row, ..)| row.withheld_on.is_none()) {
        assert_eq!(
            qualifiers.get(payload).map(String::as_str),
            Some(ALIAS),
            "case {:?}: expected the invocation to be held against the alias it addressed, \
             got {qualifiers:?}",
            row.case
        );
    }

    // Every withheld row is reported to the dead-letter queue, naming the resource its own
    // request addressed and carrying its own schedule's ARN.
    let withheld: Vec<&(&Row, String, String, String)> = written
        .iter()
        .filter(|(row, ..)| row.withheld_on.is_some())
        .collect();
    let reported = messages_once(&emulator, &dead_letter_url, withheld.len(), PATIENCE).await;
    assert_eq!(
        reported.len(),
        withheld.len(),
        "case {suite:?}: expected one report per withheld call, got {reported:?}"
    );
    for (row, _, input, schedule_arn) in withheld {
        let expected: serde_json::Value =
            serde_json::from_str(input).expect("the row's Input is JSON");
        let message = reported
            .iter()
            .find(|message| body_document(message) == expected)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no report carrying the request {expected}, got {reported:?}",
                    row.case
                )
            });
        let attribute = |name: &str| {
            message["MessageAttributes"][name]["StringValue"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(
            attribute("ERROR_CODE"),
            ACCESS_DENIED,
            "case {:?}: expected the withheld call's own refusal code, got {message}",
            row.case
        );
        assert_eq!(
            &attribute("SCHEDULE_ARN"),
            schedule_arn,
            "case {:?}: expected the report to name its own schedule, got {message}",
            row.case
        );
        let resource = row.withheld_on.clone().unwrap_or_default();
        let detail = attribute("ERROR_MESSAGE");
        let role_name = role.rsplit('/').next().unwrap_or_default();
        let session = format!("User: arn:aws:sts::{}:assumed-role/{role_name}/", account_id());
        let sentence = format!(
            " is not authorized to perform: {INVOKE_FUNCTION} on resource: {resource} because \
             no identity-based policy allows the {INVOKE_FUNCTION} action"
        );
        assert!(
            detail.starts_with(&session),
            "case {:?}: expected the refusal to name the session the role was assumed under \
             ({session}<session>), got {detail:?}",
            row.case
        );
        assert!(
            detail.ends_with(&sentence),
            "case {:?}: expected the refusal to end {sentence:?}, got {detail:?}",
            row.case
        );
    }

    // Nothing further arrives: no withheld call reached the function, and no admitted one
    // was reported.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while std::time::Instant::now() < deadline {
        let again = invoked_payloads(&engine, FUNCTION);
        assert_eq!(
            again, admitted,
            "case {suite:?}: expected the function to hold exactly the admitted rows' \
             invocations, got {again:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
