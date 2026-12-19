// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rule groups Amazon Web Services PUBLISHES.
//!
//! `ListRuleGroups$Scope` names two collections — "the default setting of
//! `ACCOUNT` or a setting of `NULL` returns all of the rule groups in your
//! account. A setting of `MANAGED` returns all available managed rule groups" —
//! and this suite is about the second one: what the managed listing reports, how
//! it pages, and what a firewall policy that references one of those rule groups
//! is answered with.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`, so what is asserted is the WIRE behaviour.
//! The tests are tables: each row is one input in the class the rule covers, and
//! every assertion names its row and the actual value.

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, is_uuid_form, string_at, Harness, ACCOUNT, REGION};
use crate::rule_group_listing::list_every_page;

/// The `ResourceManagedType` members
/// (`smithy_query(query="shape",shape="ResourceManagedType")`).
const MANAGED_TYPES: [&str; 4] = [
    "AWS_MANAGED_THREAT_SIGNATURES",
    "AWS_MANAGED_DOMAIN_LISTS",
    "ACTIVE_THREAT_DEFENSE",
    "PARTNER_MANAGED",
];

/// The capacity a published rule group reserves in a policy that references it,
/// which is what that policy's `ConsumedStatefulRuleCapacity` reports.
const PUBLISHED_CAPACITY: i64 = 1_000;

/// Published rule groups this suite names, one per form the catalog publishes:
/// the `…ActionOrder` and `…StrictOrder` forms of a domain list and of a threat
/// signature set, and the engine form of a domain list and of the active threat
/// defense protection. Taken from the catalog in
/// `src/state/managed_rule_groups.rs`, and deliberately including rows the issue
/// this suite came from did not cite.
///
/// (ARN resource type, name, the `RuleOrder` the form is published for)
const PUBLISHED: [(&str, &str, Option<&str>); 6] = [
    (
        "stateful-rulegroup",
        "MalwareDomainsActionOrder",
        Some("DEFAULT_ACTION_ORDER"),
    ),
    (
        "stateful-rulegroup",
        "AbusedLegitBotNetCommandAndControlDomainsStrictOrder",
        Some("STRICT_ORDER"),
    ),
    (
        "stateful-rulegroup",
        "ThreatSignaturesPhishingActionOrder",
        Some("DEFAULT_ACTION_ORDER"),
    ),
    (
        "stateful-rulegroup",
        "ThreatSignaturesIOCStrictOrder",
        Some("STRICT_ORDER"),
    ),
    ("ips-rulegroup", "AbusedLegitMalwareDomains", None),
    ("ips-rulegroup", "AttackInfrastructure", None),
];

/// The ARN a published rule group carries in the Region these tests call.
fn published_arn(arn_type: &str, name: &str) -> String {
    format!("arn:aws:network-firewall:{REGION}:aws-managed:{arn_type}/{name}")
}

/// A firewall policy document referencing `arns` as stateful rule groups, under
/// `rule_order` when one is stated.
fn policy_referencing(arns: &[String], rule_order: Option<&str>) -> Value {
    let references: Vec<Value> = arns
        .iter()
        .enumerate()
        .map(|(index, arn)| {
            json!({ "ResourceArn": arn, "Priority": i64::try_from(index).unwrap_or(0) + 1 })
        })
        .collect();
    let mut document = json!({
        "StatelessDefaultActions": ["aws:forward_to_sfe"],
        "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
        "StatefulRuleGroupReferences": references,
    });
    if let Some(rule_order) = rule_order {
        document["StatefulEngineOptions"] = json!({ "RuleOrder": rule_order });
    }
    document
}

