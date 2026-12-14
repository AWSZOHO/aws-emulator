// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY one network interface has in BOTH views of it — the control plane's and the
//! guest's — driven over the wire the service actually speaks (`ec2Query`, through the crate's
//! shared [`super::ec2_query`] harness) and observed where anything a guest wrote is observable:
//! that instance's CONSOLE ("the instance console output displays the exact console output that
//! would normally be displayed on a physical monitor attached to a computer",
//! `GetConsoleOutput`).
//!
//! RULE: **the MAC address `DescribeNetworkInterfaces` reports for an interface attached to a
//! running instance (`NetworkInterface$MacAddress`) is the address that instance's guest presents
//! for the device that interface IS — so a program inside the machine resolves its own device by
//! scanning `/sys/class/net/*/address` for it — and the private IPv4 addresses the interface
//! record holds are what the metadata service publishes to the guest under that same MAC at
//! `network/interfaces/macs/<mac>/local-ipv4s`.**
//!
//! Why a client cares: joining the two views of one interface is what every bootstrap script that
//! binds a service to a specific interface, every multi-interface routing setup and every agent
//! that discovers its addresses through the metadata service does. A machine whose devices carry
//! addresses nothing of the control plane reports leaves that join impossible — the API names a
//! device the guest has not got.
//!
//! The rows differ along what the rule generalises over: how many interfaces the launch attaches
//! (the one it creates, and two it names at two device indices), how many private addresses one
//! of those interfaces holds (one, and one with secondary addresses beside it), and the instance
//! type the machine runs as. Each row asserts the rule over EVERY interface the API reports for
//! its instance, so no single interface is the specification.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, filters, member};
use super::wire::{child, child_text, document, set_items};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The markers the boot program writes its findings under, so each can be told from everything
/// else the guest wrote: one line per device the kernel publishes, the MAC the metadata service
/// publishes for the machine's primary interface, the device the program resolved that MAC to,
/// and the listing of the interfaces the metadata service publishes.
const DEVICE_MARKER: &str = "NIC-DEV";
const PRIMARY_MAC_MARKER: &str = "NIC-PRIMARY-MAC";
const RESOLVED_MARKER: &str = "NIC-RESOLVED";
const LISTING_MARKER: &str = "NIC-LISTING";

/// The marker one line per interface carries the addresses the metadata service publishes for it
/// under, written as `<marker> <mac> <addresses…>`.
const ADDRESSES_MARKER: &str = "NIC-ADDRS";

/// The marker one line per interface carries the interface id the metadata service publishes for
/// it under.
const INTERFACE_ID_MARKER: &str = "NIC-ENI";

/// The block the fixture VPC holds, and the `/24` of it each row's subnet takes.
const VPC_BLOCK: &str = "10.70.0.0/16";

/// How long one row keeps LOOKING for a line its guest has still to write: many times the span
/// the clock owes a move, so a loaded or slow host never decides an outcome. Nothing is waited
/// out — the CONDITION is looked for again until it holds.
fn deadline() -> Instant {
    Instant::now() + TRANSITION_DELAY * 20 + Duration::from_secs(20)
}

/// How long between two looks at the console.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A `(key, value)` request parameter.
fn p(key: impl Into<String>, value: impl Into<String>) -> (String, String) {
    (key.into(), value.into())
}

/// One `action` call signed for [`REGION`].
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The metadata service's own address, read from the service rather than written here.
fn metadata() -> String {
    format!("http://{}", ec2::state::metadata_address())
}

/// The program the launch carries as its user data: the documented join, written the way a
/// client's bootstrap script writes it — read the MAC the metadata service publishes, scan the
/// devices the kernel publishes for the one carrying it, and read each interface's own addresses
/// back under its MAC.
///
/// Each COMPOUND command is written on one line, the way a boot script's own line carries one:
/// cloud-init reads a script a line at a time ([`ec2::state::guest_program`]), so a loop spread
/// over several lines would be several commands.
fn joining_program() -> String {
    let address = metadata();
    format!(
        "#!/bin/sh\n\
         set -u\n\
         MAC=$(curl -s {address}/latest/meta-data/mac)\n\
         echo \"{PRIMARY_MAC_MARKER} $MAC\" > /dev/console\n\
         FOUND=none\n\
         for d in /sys/class/net/*; do A=$(cat $d/address); \
         echo \"{DEVICE_MARKER} $(basename $d) $A\" > /dev/console; \
         if test \"$A\" = \"$MAC\"; then FOUND=$(basename $d); fi; done\n\
         echo \"{RESOLVED_MARKER} $FOUND\" > /dev/console\n\
         LISTED=$(curl -s {address}/latest/meta-data/network/interfaces/macs/)\n\
         echo \"{LISTING_MARKER}\" $LISTED > /dev/console\n\
         for m in $LISTED; do M=$(basename $m); \
         A=$(curl -s {address}/latest/meta-data/network/interfaces/macs/$M/local-ipv4s); \
         echo \"{ADDRESSES_MARKER} $M\" $A > /dev/console; \
         E=$(curl -s {address}/latest/meta-data/network/interfaces/macs/$M/interface-id); \
         echo \"{INTERFACE_ID_MARKER} $M\" $E > /dev/console; \
         done\n"
    )
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a register
/// operation would store it — answered beside its image id.
fn emulator() -> (MultiServiceRouter, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, image_id)
}

