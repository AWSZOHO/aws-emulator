// SPDX-License-Identifier: CC0-1.0

//! What a guest's OWN PROGRAM sees of a volume attached to its instance AFTER the launch,
//! driven over the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness — and observed where a client observes anything a guest wrote:
//! that instance's CONSOLE ("the instance console output displays the exact console output that
//! would normally be displayed on a physical monitor attached to a computer",
//! `GetConsoleOutput`).
//!
//! The rule under test: **a guest runs for as long as its machine does, so a user-data program
//! that WAITS for a block device sees that device when the attachment the control plane is
//! carrying out arrives** — "after you attach an Amazon EBS volume to your instance, it is
//! exposed as a block device", and a boot script that waits for one (the documented pattern:
//! look for the device, sleep, look again) is what a client bootstraps a volume with. So the
//! program's own report of that device reaches the console without anything restarting the
//! machine, and a program whose wait runs out reports THAT instead — the console carries what
//! the program really did either way.
//!
//! The rows differ along what the rule generalises over: whether the instance type presents its
//! volumes as NVMe devices or as Xen ones (so the node the guest waits for differs), which
//! device name the attachment asks for, how large the volume is, and whether the volume is
//! attached at all — the last row being the program whose wait is never satisfied.

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, member};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The marker the guest's program writes the device it waited for under.
const DEVICE_MARKER: &str = "GUEST-DEVICE";

/// The marker it writes when its wait ran out instead.
const GAVE_UP_MARKER: &str = "GUEST-NO-DEVICE";

/// The bytes of one sector, which is the unit `/sys/block/<node>/size` is published in.
const SECTOR_BYTES: i64 = 512;

/// How long one row keeps looking for a line the guest has still to write: many times the span
/// the clock owes a move, so a loaded host has room and nothing here is bounded by how fast the
/// host runs.
fn deadline() -> std::time::Instant {
    std::time::Instant::now() + TRANSITION_DELAY * 15 + std::time::Duration::from_secs(10)
}

/// How long between two looks at the console.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// The program the launch carries as its user data: a once-per-instance script that waits for
/// the block device `node` the way a client's boot script waits for one — look, sleep, look
/// again — and then reports what the kernel publishes about it, or reports that its wait ran
/// out.
fn waiting_program(node: &str) -> String {
    format!(
        "#!/bin/sh\n\
         set -eu\n\
         SIZE=/sys/block/{node}/size\n\
         for attempt in $(seq 10); do\n\
         \x20 if test -f $SIZE; then break; fi\n\
         \x20 sleep 2\n\
         done\n\
         if test -f $SIZE; then\n\
         \x20 echo \"{DEVICE_MARKER} {node} $(cat $SIZE)\" > /dev/console\n\
         else\n\
         \x20 echo \"{GAVE_UP_MARKER} {node}\" > /dev/console\n\
         \x20 exit 1\n\
         fi\n"
    )
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside its image id.
fn emulator() -> (MultiServiceRouter, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "guest-user-data-waits".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, image_id)
}

/// One `action` call signed for the Region the suite works in.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Launch one instance of `instance_type` carrying `program` as its user data, and answer its
/// id.
async fn launch(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    instance_type: &str,
    program: &str,
) -> String {
    let (status, body) = op(
        router,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", instance_type),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("Placement.AvailabilityZone", zone_name(0)),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(program),
            ),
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

/// One instance's console as text — empty for an instance whose guest has written none yet.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = op(
        router,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetConsoleOutput must succeed, got {status}: {body}"
    );
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// Look at the console again until it carries a line opening with `marker`, and answer that
/// line — the CONDITION this suite waits on, rather than a wait of its own choosing, since the
/// guest's program runs on the clock the instance's boot is owed to.
async fn line_on_the_console(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    marker: &str,
) -> String {
    let deadline = deadline();
    loop {
        let text = console(router, case, instance_id).await;
        if let Some(line) = text
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with(marker))
        {
            return line.to_string();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} must write a {marker:?} line to its \
             console, got {text:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create one volume of `size` GiB in the zone the launch places its instance in and attach it
/// to `instance_id` at `device`, answering its id.
///
/// The attach is asked for AGAIN until it is taken rather than after a wait of this suite's own
/// choosing: a volume reaches `available` a transition span after its create, and the attach of
/// one that has not is refused.
async fn attach_volume(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    device: &str,
    size: i64,
) -> String {
    let (status, body) = op(
        router,
        "CreateVolume",
        &[
            p("AvailabilityZone", zone_name(0)),
            p("Size", size.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must succeed, got {status}: {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume must report a volume: {body}"));
    let deadline = deadline();
    loop {
        let (status, body) = op(
            router,
            "AttachVolume",
            &[
                p("VolumeId", &volume_id),
                p("InstanceId", instance_id),
                p("Device", device),
            ],
        )
        .await;
        if status == 200 {
            return volume_id;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: AttachVolume never succeeded for {volume_id}, last answer {status}: \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the instance type, the volume the row attaches — `None` for the row that attaches
/// none — and the device node the guest's program waits for.
struct Row {
    case: &'static str,
    instance_type: &'static str,
    attached: Option<(&'static str, i64)>,
    node: &'static str,
}

/// THE RULE, over the table.
#[tokio::test]
async fn a_boot_program_waiting_for_a_device_sees_the_volume_attached_after_the_launch() {
    let rows = [
        Row {
            case: "an NVMe instance whose program waits for the volume attached after it",
            instance_type: "m5.large",
            attached: Some(("/dev/sdf", 1)),
            node: "nvme1n1",
        },
        Row {
            // A pre-Nitro type: its guest sees the name the attachment asked for, with `sd`
            // renamed to `xvd`, so the node its program waits for is another one.
            case: "a Xen instance whose program waits for a larger volume at another name",
            instance_type: "t2.micro",
            attached: Some(("/dev/sdp", 8)),
            node: "xvdp",
        },
        Row {
            // Nothing is ever attached, so the program's own wait runs out: what the console
            // carries is then what the program really did.
            case: "a program whose wait is never satisfied",
            instance_type: "m5.large",
            attached: None,
            node: "nvme1n1",
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, image_id) = emulator();
        let instance_id = launch(
            &router,
            case,
            &image_id,
            row.instance_type,
            &waiting_program(row.node),
        )
        .await;

        let Some((device, size)) = row.attached else {
            let line = line_on_the_console(&router, case, &instance_id, GAVE_UP_MARKER).await;
            assert_eq!(
                line,
                format!("{GAVE_UP_MARKER} {}", row.node),
                "case {case:?}: a program whose wait ran out reports exactly that"
            );
            continue;
        };

        // The attach lands AFTER the launch and nothing restarts the machine: the guest's own
        // program is still waiting for the device when it does.
        let volume_id = attach_volume(&router, case, &instance_id, device, size).await;
        let line = line_on_the_console(&router, case, &instance_id, DEVICE_MARKER).await;
        let sectors = size * 1024 * 1024 * 1024 / SECTOR_BYTES;
        assert_eq!(
            line,
            format!("{DEVICE_MARKER} {} {sectors}", row.node),
            "case {case:?}: the guest must report the device {volume_id} was attached as, with \
             the size the kernel publishes for it"
        );
    }
}
