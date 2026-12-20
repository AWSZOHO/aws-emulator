// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for an account's Athena activity.
//!
//! THE RULE UNDER TEST: every call an account's Athena API serves is recorded in the
//! account's event history as a management event of `athena.amazonaws.com`, named by the
//! very request id the caller was answered under, carrying the operation's own name as
//! `eventName`, the members the call was dispatched with as `requestParameters`, the
//! OPERATION's read/write property as `readOnly`, and — for a call the service refused —
//! the fault shape's own name and the sentence the caller was answered with as `errorCode`
//! and `errorMessage`. A call the FRAMEWORK refused before any handler ran is no served
//! call and is recorded nowhere.
//!
//! The rule is asserted over a TABLE rather than one recorded request. The rows differ along
//! what it generalises over: the resource family the call addresses (a workgroup, a query
//! execution, a Spark session), whether the call was SERVED or REFUSED, which kind of
//! refusal it was (a permission denial, an idempotency conflict, a submission with nowhere
//! to write its results, a resource that is not there), whether the operation reports state
//! or changes it, and the PRINCIPAL the request was signed by.
//!
//! Every call goes over the wire through the same router the emulator boots, over an engine
//! the suite keeps a handle on: the record lands in a store of that ONE shared engine — the
//! log CloudTrail reads — rather than in any state of this service's own, which is why the
//! suite mounts the service itself and reads the log back.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::service::management_events::EVENT_SOURCE;
use service_com_amazonaws_athena_amazonathena::state::PYSPARK_ENGINE_VERSION;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_common::management_events::ManagementEvent;
use service_common::on_behalf_of_calls::management_event_log;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_reported, engine_and_router, error_code, message, request_token,
    ACCOUNT_ACCESS_KEY_ID, SIGNING_REGION,
};

/// The header this protocol reports a response's own request id in, which is the id a client
/// holding that response joins the audit record by. Spelled out as the literal a client
/// reads rather than taken from a constant of the service's.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The literal Athena's event history carries in place of a value its records withhold,
/// spelled out as a reader of those records sees it rather than taken from the service's own
/// constant — so changing that constant fails this suite instead of travelling with it.
const WITHHELD: &str = "***OMITTED***";

/// Where the queries of this suite that DO name a location write their results: a bucket the
/// harness holds for every suite it mounts.
const OUTPUT_LOCATION: &str = "s3://athena-results/management-events/";

/// The workgroup the recorded calls below address, created with a location of its own.
const WORK_GROUP: &str = "audited-work-group";

/// A workgroup created with no configuration at all, so a submission to it names no place to
/// write its results.
const LOCATIONLESS: &str = "audited-locationless";

/// The Spark enabled workgroup the session rows run in.
const SPARK_WORK_GROUP: &str = "audited-spark";

/// The execution role that workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaAuditedSpark";

/// A query execution id no start of this suite ever minted, which the not-found row reads.
const UNMINTED_EXECUTION: &str = "5b1f5e8a-6f2c-4c0a-9f4b-6bd0a3c71e52";

/// The access key id the IAM user signs with, and the user it belongs to.
const USER_KEY_ID: &str = "AKIAEXAMPLEATHENAAUDIT";
const USER_NAME: &str = "athena-audited-analyst";

/// Record the IAM user [`USER_KEY_ID`] belongs to, as `iam:CreateUser` and
/// `iam:CreateAccessKey` record one, and attach NO policy to it — so IAM's default deny
/// refuses every Athena action it asks for, which is the refusal the denial row records.
///
/// The user, its key and the absence of a policy live in the IAM store of the SAME shared
/// engine, exactly as the suite that is about the decision itself sets them up
/// (`tests/all/work_group_authorization.rs`); what THIS suite is about is the record of the
/// refused call.
fn given_user_without_a_policy(engine: &Arc<engine::InMemoryEngine>) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(USER_NAME),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: USER_NAME.to_string(),
            user_id: "AIDAEXAMPLEATHENAAUDITED".to_string(),
            arn: format!(
                "arn:aws:iam::{}:user/{USER_NAME}",
                ::engine::emulator_account_id()
            ),
            create_date: minted,
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        USER_KEY_ID.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(USER_NAME),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: minted,
        },
    );
    store
        .user_inline_policies
        .insert(iam::name_key(USER_NAME), BTreeMap::new());
}

/// The record documents the account's event history holds, oldest first, as CloudTrail
/// reports each one.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = management_event_log(&**engine).expect("the account's management-event log");
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes.
fn joined_by_request_id(case: &str, records: &[Value], request_id: &str) -> Value {
    let found: Vec<&Value> = records
        .iter()
        .filter(|record| record.get("requestID") == Some(&json!(request_id)))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got \
         {found:?}"
    );
    found[0].clone()
}