/// One instance's console as text — empty for an instance whose guest has written none yet.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ok(
        router,
        case,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// Look at the console again until it carries a line opening with `marker`, and answer the WHOLE
/// console text — the condition this suite waits on, since the guest's program runs on the clock
/// the instance's boot is owed to rather than on a span this test chooses.
async fn console_once_written(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    marker: &str,
) -> String {
    let deadline = deadline();
    loop {
        let text = console(router, case, instance_id).await;
        if text
            .lines()
            .map(str::trim)
            .any(|line| line.starts_with(marker))
        {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} must write a {marker:?} line to its \
             console, got {text:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The words of every console line opening with `marker`, with the marker itself dropped.
fn lines_under(text: &str, marker: &str) -> Vec<Vec<String>> {
    text.lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix(marker))
        .map(|rest| rest.split_whitespace().map(str::to_string).collect())
        .collect()
}

/// What one interface the API reports looks like: the MAC address it carries and the private IPv4
/// addresses it holds, the PRIMARY one first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedInterface {
    mac_address: String,
    addresses: Vec<String>,
}

/// Every interface `DescribeNetworkInterfaces` reports for `instance_id`, by interface id.
async fn reported_interfaces(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, ReportedInterface> {
    let body = ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &filters(&[("attachment.instance-id", &[instance_id])]),
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "macAddress").is_some())
        .filter_map(|node| {
            let network_interface_id = child_text(node, "networkInterfaceId")?;
            let mac_address = child_text(node, "macAddress")?;
            let held = set_items(node, "privateIpAddressesSet");
            let mut addresses: Vec<String> = held
                .iter()
                .filter(|address| child_text(**address, "primary").as_deref() == Some("true"))
                .filter_map(|address| child_text(*address, "privateIpAddress"))
                .collect();
            addresses.extend(
                held.iter()
                    .filter(|address| child_text(**address, "primary").as_deref() != Some("true"))
                    .filter_map(|address| child_text(*address, "privateIpAddress")),
            );
            Some((
                network_interface_id,
                ReportedInterface {
                    mac_address,
                    addresses,
                },
            ))
        })
        .collect()
}

/// One row: the instance type the machine runs as, how many interfaces the launch names, and how
/// many SECONDARY private addresses the first of them is created with.
struct Row {
    case: &'static str,
    instance_type: &'static str,
    interfaces: usize,
    secondary_addresses: usize,
}

