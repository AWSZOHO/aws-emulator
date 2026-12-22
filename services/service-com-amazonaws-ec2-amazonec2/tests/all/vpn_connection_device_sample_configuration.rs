// SPDX-License-Identifier: CC0-1.0

//! `GetVpnConnectionDeviceSampleConfiguration` end-to-end: the sample configuration file a
//! caller downloads for ONE customer gateway device and ONE Site-to-Site VPN connection of the
//! account.
//!
//! Every call goes over the wire the service actually speaks, through the shared
//! `super::ec2_query` harness: an `application/x-www-form-urlencoded` ec2Query POST dispatched
//! through the same `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test:
//!
//! 1. THE FILE DESCRIBES THE CONNECTION AND THE DEVICE THE REQUEST NAMES: it names the device
//!    `GetVpnConnectionDeviceTypes` reports for the id it was asked for — its vendor, platform
//!    and software — the connection's own id and the two gateways it runs between, and, for
//!    every tunnel the connection holds, that tunnel's outside address, the two usable
//!    addresses of its inside block, the pre-shared key its ends authenticate with and the IKE
//!    and IPSec parameters it has negotiated. Every one of those values is read back out of
//!    `DescribeVpnConnections`, so nothing in the file is a value the handler made up.
//! 2. THE REQUEST CHOOSES WHICH FILE IS WRITTEN: `InternetKeyExchangeVersion` is the version
//!    the file is written for, and `SampleType` is the type it is written as — and the
//!    `recommended` type publishes no IKEv1 file at all, which is refused rather than answered
//!    with one for another version.
//! 3. A VALUE OUTSIDE WHAT A MEMBER PUBLISHES IS REFUSED, and so is an id that names no device
//!    of the published catalog or no connection of the account; an absent required id is
//!    reported as the parameter it left out.
//! 4. `DryRun` performs nothing and answers 412 `DryRunOperation`.
//! 5. THE DOWNLOAD IS A READ: two downloads of one unchanged connection hand back the same
//!    file, and the connection reads back unchanged afterwards.
//! 6. HOW THE CONNECTION ROUTES IS WHAT THE FILE CONFIGURES: a connection that routes with BGP
//!    carries a BGP section per tunnel, while one that uses static routes only names the routes
//!    it holds instead.
//!
//! Each table row is a distinct input along what those rules generalise over: which device of
//! the published catalog the file is written for (rows spanning the catalog, none of them the
//! device any other row names), which IKE version and sample type the request asks for, how the
//! connection routes, and which member carries the value outside its published set.

use std::net::Ipv4Addr;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message, unescaped};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// The outside address of the customer gateway device every connection here runs to, from the
/// documentation range `TEST-NET-3` (RFC 5737), so no row names a routable address.
const CUSTOMER_GATEWAY_ADDRESS: &str = "203.0.113.24";

/// The BGP ASN of that device, inside the range `CreateCustomerGatewayRequest$BgpAsn` publishes.
const CUSTOMER_GATEWAY_BGP_ASN: &str = "65002";

/// The gateway type every Site-to-Site VPN resource of this suite carries.
pub(crate) const GATEWAY_TYPE: &str = "ipsec.1";

