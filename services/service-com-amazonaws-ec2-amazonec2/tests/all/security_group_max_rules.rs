// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for one security group's OWN limit on the rules it may hold —
//! `MaxRules` — driven over the wire the service actually speaks (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test is that a security group's `MaxRules` IS the limit its rules are held
//! to, in place of the account quota, and that every call that sets or removes it records one
//! asynchronous update of that limit:
//!
//! 1. a group carries `MaxRules` only where a caller gave it one — `CreateSecurityGroup` with
//!    the member, or `ModifySecurityGroupAttribute` — and a group that has one is held to it
//!    in each of the four buckets the limit applies to separately, so a rule past it is
//!    refused where the same rule on a group without one is not;
//! 2. the update is asynchronous: the call answers `maxRulesUpdate` with the status
//!    `modify-in-progress`, the limit in force stays the old one until the update's own
//!    instant has passed, and the group then reports `modify-complete` — whether or not
//!    anybody called again. An update the group's own rules do not admit lands on
//!    `modify-failed` with the reason instead, and changes nothing;
//! 3. `ResetSecurityGroupAttribute` removes the limit the same way, putting the group back
//!    under the account quota;
//! 4. while one update is in flight a second is refused with `IncorrectState`, and the
//!    refusals of a value outside the published bounds, of a value the group already has, of
//!    a request naming no attribute, of a group id that resolves to nothing and of a dry run
//!    each leave the group exactly as it was.
//!
//! Every table row is a distinct input along what the rule generalises over — the limit's
//! value, whether a group has one at all, which call set it, how many rules the group holds
//! and in which direction — so the one value a recording happens to carry is one row among
//! many rather than the specification.

use std::time::Duration;

use service_com_amazonaws_ec2_amazonec2::state::{
    DRY_RUN_OPERATION, INVALID_GROUP_ID_MALFORMED, INVALID_GROUP_NOT_FOUND, INCORRECT_STATE,
    INVALID_PARAMETER_COMBINATION, INVALID_PARAMETER_VALUE, MAX_RULES_UPDATE_COMPLETE,
    MAX_RULES_UPDATE_FAILED, MAX_RULES_UPDATE_INTERFACE_QUOTA_MESSAGE,
    MAX_RULES_UPDATE_IN_PROGRESS, MAX_RULES_UPDATE_RULE_COUNT_MESSAGE,
    MAX_SECURITY_GROUP_RULES_PER_DIRECTION,
    MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE, MIN_SECURITY_GROUP_MAX_RULES,
    MISSING_PARAMETER, RULES_PER_SECURITY_GROUP_LIMIT_EXCEEDED, SECURITY_GROUP_ATTRIBUTE_MAX_RULES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// Long enough past the span the clock owes a `MaxRules` update that it is certainly overdue:
/// the deadline the polls below give up at. Generous, because what is under test is the state
/// the update reaches rather than how fast it reaches it.
fn settle_deadline() -> Duration {
    Duration::from_secs(60)
}

/// How long a poll below waits between two reads of a group.
fn poll_interval() -> Duration {
    Duration::from_millis(25)
}

/// The emulator the tests drive; the store is reached only over the wire here.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One security group's `MaxRules` and the update it last reported, as a response carries
/// them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Reported {
    /// `<maxRules>`: the limit in force, absent where the group has none of its own.
    max_rules: Option<String>,
    /// `<maxRulesUpdate><status>`.
    status: Option<String>,
    /// `<maxRulesUpdate><value>`.
    value: Option<String>,
    /// `<maxRulesUpdate><message>`.
    message: Option<String>,
}

/// The `MaxRules` members of the one group `node` describes.
fn reported_of(node: roxmltree::Node<'_, '_>) -> Reported {
    let update = child(node, "maxRulesUpdate");
    Reported {
        max_rules: child_text(node, "maxRules"),
        status: update.and_then(|update| child_text(update, "status")),
        value: update.and_then(|update| child_text(update, "value")),
        message: update.and_then(|update| child_text(update, "message")),
    }
}

