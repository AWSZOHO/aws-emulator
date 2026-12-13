// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the cost anomaly plane answers a request that names a monitor
//! (or a subscription) the account does not hold, or names one with a value that is no such
//! reference at all.
//!
//! Four rules, each asserted over a table of inputs:
//!
//! * an ARN-list member documented as a FILTER on a paginated read SELECTS the resources
//!   the account holds that it names — it asserts the existence of none of them — so an
//!   ARN naming nothing contributes no element and the read still answers HTTP 200 with
//!   its required list;
//! * a value that is NO reference of the resource kind its member names cannot name a
//!   resource however the account changes, so every member carrying one — a read's filter
//!   and the members a delete, an update and a create resolve alike — refuses it as a
//!   malformed argument, 400 `ValidationException` with Cost Explorer's fixed sentence for
//!   that member, before any registry is read;
//! * an operation that resolves a monitor ARN and finds no monitor refuses with
//!   `UnknownMonitorException` at HTTP 400, carrying Cost Explorer's fixed "no monitor
//!   present" sentence over the bare monitor id of the ARN the request named;
//! * and that status is the service's answer for the WHOLE dangling-reference family: every
//!   refusal that says a reference the request carried resolves to no resource the account
//!   holds is served at HTTP 400, whichever registry it was resolved against.
//!
//! Every test drives the service over its real wire protocol through the shared
//! [`crate::harness`], so nothing here reaches past the HTTP surface a client sees.

use serde_json::{json, Value};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::state::{
    ANOMALY_MONITOR_RESOURCE, ANOMALY_SUBSCRIPTION_RESOURCE, INVALID_MONITOR_ARN_REFUSAL,
    INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL, MONITOR_ID_AS_MONITOR, MONITOR_ID_AS_RESOURCE,
    MONITOR_TYPE_CUSTOM,
};

use crate::harness::{error_code, error_message, Emulator};

/// An email subscriber address, in the form `SubscriberAddress`'s modelled pattern admits
/// for the email channel.
const EMAIL_ADDRESS: &str = "cost.ops@example.com";

/// The status Cost Explorer serves an unknown-monitor refusal at. The model defaults
/// `UnknownMonitorException` to 404 (`smithy_query(query="shape",
/// shape="UnknownMonitorException")`); the service answers the dangling monitor reference
/// as a client-input refusal instead.
const UNKNOWN_MONITOR_STATUS: u16 = 400;

/// The status Cost Explorer serves EVERY refusal that says a reference the request carried
/// resolves to no resource the account holds at, whichever registry it was resolved against
/// and whichever of the three shapes the model declares at `@httpError 404` carries it —
/// `UnknownMonitorException`, `UnknownSubscriptionException` and `ResourceNotFoundException`
/// (`smithy_query(query="shape",
/// shape="UnknownMonitorException,UnknownSubscriptionException,ResourceNotFoundException")`:
/// errorKind client, `@httpError 404` each).
const DANGLING_REFERENCE_STATUS: u16 = 400;

/// The only value `CostCategoryRuleVersion` admits (`smithy_query(query="shape",
/// shape="CostCategoryRuleVersion")`), needed by the cost category update row below because
/// `RuleVersion` and `Rules` are required members of that request.
const RULE_VERSION: &str = "CostCategoryExpression.v1";

/// Create one customer managed cost anomaly monitor and answer with its ARN.
///
/// Customer managed (`MonitorType` `CUSTOM`) rather than Amazon Web Services managed,
/// because these cases need two monitors at once and an account holds only one managed
/// monitor — asserted in [`crate::anomaly_monitors`]. Which kind a monitor is is not what
/// this suite is about: it is about the ARNs that resolve to NO monitor. The specification
/// is the cost-allocation-tag form `AnomalyMonitor$MonitorSpecification` documents for a
/// customer managed monitor.
async fn create_monitor(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateAnomalyMonitor",
            &json!({"AnomalyMonitor": {
                "MonitorName": name,
                "MonitorType": MONITOR_TYPE_CUSTOM,
                "MonitorSpecification": {"Tags": {"Key": "Team", "Values": [name]}},
            }}),
        )
        .await;
    created["MonitorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("MonitorArn must be present, got {created}"))
        .to_string()
}

/// A `CreateAnomalySubscription` request body alerting on `monitors`.
///
/// `DAILY` is one of the `AnomalySubscriptionFrequency` values
/// (`smithy_query(query="shape", shape="AnomalySubscriptionFrequency")`).
fn subscription_body(name: &str, monitors: &[String]) -> Value {
    json!({"AnomalySubscription": {
        "SubscriptionName": name,
        "MonitorArnList": monitors,
        "Subscribers": [{"Type": "EMAIL", "Address": EMAIL_ADDRESS}],
        "Frequency": "DAILY",
        "Threshold": 100.0,
    }})
}

