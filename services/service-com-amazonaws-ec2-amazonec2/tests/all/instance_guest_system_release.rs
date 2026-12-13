// SPDX-License-Identifier: CC0-1.0

//! What the SYSTEM inside an instance's guest publishes about itself — the operating system's
//! own release metadata and the kernel's networking parameters — driven over the wire the
//! service actually speaks (`ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness), with the answer observed where a guest's own output is observable (the instance
//! console: "the exact console output that would normally be displayed on a physical monitor
//! attached to a computer", `GetConsoleOutput`).
//!
//! RULE: a guest reads which operating system it is on out of the os-release file its own
//! distribution publishes (`/etc/os-release`, the file `.` sources to set `ID`, `VERSION_ID`
//! and `PRETTY_NAME`), and that file's values are the ones the family of the IMAGE the
//! instance was launched from publishes — so a machine launched from an image of a family this
//! emulator knows holds that family's identity and release, and one launched from an image
//! that publishes no such file (a Windows image, an image of no family) holds no such file at
//! all rather than values nothing was read for. Beside it, the kernel publishes the EPHEMERAL
//! PORT RANGE its own connections come from (`/proc/sys/net/ipv4/ip_local_port_range`), which
//! is what a client has to read to write the rules that admit its machine's return traffic.
//!
//! The rows differ along what the rule generalises over: which family the image name states,
//! whether that family publishes its release or spells it in the name, how many components of
//! a spelled release the family's own `VERSION_ID` keeps, and the two kinds of image that
//! publish no os-release file at all.

use std::time::{Duration, Instant};

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, EPHEMERAL_PORT_RANGE};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, member};
use super::wire::param;

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The word `Image$Platform` carries for a Windows image, which publishes no os-release file.
const WINDOWS: &str = "windows";

/// How long a row waits for the guest to come up and its program to run, and how often it
/// looks again. Generous on purpose — many times the span a launch owes its boot — because the
/// deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// The program every row's instance boots with: it sources the release metadata its own
/// operating system publishes and writes what it read to the console, then what the kernel
/// publishes about the ports its connections come from.
///
/// A machine whose image publishes no os-release file sources nothing, so the two variables
/// are unset and the line it writes carries the separator alone — which is exactly what a
/// client's own probe reads on such a machine.
const PROBE: &str = "#!/bin/bash\n\
                     . /etc/os-release\n\
                     echo \"OS: $ID-$VERSION_ID\" > /dev/console\n\
                     echo \"PRETTY: $PRETTY_NAME\" > /dev/console\n\
                     echo \"PORTS: $(cat /proc/sys/net/ipv4/ip_local_port_range)\" > /dev/console\n";

/// One row: the image a machine is launched from, and what its guest must then report.
struct Row {
    case: &'static str,
    /// "The name of the AMI that was provided during image creation" (`Image$Name`).
    image_name: &'static str,
    /// Whether the image is a Windows one (`Image$Platform`).
    windows: bool,
    /// The `ID-VERSION_ID` pair the guest reports out of the sourced file.
    expected_os: &'static str,
    /// The `PRETTY_NAME` it reports out of the same file.
    expected_pretty: &'static str,
}

