// SPDX-License-Identifier: CC0-1.0

//! The value a constraint clause of this service quotes — over the wire, through the router.
//!
//! The rule: a request refused before any handler runs earns one clause per violation,
//! `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`, and the
//! value between the quotes is the one the REQUEST carried, rendered the way that value
//! renders — a string as its own characters however many it sent, a list as its elements in
//! request order (`[<element>, …]`), a structure element as
//! `<ShapeName>(<member>=<value>, …)`. Nothing else about the refusal moves: the 400, the
//! `ValidationError` code, the clause count, the member path and the requirement are the
//! boundary validator's.
//!
//! The rows differ along what the rule generalises over: the operation (five of them), the
//! member and its nesting (a top-level member, a member of a structure member, a member of a
//! list's first and second element), the bound the member declares (128, 256 and 1000), the
//! length of the value (just past the bound, and several times past it) and, for the
//! collection rule, the number of elements the request carried and the text they hold.

use crate::listener_rules::create_load_balancer;
use crate::provisioning_loop::{action, call, create_http_target_group, emulator, p};
use crate::target_group_attributes_and_modification::unescaped;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code every refusal below carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// One row of the over-long-value table: the case, the operation it is sent to, the form
/// fields beside `Action`/`Version`, the value the clause must quote, the member path it is
/// stated at, and the maximum that member declares.
struct LengthRow {
    case: &'static str,
    operation: &'static str,
    fields: Vec<(String, String)>,
    value: String,
    path: &'static str,
    max: usize,
}

/// The whole message AWS states for ONE broken `@length` maximum: the envelope over a single
/// clause, quoting `value` at `path` against the bound `max`.
fn one_length_error(value: &str, path: &str, max: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must have length less than or equal to {max}"
    )
}

/// `count` copies of `unit` — a value of a stated length made of one character the member's
/// own `@pattern` admits, so the only requirement it breaks is the length bound.
fn repeated(unit: char, count: usize) -> String {
    std::iter::repeat_n(unit, count).collect()
}

/// A COIP pool id of `length` characters: the prefix `CustomerOwnedIpv4Pool`'s pattern
/// requires (`^(ipv4pool-coip-)[a-zA-Z0-9]+$`,
/// `smithy_query(query="operation",operation="CreateLoadBalancer")`) and alphanumeric filler
/// to the stated length, so a row past the length maximum breaks that bound alone.
fn coip_pool(length: usize) -> String {
    let prefix = "ipv4pool-coip-";
    format!("{prefix}{}", repeated('a', length - prefix.len()))
}

/// An IPAM pool id of `length` characters, built the same way from `IpamPoolId`'s own pattern
/// (`^(ipam-pool-)[a-zA-Z0-9]+$`, `smithy_query(query="shape",shape="IpamPools")`).
fn ipam_pool(length: usize) -> String {
    let prefix = "ipam-pool-";
    format!("{prefix}{}", repeated('a', length - prefix.len()))
}

/// Send `form` and assert the one clause it earns quotes `value` at `path` against `max`.
async fn refused_quoting(
    router: &MultiServiceRouter,
    case: &str,
    form: &[(String, String)],
    value: &str,
    path: &str,
    max: usize,
) {
    let reply = call(router, form).await;
    let stated = reply.text("Message").map(|text| unescaped(&text));
    let want = one_length_error(value, path, max);
    assert_eq!(
        (reply.status, reply.error_code(), stated.clone()),
        (400, VALIDATION_ERROR.to_string(), Some(want.clone())),
        "case {case:?}: expected 400 {VALIDATION_ERROR} with {want:?}, got {} body {}",
        reply.status,
        reply.body
    );
    let stated = stated.unwrap_or_default();
    // The two renderings the validating walk writes in place of a value, neither of which
    // any caller sent: the elision marker and the collection's size summary.
    assert!(
        !stated.contains(" bytes]") && !stated.contains("... ["),
        "case {case:?}: the clause must quote the value rather than an elision of it, got \
         {stated:?}"
    );
}

