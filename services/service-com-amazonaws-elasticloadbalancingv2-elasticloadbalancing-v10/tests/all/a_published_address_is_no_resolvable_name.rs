// SPDX-License-Identifier: CC0-1.0

//! What the resolvers of this emulator answer for the value a load balancer PUBLISHES, and what
//! they answer for every value made OUT of it.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" —
//! the ONE value a client is handed and then RESOLVES — so the value the control plane published
//! resolves to that load balancer's own nodes, in every spelling a resolver may be handed it in;
//! a value MADE OUT of it is no value the load balancer published, so no resolver of this
//! emulator answers an address for one — the address stripped of its port, a label prefixed to it
//! the way a zonal name is prefixed to a name, and the load balancer's NAME with the socket's
//! port glued on.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`) and this emulator
//! serves every load balancer at a `host:port` of its own, which it publishes as that member
//! because a client outside this process dials the value as it stands — so THAT value is the one
//! a client resolves, and it stands for the load balancer's nodes exactly as the NAME Elastic
//! Load Balancing's own form gives it does (`state::published_names`, which states both halves).
//! Nothing sits UNDER the published value: the zonal names of the load balancer sit under its
//! name, so a label in front of the published address names nothing at all.
//!
//! What this suite adds beside its siblings: `published_load_balancer_names` and
//! `dualstack_node_addresses` pin WHICH names and values resolve and to which node addresses, and
//! `published_dns_name_is_a_host_name` pins the two values' FORMS read together. This one pins the
//! boundary of the same rule — the published value resolves, and every value made out of it by
//! prefixing a label, taking the port off or gluing the socket's port onto the name does not — so
//! a value the load balancer never published, answered as if it were one of its own, fails a row.
//!
//! The rows differ along what the rule generalises over: the FAMILY (every value the model's
//! `LoadBalancerTypeEnum` names), the SCHEME (`internal`, `internet-facing`, a request naming
//! none — whose documented default is the public one — and a family that carries none at all),
//! the shape of the caller's `Name`, how many subnets the load balancer is placed across, and the
//! Region it is created in; and the value asked about varies over the spellings a resolver may be
//! handed the published value in (as it stands, fully qualified, in another case), the address
//! with its port taken off, a zonal label prefixed to the address, and the NAME with the socket's
//! port glued on. No row asserts a literal host, port or generated id: the core assigns the
//! address and the service mints the id.
//!
//! The wire harness (`emulator`, `action`, `call_in_region`, `p`) is `provisioning_loop`'s and
//! the readings of a published address and of the name beside it (`published_host`,
//! `published_host_and_port`, `dialable_address`) are `load_balancer_dns_name_form`'s; nothing
//! here restates them.

use std::sync::Arc;

use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::{
    dialable_address, published_host, published_host_and_port,
};
use crate::provisioning_loop::{action, call_in_region, emulator, p};

/// The two Regions the rows run in: the one every other suite signs for, and a second one, so no
/// reading may depend on one Region.
const REGIONS: [&str; 2] = ["us-west-2", "ap-southeast-2"];

/// A label of an Availability Zone, prefixed to a value the way a load balancer's zonal name is
/// prefixed to its own name — one of the values that is no name of the load balancer when what it
/// sits in front of is an ADDRESS.
const ZONE_LABEL: &str = "us-west-2a";

/// One row: the case, the `Name` the create asks for, the `Type`, the `Scheme` it names (`None`
/// for a request that names none) and how many subnets it is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against the schemes it can carry, with names of different shapes.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer",
        name: "asked-alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer",
        name: "asked-alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 3,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`).
        case: "an application load balancer naming no scheme, with a one-character name",
        name: "q",
        lb_type: "application",
        // An Application Load Balancer is placed in at least two Availability Zones, so this row
        // varies the count above that floor rather than below it.
        scheme: None,
        subnets: 2,
    },
    Row {
        case: "an internal network load balancer with digits and hyphens in its name",
        name: "asked-nlb-7-private-01",
        lb_type: "network",
        scheme: Some("internal"),
        subnets: 1,
    },
    Row {
        case: "an internet-facing network load balancer",
        name: "asked-nlb-public",
        lb_type: "network",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", so this row names none at
        // all — the other way a request carries no `Scheme`.
        case: "a gateway load balancer",
        name: "asked-gwlb",
        lb_type: "gateway",
        scheme: None,
        subnets: 1,
    },
];

