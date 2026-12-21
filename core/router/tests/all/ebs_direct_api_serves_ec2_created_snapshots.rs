// SPDX-License-Identifier: CC0-1.0

//! A snapshot of the account is ONE resource whichever plane created it — so the EBS direct
//! APIs serve the blocks of a snapshot Amazon EC2 created, and a restore from a snapshot waits
//! for that snapshot's content to be settled.
//!
//! RULE 1 (the lineage): `ebs:StartSnapshot` "creates a new Amazon EBS snapshot" and
//! `ec2:CreateSnapshot` / `ec2:CopySnapshot` create one too, so a snapshot id names ONE
//! snapshot of the account on both planes. The direct APIs are the only plane that serves a
//! BLOCK, so they resolve a snapshot id whichever plane minted it and serve the blocks that
//! snapshot holds — the blocks of the source its create named: the snapshot a copy duplicates,
//! or the snapshot the volume it was taken of restores from. A snapshot of a source that holds
//! no block holds none, which a listing reports as an EMPTY set of blocks and not as a
//! snapshot nothing resolves; and a direct-API create may name an EC2-created snapshot as its
//! `ParentSnapshotId`, inheriting its blocks and being held to its volume's extent.
//!
//! RULE 2 (the restore): a volume (`ec2:CreateVolume`) and an AMI's block device
//! (`ec2:RegisterImage`) restore a snapshot's CONTENT, so the snapshot's content has to be
//! settled before either may be created from it. A snapshot being ASSEMBLED through the direct
//! APIs holds nothing until `ebs:CompleteSnapshot` "seals and completes the snapshot after all
//! of the required blocks of data have been written to it", so a snapshot its producer still
//! holds open is refused — `IncorrectState` `Snapshot is in invalid state - <state>` for the
//! volume, `IncorrectInstanceState` `Snapshot '<id> is not 'completed'` for the AMI — and
//! nothing is created; the identical call is served once the seal is taken.
//!
//! This suite lives beside the router because both rules span two services: the blocks, the
//! seal and the direct-API create are the EBS crate's, the snapshots, the volumes and the
//! images are EC2's, and neither crate's own tests see the other. Both services are mounted on
//! ONE engine, as `core/router/src/lib.rs` mounts them, through the wire helpers the sibling
//! suite `ebs_refused_block_write_then_ec2_snapshot_completion` exports.
//!
//! The rows differ along what the rules generalise over: HOW the snapshot came to be (a
//! snapshot of a restored volume, a snapshot of a volume restored from nothing, a copy of a
//! direct-API snapshot, a copy of an EC2 snapshot, and a snapshot of a volume restored from an
//! EC2 snapshot — so the content travels snapshot to volume to snapshot more than once), how
//! many blocks it carries and at which indexes, and the declared volume size that bounds them.

use std::future::Future;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::ebs_refused_block_write_then_ec2_snapshot_completion::{
    checksum, complete_snapshot, describe, ec2, emulator, get_block, list_blocks, listed_blocks,
    member, payload_for, put_block, start_snapshot, Reply, EBS_NOT_FOUND_CODE, STATE_COMPLETED,
};
use crate::query_wire::elements;

/// The Region every request below is signed for, which is the Region the helpers above sign.
const REGION: &str = "us-west-2";

/// The first Availability Zone of that Region, which every volume here is created into.
const ZONE: &str = "us-west-2a";

/// How long a poll looks before it gives up. Generous: what is under test is that the state
/// converges AT ALL, not how quickly a given host gets there.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A volume ready for use: the `available` member of EC2's `VolumeState`.
const VOLUME_AVAILABLE: &str = "available";

/// EC2's error code for a request whose resource is not in a state that admits it.
const INCORRECT_STATE: &str = "IncorrectState";

/// EC2's error code for a registration whose device cannot be backed yet.
const INCORRECT_INSTANCE_STATE: &str = "IncorrectInstanceState";

/// The sentence EC2 words for a restore from a snapshot whose content is not settled, stated
/// here rather than read from the implementation so a change to either fails this test.
fn invalid_state_message(state: &str) -> String {
    format!("Snapshot is in invalid state - {state}")
}

/// The sentence EC2 words for an AMI registered against a snapshot that has not completed —
/// note the opening quote around the id with none closing it, which is how AWS words it.
fn not_completed_message(snapshot_id: &str) -> String {
    format!("Snapshot '{snapshot_id} is not '{STATE_COMPLETED}'")
}

