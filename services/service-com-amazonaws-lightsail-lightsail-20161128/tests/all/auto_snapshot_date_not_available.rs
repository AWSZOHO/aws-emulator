// SPDX-License-Identifier: CC0-1.0

//! How Lightsail refuses a request that ADDRESSES one automatic snapshot — by
//! the resource it was taken of and the UTC date it was taken on — for a date
//! that resource holds no copy of, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: a resource that resolves but holds no copy taken on the
//! requested date is refused as the modelled `InvalidInputException` — HTTP 400,
//! the exception's own name in the body's `code` — whose message is the
//! auto-snapshot family's own sentence `The autoSnapshot is not available for
//! <resourceName> in <date>.`, closed by the envelope the SDK layer in front of
//! Lightsail states around a failed call. A copy that is not there is not a
//! RESOURCE that is not there: the resource-addressed `NotFoundException`
//! envelope belongs to the name that resolves to nothing
//! (`add_on_absent_resource_refusal.rs`), and the refusal here changes nothing —
//! the copies the resource does hold, its add-on and the resources the refused
//! call would have created are all exactly as they were.
//!
//! The rows span what the rule generalises over: every door that addresses such
//! a copy (the delete that addresses one directly, and the copy and the two
//! restores that address one as their source), both kinds of resource a copy is
//! taken of, and every reason a date addresses no copy — a day before the
//! resource existed, a day after, a value that is no day of the calendar at all,
//! a resource whose add-on has taken nothing, and a date whose copy an earlier
//! call already deleted.

use serde_json::{json, Value};
use service_common::query_error_envelope::is_request_id;

// The harness, the wire error code and the automatic snapshot fixtures this test
// target already exposes: this suite drives the service through the same front
// door and builds its copies the same way rather than keeping second copies of
// either.
use crate::auto_snapshots::{
    auto_snapshot_request, copies, create, utc_date_of, wait_for_success, Kind,
};
use crate::instance_lifecycle::{error_code, Emulator};
use crate::resource_add_ons::add_ons;

/// The Region every resource of this suite lives in, and the zone inside it the
/// shared fixture builder creates them in.
const REGION: &str = "us-east-1";
/// See [`REGION`].
const ZONE: &str = "us-east-1a";

/// A small plan, for the instance the restore door would create: nothing about it
/// selects an automatic snapshot.
const BUNDLE: &str = "nano_3_0";

/// The size of every disk this suite creates, and of the one a refused restore
/// would have created.
const SIZE_IN_GB: i64 = 8;

/// The modelled `AddOnType` of the add-on that takes automatic snapshots.
const AUTO_SNAPSHOT_ADD_ON: &str = "AutoSnapshot";

/// The modelled `AddOnStatus` an enabled add-on reports.
const ENABLED: &str = "Enabled";

/// The wire error (awsJson `__type`) and the body `code` this refusal carries:
/// the modelled `InvalidInputException`, which every one of these operations
/// declares (`smithy_query(query="operation",operation="DeleteAutoSnapshot")`).
const INVALID_INPUT: &str = "InvalidInputException";

/// The fixed text that closes the envelope, after the id it states.
///
/// SOURCE: the recorded refusal of `DeleteAutoSnapshot` for a date the resource
/// holds no copy of, whose message ends `; Proxy: null)` — there being no proxy
/// in front of the call the answer is reported from, exactly as in the family's
/// unresolvable-name refusal (`add_on_absent_resource_refusal.rs`).
const ENVELOPE_TAIL: &str = "; Proxy: null)";

/// The fixed text of the whole refusal up to the id it states: the family's
/// sentence naming the resource and the date, then the envelope's service, status
/// and class.
///
/// SOURCE: the same recorded refusal. The only variable parts of the message are
/// the resource name and the date the request carried, and the id of the answer.
fn envelope_head(name: &str, date: &str) -> String {
    format!(
        "The autoSnapshot is not available for {name} in {date}. (Service: Lightsail; \
         Status Code: 400; Error Code: InvalidInputException; Request ID: "
    )
}

