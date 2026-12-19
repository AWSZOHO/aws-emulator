// SPDX-License-Identifier: CC0-1.0

//! Where the operation-log entry of a TAG CHANGE is located, and what the entry
//! of a snapshot COPY details, driven over the wire through the same front door a
//! client uses: `POST /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and
//! an `awsJson1_1` body, dispatched by the multi-service router, so the
//! modelled-constraint walk, the handlers and the awsJson envelope are all
//! exercised rather than bypassed.
//!
//! The rules under test:
//!
//! * `Operation$location` targets `ResourceLocation` — "the Amazon Web Services
//!   Region and Availability Zone" — of the WORK the entry records, not of the
//!   resource its `resourceName` names. A tag is a label the account holds on a
//!   resource, and adding or removing one touches no zone's capacity and moves
//!   nothing between zones, so the work is the Region's as a whole and the entry
//!   names every zone of that Region (`all`) however the tagged resource is
//!   placed — while that resource keeps reporting its own zone.
//! * `Operation$operationDetails` is "details about the operation", a member
//!   BESIDE the `resourceName` the entry already carries. A tag change acted with
//!   no second party, so its entry details nothing (the empty string). A COPY
//!   acted with the snapshot it was made FROM, and a copy is made "from one Amazon
//!   Web Services Region to another", so neither half of the source identifies it
//!   alone: the entry reports the Region holding the source and the name the
//!   request addressed the source by, joined by a colon.
//!
//! The rows span what each rule generalises over. For the tag change: the KIND of
//! resource (one zone holds an instance and a disk; the Region as a whole holds a
//! snapshot, a bucket and a load balancer), the Region and zone it sits in, the
//! size of the tag set, and both directions of the change (`TagResource` and
//! `UntagResource`). For the copy: the KIND of snapshot copied, whether the source
//! is a manual snapshot named directly or one of the copies the automatic snapshot
//! add-on took (addressed by the OTHER source member), and whether the copy stays
//! inside the source's Region or crosses into another.

use serde_json::{json, Value};

use crate::auto_snapshots::{auto_snapshot_request, wait_for_success};
use crate::instance_lifecycle::Emulator;
use crate::snapshot_copy::{wait_for_snapshot_state, Kind as SnapshotKind};

/// The `availabilityZone` a record reports when no single zone holds the work or
/// the resource: every zone of the Region
/// (`crate::state::AVAILABILITY_ZONE_ALL`).
const EVERY_ZONE: &str = "all";

/// The `operationDetails` of an entry whose call acted with no second party
/// (`crate::state::OPERATION_DETAILS_NONE`).
const NO_DETAIL: &str = "";

/// A Linux/Unix blueprint and the smallest plan: neither selects anything about
/// where an entry sits or what it details.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";

/// The smallest disk this service accepts (`crate::state::MIN_DISK_SIZE_IN_GB`).
const DISK_SIZE_IN_GB: i64 = 8;

/// The one entry the answer `answered` carries.
fn only_entry(case: &str, answered: &Value) -> Value {
    let entries = answered["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an operations list, got {answered:?}"));
    assert_eq!(
        entries.len(),
        1,
        "case {case}: the call acts on one resource, so it logs one entry, got {answered:?}"
    );
    entries[0].clone()
}

/// The `regionName` and `availabilityZone` `entry` reports.
fn located_at(entry: &Value) -> (Option<&str>, Option<&str>) {
    (
        entry["location"]["regionName"].as_str(),
        entry["location"]["availabilityZone"].as_str(),
    )
}

/// The entry `id` as `GetOperation` reports it, so a case can check the stored
/// record rather than only the mutating call's answer.
async fn polled(emulator: &Emulator, region: &str, id: &str) -> Value {
    emulator
        .ok_at(None, Some(region), "GetOperation", json!({"operationId": id}))
        .await["operation"]
        .clone()
}

