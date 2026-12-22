// SPDX-License-Identifier: CC0-1.0

//! How a request SELECTS the DNS Firewall rule it writes, and what it declares
//! about that rule.
//!
//! RULE: a rule DECLARES the source it matches on when it is CREATED — where
//! `FirewallDomainListId`, the flat `DnsThreatProtection` settings and the
//! `FirewallRuleType` union exclude one another, each combination under the
//! service's own code — while an UPDATE or a DELETE NAMES an existing rule by
//! `FirewallRuleGroupId` with one of `FirewallDomainListId` and
//! `FirewallThreatProtectionId`, told apart by the `Qtype` the rule stores,
//! matched as written. So on an update those members are the SELECTOR and never
//! a declaration: every other member the request carries is applied to the rule
//! it selected. A `FirewallDomainListId` names a RESOURCE as well, so an id the
//! account holds no domain list under is the missing resource it is, and an id
//! that names a list no rule of the group matches is a rule the group holds none
//! of — two different faults with two different codes.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts. The transport helpers are the shared ones in
//! [`super::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_RULE_DOMAIN_LIST_MEMBER, FIREWALL_RULE_STATUS_CREATING,
    FIREWALL_RULE_STATUS_CREATION_FAILED, RSLVR_CODE_DOMAIN_LIST_WITH_THREAT_SETTINGS,
    RSLVR_CODE_FIREWALL_RULE_NOT_FOUND, RSLVR_CODE_RESOURCE_NOT_FOUND,
    RSLVR_CODE_RULE_TYPE_WITH_DOMAIN_LIST,
};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, emulator, error_type, ok, string_member, traced_message};

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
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
async fn domain_list(router: &MultiServiceRouter, name: &str) -> String {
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

/// Create one rule from the members a row states, and answer it as the create
/// reported it.
async fn create_rule(router: &MultiServiceRouter, name: &str, members: Value) -> Value {
    let mut body = members;
    let object = body.as_object_mut().expect("a rule is stated as an object");
    object.insert("CreatorRequestId".to_string(), json!(format!("rule-{name}")));
    object.insert("Name".to_string(), json!(name));
    let created = ok(router, "CreateFirewallRule", body).await;
    created
        .get("FirewallRule")
        .expect("the create answers with the FirewallRule")
        .clone()
}

/// Every rule of `group`, as `ListFirewallRules` reports them.
async fn listed_rules(router: &MultiServiceRouter, group: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing carries FirewallRules, got {listed}"))
}

/// The rule of `group` named `name`, as a later read reports it.
async fn listed_rule(router: &MultiServiceRouter, group: &str, name: &str) -> Value {
    listed_rules(router, group)
        .await
        .into_iter()
        .find(|rule| string_member(rule, "Name") == name)
        .unwrap_or_else(|| panic!("the group must still hold the rule {name:?}"))
}

/// The sentence a refusal states, read from either casing of the member the
/// awsJson error body carries it under.
fn refusal_message(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// The sentence `message` states, with the trace clause a DNS Firewall exception
/// body closes with taken off it.
fn stated_sentence(case: &str, message: &str) -> String {
    let (stated, _) = traced_message(message).unwrap_or_else(|| {
        panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
    });
    stated.to_string()
}

/// One row of the table that applies a rule type to a rule selected by the
/// source it already matches.
struct AppliedRuleType {
    case: &'static str,
    /// The `FirewallRuleType` the entry states.
    rule_type: Value,
    /// The flat `(DnsThreatProtection, ConfidenceThreshold)` the rule reports
    /// afterwards, for a rule type that configures a built-in detector — the
    /// same setting in its other spelling — and `None` for one that does not.
    detector: Option<(&'static str, &'static str)>,
    /// Whether the source the rule acquires is one whose provisioning is
    /// asynchronous, so the rule stands in the step that provisioning owes it.
    provisioning: bool,
}

/// An update NAMES its rule by the source that rule matches and APPLIES every
/// other member it carries: a `FirewallRuleType` stated beside the selector is a
/// setting the update writes, not a second match source the request declared.
///
/// A rule that acquires a DNS Firewall Advanced source this way is given what a
/// create would have given it: the `FirewallThreatProtectionId` such a rule is
/// addressed by, and — for the partner feed, the one source whose provisioning
/// is asynchronous — the step that provisioning owes it.
///
/// The table spans the rule-type variants a rule may be given — a built-in
/// detector with its threshold, a managed advanced threat category, a managed
/// content category, a third-party threat feed — and each row is stated through
/// both operations that update one rule, the single update and one entry of a
/// batch update, against a rule the row selects by its own domain list. The
/// values are the ones DNS Firewall publishes for each variant
/// (`smithy_query(query="shape",shape="FirewallAdvancedThreatCategoryValue,FirewallAdvancedContentCategoryValue,DnsThreatProtectionRuleTypeValue")`).
#[tokio::test]
async fn an_update_selects_by_its_match_source_and_applies_the_rule_type_it_states() {
    let router = emulator();
    let group = rule_group(&router, "selector-rule-type").await;

    let rows = [
        AppliedRuleType {
            case: "a built-in detector",
            rule_type: json!({
                "DnsThreatProtection": { "Value": "DGA", "ConfidenceThreshold": "HIGH" },
            }),
            detector: Some(("DGA", "HIGH")),
            provisioning: false,
        },
        AppliedRuleType {
            case: "a managed advanced threat category",
            rule_type: json!({ "FirewallAdvancedThreatCategory": { "Category": "PHISHING" } }),
            detector: None,
            provisioning: false,
        },
        AppliedRuleType {
            case: "a managed content category",
            rule_type: json!({ "FirewallAdvancedContentCategory": { "Category": "GAMBLING" } }),
            detector: None,
            provisioning: false,
        },
        AppliedRuleType {
            case: "a third-party threat feed",
            rule_type: json!({ "PartnerThreatProtection": { "Partner": "example-threat-feed" } }),
            detector: None,
            provisioning: true,
        },
    ];

    for (row, index) in rows.iter().zip(0u32..) {
        for (operation, suffix) in [
            ("UpdateFirewallRule", "single"),
            ("BatchUpdateFirewallRule", "batch"),
        ] {
            let case = format!("{} through the {suffix} update", row.case);
            // Each row's rule is its own, so what one row applied is never what
            // the next row reads.
            let priority = 100 + i64::from(index) * 10 + i64::from(suffix == "batch");
            let name = format!("selector-{index}-{suffix}");
            let list = domain_list(&router, &name).await;
            create_rule(
                &router,
                &name,
                json!({
                    "FirewallRuleGroupId": group,
                    "FirewallDomainListId": list,
                    "Priority": priority,
                    "Action": "ALLOW",
                }),
            )
            .await;

            let entry = json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Action": "ALERT",
                "FirewallRuleType": row.rule_type,
            });
            let answered = if operation == "UpdateFirewallRule" {
                let body = ok(&router, operation, entry).await;
                body.get("FirewallRule")
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the update answers the rule, got {body}")
                    })
                    .clone()
            } else {
                let body = ok(
                    &router,
                    operation,
                    json!({ "UpdateFirewallRuleEntries": [entry] }),
                )
                .await;
                let errors = body
                    .get("UpdateErrors")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert!(
                    errors.is_empty(),
                    "case {case:?}: an entry that selects its rule by its own domain list must \
                     be applied, got {body}"
                );
                let updated = body
                    .get("UpdatedFirewallRules")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert_eq!(
                    updated.len(),
                    1,
                    "case {case:?}: the batch must report the one rule it updated, got {body}"
                );
                updated[0].clone()
            };

            assert_eq!(
                answered.get("FirewallRuleType"),
                Some(&row.rule_type),
                "case {case:?}: the answer must echo the rule type the request stated, \
                 got {answered}"
            );

            // The rule a later read reports is the rule the call answered: the
            // members the request carried, and the ones it left alone.
            let read_back = listed_rule(&router, &group, &name).await;
            for (member, expected) in [
                ("Name", json!(name)),
                ("Priority", json!(priority)),
                ("Action", json!("ALERT")),
                ("FirewallDomainListId", json!(list)),
                ("FirewallRuleType", row.rule_type.clone()),
            ] {
                assert_eq!(
                    read_back.get(member),
                    Some(&expected),
                    "case {case:?}: {member} must be {expected} after the update, got {read_back}"
                );
            }
            // The detector a rule type configures is that rule's detector, in
            // the flat spelling of the same two settings.
            let reported_detector = (
                string_member(&read_back, "DnsThreatProtection"),
                string_member(&read_back, "ConfidenceThreshold"),
            );
            let expected_detector = row
                .detector
                .map(|(value, threshold)| (value.to_string(), threshold.to_string()))
                .unwrap_or_default();
            assert_eq!(
                reported_detector, expected_detector,
                "case {case:?}: expected the detector settings {expected_detector:?}, \
                 got {read_back}"
            );

            // A DNS Firewall Advanced rule is addressed by an id of its own, so
            // a rule that acquired such a source carries the one this update
            // minted for it, exactly as a rule created with that source does.
            let threat_protection_id = string_member(&read_back, "FirewallThreatProtectionId");
            assert!(
                threat_protection_id.starts_with("rslvr-ftp-"),
                "case {case:?}: a rule that acquired a DNS Firewall Advanced source must report \
                 the id it is addressed by, got {read_back}"
            );

            if row.provisioning {
                // "Rules created with the PartnerThreatProtection rule type
                // begin in CREATING while DNS Firewall verifies the calling
                // account's Marketplace entitlement", and this emulator holds
                // no subscription, so the verification the clock owes the rule
                // settles on that failure. Either step is the rule standing in
                // that provisioning, so the row accepts both rather than
                // depending on how fast the host runs.
                let status = string_member(&read_back, "Status");
                assert!(
                    status == FIREWALL_RULE_STATUS_CREATING
                        || status == FIREWALL_RULE_STATUS_CREATION_FAILED,
                    "case {case:?}: a rule matching a partner feed must stand in the \
                     provisioning that source is owed, got {read_back}"
                );
            } else {
                // The id is one the rule can be ADDRESSED by: an update naming
                // it reaches the same rule.
                let moved = priority + 1000;
                ok(
                    &router,
                    "UpdateFirewallRule",
                    json!({
                        "FirewallRuleGroupId": group,
                        "FirewallThreatProtectionId": threat_protection_id,
                        "Priority": moved,
                    }),
                )
                .await;
                let addressed = listed_rule(&router, &group, &name).await;
                assert_eq!(
                    addressed.get("Priority"),
                    Some(&json!(moved)),
                    "case {case:?}: the rule must be addressable by the id it acquired, \
                     got {addressed}"
                );
            }
        }
    }
}