/// RULE: the managed listing reports the rule groups Amazon Web Services
/// publishes, each naming Amazon Web Services as its seller and carrying an ARN
/// in Amazon Web Services' own account namespace for the Region the request was
/// signed for.
///
/// Rows span the forms the catalog publishes: the two rule-order forms of a
/// domain list and of a threat signature set, and the engine form of a domain
/// list and of the active threat defense protection.
#[tokio::test]
async fn the_managed_listing_reports_the_published_rule_groups() {
    let harness = Harness::new();
    // An account rule group exists beside the catalog, so the listing proves it
    // reports the published collection rather than everything it holds.
    harness.shared_rule_group("own-stateful", "STATEFUL", 10).await;

    let listing = list_every_page(&harness, &json!({ "Scope": "MANAGED" }), "MANAGED").await;
    assert!(
        !listing.entries.is_empty(),
        "case MANAGED: expected the published rule groups, got none"
    );

    for (arn_type, name, _) in PUBLISHED {
        let expected = (name.to_string(), published_arn(arn_type, name));
        assert!(
            listing.entries.contains(&expected),
            "case {name}: expected {expected:?} in the managed listing, got {:?}",
            listing.entries
        );
    }

    // Every entry is a published rule group of this Region: its ARN carries
    // Amazon Web Services' account namespace, the Region the request was signed
    // for, and the entry's own name.
    for (name, arn) in &listing.entries {
        let prefix = format!("arn:aws:network-firewall:{REGION}:aws-managed:");
        assert!(
            arn.starts_with(&prefix) && arn.ends_with(&format!("/{name}")),
            "case {name}: expected an ARN of the form {prefix}<type>/{name}, got {arn}"
        );
        assert!(
            !arn.contains(ACCOUNT),
            "case {name}: a published rule group is not in the caller's account, got {arn}"
        );
    }
}

/// RULE: `ManagedType` narrows the managed listing to "the general category of
/// the Amazon Web Services managed rule group" it names, and the categories
/// partition the catalog — every published rule group is in exactly one of them.
#[tokio::test]
async fn the_managed_type_categories_partition_the_catalog() {
    let harness = Harness::new();
    let every = list_every_page(&harness, &json!({ "Scope": "MANAGED" }), "MANAGED").await;

    let mut by_category: Vec<(String, String)> = Vec::new();
    for managed_type in MANAGED_TYPES {
        let request = json!({ "Scope": "MANAGED", "ManagedType": managed_type });
        let listing = list_every_page(&harness, &request, managed_type).await;
        for entry in &listing.entries {
            assert!(
                !by_category.contains(entry),
                "case {managed_type}: {entry:?} is already in another category, seen \
                 {by_category:?}"
            );
            assert!(
                every.entries.contains(entry),
                "case {managed_type}: {entry:?} is not in the whole managed listing, got {:?}",
                every.entries
            );
        }
        by_category.extend(listing.entries);
    }

    by_category.sort();
    let mut all = every.entries.clone();
    all.sort();
    assert_eq!(
        by_category, all,
        "case every category: expected the categories to cover the catalog, got {by_category:?}"
    );
}

/// RULE: the managed listing is paginated like any other — "if more objects are
/// available, in the response, Network Firewall provides a `NextToken` value that
/// you can use in a subsequent call to get the next batch of objects"
/// (`ListRuleGroups$MaxResults`) — so a bounded page carries at most that many
/// entries and a token exactly while entries remain, and the walk reports every
/// published rule group once.
///
/// Rows span the published `PaginationMaxResults` bounds (`range 1..100`) and
/// sizes in between.
#[tokio::test]
async fn the_managed_listing_pages_exactly() {
    let harness = Harness::new();
    let every = list_every_page(&harness, &json!({ "Scope": "MANAGED" }), "unbounded").await;
    let total = every.entries.len();

    for page_size in [1usize, 7, 100] {
        let label = format!("MaxResults {page_size}");
        let listing = list_every_page(
            &harness,
            &json!({ "Scope": "MANAGED", "MaxResults": page_size }),
            &label,
        )
        .await;
        assert_eq!(
            listing.entries, every.entries,
            "case {label}: expected every published rule group exactly once in one order, got {:?}",
            listing.entries
        );
        let expected_pages = total.div_ceil(page_size).max(1);
        assert_eq!(
            listing.pages, expected_pages,
            "case {label}: expected {expected_pages} page(s) for {total} entries, took {}",
            listing.pages
        );
    }

    // The first bounded page hands back a token, and that token is one this
    // listing minted: the pagination contract is exercised, not skipped.
    let first = harness
        .ok(
            "ListRuleGroups",
            &json!({ "Scope": "MANAGED", "MaxResults": 1 }),
        )
        .await;
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case page 1: expected a NextToken in {first:?}"))
        .to_string();
    let resumed = harness
        .ok(
            "ListRuleGroups",
            &json!({ "Scope": "MANAGED", "MaxResults": 1, "NextToken": token }),
        )
        .await;
    assert_ne!(
        resumed["RuleGroups"], first["RuleGroups"],
        "case page 2: expected the next entry, got the first one again: {resumed:?}"
    );
}

