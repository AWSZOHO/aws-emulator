// SPDX-License-Identifier: CC0-1.0

//! What the report of the account's locked snapshots does with the snapshot ids a request
//! NAMES, end to end over the ec2Query wire through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rule under test: A DESCRIBE THAT NAMES ITS SUBJECT BY ID RESOLVES EVERY NAMED ID
//! AGAINST THE RECORDS OF THE SUBJECT IT REPORTS, AND REFUSES AN ID THAT RESOLVES NONE WITH
//! THAT SUBJECT'S OWN NOT-FOUND CODE. The subject here is the LOCK — "the IDs of the snapshots
//! for which to view the lock status" (`DescribeLockedSnapshotsRequest$SnapshotIds`) — so a
//! named snapshot the account holds no lock record for is refused HTTP 400
//! `SnapshotLockNotFound`, the code the unlock of such a snapshot already answers, rather than
//! served a page the row is silently missing from. The two narrowing members are NOT
//! resolution: a `lock-state` filter and a page size narrow the locks the account holds, so a
//! named lock they exclude is still a lock, and a request that names no id asks about no
//! particular snapshot.
//!
//! The rows span what the rule generalises over rather than the one case a caller hits: how a
//! named snapshot comes to hold no lock (never locked, or unlocked again), whether it is named
//! alone or beside a lock that does resolve, which narrowing member the request carries beside
//! the ids, and — on the served half — which `LockState` the resolved lock is in, the expired
//! one included, because an expired lock is still a record. The refusal classes are ordered
//! too: an id the account holds no SNAPSHOT for is answered by the snapshot's own code, not by
//! the lock's.

use super::ec2_query::{element, elements, error_code, error_message, filters};
use super::snapshot_lock_lifecycle::{expiration_date, ok, op, snapshot, REFUSAL_STATUS};
use super::volume_lifecycle::p;

use smithy_server_runtime::MultiServiceRouter;

/// EC2's code for a snapshot the request named that no lock record holds. Spelled out here
/// rather than imported from the crate under test, so a wrong constant in the implementation
/// cannot make these rows pass.
const SNAPSHOT_LOCK_NOT_FOUND: &str = "SnapshotLockNotFound";

/// EC2's code for a snapshot id the account holds no snapshot for at all.
const INVALID_SNAPSHOT_ID_NOT_FOUND: &str = "InvalidSnapshot.NotFound";

/// A well-formed snapshot id the account holds no snapshot for.
const UNHELD_SNAPSHOT_ID: &str = "snap-0123456789abcdef0";

/// The `LockMode` values `LockSnapshotRequest$LockMode` publishes.
const GOVERNANCE: &str = "governance";
const COMPLIANCE: &str = "compliance";

/// EC2's sentence for a named snapshot no lock holds: fixed text around the id the REQUEST
/// named, the trailing full stop included.
fn not_locked_message(snapshot_id: &str) -> String {
    format!("The specified snapshot '{snapshot_id}' is not locked.")
}

/// A fresh snapshot of the account, locked as `members` asks, as its id.
async fn locked_snapshot(
    case: &str,
    router: &MultiServiceRouter,
    members: &[(String, String)],
) -> String {
    let snapshot_id = snapshot(case, router).await;
    let mut params = vec![p("SnapshotId", &snapshot_id)];
    params.extend(members.iter().cloned());
    let locked = ok(case, router, "LockSnapshot", &params).await;
    assert_eq!(
        element(&locked, "snapshotId").as_deref(),
        Some(snapshot_id.as_str()),
        "case {case:?}: the lock must answer for the snapshot the request named, got {locked}"
    );
    snapshot_id
}

/// One row of the refusal table: the case, the members the report carries, the id the refusal
/// must name, and the code it must answer.
type RefusalRow = (&'static str, Vec<(String, String)>, String, &'static str);

/// One row of the served table: the case, the members the lock is taken with, and the
/// `LockState` every reader of that lock must report.
type LockRow = (&'static str, Vec<(String, String)>, &'static str);

