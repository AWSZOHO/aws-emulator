// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the value a DNS Firewall rule reports as its block
//! override target.
//!
//! The rule under test: `BlockOverrideDomain` is a caller-supplied record value
//! the service only stores, so every operation that reports a rule reports it
//! byte for byte as the request wrote it, with nothing appended, removed or case
//! folded. The model constrains the member by LENGTH alone — target
//! `BlockOverrideDomain` @length 1..255, no `pattern` and no normalization trait
//! (`smithy_query(query="shape",shape="BlockOverrideDomain,FirewallRule")`) —
//! and its meaning is "the custom DNS record to send back in response to the
//! query", whose format `BlockOverrideDnsType` "determines": a record VALUE the
//! rule carries, not a name this service matches a query against or resolves.
//! Appending a root label would also carry a value of the greatest length the
//! model admits past that bound.
//!
//! The table spans what the rule generalises over: whether the value arrived
//! rooted, its case (lower, upper, mixed), the kind of labels it carries (ASCII,
//! a punycode/ACE label, an underscored label, a single label), and its length
//! at both published bounds — one character and 255.
//!
//! Every write path is driven: the single and the batch create, and the single
//! and the batch update; every read path is read back: the create's and the
//! update's own answer and `ListFirewallRules`.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{emulator, ok, string_member, Emulator};

/// One row: how the request spells the override target, and how a second write
/// of the same rule spells it.
///
/// Both are values the rule must report exactly as written, so the second one
/// also shows that a later write replaces the first spelling rather than being
/// folded onto it.
struct OverrideRow {
    case: &'static str,
    written: String,
    rewritten: String,
}

/// A value of exactly `length` characters made of DNS-shaped labels, for the
/// rows that sit on the published length bounds of `BlockOverrideDomain`
/// (@length 1..255).
fn value_of_length(length: usize) -> String {
    // 63-character labels, the longest a DNS label may be (RFC 1035 §2.3.4),
    // separated by dots and cut to the length the row asks for.
    let mut value = String::new();
    while value.len() < length {
        if !value.is_empty() {
            value.push('.');
        }
        let label = "a".repeat(63);
        value.push_str(&label);
    }
    value.truncate(length);
    // A value must not end on the separator, so a cut landing on a dot is
    // closed with a label character instead.
    if value.ends_with('.') {
        value.pop();
        value.push('a');
    }
    value
}

/// The spellings this suite drives through every write and read path.
fn rows() -> Vec<OverrideRow> {
    vec![
        OverrideRow {
            case: "an unrooted target",
            written: "blocked.example.com".to_string(),
            rewritten: "other.example.com".to_string(),
        },
        OverrideRow {
            case: "a target the caller rooted",
            written: "blocked.example.com.".to_string(),
            rewritten: "other.example.com.".to_string(),
        },
        OverrideRow {
            case: "a target in mixed case",
            written: "BlockEd.Example.COM".to_string(),
            rewritten: "OtHeR.Example.Com.".to_string(),
        },
        OverrideRow {
            case: "a target in upper case",
            written: "BLOCKED.EXAMPLE.COM".to_string(),
            rewritten: "OTHER.EXAMPLE.COM".to_string(),
        },
        OverrideRow {
            case: "a punycode target in mixed case",
            written: "XN--E1AFMKFD.Example".to_string(),
            rewritten: "xn--e1afmkfd.example.".to_string(),
        },
        OverrideRow {
            case: "an underscored label",
            written: "_sinkhole.Example.test".to_string(),
            rewritten: "_other.example.test.".to_string(),
        },
        OverrideRow {
            case: "a single label",
            written: "SinkHole".to_string(),
            rewritten: "sinkhole.".to_string(),
        },
        OverrideRow {
            case: "a target of the least length the model admits",
            written: value_of_length(1),
            rewritten: "b".to_string(),
        },
        OverrideRow {
            case: "a target of the greatest length the model admits",
            written: value_of_length(255),
            rewritten: value_of_length(254),
        },
    ]
}

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// Create one domain list and answer the id Route 53 Resolver minted for it.
async fn domain_list(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers with the FirewallDomainList"),
        "Id",
    )
}