/// The sentence the EBS direct APIs word for a `VolumeSize` that undercuts the volume of the
/// parent snapshot the new snapshot starts from.
fn below_parent_message(volume_size: i64) -> String {
    format!("Volume size {volume_size} is smaller than parent snapshot volume")
}

/// One request parameter, as the ec2Query helper takes them.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// One EC2 action that must be served, as its body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = ec2(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ec2:{action}, got {status} with {body}"
    );
    body
}

/// The first `name` element of an ec2Query answer, or the empty string when it carries none.
fn element(body: &str, name: &str) -> String {
    elements(body, name).into_iter().next().unwrap_or_default()
}

/// Look again until `probe` answers something, or [`POLL_DEADLINE`] passes: the way this suite
/// waits for the CONDITION a create converges on rather than for a span of the clock.
async fn poll_until<T, P, F>(case: &str, waiting_for: &str, mut probe: P) -> T
where
    P: FnMut() -> F,
    F: Future<Output = Option<T>>,
{
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        if let Some(settled) = probe().await {
            return settled;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: waited for {waiting_for} and it never happened"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until `ec2:DescribeSnapshots` reports `snapshot_id` as `completed`.
async fn awaited_snapshot(router: &MultiServiceRouter, case: &str, snapshot_id: &str) {
    poll_until(case, "the snapshot to reach completed", || async {
        let (status, body) = describe(router, snapshot_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ec2:DescribeSnapshots must report {snapshot_id}, got {status} with \
             {body}"
        );
        (member(&body, "status") == STATE_COMPLETED).then_some(())
    })
    .await;
}

/// Wait until `ec2:DescribeVolumes` reports `volume_id` as `available`.
async fn awaited_volume(router: &MultiServiceRouter, case: &str, volume_id: &str) {
    poll_until(case, "the volume to become available", || async {
        let body = ec2_ok(
            router,
            case,
            "DescribeVolumes",
            &[p("VolumeId.1", volume_id)],
        )
        .await;
        (element(&body, "status") == VOLUME_AVAILABLE).then_some(())
    })
    .await;
}

/// A COMPLETED direct-API snapshot of `volume_size` GiB holding one block at each of
/// `indexes`, answering the id it was minted under.
async fn sealed_direct_api_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    volume_size: i64,
    indexes: &[i32],
) -> String {
    let snapshot_id = start_snapshot(router, case, volume_size).await;
    for index in indexes {
        let payload = payload_for(*index);
        let expected = checksum(&payload);
        let written = put_block(router, &snapshot_id, *index, payload, &expected).await;
        assert_eq!(
            written.status,
            201,
            "case {case:?}: the write at index {index} must be accepted, got {} with {}",
            written.status,
            written.text()
        );
    }
    let sealed = complete_snapshot(router, &snapshot_id, indexes.len()).await;
    assert_eq!(
        sealed.status,
        202,
        "case {case:?}: ebs:CompleteSnapshot must be accepted, got {} with {}",
        sealed.status,
        sealed.text()
    );
    snapshot_id
}

/// Create one volume of `size` GiB, restoring `snapshot_id` when one is named, and wait until
/// it is `available`.
async fn restored_volume(
    router: &MultiServiceRouter,
    case: &str,
    size: i64,
    snapshot_id: Option<&str>,
) -> String {
    let mut params = vec![
        p("AvailabilityZone", ZONE),
        p("VolumeType", "gp3"),
        p("Size", size.to_string()),
    ];
    if let Some(snapshot_id) = snapshot_id {
        params.push(p("SnapshotId", snapshot_id));
    }
    let body = ec2_ok(router, case, "CreateVolume", &params).await;
    let volume_id = element(&body, "volumeId");
    assert!(
        volume_id.starts_with("vol-"),
        "case {case:?}: ec2:CreateVolume must mint a volume id, got {body}"
    );
    awaited_volume(router, case, &volume_id).await;
    volume_id
}

/// Assert that the direct API serves exactly `indexes` for `snapshot_id`, each holding the
/// bytes that index carries.
async fn assert_serves(
    router: &MultiServiceRouter,
    case: &str,
    snapshot_id: &str,
    indexes: &[i32],
) {
    let listing = list_blocks(router, snapshot_id).await;
    assert_eq!(
        listing.status,
        200,
        "case {case:?}: ebs:ListSnapshotBlocks must serve the snapshot EC2 created, got {} with \
         {}",
        listing.status,
        listing.text()
    );
    let listed = listed_blocks(&listing);
    let reported: Vec<i32> = listed.keys().copied().collect();
    let mut expected: Vec<i32> = indexes.to_vec();
    expected.sort_unstable();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the blocks {expected:?} and nothing else, got {reported:?}"
    );
    for (index, token) in &listed {
        let fetched = get_block(router, snapshot_id, *index, token).await;
        assert_eq!(
            fetched.status,
            200,
            "case {case:?}: the block at index {index} must be readable, got {} with {}",
            fetched.status,
            fetched.text()
        );
        assert_eq!(
            fetched.body,
            payload_for(*index),
            "case {case:?}: the block at index {index} must hold the source's bytes, got {} \
             byte(s) whose checksum is {:?}",
            fetched.body.len(),
            checksum(&fetched.body)
        );
    }
}