#[tokio::test]
async fn an_over_long_value_is_quoted_in_full_whichever_member_carried_it() {
    let (router, _engine) = emulator();
    let target_group = create_http_target_group(&router, "quoted-value-tg").await;
    let load_balancer = create_load_balancer(&router, "quoted-value-lb").await;

    // A target id the model admits, so a row that is about ANOTHER member's bound carries
    // nothing else that could be refused.
    let target = "i-0123456789abcdef0";

    let rows: Vec<LengthRow> = vec![
        LengthRow {
            case: "a server id one character past its bound",
            operation: "DeregisterTargets",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Targets.member.1.Id", target),
                p("Targets.member.1.QuicServerId", &repeated('a', 257)),
            ],
            value: repeated('a', 257),
            path: "targets.1.member.quicServerId",
            max: 256,
        },
        LengthRow {
            case: "a server id several times past its bound",
            operation: "DeregisterTargets",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Targets.member.1.Id", target),
                p("Targets.member.1.QuicServerId", &repeated('b', 1200)),
            ],
            value: repeated('b', 1200),
            path: "targets.1.member.quicServerId",
            max: 256,
        },
        LengthRow {
            case: "the over-long server id on the second target",
            operation: "DeregisterTargets",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Targets.member.1.Id", target),
                p("Targets.member.1.QuicServerId", "0x0123456789abcdef"),
                p("Targets.member.2.Id", "i-0123456789abcdef1"),
                p("Targets.member.2.QuicServerId", &repeated('c', 300)),
            ],
            value: repeated('c', 300),
            path: "targets.2.member.quicServerId",
            max: 256,
        },
        LengthRow {
            case: "a tag value one character past its bound",
            operation: "AddTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("Tags.member.1.Key", "quoted"),
                p("Tags.member.1.Value", &repeated('d', 257)),
            ],
            value: repeated('d', 257),
            path: "tags.1.member.value",
            max: 256,
        },
        LengthRow {
            case: "the over-long tag value on the second tag",
            operation: "AddTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("Tags.member.1.Key", "quoted"),
                p("Tags.member.1.Value", "short"),
                p("Tags.member.2.Key", "quoted-too"),
                p("Tags.member.2.Value", &repeated('e', 900)),
            ],
            value: repeated('e', 900),
            path: "tags.2.member.value",
            max: 256,
        },
        LengthRow {
            case: "a tag key past its own smaller bound",
            operation: "AddTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("Tags.member.1.Key", &repeated('f', 129)),
                p("Tags.member.1.Value", "short"),
            ],
            value: repeated('f', 129),
            path: "tags.1.member.key",
            max: 128,
        },
        LengthRow {
            case: "a COIP pool one character past its bound",
            operation: "CreateLoadBalancer",
            fields: vec![
                p("Name", "quoted-value-coip"),
                p("Subnets.member.1", "subnet-11111111"),
                p("Subnets.member.2", "subnet-22222222"),
                p("CustomerOwnedIpv4Pool", &coip_pool(257)),
            ],
            value: coip_pool(257),
            path: "customerOwnedIpv4Pool",
            max: 256,
        },
        LengthRow {
            case: "an IPAM pool id past its much larger bound",
            operation: "CreateLoadBalancer",
            fields: vec![
                p("Name", "quoted-value-ipam"),
                p("Subnets.member.1", "subnet-11111111"),
                p("Subnets.member.2", "subnet-22222222"),
                p("IpamPools.Ipv4IpamPoolId", &ipam_pool(1001)),
            ],
            value: ipam_pool(1001),
            path: "ipamPools.ipv4IpamPoolId",
            max: 1000,
        },
        LengthRow {
            case: "an attribute key one character past its bound",
            operation: "ModifyTargetGroupAttributes",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Attributes.member.1.Key", &repeated('g', 257)),
                p("Attributes.member.1.Value", "false"),
            ],
            value: repeated('g', 257),
            path: "attributes.1.member.key",
            max: 256,
        },
        LengthRow {
            case: "the over-long attribute key on the second attribute",
            operation: "ModifyTargetGroupAttributes",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Attributes.member.1.Key", "stickiness.enabled"),
                p("Attributes.member.1.Value", "false"),
                p("Attributes.member.2.Key", &repeated('h', 600)),
                p("Attributes.member.2.Value", "false"),
            ],
            value: repeated('h', 600),
            path: "attributes.2.member.key",
            max: 256,
        },
    ];

    for row in rows {
        let mut form = action(row.operation);
        form.extend(row.fields);
        refused_quoting(&router, row.case, &form, &row.value, row.path, row.max).await;
    }

    // And nothing the refused requests carried was written: the load balancer holds none of
    // the tags those rows tried to add.
    let mut form = action("DescribeTags");
    form.push(p("ResourceArns.member.1", &load_balancer));
    let after = call(&router, &form).await;
    assert_eq!(
        (after.status, after.text("Key")),
        (200, None),
        "case after the refusals: no tag may have been written, got {} body {}",
        after.status,
        after.body
    );
}