/// The rule of `group` that matches `list`, as `ListFirewallRules` reports it.
async fn listed_rule(router: &Emulator, case: &str, group: &str, list: &str) -> Value {
    let listed = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the listing carries FirewallRules, got {listed}"))
        .iter()
        .find(|rule| string_member(rule, "FirewallDomainListId") == list)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the rule must be listed, got {listed}"))
}

/// The members a rule matching `list` at `priority` is created with, carrying
/// `target` as its override record.
fn override_rule(group: &str, list: &str, name: &str, priority: i64, target: &str) -> Value {
    json!({
        "CreatorRequestId": format!("rule-{name}"),
        "FirewallRuleGroupId": group,
        "FirewallDomainListId": list,
        "Name": name,
        "Priority": priority,
        "Action": "BLOCK",
        "BlockResponse": "OVERRIDE",
        "BlockOverrideDomain": target,
        "BlockOverrideDnsType": "CNAME",
        "BlockOverrideTtl": 60,
    })
}

/// `CreateFirewallRule` reports the target as written, and so does the listing
/// that reads the stored rule back.
#[tokio::test]
async fn a_created_rule_reports_the_target_as_written() {
    let router = emulator();
    let group = rule_group(&router, "override-create-group").await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        // One domain list per row, so each rule matches a source of its own and
        // is addressable by it.
        let list = domain_list(&router, &format!("override-create-{index}")).await;
        let created = ok(
            &router,
            "CreateFirewallRule",
            override_rule(
                &group,
                &list,
                &format!("override-create-{index}"),
                100 + i64::try_from(index).expect("a small index") * 10,
                &row.written,
            ),
        )
        .await;
        let rule = created
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the create answers the rule, got {created}"));
        let reported = string_member(rule, "BlockOverrideDomain");
        assert_eq!(
            reported, row.written,
            "case {case:?}: expected the create to report {:?}, got {reported:?}",
            row.written
        );

        // What the rule HOLDS is that same value, and not something one response
        // computed: a later read reports it unchanged.
        let found = listed_rule(&router, case, &group, &list).await;
        let listed = string_member(&found, "BlockOverrideDomain");
        assert_eq!(
            listed, row.written,
            "case {case:?}: expected the listing to report {:?}, got {listed:?}",
            row.written
        );
    }
}

/// `BatchCreateFirewallRule` — the other create path — reports it the same way,
/// and so does the listing.
#[tokio::test]
async fn a_batch_created_rule_reports_the_target_as_written() {
    let router = emulator();
    let group = rule_group(&router, "override-batch-create-group").await;

    let rows = rows();
    let mut lists = Vec::new();
    let mut entries = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let list = domain_list(&router, &format!("override-batch-create-{index}")).await;
        entries.push(override_rule(
            &group,
            &list,
            &format!("override-batch-create-{index}"),
            100 + i64::try_from(index).expect("a small index") * 10,
            &row.written,
        ));
        lists.push(list);
    }

    let body = ok(
        &router,
        "BatchCreateFirewallRule",
        json!({ "CreateFirewallRuleEntries": entries }),
    )
    .await;
    let created = body
        .get("CreatedFirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the batch must report CreatedFirewallRules, got {body}"));
    assert_eq!(
        created.len(),
        rows.len(),
        "every entry of the batch must be created, got {body}"
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let list = &lists[index];
        let rule = created
            .iter()
            .find(|rule| string_member(rule, "FirewallDomainListId") == *list)
            .unwrap_or_else(|| panic!("case {case:?}: the batch answers the rule, got {body}"));
        let reported = string_member(rule, "BlockOverrideDomain");
        assert_eq!(
            reported, row.written,
            "case {case:?}: expected the batch create to report {:?}, got {reported:?}",
            row.written
        );

        let found = listed_rule(&router, case, &group, list).await;
        let listed = string_member(&found, "BlockOverrideDomain");
        assert_eq!(
            listed, row.written,
            "case {case:?}: expected the listing to report {:?}, got {listed:?}",
            row.written
        );
    }
}