/// Every `RuleGroupType` member
/// (`smithy_query(query="shape",shape="RuleGroupType")`), with the ARN resource
/// type a published rule group of that type is addressed under — `None` for a
/// type Amazon Web Services publishes no rule group as.
const PUBLISHED_ARN_TYPES: [(&str, Option<&str>); 5] = [
    ("STATELESS", None),
    ("STATEFUL", Some("stateful-rulegroup")),
    ("STATEFUL_DOMAIN", None),
    ("FIREWALL", None),
    ("IPS", Some("ips-rulegroup")),
];

/// One published rule group per type the catalog publishes, named to check a row
/// the issue this rule came from did not cite. Taken from the catalog in
/// `src/state/managed_rule_groups.rs`.
///
/// (`Type`, the ARN resource type, the published name)
const A_ROW_PER_PUBLISHED_TYPE: [(&str, &str, &str); 2] = [
    (
        "STATEFUL",
        "stateful-rulegroup",
        "ThreatSignaturesScannersStrictOrder",
    ),
    ("IPS", "ips-rulegroup", "MalwareDomains"),
];

/// RULE: `Type` — "indicates whether the rule group is stateless or stateful"
/// (`ListRuleGroups$Type`) — narrows the managed listing to the published rule
/// groups of that `RuleGroupType`, and a published rule group's type is what
/// fixes the resource type of the ARN it is reported under, so a type nothing is
/// published as reports nothing and the types partition the catalog.
///
/// Rows are every member of the modelled enumeration, including the types this
/// emulator publishes no rule group as.
#[tokio::test]
async fn the_type_filter_selects_the_published_rule_groups_of_that_type() {
    let harness = Harness::new();
    // An account rule group of a published type exists beside the catalog, so a
    // narrowed managed listing proves it reports the published collection only.
    harness.shared_rule_group("own-stateful", "STATEFUL", 10).await;

    let every = list_every_page(&harness, &json!({ "Scope": "MANAGED" }), "unbounded").await;
    let mut by_type: Vec<(String, String)> = Vec::new();

    for (rule_group_type, arn_type) in PUBLISHED_ARN_TYPES {
        let request = json!({ "Scope": "MANAGED", "Type": rule_group_type });
        let label = format!("Type={rule_group_type}");
        let listing = list_every_page(&harness, &request, &label).await;
        match arn_type {
            None => assert!(
                listing.entries.is_empty(),
                "case {label}: nothing is published as that type, got {:?}",
                listing.entries
            ),
            Some(arn_type) => {
                assert!(
                    !listing.entries.is_empty(),
                    "case {label}: expected the published rule groups of that type, got none"
                );
                for (name, arn) in &listing.entries {
                    let expected = published_arn(arn_type, name);
                    assert_eq!(
                        arn, &expected,
                        "case {label}: expected {name} to be reported as {expected}, got {arn}"
                    );
                    assert!(
                        every.entries.contains(&(name.clone(), arn.clone())),
                        "case {label}: {name} is not in the whole managed listing, got {:?}",
                        every.entries
                    );
                }
            }
        }
        by_type.extend(listing.entries);
    }

    by_type.sort();
    let mut all = every.entries.clone();
    all.sort();
    assert_eq!(
        by_type, all,
        "case every type: expected the types to cover the catalog exactly once, got {by_type:?}"
    );

    // A named row of each published type is reported under that type, and under
    // no other one.
    for (rule_group_type, arn_type, name) in A_ROW_PER_PUBLISHED_TYPE {
        let expected = (name.to_string(), published_arn(arn_type, name));
        for (wanted, _) in PUBLISHED_ARN_TYPES {
            let request = json!({ "Scope": "MANAGED", "Type": wanted });
            let label = format!("{name} under Type={wanted}");
            let listing = list_every_page(&harness, &request, &label).await;
            let reported = listing.entries.contains(&expected);
            assert_eq!(
                reported,
                wanted == rule_group_type,
                "case {label}: expected reported={} for {expected:?}, got {:?}",
                wanted == rule_group_type,
                listing.entries
            );
        }
    }
}

