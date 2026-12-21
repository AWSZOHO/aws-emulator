// SPDX-License-Identifier: CC0-1.0

//! Who may read, change and delete a resource of this service — end to end over the wire.
//!
//! The rule under test: a WAFv2 operation that addresses one of this account's own
//! resources decides, BEFORE it resolves that resource, whether the caller's
//! identity-based policies allow `wafv2:<OperationName>` on that resource's ARN, with the
//! tags the resource HOLDS as the request's condition context under
//! `aws:ResourceTag/<key>`. A caller those documents do not allow is refused with the
//! AWS-common `AccessDeniedException`, in IAM's own sentence, and the call has NO effect:
//! nothing is disclosed and nothing is written.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine (`CreateRole` + `PutRolePolicy`), and
//! the evaluation is `service_common::iam_authorization`, shared with every other service
//! that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: the
//! operation (a read, an update and a delete), the resource KIND it addresses (IP set, web
//! ACL, regex pattern set, rule group), what the caller's policies say (nothing at all,
//! another WAF action, the action on another resource, the action account-wide, a grant
//! conditioned on a resource tag, an explicit deny beside a wildcard allow) and what the
//! addressed resource carries (the tag the grant names, another value for it, another key,
//! no tag at all).

use serde_json::{json, Value};

use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, no_policy_allows, not_authorized, role_session, Principal,
    EXPLICIT_DENY,
};
use crate::web_acl_lifecycle::{create_ip_set, create_web_acl, visibility, Waf};

/// The scope every resource below lives in.
const SCOPE: &str = "REGIONAL";

/// The tag key the conditioned grants below are written over, and the value the admitted
/// resource carries for it.
const TAG_KEY: &str = "team";
const TAG_VALUE: &str = "alpha";

/// A grant of `action` on every resource, conditioned on the addressed resource carrying
/// `TAG_KEY` = `TAG_VALUE` — the ABAC form `aws:ResourceTag/<key>` is written in.
fn allow_when_tagged(action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": action,
            "Resource": "*",
            "Condition": { "StringEquals": { format!("aws:ResourceTag/{TAG_KEY}"): TAG_VALUE } },
        }],
    })
    .to_string()
}

/// A wildcard allow beside an explicit deny of `action` on every resource.
fn allow_but_deny(action: &str) -> Vec<String> {
    vec![
        allow(json!("*"), json!("*")),
        json!({
            "Version": "2012-10-17",
            "Statement": [{ "Effect": "Deny", "Action": action, "Resource": "*" }],
        })
        .to_string(),
    ]
}

/// Tag `resource_arn` with `tags`, with the account's own credential — the state the
/// `aws:ResourceTag/<key>` clauses below are decided against.
async fn tag(waf: &Waf, resource_arn: &str, tags: &[(&str, &str)]) {
    if tags.is_empty() {
        return;
    }
    let written: Vec<Value> = tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    waf.ok(
        "TagResource",
        json!({ "ResourceARN": resource_arn, "Tags": written }),
    )
    .await;
}

/// A role session holding `policies`, named after `label` so each row drives its own
/// principal.
async fn principal_holding(
    waf: &Waf,
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    label: &str,
    policies: &[String],
) -> Principal {
    role_session(
        waf,
        engine,
        &format!("waf-reader-{label}"),
        "/emulator/",
        &format!("probe{label}"),
        policies,
    )
    .await
}