/// Assert that `status` and `body` are the refusal the family answers a date it
/// holds no copy for with — the modelled `InvalidInputException` at HTTP 400, the
/// exception's own name as the body's class, and the family's sentence closed by
/// the SDK envelope — and answer the request id its message states.
///
/// `pub(crate)` because the sibling suites that drive one of these operations
/// past a date it holds no copy for assert the same refusal, and the recorded
/// wording has ONE statement in this test target: a suite about what an operation
/// DOES states the refusal through this rather than restating the sentence.
pub(crate) fn assert_no_copy_for_date(
    case: &str,
    operation: &str,
    status: u16,
    body: &Value,
    name: &str,
    date: &str,
) -> String {
    assert_eq!(
        status, 400,
        "case {case:?} through {operation}: expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        INVALID_INPUT,
        "case {case:?} through {operation}: expected the wire error {INVALID_INPUT}, got {body:?}"
    );
    assert_eq!(
        body["code"].as_str(),
        Some(INVALID_INPUT),
        "case {case:?} through {operation}: expected the exception's own name as the body \
         class, got {body:?}"
    );
    let message = body["message"].as_str().unwrap_or("<no message>").to_string();
    let head = envelope_head(name, date);
    let stated = message
        .strip_prefix(&head)
        .and_then(|rest| rest.strip_suffix(ENVELOPE_TAIL))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} through {operation}: expected {head:?}<request id>\
                 {ENVELOPE_TAIL:?}, got {message:?}"
            )
        })
        .to_string();
    assert!(
        is_request_id(&stated),
        "case {case:?} through {operation}: expected the message to state an id of the form \
         AWS names a request in, got {stated:?}"
    );
    stated
}

/// A door that addresses one automatic snapshot of a resource by a date.
///
/// SOURCE: the modelled inputs that carry a date addressing such a copy —
/// `DeleteAutoSnapshot$date`, and the `restoreDate` of `CopySnapshot`,
/// `CreateDiskFromSnapshot` and `CreateInstancesFromSnapshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    /// `DeleteAutoSnapshot`, which addresses the copy itself.
    Delete,
    /// `CopySnapshot`, which copies it into a manual snapshot.
    Copy,
    /// The restore of the kind of resource the copy was taken of:
    /// `CreateDiskFromSnapshot` for a disk, `CreateInstancesFromSnapshot` for an
    /// instance.
    Restore,
}

/// Every door, so a table covers all of them.
const DOORS: &[Door] = &[Door::Delete, Door::Copy, Door::Restore];

/// The operation and the request `door` addresses the copy of `name` dated
/// `date` with, naming whatever it would create after `nth` so no two rows
/// collide.
fn addressed(door: Door, kind: Kind, name: &str, date: &str, nth: usize) -> (&'static str, Value) {
    match (door, kind) {
        (Door::Delete, _) => (
            "DeleteAutoSnapshot",
            json!({"resourceName": name, "date": date}),
        ),
        (Door::Copy, _) => (
            "CopySnapshot",
            json!({
                "targetSnapshotName": format!("no-copy-target-{nth}"),
                "sourceRegion": REGION,
                "sourceResourceName": name,
                "restoreDate": date,
            }),
        ),
        (Door::Restore, Kind::Disk) => (
            "CreateDiskFromSnapshot",
            json!({
                "diskName": format!("no-copy-disk-{nth}"),
                "availabilityZone": ZONE,
                "sizeInGb": SIZE_IN_GB,
                "sourceDiskName": name,
                "restoreDate": date,
            }),
        ),
        (Door::Restore, Kind::Instance) => (
            "CreateInstancesFromSnapshot",
            json!({
                "instanceNames": [format!("no-copy-instance-{nth}")],
                "availabilityZone": ZONE,
                "bundleId": BUNDLE,
                "sourceInstanceName": name,
                "restoreDate": date,
            }),
        ),
    }
}

