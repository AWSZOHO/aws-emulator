// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service QUOTES: the value the request carried.
//!
//! The rule these cases span: a request refused before any handler runs for a value outside
//! a constraint the model declares states one clause per violation —
//! `Value '<the submitted value>' at '<member path>' failed to satisfy constraint:
//! <requirement>` — in which the value half is the value the REQUEST carried, whole, however
//! long it was; a clause about a COLLECTION member states the collection itself, rendered as
//! its elements in brackets with a structure element printed `<Shape>(<member>=<value>, …)`.
//! The value half is the only place the server reports the offending input back, so a caller
//! comparing it against what it sent has to find its own bytes there — never a rendering the
//! server made up, such as a byte-bounded prefix followed by a marker naming how much was
//! sent, or a count of a list's items.
//!
//! The tables below therefore vary what the rule generalises over — which operation, which
//! member, the KIND of constraint the value broke, how far past the bound it was, and whether
//! the rejected value is a single string or a whole list — rather than replaying one recorded
//! request. Every case goes over the wire this service speaks (awsJson1_1, `POST /` with
//! `X-Amz-Target: Route53Resolver.<OperationName>`) through the router the emulator mounts,
//! so what is asserted is the HTTP behaviour.

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, string_member, Emulator};

/// The two renderings the framework's own validating walk stores in place of a value it
/// cannot quote: the marker it closes an elided value with, and the opening of that marker.
/// Neither is text any caller sent, and neither appears in an AWS constraint clause.
const WALK_RENDERINGS: [&str; 2] = ["... [", " bytes]"];

/// The `Message` a refusal of this service carries, whichever casing the envelope spells the
/// member in.
fn message(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// Assert that `operation` refuses `body` with the ONE clause stating `expected_value` at
/// `path` for a `@length` maximum of `max`, and that nothing of the framework's own
/// rendering of a value reached the message.
async fn assert_length_clause(
    router: &Emulator,
    case: &str,
    operation: &str,
    body: Value,
    expected_value: &str,
    path: &str,
    max: usize,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a value outside the declared length must be refused, got {status}: \
         {parsed}"
    );
    assert!(
        error_type(&parsed).contains("ValidationException"),
        "case {case:?}: the refusal must name ValidationException, got {parsed}"
    );
    let stated = message(&parsed);
    let expected = format!(
        "1 validation error detected: Value '{expected_value}' at '{path}' failed to satisfy \
         constraint: Member must have length less than or equal to {max}"
    );
    assert_eq!(
        stated, expected,
        "case {case:?}: the clause must quote the whole value the request carried at {path:?}, \
         got a message of {} characters",
        stated.chars().count()
    );
    for rendering in WALK_RENDERINGS {
        assert!(
            !stated.contains(rendering),
            "case {case:?}: no rendering the server made up may reach the message, got \
             {rendering:?} in a message of {} characters",
            stated.chars().count()
        );
    }
}

/// One `AssociateFirewallRuleGroup` request carrying `tags`, with every other required member
/// inside its own constraints so the tag is the only thing that can be refused.
fn associate_with_tags(tags: Value) -> Value {
    json!({
        "CreatorRequestId": "quoted-value-request",
        "FirewallRuleGroupId": "rslvr-frg-quoted",
        "VpcId": "vpc-quoted",
        "Priority": 100,
        "Name": "quoted-association",
        "Tags": tags,
    })
}