/// Create one security group, with `max_rules` when the case names one and `extra` form
/// fields beside it, and answer its `GroupId` beside the body the create answered.
async fn create_with(
    case: &str,
    router: &MultiServiceRouter,
    group_name: &str,
    max_rules: Option<i32>,
    extra: &[Param],
) -> (String, String) {
    let mut params: Vec<Param> = vec![
        param("GroupName", group_name),
        param("GroupDescription", "a group under test"),
    ];
    if let Some(max_rules) = max_rules {
        params.push(param("MaxRules", &max_rules.to_string()));
    }
    params.extend_from_slice(extra);
    let (status, body) = call(router, REGION, "CreateSecurityGroup", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateSecurityGroup, got {status} with body \
         {body}"
    );
    let parsed = document(case, &body);
    let group_id = child_text(parsed.root_element(), "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: no <groupId> in {body}"));
    (group_id, body)
}

/// Create one security group in the account's default VPC of [`REGION`].
async fn create(
    case: &str,
    router: &MultiServiceRouter,
    group_name: &str,
    max_rules: Option<i32>,
) -> (String, String) {
    create_with(case, router, group_name, max_rules, &[]).await
}

/// What `DescribeSecurityGroups` reports for `group_id`.
async fn described(case: &str, router: &MultiServiceRouter, group_id: &str) -> Reported {
    let (status, body) = call(
        router,
        REGION,
        "DescribeSecurityGroups",
        &[param("GroupId.1", group_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeSecurityGroups for {group_id}, got \
         {status} with body {body}"
    );
    let parsed = document(case, &body);
    let items = set_items(parsed.root_element(), "securityGroupInfo");
    let group = items
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: no described group in {body}"));
    reported_of(*group)
}

/// Wait until the update in flight on `group_id` has settled — the state the clock owes it —
/// and answer what the group then reports.
///
/// Polls for that STATE rather than sleeping the span the clock owes it, so a loaded machine
/// looks again instead of reading too early.
async fn settled(case: &str, router: &MultiServiceRouter, group_id: &str) -> Reported {
    let deadline = tokio::time::Instant::now() + settle_deadline();
    loop {
        let reported = described(case, router, group_id).await;
        if reported.status.as_deref() != Some(MAX_RULES_UPDATE_IN_PROGRESS) {
            return reported;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the update on {group_id} must settle, last read {reported:?}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// One `ModifySecurityGroupAttribute` call carrying `params`.
async fn modify(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    call(router, REGION, "ModifySecurityGroupAttribute", params).await
}

/// `ModifySecurityGroupAttribute` asking `group_id` for the limit `max_rules`.
async fn modify_to(
    router: &MultiServiceRouter,
    group_id: &str,
    max_rules: i32,
) -> (u16, String) {
    modify(
        router,
        &[
            param("GroupId", group_id),
            param("MaxRules", &max_rules.to_string()),
        ],
    )
    .await
}

/// One `ResetSecurityGroupAttribute` call carrying `params`.
async fn reset(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    call(router, REGION, "ResetSecurityGroupAttribute", params).await
}

/// `ResetSecurityGroupAttribute` asking `group_id` for the one attribute it resets.
async fn reset_max_rules(router: &MultiServiceRouter, group_id: &str) -> (u16, String) {
    reset(
        router,
        &[
            param("GroupId", group_id),
            param("Attribute", SECURITY_GROUP_ATTRIBUTE_MAX_RULES),
        ],
    )
    .await
}

/// The `maxRulesUpdate` a modify or a reset answered.
fn answered_update(case: &str, body: &str) -> Reported {
    let parsed = document(case, body);
    let root = parsed.root_element();
    let update = child(root, "maxRulesUpdate")
        .unwrap_or_else(|| panic!("case {case:?}: no <maxRulesUpdate> in {body}"));
    Reported {
        max_rules: None,
        status: child_text(update, "status"),
        value: child_text(update, "value"),
        message: child_text(update, "message"),
    }
}

/// Distinct IPv4 host addresses, as CIDR blocks: one inbound rule each.
fn host_blocks(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("10.{}.{}.1/32", index / 250, index % 250))
        .collect()
}

/// Authorize `blocks` as inbound TCP rules on `group_id`, in ONE call: one rule per block,
/// "a separate rule is created for each value" (Amazon VPC User Guide).
async fn authorize_ingress(
    router: &MultiServiceRouter,
    group_id: &str,
    blocks: &[String],
) -> (u16, String) {
    let mut params: Vec<Param> = vec![
        param("GroupId", group_id),
        param("IpPermissions.1.IpProtocol", "tcp"),
        param("IpPermissions.1.FromPort", "443"),
        param("IpPermissions.1.ToPort", "443"),
    ];
    for (index, block) in blocks.iter().enumerate() {
        params.push(param(
            &format!("IpPermissions.1.IpRanges.{}.CidrIp", index + 1),
            block,
        ));
    }
    call(router, REGION, "AuthorizeSecurityGroupIngress", &params).await
}

/// Authorize `count` inbound rules on `group_id`, requiring success.
async fn authorize_ok(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
    blocks: &[String],
) {
    let (status, body) = authorize_ingress(router, group_id, blocks).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 authorizing {count} inbound rules on {group_id}, \
         got {status} with body {body}",
        count = blocks.len()
    );
}

/// A create that names `MaxRules` puts the limit in force at once and records the update that
/// setting it counts as; a create that names none leaves the group with neither.
#[tokio::test]
async fn a_create_reports_the_limit_it_was_given_and_the_update_it_counts_as() {
    let router = emulator();
    // (case, the MaxRules the create names) — none at all, the published floor, a value in
    // between and the published ceiling.
    let rows: [(&str, Option<i32>); 4] = [
        ("no limit of its own", None),
        ("the published floor", Some(MIN_SECURITY_GROUP_MAX_RULES)),
        ("a limit between the bounds", Some(7)),
        (
            "the published ceiling",
            Some(MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE),
        ),
    ];
    for (index, (case, max_rules)) in rows.iter().enumerate() {
        let (group_id, created) =
            create(case, &router, &format!("max-rules-create-{index}"), *max_rules).await;
        let expected = max_rules.map(|value| value.to_string());

        // The create answers the limit the group now carries, and nothing where it has none.
        let answered = child_text(document(case, &created).root_element(), "maxRules");
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the create to answer the maxRules {expected:?}, got \
             {answered:?} in {created}"
        );

        // The group reports it too — "to find the current value, check maxRules" — with the
        // update that setting it counts as still in flight, and with NO update at all where
        // the create named no limit.
        let reported = described(case, &router, &group_id).await;
        assert_eq!(
            reported.max_rules, expected,
            "case {case:?}: expected the described group to report the maxRules {expected:?}, \
             got {reported:?}"
        );
        let expected_status = max_rules.map(|_| MAX_RULES_UPDATE_IN_PROGRESS.to_string());
        assert_eq!(
            reported.status, expected_status,
            "case {case:?}: expected the update status {expected_status:?}, got {reported:?}"
        );
        // "This value isn't present … if you set MaxRules when you created the security
        // group" (`MaxRulesUpdate$Value`).
        assert_eq!(
            reported.value, None,
            "case {case:?}: a create's update reports no requested value, got {reported:?}"
        );

        // Once the clock has passed the update's instant it reports itself complete, and the
        // limit is unchanged — the create put it in force.
        let after = settled(case, &router, &group_id).await;
        let expected_after = max_rules.map(|_| MAX_RULES_UPDATE_COMPLETE.to_string());
        assert_eq!(
            (after.max_rules.clone(), after.status.clone()),
            (expected.clone(), expected_after.clone()),
            "case {case:?}: expected the settled group to report ({expected:?}, \
             {expected_after:?}), got {after:?}"
        );
    }
}

/// The limit a group's rules are weighed against IS its own `MaxRules`, in place of the
/// account quota — so the rule past it is refused on a group that has one and taken on a
/// group that has not.
#[tokio::test]
async fn the_limit_a_rule_is_weighed_against_is_the_groups_own_max_rules() {
    let router = emulator();
    // (case, the group's own MaxRules, how many inbound rules must fit)
    let rows: [(&str, Option<i32>, usize); 4] = [
        ("a limit of one rule", Some(1), 1),
        ("a limit of three rules", Some(3), 3),
        (
            "a limit above the account quota",
            Some(MAX_SECURITY_GROUP_RULES_PER_DIRECTION as i32 + 5),
            MAX_SECURITY_GROUP_RULES_PER_DIRECTION + 5,
        ),
        (
            "no limit of its own: the account quota",
            None,
            MAX_SECURITY_GROUP_RULES_PER_DIRECTION,
        ),
    ];
    for (index, (case, max_rules, fits)) in rows.iter().enumerate() {
        let (group_id, _) = create(
            case,
            &router,
            &format!("max-rules-limit-{index}"),
            *max_rules,
        )
        .await;

        // Exactly the limit fits …
        authorize_ok(case, &router, &group_id, &host_blocks(*fits)).await;

        // … and the next rule does not: a bucket past its limit is EC2's quota refusal.
        let one_more = host_blocks(fits + 1);
        let (status, body) =
            authorize_ingress(&router, &group_id, &one_more[*fits..]).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, RULES_PER_SECURITY_GROUP_LIMIT_EXCEEDED),
            "case {case:?}: expected rule {next} to be refused past the limit, got {status} \
             with body {body}",
            next = fits + 1
        );
    }
}

