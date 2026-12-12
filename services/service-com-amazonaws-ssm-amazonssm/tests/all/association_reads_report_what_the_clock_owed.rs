// SPDX-License-Identifier: CC0-1.0

//! What a read of a State Manager association reports when the clock ALREADY OWES that
//! association a run: `ListAssociations` and `DescribeAssociation` answering for an association
//! a version has just been applied to, whose re-application State Manager was due to dispatch
//! before either call arrived.
//!
//! RULE: a read of an association reports every transition the clock already owed it at the
//! instant the read is served — the run State Manager owes the version a call has applied —
//! whether or not anybody read in between, so two reads of one association taken a moment apart
//! cannot report it differently, and which of them reports the transition is not decided by how
//! fast the host runs.
//!
//! Every case goes through the front door a client uses, over the dispatch
//! [`crate::state_manager_associations`] publishes, so this suite shares one calling convention
//! and one reading of the store with the create, update and listing suites.
//!
//! The suite is a table. Each row is one READ a client can take of the association — the whole
//! listing, a listing narrowed to the association's own id, a listing serving one association to
//! a page, the describe of the association and the describe of the version in force — rather
//! than the one read a recorded unit happened to take; every row is read against the same
//! arrangement and must report the same association.
//!
//! Nothing here sleeps, waits on the wall clock or rests on how fast the host runs: the instant
//! the dispatch is owed at is WRITTEN through the store
//! ([`crate::state_manager_associations::make_owed_dispatches_due`]), clear of the instant the
//! run it starts is owed to finish at, and the spans the create and the update owed are brought
//! to their end the same way
//! ([`crate::state_manager_associations::settle_created_associations`]).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{associations, ComAmazonawsSsmAmazonssmState};
use smithy_server_runtime::MultiServiceRouter;

use crate::instance_association_status::seed_nodes;
use crate::state_manager_associations::{
    call, created, described, make_owed_dispatches_due, service, settle_created_associations,
    AGENT, NODE, REGION,
};

/// How far a reported instant may stand from the one this service was asked to report: the
/// instant on the wire is TRUNCATED to the millisecond it falls in (`state::wire_instant`), so
/// a value a millisecond short of the stored instant is the same instant reported, and nothing
/// finer is part of it. A tolerance on the VALUE, not on how long anything took.
const WIRE_INSTANT_TOLERANCE_SECONDS: f64 = 0.002;

/// One read of the association, and where its answer reports the instant that association's
/// last finished run completed at.
struct Read {
    case: &'static str,
    operation: &'static str,
    /// The request it carries, with the association's own id where the read takes one.
    request: fn(&str) -> Value,
    /// The `LastExecutionDate` its answer reports for the association of that id.
    reported_date: fn(&Value, &str) -> Value,
}

/// The `LastExecutionDate` a LISTING reports for the association of `association_id`.
fn date_in_listing(answered: &Value, association_id: &str) -> Value {
    answered["Associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|association| association["AssociationId"] == json!(association_id))
        .map(|association| association["LastExecutionDate"].clone())
        .unwrap_or(Value::Null)
}

/// The same member of a DESCRIBE's answer.
fn date_in_description(answered: &Value, _association_id: &str) -> Value {
    answered["AssociationDescription"]["LastExecutionDate"].clone()
}

/// One row per read a client can take of one association.
fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "the whole listing",
            operation: "ListAssociations",
            request: |_| json!({}),
            reported_date: date_in_listing,
        },
        Read {
            case: "a listing narrowed to the association's own id",
            operation: "ListAssociations",
            request: |id| {
                json!({"AssociationFilterList": [{"key": "AssociationId", "value": id}]})
            },
            reported_date: date_in_listing,
        },
        Read {
            case: "a listing serving one association to a page",
            operation: "ListAssociations",
            request: |_| json!({"MaxResults": 1}),
            reported_date: date_in_listing,
        },
        Read {
            case: "the describe of the association",
            operation: "DescribeAssociation",
            request: |id| json!({"AssociationId": id}),
            reported_date: date_in_description,
        },
        Read {
            case: "the describe of the version in force",
            operation: "DescribeAssociation",
            request: |id| json!({"AssociationId": id, "AssociationVersion": "$LATEST"}),
            reported_date: date_in_description,
        },
    ]
}

