// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request scoped to a domain A DELETE HAS TAKEN.
//!
//! RULE: an identifier this account holds no domain under is answered the SAME whether the
//! store never held a domain under it or held one a delete has taken. A DataZone permission
//! is held ON a domain, so such a request is refused as a permission the caller does not hold
//! — `AccessDeniedException`, HTTP 403 — carrying the operation-named sentence a request
//! addressed inside a domain is refused with, and no text at all for the two this service is
//! recorded answering wordlessly, the domain's own status read and its own delete. Nothing of
//! the store or of the request appears in either: the answer discloses neither
//! that the identifier once named a domain nor that it never did. It is never an existence
//! report about the domain, and never a conflict about the status the domain is in. The one
//! operation whose recorded answer for an identifier naming no domain is the modelled
//! not-found — `CreateProject`, which RESOLVES the domain a project is created in — answers
//! that same not-found for a domain a delete has taken.
//!
//! The one thing a deleted domain still answers is its OWN status read: the delete reports
//! the terminal `DELETED` status (`smithy_query(query="operation",operation="DeleteDomain")`,
//! whose output member is `status`), so `GetDomain` reports that status until the clock reaps
//! the record, after which the identifier names no domain at all and the read is denied too.
//!
//! The rows of the table below differ along what the rule generalises over: the HTTP method,
//! the resource family addressed, whether the call reads, lists, writes or deletes, and
//! whether the identifier the request carries IS the domain scope.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// An identifier satisfying `DomainId`'s modelled pattern `^dzd[-_][a-zA-Z0-9_-]{1,36}$`
/// (smithy_query shape="DomainId") that no call in this suite ever creates, so nothing
/// refuses it before a handler runs.
const NEVER_CREATED_DOMAIN: &str = "dzd_neverheldadomain";

/// What the identifier of a domain is replaced with before two answers' messages are
/// compared, so the comparison is about the sentence rather than about which domain the
/// request named.
const DOMAIN_PLACEHOLDER: &str = "<domain>";

/// How the rule refuses one of the calls below.
enum Refusal {
    /// The denial this service is recorded refusing a request with NO text at all: the
    /// domain's own status read and its own delete. A member the service states nothing in is
    /// absent from a `restJson1` body rather than present and empty.
    WordlessDenial,
    /// The denial every other domain-scoped request carries, whose one variable part is the
    /// operation name of the request.
    OperationDenial,
    /// The modelled not-found naming the identifier the request's path carried, which is what
    /// the one operation that RESOLVES its domain answers for an identifier naming none.
    DomainMiss,
}

/// One domain-scoped call, addressed through the HTTP surface a client uses.
struct ScopedCall {
    case: &'static str,
    /// The operation the model binds this method and path to, which is the only variable part
    /// of the denial a request inside a domain carries.
    operation: &'static str,
    method: &'static str,
    /// The path under `/v2/domains/{domainIdentifier}`, EMPTY where the resource the request
    /// addresses IS the domain its identifier scopes it to.
    suffix: String,
    body: Option<Value>,
    /// A `@httpPayload` blob body, which is how `PostLineageEvent` takes its event.
    payload: Option<Vec<u8>>,
    /// How the rule refuses this call once a delete has taken the domain it is scoped to.
    refusal: Refusal,
}

impl ScopedCall {
    /// This call, scoped to `domain`.
    fn uri(&self, domain: &str) -> String {
        if self.suffix.is_empty() {
            format!("/v2/domains/{domain}")
        } else {
            format!("/v2/domains/{domain}/{}", self.suffix)
        }
    }

    /// The `message` member this call's denial must carry.
    fn denial_message(&self) -> Option<String> {
        match self.refusal {
            Refusal::WordlessDenial | Refusal::DomainMiss => None,
            Refusal::OperationDenial => Some(format!(
                "User is not permitted to perform operation: {}",
                self.operation
            )),
        }
    }
}

