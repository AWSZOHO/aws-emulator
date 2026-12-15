// SPDX-License-Identifier: CC0-1.0

//! The guard `forceDeleteAddOns` exists for: a delete of a resource that still
//! RUNS an add-on, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed. Every resource a case deletes was created through the API.
//!
//! The rule under test: a delete that takes a `forceDeleteAddOns` member — the
//! modelled `DeleteDiskRequest$forceDeleteAddOns` and
//! `DeleteInstanceRequest$forceDeleteAddOns`, "a Boolean value to indicate
//! whether to delete all add-ons" for the resource — is REFUSED while the
//! resource still carries an add-on and the member does not ask for the add-ons
//! to be deleted: the optional member exists because the delete does not happen
//! without it. The refusal is the service's input-validation class and leaves
//! every record exactly as it was. A delete that DOES ask turns each configured
//! add-on off, and reports that as the `DisableAddOn` it is — still running when
//! the call answers, detailing the add-on it acted on — beside the delete's own
//! terminal entry. An add-on the account has turned off is still CONFIGURED on
//! the resource (`DisableAddOn` moves its status and keeps the entry, which is
//! what lets `EnableAddOn` move it back), so it stands in the delete's way just
//! the same.
//!
//! The rows differ along what the rule generalises over: the KIND of resource
//! carrying the add-on, the value the flag arrives as (absent, `false`, `true`),
//! the Availability Zone — and so the region — the resource is in, the daily hour
//! the add-on carries (named and left to the service), the size of the disk, the
//! form of the name, and the STATUS the add-on is in when the delete arrives.

use std::time::Duration;

use serde_json::{json, Value};

use crate::instance_lifecycle::{error_code, Emulator};

/// A Linux/Unix blueprint and the smallest plan: neither selects anything about
/// the add-on.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";

/// The one add-on a block storage disk can carry, and the one every row here
/// enables (the modelled `AddOnType` member `AutoSnapshot`).
const ADD_ON_TYPE: &str = "AutoSnapshot";

/// The body `code` an input-validation refusal of this service carries.
const INVALID_PARAMS: &str = "InvalidParams";

/// `OperationStatus` values an entry reports: work the call finished, and work it
/// started and the clock settles.
const SUCCEEDED: &str = "Succeeded";
/// See [`SUCCEEDED`].
const STARTED: &str = "Started";

/// How long a case waits for a clock-owed disk state before giving up. Generous:
/// the case waits for the STATE, polling until it holds, so the number bounds
/// only a hang.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often a case looks again while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The kind of resource an add-on is enabled on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Instance,
    Disk,
}

impl Kind {
    /// The modelled `ResourceType` value this kind's records and log entries
    /// carry.
    fn resource_type(self) -> &'static str {
        match self {
            Self::Instance => "Instance",
            Self::Disk => "Disk",
        }
    }

    /// The delete operation and the member it names the resource by.
    fn delete(self) -> (&'static str, &'static str) {
        match self {
            Self::Instance => ("DeleteInstance", "instanceName"),
            Self::Disk => ("DeleteDisk", "diskName"),
        }
    }

    /// The read that answers the resource itself, and the member it names it by.
    fn read(self) -> (&'static str, &'static str) {
        match self {
            Self::Instance => ("GetInstance", "instanceName"),
            Self::Disk => ("GetDisk", "diskName"),
        }
    }
}

/// One resource carrying a running add-on, and the delete sent for it.
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    zone: &'static str,
    /// The daily hour asked of the add-on, or `None` to leave it to the service.
    hour: Option<&'static str>,
    /// The size of the disk a disk row creates; ignored by an instance row.
    size_in_gb: i64,
    /// What a refused delete sends for `forceDeleteAddOns`: `None` leaves the
    /// member out of the request altogether.
    force_delete_add_ons: Option<bool>,
}