/// One `action` call carrying `params`, as its HTTP status and XML body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that must succeed, as its XML body.
pub(crate) async fn succeed(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The text of the first element named `name` anywhere in `body`.
pub(crate) fn first_text(case: &str, body: &str, name: &str) -> String {
    let parsed = document(case, body);
    parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == name)
        .and_then(|node| node.text().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One customer gateway device `GetVpnConnectionDeviceTypes` reports a file for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Device {
    id: String,
    vendor: String,
    platform: String,
    software: String,
}

/// Every device the service publishes a sample configuration file for, in the order it reports
/// them.
async fn published_devices(case: &str, router: &MultiServiceRouter) -> Vec<Device> {
    let body = succeed(case, router, "GetVpnConnectionDeviceTypes", &[]).await;
    let parsed = document(case, &body);
    let list = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "vpnConnectionDeviceTypeSet")
        .unwrap_or_else(|| panic!("case {case:?}: no <vpnConnectionDeviceTypeSet> in {body}"));
    let devices: Vec<Device> = list
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .map(|item| {
            let member = |name: &str| {
                child_text(item, name)
                    .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {item:?}"))
            };
            Device {
                id: member("vpnConnectionDeviceTypeId"),
                vendor: member("vendor"),
                platform: member("platform"),
                software: member("software"),
            }
        })
        .collect();
    assert!(
        devices.len() > 3,
        "case {case:?}: expected the published devices, got {devices:?}"
    );
    devices
}

/// Rows spanning the published catalog: the first device, two inside it and the last one, so no
/// two rows name the same vendor and nothing is asserted about one device alone.
fn devices_spanning_the_catalog(devices: &[Device]) -> Vec<Device> {
    let last = devices.len() - 1;
    [0, devices.len() / 3, devices.len() / 2, last]
        .into_iter()
        .map(|index| devices[index].clone())
        .collect()
}

/// One tunnel of the connection, as `DescribeVpnConnections` reports it.
#[derive(Debug, Clone)]
struct Tunnel {
    outside_ip_address: String,
    inside_cidr: String,
    pre_shared_key: String,
    phase1_lifetime_seconds: String,
    phase2_lifetime_seconds: String,
    dpd_timeout_seconds: String,
    dpd_timeout_action: String,
    /// The algorithms and versions the tunnel permits, first value first: the first of each
    /// list is the value the tunnel has negotiated.
    ike_versions: Vec<String>,
    phase1_encryption_algorithms: Vec<String>,
    phase2_encryption_algorithms: Vec<String>,
    phase1_integrity_algorithms: Vec<String>,
    phase2_integrity_algorithms: Vec<String>,
    phase1_dh_groups: Vec<String>,
    phase2_dh_groups: Vec<String>,
}

impl Tunnel {
    /// The first value of a list is what the tunnel negotiated with.
    fn negotiated(values: &[String]) -> String {
        values.first().cloned().unwrap_or_default()
    }
}

/// The tunnels the connection `vpn_connection_id` holds, read back through
/// `DescribeVpnConnections`.
async fn described_tunnels(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
) -> Vec<Tunnel> {
    let body = succeed(
        case,
        router,
        "DescribeVpnConnections",
        &[param("VpnConnectionId.1", vpn_connection_id)],
    )
    .await;
    let parsed = document(case, &body);
    let node = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "vpnConnectionId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPN connection in {body}"));
    let options = child(node, "options")
        .unwrap_or_else(|| panic!("case {case:?}: no <options> in {body}"));
    let values = |item: roxmltree::Node<'_, '_>, name: &str| -> Vec<String> {
        set_items(item, name)
            .into_iter()
            .map(|value| child_text(value, "value").unwrap_or_default())
            .collect()
    };
    let tunnels: Vec<Tunnel> = set_items(options, "tunnelOptionSet")
        .into_iter()
        .map(|item| {
            let member = |name: &str| child_text(item, name).unwrap_or_default();
            Tunnel {
                outside_ip_address: member("outsideIpAddress"),
                inside_cidr: member("tunnelInsideCidr"),
                pre_shared_key: member("preSharedKey"),
                phase1_lifetime_seconds: member("phase1LifetimeSeconds"),
                phase2_lifetime_seconds: member("phase2LifetimeSeconds"),
                dpd_timeout_seconds: member("dpdTimeoutSeconds"),
                dpd_timeout_action: member("dpdTimeoutAction"),
                ike_versions: values(item, "ikeVersionSet"),
                phase1_encryption_algorithms: values(item, "phase1EncryptionAlgorithmSet"),
                phase2_encryption_algorithms: values(item, "phase2EncryptionAlgorithmSet"),
                phase1_integrity_algorithms: values(item, "phase1IntegrityAlgorithmSet"),
                phase2_integrity_algorithms: values(item, "phase2IntegrityAlgorithmSet"),
                phase1_dh_groups: values(item, "phase1DHGroupNumberSet"),
                phase2_dh_groups: values(item, "phase2DHGroupNumberSet"),
            }
        })
        .collect();
    assert!(
        !tunnels.is_empty(),
        "case {case:?}: expected the connection's tunnels, got none in {body}"
    );
    tunnels
}

