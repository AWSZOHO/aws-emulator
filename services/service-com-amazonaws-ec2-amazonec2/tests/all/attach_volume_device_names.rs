// SPDX-License-Identifier: CC0-1.0

//! THE RULE: `AttachVolume`'s `Device` has to name an EBS ATTACHMENT POINT, and a value outside
//! that space is refused for the value itself rather than for the state of anything.
//!
//! AWS documents the space ("Device names on Linux instances", "Device names on Windows
//! instances"): an optional `/dev` directory, one of the two spellings a block device of an
//! instance is written in (`sd` and `xvd`), the letter naming the device, and then either
//! nothing, the second letter of the extended `xvd[b-c][a-z]` names, or a partition number from
//! 1 to 15. A value outside it — the NVMe namespace the GUEST presents a volume as, the virtual
//! name a local device is known by, a path in another directory, a letter that is no letter, a
//! partition past the last one — is no attachment point at all, so EC2 answers
//! `InvalidParameterValue` with `Value (<device>) for parameter device is invalid. <device> is
//! not a valid EBS device name.`
//!
//! That is a DIFFERENT refusal from the one an occupied attachment point earns
//! (`Attachment point <device> is already in use`), and the difference is what a client acts on:
//! a name outside the space is a request to change, where an occupied point is one to retry
//! after a detach. The suite drives both classes against one instance, so the two cannot
//! collapse into one wording.
//!
//! The rows differ along what the rule generalises over: the spelling (`sd` and `xvd`), whether
//! the name carries the device directory, whether it carries a partition number and which one,
//! the extended two-letter names and their letter range, and the kinds of value outside the
//! space — a kernel namespace, a virtual name, another directory, a wrong case, an empty value
//! and one longer than the service keeps.
//!
//! Nothing here waits a fixed time: a volume reaching `available` is a move the clock owes, so
//! each case LOOKS AGAIN until the volume reports it or a generous deadline passes.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code};
use super::volume_lifecycle::{p, until_the_volume_is_available, zone_name, REGION};

/// The instance type every case launches: one built on the Nitro System with no instance store
/// of its own, so the only attachment points its guest occupies are the ones these cases make.
const INSTANCE_TYPE: &str = "m5.large";