/// The table: both kinds, both ways of not asking for the add-ons, each in its
/// own zone, under its own name, at its own hour.
const ROWS: &[Row] = &[
    Row {
        case: "a disk with no forceDeleteAddOns member",
        kind: Kind::Disk,
        name: "guard-add-on-disk",
        zone: "us-east-1a",
        hour: Some("06:00"),
        size_in_gb: 8,
        force_delete_add_ons: None,
    },
    Row {
        case: "a large disk with forceDeleteAddOns false",
        kind: Kind::Disk,
        name: "guard_add_on_disk_2048",
        zone: "ap-northeast-1c",
        hour: None,
        size_in_gb: 2048,
        force_delete_add_ons: Some(false),
    },
    Row {
        case: "an instance with no forceDeleteAddOns member",
        kind: Kind::Instance,
        name: "guard-add-on-instance",
        zone: "eu-west-1c",
        hour: Some("23:00"),
        size_in_gb: 0,
        force_delete_add_ons: None,
    },
    Row {
        case: "an instance with forceDeleteAddOns false",
        kind: Kind::Instance,
        name: "guard_add_on_instance_2",
        zone: "ap-southeast-2b",
        hour: None,
        size_in_gb: 0,
        force_delete_add_ons: Some(false),
    },
];

/// The automatic snapshot add-on request a row enables, at its own hour when it
/// names one.
fn add_on_request(hour: Option<&str>) -> Value {
    let mut request = json!({"addOnType": ADD_ON_TYPE});
    if let Some(hour) = hour {
        request["autoSnapshotAddOnRequest"] = json!({"snapshotTimeOfDay": hour});
    }
    request
}

/// Create the row's resource with the add-on enabled, and wait until a disk is
/// deletable.
async fn create_with_the_add_on(emulator: &Emulator, row: &Row) {
    let add_ons = json!([add_on_request(row.hour)]);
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
            // "The disk must be in the available state" — the modelled
            // `DeleteDisk` documentation — so the add-on guard is reached only
            // once the disk has settled there.
            wait_for_available(emulator, row).await;
        }
    }
}

/// Poll `GetDisk` until the row's disk reports `available`.
async fn wait_for_available(emulator: &Emulator, row: &Row) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let state = emulator
            .ok("GetDisk", json!({"diskName": row.name}))
            .await["disk"]["state"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == "available" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {}: expected the disk {} to become available, got {state:?}",
            row.case,
            row.name
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The delete request for `row`, carrying `force` when one is given.
fn delete_request(row: &Row, force: Option<bool>) -> Value {
    let (_, member) = row.kind.delete();
    let mut request = json!({member: row.name});
    if let Some(force) = force {
        request["forceDeleteAddOns"] = json!(force);
    }
    request
}

/// The sentence a delete refuses a resource that still runs an add-on with:
/// AWS's fixed text around the resource's own type and the name the request
/// carried.
fn with_addons_message(resource_type: &str, name: &str) -> String {
    format!(
        "You cannot delete the {resource_type} {name} with addons. Specify the \
         forceDeleteAddons parameter to delete the {resource_type} and its associated addons."
    )
}

/// The entries of a response, as a list.
fn operations(answered: &Value) -> Vec<Value> {
    answered["operations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: a delete of a resource that still carries an add-on is refused unless
/// the request asks for the add-ons to be deleted, and the refusal changes
/// nothing.
#[tokio::test]
async fn a_delete_is_refused_while_the_resource_still_carries_an_add_on() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        create_with_the_add_on(&emulator, row).await;

        let (delete, _) = row.kind.delete();
        let (read, read_member) = row.kind.read();
        let before = emulator.ok(read, json!({read_member: row.name})).await;

        let (status, body) = emulator
            .call(delete, delete_request(row, row.force_delete_add_ons))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["code"].as_str()),
            (400, "InvalidInputException", Some(INVALID_PARAMS)),
            "case {case}: expected the input-validation refusal, got {status} {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(with_addons_message(row.kind.resource_type(), row.name).as_str()),
            "case {case}: expected AWS's with-addons sentence, got {body:?}"
        );

        // Nothing was removed: the resource reads back exactly as it was, with
        // the add-on it was created with.
        let after = emulator.ok(read, json!({read_member: row.name})).await;
        assert_eq!(
            after, before,
            "case {case}: a refused delete changes nothing, expected {before:?}, got {after:?}"
        );
    }
}

