// SPDX-License-Identifier: CC0-1.0

//! The AUDIT leg of this front door: every control-plane call it serves is a management
//! event of `ses.amazonaws.com`, recorded in the account's shared event history.
//!
//! RULE: a service that serves a management (control-plane) API call records that call in the
//! account's shared management-event log — the operation's own name as `eventName`, this
//! service's modelled `eventSource`, the `Management` category, `readOnly` from the
//! operation's own semantics, the Region the request was signed for, the account that served
//! it, the members the request carried as `requestParameters`, the fault SHAPE's name as
//! `errorCode` for a call the service refused, the id the CALLER was answered under as
//! `requestID`, and an `eventID` of its own. The recording is a property of SERVING a call,
//! so it holds for every operation of the service and for both outcomes a served call can
//! have.
//!
//! The rows below span what the rule generalises over rather than the one call that motivated
//! it: a create, a read of what it stored, a read over a collection, a refusal, a verify that
//! touches another resource kind and a delete — both read/write classes and both outcomes.
//!
//! Every call goes over the wire through the same router the assembled emulator uses (the
//! shared `harness`); the records are read back out of the SHARED log in the engine the
//! service was built from — the one store CloudTrail's `LookupEvents` reads and a logging
//! trail delivers from. The CloudTrail-side half (the lookup and the trail delivery) is that
//! service's own, pinned by its suites.

use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_ses_simpleemailservice::service::management_events::EVENT_SOURCE;
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::harness::{call_keeping_headers, element, emulator_over, field, Field, REGION};

/// The `eventCategory` CloudTrail stamps on a control-plane call's record.
const MANAGEMENT_CATEGORY: &str = "Management";

/// The access key id the shared request builder signs every call with, which is what the
/// recorded caller of each call below is.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The template the calls below act on.
const TEMPLATE: &str = "audited-template";

/// The identity the verify row asks for.
const IDENTITY: &str = "audited@example.com";

/// Every record in the shared log, oldest first, as the CloudTrail event document a lookup
/// reports.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The text a record holds at `member`, or `None` for one that holds none.
fn text(record: &Value, member: &str) -> Option<String> {
    record
        .get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// One call this suite makes, and what the record of it has to say.
struct Row {
    case: &'static str,
    /// The `Action` the call names, which is also the `eventName` its record carries.
    action: &'static str,
    /// The form fields the call carries.
    params: Vec<Field>,
    /// The operation's own semantics, as the record's `readOnly`.
    read_only: bool,
    /// The HTTP status the call is answered with.
    status: u16,
    /// The fault SHAPE's name a refused call records, and `None` for a served one.
    error_code: Option<&'static str>,
    /// A `requestParameters` pointer the record has to hold, with the value it carries, for
    /// a call that carried a member at all.
    parameter: Option<(&'static str, &'static str)>,
}

/// The rows, in the order they are called: the create, a read of what it stored, a read over
/// the collection, the same create again (refused as the naming conflict it is), a verify of
/// an identity and the delete.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create",
            action: "CreateTemplate",
            params: vec![
                field("Template.TemplateName", TEMPLATE),
                field("Template.SubjectPart", "Audited {{name}}"),
                field("Template.TextPart", "Hello {{name}}"),
            ],
            read_only: false,
            status: 200,
            error_code: None,
            parameter: Some(("/requestParameters/template/templateName", TEMPLATE)),
        },
        Row {
            case: "the read of what the create stored",
            action: "GetTemplate",
            params: vec![field("TemplateName", TEMPLATE)],
            read_only: true,
            status: 200,
            error_code: None,
            parameter: Some(("/requestParameters/templateName", TEMPLATE)),
        },
        Row {
            case: "the read over the collection",
            action: "ListTemplates",
            params: Vec::new(),
            read_only: true,
            status: 200,
            // A call that carries no member at all: the record of it is the call itself.
            error_code: None,
            parameter: None,
        },
        Row {
            case: "the create refused as a naming conflict",
            action: "CreateTemplate",
            params: vec![
                field("Template.TemplateName", TEMPLATE),
                field("Template.SubjectPart", "Audited again"),
                field("Template.TextPart", "Hello again"),
            ],
            read_only: false,
            status: 400,
            error_code: Some("AlreadyExistsException"),
            parameter: Some(("/requestParameters/template/templateName", TEMPLATE)),
        },
        Row {
            case: "a call on another resource kind",
            action: "VerifyEmailIdentity",
            params: vec![field("EmailAddress", IDENTITY)],
            read_only: false,
            status: 200,
            error_code: None,
            parameter: Some(("/requestParameters/emailAddress", IDENTITY)),
        },
        Row {
            case: "the delete",
            action: "DeleteTemplate",
            params: vec![field("TemplateName", TEMPLATE)],
            read_only: false,
            status: 200,
            error_code: None,
            parameter: Some(("/requestParameters/templateName", TEMPLATE)),
        },
    ]
}