/// The names `addressed` gives what a row's call would have created, so a case
/// can assert that nothing was.
fn would_create(door: Door, kind: Kind, nth: usize) -> Option<(&'static str, String, String)> {
    match (door, kind) {
        (Door::Delete, _) => None,
        (Door::Copy, Kind::Disk) => Some((
            "GetDiskSnapshot",
            "diskSnapshotName".to_string(),
            format!("no-copy-target-{nth}"),
        )),
        (Door::Copy, Kind::Instance) => Some((
            "GetInstanceSnapshot",
            "instanceSnapshotName".to_string(),
            format!("no-copy-target-{nth}"),
        )),
        (Door::Restore, Kind::Disk) => Some((
            "GetDisk",
            "diskName".to_string(),
            format!("no-copy-disk-{nth}"),
        )),
        (Door::Restore, Kind::Instance) => Some((
            "GetInstance",
            "instanceName".to_string(),
            format!("no-copy-instance-{nth}"),
        )),
    }
}

/// The dates a resource holds no copy of, and why each addresses none.
///
/// The modelled `AutoSnapshotDate` pattern `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` admits
/// any four digits, two digits and two digits, so a value that is no day of the
/// calendar reaches the handler and names no copy either.
const ABSENT_DATES: &[(&str, &str)] = &[
    ("a day long before the resource existed", "2000-01-01"),
    ("a day far after it existed", "2099-12-31"),
    ("a date that is no day of the calendar", "2026-13-45"),
    ("the zero date the pattern admits", "0000-00-00"),
];

/// RULE: whichever door addresses it and whichever kind of resource it would
/// have been taken of, a date the resource holds no automatic snapshot of is
/// refused as the modelled `InvalidInputException` carrying the family's sentence
/// and the SDK envelope — and the refused call creates nothing.
#[tokio::test]
async fn every_door_refuses_a_date_the_resource_holds_no_copy_of() {
    let emulator = Emulator::new();

    // One resource of each kind, neither carrying the add-on, so neither holds a
    // copy of any date at all.
    let fixtures = [
        (Kind::Disk, "no-copy-disk-source"),
        (Kind::Instance, "no-copy-instance-source"),
    ];
    for (kind, name) in fixtures {
        create(&emulator, kind, name, &[], SIZE_IN_GB).await;
    }

    let mut nth = 0;
    let mut every_id: Vec<String> = Vec::new();
    for (kind, name) in fixtures {
        for (reason, date) in ABSENT_DATES {
            for door in DOORS {
                let case = format!("{reason} of a {}", kind.resource_type());
                let (operation, request) = addressed(*door, kind, name, date, nth);
                let (status, body, reported) = emulator
                    .call_naming_its_request(operation, request)
                    .await;
                let stated =
                    assert_no_copy_for_date(&case, operation, status, &body, name, date);
                // One call, one identifier: the words of the refusal state the id
                // the answer itself reports, so a client that parses the message
                // for the request to log finds the value the header names.
                assert_eq!(
                    reported.as_deref(),
                    Some(stated.as_str()),
                    "case {case:?} through {operation}: expected the message to state the id \
                     the response reports, got {reported:?} in the header and {stated:?} in \
                     the message"
                );
                every_id.push(stated);

                // The refused call created nothing: what it would have created is
                // not there to read.
                if let Some((reader, member, created)) = would_create(*door, kind, nth) {
                    let mut body = serde_json::Map::new();
                    body.insert(member, json!(created));
                    let (status, read) = emulator.call(reader, Value::Object(body)).await;
                    assert_eq!(
                        status, 400,
                        "case {case:?} through {operation}: a refused call creates nothing, \
                         got {status} {read:?} from {reader}"
                    );
                }
                nth += 1;
            }
            // And the resource it named still holds no copy, so no door took one.
            let held = copies(&emulator, name).await;
            assert!(
                held.is_empty(),
                "case {reason:?}: expected the refusals to take no copy, got {held:?}"
            );
        }
    }

    // Every refusal names its OWN call: the id belongs to the answer, so no two
    // of them state one id.
    let distinct: std::collections::BTreeSet<&String> = every_id.iter().collect();
    assert_eq!(
        distinct.len(),
        every_id.len(),
        "case \"the ids the refusals state\": expected each answer to name its own request, got \
         {every_id:?}"
    );
}