// ---------------------------------------------------------------------------
// A tag change: the Region's own work
// ---------------------------------------------------------------------------

/// What kind of resource a tag row tags.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// An instance, held by ONE Availability Zone.
    Instance,
    /// A block storage disk, held by ONE Availability Zone.
    Disk,
    /// A disk snapshot, held by its Region as a whole.
    DiskSnapshot,
    /// An object store bucket, held by its Region as a whole.
    Bucket,
    /// A load balancer, held by its Region as a whole.
    LoadBalancer,
}

/// One tag row: a resource to stand up, where to stand it up, and the tags the
/// change adds and then removes.
struct TagRow {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    region: &'static str,
    zone: &'static str,
    /// The tags `TagResource` adds; `UntagResource` then removes the first key.
    added: &'static [(&'static str, &'static str)],
}

/// The tag rows. Every row sits in a different Region, so the Region the entry
/// reports is the resource's own rather than one constant.
const TAG_ROWS: &[TagRow] = &[
    TagRow {
        case: "an instance, which one zone holds, given one tag",
        kind: Kind::Instance,
        name: "scope-instance",
        region: "us-west-2",
        zone: "us-west-2a",
        added: &[("stage", "dev")],
    },
    TagRow {
        case: "a block storage disk, which one zone holds, given three tags",
        kind: Kind::Disk,
        name: "scope-disk",
        region: "eu-west-1",
        zone: "eu-west-1b",
        added: &[("stage", "prod"), ("owner", "platform"), ("team", "core")],
    },
    TagRow {
        case: "a disk snapshot, which the Region as a whole holds",
        kind: Kind::DiskSnapshot,
        name: "scope-disk-snapshot",
        region: "ap-northeast-1",
        zone: "ap-northeast-1c",
        added: &[("stage", "test")],
    },
    TagRow {
        case: "a bucket, a regionally identified resource",
        kind: Kind::Bucket,
        name: "scope-bucket",
        region: "us-east-1",
        zone: "us-east-1a",
        added: &[("stage", "dev"), ("owner", "storage")],
    },
    TagRow {
        case: "a load balancer, a regionally identified resource",
        kind: Kind::LoadBalancer,
        name: "scope-balancer",
        region: "ca-central-1",
        zone: "ca-central-1a",
        added: &[("stage", "dev")],
    },
];

/// Stand up the resource `row` names.
async fn create_tagged_resource(emulator: &Emulator, row: &TagRow) {
    let region = Some(row.region);
    match row.kind {
        Kind::Instance => {
            emulator
                .ok_at(
                    None,
                    region,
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
                .ok_at(
                    None,
                    region,
                    "CreateDisk",
                    json!({
                        "diskName": row.name,
                        "availabilityZone": row.zone,
                        "sizeInGb": DISK_SIZE_IN_GB,
                    }),
                )
                .await;
        }
        Kind::DiskSnapshot => {
            let source = format!("{}-source", row.name);
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDisk",
                    json!({
                        "diskName": source,
                        "availabilityZone": row.zone,
                        "sizeInGb": DISK_SIZE_IN_GB,
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDiskSnapshot",
                    json!({"diskName": source, "diskSnapshotName": row.name}),
                )
                .await;
        }
        Kind::Bucket => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateBucket",
                    json!({"bucketName": row.name, "bundleId": "small_1_0"}),
                )
                .await;
        }
        Kind::LoadBalancer => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateLoadBalancer",
                    json!({"loadBalancerName": row.name, "instancePort": 80}),
                )
                .await;
        }
    }
}