/// RULE: a READ of a resource of this account is allowed only where the caller's
/// identity-based policies allow WAF's own action for that read on that resource's ARN —
/// and a grant conditioned on `aws:ResourceTag/<key>` admits exactly the resources whose
/// tags satisfy it.
///
/// One row per thing the rule generalises over: what the policies say, and what the
/// addressed IP set carries. Every row drives the SAME read of the SAME resource, so the
/// only difference between a served row and a refused one is the decision.
#[tokio::test]
async fn reading_a_resource_needs_the_action_on_that_resource() {
    let (waf, engine) = Waf::mounting_iam();
    let action = "wafv2:GetIPSet";

    // (case, the caller's policies, the tags the IP set carries, served)
    type ReadRow = (
        &'static str,
        Vec<String>,
        Vec<(&'static str, &'static str)>,
        bool,
    );
    let rows: Vec<ReadRow> = vec![
        ("a role holding nothing at all", Vec::new(), Vec::new(), false),
        (
            "a role holding another WAF action",
            vec![allow(json!("wafv2:ListIPSets"), json!("*"))],
            Vec::new(),
            false,
        ),
        (
            "a role holding the read account-wide",
            vec![allow(json!(action), json!("*"))],
            Vec::new(),
            true,
        ),
        (
            "a role holding every WAF action",
            vec![allow(json!("wafv2:*"), json!("*"))],
            Vec::new(),
            true,
        ),
        (
            "a role denied the read beside a wildcard allow",
            allow_but_deny(action),
            Vec::new(),
            false,
        ),
        (
            "a grant conditioned on the tag the set carries",
            vec![allow_when_tagged(action)],
            vec![(TAG_KEY, TAG_VALUE)],
            true,
        ),
        (
            "that grant, for a set carrying another value",
            vec![allow_when_tagged(action)],
            vec![(TAG_KEY, "beta")],
            false,
        ),
        (
            "that grant, for a set carrying another key",
            vec![allow_when_tagged(action)],
            vec![("stage", TAG_VALUE)],
            false,
        ),
        (
            "that grant, for an untagged set",
            vec![allow_when_tagged(action)],
            Vec::new(),
            false,
        ),
    ];

    for (index, (case, policies, tags, served)) in rows.iter().enumerate() {
        let name = format!("probe-ips-{index}");
        let (id, arn, _) = create_ip_set(&waf, SCOPE, &name).await;
        tag(&waf, &arn, tags).await;
        let principal = principal_holding(&waf, &engine, &index.to_string(), policies).await;
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "GetIPSet",
                json!({ "Name": name, "Scope": SCOPE, "Id": id }),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the read must be served, got {status} with {body}"
            );
            assert_eq!(
                body["IPSet"]["ARN"].as_str().unwrap_or_default(),
                arn,
                "case {case:?}: the read must report the addressed set, got {body}"
            );
            continue;
        }
        assert_access_denied(case, status, &body);
        // Nothing about the set itself is disclosed to a caller the documents do not
        // allow: the refusal carries IAM's sentence and no member of the read's output.
        assert!(
            body.get("IPSet").is_none() && body.get("LockToken").is_none(),
            "case {case:?}: a refused read must disclose nothing about the set, got {body}"
        );
    }
}

/// RULE: the refusal is IAM's own sentence — the principal that signed, WAF's own action
/// for the operation, the ARN of the resource the request addressed, and which of IAM's
/// rules refused it.
///
/// The rows span both of IAM's rules (its default deny and an explicit deny) over two
/// operations, so the sentence cannot be a per-operation literal.
#[tokio::test]
async fn the_refusal_is_iams_sentence_about_the_addressed_resource() {
    let (waf, engine) = Waf::mounting_iam();
    let (id, arn, lock_token) = create_ip_set(&waf, SCOPE, "probe-ips-refusal").await;

    // (case, the operation, the request, the action it is judged under, the policies, the
    // clause IAM closes the sentence with)
    type RefusalRow = (
        &'static str,
        &'static str,
        Value,
        &'static str,
        Vec<String>,
        String,
    );
    let rows: Vec<RefusalRow> = vec![
        (
            "a read no policy allows",
            "GetIPSet",
            json!({ "Name": "probe-ips-refusal", "Scope": SCOPE, "Id": &id }),
            "wafv2:GetIPSet",
            Vec::new(),
            no_policy_allows("wafv2:GetIPSet"),
        ),
        (
            "an update no policy allows",
            "UpdateIPSet",
            json!({
                "Name": "probe-ips-refusal",
                "Scope": SCOPE,
                "Id": &id,
                "Addresses": ["10.0.0.0/8"],
                "LockToken": &lock_token,
            }),
            "wafv2:UpdateIPSet",
            vec![allow(json!("wafv2:GetIPSet"), json!("*"))],
            no_policy_allows("wafv2:UpdateIPSet"),
        ),
        (
            "a read an explicit deny refuses",
            "GetIPSet",
            json!({ "Name": "probe-ips-refusal", "Scope": SCOPE, "Id": &id }),
            "wafv2:GetIPSet",
            allow_but_deny("wafv2:GetIPSet"),
            EXPLICIT_DENY.to_string(),
        ),
    ];

    for (index, (case, operation, request, action, policies, reason)) in rows.iter().enumerate() {
        let principal =
            principal_holding(&waf, &engine, &format!("sentence{index}"), policies).await;
        let (status, body) = waf
            .call_as(&principal.access_key_id, operation, request.clone())
            .await;
        assert_access_denied(case, status, &body);
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            not_authorized(&principal.arn, action, &arn, reason),
            "case {case:?}: expected IAM's refusal sentence, got {body}"
        );
    }
}