/// The snapshot ids a report answered, sorted, so a row can compare them as a set.
fn reported(body: &str) -> Vec<String> {
    let mut ids = elements(body, "snapshotId");
    ids.sort();
    ids
}

/// RULE: every snapshot id the report NAMES has to resolve to a lock record, and one that
/// resolves none is refused with the lock's own not-found code and sentence — whatever else
/// the request carries, and whatever the account holds.
#[tokio::test]
async fn a_named_snapshot_that_holds_no_lock_is_refused_rather_than_left_out() {
    let (router, _engine) = super::ec2_query::emulator();

    // Two snapshots a lock holds, so every refusal below is about the id that resolves NO
    // lock rather than about the account holding none.
    let governed = locked_snapshot(
        "a snapshot held by a governance-mode lock",
        &router,
        &[p("LockMode", GOVERNANCE), p("LockDuration", "30")],
    )
    .await;
    let expired = locked_snapshot(
        "a snapshot whose lock the clock has run out",
        &router,
        &[p("LockMode", GOVERNANCE), p("ExpirationDate", expiration_date(-1))],
    )
    .await;

    // A snapshot nothing has ever locked, and one whose lock was taken off again: two ways to
    // hold no lock record, which is the one thing the rule asks about.
    let never_locked = snapshot("a snapshot nothing has locked", &router).await;
    let unlocked_again = locked_snapshot(
        "a snapshot unlocked again",
        &router,
        &[p("LockMode", GOVERNANCE), p("LockDuration", "30")],
    )
    .await;
    ok(
        "a snapshot unlocked again",
        &router,
        "UnlockSnapshot",
        &[p("SnapshotId", &unlocked_again)],
    )
    .await;

    // (case, the members the report carries, the id the refusal must name, the code it must
    // answer)
    let rows: Vec<RefusalRow> = vec![
        (
            "a snapshot nothing has ever locked",
            vec![p("SnapshotId.1", &never_locked)],
            never_locked.clone(),
            SNAPSHOT_LOCK_NOT_FOUND,
        ),
        (
            "a snapshot whose lock was taken off again",
            vec![p("SnapshotId.1", &unlocked_again)],
            unlocked_again.clone(),
            SNAPSHOT_LOCK_NOT_FOUND,
        ),
        (
            "an unlocked snapshot named beside a lock that does resolve",
            vec![
                p("SnapshotId.1", &governed),
                p("SnapshotId.2", &never_locked),
            ],
            never_locked.clone(),
            SNAPSHOT_LOCK_NOT_FOUND,
        ),
        (
            "an unlocked snapshot named beside a filter that would select the other lock",
            {
                let mut members = vec![p("SnapshotId.1", &never_locked)];
                members.extend(filters(&[("lock-state", &[GOVERNANCE])]));
                members
            },
            never_locked.clone(),
            SNAPSHOT_LOCK_NOT_FOUND,
        ),
        (
            "an unlocked snapshot named with a page size",
            vec![p("SnapshotId.1", &unlocked_again), p("MaxResults", "5")],
            unlocked_again.clone(),
            SNAPSHOT_LOCK_NOT_FOUND,
        ),
        (
            // The classes are ORDERED: "this account holds no such snapshot" is answered by
            // the snapshot's own code, before any id is asked whether it holds a lock.
            "a snapshot the account does not hold, named beside an unlocked one",
            vec![
                p("SnapshotId.1", UNHELD_SNAPSHOT_ID),
                p("SnapshotId.2", &never_locked),
            ],
            UNHELD_SNAPSHOT_ID.to_string(),
            INVALID_SNAPSHOT_ID_NOT_FOUND,
        ),
    ];

    for (case, members, named, expected_code) in rows {
        let (status, body) = op(&router, "DescribeLockedSnapshots", &members).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected the code {expected_code:?}, got {body}"
        );
        assert!(
            error_message(&body).contains(named.as_str()),
            "case {case:?}: expected the refusal to name {named:?}, got {body}"
        );
        if expected_code == SNAPSHOT_LOCK_NOT_FOUND {
            assert_eq!(
                error_message(&body),
                not_locked_message(&named),
                "case {case:?}: expected EC2's sentence for a snapshot no lock holds, got {body}"
            );
        }
    }

    // A refused read is still a read: the locks the account holds are exactly the ones it held
    // before the rows ran.
    let described = ok("after the refusals", &router, "DescribeLockedSnapshots", &[]).await;
    let mut expected = vec![governed.clone(), expired.clone()];
    expected.sort();
    assert_eq!(
        reported(&described),
        expected,
        "the refused reports must have changed no lock, got {described}"
    );
}