/// One Site-to-Site VPN connection of the account, with the two gateways it runs between.
#[derive(Debug, Clone)]
pub(crate) struct Connection {
    pub(crate) vpn_connection_id: String,
    pub(crate) customer_gateway_id: String,
    pub(crate) vpn_gateway_id: String,
}

/// A connection the account holds, made the way `CreateVpnConnection` makes one, carrying
/// `extra` beside the members every row names.
pub(crate) async fn connection(
    case: &str,
    router: &MultiServiceRouter,
    extra: &[Param],
) -> Connection {
    let customer_gateway_id = first_text(
        case,
        &succeed(
            case,
            router,
            "CreateCustomerGateway",
            &[
                param("Type", GATEWAY_TYPE),
                param("IpAddress", CUSTOMER_GATEWAY_ADDRESS),
                param("BgpAsn", CUSTOMER_GATEWAY_BGP_ASN),
            ],
        )
        .await,
        "customerGatewayId",
    );
    let vpn_gateway_id = first_text(
        case,
        &succeed(case, router, "CreateVpnGateway", &[param("Type", GATEWAY_TYPE)]).await,
        "vpnGatewayId",
    );
    let mut params = vec![
        param("Type", GATEWAY_TYPE),
        param("CustomerGatewayId", &customer_gateway_id),
        param("VpnGatewayId", &vpn_gateway_id),
    ];
    params.extend_from_slice(extra);
    let vpn_connection_id = first_text(
        case,
        &succeed(case, router, "CreateVpnConnection", &params).await,
        "vpnConnectionId",
    );
    Connection {
        vpn_connection_id,
        customer_gateway_id,
        vpn_gateway_id,
    }
}

/// One `GetVpnConnectionDeviceSampleConfiguration` call, as its HTTP status and XML body.
async fn get_sample_configuration(
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    device_type_id: &str,
    choices: &[Param],
) -> (u16, String) {
    let mut params = vec![
        param("VpnConnectionId", vpn_connection_id),
        param("VpnConnectionDeviceTypeId", device_type_id),
    ];
    params.extend_from_slice(choices);
    call(router, "GetVpnConnectionDeviceSampleConfiguration", &params).await
}

/// The file a successful download carries, as the service wrote it.
fn reported_file(case: &str, body: &str) -> String {
    let file = element(body, "vpnConnectionDeviceSampleConfiguration")
        .unwrap_or_else(|| panic!("case {case:?}: no sample configuration in {body}"));
    assert!(
        !file.trim().is_empty(),
        "case {case:?}: expected a sample configuration file, got {file:?}"
    );
    unescaped(&file)
}

/// The file for one device and connection, asserted to be a 200.
async fn downloaded_file(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    device_type_id: &str,
    choices: &[Param],
) -> String {
    let (status, body) =
        get_sample_configuration(router, vpn_connection_id, device_type_id, choices).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    reported_file(case, &body)
}

/// `value` must be named by the file: the file describes the stored resource, so a value the
/// account holds for it cannot be missing from the file.
fn assert_names(case: &str, file: &str, what: &str, value: &str) {
    assert!(
        !value.is_empty(),
        "case {case:?}: the {what} must be known to this row, got {value:?}"
    );
    assert!(
        file.contains(value),
        "case {case:?}: expected the file to name the {what} {value:?}, got {file}"
    );
}

/// The two usable addresses of a tunnel's inside block, computed here rather than read from the
/// crate: the Amazon side's is the first address after the block's own and the customer
/// gateway's the one after that.
fn inside_addresses(case: &str, block: &str) -> (String, String) {
    let (address, _) = block
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {block:?} is not a CIDR block"));
    let base: Ipv4Addr = address
        .parse()
        .unwrap_or_else(|error| panic!("case {case:?}: {address:?} is not an address ({error})"));
    let base = u32::from(base);
    (
        Ipv4Addr::from(base + 1).to_string(),
        Ipv4Addr::from(base + 2).to_string(),
    )
}

