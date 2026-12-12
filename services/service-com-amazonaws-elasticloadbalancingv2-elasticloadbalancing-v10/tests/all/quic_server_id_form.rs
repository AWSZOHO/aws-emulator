// SPDX-License-Identifier: CC0-1.0

//! The FORM of a `QuicServerId` a request carries — over the wire, through the router.
//!
//! The rule: `TargetDescription$QuicServerId` fixes the WIDTH of the value — "the ID consists
//! of the `0x` prefix followed by 16 hexadecimal characters"
//! (`smithy_query(query="shape",shape="TargetDescription")`), which is 18 characters — so a
//! value of any other width names no server id of any listener. The model's own `@length`
//! 1..256 admits it, so nothing ahead of the handler refuses it; the operation that carries
//! the member does, with this API's `ValidationError` (HTTP 400) and the fixed sentence that
//! states the width. A value of that width is carried as the member it is.
//!
//! The rule is the MEMBER's, not one operation's, so it is read the same way by every
//! operation that takes a `Targets` list — the registration that adds a target, the
//! deregistration that removes one and the health read that reports one — which is what the
//! rows below cross with the ways a value falls outside the form: one character short of it,
//! one past it, the prefix alone, the empty-ish single character, a value at the model's own
//! length maximum, and the over-long id on the SECOND target of a request whose first one is
//! well formed.

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, emulator, members, p};
use crate::target_group_attributes_and_modification::unescaped;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::QUIC_SERVER_ID_WIDTH_MESSAGE;

/// The awsQuery error code this API answers a value it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A server id of the documented form: the `0x` prefix and 16 lowercase hexadecimal
/// characters.
const WELL_FORMED: &str = "0x0123456789abcdef";

/// The address of the one target every row names, and the port its target group carries.
const TARGET: &str = "10.0.0.5";
const PORT: &str = "443";

/// Create the `TCP_QUIC` target group these rows name, and answer its ARN. A QUIC protocol is
/// the one a server id belongs to at all ("this value is required if the protocol is `QUIC` or
/// `TCP_QUIC`"), so the group the rule is read against is one of them.
async fn create_quic_target_group(router: &MultiServiceRouter, name: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "TCP_QUIC"));
    form.push(p("Port", PORT));
    form.push(p("VpcId", "vpc-0123456789abcdef0"));
    form.push(p("TargetType", "ip"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case create {name}: expected 200, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case create {name}: no ARN in {}", reply.body))
}

/// The form of a request that carries `targets` — each `(id, server id)` pair — to
/// `operation` on `target_group`.
fn targets_request(
    operation: &str,
    target_group: &str,
    targets: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut form = action(operation);
    form.push(p("TargetGroupArn", target_group));
    for (index, (id, server_id)) in targets.iter().enumerate() {
        let position = index + 1;
        form.push(p(&format!("Targets.member.{position}.Id"), id));
        form.push(p(
            &format!("Targets.member.{position}.QuicServerId"),
            server_id,
        ));
    }
    form
}

/// `count` characters of a hexadecimal-looking server id, prefix included, so a row differs
/// from the well-formed value in its WIDTH alone.
fn server_id_of_width(count: usize) -> String {
    let digits: String = std::iter::repeat_n('a', count.saturating_sub(2)).collect();
    format!("0x{digits}")
}

#[tokio::test]
async fn a_server_id_of_any_other_width_is_refused_by_every_operation_that_carries_one() {
    let (router, _engine) = emulator();
    let target_group = create_quic_target_group(&router, "quic-server-id-tg").await;

    // (case, the server id the request carries) — each one outside the documented width,
    // including the model's own length maximum, which nothing ahead of the handler refuses.
    let widths: [(&str, String); 5] = [
        ("one character short of the form", server_id_of_width(17)),
        ("one character past the form", server_id_of_width(19)),
        ("the prefix alone", "0x".to_string()),
        ("a single character", "0".to_string()),
        (
            "a value at the model's own length maximum",
            server_id_of_width(256),
        ),
    ];

    // The rule belongs to the member, so every operation that takes a `Targets` list reads
    // it: the one that adds a target, the one that removes one and the one that reports one.
    for operation in [
        "RegisterTargets",
        "DeregisterTargets",
        "DescribeTargetHealth",
    ] {
        for (width_case, server_id) in &widths {
            let case = format!("{operation}: {width_case}");
            let form = targets_request(operation, &target_group, &[(TARGET, server_id)]);
            let reply = call(&router, &form).await;
            let stated = reply.text("Message").map(|text| unescaped(&text));
            assert_eq!(
                (reply.status, reply.error_code(), stated),
                (
                    400,
                    VALIDATION_ERROR.to_string(),
                    Some(QUIC_SERVER_ID_WIDTH_MESSAGE.to_string())
                ),
                "case {case:?}: expected 400 {VALIDATION_ERROR} {QUIC_SERVER_ID_WIDTH_MESSAGE:?}, \
                 got {} body {}",
                reply.status,
                reply.body
            );
        }

        // The whole list is judged, not just its first entry: a well-formed target ahead of
        // the offending one does not carry the request past the rule.
        let case = format!("{operation}: the second target carries the over-long id");
        let form = targets_request(
            operation,
            &target_group,
            &[(TARGET, WELL_FORMED), ("10.0.0.6", &server_id_of_width(40))],
        );
        let reply = call(&router, &form).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, VALIDATION_ERROR.to_string()),
            "case {case:?}: expected 400 {VALIDATION_ERROR}, got {} body {}",
            reply.status,
            reply.body
        );
    }

    // And the refused registrations stored nothing: the group holds no target at all.
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", &target_group));
    let after = call(&router, &form).await;
    assert_eq!(
        (
            after.status,
            members(&after.body, "TargetHealthDescriptions").len()
        ),
        (200, 0),
        "case after the refusals: no target may have been registered, got {} body {}",
        after.status,
        after.body
    );
}

#[tokio::test]
async fn a_server_id_of_the_documented_width_is_carried() {
    let (router, _engine) = emulator();
    let target_group = create_quic_target_group(&router, "quic-server-id-accepted-tg").await;

    let registered = call(
        &router,
        &targets_request("RegisterTargets", &target_group, &[(TARGET, WELL_FORMED)]),
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "case a server id of the documented width: expected 200, got {} body {}",
        registered.status, registered.body
    );

    // Read back through the health reader, which carries the same member: the registration
    // the accepted request made is there, and the read is not refused either.
    let reported = call(
        &router,
        &targets_request(
            "DescribeTargetHealth",
            &target_group,
            &[(TARGET, WELL_FORMED)],
        ),
    )
    .await;
    assert_eq!(
        (reported.status, reported.text("Id")),
        (200, Some(TARGET.to_string())),
        "case a server id of the documented width: expected the registration to be reported, \
         got {} body {}",
        reported.status,
        reported.body
    );
}