/// RULE (the other side): the refusal is about the DATE, not about holding no
/// copies — the date a resource DOES hold a copy of is served, every other date
/// is refused, and a date whose copy the serving call deleted is refused from
/// then on, with the copies the resource still holds and its add-on untouched.
#[tokio::test]
async fn the_date_a_resource_does_hold_is_served_and_every_other_is_refused() {
    let emulator = Emulator::new();
    let case = "a disk whose add-on has taken one copy";
    let name = "no-copy-held-disk";
    create(
        &emulator,
        Kind::Disk,
        name,
        &[auto_snapshot_request(Some("08:00"))],
        SIZE_IN_GB,
    )
    .await;
    // The copy the clock owes, settled, so the dates around it are the dates of
    // one copy this account really holds.
    let held = wait_for_success(&emulator, case, name).await;
    let held_date = held["date"]
        .as_str()
        .expect("every copy carries a date")
        .to_string();
    let held_secs = held["createdAt"].as_f64().unwrap_or_default();
    let day_secs = 24.0 * 60.0 * 60.0;
    let the_day_before = utc_date_of(held_secs - day_secs);
    let the_day_after = utc_date_of(held_secs + day_secs);

    // Every date but the one it holds, through the door that addresses the copy
    // itself and through one that addresses it as a source.
    let mut nth = 0;
    for (reason, date) in [
        ("the day before the copy it holds", &the_day_before),
        ("the day after the copy it holds", &the_day_after),
        ("a date that is no day of the calendar", &"2026-13-45".to_string()),
    ] {
        for door in [Door::Delete, Door::Copy] {
            let (operation, request) = addressed(door, Kind::Disk, name, date, nth);
            let (status, body) = emulator.call(operation, request).await;
            assert_no_copy_for_date(reason, operation, status, &body, name, date);
            nth += 1;
        }
    }

    // None of that touched the copy the disk holds, or the add-on that took it.
    let still = copies(&emulator, name).await;
    assert_eq!(
        still,
        vec![held.clone()],
        "case {case:?}: expected the refusals to leave the held copy alone, got {still:?}"
    );
    let enabled = add_ons(&emulator, Kind::Disk, name).await;
    assert_eq!(
        enabled
            .iter()
            .find(|add_on| add_on["name"].as_str() == Some(AUTO_SNAPSHOT_ADD_ON))
            .and_then(|add_on| add_on["status"].as_str()),
        Some(ENABLED),
        "case {case:?}: expected the add-on still enabled, got {enabled:?}"
    );

    // The date it DOES hold is served — and from then on that date addresses no
    // copy either, in the same words and the same class.
    emulator
        .ok(
            "DeleteAutoSnapshot",
            json!({"resourceName": name, "date": held_date}),
        )
        .await;
    let left = copies(&emulator, name).await;
    assert!(
        left.is_empty(),
        "case {case:?}: expected the copy it held to be deleted, got {left:?}"
    );
    let (status, body) = emulator
        .call(
            "DeleteAutoSnapshot",
            json!({"resourceName": name, "date": held_date}),
        )
        .await;
    assert_no_copy_for_date(
        "a date whose copy was already deleted",
        "DeleteAutoSnapshot",
        status,
        &body,
        name,
        &held_date,
    );
}