/// RULE: a NARROWED managed listing pages like any other — a page resumed from
/// the token the previous one handed back carries the entries after that cursor,
/// and a token comes back exactly while entries remain
/// (`ListRuleGroups$NextToken`: "if the number of objects that are still
/// available for retrieval exceeds the maximum you requested, Network Firewall
/// returns a NextToken value in the response").
///
/// Rows span the members a managed listing is narrowed by, each walked at
/// several page sizes, so a listing that pages exactly when unnarrowed cannot
/// hide a narrowed one that runs out early.
#[tokio::test]
async fn a_narrowed_managed_listing_pages_through_every_entry() {
    let harness = Harness::new();
    let cases: [Value; 6] = [
        json!({}),
        json!({ "Type": "STATEFUL" }),
        json!({ "Type": "IPS" }),
        json!({ "ManagedType": "AWS_MANAGED_DOMAIN_LISTS" }),
        json!({ "ManagedType": "AWS_MANAGED_DOMAIN_LISTS", "Type": "IPS" }),
        json!({ "SubscriptionStatus": "SUBSCRIBED", "Type": "STATEFUL" }),
    ];

    for members in cases {
        let mut request = json!({ "Scope": "MANAGED" });
        for (member, value) in members.as_object().expect("a row sets JSON members") {
            request[member] = value.clone();
        }
        let label = format!("{members}");
        let whole = list_every_page(&harness, &request, &label).await;
        assert!(
            !whole.entries.is_empty(),
            "case {label}: expected the narrowed collection to hold entries, got none"
        );

        for page_size in [1usize, 7] {
            let mut paged_request = request.clone();
            paged_request["MaxResults"] = json!(page_size);
            let label = format!("{members} MaxResults={page_size}");
            let paged = list_every_page(&harness, &paged_request, &label).await;
            assert_eq!(
                paged.entries, whole.entries,
                "case {label}: expected the pages to carry the whole narrowed collection in one \
                 order, got {:?}",
                paged.entries
            );
            // Exactly the pages the page size needs: one more would mean a token
            // was handed out with nothing left to resume, one fewer that the
            // listing reported itself exhausted while entries remained.
            let expected_pages = whole.entries.len().div_ceil(page_size).max(1);
            assert_eq!(
                paged.pages, expected_pages,
                "case {label}: expected {expected_pages} page(s) for {} entries, took {}",
                whole.entries.len(),
                paged.pages
            );
        }
    }
}