/// A modify is asynchronous: it answers `modify-in-progress` with the value it asked for, the
/// limit in force stays the old one until the update settles, and the new limit is what the
/// group's rules are then weighed against.
#[tokio::test]
async fn a_modify_takes_effect_when_its_update_settles() {
    let router = emulator();
    // (case, the limit the group starts with, the limit the modify asks for)
    let rows: [(&str, Option<i32>, i32); 3] = [
        ("from the account quota to a limit of its own", None, 4),
        ("from one limit up to another", Some(2), 9),
        ("from one limit down to another", Some(9), 2),
    ];
    for (index, (case, from, to)) in rows.iter().enumerate() {
        let (group_id, _) = create(
            case,
            &router,
            &format!("max-rules-modify-{index}"),
            *from,
        )
        .await;
        // A create that set a limit counts as an update of its own, so it is settled before
        // this one asks for another.
        settled(case, &router, &group_id).await;

        let (status, body) = modify_to(&router, &group_id, *to).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ModifySecurityGroupAttribute, got {status} \
             with body {body}"
        );
        let answered = answered_update(case, &body);
        assert_eq!(
            (answered.status.as_deref(), answered.value.as_deref()),
            (Some(MAX_RULES_UPDATE_IN_PROGRESS), Some(to.to_string()).as_deref()),
            "case {case:?}: expected the modify to answer the requested value in progress, \
             got {answered:?} in {body}"
        );
        assert_eq!(
            child_text(document(case, &body).root_element(), "groupId").as_deref(),
            Some(group_id.as_str()),
            "case {case:?}: expected the modify to answer the group it modified, got {body}"
        );

        // Once the update has settled the group reports the new limit, and that limit is what
        // its rules are weighed against: the value fits and one more does not.
        let after = settled(case, &router, &group_id).await;
        assert_eq!(
            (after.max_rules.as_deref(), after.status.as_deref()),
            (
                Some(to.to_string()).as_deref(),
                Some(MAX_RULES_UPDATE_COMPLETE)
            ),
            "case {case:?}: expected the settled group to report the new limit as complete, \
             got {after:?}"
        );
        let fits = usize::try_from(*to).expect("the case's limit is positive");
        authorize_ok(case, &router, &group_id, &host_blocks(fits)).await;
        let one_more = host_blocks(fits + 1);
        let (status, body) = authorize_ingress(&router, &group_id, &one_more[fits..]).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, RULES_PER_SECURITY_GROUP_LIMIT_EXCEEDED),
            "case {case:?}: expected the rule past the new limit to be refused, got {status} \
             with body {body}"
        );
    }
}

