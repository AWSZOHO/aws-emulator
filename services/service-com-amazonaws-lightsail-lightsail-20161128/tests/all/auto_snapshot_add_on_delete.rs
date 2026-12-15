// SPDX-License-Identifier: CC0-1.0

//! `forceDeleteAddOns` on `DeleteInstance` and `DeleteDisk` — what a delete does
//! with the automatic snapshots the deleted resource's add-on had taken — driven
//! over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed. Every resource a case deletes was created through the API and every
//! copy it asserts on was taken by the add-on's own schedule — no case reaches
//! into the store.
//!
//! The rule under test: the member is "a Boolean value to indicate whether to
//! delete all add-ons" for the resource the call deletes (the modelled
//! `DeleteInstanceRequest$forceDeleteAddOns` and
//! `DeleteDiskRequest$forceDeleteAddOns`), and a resource that carries an add-on
//! is deleted ONLY by a delete that asks for the add-ons (the guard
//! `add_on_delete_guard.rs` pins). Such a delete takes what that resource's
//! add-on produced with it: the automatic snapshots its schedule took.
//! Afterwards the name addresses nothing — from either door that addresses a
//! resource's copies — no further copy is taken of a resource the account no
//! longer holds, and a resource created under that name starts with none,
//! whichever of the two kinds that resource is, since a Lightsail name is unique
//! per resource type. A delete that does NOT ask is refused and changes nothing,
//! the copies included.
//!
//! The rows differ along what the rule generalises over: the KIND of resource the
//! add-on was enabled on, the value of the flag (absent, `false`, `true`), the
//! Availability Zone — and so the region — the resource was in, the daily hour
//! the add-on carries (named, and left to the service to choose), the size of the
//! disk, and the form of the name.

use std::time::Duration;

use serde_json::{json, Value};

// The automatic snapshot fixtures a sibling suite publishes, and that suite's
// own harness and error-code reader: this suite drives the service through the
// same front door and builds its copies the same way rather than keeping second
// copies of either.
use crate::auto_snapshots::{auto_snapshot_request, copies, wait_for_success, Kind, NO_COPY_WAIT};
use crate::instance_lifecycle::{error_code, Emulator};

/// A Linux/Unix blueprint and the smallest plan: neither selects anything about
/// the automatic snapshot add-on.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";

/// The terminal `OperationStatus` an entry for finished work reports.
const SUCCEEDED: &str = "Succeeded";

/// One resource whose add-on has taken a copy, and the delete that is sent for
/// it.
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    /// The zone the resource is created in, which is where every entry logged
    /// for it — the delete's own, and a deletion of one of its kept copies — is
    /// located.
    zone: &'static str,
    /// The daily hour asked of the add-on, or `None` to leave the hour to the
    /// service.
    hour: Option<&'static str>,
    /// The size of the disk a disk row creates; ignored by an instance row.
    size_in_gb: i64,
    /// What the delete sends for `forceDeleteAddOns`: `None` leaves the member
    /// out of the request altogether.
    force_delete_add_ons: Option<bool>,
}

impl Row {
    /// Whether this row's delete ASKS for the resource's add-ons to be deleted,
    /// which is the only delete a resource carrying one is served at all.
    fn asks_for_the_add_ons(&self) -> bool {
        self.force_delete_add_ons.unwrap_or(false)
    }

    /// The delete operation and the member it names the resource by.
    fn delete(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::Instance => ("DeleteInstance", "instanceName"),
            Kind::Disk => ("DeleteDisk", "diskName"),
        }
    }

    /// The read that answers the resource itself, and the member it names it by.
    fn read(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::Instance => ("GetInstance", "instanceName"),
            Kind::Disk => ("GetDisk", "diskName"),
        }
    }
}