/// THE RULE, over the table.
#[tokio::test]
async fn a_guest_presents_the_mac_the_control_plane_reports_for_each_of_its_interfaces() {
    let rows = [
        Row {
            case: "the one interface the launch creates",
            instance_type: "t3.micro",
            interfaces: 1,
            secondary_addresses: 0,
        },
        Row {
            case: "an interface holding secondary addresses beside its primary one",
            instance_type: "m5.large",
            interfaces: 1,
            secondary_addresses: 2,
        },
        Row {
            case: "two interfaces, at two device indices",
            instance_type: "m5.large",
            interfaces: 2,
            secondary_addresses: 0,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let (router, image_id) = emulator();
        let router = &router;
        let vpc_id = element(
            &ok(router, case, "CreateVpc", &[p("CidrBlock", VPC_BLOCK)]).await,
            "vpcId",
        )
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report a VPC"));
        let block = format!("10.70.{}.0/24", index + 1);
        let subnet_id = element(
            &ok(
                router,
                case,
                "CreateSubnet",
                &[p("VpcId", &vpc_id), p("CidrBlock", &block)],
            )
            .await,
            "subnetId",
        )
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must report a subnet"));

        let mut params = vec![
            p("ImageId", &image_id),
            p("InstanceType", row.instance_type),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(joining_program()),
            ),
        ];
        // "If you specify a network interface when launching an instance, you must specify the
        // device index" (`InstanceNetworkInterfaceSpecification$DeviceIndex`), so each entry
        // names its own position on the instance.
        for entry in 0..row.interfaces {
            let position = entry + 1;
            params.push(p(
                format!("NetworkInterface.{position}.DeviceIndex"),
                entry.to_string(),
            ));
            params.push(p(
                format!("NetworkInterface.{position}.SubnetId"),
                subnet_id.clone(),
            ));
            if entry == 0 && row.secondary_addresses > 0 {
                params.push(p(
                    format!("NetworkInterface.{position}.SecondaryPrivateIpAddressCount"),
                    row.secondary_addresses.to_string(),
                ));
            }
        }
        let launched = ok(router, case, "RunInstances", &params).await;
        let instance_id = element(&launched, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance"));

        // The guest's program runs once its boot has been materialised, which the clock owes.
        let text = console_once_written(router, case, &instance_id, LISTING_MARKER).await;
        let reported = reported_interfaces(router, case, &instance_id).await;
        assert_eq!(
            reported.len(),
            row.interfaces,
            "case {case:?}: expected the API to report {} interface(s) of {instance_id}, got \
             {reported:?}",
            row.interfaces
        );

        // What the kernel published, by MAC address: one entry per device of the guest.
        let devices: BTreeMap<String, String> = lines_under(&text, DEVICE_MARKER)
            .into_iter()
            .filter_map(|words| Some((words.get(1)?.clone(), words.first()?.clone())))
            .collect();
        let listed: Vec<String> = lines_under(&text, LISTING_MARKER)
            .into_iter()
            .flatten()
            .collect();
        let published_addresses: BTreeMap<String, Vec<String>> =
            lines_under(&text, ADDRESSES_MARKER)
                .into_iter()
                .filter_map(|words| {
                    let (mac_address, addresses) = words.split_first()?;
                    Some((mac_address.clone(), addresses.to_vec()))
                })
                .collect();
        let published_ids: BTreeMap<String, String> = lines_under(&text, INTERFACE_ID_MARKER)
            .into_iter()
            .filter_map(|words| Some((words.first()?.clone(), words.get(1)?.clone())))
            .collect();

        for (network_interface_id, held) in &reported {
            let mac = &held.mac_address;
            // The device the guest's kernel publishes for this interface: the join the rule is
            // about, made on the MAC the API reports and nothing else.
            assert!(
                devices.contains_key(mac),
                "case {case:?}: the guest must publish a device whose address is the \
                 {mac:?} the API reports for {network_interface_id}, it published {devices:?} \
                 out of {text:?}"
            );
            assert!(
                listed.iter().any(|entry| entry.trim_end_matches('/') == mac),
                "case {case:?}: the metadata service must list the interface {mac:?}, it \
                 listed {listed:?}"
            );
            assert_eq!(
                published_addresses.get(mac),
                Some(&held.addresses),
                "case {case:?}: expected the addresses of {network_interface_id} \
                 {:?} under {mac:?}, got {published_addresses:?}",
                held.addresses
            );
            assert_eq!(
                published_ids.get(mac).map(String::as_str),
                Some(network_interface_id.as_str()),
                "case {case:?}: expected the metadata service to publish \
                 {network_interface_id:?} under {mac:?}, got {published_ids:?}"
            );
        }

        // The device the program itself resolved the machine's PRIMARY MAC to: the whole point of
        // the scan, which has to name a device and never `none`.
        let primary = reported
            .values()
            .map(|held| held.mac_address.clone())
            .min()
            .unwrap_or_default();
        let published_primary: Vec<String> = lines_under(&text, PRIMARY_MAC_MARKER)
            .into_iter()
            .flatten()
            .collect();
        assert!(
            published_primary
                .iter()
                .any(|mac| reported.values().any(|held| &held.mac_address == mac)),
            "case {case:?}: the metadata service must publish one of the instance's own MAC \
             addresses at `mac`, it published {published_primary:?} beside {reported:?}"
        );
        let resolved: Vec<String> = lines_under(&text, RESOLVED_MARKER)
            .into_iter()
            .flatten()
            .collect();
        assert!(
            resolved
                .iter()
                .any(|device| device != "none" && devices.values().any(|name| name == device)),
            "case {case:?}: the guest's scan of /sys/class/net must resolve its own MAC to one \
             of its devices, it resolved {resolved:?} out of {devices:?} (the API reports \
             {primary:?} first)"
        );
    }
}