/// A clause about a single string member quotes the whole value the request carried, at every
/// operation and member whose shape declares a length maximum — whether that value is one
/// character past the bound or many times it.
///
/// The rows span the three sizes that decide what the framework's own walk stored (inside its
/// echo ceiling, one byte past it, far past it), the two member positions a clause names (a
/// top-level member and a member of a structure inside a list, whose path carries the
/// element's 1-based position), and the whole spread of declared maxima this model carries —
/// from a 64-character name through a 255-character ARN to the 30,000-character resource
/// policy documents, which is the largest maximum any member of it declares
/// (`smithy_query(query="shape", shape="ResolverRulePolicy")`).
#[tokio::test]
async fn a_length_clause_quotes_the_whole_submitted_value() {
    let router = emulator();

    // Each policy document is a well-formed policy padded with spaces past the maximum the
    // member's shape declares, which is how a document goes past a bound without becoming
    // something other than a policy.
    let policy = |padding: usize| {
        format!(
            "{}{}",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":["route53resolver:GetResolverRule"],"Resource":"*"}]}"#,
            " ".repeat(padding)
        )
    };
    let padded_to = |length: usize| policy(length.saturating_sub(policy(0).len()));

    let tag_value_just_past = "v".repeat(257);
    let tag_value_far_past = "w".repeat(4_096);
    let tag_key_inside_the_echo_ceiling = "k".repeat(129);
    let name_far_past = "n".repeat(300);
    let arn_prefix = "arn:aws:route53resolver:us-east-1:123456789012:resolver-rule/";
    let arn_just_past = format!("{arn_prefix}{}", "r".repeat(256 - arn_prefix.len()));
    let rule_policy = padded_to(30_001);
    let query_log_policy = padded_to(30_500);
    let firewall_policy = padded_to(31_234);

    assert_eq!(
        arn_just_past.len(),
        256,
        "the ARN row must sit one character past the 255-character maximum, got {}",
        arn_just_past.len()
    );

    for (case, operation, body, value, path, max) in [
        (
            "a tag value one character past its maximum",
            "AssociateFirewallRuleGroup",
            associate_with_tags(json!([{ "Key": "env", "Value": tag_value_just_past }])),
            tag_value_just_past.as_str(),
            "tags.1.member.value",
            256,
        ),
        (
            "a tag value far past its maximum, at the second tag",
            "AssociateFirewallRuleGroup",
            associate_with_tags(json!([
                { "Key": "env", "Value": "production" },
                { "Key": "owner", "Value": tag_value_far_past },
            ])),
            tag_value_far_past.as_str(),
            "tags.2.member.value",
            256,
        ),
        (
            "a tag key past its maximum but inside the framework's echo ceiling",
            "AssociateFirewallRuleGroup",
            associate_with_tags(json!([{ "Key": tag_key_inside_the_echo_ceiling, "Value": "v" }])),
            tag_key_inside_the_echo_ceiling.as_str(),
            "tags.1.member.key",
            128,
        ),
        (
            "a rule-group name far past its maximum",
            "CreateFirewallRuleGroup",
            json!({ "CreatorRequestId": "quoted-name", "Name": name_far_past }),
            name_far_past.as_str(),
            "name",
            64,
        ),
        (
            "a resource ARN one character past its maximum, exactly at the echo ceiling",
            "TagResource",
            json!({ "ResourceArn": arn_just_past, "Tags": [{ "Key": "env", "Value": "v" }] }),
            arn_just_past.as_str(),
            "resourceArn",
            255,
        ),
        (
            "a resolver-rule policy document one character past its maximum",
            "PutResolverRulePolicy",
            json!({
                "Arn": "arn:aws:route53resolver:us-east-1:123456789012:resolver-rule/rslvr-rr-1",
                "ResolverRulePolicy": rule_policy,
            }),
            rule_policy.as_str(),
            "resolverRulePolicy",
            30_000,
        ),
        (
            "a query-log-config policy document far past its maximum",
            "PutResolverQueryLogConfigPolicy",
            json!({
                "Arn": "arn:aws:route53resolver:us-east-1:123456789012:resolver-query-log-config/rslvr-qlc-1",
                "ResolverQueryLogConfigPolicy": query_log_policy,
            }),
            query_log_policy.as_str(),
            "resolverQueryLogConfigPolicy",
            30_000,
        ),
        (
            "a firewall rule-group policy document far past its maximum",
            "PutFirewallRuleGroupPolicy",
            json!({
                "Arn": "arn:aws:route53resolver:us-east-1:123456789012:firewall-rule-group/rslvr-frg-1",
                "FirewallRuleGroupPolicy": firewall_policy,
            }),
            firewall_policy.as_str(),
            "firewallRuleGroupPolicy",
            30_000,
        ),
    ] {
        assert_length_clause(&router, case, operation, body, value, path, max).await;
    }
}

/// A clause about a LIST member quotes the list the request carried — its elements in
/// brackets, each structure element printed under its shape's name over the members the
/// request set — rather than a count of how many elements there were.
///
/// The rows vary the one thing the rule generalises over for a collection: how many elements
/// past the declared maximum the request sent, so the clause is the whole list whatever its
/// size. A row at the bound is served rather than refused for the list's length, so the
/// refusals are about the constraint and not about long lists outright.
#[tokio::test]
async fn a_length_clause_about_a_list_quotes_the_list_the_request_carried() {
    let router = emulator();

    // `UpdateIpAddresses` admits at most 50 entries
    // (`smithy_query(query="shape", shape="UpdateIpAddresses")`), and each entry requires an
    // `IpId` and an `Ipv6`, both inside their own bounds here so the list's own length is the
    // only thing refused.
    const MAX_UPDATE_IP_ADDRESSES: usize = 50;
    let entries = |count: usize| -> Vec<Value> {
        (1..=count)
            .map(|at| json!({ "IpId": format!("rni-{at:04}"), "Ipv6": format!("2001:db8::{at:x}") }))
            .collect()
    };
    let rendered = |count: usize| -> String {
        let elements: Vec<String> = (1..=count)
            .map(|at| format!("UpdateIpAddress(ipId=rni-{at:04}, ipv6=2001:db8::{at:x})"))
            .collect();
        format!("[{}]", elements.join(", "))
    };

    for (case, count) in [
        ("one entry past the maximum", MAX_UPDATE_IP_ADDRESSES + 1),
        ("ten entries past the maximum", MAX_UPDATE_IP_ADDRESSES + 10),
    ] {
        assert_length_clause(
            &router,
            case,
            "UpdateResolverEndpoint",
            json!({
                "ResolverEndpointId": "rslvr-in-quoted",
                "UpdateIpAddresses": entries(count),
            }),
            &rendered(count),
            "updateIpAddresses",
            MAX_UPDATE_IP_ADDRESSES,
        )
        .await;
    }

    // At the bound the list passes the constraint walk, so whatever answers the request is
    // not a clause about `updateIpAddresses`.
    let (_, parsed) = call(
        &router,
        "UpdateResolverEndpoint",
        json!({
            "ResolverEndpointId": "rslvr-in-quoted",
            "UpdateIpAddresses": entries(MAX_UPDATE_IP_ADDRESSES),
        }),
    )
    .await;
    let stated = message(&parsed);
    assert!(
        !stated.contains("at 'updateIpAddresses'"),
        "case \"at the bound\": a list of the largest admitted size must pass the length \
         constraint, got {stated:?}"
    );
}