/// `UpdateFirewallRule` and `BatchUpdateFirewallRule` each replace the target
/// with the value they carry, as written, and the listing reports what they
/// answered.
#[tokio::test]
async fn an_updated_rule_reports_the_target_as_written() {
    let router = emulator();
    let group = rule_group(&router, "override-update-group").await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let list = domain_list(&router, &format!("override-update-{index}")).await;
        ok(
            &router,
            "CreateFirewallRule",
            override_rule(
                &group,
                &list,
                &format!("override-update-{index}"),
                100 + i64::try_from(index).expect("a small index") * 10,
                &row.written,
            ),
        )
        .await;

        // The single update: the value it carries replaces the stored one and is
        // reported as it was carried.
        let updated = ok(
            &router,
            "UpdateFirewallRule",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "BlockOverrideDomain": row.rewritten,
            }),
        )
        .await;
        let rule = updated
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the update answers the rule, got {updated}"));
        let reported = string_member(rule, "BlockOverrideDomain");
        assert_eq!(
            reported, row.rewritten,
            "case {case:?}: expected the update to report {:?}, got {reported:?}",
            row.rewritten
        );
        let found = listed_rule(&router, case, &group, &list).await;
        let listed = string_member(&found, "BlockOverrideDomain");
        assert_eq!(
            listed, row.rewritten,
            "case {case:?}: expected the listing to report {:?}, got {listed:?}",
            row.rewritten
        );

        // The batch update, which decides each entry the same way: it writes the
        // row's first spelling back, so the rule reports that one again.
        let body = ok(
            &router,
            "BatchUpdateFirewallRule",
            json!({
                "UpdateFirewallRuleEntries": [{
                    "FirewallRuleGroupId": group,
                    "FirewallDomainListId": list,
                    "BlockOverrideDomain": row.written,
                }],
            }),
        )
        .await;
        let batch_updated = body
            .get("UpdatedFirewallRules")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the batch must report UpdatedFirewallRules, got {body}")
            });
        assert_eq!(
            batch_updated.len(),
            1,
            "case {case:?}: the batch must update the one entry it carries, got {body}"
        );
        let reported = string_member(&batch_updated[0], "BlockOverrideDomain");
        assert_eq!(
            reported, row.written,
            "case {case:?}: expected the batch update to report {:?}, got {reported:?}",
            row.written
        );
        let found = listed_rule(&router, case, &group, &list).await;
        let listed = string_member(&found, "BlockOverrideDomain");
        assert_eq!(
            listed, row.written,
            "case {case:?}: expected the listing to report {:?}, got {listed:?}",
            row.written
        );
    }
}

/// Two rules whose targets differ only in case and in rooting keep their own
/// spellings: the service holds the value it was given rather than one reduced
/// form of it.
#[tokio::test]
async fn two_spellings_of_one_name_are_two_distinct_targets() {
    let router = emulator();
    let group = rule_group(&router, "override-spellings-group").await;

    let spellings = [
        "blocked.example.com",
        "blocked.example.com.",
        "BLOCKED.example.com",
        "Blocked.Example.Com.",
    ];
    let mut lists = Vec::new();
    for (index, spelling) in spellings.iter().enumerate() {
        let list = domain_list(&router, &format!("override-spelling-{index}")).await;
        ok(
            &router,
            "CreateFirewallRule",
            override_rule(
                &group,
                &list,
                &format!("override-spelling-{index}"),
                100 + i64::try_from(index).expect("a small index") * 10,
                spelling,
            ),
        )
        .await;
        lists.push(list);
    }

    for (index, spelling) in spellings.iter().enumerate() {
        let case = format!("the rule written {spelling:?}");
        let found = listed_rule(&router, &case, &group, &lists[index]).await;
        let listed = string_member(&found, "BlockOverrideDomain");
        assert_eq!(
            listed, *spelling,
            "case {case:?}: expected {spelling:?}, got {listed:?}"
        );
    }
}