/// One call this suite made, as the caller saw it.
struct Served {
    /// What this row varies; named in every assertion.
    case: &'static str,
    /// The operation the call was made to, which is the `eventName` its record carries.
    operation: &'static str,
    /// Whether the OPERATION reports state (as against changing it) — the record's
    /// `readOnly`, which is the operation's own property and not the outcome's.
    read_only: bool,
    /// The status the caller was answered with, asserted so a row that stopped reaching the
    /// layer it is about fails rather than silently asserting another answer.
    status: u16,
    /// The id the response named its request by.
    request_id: String,
    /// The body the caller was answered with — the sentence a refused row's record is held
    /// against comes from here, so the suite restates no wording.
    body: Value,
    /// The `(member, value)` pairs the record's `requestParameters` must carry, each member
    /// named as a record spells it (the modelled name with a lower-case first letter), or
    /// `None` for a call whose record carries no parameters at all.
    parameters: Option<Value>,
    /// The class the record states, where that is not the one the caller was answered with.
    recorded_as: Option<&'static str>,
}

/// Make one call signed by `access_key_id` and answer what the caller saw, filling the
/// expectations every row shares: the parameters it was dispatched with, and the class the
/// caller was answered with.
async fn served(
    router: &MultiServiceRouter,
    case: &'static str,
    operation: &'static str,
    read_only: bool,
    access_key_id: &str,
    body: &Value,
    parameters: Option<Value>,
) -> Served {
    let (status, headers, answered) = call_reported(router, access_key_id, operation, body).await;
    let request_id = headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        !request_id.is_empty(),
        "case {case:?}: the response must name its request, got {answered:?}"
    );
    Served {
        case,
        operation,
        read_only,
        status,
        request_id,
        body: answered,
        parameters,
        recorded_as: None,
    }
}