/// RULE, the other half: a named id that DOES resolve a lock is reported whichever state the
/// clock puts that lock in, several named ids are all reported, a request that names none
/// reports every lock of the account, and a filter only NARROWS what the named ids resolved.
#[tokio::test]
async fn the_locks_the_request_names_are_reported_and_a_filter_only_narrows_them() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the lock members, the `LockState` every reader must report) — one row per state
    // the modelled `LockState` publishes.
    let rows: Vec<LockRow> = vec![
        (
            "a governance-mode lock",
            vec![p("LockMode", GOVERNANCE), p("LockDuration", "30")],
            "governance",
        ),
        (
            "a compliance-mode lock past its cooling-off period",
            vec![p("LockMode", COMPLIANCE), p("LockDuration", "30")],
            "compliance",
        ),
        (
            "a compliance-mode lock inside its cooling-off period",
            vec![
                p("LockMode", COMPLIANCE),
                p("LockDuration", "30"),
                p("CoolOffPeriod", "24"),
            ],
            "compliance-cooloff",
        ),
        (
            "a lock whose span has already run out",
            vec![p("LockMode", GOVERNANCE), p("ExpirationDate", expiration_date(-1))],
            "expired",
        ),
    ];

    let mut held: Vec<String> = Vec::new();
    for (case, members, lock_state) in &rows {
        let snapshot_id = locked_snapshot(case, &router, members).await;
        let described = ok(
            case,
            &router,
            "DescribeLockedSnapshots",
            &[p("SnapshotId.1", &snapshot_id)],
        )
        .await;
        assert_eq!(
            reported(&described),
            vec![snapshot_id.clone()],
            "case {case:?}: expected the named lock to be reported, got {described}"
        );
        assert_eq!(
            element(&described, "lockState").as_deref(),
            Some(*lock_state),
            "case {case:?}: expected the lock state {lock_state:?}, got {described}"
        );

        // A filter NARROWS rather than resolves: a named lock the filter excludes is still a
        // lock, so the report is served and simply carries no row.
        let other_state = if *lock_state == "expired" {
            "governance"
        } else {
            "expired"
        };
        let narrowed = ok(
            case,
            &router,
            "DescribeLockedSnapshots",
            &{
                let mut members = vec![p("SnapshotId.1", &snapshot_id)];
                members.extend(filters(&[("lock-state", &[other_state])]));
                members
            },
        )
        .await;
        assert!(
            reported(&narrowed).is_empty(),
            "case {case:?}: the filter {other_state:?} must narrow the named lock away rather \
             than refuse it, got {narrowed}"
        );

        held.push(snapshot_id);
    }

    // Every named lock at once, and a request that names none: both report the whole set.
    let mut expected = held.clone();
    expected.sort();
    let by_id = ok(
        "every lock named at once",
        &router,
        "DescribeLockedSnapshots",
        &held
            .iter()
            .enumerate()
            .map(|(index, snapshot_id)| p(&format!("SnapshotId.{}", index + 1), snapshot_id))
            .collect::<Vec<_>>(),
    )
    .await;
    assert_eq!(
        reported(&by_id),
        expected,
        "expected every named lock to be reported, got {by_id}"
    );
    let all = ok("no id named", &router, "DescribeLockedSnapshots", &[]).await;
    assert_eq!(
        reported(&all),
        expected,
        "a report that names no id reports every lock of the account, got {all}"
    );
}