/// A rule cannot ACQUIRE a source whose provisioning only the create performs:
/// an update that states the AutoAllowlist variant for a rule not created as one
/// is refused as the change of match source it is, and writes nothing — DNS
/// Firewall creates and maintains a managed domain list FOR such a rule and
/// reads each VPC's look-back window when the rule is created.
///
/// The table spans the configurations such an entry may carry: each end of the
/// model's 1..168 look-back range
/// (`smithy_query(query="shape",shape="AutoAllowlistConfig")`) and a
/// configuration naming a source list to import from.
#[tokio::test]
async fn a_rule_cannot_acquire_a_source_the_create_provisions() {
    let router = emulator();
    let group = rule_group(&router, "unacquirable-source").await;
    let source = domain_list(&router, "unacquirable-source-import").await;

    let rows = [
        ("the shortest look-back window", json!({ "InitialDataTimeframeHours": 1 })),
        ("the longest look-back window", json!({ "InitialDataTimeframeHours": 168 })),
        (
            "a window and a list to import from",
            json!({
                "InitialDataTimeframeHours": 24,
                "ImportFromFirewallDomainListId": source,
            }),
        ),
    ];

    for ((case, config), index) in rows.iter().zip(0u32..) {
        let name = format!("unacquirable-{index}");
        let list = domain_list(&router, &name).await;
        create_rule(
            &router,
            &name,
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Priority": 100 + i64::from(index),
                "Action": "ALLOW",
            }),
        )
        .await;

        let (status, refusal) = call(
            &router,
            "UpdateFirewallRule",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "FirewallRuleType": { "AutoAllowlist": config },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must answer HTTP 400, got {status}: {refusal}"
        );
        assert!(
            error_type(&refusal).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {refusal}"
        );

        // The refused update wrote nothing: the rule matches the list it was
        // created with, carries no rule type and no id of an advanced rule.
        let read_back = listed_rule(&router, &group, &name).await;
        assert_eq!(
            read_back.get("FirewallRuleType"),
            None,
            "case {case:?}: a refused update must leave the rule without a rule type, \
             got {read_back}"
        );
        assert_eq!(
            string_member(&read_back, "FirewallThreatProtectionId"),
            "",
            "case {case:?}: a refused update must mint no id, got {read_back}"
        );
        assert_eq!(
            read_back.get("FirewallDomainListId"),
            Some(&json!(list)),
            "case {case:?}: the rule must still match the list it was created with, \
             got {read_back}"
        );
    }
}