/// Create the workgroups and the session every row below addresses.
async fn given_the_account(router: &MultiServiceRouter) -> String {
    for (name, configuration) in [
        (
            WORK_GROUP,
            Some(json!({ "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION } })),
        ),
        (LOCATIONLESS, None),
        (
            SPARK_WORK_GROUP,
            Some(json!({
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION }
            })),
        ),
    ] {
        let mut request = json!({ "Name": name });
        if let Some(configuration) = configuration {
            request["Configuration"] = configuration;
        }
        let (status, created) = call(router, "CreateWorkGroup", &request).await;
        assert_eq!(
            status, 200,
            "the workgroup {name} must be created, got {status} with {created:?}"
        );
    }

    let (status, started) = call(
        router,
        "StartSession",
        &json!({
            "WorkGroup": SPARK_WORK_GROUP,
            "EngineConfiguration": {
                "CoordinatorDpuSize": 1,
                "MaxConcurrentDpus": 2,
                "DefaultExecutorDpuSize": 1
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the suite's session must start, got {status} with {started:?}"
    );
    started["SessionId"]
        .as_str()
        .expect("StartSession answers with a SessionId")
        .to_string()
}

/// RULE: every call this service serves — accepted or refused — is recorded as a management
/// event of `athena.amazonaws.com` naming the request the caller was answered under.
#[tokio::test]
async fn every_served_call_is_recorded_in_event_history() {
    let (engine, router) = engine_and_router();
    given_user_without_a_policy(&engine);
    let session_id = given_the_account(&router).await;

    // A token reused under a CHANGED query, which is what the idempotency row records: the
    // first submission is served, the second is refused for naming the same token.
    let reused = request_token("audited-token");
    let (first, accepted) = {
        let (status, body) = call(
            &router,
            "StartQueryExecution",
            &json!({
                "QueryString": "SELECT 1 AS one",
                "WorkGroup": WORK_GROUP,
                "ClientRequestToken": reused,
            }),
        )
        .await;
        (status, body)
    };
    assert_eq!(
        first, 200,
        "the first submission under the reused token must be served, got {accepted:?}"
    );

    let rows = vec![
        served(
            &router,
            "a mutating call that was served: a workgroup created",
            "CreateWorkGroup",
            false,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({ "Name": "audited-second-work-group" }),
            Some(json!({ "name": "audited-second-work-group" })),
        )
        .await,
        served(
            &router,
            "a reporting call that was served: a workgroup read back",
            "GetWorkGroup",
            true,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({ "WorkGroup": WORK_GROUP }),
            Some(json!({ "workGroup": WORK_GROUP })),
        )
        .await,
        served(
            &router,
            "a reporting call carrying no member at all",
            "ListWorkGroups",
            true,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({}),
            Some(json!({})),
        )
        .await,
        served(
            &router,
            "a query submission that was served",
            "StartQueryExecution",
            false,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({
                "QueryString": "SELECT 2 AS two",
                "WorkGroup": WORK_GROUP,
            }),
            // The statement a submission carried is withheld from its record, so what the
            // record states of it is the redaction literal and never the text.
            Some(json!({ "queryString": WITHHELD, "workGroup": WORK_GROUP })),
        )
        .await,
        served(
            &router,
            "a query submission refused for naming nowhere to write its results",
            "StartQueryExecution",
            false,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({
                "QueryString": "SELECT 3 AS three",
                "WorkGroup": LOCATIONLESS,
            }),
            Some(json!({ "queryString": WITHHELD, "workGroup": LOCATIONLESS })),
        )
        .await,
        served(
            &router,
            "a query submission refused for reusing a token under a changed query",
            "StartQueryExecution",
            false,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({
                "QueryString": "SELECT 4 AS four",
                "WorkGroup": WORK_GROUP,
                "ClientRequestToken": reused,
            }),
            Some(json!({
                "queryString": WITHHELD,
                "workGroup": WORK_GROUP,
                "clientRequestToken": reused,
            })),
        )
        .await,
        Served {
            // A call this service's PERMISSION CHECK refused: recorded as the denial it is
            // and with NO parameters, because the call was never dispatched.
            recorded_as: Some("AccessDenied"),
            ..served(
                &router,
                "a query submission refused because the caller may not submit to the workgroup",
                "StartQueryExecution",
                false,
                USER_KEY_ID,
                &json!({
                    "QueryString": "SELECT 5 AS five",
                    "WorkGroup": WORK_GROUP,
                    "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
                }),
                None,
            )
            .await
        },
        served(
            &router,
            "a reporting call refused because nothing answers to the id it named",
            "GetQueryExecution",
            true,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({ "QueryExecutionId": UNMINTED_EXECUTION }),
            Some(json!({ "queryExecutionId": UNMINTED_EXECUTION })),
        )
        .await,
        served(
            &router,
            "a session asked to shut down",
            "TerminateSession",
            false,
            ACCOUNT_ACCESS_KEY_ID,
            &json!({ "SessionId": session_id }),
            Some(json!({ "sessionId": session_id })),
        )
        .await,
    ];

    let held = records(&engine);
    for row in &rows {
        let case = row.case;
        let record = joined_by_request_id(case, &held, &row.request_id);
        assert_eq!(
            record["eventSource"],
            json!(EVENT_SOURCE),
            "case {case:?}: expected the record to name this service's event source, got \
             {record}"
        );
        assert_eq!(
            record["eventName"],
            json!(row.operation),
            "case {case:?}: expected the operation's own name, got {record}"
        );
        assert_eq!(
            record["eventType"],
            json!("AwsApiCall"),
            "case {case:?}: expected a record of an AWS API call, got {record}"
        );
        assert_eq!(
            record["awsRegion"],
            json!(SIGNING_REGION),
            "case {case:?}: expected the Region the call was served in, got {record}"
        );
        assert_eq!(
            record["readOnly"],
            json!(row.read_only),
            "case {case:?}: expected readOnly {}, got {record}",
            row.read_only
        );
        // The members the call was DISPATCHED with: a record carries each one the request
        // held, so a row's expectations are a SUBSET test rather than an equality. A call
        // this service refused before dispatching it carries none at all.
        match &row.parameters {
            None => assert_eq!(
                record["requestParameters"],
                Value::Null,
                "case {case:?}: a call that was never dispatched states nothing it was \
                 dispatched with, got {record}"
            ),
            Some(parameters) => {
                for (member, value) in parameters
                    .as_object()
                    .expect("the row's expected parameters are an object")
                {
                    assert_eq!(
                        record["requestParameters"].get(member),
                        Some(value),
                        "case {case:?}: expected requestParameters to carry \
                         {member}={value}, got {record}"
                    );
                }
            }
        }
        if row.status >= 400 {
            let class = row.recorded_as.map_or_else(|| error_code(&row.body), str::to_string);
            assert_eq!(
                record["errorCode"],
                json!(class),
                "case {case:?}: expected the record to classify the refusal as {class:?}, \
                 got {record}"
            );
            assert_eq!(
                record["errorMessage"],
                json!(message(&row.body)),
                "case {case:?}: expected the record to carry the sentence the caller was \
                 answered with, got {record}"
            );
        } else {
            assert_eq!(
                record.get("errorCode"),
                None,
                "case {case:?}: a served call's record states no failure, got {record}"
            );
            assert_eq!(
                record.get("errorMessage"),
                None,
                "case {case:?}: a served call's record states no failure, got {record}"
            );
        }
    }

    // The denied row's record names the principal that was refused, so a client auditing who
    // was denied reads the credential the refused call was signed with.
    let denied = rows
        .iter()
        .find(|row| row.case.contains("may not submit"))
        .expect("the denial row");
    let record = joined_by_request_id(denied.case, &held, &denied.request_id);
    assert_eq!(
        record["userIdentity"]["accessKeyId"],
        json!(USER_KEY_ID),
        "case {:?}: expected the record to name the refused caller's credential, got {record}",
        denied.case
    );
}

/// RULE (what a record carries of the answer): the output of a MUTATING call that succeeded
/// is reported as `responseElements`, and a call that only reports state answers nothing a
/// record carries.
#[tokio::test]
async fn a_mutating_answer_is_reported_and_a_read_is_not() {
    let (engine, router) = engine_and_router();
    given_the_account(&router).await;

    let submitted = served(
        &router,
        "a query submission whose answer hands out the execution's id",
        "StartQueryExecution",
        false,
        ACCOUNT_ACCESS_KEY_ID,
        &json!({ "QueryString": "SELECT 6 AS six", "WorkGroup": WORK_GROUP }),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        submitted.status, 200,
        "the submission must be served, got {:?}",
        submitted.body
    );
    let read = served(
        &router,
        "a read of that execution",
        "GetQueryExecution",
        true,
        ACCOUNT_ACCESS_KEY_ID,
        &json!({ "QueryExecutionId": submitted.body["QueryExecutionId"] }),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        read.status, 200,
        "the read must be served, got {:?}",
        read.body
    );

    let held = records(&engine);
    let mutating = joined_by_request_id(submitted.case, &held, &submitted.request_id);
    assert_eq!(
        mutating["responseElements"]["queryExecutionId"],
        submitted.body["QueryExecutionId"],
        "case {:?}: expected the record to report the id the call handed out, got {mutating}",
        submitted.case
    );
    let reporting = joined_by_request_id(read.case, &held, &read.request_id);
    assert_eq!(
        reporting["responseElements"],
        Value::Null,
        "case {:?}: expected a read's record to report no answer, got {reporting}",
        read.case
    );
}

/// RULE (a credential the call handed out is never stored): the authentication token
/// `CreatePresignedNotebookUrl` mints, and the address that carries it, are recorded as
/// CloudTrail's redaction literal rather than as the values the caller was given.
#[tokio::test]
async fn a_minted_token_is_withheld_from_its_record() {
    let (engine, router) = engine_and_router();
    let session_id = given_the_account(&router).await;

    let granted = served(
        &router,
        "a presigned notebook address minted for a session",
        "CreatePresignedNotebookUrl",
        false,
        ACCOUNT_ACCESS_KEY_ID,
        &json!({ "SessionId": session_id }),
        Some(json!({ "sessionId": session_id })),
    )
    .await;
    assert_eq!(
        granted.status, 200,
        "the grant must be minted, got {:?}",
        granted.body
    );
    let token = granted.body["AuthToken"]
        .as_str()
        .expect("the grant carries a token");
    assert!(!token.is_empty(), "the grant carries a token");

    let held = records(&engine);
    let record = joined_by_request_id(granted.case, &held, &granted.request_id);
    for member in ["authToken", "notebookUrl"] {
        assert_eq!(
            record["responseElements"][member],
            json!(WITHHELD),
            "case {:?}: expected {member} to be withheld from the record, got {record}",
            granted.case
        );
    }
    let whole = record.to_string();
    assert!(
        !whole.contains(token),
        "case {:?}: the token the call handed out must appear nowhere in its record, got \
         {record}",
        granted.case
    );
}

/// RULE (what is NOT a served call): a request the framework refused before any handler ran
/// reached no operation, so event history holds no record of it.
#[tokio::test]
async fn a_request_refused_before_any_handler_ran_is_recorded_nowhere() {
    let (engine, router) = engine_and_router();

    // `QueryExecutionId` is 1 to 128 characters
    // (`smithy_query(query="operation",operation="GetQueryExecution")`), so a longer one is
    // refused by the boundary walk before the operation is dispatched.
    let refused = served(
        &router,
        "a member outside its modelled length",
        "GetQueryExecution",
        true,
        ACCOUNT_ACCESS_KEY_ID,
        &json!({ "QueryExecutionId": "x".repeat(129) }),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "the constraint refusal must answer 400, got {:?}",
        refused.body
    );

    let held = records(&engine);
    let named: Vec<&Value> = held
        .iter()
        .filter(|record| record.get("requestID") == Some(&json!(refused.request_id)))
        .collect();
    assert!(
        named.is_empty(),
        "case {:?}: expected no record of a request no operation served, got {named:?}",
        refused.case
    );
}