/// RULE: a firewall policy may reference a published stateful rule group whose
/// rules run under the rule order the policy is evaluated under; the policy is
/// created and reserves that rule group's capacity.
///
/// Rows span the published forms: an `…ActionOrder` form under the default rule
/// order (stated and left out), a `…StrictOrder` form under the strict order, and
/// an engine form — published for neither order — under both.
#[tokio::test]
async fn a_policy_referencing_a_published_rule_group_is_created() {
    // (case, the published rule group, the policy's stated rule order)
    let cases: [(&str, (&str, &str), Option<&str>); 6] = [
        (
            "action-order-stated",
            ("stateful-rulegroup", "MalwareDomainsActionOrder"),
            Some("DEFAULT_ACTION_ORDER"),
        ),
        (
            "action-order-defaulted",
            ("stateful-rulegroup", "ThreatSignaturesPhishingActionOrder"),
            None,
        ),
        (
            "strict-order",
            (
                "stateful-rulegroup",
                "AbusedLegitBotNetCommandAndControlDomainsStrictOrder",
            ),
            Some("STRICT_ORDER"),
        ),
        (
            "strict-order-signatures",
            ("stateful-rulegroup", "ThreatSignaturesIOCStrictOrder"),
            Some("STRICT_ORDER"),
        ),
        (
            "engine-form-under-strict",
            ("ips-rulegroup", "AbusedLegitMalwareDomains"),
            Some("STRICT_ORDER"),
        ),
        (
            "engine-form-under-action",
            ("ips-rulegroup", "AttackInfrastructure"),
            Some("DEFAULT_ACTION_ORDER"),
        ),
    ];

    let harness = Harness::new();
    for (case, (arn_type, name), rule_order) in cases {
        let arn = published_arn(arn_type, name);
        let request = json!({
            "FirewallPolicyName": case,
            "FirewallPolicy": policy_referencing(std::slice::from_ref(&arn), rule_order),
            "Tags": [{ "Key": "owner", "Value": case }],
        });
        let (status, created) = harness.call("CreateFirewallPolicy", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: a reference to {arn} must be accepted, got {status} {created:?}"
        );

        let response = &created["FirewallPolicyResponse"];
        assert_eq!(
            response["ConsumedStatefulRuleCapacity"].as_i64(),
            Some(PUBLISHED_CAPACITY),
            "case {case}: expected the referenced rule group's capacity, got {response:?}"
        );
        assert_eq!(
            (
                response["ConsumedStatelessRuleCapacity"].as_i64(),
                response["ConsumedStatefulDomainCapacity"].as_i64(),
            ),
            (Some(0), Some(0)),
            "case {case}: a stateful reference reserves no stateless or domain capacity, got \
             {response:?}"
        );
        assert_eq!(
            string_at(response, &["FirewallPolicyStatus"]),
            "ACTIVE",
            "case {case}: expected an ACTIVE policy, got {response:?}"
        );
        assert_eq!(
            string_at(response, &["EncryptionConfiguration", "Type"]),
            "AWS_OWNED_KMS_KEY",
            "case {case}: expected the default encryption settings, got {response:?}"
        );
        assert_eq!(
            response["Tags"],
            json!([{ "Key": "owner", "Value": case }]),
            "case {case}: expected the request's tags, got {response:?}"
        );
        let token = string_at(&created, &["UpdateToken"]);
        assert!(
            is_uuid_form(token),
            "case {case}: expected an UpdateToken of the modelled form, got {token}"
        );

        // The reference is persisted: the policy reads back naming the same
        // published rule group, with the same reserved capacity.
        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": case }),
            )
            .await;
        assert_eq!(
            described["FirewallPolicy"]["StatefulRuleGroupReferences"][0]["ResourceArn"],
            json!(arn),
            "case {case}: expected the stored policy to reference {arn}, got {described:?}"
        );
        assert_eq!(
            described["FirewallPolicyResponse"]["ConsumedStatefulRuleCapacity"].as_i64(),
            Some(PUBLISHED_CAPACITY),
            "case {case}: expected the read to report the same reserved capacity, got \
             {described:?}"
        );
    }
}