/// RULE: a delete that DOES ask for the add-ons turns each running add-on off and
/// reports that disable beside the delete — the disable still running, the delete
/// terminal — and the resource is gone.
#[tokio::test]
async fn a_forced_delete_reports_the_disable_beside_the_delete() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        create_with_the_add_on(&emulator, row).await;

        let (delete, _) = row.kind.delete();
        let answered = emulator
            .ok(delete, delete_request(row, Some(true)))
            .await;
        let logged = operations(&answered);
        assert_eq!(
            logged.len(),
            2,
            "case {case}: expected the disable and the delete, got {answered:?}"
        );
        assert_eq!(
            (
                logged[0]["operationType"].as_str(),
                logged[0]["resourceType"].as_str(),
                logged[0]["resourceName"].as_str(),
                logged[0]["operationDetails"].as_str(),
                logged[0]["status"].as_str(),
                logged[0]["isTerminal"].as_bool(),
            ),
            (
                Some("DisableAddOn"),
                Some(row.kind.resource_type()),
                Some(row.name),
                Some(format!("DisableAddOn - {ADD_ON_TYPE}").as_str()),
                Some(STARTED),
                Some(false),
            ),
            "case {case}: expected the add-on's own disable entry first, got {logged:?}"
        );
        assert_eq!(
            (
                logged[1]["operationType"].as_str(),
                logged[1]["resourceType"].as_str(),
                logged[1]["resourceName"].as_str(),
                logged[1]["operationDetails"].as_str(),
                logged[1]["status"].as_str(),
                logged[1]["isTerminal"].as_bool(),
            ),
            (
                Some(delete),
                Some(row.kind.resource_type()),
                Some(row.name),
                Some(""),
                Some(SUCCEEDED),
                Some(true),
            ),
            "case {case}: expected the delete's own finished entry second, got {logged:?}"
        );

        // The resource is gone as the call returns.
        let (read, read_member) = row.kind.read();
        let (status, body) = emulator.call(read, json!({read_member: row.name})).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "NotFoundException"),
            "case {case}: expected the deleted resource to be gone, got {body:?}"
        );
    }
}

/// RULE: the guard is about an add-on the resource CARRIES, and `DisableAddOn`
/// keeps the add-on on the record — it only moves its status — so a resource whose
/// add-on the account turned off is refused just the same, and the forced delete
/// still reports the add-on it took down.
#[tokio::test]
async fn a_disabled_add_on_still_stands_in_the_deletes_way() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        create_with_the_add_on(&emulator, row).await;

        emulator
            .ok(
                "DisableAddOn",
                json!({"addOnType": ADD_ON_TYPE, "resourceName": row.name}),
            )
            .await;

        let (delete, _) = row.kind.delete();
        let (status, body) = emulator
            .call(delete, delete_request(row, row.force_delete_add_ons))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["code"].as_str()),
            (400, "InvalidInputException", Some(INVALID_PARAMS)),
            "case {case} with the add-on disabled: expected the same refusal, got {status} \
             {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(with_addons_message(row.kind.resource_type(), row.name).as_str()),
            "case {case} with the add-on disabled: expected AWS's with-addons sentence, got \
             {body:?}"
        );

        // And the forced delete reports the disable of the add-on the resource
        // still carried, then removes the resource.
        let answered = emulator.ok(delete, delete_request(row, Some(true))).await;
        let logged = operations(&answered);
        assert_eq!(
            logged.len(),
            2,
            "case {case} with the add-on disabled: expected the disable and the delete, got \
             {answered:?}"
        );
        let (read, read_member) = row.kind.read();
        let (status, body) = emulator.call(read, json!({read_member: row.name})).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "NotFoundException"),
            "case {case} with the add-on disabled: expected the deleted resource to be gone, got \
             {body:?}"
        );
    }
}

/// RULE: the guard is about the ADD-ONS, not about the request's shape — a
/// resource that never carried an add-on is deleted with the member absent,
/// `false` or `true` alike.
#[tokio::test]
async fn a_resource_without_add_ons_is_deleted_whatever_the_flag_says() {
    for (index, force) in [None, Some(false), Some(true)].into_iter().enumerate() {
        let case = format!("a disk with no add-on and forceDeleteAddOns {force:?}");
        let emulator = Emulator::new();
        let row = Row {
            case: "a disk with no add-on",
            kind: Kind::Disk,
            name: match index {
                0 => "guard-plain-disk-0",
                1 => "guard-plain-disk-1",
                _ => "guard-plain-disk-2",
            },
            zone: "us-west-2a",
            hour: None,
            size_in_gb: 8,
            force_delete_add_ons: force,
        };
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
        wait_for_available(&emulator, &row).await;

        let answered = emulator
            .ok("DeleteDisk", delete_request(&row, force))
            .await;
        let logged = operations(&answered);
        assert_eq!(
            logged.len(),
            1,
            "case {case}: expected the delete's own entry alone, got {answered:?}"
        );
    }
}