/// How the snapshot under test came to be: each route a create takes to its content.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `ec2:CreateSnapshot` of a volume restored from the direct-API snapshot.
    SnapshotOfRestoredVolume,
    /// `ec2:CreateSnapshot` of a volume restored from NOTHING, which holds no block.
    SnapshotOfEmptyVolume,
    /// `ec2:CopySnapshot` of the direct-API snapshot.
    CopyOfDirectApiSnapshot,
    /// `ec2:CopySnapshot` of an EC2 snapshot of a volume restored from the direct-API one, so
    /// the content crosses the boundary three times.
    CopyOfAnEc2Snapshot,
    /// `ec2:CreateSnapshot` of a volume restored from an EC2 snapshot of a restored volume,
    /// which is the same again through a second volume.
    SnapshotOfATwiceRestoredVolume,
}

/// One row: the direct-API snapshot the content starts in, and the route the EC2 create takes.
struct Row {
    case: &'static str,
    /// The `VolumeSize` the direct-API snapshot declares.
    volume_size: i64,
    /// The block indexes written into it.
    indexes: &'static [i32],
    route: Route,
}

/// The rows, differing in how many blocks the content is, at which indexes, the declared volume
/// size that bounds them, and the route the EC2 create takes to it.
const ROWS: &[Row] = &[
    Row {
        case: "a snapshot of a volume restored from a one-block snapshot",
        volume_size: 1,
        indexes: &[0],
        route: Route::SnapshotOfRestoredVolume,
    },
    Row {
        case: "a snapshot of a volume restored from a snapshot holding three spread blocks",
        volume_size: 4,
        indexes: &[0, 17, 2048],
        route: Route::SnapshotOfRestoredVolume,
    },
    Row {
        case: "a snapshot of a volume restored from nothing",
        volume_size: 1,
        indexes: &[],
        route: Route::SnapshotOfEmptyVolume,
    },
    Row {
        case: "a copy of a one-block direct-API snapshot",
        volume_size: 1,
        indexes: &[9],
        route: Route::CopyOfDirectApiSnapshot,
    },
    Row {
        case: "a copy of a direct-API snapshot holding two blocks",
        volume_size: 2,
        indexes: &[1, 4095],
        route: Route::CopyOfDirectApiSnapshot,
    },
    Row {
        case: "a copy of an EC2 snapshot of a restored volume",
        volume_size: 1,
        indexes: &[3],
        route: Route::CopyOfAnEc2Snapshot,
    },
    Row {
        case: "a snapshot of a volume restored from an EC2 snapshot of a restored volume",
        volume_size: 2,
        indexes: &[0, 2047],
        route: Route::SnapshotOfATwiceRestoredVolume,
    },
];

/// `ec2:CreateSnapshot` of `volume_id`, answering the id it minted once it has completed.
async fn ec2_snapshot_of(router: &MultiServiceRouter, case: &str, volume_id: &str) -> String {
    let body = ec2_ok(router, case, "CreateSnapshot", &[p("VolumeId", volume_id)]).await;
    let snapshot_id = element(&body, "snapshotId");
    assert!(
        snapshot_id.starts_with("snap-"),
        "case {case:?}: ec2:CreateSnapshot must mint a snapshot id, got {body}"
    );
    awaited_snapshot(router, case, &snapshot_id).await;
    snapshot_id
}

/// `ec2:CopySnapshot` of `source`, answering the id it minted once it has completed.
async fn ec2_copy_of(router: &MultiServiceRouter, case: &str, source: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "CopySnapshot",
        &[p("SourceSnapshotId", source), p("SourceRegion", REGION)],
    )
    .await;
    let snapshot_id = element(&body, "snapshotId");
    assert!(
        snapshot_id.starts_with("snap-"),
        "case {case:?}: ec2:CopySnapshot must mint a snapshot id, got {body}"
    );
    awaited_snapshot(router, case, &snapshot_id).await;
    snapshot_id
}

