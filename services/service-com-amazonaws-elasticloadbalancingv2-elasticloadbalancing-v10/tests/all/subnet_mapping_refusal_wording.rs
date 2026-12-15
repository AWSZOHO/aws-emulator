// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusal of a `SubnetMapping` member the addressed load balancer
//! does not carry, driven over the wire exactly as a client reads it.
//!
//! An error code and an error message are both part of the contract: a client branches on the
//! code and an operator reads the message, so the sentence has to say what Elastic Load
//! Balancing says rather than restate the member names of the API.
//!
//! The rule: each `SubnetMapping` member is documented for ONE family, and two of them for one
//! scheme of it — `AllocationId` is "[Network Load Balancers] the allocation ID of the Elastic
//! IP address for an internet-facing load balancer", `PrivateIPv4Address` is "[Network Load
//! Balancers] the private IPv4 address for an internal load balancer", and `IPv6Address` and
//! `SourceNatIpv6Prefix` are "[Network Load Balancers]" — and a member pinned on a load
//! balancer that carries it under no scheme at all is refused ABOUT THE TYPE, while one pinned
//! on the family that carries it under the other scheme is refused ABOUT THE SCHEME. Both are
//! stated the same way: the addresses that are not supported, and the type or the scheme they
//! are not supported for, quoted as the request spelled it.
//!
//! The rows differ along what the rule generalises over: WHICH member is pinned, which family
//! and scheme it is pinned on, and which of the two properties the refusal is about. The same
//! clause is driven through `CreateLoadBalancer`, which places a load balancer, and through the
//! `SetSubnets` that REPLACES the subnets of one already placed — the two operations that
//! read a `SubnetMapping` — and the refused create is shown to have stored nothing.

use crate::provisioning_loop::{action, call, emulator, members, p};
use crate::trust_store_lifecycle::message;
use smithy_server_runtime::MultiServiceRouter;

/// The modelled refusal for a request whose members cannot hold together
/// (`InvalidConfigurationRequestException`, awsQueryError `InvalidConfigurationRequest`).
const INVALID_CONFIGURATION: &str = "InvalidConfigurationRequest";

/// Whether the store holds a load balancer called `name`, read back the way a client reads it.
async fn stored(router: &MultiServiceRouter, name: &str) -> bool {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("Names.member.1", name));
    let reply = call(router, &form).await;
    reply.status == 200 && !members(&reply.body, "LoadBalancers").is_empty()
}

/// One row: the case, the type and scheme the create asks for, the mapping member it pins with
/// its value, and the sentence the refusal must carry.
struct Row {
    case: &'static str,
    lb_type: &'static str,
    scheme: &'static str,
    member: &'static str,
    value: &'static str,
    refusal: &'static str,
}

/// The rows. Each expected sentence is written out test-side rather than built from the code
/// under test, so this suite pins the WORDING itself.
const ROWS: &[Row] = &[
    Row {
        case: "an Elastic IP on an application load balancer",
        lb_type: "application",
        scheme: "internet-facing",
        member: "AllocationId",
        value: "eipalloc-0aaa0001",
        refusal: "Elastic IPs are not supported for load balancers with type 'application'",
    },
    Row {
        case: "an Elastic IP on a gateway load balancer",
        lb_type: "gateway",
        scheme: "",
        member: "AllocationId",
        value: "eipalloc-0aaa0002",
        refusal: "Elastic IPs are not supported for load balancers with type 'gateway'",
    },
    Row {
        case: "an Elastic IP on an internal network load balancer, which is about the scheme",
        lb_type: "network",
        scheme: "internal",
        member: "AllocationId",
        value: "eipalloc-0aaa0003",
        refusal: "Elastic IPs are not supported for load balancers with scheme 'internal'",
    },
    Row {
        case: "a private IPv4 address on an application load balancer",
        lb_type: "application",
        scheme: "internal",
        member: "PrivateIPv4Address",
        value: "10.0.1.7",
        refusal: "Private IPv4 addresses are not supported for load balancers with type \
                  'application'",
    },
    Row {
        case: "a private IPv4 address on an internet-facing network load balancer",
        lb_type: "network",
        scheme: "internet-facing",
        member: "PrivateIPv4Address",
        value: "10.0.1.8",
        refusal: "Private IPv4 addresses are not supported for load balancers with scheme \
                  'internet-facing'",
    },
    Row {
        case: "an IPv6 address on an internal network load balancer",
        lb_type: "network",
        scheme: "internal",
        member: "IPv6Address",
        value: "2001:db8::2",
        refusal: "IPv6 addresses are not supported for load balancers with scheme 'internal'",
    },
    Row {
        case: "an IPv6 source NAT prefix on an application load balancer",
        lb_type: "application",
        scheme: "internet-facing",
        member: "SourceNatIpv6Prefix",
        value: "auto_assigned",
        refusal: "IPv6 source NAT prefixes are not supported for load balancers with type \
                  'application'",
    },
];