/// The elements of `carried` as a clause quoting the whole list renders them: each element as
/// the structure the model declares it to be, comma-separated, in brackets.
fn rendered_attributes(carried: &[(String, String)]) -> String {
    let elements: Vec<String> = carried
        .iter()
        .map(|(key, value)| format!("LoadBalancerAttribute(key={key}, value={value})"))
        .collect();
    format!("[{}]", elements.join(", "))
}

/// `count` load-balancer attributes: the first ones are keys this API documents, the rest are
/// generated, so a row's size is what varies and every element satisfies the element shape's
/// own requirements (`^[a-zA-Z0-9._]+$` on the key).
fn attributes(count: usize) -> Vec<(String, String)> {
    let documented = [
        ("deletion_protection.enabled", "false"),
        ("load_balancing.cross_zone.enabled", "true"),
        ("access_logs.s3.enabled", "false"),
    ];
    (0..count)
        .map(|index| match documented.get(index) {
            Some((key, value)) => ((*key).to_string(), (*value).to_string()),
            None => (format!("routing.http.setting.{index}"), format!("v{index}")),
        })
        .collect()
}

/// The form of a `ModifyLoadBalancerAttributes` request carrying `carried` on
/// `load_balancer`.
fn attribute_write(load_balancer: &str, carried: &[(String, String)]) -> Vec<(String, String)> {
    let mut form = action("ModifyLoadBalancerAttributes");
    form.push(p("LoadBalancerArn", load_balancer));
    for (index, (key, value)) in carried.iter().enumerate() {
        let position = index + 1;
        form.push(p(&format!("Attributes.member.{position}.Key"), key));
        form.push(p(&format!("Attributes.member.{position}.Value"), value));
    }
    form
}

#[tokio::test]
async fn a_bounded_collection_is_quoted_as_the_elements_the_request_carried() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "quoted-collection-lb").await;

    // (case, the attributes the request carries) — the rows differ in the COUNT past the
    // declared maximum of 20 (`smithy_query(query="shape",shape="LoadBalancerAttributes")`)
    // and in the text the elements hold.
    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        ("one attribute past the maximum", attributes(21)),
        ("several attributes past the maximum", attributes(26)),
        (
            "an element whose value holds the separators of the rendering",
            {
                let mut carried = attributes(21);
                carried[20] = ("routing.http.separators".to_string(), "a, b=c".to_string());
                carried
            },
        ),
    ];

    for (case, carried) in rows {
        let form = attribute_write(&load_balancer, &carried);
        let rendered = rendered_attributes(&carried);
        refused_quoting(&router, case, &form, &rendered, "attributes", 20).await;

        let reply = call(&router, &form).await;
        let stated = reply
            .text("Message")
            .map(|text| unescaped(&text))
            .unwrap_or_default();
        assert!(
            !stated.contains(" items"),
            "case {case:?}: the clause must state the elements rather than how many there \
             were, got {stated:?}"
        );
    }

    // A request AT the maximum breaks no bound on the member, so the clause is not stated at
    // all: whatever else such a request earns, it is not this constraint.
    let form = attribute_write(&load_balancer, &attributes(20));
    let reply = call(&router, &form).await;
    let stated = reply
        .text("Message")
        .map(|text| unescaped(&text))
        .unwrap_or_default();
    assert!(
        !stated.contains("failed to satisfy constraint"),
        "case a request at the maximum: expected no constraint clause, got {} body {}",
        reply.status,
        reply.body
    );
}