/// The EC2-created snapshot a row's route produces, beside the volume size it was taken of.
async fn ec2_snapshot_for(router: &MultiServiceRouter, row: &Row) -> (String, i64) {
    let case = row.case;
    match row.route {
        Route::SnapshotOfEmptyVolume => {
            let volume = restored_volume(router, case, row.volume_size, None).await;
            (ec2_snapshot_of(router, case, &volume).await, row.volume_size)
        }
        Route::SnapshotOfRestoredVolume => {
            let source =
                sealed_direct_api_snapshot(router, case, row.volume_size, row.indexes).await;
            let volume = restored_volume(router, case, row.volume_size, Some(&source)).await;
            (ec2_snapshot_of(router, case, &volume).await, row.volume_size)
        }
        Route::CopyOfDirectApiSnapshot => {
            let source =
                sealed_direct_api_snapshot(router, case, row.volume_size, row.indexes).await;
            (ec2_copy_of(router, case, &source).await, row.volume_size)
        }
        Route::CopyOfAnEc2Snapshot => {
            let source =
                sealed_direct_api_snapshot(router, case, row.volume_size, row.indexes).await;
            let volume = restored_volume(router, case, row.volume_size, Some(&source)).await;
            let taken = ec2_snapshot_of(router, case, &volume).await;
            (ec2_copy_of(router, case, &taken).await, row.volume_size)
        }
        Route::SnapshotOfATwiceRestoredVolume => {
            let source =
                sealed_direct_api_snapshot(router, case, row.volume_size, row.indexes).await;
            let first = restored_volume(router, case, row.volume_size, Some(&source)).await;
            let taken = ec2_snapshot_of(router, case, &first).await;
            let second = restored_volume(router, case, row.volume_size, Some(&taken)).await;
            (ec2_snapshot_of(router, case, &second).await, row.volume_size)
        }
    }
}

/// RULE 1: the EBS direct APIs resolve a snapshot EC2 created and serve exactly the blocks of
/// the source its create named — an empty set for a source that held none — and a direct-API
/// create may start from it, inheriting those blocks.
#[tokio::test]
async fn an_ec2_created_snapshot_is_a_snapshot_the_direct_api_serves() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let (snapshot_id, volume_size) = ec2_snapshot_for(&router, row).await;

        // The listing the direct API serves for it: exactly the blocks the content is, each
        // holding the bytes it was written with — however many planes it crossed.
        assert_serves(&router, case, &snapshot_id, row.indexes).await;

        // And the direct API takes it as a PARENT: the child inherits those same blocks, under
        // its own tokens, and is readable once it is sealed.
        let child = start_snapshot_from(&router, case, volume_size, &snapshot_id).await;
        let sealed = complete_snapshot(&router, &child, 0).await;
        assert_eq!(
            sealed.status,
            202,
            "case {case:?}: the child must be sealable, got {} with {}",
            sealed.status,
            sealed.text()
        );
        assert_serves(&router, case, &child, row.indexes).await;
    }
}

/// `ebs:StartSnapshot` of `volume_size` GiB from `parent`, answering the id it minted.
async fn start_snapshot_from(
    router: &MultiServiceRouter,
    case: &str,
    volume_size: i64,
    parent: &str,
) -> String {
    let reply = start_snapshot_request(router, volume_size, Some(parent)).await;
    assert_eq!(
        reply.status,
        201,
        "case {case:?}: a create from the EC2 parent {parent} must be accepted, got {} with {}",
        reply.status,
        reply.text()
    );
    member_of(&reply, "SnapshotId")
}

/// One `ebs:StartSnapshot` request, whatever it answers.
async fn start_snapshot_request(
    router: &MultiServiceRouter,
    volume_size: i64,
    parent: Option<&str>,
) -> Reply {
    let mut body = serde_json::json!({ "VolumeSize": volume_size });
    if let Some(parent) = parent {
        body["ParentSnapshotId"] = serde_json::json!(parent);
    }
    crate::ebs_refused_block_write_then_ec2_snapshot_completion::ebs(
        router,
        "POST",
        "/snapshots",
        &[("content-type", "application/json".to_string())],
        serde_json::to_vec(&body).expect("a serializable StartSnapshot body"),
    )
    .await
}