/// RULE: a stateful rule-group reference whose rule group does NOT run under the
/// policy's rule order is refused as a rule-order breach naming the offending
/// entry's input path — a rule group's rules are written for one order
/// (`StatefulRuleOptions$RuleOrder`), the policy's engine options put one in
/// effect (`StatefulEngineOptions$RuleOrder`), and the two must agree.
///
/// Rows span both directions of the mismatch, a published rule group and one the
/// account created with its own rule order, the stated and the defaulted policy
/// order, and an offending entry at the first and at a later index.
#[tokio::test]
async fn a_reference_whose_rule_order_does_not_match_the_policy_is_refused() {
    let harness = Harness::new();
    // An account rule group written for the strict order, the counterpart of a
    // published `…StrictOrder` form.
    let strict_own = harness
        .ok(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": "own-strict",
                "Type": "STATEFUL",
                "Capacity": 10,
                "RuleGroup": {
                    "RulesSource": { "RulesString": "pass tcp any any -> any any (sid:1;)" },
                    "StatefulRuleOptions": { "RuleOrder": "STRICT_ORDER" },
                },
            }),
        )
        .await;
    let strict_own_arn = string_at(&strict_own, &["RuleGroupResponse", "RuleGroupArn"]).to_string();
    let action_own_arn = harness
        .shared_rule_group("own-action", "STATEFUL", 10)
        .await;
    let engine_arn = published_arn("ips-rulegroup", "AbusedLegitMalwareDomains");

    // (case, the references in request order, the policy's rule order, the index
    // of the offending entry)
    let cases: [(&str, Vec<String>, Option<&str>, usize); 5] = [
        (
            "published-strict-under-action-order",
            vec![published_arn(
                "stateful-rulegroup",
                "AbusedLegitMalwareDomainsStrictOrder",
            )],
            Some("DEFAULT_ACTION_ORDER"),
            0,
        ),
        (
            "published-strict-under-defaulted-order",
            vec![published_arn(
                "stateful-rulegroup",
                "ThreatSignaturesIOCStrictOrder",
            )],
            None,
            0,
        ),
        (
            "published-action-under-strict-order",
            vec![published_arn(
                "stateful-rulegroup",
                "MalwareDomainsActionOrder",
            )],
            Some("STRICT_ORDER"),
            0,
        ),
        (
            "second-reference-at-fault",
            vec![
                engine_arn.clone(),
                published_arn("stateful-rulegroup", "MalwareDomainsActionOrder"),
            ],
            Some("STRICT_ORDER"),
            1,
        ),
        (
            "account-strict-under-action-order",
            vec![action_own_arn.clone(), strict_own_arn.clone()],
            Some("DEFAULT_ACTION_ORDER"),
            1,
        ),
    ];

    for (case, references, rule_order, index) in cases {
        let (status, body) = harness
            .call(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": format!("order-{case}"),
                    "FirewallPolicy": policy_referencing(&references, rule_order),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidRequestException"),
            "case {case}: expected 400 InvalidRequestException, got {status} {body:?}"
        );
        let expected = format!(
            "ResourceArn has invalid rule order, parameter: [{}], context: \
             StatefulRuleGroupReferences[{index}].ResourceArn",
            references[index]
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            error_message(&body)
        );

        // The refused request stored nothing.
        let (status, described) = harness
            .call(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": format!("order-{case}") }),
            )
            .await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case}: a refused create must store no policy, got {status} {described:?}"
        );
    }

    // The SAME references under the order they are written for are accepted, so
    // the refusal is about the rule order and not about the reference itself.
    for (case, arn, rule_order) in [
        ("own-strict", &strict_own_arn, "STRICT_ORDER"),
        ("own-action", &action_own_arn, "DEFAULT_ACTION_ORDER"),
    ] {
        let (status, created) = harness
            .call(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": format!("matching-{case}"),
                    "FirewallPolicy": policy_referencing(std::slice::from_ref(arn), Some(rule_order)),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case matching-{case}: expected the reference to be accepted under {rule_order}, got \
             {status} {created:?}"
        );
    }
}