/// `ConfidenceThreshold` and `FirewallRuleType.DnsThreatProtection`'s own
/// threshold are ONE setting of the rule in two spellings: an entry stating both
/// with the same value applies it, and an entry stating two different values
/// states no one threshold and is refused.
///
/// The rows span the thresholds the model's enum declares
/// (`smithy_query(query="shape",shape="ConfidenceThreshold")`), agreeing and
/// disagreeing.
#[tokio::test]
async fn the_two_spellings_of_one_threshold_must_agree() {
    let router = emulator();
    let group = rule_group(&router, "threshold-spellings").await;

    for ((case, flat, inside, agrees), index) in [
        ("both spellings at LOW", "LOW", "LOW", true),
        ("both spellings at MEDIUM", "MEDIUM", "MEDIUM", true),
        ("LOW beside HIGH", "LOW", "HIGH", false),
        ("HIGH beside MEDIUM", "HIGH", "MEDIUM", false),
    ]
    .into_iter()
    .zip(0u32..)
    {
        let name = format!("threshold-{index}");
        let list = domain_list(&router, &name).await;
        create_rule(
            &router,
            &name,
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Priority": 100 + i64::from(index),
                "Action": "ALERT",
            }),
        )
        .await;

        let body = json!({
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": list,
            "ConfidenceThreshold": flat,
            "FirewallRuleType": {
                "DnsThreatProtection": { "Value": "DGA", "ConfidenceThreshold": inside },
            },
        });
        let (status, answered) = call(&router, "UpdateFirewallRule", body).await;
        if agrees {
            assert_eq!(
                status, 200,
                "case {case:?}: two spellings of one value must be applied, got {answered}"
            );
            let read_back = listed_rule(&router, &group, &name).await;
            assert_eq!(
                string_member(&read_back, "ConfidenceThreshold"),
                flat,
                "case {case:?}: the rule must read at the threshold both spellings stated, \
                 got {read_back}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: the update must answer HTTP 400, got {status}: {answered}"
            );
            assert!(
                error_type(&answered).contains("ValidationException"),
                "case {case:?}: expected ValidationException, got {answered}"
            );
            let read_back = listed_rule(&router, &group, &name).await;
            assert_eq!(
                read_back.get("ConfidenceThreshold"),
                None,
                "case {case:?}: a refused update must write no threshold, got {read_back}"
            );
        }
    }
}