/// EC2's code for a value of a parameter it will not take, which both refusals carry.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One `action` call signed for the Region the suite works in.
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside the engine and its image id.
fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "attach-volume-device-names".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// One available 1 GiB volume in the zone the instances are launched into.
async fn volume(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = op(
        router,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(0)), p("Size", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must succeed, got {status}: {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume must report a volume: {body}"));
    until_the_volume_is_available(router, case, &volume_id).await;
    volume_id
}

/// One launched instance of [`INSTANCE_TYPE`].
async fn instance(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let (status, body) = op(
        router,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// One attach of `volume_id` onto `instance_id` at `device`.
async fn attach(
    router: &MultiServiceRouter,
    instance_id: &str,
    volume_id: &str,
    device: &str,
) -> (u16, String) {
    op(
        router,
        "AttachVolume",
        &[
            p("VolumeId", volume_id),
            p("InstanceId", instance_id),
            p("Device", device),
        ],
    )
    .await
}

/// The sentence EC2 answers for a `Device` that is no EBS device name, with the request's own
/// value written where AWS writes it — twice.
fn not_a_device_name(device: &str) -> String {
    format!(
        "Value ({device}) for parameter device is invalid. {device} is not a valid EBS device \
         name."
    )
}

/// Every name INSIDE the space, each one attaching a volume of its own.
///
/// The names come from AWS's own device-name tables: `/dev/sd[a-z]` and its bare form, the
/// `xvd` spelling a Windows instance uses, the extended `/dev/xvd[b-c][a-z]` names, and the
/// `/dev/sd[a-z][1-15]` partitions — the last of them at the highest partition number the
/// tables carry, which the issue did not cite.
const ACCEPTED_DEVICES: &[(&str, &str)] = &[
    ("the documented Linux data-volume name", "/dev/sdf"),
    ("the same name without the device directory", "sdg"),
    ("the renamed spelling the guest presents", "/dev/xvdh"),
    ("that spelling without the device directory", "xvdi"),
    ("an extended two-letter name", "/dev/xvdba"),
    ("the last extended letter", "/dev/xvdcz"),
    ("a partition of a device", "/dev/sdj1"),
    ("the highest partition the tables carry", "/dev/sdk15"),
];

/// RULE, first half: every name inside the EBS device-naming space is an attachment point, and
/// the attachment reports the name the request asked for.
#[tokio::test]
async fn every_documented_device_name_is_an_attachment_point() {
    let (router, _engine, image_id) = emulator();
    let instance_id = instance(&router, "the accepted table", &image_id).await;
    for (case, device) in ACCEPTED_DEVICES {
        let volume_id = volume(&router, case).await;
        let (status, body) = attach(&router, &instance_id, &volume_id, device).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an attach at {device:?} must be served, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "device").as_deref(),
            Some(*device),
            "case {case:?}: the attachment must report the device the request named, got {body}"
        );
    }
}

/// Every value OUTSIDE the space, with the reason each one is outside it.
///
/// `MAX_DEVICE_NAME_CHARS` is the store's own bound on the string, so the row past it is built
/// from that constant rather than written out, and the empty row is the value that names no
/// device at all.
fn refused_devices() -> Vec<(&'static str, String)> {
    vec![
        (
            "the NVMe namespace the guest presents a volume as",
            "/dev/nvme1n1".to_string(),
        ),
        (
            "a partition of such a namespace",
            "/dev/nvme0n1p1".to_string(),
        ),
        (
            "the virtual name a local device is known by",
            "ephemeral0".to_string(),
        ),
        ("a value naming no device at all", String::new()),
        ("a spelling with no letter after it", "/dev/sd".to_string()),
        (
            "a partition past the last one the tables carry",
            "/dev/sdf16".to_string(),
        ),
        ("a partition counted from zero", "/dev/sdf0".to_string()),
        (
            "a partition written with a sign no device name carries",
            "/dev/sdf+1".to_string(),
        ),
        (
            "a second letter outside the extended range",
            "/dev/xvdfa".to_string(),
        ),
        (
            "a second letter on the spelling that has no extended names",
            "/dev/sdfa".to_string(),
        ),
        ("a path in another directory", "/mnt/sdf".to_string()),
        ("a name in the wrong case", "/dev/SDF".to_string()),
        (
            "a name longer than the service keeps",
            format!("/dev/sd{}", "f".repeat(ec2::state::MAX_DEVICE_NAME_CHARS)),
        ),
    ]
}

/// RULE, second half: a value outside the space is refused for the VALUE, in AWS's own wording,
/// whatever the instance holds.
#[tokio::test]
async fn a_value_outside_the_device_naming_space_is_refused_as_no_device_name() {
    let (router, _engine, image_id) = emulator();
    let instance_id = instance(&router, "the refused table", &image_id).await;
    let volume_id = volume(&router, "the refused table").await;
    for (case, device) in refused_devices() {
        let (status, body) = attach(&router, &instance_id, &volume_id, &device).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an attach at {device:?} must be refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: an attach at {device:?} must report {INVALID_PARAMETER_VALUE}, got \
             {body}"
        );
        let expected = not_a_device_name(&device);
        assert!(
            body.contains(&expected),
            "case {case:?}: an attach at {device:?} must report {expected:?}, got {body}"
        );
    }
    // The refusal above is about the VALUE, so the volume it was refused for is still
    // attachable: nothing of it moved.
    let (status, body) = attach(&router, &instance_id, &volume_id, "/dev/sdf").await;
    assert_eq!(
        status, 200,
        "case \"a name inside the space after the refusals\": the attach must be served, got \
         {status}: {body}"
    );
}

/// RULE, the two classes apart: an attachment point the instance already holds a volume at earns
/// the OCCUPANCY refusal, which is a different sentence from the one a value outside the space
/// earns — same code, different wording, because a client acts differently on each.
#[tokio::test]
async fn an_occupied_attachment_point_is_refused_in_different_words() {
    let case = "an attach at an attachment point the instance already holds";
    let (router, _engine, image_id) = emulator();
    let instance_id = instance(&router, case, &image_id).await;
    let held = volume(&router, case).await;
    let second = volume(&router, case).await;
    let (status, body) = attach(&router, &instance_id, &held, "/dev/sdf").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first attach must be served, got {status}: {body}"
    );
    let (status, body) = attach(&router, &instance_id, &second, "/dev/sdf").await;
    assert_eq!(
        status, 400,
        "case {case:?}: the second attach must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: the refusal must report {INVALID_PARAMETER_VALUE}, got {body}"
    );
    assert!(
        body.contains("Attachment point /dev/sdf is already in use"),
        "case {case:?}: an occupied attachment point must be reported as in use, got {body}"
    );
    assert!(
        !body.contains("is not a valid EBS device name"),
        "case {case:?}: an occupied attachment point is a valid device name, got {body}"
    );
}