/// RULE: the same reference rules hold on the UPDATE path — a firewall policy
/// updated to reference a published stateful rule group reserves that rule
/// group's capacity, and one updated to reference a form the policy's rule order
/// does not permit is refused with the same rule-order message.
#[tokio::test]
async fn an_update_resolves_published_references_the_same_way() {
    let harness = Harness::new();
    let created = harness
        .ok(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "updated-policy",
                "FirewallPolicy": policy_referencing(&[], Some("STRICT_ORDER")),
            }),
        )
        .await;
    let token = string_at(&created, &["UpdateToken"]).to_string();

    // Accepted: the strict-order form under the policy's strict rule order.
    let strict = published_arn(
        "stateful-rulegroup",
        "AbusedLegitBotNetCommandAndControlDomainsStrictOrder",
    );
    let updated = harness
        .ok(
            "UpdateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "updated-policy",
                "UpdateToken": token,
                "FirewallPolicy": policy_referencing(
                    std::slice::from_ref(&strict),
                    Some("STRICT_ORDER"),
                ),
            }),
        )
        .await;
    assert_eq!(
        updated["FirewallPolicyResponse"]["ConsumedStatefulRuleCapacity"].as_i64(),
        Some(PUBLISHED_CAPACITY),
        "case update accepted: expected the referenced rule group's capacity, got {updated:?}"
    );
    let token = string_at(&updated, &["UpdateToken"]).to_string();

    // Refused: the action-order form under the same strict rule order.
    let action = published_arn("stateful-rulegroup", "MalwareDomainsActionOrder");
    let (status, body) = harness
        .call(
            "UpdateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "updated-policy",
                "UpdateToken": token,
                "FirewallPolicy": policy_referencing(
                    std::slice::from_ref(&action),
                    Some("STRICT_ORDER"),
                ),
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidRequestException"),
        "case update refused: expected 400 InvalidRequestException, got {status} {body:?}"
    );
    let expected = format!(
        "ResourceArn has invalid rule order, parameter: [{action}], context: \
         StatefulRuleGroupReferences[0].ResourceArn"
    );
    assert_eq!(
        error_message(&body),
        expected,
        "case update refused: expected {expected:?}, got {:?}",
        error_message(&body)
    );

    // The refused update left the stored document as the accepted one wrote it.
    let described = harness
        .ok(
            "DescribeFirewallPolicy",
            &json!({ "FirewallPolicyName": "updated-policy" }),
        )
        .await;
    assert_eq!(
        described["FirewallPolicy"]["StatefulRuleGroupReferences"][0]["ResourceArn"],
        json!(strict),
        "case update refused: expected the earlier reference to stand, got {described:?}"
    );
}

/// RULE: an ARN in Amazon Web Services' account namespace that names no
/// published rule group names no rule group at all, and a published stateful rule
/// group is not a stateless one — both are references to "a resource that isn't
/// valid in the context of the request".
#[tokio::test]
async fn a_reference_outside_the_catalog_is_refused() {
    let harness = Harness::new();

    // (case, the policy document, the expected message)
    let unpublished = published_arn("stateful-rulegroup", "NotPublishedAnywhere");
    let wrong_type = published_arn("stateless-rulegroup", "MalwareDomainsActionOrder");
    let published = published_arn("stateful-rulegroup", "MalwareDomainsActionOrder");
    let cases: [(&str, Value, String); 3] = [
        (
            "unpublished-name",
            policy_referencing(std::slice::from_ref(&unpublished), None),
            format!("rule group ARN does not exist, parameter: [{unpublished}]"),
        ),
        (
            "unpublished-resource-type",
            policy_referencing(std::slice::from_ref(&wrong_type), None),
            format!("rule group ARN does not exist, parameter: [{wrong_type}]"),
        ),
        (
            "published-stateful-in-the-stateless-list",
            json!({
                "StatelessDefaultActions": ["aws:forward_to_sfe"],
                "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
                "StatelessRuleGroupReferences": [
                    { "ResourceArn": published.clone(), "Priority": 1 },
                ],
            }),
            format!("stateless rule group ARN is not valid, parameter: [{published}]"),
        ),
    ];

    for (case, document, expected) in cases {
        let (status, body) = harness
            .call(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": format!("absent-{case}"),
                    "FirewallPolicy": document,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidRequestException"),
            "case {case}: expected 400 InvalidRequestException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }
}