/// An association that has settled, to which a version has since been applied, whose
/// re-application State Manager is ALREADY due to dispatch and has not dispatched.
///
/// Answers the association's id and the instant that dispatch is owed at, so a case can say
/// which run a read must report without reading one run's values back out of the answer.
async fn with_an_owed_dispatch(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    create: &Value,
) -> (String, SystemTime) {
    let description = created(router, "the association a version is applied to", create).await;
    let association_id = description["AssociationId"]
        .as_str()
        .unwrap_or("<unset>")
        .to_string();
    // The spans the create owed are brought to their end through the store, so the association
    // has settled on the result of the run its create dispatched before anything is applied to
    // it.
    settle_created_associations(engine);

    // "When you update an association, the association immediately runs against the specified
    // targets" (`UpdateAssociation`). That run is State Manager's own work rather than the
    // call's, so what the call writes is WHEN it is owed.
    let (status, parsed) = call(
        router,
        "UpdateAssociation",
        &json!({"AssociationId": &association_id, "ScheduleExpression": "rate(2 hours)"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the update must be served, got {status} with {parsed:?}"
    );
    // The version the update appended is no longer being put in place either, so the only
    // transition left outstanding is the dispatch.
    settle_created_associations(engine);
    // Which is now OWED and undone: nothing has read since the update, and only a read, or the
    // clock through one, dispatches it.
    let (owed, owed_at) = make_owed_dispatches_due(engine);
    assert_eq!(
        owed, 1,
        "the update must have asked State Manager for a run, got {owed} association(s) owed one"
    );
    (association_id, owed_at)
}

/// How many runs the store holds for `association_id`, the instant its latest run was
/// dispatched at and the dispatch it still owes — read from the store, the one place those are
/// written.
fn run_history(
    engine: &Arc<engine::InMemoryEngine>,
    association_id: &str,
) -> (usize, Option<SystemTime>, Option<SystemTime>) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let store = state.lock();
    let held = store
        .association(REGION, association_id)
        .expect("the create persisted the association");
    (
        held.executions.len(),
        held.executions.last().map(|run| run.started_at),
        held.dispatch_due,
    )
}

/// `at` as the epoch seconds a response reports an instant in.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// The create every row above is read against: an association with a schedule and no targets,
/// so the runs it is owed reach no node and the reading is the association's own.
fn an_association_with_a_schedule() -> Value {
    json!({"Name": AGENT, "ScheduleExpression": "rate(12 hours)"})
}

/// `at` as the instant `reported` names, within the millisecond this service states one to.
fn assert_reports_instant(case: &str, reported: &Value, at: SystemTime, answered: &Value) {
    let expected = epoch_seconds(at);
    let seconds = reported.as_f64().unwrap_or(f64::NAN);
    assert!(
        (seconds - expected).abs() < WIRE_INSTANT_TOLERANCE_SECONDS,
        "case {case:?}: expected the instant {expected}, got {reported:?} from {answered:?}"
    );
}

/// Every read of the association reports the run the clock already owed it — and the store
/// holds that run afterwards, dispatched at the instant it was owed at and owing nothing
/// further.
#[tokio::test]
async fn every_read_reports_the_run_the_clock_already_owed() {
    for row in reads() {
        let (router, engine) = service();
        let (association_id, owed_at) =
            with_an_owed_dispatch(&router, &engine, &an_association_with_a_schedule()).await;

        let (status, answered) = call(&router, row.operation, &(row.request)(&association_id)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from {}, got {status} with {answered:?}",
            row.case, row.operation
        );

        // The read materialised exactly what was due: the run State Manager owed, stamped with
        // the instant it was owed at rather than the instant this read happened to arrive, and
        // nothing further owed.
        let (executions, dispatched_at, still_owed) = run_history(&engine, &association_id);
        assert_eq!(
            executions, 2,
            "case {:?}: expected the run the create dispatched and the run the clock owed, got \
             {executions}",
            row.case
        );
        assert_eq!(
            dispatched_at,
            Some(owed_at),
            "case {:?}: expected the run to be stamped with the instant it was owed at, got \
             {dispatched_at:?}",
            row.case
        );
        assert!(
            still_owed.is_none(),
            "case {:?}: expected nothing further owed once the run was dispatched, got \
             {still_owed:?}",
            row.case
        );

        // And the read REPORTS that run: a run that has finished finished the span after its
        // dispatch the clock owes its completion at
        // (`associations::ASSOCIATION_EXECUTION_DELAY`).
        let reported = (row.reported_date)(&answered, &association_id);
        assert_reports_instant(
            row.case,
            &reported,
            owed_at + associations::ASSOCIATION_EXECUTION_DELAY,
            &answered,
        );

        // So a describe taken AFTER it reports the same association: the two reads cannot
        // disagree about the run, whichever of them the transition came due before.
        let later = described(&router, row.case, &json!({"AssociationId": &association_id})).await;
        assert_eq!(
            later["LastExecutionDate"], reported,
            "case {:?}: expected the describe to report the same instant, got {later:?}",
            row.case
        );
        assert_eq!(
            later["Overview"]["Status"],
            json!("Success"),
            "case {:?}: expected the status a finished run gives the association, got {later:?}",
            row.case
        );
        assert_eq!(
            later["Overview"]["DetailedStatus"],
            json!("Success"),
            "case {:?}: expected the detail of a finished run, got {later:?}",
            row.case
        );
    }
}

/// The two reports a NODE is the subject of read the same materialised store: the run the clock
/// owed is dispatched by whichever of them is asked first, and both then name the same
/// association version on that node — the effective-association report, whose own projection
/// carries no member the run moves, and the status report, which reports the run itself.
#[tokio::test]
async fn the_node_reports_read_the_materialised_store() {
    let case = "the node's effective-association report";
    let (router, engine) = service();
    // The node has to be REGISTERED for either report to resolve it, and the association has to
    // select it for the run it is owed to reach it.
    seed_nodes(&engine);
    let (association_id, owed_at) = with_an_owed_dispatch(
        &router,
        &engine,
        &json!({"Name": AGENT, "Targets": [{"Key": "InstanceIds", "Values": [NODE]}]}),
    )
    .await;

    // The effective-association report is asked FIRST, so it is the read the owed dispatch
    // falls to.
    let (status, answered) = call(
        &router,
        "DescribeEffectiveInstanceAssociations",
        &json!({"InstanceId": NODE}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeEffectiveInstanceAssociations, got \
         {status} with {answered:?}"
    );
    let effective = answered["Associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|association| association["AssociationId"] == json!(association_id))
        .unwrap_or(Value::Null);
    assert_eq!(
        effective["AssociationVersion"],
        json!("2"),
        "case {case:?}: expected the version in force on the node, got {answered:?}"
    );
    assert!(
        effective["Content"].as_str().is_some_and(|content| !content.is_empty()),
        "case {case:?}: expected the content of the document the node applies, got {answered:?}"
    );

    // It materialised the run State Manager owed, the way every other reader of an association
    // does.
    let (executions, dispatched_at, still_owed) = run_history(&engine, &association_id);
    assert_eq!(
        executions, 2,
        "case {case:?}: expected the run the create dispatched and the run the clock owed, got \
         {executions}"
    );
    assert_eq!(
        dispatched_at,
        Some(owed_at),
        "case {case:?}: expected the run to be stamped with the instant it was owed at, got \
         {dispatched_at:?}"
    );
    assert!(
        still_owed.is_none(),
        "case {case:?}: expected nothing further owed once the run was dispatched, got \
         {still_owed:?}"
    );

    // And the status report, taken after it, reports that very run on the node: the instant it
    // was dispatched at, and the result it finished with.
    let status_case = "the node's association-status report";
    let (status, answered) = call(
        &router,
        "DescribeInstanceAssociationsStatus",
        &json!({"InstanceId": NODE}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {status_case:?}: expected HTTP 200 from DescribeInstanceAssociationsStatus, got \
         {status} with {answered:?}"
    );
    let entry = answered["InstanceAssociationStatusInfos"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|info| info["AssociationId"] == json!(association_id))
        .unwrap_or(Value::Null);
    assert_eq!(
        entry["AssociationVersion"],
        json!("2"),
        "case {status_case:?}: expected the version the node is applying, got {answered:?}"
    );
    assert_reports_instant(status_case, &entry["ExecutionDate"], owed_at, &answered);
    assert_eq!(
        entry["Status"],
        json!("Success"),
        "case {status_case:?}: expected the result the finished run reached the node with, got \
         {answered:?}"
    );
    assert_eq!(
        entry["DetailedStatus"],
        json!("Success"),
        "case {status_case:?}: expected the detail of that finished run, got {answered:?}"
    );
}