/// The `message` member an answer carries, absent when the body carries none.
fn message_member(answer: &Answer) -> Option<String> {
    answer
        .body
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// One OpenLineage run event, which is what `PostLineageEvent` takes as its payload ("Only
/// open-lineage run event are supported as events",
/// `smithy_query(query="doc",shape="PostLineageEventInput",member="event")`).
fn run_event() -> Vec<u8> {
    let event = json!({
        "eventTime": "2026-07-08T09:10:11Z",
        "producer": "https://github.com/OpenLineage/OpenLineage",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": "COMPLETE",
        "run": { "runId": "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d" },
        "job": { "namespace": "etl", "name": "after-the-delete" },
        "inputs": [{ "namespace": "raw", "name": "orders" }],
        "outputs": [{ "namespace": "curated", "name": "orders" }],
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// Every domain-scoped call the table spans, each addressing resource identifiers the fixture
/// really stored, so the only thing wrong with a request is the domain it is scoped to.
fn scoped_calls(project: &str, root_unit: &str) -> Vec<ScopedCall> {
    vec![
        ScopedCall {
            case: "the domain's own delete, repeated",
            operation: "DeleteDomain",
            method: "DELETE",
            suffix: String::new(),
            body: None,
            payload: None,
            refusal: Refusal::WordlessDenial,
        },
        ScopedCall {
            case: "the domain's own update",
            operation: "UpdateDomain",
            method: "PUT",
            suffix: String::new(),
            body: Some(json!({ "description": "after the delete" })),
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a read of a project inside it",
            operation: "GetProject",
            method: "GET",
            suffix: format!("projects/{project}"),
            body: None,
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a delete of a project inside it",
            operation: "DeleteProject",
            method: "DELETE",
            suffix: format!("projects/{project}"),
            body: None,
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a list of the projects inside it",
            operation: "ListProjects",
            method: "GET",
            suffix: "projects".to_string(),
            body: None,
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a domain unit written inside it",
            operation: "CreateDomainUnit",
            method: "POST",
            suffix: "domain-units".to_string(),
            body: Some(json!({
                "name": "after the delete",
                "parentDomainUnitIdentifier": root_unit,
            })),
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a search over its inventory",
            operation: "Search",
            method: "POST",
            suffix: "search".to_string(),
            body: Some(json!({ "searchScope": "ASSET" })),
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a lineage event posted to it",
            operation: "PostLineageEvent",
            method: "POST",
            suffix: "lineage/events".to_string(),
            body: None,
            payload: Some(run_event()),
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a list of the lineage events in it",
            operation: "ListLineageEvents",
            method: "GET",
            suffix: "lineage/events".to_string(),
            body: None,
            payload: None,
            refusal: Refusal::OperationDenial,
        },
        ScopedCall {
            case: "a project created in it",
            operation: "CreateProject",
            method: "POST",
            suffix: "projects".to_string(),
            body: Some(json!({ "name": "after the delete" })),
            payload: None,
            refusal: Refusal::DomainMiss,
        },
    ]
}

/// Send one of the calls above, scoped to `domain`.
async fn send(dz: &Emulator, call: &ScopedCall, domain: &str) -> Answer {
    match &call.payload {
        Some(payload) => {
            dz.call_payload(call.method, &call.uri(domain), payload, &[])
                .await
        }
        None => dz.call(call.method, &call.uri(domain), call.body.clone()).await,
    }
}

/// A domain with one project in it, deleted: the identifier a delete has taken, and the
/// identifiers of what it held.
async fn deleted_domain(dz: &Emulator, name: &str) -> (String, String, String) {
    let created = dz.create_domain(json!({ "name": name })).await;
    assert_eq!(
        created.status, 201,
        "creating domain {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    let domain = created.s("id");
    let root_unit = created.s("rootDomainUnitId");
    dz.await_domain_status(&domain, "AVAILABLE").await;
    let project = dz.project(&domain, "scope owner").await;

    let deleted = dz
        .call("DELETE", &format!("/v2/domains/{domain}"), None)
        .await;
    assert_eq!(
        (deleted.status, deleted.s("status").as_str()),
        (202, "DELETED"),
        "DeleteDomain: expected the modelled success and terminal status, got {} {:?}",
        deleted.status,
        deleted.body
    );
    (domain, project, root_unit)
}

#[tokio::test]
async fn every_domain_scoped_call_to_a_domain_a_delete_has_taken_is_refused() {
    let dz = Emulator::new();
    let (domain, project, root_unit) = deleted_domain(&dz, "deleted-scope-refusal").await;

    for call in scoped_calls(&project, &root_unit) {
        let answer = send(&dz, &call, &domain).await;
        let message = message_member(&answer);
        match call.refusal {
            Refusal::WordlessDenial | Refusal::OperationDenial => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (403, "AccessDeniedException"),
                    "case {:?}: expected the modelled denial, got {} {:?}",
                    call.case,
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    message,
                    call.denial_message(),
                    "case {:?}: the denial must carry the recorded message, got {:?}",
                    call.case,
                    answer.body
                );
            }
            // The one operation that RESOLVES its domain reports the miss it reports for any
            // identifier it cannot resolve, naming the identifier the path carried.
            Refusal::DomainMiss => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {:?}: expected the modelled not-found, got {} {:?}",
                    call.case,
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    message,
                    Some(format!("Domain {domain} not found")),
                    "case {:?}: the miss must name the requested domain, got {:?}",
                    call.case,
                    answer.body
                );
            }
        }
        // Nothing of the domain the store once held is reported back: no resource, and no
        // statement about the status a delete left it in.
        assert!(
            answer.body.get("id").is_none() && answer.body.get("domainId").is_none(),
            "case {:?}: a refused call must report no resource, got {:?}",
            call.case,
            answer.body
        );
        assert!(
            message.as_ref().is_none_or(|text| !text.contains("DELETED")),
            "case {:?}: the refusal must say nothing of the domain's status, got {message:?}",
            call.case
        );
    }
}

#[tokio::test]
async fn a_deleted_domain_is_answered_exactly_as_one_that_never_existed() {
    let dz = Emulator::new();
    let (domain, project, root_unit) = deleted_domain(&dz, "deleted-scope-indistinguishable").await;

    for call in scoped_calls(&project, &root_unit) {
        // The same request, twice: once scoped to the identifier whose domain a delete took,
        // once to an identifier this account never held a domain under. The resource
        // identifiers are identical, so the domain is the only difference between them.
        let taken = send(&dz, &call, &domain).await;
        let never = send(&dz, &call, NEVER_CREATED_DOMAIN).await;
        assert_eq!(
            (taken.status, taken.error_code.as_str()),
            (never.status, never.error_code.as_str()),
            "case {:?}: a deleted domain must answer as one that never existed, got {} {:?} \
             against {} {:?}",
            call.case,
            taken.status,
            taken.body,
            never.status,
            never.body
        );
        let taken_message =
            message_member(&taken).map(|text| text.replace(&domain, DOMAIN_PLACEHOLDER));
        let never_message = message_member(&never)
            .map(|text| text.replace(NEVER_CREATED_DOMAIN, DOMAIN_PLACEHOLDER));
        assert_eq!(
            taken_message, never_message,
            "case {:?}: both answers must carry the same sentence, got {taken_message:?} \
             against {never_message:?}",
            call.case
        );
    }
}

#[tokio::test]
async fn only_the_domains_own_status_read_still_answers_for_a_deleted_domain() {
    let dz = Emulator::new();
    let created = dz
        .create_domain(json!({ "name": "deleted-scope-status-read" }))
        .await;
    assert_eq!(
        created.status, 201,
        "creating the domain: expected 201, got {} {:?}",
        created.status, created.body
    );
    let domain = created.s("id");
    dz.await_domain_status(&domain, "AVAILABLE").await;

    let deleted = dz
        .call("DELETE", &format!("/v2/domains/{domain}"), None)
        .await;
    assert_eq!(
        (deleted.status, deleted.s("status").as_str()),
        (202, "DELETED"),
        "DeleteDomain: expected the modelled success and terminal status, got {} {:?}",
        deleted.status,
        deleted.body
    );

    // The status the delete reported is the status the domain's own read reports, which is
    // what a caller polls it for.
    let read = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    assert_eq!(
        (read.status, read.s("status").as_str()),
        (200, "DELETED"),
        "the domain's own read must report the terminal status, got {} {:?}",
        read.status,
        read.body
    );
    assert_eq!(
        read.s("id"),
        domain,
        "the read must report the domain it was asked about, got {:?}",
        read.body
    );

    // And once the clock has reaped the record, that read is denied too — with no text, as a
    // request whose own identifier IS the domain scope is refused.
    let gone = dz.await_domain_gone(&domain).await;
    assert_eq!(
        (gone.status, gone.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a reaped domain must no longer be served, got {} {:?}",
        gone.status,
        gone.body
    );
    assert!(
        message_member(&gone).is_none(),
        "the denial of a domain-level request carries no text, got {:?}",
        gone.body
    );
}