/// RULE: every call this service serves is recorded as a management event of this service's
/// own `eventSource`, whichever operation served it and whichever way it was answered.
#[tokio::test]
async fn every_served_call_is_recorded_as_a_management_event_of_this_service() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_over(Arc::clone(&engine));

    let rows = rows();
    let mut answered_as: Vec<String> = Vec::new();
    for row in &rows {
        let answer = call_keeping_headers(&router, row.action, &row.params).await;
        assert_eq!(
            answer.status, row.status,
            "case {:?}: expected HTTP {} from {}, got {} with {}",
            row.case, row.status, row.action, answer.status, answer.body
        );
        // The id the CALLER was answered under: this API names its request in the body — the
        // success envelope's `ResponseMetadata/RequestId` and the error envelope's own
        // `<RequestId>` — which is the id the record of the call has to carry.
        let named = element(&answer.body, "RequestId").unwrap_or_default();
        assert!(
            !named.is_empty(),
            "case {:?}: the answer must name the request it answers, got {}",
            row.case,
            answer.body
        );
        answered_as.push(named);
    }

    let recorded = records(&engine);
    assert_eq!(
        recorded.len(),
        rows.len(),
        "case \"every served call\": expected one record per call, got {:?}",
        recorded
            .iter()
            .map(|record| text(record, "eventName"))
            .collect::<Vec<_>>()
    );

    for ((row, request_id), record) in rows.iter().zip(&answered_as).zip(&recorded) {
        assert_eq!(
            (
                text(record, "eventName").as_deref(),
                text(record, "eventSource").as_deref(),
                text(record, "eventCategory").as_deref(),
                text(record, "awsRegion").as_deref(),
                text(record, "recipientAccountId").as_deref(),
                text(record, "requestID").as_deref(),
                record.get("readOnly"),
            ),
            (
                Some(row.action),
                Some(EVENT_SOURCE),
                Some(MANAGEMENT_CATEGORY),
                Some(REGION),
                Some(engine::EMULATOR_ACCOUNT_ID),
                Some(request_id.as_str()),
                Some(&json!(row.read_only)),
            ),
            "case {:?}: expected the served call's own record, got {record}",
            row.case
        );
        assert!(
            text(record, "eventID").is_some_and(|id| !id.is_empty()),
            "case {:?}: every record carries an eventID, got {record}",
            row.case
        );
        assert_eq!(
            record.pointer("/userIdentity/accessKeyId"),
            Some(&json!(ACCESS_KEY_ID)),
            "case {:?}: expected the credential the call was signed with, got {record}",
            row.case
        );
        if let Some((pointer, value)) = row.parameter {
            assert_eq!(
                record.pointer(pointer),
                Some(&json!(value)),
                "case {:?}: expected {pointer} to carry {value:?}, got {record}",
                row.case
            );
        }
        assert_eq!(
            text(record, "errorCode").as_deref(),
            row.error_code,
            "case {:?}: expected errorCode {:?}, got {record}",
            row.case,
            row.error_code
        );
        // A refusal is auditable only with the sentence the caller was answered with beside
        // the fault shape's name.
        if row.error_code.is_some() {
            assert!(
                text(record, "errorMessage").is_some_and(|message| !message.is_empty()),
                "case {:?}: a refused call records the sentence it was answered with, got \
                 {record}",
                row.case
            );
        }
    }
}