/// One row of the table that declares a match source on a CREATE.
struct DeclaredSource {
    case: &'static str,
    /// The members the entry carries beside its group, name, priority and action.
    members: Value,
    /// The `Message` the refusal states, or `None` for an entry the service
    /// creates.
    message: Option<String>,
}

/// A create DECLARES the source its rule matches on, and the combinations that
/// declare more than one are each refused under the service's own code for that
/// combination — so a caller learns WHICH fields excluded each other.
///
/// The table spans the combinations a domain list is declared in: alone, beside
/// the flat threat settings, beside each of the flat members on its own, and
/// beside the rule-type union. Each row is stated through both operations that
/// create a rule — the single create, which answers the refusal as the modelled
/// exception, and one entry of a batch create, which reports that same code and
/// sentence in a body the call is served with.
#[tokio::test]
async fn a_create_declaring_a_domain_list_beside_another_source_is_refused_under_its_own_code() {
    let router = emulator();
    let group = rule_group(&router, "declared-source").await;
    let list = domain_list(&router, "declared-source").await;
    // A group holds one rule per domain list and query type, so the rows stated
    // through the batch declare a list of their own: the row that names one
    // source is CREATED, and a second rule on the same list would be refused for
    // that reason instead of for the one the row is about.
    let batch_list = domain_list(&router, "declared-source-batch").await;

    let threat_settings = format!(
        "[{RSLVR_CODE_DOMAIN_LIST_WITH_THREAT_SETTINGS}] Firewall DomainListId is mutually \
         exclusive with (DnsThreatProtection and ConfidenceThreshold)"
    );
    let rule_type = format!(
        "[{RSLVR_CODE_RULE_TYPE_WITH_DOMAIN_LIST}] FirewallRuleType is mutually exclusive with \
         FirewallDomainListId."
    );

    let rows = [
        DeclaredSource {
            case: "a domain list alone",
            members: json!({ "FirewallDomainListId": list }),
            message: None,
        },
        DeclaredSource {
            case: "a domain list beside the flat threat settings",
            members: json!({
                "FirewallDomainListId": list,
                "DnsThreatProtection": "DGA",
                "ConfidenceThreshold": "HIGH",
            }),
            message: Some(threat_settings.clone()),
        },
        DeclaredSource {
            case: "a domain list beside the flat detector alone",
            members: json!({
                "FirewallDomainListId": list,
                "DnsThreatProtection": "DNS_TUNNELING",
            }),
            message: Some(threat_settings.clone()),
        },
        DeclaredSource {
            case: "a domain list beside the confidence threshold alone",
            members: json!({
                "FirewallDomainListId": list,
                "ConfidenceThreshold": "LOW",
            }),
            message: Some(threat_settings),
        },
        DeclaredSource {
            case: "a domain list beside the rule-type union",
            members: json!({
                "FirewallDomainListId": list,
                "FirewallRuleType": {
                    "DnsThreatProtection": { "Value": "DGA", "ConfidenceThreshold": "HIGH" },
                },
            }),
            message: Some(rule_type),
        },
    ];

    for (row, index) in rows.iter().zip(0u32..) {
        // The single create: the refusal IS the call's answer, as the modelled
        // exception the operation declares for it.
        let case = format!("{} stated by the single create", row.case);
        let name = format!("declared-single-{index}");
        let mut body = row.members.clone();
        let object = body.as_object_mut().expect("a row states an object");
        object.insert("FirewallRuleGroupId".to_string(), json!(group));
        object.insert("CreatorRequestId".to_string(), json!(name));
        object.insert("Name".to_string(), json!(name));
        object.insert("Priority".to_string(), json!(100 + i64::from(index) * 2));
        object.insert("Action".to_string(), json!("ALERT"));
        let (status, answered) = call(&router, "CreateFirewallRule", body).await;
        match &row.message {
            None => assert_eq!(
                status, 200,
                "case {case:?}: a rule declaring one source must be created, got {answered}"
            ),
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the create must answer HTTP 400, got {status}: {answered}"
                );
                assert!(
                    error_type(&answered).contains("ValidationException"),
                    "case {case:?}: expected ValidationException, got {answered}"
                );
                assert_eq!(
                    &refusal_message(&answered),
                    expected,
                    "case {case:?}: the refusal must state the sentence the service words for \
                     that combination, got {answered}"
                );
            }
        }

        // One entry of a batch create: the same code and the same sentence, in a
        // body the call itself is served with.
        let case = format!("{} stated by one entry of a batch create", row.case);
        let name = format!("declared-batch-{index}");
        let mut entry = row.members.clone();
        let object = entry.as_object_mut().expect("a row states an object");
        object.insert("FirewallRuleGroupId".to_string(), json!(group));
        object.insert("CreatorRequestId".to_string(), json!(name));
        object.insert("Name".to_string(), json!(name));
        object.insert("Priority".to_string(), json!(101 + i64::from(index) * 2));
        object.insert("Action".to_string(), json!("ALERT"));
        object.insert("FirewallDomainListId".to_string(), json!(batch_list));
        let served = ok(
            &router,
            "BatchCreateFirewallRule",
            json!({ "CreateFirewallRuleEntries": [entry] }),
        )
        .await;
        let errors = served
            .get("CreateErrors")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        match &row.message {
            None => assert!(
                errors.is_empty(),
                "case {case:?}: an entry declaring one source must be created, got {served}"
            ),
            Some(expected) => {
                assert_eq!(
                    errors.len(),
                    1,
                    "case {case:?}: the batch must report one error for its one entry, \
                     got {served}"
                );
                assert_eq!(
                    string_member(&errors[0], "Code"),
                    "ValidationException",
                    "case {case:?}: expected Code ValidationException, got {served}"
                );
                assert_eq!(
                    &refusal_message(&errors[0]),
                    expected,
                    "case {case:?}: the entry's error must state the sentence the single create \
                     answers for it, got {served}"
                );
            }
        }
    }

    // Exactly the entries that declared one source were created.
    let names: Vec<String> = listed_rules(&router, &group)
        .await
        .iter()
        .map(|rule| string_member(rule, "Name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "declared-single-0".to_string(),
            "declared-batch-0".to_string()
        ],
        "only the entries declaring exactly one match source may be stored, got {names:?}"
    );
}