/// Create the load balancer `row` asks for in `region`, and answer its ARN beside the `DNSName`
/// it published.
async fn create(router: &MultiServiceRouter, region: &str, row: &Row) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    if row.lb_type == "gateway" {
        // A Gateway Load Balancer carries IPv4 addresses alone.
        form.push(p("IpAddressType", "ipv4"));
    }
    for index in 1..=row.subnets {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_in_region(router, region, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    (arn, published)
}

/// The `DNSName` a later `DescribeLoadBalancers` reports for `arn`.
async fn described(router: &MultiServiceRouter, region: &str, case: &str, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call_in_region(router, region, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// Every value MADE OUT of the address this emulator serves the load balancer at that a resolver
/// may be handed — none of which is a value the load balancer published — each beside how the row
/// names it: the address with its port taken off, the address under a zonal label, and the NAME
/// with the socket's port glued on.
fn made_out_of_the_published_address(served: &str, name: &str) -> Vec<(String, String)> {
    let (host, port) = published_host_and_port(served);
    let port = port.unwrap_or_else(|| {
        panic!("the served address {served:?} carries no port the socket answers on")
    });
    vec![
        ("the served address without its port".to_string(), host.to_string()),
        (
            "a zonal label in front of the served address".to_string(),
            format!("{ZONE_LABEL}.{served}"),
        ),
        (
            "the name with the socket's port glued on".to_string(),
            format!("{name}:{port}"),
        ),
    ]
}

/// Every spelling of the value the control plane PUBLISHED that a resolver may be handed it in:
/// as it stands, fully qualified, and in another case — a name is compared without regard to case
/// (RFC 4343).
fn published_spellings(published: &str) -> Vec<(String, String)> {
    vec![
        ("the published value as it stands".to_string(), published.to_string()),
        (
            "the published value fully qualified".to_string(),
            format!("{published}."),
        ),
        (
            "the published value in upper case".to_string(),
            published.to_ascii_uppercase(),
        ),
    ]
}

/// Judge one load balancer's two values at the seam every resolver of this emulator asks: the
/// NAME and the VALUE the control plane published each answer with this load balancer's nodes,
/// and nothing MADE OUT of the published address answers at all.
fn assert_only_the_published_values_resolve(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    published: &str,
) {
    let register = PublishedResourceNameRegister::of(&**engine)
        .expect("the shared engine vends the published-name register");
    let name = published_host(engine, published);

    // The positive half, which is what the negative half is told apart from: the NAME resolves to
    // this load balancer's nodes, so a row that answers nothing for a value made out of the
    // address is answering a question the register can answer at all.
    let resolved = register.addresses_of(&name);
    assert!(
        !resolved.is_empty(),
        "case {case:?}: expected the name {name:?} to resolve to this load balancer's nodes, got \
         {resolved:?}"
    );

    // And the VALUE the control plane published — "the public DNS name of the load balancer", the
    // one value a client is handed and then resolves — stands for the very same nodes, in every
    // spelling a resolver may be handed it in.
    for (asked_as, asked) in published_spellings(published) {
        let answered = register.addresses_of(&asked);
        assert_eq!(
            answered, resolved,
            "case {case:?} ({asked_as}): expected {asked:?} to resolve to this load balancer's \
             nodes {resolved:?}, got {answered:?}"
        );
    }

    // And the negative half: no value MADE OUT of the address this emulator serves the load
    // balancer at is a value the load balancer published, so no resolver of this emulator answers
    // an address for one.
    for (asked_as, asked) in
        made_out_of_the_published_address(&dialable_address(engine, published), &name)
    {
        let answered = register.addresses_of(&asked);
        assert!(
            answered.is_empty(),
            "case {case:?} ({asked_as}): expected {asked:?} to resolve to no address, got \
             {answered:?}"
        );
    }
}

/// RULE: see the module docs — every family and scheme is served by this emulator at an address
/// of its own, which it publishes as its `DNSName`: that value resolves to this load balancer's
/// nodes in every spelling a resolver may be handed it in, while no resolver of this emulator
/// answers an address for a value MADE OUT of it — it stripped of its port, a label prefixed to
/// it, or the load balancer's name with the socket's port glued on — before and after a read and
/// a configuration change.
#[tokio::test]
async fn a_published_address_is_no_name_a_resolver_of_this_emulator_answers() {
    for region in REGIONS {
        let (router, engine) = emulator();
        for row in ROWS {
            let case = row.case;
            let (arn, published) = create(&router, region, row).await;
            assert_only_the_published_values_resolve(case, &engine, &published);

            // The value a later read reports is the same one, and it resolves the same way.
            let reported = described(&router, region, case, &arn).await;
            assert_eq!(
                reported, published,
                "case {case:?} in {region}: a read must report the value the create published"
            );
            assert_only_the_published_values_resolve(case, &engine, &reported);

            // A configuration change moves neither value, so neither reading changes with it.
            let mut form = action("ModifyLoadBalancerAttributes");
            form.push(p("LoadBalancerArn", &arn));
            form.push(p("Attributes.member.1.Key", "deletion_protection.enabled"));
            form.push(p("Attributes.member.1.Value", "true"));
            let written = call_in_region(&router, region, &form).await;
            assert_eq!(
                written.status, 200,
                "case {case:?} in {region}: expected the attribute write to be served, got {} \
                 body {}",
                written.status, written.body
            );
            let after = described(&router, region, case, &arn).await;
            assert_eq!(
                after, published,
                "case {case:?} in {region}: expected the published value to survive a \
                 configuration change"
            );
            assert_only_the_published_values_resolve(case, &engine, &after);
        }
    }
}