/// The table: every combination of the resource kind and the three values the
/// flag can arrive as, each in its own zone, under its own name and at its own
/// add-on hour.
const ROWS: &[Row] = &[
    Row {
        case: "an instance deleted with no forceDeleteAddOns member",
        kind: Kind::Instance,
        name: "keep-add-on-instance",
        zone: "us-east-1a",
        hour: Some("06:00"),
        size_in_gb: 0,
        force_delete_add_ons: None,
    },
    Row {
        case: "an instance deleted with forceDeleteAddOns false",
        kind: Kind::Instance,
        name: "keep_add_on_instance_2",
        zone: "eu-west-1c",
        hour: Some("23:00"),
        size_in_gb: 0,
        force_delete_add_ons: Some(false),
    },
    Row {
        case: "an instance deleted with forceDeleteAddOns true",
        kind: Kind::Instance,
        name: "force-add-on-instance",
        zone: "ap-southeast-2b",
        hour: None,
        size_in_gb: 0,
        force_delete_add_ons: Some(true),
    },
    Row {
        case: "a disk deleted with no forceDeleteAddOns member",
        kind: Kind::Disk,
        name: "keep-add-on-disk",
        zone: "us-west-2a",
        hour: Some("13:00"),
        size_in_gb: 8,
        force_delete_add_ons: None,
    },
    Row {
        case: "a large disk deleted with forceDeleteAddOns false",
        kind: Kind::Disk,
        name: "keep_add_on_disk_2048",
        zone: "ap-northeast-1c",
        hour: None,
        size_in_gb: 2048,
        force_delete_add_ons: Some(false),
    },
    Row {
        case: "a disk deleted with forceDeleteAddOns true",
        kind: Kind::Disk,
        name: "force-add-on-disk",
        zone: "eu-central-1b",
        hour: Some("00:00"),
        size_in_gb: 16,
        force_delete_add_ons: Some(true),
    },
];

/// Create the row's resource in its own zone with the automatic snapshot add-on
/// enabled, and wait until it is deletable.
///
/// The sibling suite's `create` builds the same request but in the one zone it
/// publishes, and the zone is what this suite's rows vary — so the body is built
/// here, from the same two members (`addOns` plus the resource's own create
/// members).
async fn create_with_the_add_on(emulator: &Emulator, row: &Row) {
    let add_ons = json!([auto_snapshot_request(row.hour)]);
    match row.kind {
        Kind::Instance => {
            emulator
                .ok(
                    "CreateInstances",
                    json!({
                        "instanceNames": [row.name],
                        "availabilityZone": row.zone,
                        "blueprintId": BLUEPRINT,
                        "bundleId": BUNDLE,
                        "addOns": add_ons,
                    }),
                )
                .await;
        }
        Kind::Disk => {
            emulator
                .ok(
                    "CreateDisk",
                    json!({
                        "diskName": row.name,
                        "availabilityZone": row.zone,
                        "sizeInGb": row.size_in_gb,
                        "addOns": add_ons,
                    }),
                )
                .await;
            // "The disk must be in the available state (not attached to a
            // Lightsail instance)" — the modelled `DeleteDisk` documentation —
            // so a disk is waited for before it is deleted. An instance is
            // deletable in any state.
            wait_for_disk_state(emulator, row, "available").await;
        }
    }
}