/// A delete names its rule by the group, the source and the `Qtype` that rule
/// stores, matched AS WRITTEN: a request naming a query type no rule of that
/// source evaluates names no rule of the group at all, and a request naming one
/// of theirs deletes exactly that rule.
///
/// The table spans the query types the rules of one domain list may evaluate —
/// a mnemonic name and the `TYPENUMBER` form the doc states
/// (`smithy_query(query="doc",shape="DeleteFirewallRuleRequest",member="Qtype")`)
/// — and the spellings a request may name: the numeric form of a type a rule
/// stores by name, a type no rule of the source evaluates at all, and each
/// spelling the rules were created under.
#[tokio::test]
async fn a_delete_selects_the_rule_whose_qtype_it_names() {
    let router = emulator();
    let group = rule_group(&router, "qtype-selector").await;
    let list = domain_list(&router, "qtype-selector").await;

    for (name, qtype, priority) in [
        ("qtype-aaaa", "AAAA", 110),
        ("qtype-65534", "TYPE65534", 220),
    ] {
        create_rule(
            &router,
            name,
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Priority": priority,
                "Action": "ALERT",
                "Qtype": qtype,
            }),
        )
        .await;
    }

    // The numeric spelling of a type one rule evaluates under its mnemonic name
    // is not that rule's query type, and neither is a type no rule evaluates: a
    // delete naming either names no rule of the group.
    let expected = format!(
        "[{RSLVR_CODE_FIREWALL_RULE_NOT_FOUND}] Can’t locate the rule for the Firewall rule \
         group ID: \"{group}\" and {FIREWALL_RULE_DOMAIN_LIST_MEMBER} \"{list}\"."
    );
    for case in ["TYPE28", "A", "TYPE1"] {
        let (status, refusal) = call(
            &router,
            "DeleteFirewallRule",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Qtype": case,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the delete must answer HTTP 400, got {status}: {refusal}"
        );
        assert!(
            error_type(&refusal).contains("ResourceNotFoundException"),
            "case {case:?}: a query type no rule of the source evaluates names no rule, \
             got {refusal}"
        );
        assert_eq!(
            stated_sentence(case, &refusal_message(&refusal)),
            expected,
            "case {case:?}: the refusal must state the sentence for a rule the group holds \
             none of, got {refusal}"
        );
        let held: Vec<String> = listed_rules(&router, &group)
            .await
            .iter()
            .map(|rule| string_member(rule, "Name"))
            .collect();
        assert_eq!(
            held,
            vec!["qtype-aaaa".to_string(), "qtype-65534".to_string()],
            "case {case:?}: a refused delete must remove no rule of the group, got {held:?}"
        );
    }

    // Each spelling the rules were created under names exactly its own rule.
    for (case, qtype, deleted, left) in [
        ("TYPE65534", "TYPE65534", "qtype-65534", vec!["qtype-aaaa"]),
        ("AAAA", "AAAA", "qtype-aaaa", vec![]),
    ] {
        let body = ok(
            &router,
            "DeleteFirewallRule",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": list,
                "Qtype": qtype,
            }),
        )
        .await;
        let rule = body
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the delete answers the rule, got {body}"));
        assert_eq!(
            string_member(rule, "Name"),
            deleted,
            "case {case:?}: the delete must answer the rule evaluating that query type, \
             got {body}"
        );
        let held: Vec<String> = listed_rules(&router, &group)
            .await
            .iter()
            .map(|rule| string_member(rule, "Name"))
            .collect();
        assert_eq!(
            held, left,
            "case {case:?}: the group must hold exactly the rules the delete left, got {held:?}"
        );
    }
}