/// A reset removes the group's own limit and puts it back under the account quota, reporting
/// the removal as an update of its own.
#[tokio::test]
async fn a_reset_puts_the_group_back_under_the_account_quota() {
    let router = emulator();
    // (case, the limit the group starts with) — each below the account quota, so the reset
    // WIDENS what the group may hold.
    let rows: [(&str, i32); 2] = [("a limit of one rule", 1), ("a limit of three rules", 3)];
    for (index, (case, from)) in rows.iter().enumerate() {
        let (group_id, _) = create(
            case,
            &router,
            &format!("max-rules-reset-{index}"),
            Some(*from),
        )
        .await;
        settled(case, &router, &group_id).await;

        // The limit is in force before the reset: the rule past it is refused.
        let held = usize::try_from(*from).expect("the case's limit is positive");
        authorize_ok(case, &router, &group_id, &host_blocks(held)).await;
        let past = host_blocks(held + 1);
        let (status, body) = authorize_ingress(&router, &group_id, &past[held..]).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, RULES_PER_SECURITY_GROUP_LIMIT_EXCEEDED),
            "case {case:?}: expected the rule past the limit to be refused before the reset, \
             got {status} with body {body}"
        );

        let (status, body) = reset_max_rules(&router, &group_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ResetSecurityGroupAttribute, got {status} \
             with body {body}"
        );
        let answered = answered_update(case, &body);
        assert_eq!(
            (answered.status.as_deref(), answered.value.as_deref()),
            (Some(MAX_RULES_UPDATE_IN_PROGRESS), None),
            "case {case:?}: expected the reset to answer an update in progress carrying no \
             requested value, got {answered:?} in {body}"
        );

        // Once it has settled the group carries no limit of its own, and the rule the old
        // limit refused is taken.
        let after = settled(case, &router, &group_id).await;
        assert_eq!(
            (after.max_rules.as_deref(), after.status.as_deref()),
            (None, Some(MAX_RULES_UPDATE_COMPLETE)),
            "case {case:?}: expected the settled group to report no maxRules and a complete \
             update, got {after:?}"
        );
        authorize_ok(case, &router, &group_id, &past[held..]).await;
    }
}