/// The resource `row` names, read back through ITS OWN reader, so a case compares
/// the entry's location with what the resource itself reports.
async fn tagged_resource(emulator: &Emulator, row: &TagRow) -> Value {
    let region = Some(row.region);
    match row.kind {
        Kind::Instance => {
            emulator
                .ok_at(None, region, "GetInstance", json!({"instanceName": row.name}))
                .await["instance"]
                .clone()
        }
        Kind::Disk => {
            emulator
                .ok_at(None, region, "GetDisk", json!({"diskName": row.name}))
                .await["disk"]
                .clone()
        }
        Kind::DiskSnapshot => {
            emulator
                .ok_at(
                    None,
                    region,
                    "GetDiskSnapshot",
                    json!({"diskSnapshotName": row.name}),
                )
                .await["diskSnapshot"]
                .clone()
        }
        Kind::Bucket => {
            let answered = emulator
                .ok_at(None, region, "GetBuckets", json!({"bucketName": row.name}))
                .await;
            answered["buckets"]
                .as_array()
                .and_then(|buckets| buckets.first())
                .cloned()
                .unwrap_or_else(|| panic!("case {}: expected the bucket, got {answered:?}", row.case))
        }
        Kind::LoadBalancer => {
            emulator
                .ok_at(
                    None,
                    region,
                    "GetLoadBalancer",
                    json!({"loadBalancerName": row.name}),
                )
                .await["loadBalancer"]
                .clone()
        }
    }
}

/// RULE: the entry a tag change appends is located at the REGION whose work it
/// is, in every zone of that Region, whatever zone the tagged resource occupies —
/// and it details nothing, because the call acted with no second party. The
/// resource itself keeps reporting its own placement.
#[tokio::test]
async fn a_tag_change_is_recorded_as_the_whole_region_s_work() {
    let emulator = Emulator::new();

    for row in TAG_ROWS {
        let case = row.case;
        create_tagged_resource(&emulator, row).await;

        // What the RESOURCE reports, which the entry must not be copied from: a
        // zonal kind names its one zone here, a regional kind names every zone.
        let resource = tagged_resource(&emulator, row).await;
        let resource_zone = resource["location"]["availabilityZone"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected the resource's zone, got {resource:?}"))
            .to_string();
        let resource_region = resource["location"]["regionName"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: expected the resource's Region, got {resource:?}")
            })
            .to_string();

        let tags: Vec<Value> = row
            .added
            .iter()
            .map(|(key, value)| json!({"key": key, "value": value}))
            .collect();
        let first_key = row.added[0].0;

        for (call, body) in [
            (
                "TagResource",
                json!({"resourceName": row.name, "tags": tags}),
            ),
            (
                "UntagResource",
                json!({"resourceName": row.name, "tagKeys": [first_key]}),
            ),
        ] {
            let answered = emulator
                .ok_at(None, Some(row.region), call, body)
                .await;
            let entry = only_entry(case, &answered);
            assert_eq!(
                entry["operationType"].as_str(),
                Some(call),
                "case {case}: expected the entry of {call} to name that call, got {entry:?}"
            );
            assert_eq!(
                entry["resourceName"].as_str(),
                Some(row.name),
                "case {case}: expected the entry of {call} to name the resource, got {entry:?}"
            );
            assert_eq!(
                located_at(&entry),
                (Some(resource_region.as_str()), Some(EVERY_ZONE)),
                "case {case}: expected the entry of {call} in every zone of \
                 {resource_region}, got {:?}",
                entry["location"]
            );
            assert_eq!(
                entry["operationDetails"].as_str(),
                Some(NO_DETAIL),
                "case {case}: expected the entry of {call} to detail nothing, got {entry:?}"
            );

            // The SAME record a later poll reads back: the scope is stored, not
            // computed per answer.
            let id = entry["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"))
                .to_string();
            let read_back = polled(&emulator, row.region, &id).await;
            assert_eq!(
                located_at(&read_back),
                (Some(resource_region.as_str()), Some(EVERY_ZONE)),
                "case {case}: expected {call}'s stored entry in every zone of \
                 {resource_region}, got {:?}",
                read_back["location"]
            );
            assert_eq!(
                read_back["operationDetails"].as_str(),
                Some(NO_DETAIL),
                "case {case}: expected {call}'s stored entry to detail nothing, got \
                 {read_back:?}"
            );
        }

        // The resource was not moved by having its tags changed: it still reports
        // the placement it was created with.
        let after = tagged_resource(&emulator, row).await;
        assert_eq!(
            after["location"]["availabilityZone"].as_str(),
            Some(resource_zone.as_str()),
            "case {case}: expected the resource to keep its own zone, got {:?}",
            after["location"]
        );
    }
}