// ---------------------------------------------------------------------------
// Rule 1: the file describes the connection and the device it is written for
// ---------------------------------------------------------------------------

/// Every row writes a file for a different device of the published catalog, and every value the
/// store holds for the connection it is written for is named by it.
#[tokio::test]
async fn the_file_names_the_device_and_every_value_the_connection_holds() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let connection = connection("a connection of the account", &router, &[]).await;
    let tunnels = described_tunnels(
        "a connection of the account",
        &router,
        &connection.vpn_connection_id,
    )
    .await;

    for device in devices_spanning_the_catalog(&devices) {
        let case = format!("{} {} {}", device.vendor, device.platform, device.software);
        let file = downloaded_file(
            &case,
            &router,
            &connection.vpn_connection_id,
            &device.id,
            &[],
        )
        .await;

        for (what, value) in [
            ("vendor", device.vendor.as_str()),
            ("platform", device.platform.as_str()),
            ("software", device.software.as_str()),
            ("VPN connection id", connection.vpn_connection_id.as_str()),
            ("customer gateway id", connection.customer_gateway_id.as_str()),
            ("virtual private gateway id", connection.vpn_gateway_id.as_str()),
            ("customer gateway address", CUSTOMER_GATEWAY_ADDRESS),
            ("customer gateway ASN", CUSTOMER_GATEWAY_BGP_ASN),
        ] {
            assert_names(&case, &file, what, value);
        }

        for (index, tunnel) in tunnels.iter().enumerate() {
            let tunnel_case = format!("{case}, tunnel #{number}", number = index + 1);
            let (amazon_inside, customer_inside) =
                inside_addresses(&tunnel_case, &tunnel.inside_cidr);
            for (what, value) in [
                ("tunnel outside address", tunnel.outside_ip_address.clone()),
                ("pre-shared key", tunnel.pre_shared_key.clone()),
                ("Amazon-side inside address", amazon_inside),
                ("customer-side inside address", customer_inside),
                (
                    "negotiated IKE version",
                    Tunnel::negotiated(&tunnel.ike_versions),
                ),
                (
                    "negotiated phase 1 encryption algorithm",
                    Tunnel::negotiated(&tunnel.phase1_encryption_algorithms),
                ),
                (
                    "negotiated phase 2 encryption algorithm",
                    Tunnel::negotiated(&tunnel.phase2_encryption_algorithms),
                ),
                (
                    "negotiated phase 1 integrity algorithm",
                    Tunnel::negotiated(&tunnel.phase1_integrity_algorithms),
                ),
                (
                    "negotiated phase 2 integrity algorithm",
                    Tunnel::negotiated(&tunnel.phase2_integrity_algorithms),
                ),
                (
                    "negotiated phase 1 Diffie-Hellman group",
                    Tunnel::negotiated(&tunnel.phase1_dh_groups),
                ),
                (
                    "negotiated phase 2 Diffie-Hellman group",
                    Tunnel::negotiated(&tunnel.phase2_dh_groups),
                ),
                ("phase 1 lifetime", tunnel.phase1_lifetime_seconds.clone()),
                ("phase 2 lifetime", tunnel.phase2_lifetime_seconds.clone()),
                (
                    "dead peer detection interval",
                    tunnel.dpd_timeout_seconds.clone(),
                ),
                (
                    "dead peer detection action",
                    tunnel.dpd_timeout_action.clone(),
                ),
            ] {
                assert_names(&tunnel_case, &file, what, &value);
            }
        }

        // One section per tunnel the connection holds, numbered the way it holds them, so a
        // caller configures every tunnel rather than one of them.
        for number in 1..=tunnels.len() {
            let heading = format!("IPSec Tunnel #{number}");
            assert!(
                file.contains(&heading),
                "case {case:?}: expected a section {heading:?}, got {file}"
            );
        }
        assert!(
            !file.contains(&format!("IPSec Tunnel #{}", tunnels.len() + 1)),
            "case {case:?}: expected no section past the connection's tunnels, got {file}"
        );
    }

    // No row's device is named by another row's: the devices spanning the catalog differ.
    let spanning = devices_spanning_the_catalog(&devices);
    for (index, device) in spanning.iter().enumerate() {
        assert!(
            !spanning[index + 1..].contains(device),
            "case \"spanning rows\": the rows must name different devices, got {spanning:?}"
        );
    }
}