/// A JSON member of a direct-API answer, as text.
fn member_of(reply: &Reply, name: &str) -> String {
    reply
        .json()
        .get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE 1, the sibling validation an unresolvable parent used to hide: a `VolumeSize` that
/// could not address the content it would inherit from an EC2-created parent is refused for
/// the SIZE, in the direct API's own words for that condition — so the parent really was
/// resolved and its extent really was read.
///
/// The rows differ along the parent's own declared size and how far the request undercuts it.
#[tokio::test]
async fn a_direct_api_create_is_held_to_the_extent_of_its_ec2_parent() {
    // (case, the parent volume's size in GiB, the size the create asks for, whether the create
    // is admitted)
    let rows: &[(&str, i64, i64, bool)] = &[
        ("one GiB under a four GiB parent", 4, 3, false),
        ("one GiB under a two GiB parent", 2, 1, false),
        ("far under a sixteen GiB parent", 16, 1, false),
        ("exactly the parent's size", 4, 4, true),
        ("one GiB over the parent's size", 4, 5, true),
    ];

    for (case, parent_size, asked, admitted) in rows {
        let router = emulator();
        let volume = restored_volume(&router, case, *parent_size, None).await;
        let parent = ec2_snapshot_of(&router, case, &volume).await;

        let reply = start_snapshot_request(&router, *asked, Some(&parent)).await;
        if *admitted {
            assert_eq!(
                reply.status,
                201,
                "case {case:?}: a size that covers the parent must be accepted, got {} with {}",
                reply.status,
                reply.text()
            );
            continue;
        }
        assert_eq!(
            reply.status,
            400,
            "case {case:?}: a size under the parent's must be refused 400, got {} with {}",
            reply.status,
            reply.text()
        );
        assert!(
            reply.error_code().ends_with("ValidationException"),
            "case {case:?}: expected the ValidationException class, got {:?}",
            reply.error_code()
        );
        assert_eq!(
            member_of(&reply, "Message"),
            below_parent_message(*asked),
            "case {case:?}: expected the size refusal's own sentence, got {}",
            reply.text()
        );
    }
}

/// RULE 2: a volume and an AMI device may only restore a snapshot whose content is settled, so
/// a snapshot the direct API still holds open is refused by both and creates nothing — and the
/// identical calls are served once the seal is taken.
///
/// The rows differ along how far the open snapshot's upload has got (no block written, one
/// written, several written) and along the declared volume size.
#[tokio::test]
async fn a_restore_waits_for_the_producer_to_seal_the_snapshot() {
    // (case, the declared volume size, the indexes written before the restore is attempted)
    let rows: &[(&str, i64, &[i32])] = &[
        ("no block written yet", 1, &[]),
        ("one block written", 1, &[0]),
        ("two blocks written", 2, &[0, 7]),
    ];

    for (case, volume_size, indexes) in rows {
        let router = emulator();
        let snapshot_id = start_snapshot(&router, case, *volume_size).await;
        for index in *indexes {
            let payload = payload_for(*index);
            let expected = checksum(&payload);
            let written = put_block(&router, &snapshot_id, *index, payload, &expected).await;
            assert_eq!(
                written.status,
                201,
                "case {case:?}: the write at index {index} must be accepted, got {} with {}",
                written.status,
                written.text()
            );
        }

        // The open snapshot is `pending` on the EC2 side, which is the state both refusals
        // name.
        let (status, body) = describe(&router, &snapshot_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ec2:DescribeSnapshots must report the open snapshot, got {status} \
             with {body}"
        );
        let state = member(&body, "status");

        // The volume: refused, and no volume is left behind.
        let volume_params = [
            p("AvailabilityZone", ZONE),
            p("VolumeType", "gp3"),
            p("SnapshotId", snapshot_id.as_str()),
        ];
        let (status, body) = ec2(&router, "CreateVolume", &volume_params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a volume from an unsealed snapshot must be refused, got {status} \
             with {body}"
        );
        assert_eq!(
            (element(&body, "Code"), element(&body, "Message")),
            (
                INCORRECT_STATE.to_string(),
                invalid_state_message(&state)
            ),
            "case {case:?}: expected EC2's own refusal for an unsettled snapshot, got {body}"
        );
        let listed = ec2_ok(
            &router,
            case,
            "DescribeVolumes",
            &[("Filter.1.Name".to_string(), "snapshot-id".to_string()),
             ("Filter.1.Value.1".to_string(), snapshot_id.clone())],
        )
        .await;
        assert!(
            elements(&listed, "volumeId").is_empty(),
            "case {case:?}: the refused create must leave no volume behind, got {listed}"
        );

        // The AMI: refused, and no image is registered.
        let image_params = [
            p("Name", format!("unsealed-{case}").replace(' ', "-")),
            p("Architecture", "x86_64"),
            p("VirtualizationType", "hvm"),
            p("RootDeviceName", "/dev/sda1"),
            p("BlockDeviceMapping.1.DeviceName", "/dev/sda1"),
            p("BlockDeviceMapping.1.Ebs.SnapshotId", snapshot_id.clone()),
        ];
        let (status, body) = ec2(&router, "RegisterImage", &image_params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an AMI on an unsealed snapshot must be refused, got {status} with \
             {body}"
        );
        assert_eq!(
            (element(&body, "Code"), element(&body, "Message")),
            (
                INCORRECT_INSTANCE_STATE.to_string(),
                not_completed_message(&snapshot_id)
            ),
            "case {case:?}: expected EC2's own refusal for an unsealed root snapshot, got {body}"
        );
        assert!(
            element(&body, "imageId").is_empty(),
            "case {case:?}: the refused registration must mint no image, got {body}"
        );

        // The seal, and then the SAME two calls are served — which is what makes the refusals
        // above about the snapshot's content and not about the requests.
        let sealed = complete_snapshot(&router, &snapshot_id, indexes.len()).await;
        assert_eq!(
            sealed.status,
            202,
            "case {case:?}: ebs:CompleteSnapshot must be accepted, got {} with {}",
            sealed.status,
            sealed.text()
        );
        let created = ec2_ok(&router, case, "CreateVolume", &volume_params).await;
        assert_eq!(
            element(&created, "snapshotId"),
            snapshot_id,
            "case {case:?}: the served volume must report the snapshot it restores, got \
             {created}"
        );
        let registered = ec2_ok(&router, case, "RegisterImage", &image_params).await;
        assert!(
            element(&registered, "imageId").starts_with("ami-"),
            "case {case:?}: the served registration must mint an AMI, got {registered}"
        );
    }
}

/// RULE 2's other half: a snapshot the direct API never sealed is still refused once its
/// `Timeout` has cancelled it, and the direct API then resolves it nowhere — so a client is
/// never handed a volume cut from a snapshot that holds nothing.
///
/// Driven through the one condition this suite can reach without passing time: a snapshot
/// whose completion declares a different number of blocks from the number written into it,
/// which finalises it to `error` and releases its blocks.
#[tokio::test]
async fn a_snapshot_that_settled_in_error_backs_no_volume_and_serves_no_block() {
    // (case, the declared volume size, the indexes written, the count the completion declares)
    let rows: &[(&str, i64, &[i32], usize)] = &[
        ("one block written, none declared", 1, &[0], 0),
        ("one block written, two declared", 1, &[0], 2),
        ("two blocks written, one declared", 2, &[0, 7], 1),
    ];

    for (case, volume_size, indexes, declared) in rows {
        let router = emulator();
        let snapshot_id = start_snapshot(&router, case, *volume_size).await;
        for index in *indexes {
            let payload = payload_for(*index);
            let expected = checksum(&payload);
            put_block(&router, &snapshot_id, *index, payload, &expected).await;
        }
        let sealed = complete_snapshot(&router, &snapshot_id, *declared).await;
        assert_eq!(
            sealed.status,
            202,
            "case {case:?}: the completion is accepted whatever it declares, got {} with {}",
            sealed.status,
            sealed.text()
        );

        // The snapshot settled in `error`, so the direct API resolves it nowhere.
        let listing = list_blocks(&router, &snapshot_id).await;
        assert_eq!(
            listing.status,
            404,
            "case {case:?}: a snapshot in error resolves nowhere, got {} with {}",
            listing.status,
            listing.text()
        );
        assert!(
            listing.error_code().ends_with(EBS_NOT_FOUND_CODE),
            "case {case:?}: expected the {EBS_NOT_FOUND_CODE} class, got {:?}",
            listing.error_code()
        );

        // And no volume is cut from it.
        let (status, body) = ec2(
            &router,
            "CreateVolume",
            &[
                p("AvailabilityZone", ZONE),
                p("VolumeType", "gp3"),
                p("SnapshotId", snapshot_id.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a volume from a snapshot in error must be refused, got {status} \
             with {body}"
        );
        assert_eq!(
            element(&body, "Code"),
            INCORRECT_STATE,
            "case {case:?}: expected {INCORRECT_STATE}, got {body}"
        );
    }
}