/// RULE: the decision is taken before anything is written, so a refused MUTATION leaves
/// the resource exactly as it was — and a caller the documents do allow still serves.
///
/// The rows span the mutating operations of this family over the resource kinds they
/// address: an IP set update, an IP set delete and a web ACL delete.
#[tokio::test]
async fn a_refused_mutation_changes_nothing() {
    let (waf, engine) = Waf::mounting_iam();
    let (ip_set_id, _, ip_set_lock) = create_ip_set(&waf, SCOPE, "probe-ips-mutation").await;
    let (acl_id, _, acl_lock) = create_web_acl(&waf, SCOPE, "probe-acl-mutation", json!([])).await;

    // (case, the operation, the request a caller holding nothing makes)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "an update of an IP set",
            "UpdateIPSet",
            json!({
                "Name": "probe-ips-mutation",
                "Scope": SCOPE,
                "Id": &ip_set_id,
                "Addresses": ["192.0.2.0/24"],
                "LockToken": &ip_set_lock,
            }),
        ),
        (
            "a delete of an IP set",
            "DeleteIPSet",
            json!({
                "Name": "probe-ips-mutation",
                "Scope": SCOPE,
                "Id": &ip_set_id,
                "LockToken": &ip_set_lock,
            }),
        ),
        (
            "a delete of a web ACL",
            "DeleteWebACL",
            json!({
                "Name": "probe-acl-mutation",
                "Scope": SCOPE,
                "Id": &acl_id,
                "LockToken": &acl_lock,
            }),
        ),
    ];

    for (index, (case, operation, request)) in rows.iter().enumerate() {
        let principal = principal_holding(&waf, &engine, &format!("mutation{index}"), &[]).await;
        let (status, body) = waf
            .call_as(&principal.access_key_id, operation, request.clone())
            .await;
        assert_access_denied(case, status, &body);
    }

    // Read back with the account's own credential: every refused mutation left its
    // resource, its addresses and its lock token exactly as they were.
    let read = waf
        .ok(
            "GetIPSet",
            json!({ "Name": "probe-ips-mutation", "Scope": SCOPE, "Id": &ip_set_id }),
        )
        .await;
    assert_eq!(
        read["IPSet"]["Addresses"],
        json!(["10.0.0.0/8"]),
        "case \"after the refused mutations\": the IP set must be untouched, got {read}"
    );
    assert_eq!(
        read["LockToken"].as_str().unwrap_or_default(),
        ip_set_lock,
        "case \"after the refused mutations\": the lock token must not rotate, got {read}"
    );
    let reported = waf
        .ok(
            "GetWebACL",
            json!({ "Name": "probe-acl-mutation", "Scope": SCOPE, "Id": &acl_id }),
        )
        .await;
    assert_eq!(
        reported["WebACL"]["Id"].as_str().unwrap_or_default(),
        acl_id,
        "case \"after the refused mutations\": the web ACL must still be there, got {reported}"
    );

    // And the same mutations, made by a caller the documents DO allow, are served: the
    // gate withholds what IAM withholds and nothing else.
    let allowed = principal_holding(
        &waf,
        &engine,
        "allowed",
        &[allow(json!("wafv2:*"), json!("*"))],
    )
    .await;
    let (status, body) = waf
        .call_as(
            &allowed.access_key_id,
            "UpdateIPSet",
            json!({
                "Name": "probe-ips-mutation",
                "Scope": SCOPE,
                "Id": &ip_set_id,
                "Addresses": ["192.0.2.0/24"],
                "LockToken": &ip_set_lock,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an allowed update\": the mutation must be served, got {status} with {body}"
    );
}

/// RULE: the gate is about the resource KIND the request addresses as much as the action,
/// so each kind's own operations are judged on that kind's ARN.
///
/// The rows span the four taggable kinds this service holds, each addressed by its own
/// `(Scope, Name, Id)` triple, with a caller granted the action on ONE of them: only the
/// resource the grant names is served.
#[tokio::test]
async fn every_resource_kind_is_judged_on_its_own_arn() {
    let (waf, engine) = Waf::mounting_iam();
    let (ip_set_id, ip_set_arn, _) = create_ip_set(&waf, SCOPE, "probe-kinds-ips").await;
    let pattern_set = waf
        .ok(
            "CreateRegexPatternSet",
            json!({
                "Name": "probe-kinds-regex",
                "Scope": SCOPE,
                "RegularExpressionList": [{ "RegexString": "^/admin" }],
            }),
        )
        .await;
    let pattern_set_id = pattern_set["Summary"]["Id"]
        .as_str()
        .expect("Summary.Id")
        .to_string();
    let rule_group = waf
        .ok(
            "CreateRuleGroup",
            json!({
                "Name": "probe-kinds-group",
                "Scope": SCOPE,
                "Capacity": 10,
                "VisibilityConfig": visibility("probe-kinds-group"),
                "Rules": [],
            }),
        )
        .await;
    let rule_group_id = rule_group["Summary"]["Id"]
        .as_str()
        .expect("Summary.Id")
        .to_string();
    let (acl_id, _, _) = create_web_acl(&waf, SCOPE, "probe-kinds-acl", json!([])).await;

    // The caller holds every WAF action, but only on the IP set's own ARN.
    let principal = principal_holding(
        &waf,
        &engine,
        "kinds",
        &[allow(json!("wafv2:*"), json!(&ip_set_arn))],
    )
    .await;

    // (case, the operation, the request, whether the grant covers the resource it names)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "the IP set the grant names",
            "GetIPSet",
            json!({ "Name": "probe-kinds-ips", "Scope": SCOPE, "Id": &ip_set_id }),
            true,
        ),
        (
            "a regex pattern set",
            "GetRegexPatternSet",
            json!({ "Name": "probe-kinds-regex", "Scope": SCOPE, "Id": &pattern_set_id }),
            false,
        ),
        (
            "a rule group",
            "GetRuleGroup",
            json!({ "Name": "probe-kinds-group", "Scope": SCOPE, "Id": &rule_group_id }),
            false,
        ),
        (
            "a web ACL",
            "GetWebACL",
            json!({ "Name": "probe-kinds-acl", "Scope": SCOPE, "Id": &acl_id }),
            false,
        ),
    ];

    for (case, operation, request, covered) in rows {
        let (status, body) = waf
            .call_as(&principal.access_key_id, operation, request)
            .await;
        if covered {
            assert_eq!(
                status, 200,
                "case {case:?}: the call must be served, got {status} with {body}"
            );
        } else {
            assert_access_denied(case, status, &body);
        }
    }
}

/// RULE: the gate bounds the CALLER and not the account — a request presenting the
/// account's own published credential, which the IAM store holds no policies for, is
/// served as before.
#[tokio::test]
async fn the_accounts_own_credential_is_not_bounded_by_this_gate() {
    let (waf, _engine) = Waf::mounting_iam();
    let (id, arn, _) = create_ip_set(&waf, SCOPE, "probe-ips-account").await;
    let read = waf
        .ok(
            "GetIPSet",
            json!({ "Name": "probe-ips-account", "Scope": SCOPE, "Id": &id }),
        )
        .await;
    assert_eq!(
        read["IPSet"]["ARN"].as_str().unwrap_or_default(),
        arn,
        "case \"the account's own credential\": the read must be served, got {read}"
    );
}