/// RULE: the release metadata a guest publishes about itself is its image family's own, and
/// the kernel publishes the ephemeral port range beside it.
#[tokio::test]
async fn a_guest_publishes_its_own_release_metadata_and_port_range() {
    let rows = [
        Row {
            case: "the current Amazon Linux family",
            image_name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64",
            windows: false,
            expected_os: "amzn-2023",
            expected_pretty: "Amazon Linux 2023",
        },
        Row {
            case: "the previous family, whose release its own file publishes",
            image_name: "amzn2-ami-kernel-5.10-hvm-2.0.20241113.1-x86_64-gp2",
            windows: false,
            expected_os: "amzn-2",
            expected_pretty: "Amazon Linux 2",
        },
        Row {
            case: "the original family, which named itself differently",
            image_name: "amzn-ami-hvm-2018.03.0.20230719.0-x86_64-gp2",
            windows: false,
            expected_os: "amzn-2018.03",
            expected_pretty: "Amazon Linux AMI 2018.03",
        },
        Row {
            case: "a release spelled in the name, kept to two components",
            image_name: "RHEL-9.6.0_HVM-20250514-x86_64-0-Hourly2-GP3",
            windows: false,
            expected_os: "rhel-9.6",
            expected_pretty: "Red Hat Enterprise Linux 9.6",
        },
        Row {
            case: "a service pack joined with a dot",
            image_name: "suse-sles-15-sp7-v20250612-hvm-ssd-x86_64",
            windows: false,
            expected_os: "sles-15.7",
            expected_pretty: "SLES 15.7",
        },
        Row {
            case: "a release spelled with two components of its own",
            image_name: "ubuntu/images/hvm-ssd-gp3/ubuntu-noble-24.04-amd64-server-20250610",
            windows: false,
            expected_os: "ubuntu-24.04",
            expected_pretty: "Ubuntu 24.04",
        },
        Row {
            case: "a Windows image, which publishes no os-release file",
            image_name: "Windows_Server-2025-English-Full-Base-2025-11-12",
            windows: true,
            expected_os: "-",
            expected_pretty: "",
        },
        Row {
            case: "an image of no family this emulator knows",
            image_name: "an-image-of-my-own-1",
            windows: false,
            expected_os: "-",
            expected_pretty: "",
        },
    ];

    let (router, engine) = super::ec2_query::emulator();
    let (low, high) = EPHEMERAL_PORT_RANGE;
    let expected_ports = format!("PORTS: {low}\t{high}");

    for row in rows {
        let image_id = {
            let store = engine.state::<Ec2State>();
            let mut guard = store.lock();
            guard.insert_image(ImageSpec {
                name: row.image_name.to_string(),
                platform: row.windows.then(|| WINDOWS.to_string()),
                ..ImageSpec::default()
            })
        };
        let instance_id = launch(&router, row.case, &image_id).await;

        let reported = probed(&router, row.case, &instance_id, "OS: ").await;
        assert_eq!(
            reported,
            format!("OS: {}", row.expected_os),
            "case {:?}: expected the guest to report its image family's own ID and VERSION_ID, \
             got {reported:?}",
            row.case
        );
        let pretty = probed(&router, row.case, &instance_id, "PRETTY: ").await;
        assert_eq!(
            pretty,
            format!("PRETTY: {}", row.expected_pretty),
            "case {:?}: expected the PRETTY_NAME of that family, got {pretty:?}",
            row.case
        );
        let ports = probed(&router, row.case, &instance_id, "PORTS: ").await;
        assert_eq!(
            ports, expected_ports,
            "case {:?}: expected the guest to read the kernel's ephemeral port range, got \
             {ports:?}",
            row.case
        );
    }
}

/// Launch one instance of `image_id` carrying [`PROBE`] as its user data, answering its id.
async fn launch(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let params = vec![
        param("ImageId", image_id),
        param("InstanceType", "t3.micro"),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param(
            "UserData",
            &base64::engine::general_purpose::STANDARD.encode(PROBE),
        ),
    ];
    let (status, body) = call(router, REGION, "RunInstances", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    elements(&body, "instanceId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// One instance's console as text — empty while its guest has written nothing.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "GetConsoleOutput",
        &[param("InstanceId", instance_id), param("Latest", "true")],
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

/// Look at the console until it carries the line the guest's own program wrote under `label`,
/// and answer that line, up to a deadline far longer than the span a launch owes its boot.
///
/// The CONDITION is what is waited for rather than a span of the clock, so no row depends on
/// how fast the host boots a guest.
async fn probed(router: &MultiServiceRouter, case: &str, instance_id: &str, label: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let text = console(router, case, instance_id).await;
        if let Some(line) = text
            .lines()
            .find(|line| line.starts_with(label))
            .map(str::to_string)
        {
            return line;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the guest's probe to write a {label:?} line, got {text:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}