/// An update the group's own rules do not admit lands on `modify-failed` with the reason, and
/// changes neither the limit in force nor what the group may hold.
#[tokio::test]
async fn an_update_the_groups_rules_do_not_admit_fails() {
    let router = emulator();
    let case = "a limit below the rules the group holds";
    let (group_id, _) = create(case, &router, "max-rules-failing-modify", None).await;
    authorize_ok(case, &router, &group_id, &host_blocks(3)).await;

    let (status, body) = modify_to(&router, &group_id, 2).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ModifySecurityGroupAttribute, got {status} \
         with body {body}"
    );
    let after = settled(case, &router, &group_id).await;
    assert_eq!(
        (
            after.status.as_deref(),
            after.message.as_deref(),
            after.max_rules.as_deref()
        ),
        (
            Some(MAX_RULES_UPDATE_FAILED),
            Some(MAX_RULES_UPDATE_RULE_COUNT_MESSAGE),
            None
        ),
        "case {case:?}: expected the update to fail with its reason and leave the limit \
         alone, got {after:?}"
    );

    // The same rule for a RESET: a group whose own limit is above the account quota, holding
    // more rules than that quota admits, cannot be put back under it.
    let case = "a reset below the rules the group holds";
    let above_quota = MAX_SECURITY_GROUP_RULES_PER_DIRECTION + 4;
    let (group_id, _) = create(
        case,
        &router,
        "max-rules-failing-reset",
        Some(above_quota as i32),
    )
    .await;
    settled(case, &router, &group_id).await;
    authorize_ok(case, &router, &group_id, &host_blocks(above_quota)).await;

    let (status, body) = reset_max_rules(&router, &group_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ResetSecurityGroupAttribute, got {status} with \
         body {body}"
    );
    let after = settled(case, &router, &group_id).await;
    assert_eq!(
        (
            after.status.as_deref(),
            after.message.as_deref(),
            after.max_rules.as_deref()
        ),
        (
            Some(MAX_RULES_UPDATE_FAILED),
            Some(MAX_RULES_UPDATE_RULE_COUNT_MESSAGE),
            Some(above_quota.to_string()).as_deref()
        ),
        "case {case:?}: expected the reset to fail with its reason and leave the limit alone, \
         got {after:?}"
    );
}

/// One group settles one update at a time: while an update is in flight, every call that
/// would start another is refused for the STATE the group is in, and the update in flight is
/// untouched.
#[tokio::test]
async fn a_second_update_while_one_is_in_flight_is_refused() {
    let router = emulator();
    let case = "a modify while a modify is in flight";
    let (group_id, _) = create(case, &router, "max-rules-in-flight", None).await;

    let (status, _) = modify_to(&router, &group_id, 5).await;
    assert_eq!(status, 200, "case {case:?}: the first modify must be taken");

    // The window the refusal lives in is the update's own span, which the store records
    // rather than sleeps for, so these two calls are made with nothing in between.
    for (case, answered) in [
        (case, modify_to(&router, &group_id, 6).await),
        (
            "a reset while a modify is in flight",
            reset_max_rules(&router, &group_id).await,
        ),
    ] {
        let (status, body) = answered;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INCORRECT_STATE),
            "case {case:?}: expected the second update to be refused for the group's state, \
             got {status} with body {body}"
        );
    }

    // The update in flight is the one that settles: the refusals neither replaced nor
    // consumed it.
    let after = settled(case, &router, &group_id).await;
    assert_eq!(
        (after.max_rules.as_deref(), after.status.as_deref()),
        (Some("5"), Some(MAX_RULES_UPDATE_COMPLETE)),
        "case {case:?}: expected the first modify's value to be the one in force, got {after:?}"
    );

    // And once it has settled, the next update is taken.
    let (status, body) = modify_to(&router, &group_id, 6).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a settled group takes the next update, got {status} with body {body}"
    );
}