/// RULE: a `SubnetMapping` member the addressed load balancer does not carry is refused with
/// the modelled configuration error, worded as what is not supported and the type or scheme it
/// is not supported for — and the create stores nothing.
#[tokio::test]
async fn an_unsupported_subnet_mapping_is_refused_about_the_type_or_the_scheme() {
    let (router, _engine) = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("mapping-wording-{index}");
        let mut form = action("CreateLoadBalancer");
        form.push(p("Name", &name));
        form.push(p("Type", row.lb_type));
        // A family that carries no scheme names none.
        if !row.scheme.is_empty() {
            form.push(p("Scheme", row.scheme));
        }
        // Two mappings, so an Application Load Balancer's own floor of two zones is met
        // whatever the row pins, and the pinned member is on the first of them.
        form.push(p(
            "SubnetMappings.member.1.SubnetId",
            &format!("subnet-dddd{index:04}"),
        ));
        form.push(p(
            &format!("SubnetMappings.member.1.{}", row.member),
            row.value,
        ));
        form.push(p(
            "SubnetMappings.member.2.SubnetId",
            &format!("subnet-eeee{index:04}"),
        ));
        let reply = call(&router, &form).await;
        assert_eq!(
            (reply.status, reply.error_code(), message(&reply)),
            (
                400,
                INVALID_CONFIGURATION.to_string(),
                row.refusal.to_string()
            ),
            "case {:?}: expected the refusal naming what is not supported, got {} {}",
            row.case,
            reply.status,
            reply.body
        );
        assert!(
            !stored(&router, &name).await,
            "case {:?}: a refused create must store nothing",
            row.case
        );
    }
}

/// A load balancer of `lb_type` with `scheme`, placed across two subnets, for the suite's
/// `SetSubnets` rows — which need a load balancer that is already placed.
async fn placed(
    router: &MultiServiceRouter,
    name: &str,
    lb_type: &str,
    scheme: &str,
) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", lb_type));
    if !scheme.is_empty() {
        form.push(p("Scheme", scheme));
    }
    form.push(p("Subnets.member.1", "subnet-fff00001"));
    form.push(p("Subnets.member.2", "subnet-fff00002"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup {name}: expected the load balancer to be placed, got {} {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup {name}: no ARN in {}", reply.body))
}

/// RULE: the same reading on `SetSubnets`, which replaces the subnets of a load balancer
/// already placed — so one call cannot pin on a load balancer what the other refuses to place
/// it with, and the sentence is the same for the type half and the scheme half.
#[tokio::test]
async fn set_subnets_refuses_an_unsupported_mapping_in_the_same_words() {
    let (router, _engine) = emulator();
    let application = placed(&router, "set-subnets-app", "application", "internet-facing").await;
    let network = placed(&router, "set-subnets-net", "network", "internet-facing").await;

    // (case, the load balancer the call addresses, the member pinned with its value, the
    // sentence) — one row for the half about the TYPE and one for the half about the SCHEME.
    let rows: [(&str, &str, &str, &str, &str); 2] = [
        (
            "an Elastic IP on an application load balancer",
            &application,
            "AllocationId",
            "eipalloc-0ccc0001",
            "Elastic IPs are not supported for load balancers with type 'application'",
        ),
        (
            "a private IPv4 address on an internet-facing network load balancer",
            &network,
            "PrivateIPv4Address",
            "10.0.9.5",
            "Private IPv4 addresses are not supported for load balancers with scheme \
             'internet-facing'",
        ),
    ];
    for (index, (case, load_balancer, member, value, refusal)) in rows.into_iter().enumerate() {
        let mut form = action("SetSubnets");
        form.push(p("LoadBalancerArn", load_balancer));
        // Two placements, so an Application Load Balancer's own floor of two zones is met
        // whatever the row pins, and the pinned member is on the first of them.
        form.push(p(
            "SubnetMappings.member.1.SubnetId",
            &format!("subnet-aaa9{index:04}"),
        ));
        form.push(p(&format!("SubnetMappings.member.1.{member}"), value));
        form.push(p(
            "SubnetMappings.member.2.SubnetId",
            &format!("subnet-bbb9{index:04}"),
        ));
        let reply = call(&router, &form).await;
        assert_eq!(
            (reply.status, reply.error_code(), message(&reply)),
            (
                400,
                INVALID_CONFIGURATION.to_string(),
                refusal.to_string()
            ),
            "case {case:?}: expected the refusal naming what is not supported, got {} {}",
            reply.status,
            reply.body
        );
    }
}