/// An update that names a `FirewallDomainListId` the account holds no domain
/// list under is refused as the missing RESOURCE it is, before any rule of the
/// group is looked for — while an id that names a list no rule of the group
/// matches is refused as the rule the group holds none of.
///
/// The table spans the ids a request may carry: the shortest and the longest the
/// modelled `ResourceId` allows (`@length` 1..64,
/// `smithy_query(query="shape",shape="ResourceId")`), one of the shape this
/// service mints, and a domain list the account holds that no rule matches. Each
/// is stated through both operations that update one rule.
#[tokio::test]
async fn an_update_naming_no_domain_list_reports_the_missing_resource() {
    let router = emulator();
    let group = rule_group(&router, "missing-list").await;
    let held = domain_list(&router, "missing-list-held").await;
    let unmatched = domain_list(&router, "missing-list-unmatched").await;
    create_rule(
        &router,
        "missing-list-rule",
        json!({
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": held,
            "Priority": 100,
            "Action": "ALERT",
        }),
    )
    .await;

    // A `ResourceId` of each bound the model allows, and one of the shape this
    // service mints, none of which names a domain list of the account.
    let longest = format!("rslvr-fdl-{}", "c".repeat(54));
    assert_eq!(
        longest.len(),
        64,
        "the row must state the longest ResourceId the model allows, got {}",
        longest.len()
    );
    let rows: Vec<(String, String)> = vec![
        (
            "c".to_string(),
            format!("[{RSLVR_CODE_RESOURCE_NOT_FOUND}] Can’t find the resource with ID \"c\"."),
        ),
        (
            longest.clone(),
            format!(
                "[{RSLVR_CODE_RESOURCE_NOT_FOUND}] Can’t find the resource with ID \"{longest}\"."
            ),
        ),
        (
            "rslvr-fdl-ffffffffffffffff".to_string(),
            format!(
                "[{RSLVR_CODE_RESOURCE_NOT_FOUND}] Can’t find the resource with ID \
                 \"rslvr-fdl-ffffffffffffffff\"."
            ),
        ),
        (
            unmatched.clone(),
            format!(
                "[{RSLVR_CODE_FIREWALL_RULE_NOT_FOUND}] Can’t locate the rule for the Firewall \
                 rule group ID: \"{group}\" and {FIREWALL_RULE_DOMAIN_LIST_MEMBER} \
                 \"{unmatched}\"."
            ),
        ),
    ];

    for (id, expected) in &rows {
        // The single update: the refusal IS the call's answer.
        let case = format!("{id:?} named by the single update");
        let (status, refusal) = call(
            &router,
            "UpdateFirewallRule",
            json!({
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": id,
                "Priority": 202,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must answer HTTP 400, got {status}: {refusal}"
        );
        assert!(
            error_type(&refusal).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {refusal}"
        );
        assert_eq!(
            stated_sentence(&case, &refusal_message(&refusal)),
            *expected,
            "case {case:?}: the refusal must state the sentence for the resource that is \
             missing, got {refusal}"
        );

        // One entry of a batch update: the same code and the same sentence.
        let case = format!("{id:?} named by one entry of a batch update");
        let served = ok(
            &router,
            "BatchUpdateFirewallRule",
            json!({ "UpdateFirewallRuleEntries": [{
                "FirewallRuleGroupId": group,
                "FirewallDomainListId": id,
                "Priority": 203,
            }] }),
        )
        .await;
        let errors = served
            .get("UpdateErrors")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: the batch must report one error for its one entry, got {served}"
        );
        assert_eq!(
            string_member(&errors[0], "Code"),
            "ResourceNotFoundException",
            "case {case:?}: expected Code ResourceNotFoundException, got {served}"
        );
        assert_eq!(
            &refusal_message(&errors[0]),
            expected,
            "case {case:?}: the entry's error must state the sentence the single update answers \
             for it, got {served}"
        );
    }

    // No refused update wrote anything: the one rule of the group is as it was
    // created.
    let rule = listed_rule(&router, &group, "missing-list-rule").await;
    assert_eq!(
        rule.get("Priority"),
        Some(&json!(100)),
        "a refused update must write nothing, got {rule}"
    );
}
