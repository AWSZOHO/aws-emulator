// SPDX-License-Identifier: CC0-1.0

//! What a script DELIVERED to a guest — one script, performed in one piece, the way the agent
//! inside an instance runs the commands a document carries — makes of its own network interface,
//! driven through the one seam such a delivery runs through
//! (`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`) over the crate's shared
//! [`super::ec2_query`] harness.
//!
//! RULE: **a program inside the guest resolves its own device by scanning the MAC addresses its
//! kernel publishes for the one `DescribeNetworkInterfaces` reports for its interface
//! (`NetworkInterface$MacAddress`), reads the addresses that interface holds back under the same
//! MAC at `network/interfaces/macs/<mac>/local-ipv4s`, and CONFIGURES them on that device with
//! `ip addr add`** — "after you assign a secondary private IPv4 address to an instance, you must
//! configure the operating system on the instance to recognize the secondary private IPv4
//! address" (Amazon EC2 User Guide) — so the device the API names is a device the guest has, and
//! the addresses the API reports are the ones the guest's own kernel then holds. The metadata read
//! is the IMDSv2 form, a session token asked for and presented on the read.
//!
//! The scan is written the way a bootstrap script writes it — a loop whose body tests each
//! device with `[ … ] && …`, which is a status `set -e` passes over (POSIX, `set`: the option is
//! ignored for "a command of an AND-OR list other than the last"), so the script goes on to
//! report what it found.
//!
//! The rows differ along what the rule generalises over: how the script spells the scan (the
//! and-or form and the `if` form), and what the kernel then answers for a device the machine has
//! not got, an address it already holds, one it holds no configuration of, and one taken off
//! again.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::element;
use super::instance_metric_publication::{ec2_ok, emulator, p};

/// The image every launch here names.
const AMI: &str = "ami-0123456789abcdef0";

/// The device the launch's own interface is presented as, which is the first one the guest's
/// kernel enumerates, and a name the machine has no device under.
const DEVICE: &str = "eth0";
const NO_SUCH_DEVICE: &str = "nosuch0";

/// How long the poll below keeps looking for the guest to come up: far above the span the boot it
/// waits for is owed in, so a loaded or slow host never decides an outcome.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How often it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The marker the delivered script reports what it found under.
const MARKER: &str = "GUEST-NIC";

/// Launch one instance into `subnet_id` and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str, subnet_id: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("InstanceType", "m5.large"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet_id),
        ],
    )
    .await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Look again until the guest of `instance_id` can run a program at all — the CONDITION this