/// Create one subscription alerting on `monitors` and answer with its ARN.
async fn create_subscription(emulator: &Emulator, name: &str, monitors: &[String]) -> String {
    let body = subscription_body(name, monitors);
    let created = emulator.ok("CreateAnomalySubscription", &body).await;
    created["SubscriptionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("SubscriptionArn must be present, got {created}"))
        .to_string()
}

/// The member of each element of a reported list, in the order the read reported them.
fn reported(body: &Value, list: &str, member: &str) -> Vec<String> {
    body[list]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|element| element[member].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The bare id an ARN carries: the last segment of its resource portion. Computed here
/// from the ARN the test sent, so the assertion does not borrow the service's own helper.
fn id_of(arn: &str) -> &str {
    match arn.rsplit_once('/') {
        Some((_, id)) => id,
        None => arn,
    }
}

/// One value that names no monitor, and the label that tells which kind it is.
#[derive(Clone)]
struct UnknownArn {
    label: &'static str,
    arn: String,
}

/// The ways a well-formed ARN of the resource kind `resource` can name no resource of that
/// kind the account holds.
///
/// Every row satisfies the `Arn` shape this service's tightly typed ARN members target
/// (`smithy_query(query="shape", shape="Arn")`: length 20..2048, pattern
/// `^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$`) and names this
/// service's own namespace and the given resource kind, so each one IS a reference to a
/// resource of that kind — it just names none the account holds.
fn well_formed_unknown_arns_of(resource: &str) -> Vec<UnknownArn> {
    let account = engine::emulator_account_id();
    vec![
        UnknownArn {
            label: "a well-formed ARN of this account naming no such resource",
            arn: format!("arn:aws:ce::{account}:{resource}/00000000-0000-8000-8000-000000000000"),
        },
        UnknownArn {
            label: "an ARN of another account",
            arn: format!(
                "arn:aws:ce::999999999999:{resource}/11111111-1111-8111-8111-111111111111"
            ),
        },
        UnknownArn {
            label: "an ARN in another partition",
            arn: format!("arn:aws-us-gov:ce::{account}:{resource}/another-partition"),
        },
        UnknownArn {
            label: "an ARN carrying a Region",
            arn: format!("arn:aws:ce:eu-west-1:{account}:{resource}/regional"),
        },
    ]
}

/// The ways a WELL-FORMED ARN can be no MONITOR reference at all: it names another of this
/// service's resource kinds, or another service's resource altogether.
///
/// Every row satisfies the same `Arn` shape, so these reach the handler of every operation
/// that takes a monitor reference, including the ones whose member targets that tighter
/// shape — where the value is refused for what it NAMES rather than resolved against the
/// registry.
fn well_formed_values_that_name_no_monitor() -> Vec<UnknownArn> {
    let account = engine::emulator_account_id();
    vec![
        UnknownArn {
            label: "the ARN of another of this service's resource kinds",
            arn: engine::emulator_arn("ce", "", "costcategory/not-a-monitor"),
        },
        UnknownArn {
            label: "the ARN of another service's resource",
            arn: format!("arn:aws:sns:us-east-1:{account}:not-a-monitor"),
        },
        UnknownArn {
            label: "the ARN of the other cost anomaly resource kind",
            arn: format!("arn:aws:ce::{account}:{ANOMALY_SUBSCRIPTION_RESOURCE}/not-a-monitor"),
        },
    ]
}

/// The ways a value that is NOT a well-formed ARN can be no monitor reference.
///
/// Every row is admitted by the looser `GenericString` / `Value` shapes the monitor-ARN
/// member of `DeleteAnomalyMonitor` and the ARN-list filters target
/// (`smithy_query(query="shape", shape="Value")`: length 0..1024, pattern `^[\S\s]*$`), and
/// refused at the boundary by the members that target `Arn` — so these rows drive only the
/// operations whose own constraints admit them.
fn loosely_formed_unknown_values() -> Vec<UnknownArn> {
    vec![
        UnknownArn {
            label: "a value that is no ARN at all",
            arn: "monitor-1".to_string(),
        },
        UnknownArn {
            label: "an id with no ARN around it",
            arn: "00000000-0000-8000-8000-000000000000".to_string(),
        },
        UnknownArn {
            label: "the empty string",
            arn: String::new(),
        },
    ]
}

/// RULE: `GetAnomalyMonitors`'s `MonitorArnList` and `GetAnomalySubscriptions`'s
/// `SubscriptionArnList` are FILTERS — each selects the resources the account holds that
/// the list names and asserts the existence of none of them — so a reference naming nothing
/// contributes no element and the read answers HTTP 200 with the required list it selected,
/// empty when nothing matched.
///
/// The table spans the filter shapes that can name something the account does not hold:
/// one unknown ARN of the read's own resource kind alone, one beside a known ARN, several
/// unknown ARNs at once, and — the teardown-then-confirm loop — the ARN of a resource an
/// earlier delete removed. A value that is not an ARN of that kind at all is a different
/// rule: it is refused, as
/// [`a_malformed_reference_in_a_read_filter_is_refused`] asserts.
#[tokio::test]
async fn an_arn_filter_selects_what_the_account_holds_and_asserts_no_existence() {
    let emulator = Emulator::start();
    let kept_monitor = create_monitor(&emulator, "the-monitor-that-stays").await;
    let kept_subscription = create_subscription(
        &emulator,
        "the-subscription-that-stays",
        std::slice::from_ref(&kept_monitor),
    )
    .await;
    let deleted_monitor = create_monitor(&emulator, "deleted-monitor").await;
    let deleted_subscription = create_subscription(
        &emulator,
        "deleted-subscription",
        std::slice::from_ref(&kept_monitor),
    )
    .await;
    emulator
        .ok(
            "DeleteAnomalySubscription",
            &json!({"SubscriptionArn": deleted_subscription}),
        )
        .await;
    emulator
        .ok(
            "DeleteAnomalyMonitor",
            &json!({"MonitorArn": deleted_monitor}),
        )
        .await;

    // Each read is driven with its own filter member, its own output list, the member that
    // identifies an element, and the resource kind its filter references — the rule is the
    // same for both.
    let reads: [(&str, &str, &str, &str, &str, &str, &str); 2] = [
        (
            "GetAnomalyMonitors",
            "MonitorArnList",
            "AnomalyMonitors",
            "MonitorArn",
            kept_monitor.as_str(),
            deleted_monitor.as_str(),
            ANOMALY_MONITOR_RESOURCE,
        ),
        (
            "GetAnomalySubscriptions",
            "SubscriptionArnList",
            "AnomalySubscriptions",
            "SubscriptionArn",
            kept_subscription.as_str(),
            deleted_subscription.as_str(),
            ANOMALY_SUBSCRIPTION_RESOURCE,
        ),
    ];

    for (operation, filter_member, list, id_member, known, removed, resource) in reads {
        let mut filters: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
        for unknown in well_formed_unknown_arns_of(resource) {
            filters.push((
                format!("{} on its own", unknown.label),
                vec![unknown.arn.clone()],
                Vec::new(),
            ));
            filters.push((
                format!("{} beside an ARN the account holds", unknown.label),
                vec![known.to_string(), unknown.arn.clone()],
                vec![known.to_string()],
            ));
        }
        let every_unknown: Vec<String> = well_formed_unknown_arns_of(resource)
            .into_iter()
            .map(|row| row.arn)
            .collect();
        filters.push((
            "every unknown reference at once".to_string(),
            every_unknown,
            Vec::new(),
        ));
        filters.push((
            "the ARN of a resource an earlier delete removed".to_string(),
            vec![removed.to_string()],
            Vec::new(),
        ));
        filters.push((
            "an ARN the account holds, alone".to_string(),
            vec![known.to_string()],
            vec![known.to_string()],
        ));

        for (case, filter, expected) in filters {
            let (status, answered) = emulator
                .call(operation, &json!({ filter_member: filter }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} ({operation}): expected HTTP 200, got {status}: {answered}"
            );
            assert!(
                answered.get(list).is_some_and(Value::is_array),
                "case {case:?} ({operation}): the required {list} member must be present, got \
                 {answered}"
            );
            let selected = reported(&answered, list, id_member);
            assert_eq!(
                selected, expected,
                "case {case:?} ({operation}): expected exactly the named resources the account \
                 holds, got {selected:?}"
            );
            assert!(
                error_code(&answered).is_empty() && error_message(&answered).is_empty(),
                "case {case:?} ({operation}): a selecting filter raises no error, got {answered}"
            );
        }
    }
}

/// One value that is not an ARN of the resource kind a read's reference member names.
struct MalformedReference {
    label: &'static str,
    value: String,
}

/// A request body carrying `values` in `member`: as the list the ARN-list filters take, or
/// as the one value the scalar monitor filter takes.
fn reference_body(member: &str, values: &[String], scalar: bool) -> Value {
    if scalar {
        json!({ member: values.first().cloned().unwrap_or_default() })
    } else {
        json!({ member: values })
    }
}

/// Every way a value can fail to be an ARN of the resource kind `resource`, with
/// `other_resource` the anomaly kind the member does NOT reference.
///
/// Each row is admitted by the loose shapes these members target
/// (`smithy_query(query="shape", shape="Values,GenericString")`: length 0..1024, pattern
/// `^[\S\s]*$`), so every one of them reaches the read rather than being refused at the
/// boundary. The rows differ along what is wrong with the value: no ARN at all, an ARN of
/// another vendor, an ARN of another of this service's resource kinds, an ARN of the other
/// anomaly kind, and an ARN broken in each of the fields the form fixes.
fn malformed_references(resource: &str, other_resource: &str) -> Vec<MalformedReference> {
    let account = engine::emulator_account_id();
    [
        ("a value that is no ARN at all", "not-an-arn".to_string()),
        (
            "a bare resource id with no ARN around it",
            "00000000-0000-8000-8000-000000000000".to_string(),
        ),
        ("the empty string", String::new()),
        (
            "a value that only begins like an ARN",
            "arn:aws:ce".to_string(),
        ),
        (
            "an ARN of another service's resource",
            format!("arn:aws:sns:us-east-1:{account}:not-a-reference"),
        ),
        (
            "an ARN of another of this service's resource kinds",
            format!("arn:aws:ce::{account}:costcategory/not-a-reference"),
        ),
        (
            "an ARN of the other cost anomaly resource kind",
            format!("arn:aws:ce::{account}:{other_resource}/the-other-kind"),
        ),
        (
            "an ARN naming the resource kind with no id after it",
            format!("arn:aws:ce::{account}:{resource}"),
        ),
        (
            "an ARN whose account id is not twelve digits",
            format!("arn:aws:ce::1234:{resource}/short-account"),
        ),
        (
            "an ARN in no ARN partition",
            format!("arn:azure:ce::{account}:{resource}/other-cloud"),
        ),
    ]
    .into_iter()
    .map(|(label, value)| MalformedReference { label, value })
    .collect()
}

/// RULE: a reference member of a paginated cost anomaly read must BE an ARN of the resource
/// kind it names — nothing resolves these members, the read SELECTS with them — so a value
/// that is not one is refused 400 `ValidationException` carrying Cost Explorer's fixed
/// sentence for that read's reference members, while a well-formed ARN of that kind is
/// admitted however little it names (asserted in
/// [`an_arn_filter_selects_what_the_account_holds_and_asserts_no_existence`]).
///
/// The table spans the three reference members of the two reads (an ARN-list filter over
/// monitors, one over subscriptions, and the scalar monitor filter), every way a value can
/// fail to be an ARN of the referenced kind, and where the bad value sits in a list filter
/// (alone, beside an ARN the account holds, repeated, and beside the read's other members).
#[tokio::test]
async fn a_malformed_reference_in_a_read_filter_is_refused() {
    let emulator = Emulator::start();
    let monitor = create_monitor(&emulator, "the-monitor-that-stays").await;
    let subscription = create_subscription(
        &emulator,
        "the-subscription-that-stays",
        std::slice::from_ref(&monitor),
    )
    .await;

    // (operation, the member, the kind it references, the other anomaly kind, an ARN of its
    //  own kind the account holds, the sentence the read refuses with)
    let members: [(&str, &str, &str, &str, &str, &str); 3] = [
        (
            "GetAnomalyMonitors",
            "MonitorArnList",
            ANOMALY_MONITOR_RESOURCE,
            ANOMALY_SUBSCRIPTION_RESOURCE,
            monitor.as_str(),
            INVALID_MONITOR_ARN_REFUSAL,
        ),
        (
            "GetAnomalySubscriptions",
            "SubscriptionArnList",
            ANOMALY_SUBSCRIPTION_RESOURCE,
            ANOMALY_MONITOR_RESOURCE,
            subscription.as_str(),
            INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL,
        ),
        (
            "GetAnomalySubscriptions",
            "MonitorArn",
            ANOMALY_MONITOR_RESOURCE,
            ANOMALY_SUBSCRIPTION_RESOURCE,
            monitor.as_str(),
            INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL,
        ),
    ];

    for (operation, member, resource, other_resource, known, refusal) in members {
        // `MonitorArn` carries ONE reference; the two ARN-list members carry a list, so a
        // bad value in them is driven at each position a list admits.
        let scalar = member == "MonitorArn";
        for malformed in malformed_references(resource, other_resource) {
            let MalformedReference { label, value } = &malformed;
            let mut requests: Vec<(String, Value)> = vec![(
                format!("{label} alone"),
                reference_body(member, std::slice::from_ref(value), scalar),
            )];
            if scalar {
                let mut with_page_size = reference_body(member, std::slice::from_ref(value), true);
                with_page_size["MaxResults"] = json!(10);
                requests.push((format!("{label} beside a page size"), with_page_size));
            } else {
                requests.push((
                    format!("{label} beside an ARN the account holds"),
                    reference_body(member, &[known.to_string(), value.clone()], false),
                ));
                requests.push((
                    format!("{label} named twice"),
                    reference_body(member, &[value.clone(), value.clone()], false),
                ));
                let mut with_page_size =
                    reference_body(member, std::slice::from_ref(value), false);
                with_page_size["MaxResults"] = json!(10);
                requests.push((format!("{label} beside a page size"), with_page_size));
            }

            for (case, body) in requests {
                let case = format!("{case} ({operation} {member}={value:?})");
                let (status, answered) = emulator.call(operation, &body).await;
                assert_eq!(
                    (
                        status,
                        error_code(&answered).as_str(),
                        error_message(&answered).as_str()
                    ),
                    (400, "ValidationException", refusal),
                    "case {case:?}: expected a 400 ValidationException {refusal:?}, got \
                     {status}: {answered}"
                );
            }
        }

        // The other side of the rule: the same member carrying an ARN of the kind it
        // references is read rather than refused.
        let admitted = reference_body(member, &[known.to_string()], scalar);
        let (status, answered) = emulator.call(operation, &admitted).await;
        assert_eq!(
            status, 200,
            "case \"an ARN of the referenced kind\" ({operation} {member}={known:?}): expected \
             HTTP 200, got {status}: {answered}"
        );
    }

    // A refused read changed nothing a later caller sees: both registries still report
    // exactly what was created.
    let monitors = emulator.ok("GetAnomalyMonitors", &json!({})).await;
    assert_eq!(
        reported(&monitors, "AnomalyMonitors", "MonitorArn"),
        vec![monitor],
        "the refused reads must leave the monitor registry as it was, got {monitors}"
    );
    let subscriptions = emulator.ok("GetAnomalySubscriptions", &json!({})).await;
    assert_eq!(
        reported(&subscriptions, "AnomalySubscriptions", "SubscriptionArn"),
        vec![subscription],
        "the refused reads must leave the subscription registry as it was, got {subscriptions}"
    );
}

/// RULE: an operation that resolves a monitor ARN against the account's monitor registry
/// and finds no monitor under it refuses with `UnknownMonitorException` at HTTP 400 —
/// not the 404 the shape's `@httpError` defaults to — carrying the fixed sentence "No
/// monitor present with `<member>`: `<monitorId>`", where `<monitorId>` is the bare id
/// component of the ARN the request named (never the whole ARN) and `<member>` is the word
/// the refusing operation uses: `resourceId` where the monitor is the call's own resource,
/// `monitorId` where the request only references it.
///
/// And the step BEFORE that resolution: a value that is no monitor reference at all — an
/// ARN of another resource kind or another service, a bare id, text that is no ARN — names
/// no monitor however the account changes, so it is refused as the bad ARGUMENT it is,
/// `ValidationException` with the member's own fixed sentence, and never reported as a
/// resource that happens to be missing.
///
/// The table spans both refusing operations and every kind of value that names no monitor,
/// on both sides of that split, including one an earlier delete removed.
#[tokio::test]
async fn a_dangling_monitor_reference_is_refused_with_the_services_own_sentence() {
    let emulator = Emulator::start();
    let kept = create_monitor(&emulator, "the-monitor-that-stays").await;
    let removed = create_monitor(&emulator, "deleted-once").await;
    emulator
        .ok("DeleteAnomalyMonitor", &json!({"MonitorArn": removed}))
        .await;

    // Monitor REFERENCES the account holds nothing under: these resolve, and the resolution
    // finds nothing.
    let mut resolved_rows = well_formed_unknown_arns_of(ANOMALY_MONITOR_RESOURCE);
    resolved_rows.push(UnknownArn {
        label: "a monitor an earlier delete already removed",
        arn: removed.clone(),
    });
    // Values that are no monitor reference at all. `AnomalySubscription$MonitorArnList`'s
    // member targets the tighter `Arn` shape, so only the well-formed rows get past the
    // boundary validator and reach the create's gate; `DeleteAnomalyMonitor`'s `MonitorArn`
    // is a loose `GenericString`, so every row reaches its handler.
    let well_formed_but_unreadable = well_formed_values_that_name_no_monitor();
    let mut unreadable_rows = well_formed_but_unreadable.clone();
    unreadable_rows.extend(loosely_formed_unknown_values());

    // (operation, how the monitor was named, the expected error code, the expected message,
    // the request body). The delete's own SUBJECT is the monitor; the subscription create
    // only REFERENCES it, driven once with the value alone and once beside a monitor the
    // account does hold.
    let mut requests: Vec<(&str, &str, &str, String, Value)> = Vec::new();
    for unknown in &resolved_rows {
        requests.push((
            "DeleteAnomalyMonitor",
            "the monitor named alone",
            "UnknownMonitorException",
            format!(
                "No monitor present with {MONITOR_ID_AS_RESOURCE}: {}",
                id_of(&unknown.arn)
            ),
            json!({"MonitorArn": unknown.arn}),
        ));
        requests.push((
            "CreateAnomalySubscription",
            "the monitor named alone",
            "UnknownMonitorException",
            format!(
                "No monitor present with {MONITOR_ID_AS_MONITOR}: {}",
                id_of(&unknown.arn)
            ),
            subscription_body("dangling-reference", std::slice::from_ref(&unknown.arn)),
        ));
        requests.push((
            "CreateAnomalySubscription",
            "the monitor named beside one the account holds",
            "UnknownMonitorException",
            format!(
                "No monitor present with {MONITOR_ID_AS_MONITOR}: {}",
                id_of(&unknown.arn)
            ),
            subscription_body(
                "dangling-reference-beside-a-known-one",
                &[kept.clone(), unknown.arn.clone()],
            ),
        ));
    }
    for unknown in &unreadable_rows {
        requests.push((
            "DeleteAnomalyMonitor",
            "the value named alone",
            "ValidationException",
            INVALID_MONITOR_ARN_REFUSAL.to_string(),
            json!({"MonitorArn": unknown.arn}),
        ));
    }
    for unknown in &well_formed_but_unreadable {
        requests.push((
            "CreateAnomalySubscription",
            "the value named alone",
            "ValidationException",
            INVALID_MONITOR_ARN_REFUSAL.to_string(),
            subscription_body("unreadable-reference", std::slice::from_ref(&unknown.arn)),
        ));
        requests.push((
            "CreateAnomalySubscription",
            "the value named beside a monitor the account holds",
            "ValidationException",
            INVALID_MONITOR_ARN_REFUSAL.to_string(),
            subscription_body(
                "unreadable-reference-beside-a-known-one",
                &[kept.clone(), unknown.arn.clone()],
            ),
        ));
    }

    for (operation, shape, code, message, body) in &requests {
        let case = format!("{operation}: {shape} {body}");
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (UNKNOWN_MONITOR_STATUS, *code),
            "case {case:?}: expected {UNKNOWN_MONITOR_STATUS} {code}, got {status}: {answered}"
        );
        assert_eq!(
            &error_message(&answered),
            message,
            "case {case:?}: expected {message:?}, got {answered}"
        );
    }

    // The refusals wrote nothing: the monitor that was never deleted is still the only one,
    // and no subscription was persisted.
    let monitors = emulator.ok("GetAnomalyMonitors", &json!({})).await;
    assert_eq!(
        reported(&monitors, "AnomalyMonitors", "MonitorArn"),
        vec![kept],
        "a refused request must leave the monitor registry as it was, got {monitors}"
    );
    let subscriptions = emulator.ok("GetAnomalySubscriptions", &json!({})).await;
    assert_eq!(
        reported(&subscriptions, "AnomalySubscriptions", "SubscriptionArn"),
        Vec::<String>::new(),
        "a refused create must persist no subscription, got {subscriptions}"
    );
}

/// RULE: the ARN-list filter of a paginated read selects among the resources the account
/// holds and asserts the existence of none of them, so an ARN whose resource an earlier
/// delete removed matches nothing: it contributes no element, it suppresses none of the
/// resources the SAME list names that the account still holds, and the read answers HTTP
/// 200 with its required list — empty only when nothing it named matched. The cursor walk
/// is the same filter applied page by page, so paging such a filter reports exactly the
/// survivors it names, once each, in the registry's ARN order.
///
/// This is the delete-then-confirm loop: the table spans how many removed ARNs the filter
/// names, where they sit relative to surviving ones, how many survivors stand beside them,
/// the order the list is written in, a repeated ARN, and the page sizes the selection can
/// be cut at.
#[tokio::test]
async fn a_filter_naming_removed_monitors_still_reports_the_survivors() {
    let emulator = Emulator::start();
    // Five customer managed monitors, so a filter can mix any number of removed ARNs with
    // any number of surviving ones at any position.
    let mut minted = Vec::new();
    for index in 0..5 {
        minted.push(create_monitor(&emulator, &format!("confirm-{index}")).await);
    }
    // The registry is keyed on the ARN, so that is the order every page walks.
    minted.sort();
    // Two removals, so a case can name one removed ARN or several.
    let removed = vec![minted[1].clone(), minted[3].clone()];
    for arn in &removed {
        emulator
            .ok("DeleteAnomalyMonitor", &json!({"MonitorArn": arn}))
            .await;
    }
    let live: Vec<String> = minted
        .iter()
        .filter(|arn| !removed.contains(arn))
        .cloned()
        .collect();

    let cases: Vec<(&str, Vec<String>)> = vec![
        ("one removed ARN alone", vec![removed[0].clone()]),
        ("every removed ARN at once", removed.clone()),
        (
            "a removed ARN before a surviving one",
            vec![removed[0].clone(), live[0].clone()],
        ),
        (
            "a removed ARN after a surviving one",
            vec![live[0].clone(), removed[1].clone()],
        ),
        (
            "a removed ARN between two surviving ones",
            vec![live[2].clone(), removed[1].clone(), live[0].clone()],
        ),
        (
            "every ARN ever minted, in reverse order",
            minted.iter().rev().cloned().collect(),
        ),
        (
            "the same removed ARN named twice beside a survivor",
            vec![removed[0].clone(), removed[0].clone(), live[1].clone()],
        ),
        ("only surviving ARNs", live.clone()),
    ];

    for (case, filter) in cases {
        // `live` is in ARN order already, so selecting from it keeps the registry's order.
        let expected: Vec<String> = live
            .iter()
            .filter(|arn| filter.contains(arn))
            .cloned()
            .collect();

        let (status, answered) = emulator
            .call(
                "GetAnomalyMonitors",
                &json!({"MonitorArnList": filter.clone()}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status}: {answered}"
        );
        assert!(
            answered
                .get("AnomalyMonitors")
                .is_some_and(Value::is_array),
            "case {case:?}: the required AnomalyMonitors member must be present, got {answered}"
        );
        let selected = reported(&answered, "AnomalyMonitors", "MonitorArn");
        assert_eq!(
            selected, expected,
            "case {case:?}: expected exactly the named monitors the account still holds, got \
             {selected:?}"
        );
        assert!(
            answered.get("NextPageToken").is_none_or(Value::is_null),
            "case {case:?}: a read that names no MaxResults reports the whole selection in one \
             page, so it carries no cursor, got {answered}"
        );
        assert!(
            error_code(&answered).is_empty() && error_message(&answered).is_empty(),
            "case {case:?}: a selecting filter raises no error, got {answered}"
        );

        // The same filter walked page by page selects the same survivors, once each, in the
        // same order — and the confirm read changed nothing, so it answers the same twice.
        for page_size in [1_usize, 2, 3, 5, 9] {
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0_usize;
            loop {
                let mut request = json!({"MonitorArnList": filter.clone(),
                                         "MaxResults": page_size});
                if let Some(token) = &token {
                    request["NextPageToken"] = json!(token);
                }
                let (status, answered) = emulator.call("GetAnomalyMonitors", &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?} at MaxResults {page_size}: expected HTTP 200, got {status}: \
                     {answered}"
                );
                let page = reported(&answered, "AnomalyMonitors", "MonitorArn");
                assert!(
                    page.len() <= page_size,
                    "case {case:?} at MaxResults {page_size}: a page holds at most MaxResults \
                     monitors, got {page:?}"
                );
                walked.extend(page);
                pages += 1;
                assert!(
                    pages <= minted.len() + 1,
                    "case {case:?} at MaxResults {page_size}: the walk must terminate, got \
                     {pages} pages"
                );
                match answered["NextPageToken"].as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            assert_eq!(
                walked, expected,
                "case {case:?} at MaxResults {page_size}: paging the filter must report every \
                 surviving monitor it names exactly once, in order, got {walked:?}"
            );
        }
    }

    // The confirm reads are reads: the account still holds exactly the survivors.
    let all = emulator.ok("GetAnomalyMonitors", &json!({})).await;
    assert_eq!(
        reported(&all, "AnomalyMonitors", "MonitorArn"),
        live,
        "the reads must leave the registry holding exactly the monitors no delete removed, got \
         {all}"
    );
}

/// One refused request: which operation, what it sent, and the modelled error shape whose
/// `__type` the answer must carry.
struct DanglingReference {
    case: String,
    operation: &'static str,
    body: Value,
    shape: &'static str,
}

/// A `CostCategoryRule` assigning `value` to this account, so the cost category update row
/// satisfies `Rules`, a required member of that request.
fn cost_category_rule(value: &str) -> Value {
    json!({
        "Value": value,
        "Type": "REGULAR",
        "Rule": {
            "Dimensions": {
                "Key": "LINKED_ACCOUNT",
                "Values": [engine::emulator_account_id()],
                "MatchOptions": ["EQUALS"],
            }
        }
    })
}

/// Every operation that resolves a MONITOR reference, driven with `arn` naming no monitor.
fn monitor_reference_rows(how: &str, arn: &str) -> Vec<DanglingReference> {
    vec![
        DanglingReference {
            case: format!("a monitor {how}, DeleteAnomalyMonitor"),
            operation: "DeleteAnomalyMonitor",
            body: json!({"MonitorArn": arn}),
            shape: "UnknownMonitorException",
        },
        DanglingReference {
            case: format!("a monitor {how}, UpdateAnomalyMonitor"),
            operation: "UpdateAnomalyMonitor",
            body: json!({"MonitorArn": arn, "MonitorName": "would-be-renamed"}),
            shape: "UnknownMonitorException",
        },
        DanglingReference {
            case: format!("a monitor {how}, CreateAnomalySubscription"),
            operation: "CreateAnomalySubscription",
            body: subscription_body("dangling-monitor-reference", &[arn.to_string()]),
            shape: "UnknownMonitorException",
        },
    ]
}

/// Every operation that resolves a SUBSCRIPTION reference, driven with `arn` naming no
/// subscription.
fn subscription_reference_rows(how: &str, arn: &str) -> Vec<DanglingReference> {
    vec![
        DanglingReference {
            case: format!("a subscription {how}, DeleteAnomalySubscription"),
            operation: "DeleteAnomalySubscription",
            body: json!({"SubscriptionArn": arn}),
            shape: "UnknownSubscriptionException",
        },
        DanglingReference {
            case: format!("a subscription {how}, UpdateAnomalySubscription"),
            operation: "UpdateAnomalySubscription",
            body: json!({"SubscriptionArn": arn, "Frequency": "WEEKLY"}),
            shape: "UnknownSubscriptionException",
        },
    ]
}

/// Every operation that resolves an ARN against a registry by ARN alone, driven with `arn`
/// naming nothing the account holds.
fn arn_registry_rows(how: &str, arn: &str, cost_category: bool) -> Vec<DanglingReference> {
    let mut rows = vec![
        DanglingReference {
            case: format!("{how}, ListTagsForResource"),
            operation: "ListTagsForResource",
            body: json!({"ResourceArn": arn}),
            shape: "ResourceNotFoundException",
        },
        DanglingReference {
            case: format!("{how}, TagResource"),
            operation: "TagResource",
            body: json!({"ResourceArn": arn, "ResourceTags": [{"Key": "Team", "Value": "cost-ops"}]}),
            shape: "ResourceNotFoundException",
        },
        DanglingReference {
            case: format!("{how}, UntagResource"),
            operation: "UntagResource",
            body: json!({"ResourceArn": arn, "ResourceTagKeys": ["Team"]}),
            shape: "ResourceNotFoundException",
        },
    ];
    if cost_category {
        rows.extend([
            DanglingReference {
                case: format!("{how}, DescribeCostCategoryDefinition"),
                operation: "DescribeCostCategoryDefinition",
                body: json!({"CostCategoryArn": arn}),
                shape: "ResourceNotFoundException",
            },
            DanglingReference {
                case: format!("{how}, DeleteCostCategoryDefinition"),
                operation: "DeleteCostCategoryDefinition",
                body: json!({"CostCategoryArn": arn}),
                shape: "ResourceNotFoundException",
            },
            DanglingReference {
                case: format!("{how}, UpdateCostCategoryDefinition"),
                operation: "UpdateCostCategoryDefinition",
                body: json!({
                    "CostCategoryArn": arn,
                    "RuleVersion": RULE_VERSION,
                    "Rules": [cost_category_rule("Engineering")],
                }),
                shape: "ResourceNotFoundException",
            },
        ]);
    }
    rows
}

/// RULE: a refusal that says a reference the request carried resolves to no resource the
/// account holds is served by this service at HTTP 400, whichever registry the reference was
/// resolved against and whichever of the error shapes the model declares at `@httpError 404`
/// carries it — the error identity stays the model's (`__type` and the message the refusing
/// operation builds), only the status is the service's.
///
/// The table spans the three dangling-reference shapes the model declares
/// (`UnknownMonitorException`, `UnknownSubscriptionException`, `ResourceNotFoundException`),
/// every implemented operation that raises one of them — a delete, an update, a read and a
/// create that only references the resource — the four resource kinds a reference can name
/// (monitor, subscription, cost category, and a resource type that carries no tags), and
/// both ways a reference comes to resolve to nothing: never created, or removed by an
/// earlier delete.
#[tokio::test]
async fn every_dangling_reference_refusal_is_served_as_a_bad_request() {
    let emulator = Emulator::start();
    let account = engine::emulator_account_id();

    // A monitor and a subscription this account held until a delete removed them, so the
    // "removed by an earlier delete" rows name ARNs that resolved a moment earlier. The
    // subscription goes first: a monitor's delete leaves the subscriptions that alerted on
    // it in place.
    let removed_monitor = create_monitor(&emulator, "removed-monitor").await;
    let removed_subscription = create_subscription(
        &emulator,
        "removed-subscription",
        std::slice::from_ref(&removed_monitor),
    )
    .await;
    emulator
        .ok(
            "DeleteAnomalySubscription",
            &json!({"SubscriptionArn": removed_subscription}),
        )
        .await;
    emulator
        .ok(
            "DeleteAnomalyMonitor",
            &json!({"MonitorArn": removed_monitor}),
        )
        .await;

    // A well-formed ARN of this account under the given resource type, naming nothing: it
    // satisfies `Arn`'s modelled pattern, so it reaches the handler of every operation
    // however tightly the member constrains the value.
    let never_minted = |resource: &str| {
        format!("arn:aws:ce::{account}:{resource}/00000000-0000-8000-8000-000000000000")
    };

    let mut rows: Vec<DanglingReference> = Vec::new();
    for (how, arn) in [
        ("that was never created", never_minted("anomalymonitor")),
        ("an earlier delete removed", removed_monitor.clone()),
    ] {
        rows.extend(monitor_reference_rows(how, &arn));
        rows.extend(arn_registry_rows(
            &format!("a monitor {how}"),
            &arn,
            false,
        ));
    }
    for (how, arn) in [
        ("that was never created", never_minted("anomalysubscription")),
        ("an earlier delete removed", removed_subscription.clone()),
    ] {
        rows.extend(subscription_reference_rows(how, &arn));
        rows.extend(arn_registry_rows(
            &format!("a subscription {how}"),
            &arn,
            false,
        ));
    }
    rows.extend(arn_registry_rows(
        "a cost category that was never created",
        &never_minted("costcategory"),
        true,
    ));
    // A resource type of this service that carries no tags at all, so no registry can ever
    // resolve it.
    rows.extend(arn_registry_rows(
        "a resource type that holds no resources",
        &never_minted("costallocationtag"),
        false,
    ));

    for row in &rows {
        let DanglingReference {
            case,
            operation,
            body,
            shape,
        } = row;
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (DANGLING_REFERENCE_STATUS, *shape),
            "case {case:?}: expected {DANGLING_REFERENCE_STATUS} {shape}, got {status}: \
             {answered}"
        );
        assert!(
            !error_message(&answered).is_empty(),
            "case {case:?}: the refusal keeps the message the operation builds, got {answered}"
        );
    }
}
