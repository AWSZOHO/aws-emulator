// SPDX-License-Identifier: CC0-1.0

//! The DELETION half of both entity-set families' status machine, and the error class
//! an id that resolves to no record earns, end to end over the wire:
//! `Delete{Threat,Trusted}EntitySet` read back through `Get{Threat,Trusted}EntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rules under test, each asserted over a TABLE rather than over one call:
//!
//! 1. `Status` is `@required` on both reads and its enum carries `DELETE_PENDING` and
//!    `DELETED` (`smithy_query(operation="GetThreatEntitySet")`,
//!    `smithy_query(shape="ThreatEntitySetStatus")`), so an accepted delete is
//!    ASYNCHRONOUS and observable: the read answers `DELETE_PENDING` while the deletion
//!    runs and the clock settles it on the terminal `DELETED`, which is what a
//!    confirm-delete poll waits for. Both values are therefore reachable, from every
//!    status the delete can arrive at.
//! 2. A refusal is enveloped in a shape the OPERATION declares: every entity-set
//!    operation lists exactly `BadRequestException` (HTTP 400) and
//!    `InternalServerErrorException` (HTTP 500), so an id that resolves to no record is
//!    refused under the client one — never under a status or a code the operation does
//!    not model, and in particular never HTTP 404 `ResourceNotFoundException`.
//!
//! The rows differ along what the rules generalise over: the family, the status the set
//! held when the delete arrived (settled in use, settled unused and the transitional one
//! a create opens), the `*EntitySetFormat` the create stored, the S3 URL form of the
//! `Location`, whether the caller activated the set, and — for rule 2 — the operation
//! carrying the id and the reason the id resolves to nothing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, error_code, error_shape, new_router, Router};
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::{
    BAD_REQUEST_EXCEPTION, ENTITY_SET_NOT_FOUND_MESSAGE, INVALID_INPUT_EXCEPTION,
    RESOURCE_NOT_FOUND_EXCEPTION,
};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    DELETED_ENTITY_SETS_RETAINED, ENTITY_SET_ACTIVE, ENTITY_SET_DELETED,
    ENTITY_SET_DELETE_PENDING, ENTITY_SET_INACTIVE,
};

/// How long a poll may run before the emulator is considered to have left the deletion
/// unfinished. Generous on purpose: every loop below ends on the CONDITION it polls for,
/// and this is only the deadline past which a never-ending wait is reported rather than
/// hanging the suite.
const DEADLINE: Duration = Duration::from_secs(60);

/// The gap between two reads of a poll. Only the pause between attempts; no loop below
/// ever ends on it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One entity-set family: its collection segment under `/detector/{DetectorId}` and the
/// member its create reports the minted id in
/// (`smithy_query(operation="CreateThreatEntitySet,CreateTrustedEntitySet")`).
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
}

/// Both families: they share one deletion rule, so neither may drift from it.
const FAMILIES: [Family; 2] = [
    Family {
        case: "threat entity set",
        segment: "threatentityset",
        id_member: "threatEntitySetId",
    },
    Family {
        case: "trusted entity set",
        segment: "trustedentityset",
        id_member: "trustedEntitySetId",
    },
];

/// One case: the create body and whether the create's own transition is waited out
/// before the delete arrives.
struct Row {
    case: &'static str,
    create: Value,
    settle_first: bool,
}

/// The rows differ along the status the delete arrives at, the format (members of
/// `ThreatEntitySetFormat`, which the trusted family models identically —
/// `smithy_query(shape="ThreatEntitySetFormat")`), the S3 URL form of the location and
/// whether the caller activated the set.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set in use when the delete arrived",
            create: json!({
                "name": "status_machine-active",
                "format": "TXT",
                "location": "s3://guardduty-lists/machine/active.txt",
                "activate": true,
            }),
            settle_first: true,
        },
        Row {
            case: "a set stored unused",
            create: json!({
                "name": "status_machine-unused",
                "format": "FIRE_EYE",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/machine/f.csv",
                "activate": false,
            }),
            settle_first: true,
        },
        Row {
            case: "a set still activating when the delete arrived",
            create: json!({
                "name": "s",
                "format": "ALIEN_VAULT",
                "location": "https://s3.amazonaws.com/guardduty-lists/machine/deep/a.csv",
                "activate": true,
            }),
            settle_first: false,
        },
    ]
}