/// The refusals: every one of them answers EC2's code for its cause and leaves the group as
/// it was.
#[tokio::test]
async fn the_refusals_leave_the_group_as_it_was() {
    let router = emulator();
    let case = "the refusal table";
    let (group_id, _) = create(case, &router, "max-rules-refusals", Some(5)).await;
    let before = settled(case, &router, &group_id).await;

    // (case, the call's parameters, the EC2 code, the HTTP status)
    let rows: Vec<(&str, Vec<Param>, &str, u16)> = vec![
        (
            "no attribute to modify at all",
            vec![param("GroupId", &group_id)],
            INVALID_PARAMETER_COMBINATION,
            400,
        ),
        (
            "no group id at all",
            vec![param("GroupId", ""), param("MaxRules", "6")],
            MISSING_PARAMETER,
            400,
        ),
        (
            "a value below the published floor",
            vec![param("GroupId", &group_id), param("MaxRules", "0")],
            INVALID_PARAMETER_VALUE,
            400,
        ),
        (
            "a negative value",
            vec![param("GroupId", &group_id), param("MaxRules", "-1")],
            INVALID_PARAMETER_VALUE,
            400,
        ),
        (
            "a value above the published ceiling",
            vec![
                param("GroupId", &group_id),
                param(
                    "MaxRules",
                    &(MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE + 1).to_string(),
                ),
            ],
            INVALID_PARAMETER_VALUE,
            400,
        ),
        (
            "the value the group already has",
            vec![param("GroupId", &group_id), param("MaxRules", "5")],
            INVALID_PARAMETER_VALUE,
            400,
        ),
        (
            "a group id of no such group",
            vec![
                param("GroupId", "sg-0123456789abcdef0"),
                param("MaxRules", "6"),
            ],
            INVALID_GROUP_NOT_FOUND,
            400,
        ),
        (
            "a value that is no group id at all",
            vec![param("GroupId", "not-a-group"), param("MaxRules", "6")],
            INVALID_GROUP_ID_MALFORMED,
            400,
        ),
        (
            "a request that would have succeeded, dry run",
            vec![
                param("GroupId", &group_id),
                param("MaxRules", "6"),
                param("DryRun", "true"),
            ],
            DRY_RUN_OPERATION,
            412,
        ),
    ];
    for (row, params, code, expected_status) in &rows {
        let (status, body) = modify(&router, params).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (*expected_status, *code),
            "case {row:?}: expected HTTP {expected_status} {code}, got {status} with body \
             {body}"
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {row:?}: the refusal must state what is wrong, got {body}"
        );
    }

    // The reset's own refusals, on the same group.
    let reset_rows: Vec<(&str, Vec<Param>, &str, u16)> = vec![
        (
            "a reset naming no attribute at all",
            vec![param("GroupId", &group_id), param("Attribute", "")],
            INVALID_PARAMETER_VALUE,
            400,
        ),
        (
            "a reset of a group id of no such group",
            vec![
                param("GroupId", "sg-0123456789abcdef0"),
                param("Attribute", SECURITY_GROUP_ATTRIBUTE_MAX_RULES),
            ],
            INVALID_GROUP_NOT_FOUND,
            400,
        ),
        (
            "a reset that would have succeeded, dry run",
            vec![
                param("GroupId", &group_id),
                param("Attribute", SECURITY_GROUP_ATTRIBUTE_MAX_RULES),
                param("DryRun", "true"),
            ],
            DRY_RUN_OPERATION,
            412,
        ),
    ];
    for (row, params, code, expected_status) in &reset_rows {
        let (status, body) = reset(&router, params).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (*expected_status, *code),
            "case {row:?}: expected HTTP {expected_status} {code}, got {status} with body \
             {body}"
        );
    }

    // An attribute outside the modelled catalog is refused too, whichever side of dispatch
    // reads it: the boundary holds the member to the catalog and the handler answers EC2's own
    // per-parameter refusal for one it cannot act on — one code and one wording either way.
    let (status, body) = reset(
        &router,
        &[
            param("GroupId", &group_id),
            param("Attribute", "maxRule"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case {case:?}: an attribute outside the catalog must be refused for the VALUE, got \
         {status} with body {body}"
    );

    // Nothing above changed the group: the limit and the update it reports are what they were.
    let after = described(case, &router, &group_id).await;
    assert_eq!(
        after, before,
        "case {case:?}: no refusal may change the group, it reported {before:?} before and \
         {after:?} after"
    );
}

/// The OTHER documented cause of a failed update: an interface that uses the group would be
/// left able to grant more rules than one network interface's quota admits.
#[tokio::test]
async fn an_update_a_network_interfaces_quota_does_not_admit_fails() {
    let router = emulator();
    let case = "two groups on one interface, together past the interface quota";

    // A network of this suite's own, so the interface below is built from resources this test
    // created rather than from whatever the account's default network holds.
    let created = call(&router, REGION, "CreateVpc", &[param("CidrBlock", "10.80.0.0/16")]).await;
    assert_eq!(
        created.0, 200,
        "case {case:?}: expected HTTP 200 from CreateVpc, got {} with body {}",
        created.0, created.1
    );
    let vpc_id = element(&created.1, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: no <vpcId> in {}", created.1));
    let created = call(
        &router,
        REGION,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.80.1.0/24")],
    )
    .await;
    assert_eq!(
        created.0, 200,
        "case {case:?}: expected HTTP 200 from CreateSubnet, got {} with body {}",
        created.0, created.1
    );
    let subnet_id = element(&created.1, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: no <subnetId> in {}", created.1));
    let in_vpc = [param("VpcId", &vpc_id)];

    // (case, how many groups the interface carries, the status the modify to the ceiling
    // settles on) — one group alone may be given the whole interface quota, two may not.
    let rows: [(&str, usize, &str); 2] = [
        ("one group alone", 1, MAX_RULES_UPDATE_COMPLETE),
        ("two groups together", 2, MAX_RULES_UPDATE_FAILED),
    ];
    for (index, (row, carried, expected)) in rows.iter().enumerate() {
        let mut groups: Vec<String> = Vec::new();
        for position in 0..*carried {
            let (group_id, _) = create_with(
                row,
                &router,
                &format!("max-rules-interface-{index}-{position}"),
                None,
                &in_vpc,
            )
            .await;
            groups.push(group_id);
        }
        let mut params: Vec<Param> = vec![param("SubnetId", &subnet_id)];
        for (position, group_id) in groups.iter().enumerate() {
            params.push(param(
                &format!("SecurityGroupId.{}", position + 1),
                group_id,
            ));
        }
        let (status, body) = call(&router, REGION, "CreateNetworkInterface", &params).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected HTTP 200 from CreateNetworkInterface, got {status} with \
             body {body}"
        );

        // The interface's groups may grant at most the interface quota between them, so
        // giving ONE of them that whole quota holds only while it is the only group.
        let target = groups
            .first()
            .unwrap_or_else(|| panic!("case {row:?}: the interface carries a group"));
        let (status, body) =
            modify_to(&router, target, MAX_SECURITY_GROUP_RULES_PER_NETWORK_INTERFACE).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected HTTP 200 from ModifySecurityGroupAttribute, got {status} \
             with body {body}"
        );
        let after = settled(row, &router, target).await;
        assert_eq!(
            after.status.as_deref(),
            Some(*expected),
            "case {row:?}: expected the update to settle on {expected:?}, got {after:?}"
        );
        let expected_message = (*expected == MAX_RULES_UPDATE_FAILED)
            .then_some(MAX_RULES_UPDATE_INTERFACE_QUOTA_MESSAGE);
        assert_eq!(
            after.message.as_deref(),
            expected_message,
            "case {row:?}: expected the reason {expected_message:?}, got {after:?}"
        );
    }
}