// ---------------------------------------------------------------------------
// A snapshot copy: the entry details the source it was copied from
// ---------------------------------------------------------------------------

/// How a copy row addresses the snapshot it copies.
#[derive(Clone, Copy, Debug)]
enum Source {
    /// A manual disk snapshot of a block storage disk, named directly in
    /// `sourceSnapshotName`.
    ManualDisk,
    /// A manual instance snapshot, named directly in `sourceSnapshotName`.
    ManualInstance,
    /// One of the copies the automatic snapshot add-on took of a block storage
    /// disk, addressed by `sourceResourceName` plus the date it was taken on —
    /// an automatic snapshot has no name of its own.
    AutomaticDisk,
}

/// One copy row.
struct CopyRow {
    case: &'static str,
    source: Source,
    /// The instance or disk the copied snapshot was taken of.
    source_resource: &'static str,
    /// The manual snapshot a manual row copies.
    source_snapshot: &'static str,
    source_zone: &'static str,
    source_region: &'static str,
    /// The Region the copy is made in, which is the Region the request is made
    /// in.
    target_region: &'static str,
    target_name: &'static str,
}

/// The copy rows: both kinds of snapshot, both source members, and a copy that
/// stays inside the source's Region beside ones that cross into another.
const COPY_ROWS: &[CopyRow] = &[
    CopyRow {
        case: "a manual disk snapshot copied within its own Region",
        source: Source::ManualDisk,
        source_resource: "detail-src-disk",
        source_snapshot: "detail-src-disk-snapshot",
        source_zone: "us-east-1a",
        source_region: "us-east-1",
        target_region: "us-east-1",
        target_name: "detail-src-disk-snapshot-copy",
    },
    CopyRow {
        case: "a manual instance snapshot copied into another Region",
        source: Source::ManualInstance,
        source_resource: "detail_src_instance",
        source_snapshot: "detail_src_instance_snapshot",
        source_zone: "eu-west-1b",
        source_region: "eu-west-1",
        target_region: "us-west-2",
        target_name: "detail_src_instance_snapshot_copy_1",
    },
    CopyRow {
        case: "an automatic snapshot of a disk copied into another Region",
        source: Source::AutomaticDisk,
        source_resource: "detail-auto-disk",
        // An automatic snapshot has no name of its own: the row's source member
        // is the resource it was taken of, so this name is never sent.
        source_snapshot: "",
        source_zone: "ca-central-1a",
        source_region: "ca-central-1",
        target_region: "sa-east-1",
        target_name: "detail-auto-disk-copy",
    },
];