impl Family {
    fn collection(&self, detector_id: &str) -> String {
        format!("/detector/{detector_id}/{}", self.segment)
    }

    fn resource(&self, detector_id: &str, set_id: &str) -> String {
        format!("{}/{set_id}", self.collection(detector_id))
    }

    async fn create(&self, router: &Router, detector_id: &str, body: Value, case: &str) -> String {
        let (status, got) = call(router, "POST", &self.collection(detector_id), Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} {got:?}"
        );
        got[self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {} from the create, got {got:?}",
                    self.id_member
                )
            })
            .to_string()
    }

    async fn get(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "GET", &self.resource(detector_id, set_id), None).await
    }

    /// Read a set back, failing the test if the read did not answer 200.
    async fn read(&self, router: &Router, detector_id: &str, set_id: &str, case: &str) -> Value {
        let (status, body) = self.get(router, detector_id, set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to answer 200, got {status} {body:?}"
        );
        body
    }

    async fn delete(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "DELETE", &self.resource(detector_id, set_id), None).await
    }

    /// Read `set_id` until it reports `want`, or until [`DEADLINE`] has passed — the
    /// CONDITION ends the wait, never a fixed pause.
    async fn read_until_status(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        want: &str,
        case: &str,
    ) -> Value {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let body = self.read(router, detector_id, set_id, case).await;
            if body["status"].as_str() == Some(want) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {set_id} never reached {want}, last read {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The three operations that carry an entity-set id, so rule 2 is asserted on each.
    /// The update names only the set's `Name`, so a refusal cannot be mistaken for a
    /// rejection of what it would have written.
    fn requests(
        &self,
        detector_id: &str,
        set_id: &str,
    ) -> [(&'static str, &'static str, String, Option<Value>); 3] {
        let path = self.resource(detector_id, set_id);
        [
            ("read", "GET", path.clone(), None),
            (
                "update",
                "POST",
                path.clone(),
                Some(json!({"name": "must-not-land"})),
            ),
            ("delete", "DELETE", path, None),
        ]
    }

    /// Create and delete one set after another until the oldest deletion's retained
    /// record has been EVICTED, and answer that first id: a value a create really
    /// minted, for which this detector now holds no record at all.
    async fn evicted_id(&self, router: &Router, detector_id: &str, case: &str) -> String {
        let mut first: Option<String> = None;
        for index in 0..=DELETED_ENTITY_SETS_RETAINED {
            let id = self
                .create(
                    router,
                    detector_id,
                    json!({
                        "name": format!("status_machine-churn-{index}"),
                        "format": "STIX",
                        "location": format!("s3://guardduty-lists/machine/churn-{index}.stix"),
                        "activate": false,
                    }),
                    case,
                )
                .await;
            let (status, body) = self.delete(router, detector_id, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );
            if first.is_none() {
                first = Some(id);
            }
        }
        first.expect("the loop above deletes at least one set")
    }
}

// ---------------------------------------------------------------------------
// Rule 1: the deletion is asynchronous, so both delete statuses are reachable.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_accepted_delete_reports_delete_pending_and_then_deleted() {
    for family in &FAMILIES {
        for row in rows() {
            let case = format!("{}: {}", family.case, row.case);
            let case = case.as_str();
            // One store per row: the trusted family holds one set at a time, so a row
            // cannot share a detector with the next.
            let router = new_router();
            let detector_id = enabled_detector(&router).await;
            let set_id = family
                .create(&router, &detector_id, row.create.clone(), case)
                .await;
            if row.settle_first {
                let want = if row.create["activate"] == json!(true) {
                    ENTITY_SET_ACTIVE
                } else {
                    ENTITY_SET_INACTIVE
                };
                family
                    .read_until_status(&router, &detector_id, &set_id, want, case)
                    .await;
            }

            let (status, body) = family.delete(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // The deletion is in progress, not finished: the status the delete put the
            // record in is observable, and the record still reports what the create
            // stored.
            let pending = family.read(&router, &detector_id, &set_id, case).await;
            assert_eq!(
                pending["status"].as_str(),
                Some(ENTITY_SET_DELETE_PENDING),
                "case {case:?}: the read straight after the delete must report \
                 {ENTITY_SET_DELETE_PENDING}, got {pending:?}"
            );
            assert_eq!(
                pending["name"], row.create["name"],
                "case {case:?}: a deleting set still reports the stored name, got {pending:?}"
            );

            // And the clock settles it on the terminal status a confirm-delete poll
            // waits for, which then does not move.
            let deleted = family
                .read_until_status(&router, &detector_id, &set_id, ENTITY_SET_DELETED, case)
                .await;
            assert_eq!(
                deleted["name"], row.create["name"],
                "case {case:?}: a deleted set still reports the stored name, got {deleted:?}"
            );
            let again = family.read(&router, &detector_id, &set_id, case).await;
            assert_eq!(
                again["status"].as_str(),
                Some(ENTITY_SET_DELETED),
                "case {case:?}: {ENTITY_SET_DELETED} is terminal, got {again:?}"
            );
            assert_eq!(
                again["updatedAt"], deleted["updatedAt"],
                "case {case:?}: a settled deletion's updatedAt is the instant it was owed, so \
                 two reads agree, got {again:?} after {deleted:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: an id that resolves to no record is refused under a MODELLED error.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_unresolvable_entity_set_id_is_refused_under_a_modelled_error() {
    for family in &FAMILIES {
        let router = new_router();
        let detector_id = enabled_detector(&router).await;

        // The rows differ along WHY the id resolves to no record: a well-formed value no
        // create ever minted, and one a create really minted whose retained deleted
        // record a later delete evicted.
        let evicted = family.evicted_id(&router, &detector_id, family.case).await;
        let rows: [(&str, String); 2] = [
            ("an id no create minted", "0f1e2d3c4b5a69780f1e2d3c4b5a6978".to_string()),
            ("an id whose deleted record was evicted", evicted),
        ];

        for (why, id) in &rows {
            for (op, method, path, body) in family.requests(&detector_id, id) {
                let case = format!("{} {op}: {why}", family.case);
                let case = case.as_str();
                let (status, got) = call(&router, method, &path, body).await;

                // The status and the shape of a MODELLED client error of this
                // operation, never the 404 and the not-found shape it does not model.
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the modelled client error's 400, got {status} {got:?}"
                );
                let shape = error_shape(&got);
                assert_eq!(
                    shape, BAD_REQUEST_EXCEPTION,
                    "case {case:?}: expected the {BAD_REQUEST_EXCEPTION} envelope an SDK can \
                     unmarshal, got {shape:?} {got:?}"
                );
                assert_ne!(
                    shape, RESOURCE_NOT_FOUND_EXCEPTION,
                    "case {case:?}: this operation models no {RESOURCE_NOT_FOUND_EXCEPTION}, got \
                     {got:?}"
                );
                let class = error_code(&got);
                assert_eq!(
                    class, INVALID_INPUT_EXCEPTION,
                    "case {case:?}: expected the {INVALID_INPUT_EXCEPTION} class, got {class:?} \
                     {got:?}"
                );
                assert_eq!(
                    got["type"].as_str(),
                    Some(INVALID_INPUT_EXCEPTION),
                    "case {case:?}: expected the class in the body's type member, got {got:?}"
                );
                let message = got["message"].as_str().unwrap_or_default();
                assert_eq!(
                    message, ENTITY_SET_NOT_FOUND_MESSAGE,
                    "case {case:?}: expected {ENTITY_SET_NOT_FOUND_MESSAGE:?}, got {message:?}"
                );
                assert!(
                    !message.contains(id.as_str()),
                    "case {case:?}: the refusal must not echo the id {id:?}, got {message:?}"
                );
                assert!(
                    got.get("status").is_none(),
                    "case {case:?}: a refusal reports no entity set, got {got:?}"
                );
            }
        }
    }
}