/// A file written for a device of one connection names NEITHER the other connection the account
/// holds nor its tunnels: the download is scoped to the connection the request names.
#[tokio::test]
async fn the_file_describes_only_the_connection_the_request_names() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let first = connection("the first connection", &router, &[]).await;
    let second = connection("the second connection", &router, &[]).await;
    let other_tunnels = described_tunnels("the second connection", &router, &second.vpn_connection_id).await;

    let case = "two connections of one account";
    let file = downloaded_file(case, &router, &first.vpn_connection_id, &devices[0].id, &[]).await;
    assert_names(case, &file, "VPN connection id", &first.vpn_connection_id);
    assert!(
        !file.contains(&second.vpn_connection_id),
        "case {case:?}: expected no mention of {id:?}, got {file}",
        id = second.vpn_connection_id
    );
    for tunnel in &other_tunnels {
        assert!(
            !file.contains(&tunnel.pre_shared_key),
            "case {case:?}: expected no pre-shared key of another connection, got {file}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the request chooses which file is written
// ---------------------------------------------------------------------------

/// The IKE version and sample type a request asks for: every published combination is written,
/// except the one the member says publishes no file at all.
#[tokio::test]
async fn the_request_chooses_the_ike_version_and_the_sample_type() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let device = &devices[devices.len() / 4];
    let connection = connection("a connection of the account", &router, &[]).await;

    // Both values of `SampleType` and both of `InternetKeyExchangeVersion`, plus the requests
    // that name neither — and the one combination the member refuses.
    for (ike_version, sample_type, served) in [
        (None, None, true),
        (Some("ikev1"), None, true),
        (Some("ikev2"), None, true),
        (Some("ikev1"), Some("compatibility"), true),
        (Some("ikev2"), Some("compatibility"), true),
        (Some("ikev2"), Some("recommended"), true),
        (None, Some("recommended"), true),
        (None, Some("compatibility"), true),
        (Some("ikev1"), Some("recommended"), false),
    ] {
        let case = format!("ike {ike_version:?}, sample type {sample_type:?}");
        let mut choices: Vec<Param> = Vec::new();
        if let Some(ike_version) = ike_version {
            choices.push(param("InternetKeyExchangeVersion", ike_version));
        }
        if let Some(sample_type) = sample_type {
            choices.push(param("SampleType", sample_type));
        }
        let (status, body) = get_sample_configuration(
            &router,
            &connection.vpn_connection_id,
            &device.id,
            &choices,
        )
        .await;
        if !served {
            // "'recommended' (throws UnsupportedOperationException for IKEv1)" (`SampleType`).
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "UnsupportedOperation",
                "case {case:?}: expected UnsupportedOperation, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let file = reported_file(&case, &body);
        if let Some(ike_version) = ike_version {
            assert_names(&case, &file, "IKE version", ike_version);
        }
        if let Some(sample_type) = sample_type {
            assert_names(&case, &file, "sample type", sample_type);
        }
        // "'recommended' (throws UnsupportedOperationException for IKEv1)": no recommended file
        // is published for the older version, so one asked for without naming a version is
        // written for the other one rather than for whatever a tunnel negotiated.
        if sample_type == Some("recommended") {
            assert_names(&case, &file, "IKE version", "ikev2");
            assert!(
                !file.contains("ikev1"),
                "case {case:?}: a recommended file names no IKEv1, got {file}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: a value outside what a member publishes is refused
// ---------------------------------------------------------------------------

/// An id naming no device or no connection, and a value outside a published set, are refused —
/// each with the code its own class carries.
#[tokio::test]
async fn values_outside_what_a_member_publishes_are_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let device = &devices[devices.len() - 2];
    let connection = connection("a connection of the account", &router, &[]).await;

    // An id of the right form that the catalog does not hold: every published id is eight
    // lowercase hex characters, so this one names no device unless the catalog grows to hold
    // it, which the assertion below checks for.
    let unpublished_device_id = "ffffffff";
    assert!(
        !devices.iter().any(|device| device.id == unpublished_device_id),
        "case \"an unpublished device id\": {unpublished_device_id:?} must name no device, \
         got {devices:?}"
    );

    // Each row: the case, the two ids, the choices it carries, the code it is refused with and
    // what the refusal's message must name — the request's own value, or the parameter a
    // request that gave none left out.
    for (case, vpn_connection_id, device_type_id, choices, code, named) in [
        (
            "a device id the catalog does not hold",
            connection.vpn_connection_id.as_str(),
            unpublished_device_id,
            Vec::new(),
            "InvalidParameterValue",
            unpublished_device_id,
        ),
        (
            "a device id of another form entirely",
            connection.vpn_connection_id.as_str(),
            "not-a-device",
            Vec::new(),
            "InvalidParameterValue",
            "not-a-device",
        ),
        (
            "no device id at all",
            connection.vpn_connection_id.as_str(),
            "",
            Vec::new(),
            "MissingParameter",
            "vpnConnectionDeviceTypeId",
        ),
        (
            "a connection the account does not hold",
            "vpn-0123456789abcdef0",
            device.id.as_str(),
            Vec::new(),
            "InvalidVpnConnectionId",
            "vpn-0123456789abcdef0",
        ),
        (
            "no connection id at all",
            "",
            device.id.as_str(),
            Vec::new(),
            "MissingParameter",
            "vpnConnectionId",
        ),
        (
            "an IKE version the member does not publish",
            connection.vpn_connection_id.as_str(),
            device.id.as_str(),
            vec![param("InternetKeyExchangeVersion", "ikev3")],
            "InvalidParameterValue",
            "ikev3",
        ),
        (
            "an IKE version spelled in another case",
            connection.vpn_connection_id.as_str(),
            device.id.as_str(),
            vec![param("InternetKeyExchangeVersion", "IKEv2")],
            "InvalidParameterValue",
            "IKEv2",
        ),
        (
            "a sample type the member does not publish",
            connection.vpn_connection_id.as_str(),
            device.id.as_str(),
            vec![param("SampleType", "generic")],
            "InvalidParameterValue",
            "generic",
        ),
        (
            "a sample type spelled in another case",
            connection.vpn_connection_id.as_str(),
            device.id.as_str(),
            vec![param("SampleType", "Recommended")],
            "InvalidParameterValue",
            "Recommended",
        ),
    ] {
        let (status, body) =
            get_sample_configuration(&router, vpn_connection_id, device_type_id, &choices).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected {code}, got {body}"
        );
        let message = error_message(&body);
        assert!(
            message.contains(named),
            "case {case:?}: expected a message naming {named:?}, got {message:?}"
        );
        assert!(
            element(&body, "vpnConnectionDeviceSampleConfiguration").is_none(),
            "case {case:?}: expected no file in a refusal, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: a dry run performs nothing
// ---------------------------------------------------------------------------

/// `DryRun` answers the permitted side of the probe and hands back no file; the same request
/// without it is served.
#[tokio::test]
async fn a_dry_run_hands_back_no_file() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let connection = connection("a connection of the account", &router, &[]).await;

    let case = "a dry run";
    let (status, body) = get_sample_configuration(
        &router,
        &connection.vpn_connection_id,
        &devices[1].id,
        &[param("DryRun", "true")],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {body}"
    );
    assert!(
        element(&body, "vpnConnectionDeviceSampleConfiguration").is_none(),
        "case {case:?}: expected no file in a dry run's answer, got {body}"
    );

    let file = downloaded_file(
        case,
        &router,
        &connection.vpn_connection_id,
        &devices[1].id,
        &[],
    )
    .await;
    assert_names(case, &file, "VPN connection id", &connection.vpn_connection_id);
}

// ---------------------------------------------------------------------------
// Rule 5: the download is a read
// ---------------------------------------------------------------------------

/// Two downloads of one unchanged connection hand back the same file, and the connection reads
/// back unchanged: downloading a file changes nothing a later caller sees.
#[tokio::test]
async fn two_downloads_of_one_connection_agree_and_change_nothing() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let device = &devices[devices.len() / 2];
    let connection = connection("a connection of the account", &router, &[]).await;

    let case = "two downloads of one connection";
    let before = described_tunnels(case, &router, &connection.vpn_connection_id).await;
    let first = downloaded_file(case, &router, &connection.vpn_connection_id, &device.id, &[]).await;
    let second =
        downloaded_file(case, &router, &connection.vpn_connection_id, &device.id, &[]).await;
    assert_eq!(
        first, second,
        "case {case:?}: expected the same file twice, got {first} and then {second}"
    );

    let after = described_tunnels(case, &router, &connection.vpn_connection_id).await;
    assert_eq!(
        before.len(),
        after.len(),
        "case {case:?}: expected the same tunnels, got {before:?} and then {after:?}"
    );
    for (before, after) in before.iter().zip(after.iter()) {
        assert_eq!(
            (
                &before.outside_ip_address,
                &before.inside_cidr,
                &before.pre_shared_key
            ),
            (
                &after.outside_ip_address,
                &after.inside_cidr,
                &after.pre_shared_key
            ),
            "case {case:?}: expected the tunnel unchanged by a download, got {before:?} and \
             then {after:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 6: how the connection routes is what the file configures
// ---------------------------------------------------------------------------

/// A connection that routes with BGP carries a BGP section naming both ASNs; one that uses
/// static routes only names the routes it holds instead.
#[tokio::test]
async fn the_file_configures_the_routing_the_connection_uses() {
    let (router, _engine) = super::ec2_query::emulator();
    let devices = published_devices("the published catalog", &router).await;
    let device = &devices[devices.len() / 5];

    // The destination each statically routed row adds to its connection, inside the
    // documentation range `TEST-NET-1` (RFC 5737).
    let destinations = ["192.0.2.0/24", "192.0.2.128/25"];

    for (case, static_routes_only) in [
        ("a connection that routes with BGP", false),
        ("a connection that uses static routes only", true),
    ] {
        let extra: Vec<Param> = if static_routes_only {
            vec![param("Options.StaticRoutesOnly", "true")]
        } else {
            Vec::new()
        };
        let connection = connection(case, &router, &extra).await;
        if static_routes_only {
            for destination in destinations {
                succeed(
                    case,
                    &router,
                    "CreateVpnConnectionRoute",
                    &[
                        param("VpnConnectionId", &connection.vpn_connection_id),
                        param("DestinationCidrBlock", destination),
                    ],
                )
                .await;
            }
        }
        let file = downloaded_file(case, &router, &connection.vpn_connection_id, &device.id, &[])
            .await;

        if static_routes_only {
            assert!(
                file.contains("Static"),
                "case {case:?}: expected the file to name static routing, got {file}"
            );
            for destination in destinations {
                assert_names(case, &file, "static route", destination);
            }
            assert!(
                !file.contains("Border Gateway Protocol"),
                "case {case:?}: expected no BGP session on a statically routed connection, \
                 got {file}"
            );
        } else {
            assert!(
                file.contains("Border Gateway Protocol"),
                "case {case:?}: expected a BGP section, got {file}"
            );
            assert_names(case, &file, "customer gateway ASN", CUSTOMER_GATEWAY_BGP_ASN);
            for destination in destinations {
                assert!(
                    !file.contains(destination),
                    "case {case:?}: expected no static route on a BGP connection, got {file}"
                );
            }
        }
    }
}