/// Poll `GetDisk` until the row's disk reports `want`.
async fn wait_for_disk_state(emulator: &Emulator, row: &Row, want: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let state = emulator
            .ok("GetDisk", json!({"diskName": row.name}))
            .await["disk"]["state"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {:?}: expected the disk {} to be {want} within 5s, got {state:?}",
            row.case,
            row.name
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Assert that the DELETE's own entry in `answered` is a terminal
/// `operation_type` entry against `name`, located in `zone` — whatever else the
/// call reported beside it (a forced delete reports the add-on it turned off
/// too).
fn assert_the_delete_operation(
    case: &str,
    answered: &Value,
    operation_type: &str,
    resource_type: &str,
    name: &str,
    zone: &str,
) {
    let logged = answered["operations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let entry = logged
        .iter()
        .find(|entry| entry["operationType"].as_str() == Some(operation_type))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {operation_type} entry, got {answered:?}")
        });
    assert_eq!(
        (
            entry["resourceType"].as_str(),
            entry["resourceName"].as_str(),
            entry["status"].as_str(),
            entry["isTerminal"].as_bool(),
            entry["location"]["availabilityZone"].as_str(),
        ),
        (
            Some(resource_type),
            Some(name),
            Some(SUCCEEDED),
            Some(true),
            Some(zone),
        ),
        "case {case:?}: expected a finished {operation_type} entry for {name} in {zone}, got \
         {entry:?}"
    );
}

/// Assert that the name `name` addresses no automatic snapshots of this account:
/// the refusal the add-on family answers an unresolvable `resourceName` with from
/// both doors that address a resource's copies, each deleting and reporting
/// nothing.
///
/// The class and the wording of that refusal are stated once for this test target,
/// in `add_on_absent_resource_refusal.rs`.
async fn assert_no_copies_are_addressed(emulator: &Emulator, case: &str, name: &str, date: &str) {
    for (door, request) in [
        ("GetAutoSnapshots", json!({"resourceName": name})),
        (
            "DeleteAutoSnapshot",
            json!({"resourceName": name, "date": date}),
        ),
    ] {
        let (status, body) = emulator.call(door, request).await;
        crate::add_on_absent_resource_refusal::assert_unresolvable_resource(
            case, door, status, &body, name,
        );
    }
}

/// RULE: a resource carrying an add-on is deleted only by a delete that ASKS for
/// the add-ons (`forceDeleteAddOns`, the guard `add_on_delete_guard.rs` pins), and
/// such a delete takes the copies the add-on took with it: the resource is gone,
/// the delete answers its own terminal entry, and the name addresses no automatic
/// snapshot afterwards — from either door that addresses a resource's copies.
///
/// A delete that does NOT ask is refused and changes nothing, the copies
/// included, which is what each such row asserts before repeating the call with
/// the member set.
#[tokio::test]
async fn a_delete_takes_the_add_ons_copies_with_it() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        create_with_the_add_on(&emulator, row).await;
        // The add-on's own schedule takes the copy; the case only waits for it.
        let taken = wait_for_success(&emulator, case, row.name).await;
        let date = taken["date"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the copy to carry a date"))
            .to_string();

        let (delete, member) = row.delete();
        let mut request = json!({member: row.name});
        if let Some(force) = row.force_delete_add_ons {
            request["forceDeleteAddOns"] = json!(force);
        }
        if !row.asks_for_the_add_ons() {
            // The guard: without the member the delete does not happen, and the
            // copies the add-on took are still addressed afterwards.
            let (status, body) = emulator.call(delete, request.clone()).await;
            assert_eq!(
                (status, body["code"].as_str()),
                (400, Some("InvalidParams")),
                "case {case:?}: expected the add-on guard to refuse the delete, got {status} \
                 {body:?}"
            );
            let still = copies(&emulator, row.name).await;
            assert_eq!(
                still,
                vec![taken.clone()],
                "case {case:?}: a refused delete keeps the copies, expected {taken:?}, got \
                 {still:?}"
            );
            request["forceDeleteAddOns"] = json!(true);
        }
        let answered = emulator.ok(delete, request).await;
        assert_the_delete_operation(
            case,
            &answered,
            delete,
            row.kind.resource_type(),
            row.name,
            row.zone,
        );

        // The resource is gone, and so are the copies its add-on took: the delete
        // that happened is the one that asked for the add-ons.
        let (read, read_member) = row.read();
        let (status, body) = emulator.call(read, json!({read_member: row.name})).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "NotFoundException"),
            "case {case:?}: expected the deleted resource to be gone, got {body:?}"
        );
        assert_no_copies_are_addressed(&emulator, case, row.name, &date).await;

        // And no further copy is taken: the schedule went with the resource, so
        // what the clock owes a resource the account no longer holds is nothing.
        tokio::time::sleep(NO_COPY_WAIT).await;
        assert_no_copies_are_addressed(&emulator, case, row.name, &date).await;
    }
}