/// suite waits on, the boot being owed to the clock.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deliver `script` to that guest as ONE script and answer what it wrote on standard output,
/// beside the status it ended on and what it wrote on standard error.
fn delivered(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> (i32, Vec<String>, Vec<String>) {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    (run.status, run.output, run.errors)
}

/// THE RULE, over the two spellings of the scan and the kernel's own answers beside them.
#[tokio::test]
async fn a_delivered_script_configures_the_addresses_of_the_interface_the_api_names() {
    let (router, engine) = emulator();
    let case = "a delivered script";
    let vpc_id = element(
        &ec2_ok(&router, case, "CreateVpc", &[p("CidrBlock", "10.72.0.0/16")]).await,
        "vpcId",
    )
    .expect("CreateVpc must report a VPC");
    let subnet_id = element(
        &ec2_ok(
            &router,
            case,
            "CreateSubnet",
            &[p("VpcId", &vpc_id), p("CidrBlock", "10.72.1.0/24")],
        )
        .await,
        "subnetId",
    )
    .expect("CreateSubnet must report a subnet");
    let instance_id = launch(&router, case, &subnet_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    let interfaces = ec2_ok(
        &router,
        case,
        "DescribeNetworkInterfaces",
        &[
            p("Filter.1.Name", "attachment.instance-id"),
            p("Filter.1.Value.1", &instance_id),
        ],
    )
    .await;
    let mac = element(&interfaces, "macAddress")
        .unwrap_or_else(|| panic!("case {case:?}: the API must report a MAC: {interfaces}"));
    let network_interface_id = element(&interfaces, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: the API must report an interface"));
    let primary = element(&interfaces, "privateIpAddress")
        .unwrap_or_else(|| panic!("case {case:?}: the API must report a private address"));

    // (case, the scan the script is written with)
    let spellings: [(&str, &str); 2] = [
        (
            "the and-or form a bootstrap script writes",
            "[ \"$(cat $d/address)\" = \"$MAC\" ] && IFACE=${d##*/}",
        ),
        (
            "the if form",
            "if [ \"$(cat $d/address)\" = \"$MAC\" ]; then IFACE=${d##*/}; fi",
        ),
    ];

    // The addresses the interface holds when the script runs: the primary one its launch gave it
    // and the secondary one assigned here, which is the pair a client configures in the guest.
    let assigned = ec2_ok(
        &router,
        case,
        "AssignPrivateIpAddresses",
        &[
            p("NetworkInterfaceId", &network_interface_id),
            p("SecondaryPrivateIpAddressCount", "1"),
        ],
    )
    .await;
    let secondary = element(&assigned, "privateIpAddress")
        .unwrap_or_else(|| panic!("case {case:?}: the assignment must report an address"));
    let expected = vec![primary.clone(), secondary.clone()];

    for (row, scan) in spellings {
        // The documented procedure, as a client's bootstrap script writes it: resolve the device
        // by the MAC, read the addresses the interface holds out of the metadata service,
        // configure each of them on that device and report what the kernel then holds.
        let script = format!(
            "set -eu\n\
             MAC={mac}\n\
             IFACE=none\n\
             for d in /sys/class/net/*; do\n\
             \x20 {scan}\n\
             done\n\
             echo \"{MARKER} iface=$IFACE\"\n\
             TOKEN=$(curl -s -X PUT http://{address}/latest/api/token \
             -H \"X-aws-ec2-metadata-token-ttl-seconds: 21600\")\n\
             READ=\"curl -s -H X-aws-ec2-metadata-token:$TOKEN \
             http://{address}/latest/meta-data/network/interfaces/macs/$MAC\"\n\
             ADDRS=$($READ/local-ipv4s)\n\
             echo \"{MARKER} addrs\" $ADDRS\n\
             BLOCK=$($READ/subnet-ipv4-cidr-block)\n\
             LEN=${{BLOCK##*/}}\n\
             for a in $ADDRS; do\n\
             \x20 ip addr add $a/$LEN dev $IFACE 2>/dev/null || true\n\
             done\n\
             echo \"{MARKER} shown\"\n\
             ip -o -4 addr show dev $IFACE\n",
            address = ec2::state::metadata_address(),
        );
        let (status, output, errors) = delivered(&engine, row, &instance_id, &script);
        assert_eq!(
            status, 0,
            "case {row:?}: the script must run to the end, it ended on {status} with output \
             {output:?} and errors {errors:?}"
        );
        let found = output
            .iter()
            .find_map(|line| line.strip_prefix(&format!("{MARKER} iface=")))
            .unwrap_or_default()
            .to_string();
        assert!(
            !found.is_empty() && found != "none",
            "case {row:?}: the scan must resolve the {mac:?} the API reports for \
             {network_interface_id} to a device, it resolved {found:?} out of {output:?}"
        );
        let read: Vec<String> = output
            .iter()
            .find_map(|line| line.strip_prefix(&format!("{MARKER} addrs")))
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        assert_eq!(
            read, expected,
            "case {row:?}: the guest must read the addresses the API reports for \
             {network_interface_id}, it read {read:?} out of {output:?} (errors {errors:?})"
        );
        // What the kernel holds on that device once the script has configured them: BOTH
        // addresses, each with the prefix of the subnet the interface sits in.
        let configured = inet_addresses(&output);
        assert_eq!(
            configured, expected,
            "case {row:?}: the device must hold the addresses the script configured, it holds \
             {configured:?} out of {output:?}"
        );
    }

    // What the kernel refuses, which is what a script that configures an address twice reads: a
    // device the machine has not got, an address the device already holds, and one it holds no
    // configuration of.
    for (row, command, expected_status, diagnostic) in [
        (
            "a device the machine has not got",
            format!("ip addr add 10.72.1.250/24 dev {NO_SUCH_DEVICE}"),
            1,
            format!("Cannot find device \"{NO_SUCH_DEVICE}\""),
        ),
        (
            "an address the device already holds",
            format!("ip addr add {primary}/24 dev {DEVICE}"),
            2,
            "RTNETLINK answers: File exists".to_string(),
        ),
        (
            "an address the device holds no configuration of",
            format!("ip addr del 10.72.1.251/24 dev {DEVICE}"),
            2,
            "RTNETLINK answers: Cannot assign requested address".to_string(),
        ),
    ] {
        let (status, output, errors) = delivered(&engine, row, &instance_id, &command);
        assert_eq!(
            status, expected_status,
            "case {row:?}: expected status {expected_status}, got {status} with output \
             {output:?} and errors {errors:?}"
        );
        assert_eq!(
            errors,
            vec![diagnostic.clone()],
            "case {row:?}: expected the diagnostic {diagnostic:?}, got {errors:?}"
        );
    }

    // An address taken off again is one the device no longer holds, and the interface's own
    // address stays whatever a program of the guest does.
    let row = "an address taken off again";
    let script = format!(
        "set -eu\n\
         ip addr del {secondary}/24 dev {DEVICE}\n\
         ip -o -4 addr show dev {DEVICE}\n"
    );
    let (status, output, errors) = delivered(&engine, row, &instance_id, &script);
    assert_eq!(
        status, 0,
        "case {row:?}: expected the script to run, got {status} with {output:?} and {errors:?}"
    );
    assert_eq!(
        inet_addresses(&output),
        vec![primary],
        "case {row:?}: expected the device to hold its interface's own address alone, got \
         {output:?}"
    );
}

/// The addresses the `ip -o -4 addr show` lines of `output` report: the word after each `inet`,
/// without the prefix length.
fn inet_addresses(output: &[String]) -> Vec<String> {
    output
        .iter()
        .filter_map(|line| {
            let written = line
                .split_whitespace()
                .skip_while(|word| *word != "inet")
                .nth(1)?;
            written.split('/').next().map(str::to_string)
        })
        .collect()
}