/// Stand up `row`'s source and the snapshot it copies, and answer the
/// `CopySnapshot` body that copies it together with the name the request
/// addresses the source by.
async fn prepare_copy(emulator: &Emulator, row: &CopyRow) -> (Value, String) {
    let case = row.case;
    let mut body = json!({
        "sourceRegion": row.source_region,
        "targetSnapshotName": row.target_name,
    });
    match row.source {
        Source::ManualDisk => {
            emulator
                .ok(
                    "CreateDisk",
                    json!({
                        "diskName": row.source_resource,
                        "availabilityZone": row.source_zone,
                        "sizeInGb": DISK_SIZE_IN_GB,
                    }),
                )
                .await;
            emulator
                .ok(
                    "CreateDiskSnapshot",
                    json!({
                        "diskName": row.source_resource,
                        "diskSnapshotName": row.source_snapshot,
                    }),
                )
                .await;
            // A snapshot can be copied only once every block it captures is
            // captured, so the case waits for the state the clock owes it.
            wait_for_snapshot_state(
                emulator,
                SnapshotKind::DiskSnapshot,
                row.source_snapshot,
                SnapshotKind::DiskSnapshot.settled(),
            )
            .await;
            body["sourceSnapshotName"] = json!(row.source_snapshot);
            (body, row.source_snapshot.to_string())
        }
        Source::ManualInstance => {
            emulator
                .ok(
                    "CreateInstances",
                    json!({
                        "instanceNames": [row.source_resource],
                        "availabilityZone": row.source_zone,
                        "blueprintId": BLUEPRINT,
                        "bundleId": BUNDLE,
                    }),
                )
                .await;
            emulator
                .ok(
                    "CreateInstanceSnapshot",
                    json!({
                        "instanceName": row.source_resource,
                        "instanceSnapshotName": row.source_snapshot,
                    }),
                )
                .await;
            wait_for_snapshot_state(
                emulator,
                SnapshotKind::InstanceSnapshot,
                row.source_snapshot,
                SnapshotKind::InstanceSnapshot.settled(),
            )
            .await;
            body["sourceSnapshotName"] = json!(row.source_snapshot);
            (body, row.source_snapshot.to_string())
        }
        Source::AutomaticDisk => {
            // The add-on is enabled as the disk is created, so the schedule owes
            // the disk its first copy and the CLOCK takes it.
            emulator
                .ok(
                    "CreateDisk",
                    json!({
                        "diskName": row.source_resource,
                        "availabilityZone": row.source_zone,
                        "sizeInGb": DISK_SIZE_IN_GB,
                        "addOns": [auto_snapshot_request(None)],
                    }),
                )
                .await;
            let taken = wait_for_success(emulator, case, row.source_resource).await;
            let date = taken["date"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected the copy's date, got {taken:?}"))
                .to_string();
            body["sourceResourceName"] = json!(row.source_resource);
            body["restoreDate"] = json!(date);
            (body, row.source_resource.to_string())
        }
    }
}

/// RULE: the entry a snapshot copy appends details the SOURCE the copy was made
/// from — the Region holding that source and the name the request addressed it
/// by, joined by a colon — and is located in every zone of the Region the copy
/// was made in, because a snapshot is held by its Region and not by one zone of
/// it.
#[tokio::test]
async fn a_snapshot_copy_details_the_source_it_was_copied_from() {
    let emulator = Emulator::new();

    for row in COPY_ROWS {
        let case = row.case;
        let (body, addressed_name) = prepare_copy(&emulator, row).await;
        let want_detail = format!("{}:{addressed_name}", row.source_region);

        let answered = emulator
            .ok_at(None, Some(row.target_region), "CopySnapshot", body)
            .await;
        let entry = only_entry(case, &answered);
        assert_eq!(
            entry["operationDetails"].as_str(),
            Some(want_detail.as_str()),
            "case {case}: expected the entry to detail the source as {want_detail:?}, got \
             {entry:?}"
        );
        assert_eq!(
            located_at(&entry),
            (Some(row.target_region), Some(EVERY_ZONE)),
            "case {case}: expected the entry in every zone of {}, got {:?}",
            row.target_region,
            entry["location"]
        );

        // The SAME record a later poll reads back.
        let id = entry["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"))
            .to_string();
        let read_back = polled(&emulator, row.target_region, &id).await;
        assert_eq!(
            read_back["operationDetails"].as_str(),
            Some(want_detail.as_str()),
            "case {case}: expected the stored entry to detail {want_detail:?}, got {read_back:?}"
        );
        assert_eq!(
            located_at(&read_back),
            (Some(row.target_region), Some(EVERY_ZONE)),
            "case {case}: expected the stored entry in every zone of {}, got {:?}",
            row.target_region,
            read_back["location"]
        );
    }
}