/// RULE: a copy is addressed by the name of the resource it was taken of, so a
/// resource created under the name of a deleted one takes that name over: it
/// starts with the copies its OWN add-on has taken — none — and nothing the
/// deleted resource held is reported as its.
#[tokio::test]
async fn a_resource_created_under_a_deleted_name_starts_with_no_copies() {
    let emulator = Emulator::new();

    let rows: &[&Row] = &[&ROWS[0], &ROWS[3]];
    for row in rows {
        let case = row.case;
        create_with_the_add_on(&emulator, row).await;
        let taken = wait_for_success(&emulator, case, row.name).await;
        let date = taken["date"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the copy to carry a date"))
            .to_string();

        let (delete, member) = row.delete();
        emulator
            .ok(delete, json!({member: row.name, "forceDeleteAddOns": true}))
            .await;
        assert_no_copies_are_addressed(&emulator, case, row.name, &date).await;

        // The same name again, this time with NO add-on: the new resource holds
        // no copy, and none is owed it.
        match row.kind {
            Kind::Instance => {
                emulator
                    .ok(
                        "CreateInstances",
                        json!({
                            "instanceNames": [row.name],
                            "availabilityZone": row.zone,
                            "blueprintId": BLUEPRINT,
                            "bundleId": BUNDLE,
                        }),
                    )
                    .await;
            }
            Kind::Disk => {
                emulator
                    .ok(
                        "CreateDisk",
                        json!({
                            "diskName": row.name,
                            "availabilityZone": row.zone,
                            "sizeInGb": row.size_in_gb,
                        }),
                    )
                    .await;
            }
        }
        tokio::time::sleep(NO_COPY_WAIT).await;
        let reported = copies(&emulator, row.name).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected the resource created under the name to start with no copy, \
             got {reported:?}"
        );
    }
}

/// RULE (the same takeover, across the two kinds a copy can be taken of): a
/// Lightsail name is unique per resource TYPE, so a disk may be created under the
/// name an instance held — and the copies are reported for the resource that
/// holds the name now, with ITS type, rather than for the instance that is gone.
#[tokio::test]
async fn a_name_taken_over_by_the_other_kind_reports_that_kinds_copies() {
    let emulator = Emulator::new();
    let case = "an instance's name, taken over by a disk";
    let instance = &ROWS[0];

    create_with_the_add_on(&emulator, instance).await;
    let taken = wait_for_success(&emulator, case, instance.name).await;
    let date = taken["date"].as_str().unwrap_or_default().to_string();
    emulator
        .ok(
            "DeleteInstance",
            json!({"instanceName": instance.name, "forceDeleteAddOns": true}),
        )
        .await;
    assert_no_copies_are_addressed(&emulator, case, instance.name, &date).await;

    // A DISK under the same name, with no add-on of its own.
    emulator
        .ok(
            "CreateDisk",
            json!({
                "diskName": instance.name,
                "availabilityZone": instance.zone,
                "sizeInGb": 8,
            }),
        )
        .await;
    let reported = emulator
        .ok("GetAutoSnapshots", json!({"resourceName": instance.name}))
        .await;
    assert_eq!(
        (
            reported["resourceType"].as_str(),
            reported["autoSnapshots"].clone(),
        ),
        (Some(Kind::Disk.resource_type()), json!([])),
        "case {case:?}: expected the disk to hold the name and no copy, got {reported:?}"
    );

    // And once that disk goes, the instance's copies do not come back.
    wait_for_disk_state(&emulator, instance, "available").await;
    emulator
        .ok(
            "DeleteDisk",
            json!({"diskName": instance.name, "forceDeleteAddOns": true}),
        )
        .await;
    assert_no_copies_are_addressed(&emulator, case, instance.name, &date).await;
}
