// SPDX-License-Identifier: CC0-1.0

//! The refusals X-Ray words from its OWN sentences on the group, insight and
//! graph reads — end to end over the wire (the shared harness in
//! [`super::xray_wire`]).
//!
//! Four rules, each stated as the service states it rather than as this emulator
//! would put it:
//!
//! * a group whose `InsightsConfiguration` asks for notifications while insights
//!   are not enabled is refused `InvalidRequestException` (400) with one fixed
//!   sentence ([`NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE`]) — by `CreateGroup`
//!   and by `UpdateGroup`, so a group can be created in no state an update
//!   refuses;
//! * `GetInsightSummaries` reports insights over the last
//!   [`MAX_INSIGHT_LOOKBACK_DAYS`] days — "the start time can't be more than 30
//!   days old" (`smithy_query(query="shape",
//!   shape="GetInsightSummariesRequest")`) — so a window beginning further back
//!   is REFUSED (400) with the service's fixed sentence rather than answered with
//!   an empty listing, which a caller could not tell from a window holding no
//!   insight;
//! * `GetInsightSummaries` names the group a selector failed to resolve: the
//!   fixed text plus the group name the request carried, by `GroupName` and by
//!   the name a `GroupARN` carries, so a caller that addressed the group by ARN
//!   learns which group was not found;
//! * a request omitting SEVERAL `@required` members is refused with one clause
//!   per omitted member, counted and joined as AWS's validation envelope states
//!   them, and not with the one clause a read that stopped at the first absence
//!   can carry.
//!
//! The rows differ along what each rule generalises over: which operation and
//! which `InsightsEnabled` spelling for the first; how far back the window
//! begins and how wide it is for the second; which selector names the group and
//! whether the group never existed or was deleted for the third; and WHICH
//! required members a request omits, and how many, for the fourth.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::{
    insight_lookback_message, named_group_not_found_message, MAX_INSIGHT_LOOKBACK_DAYS,
    NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
};

use crate::xray_wire::{Answer, Xray};

/// Now, in the epoch seconds every timestamp on this wire travels as.
fn now() -> f64 {
    service_com_amazonaws_xray_awsxray::state::now_epoch_seconds()
}

/// A day in seconds, which is how far back a window's bounds are counted here.
const DAY: f64 = 86_400.0;

/// Assert one refusal: 400 `InvalidRequestException` carrying exactly `expected`.
fn assert_refused(case: &str, expected: &str, refused: &Answer) {
    assert_eq!(
        (
            refused.status,
            refused.error_type.as_deref(),
            refused.message()
        ),
        (400, Some("InvalidRequestException"), Some(expected)),
        "case {case:?}: expected 400 InvalidRequestException {expected:?}, got {refused:?}"
    );
}

/// `GetInsightSummaries` over `[start, end]`, with `selector`'s members added.
async fn summaries(xray: &Xray, start: f64, end: f64, selector: &Value) -> Answer {
    let mut body = json!({"StartTime": start, "EndTime": end});
    if let Some(members) = selector.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    xray.call("/InsightSummaries", &body).await
}

// =============================================================================
// 1. Notifications without insights, from both operations that write a group
// =============================================================================

#[tokio::test]
async fn notifications_without_insights_is_refused_with_one_fixed_sentence() {
    // Rows differ in how `InsightsEnabled` says "not enabled": explicitly false,
    // and absent from the configuration altogether.
    let rows: Vec<(&str, Value)> = vec![
        (
            "InsightsEnabled false",
            json!({"InsightsEnabled": false, "NotificationsEnabled": true}),
        ),
        (
            "InsightsEnabled absent",
            json!({"NotificationsEnabled": true}),
        ),
    ];

    for (index, (case, configuration)) in rows.iter().enumerate() {
        let xray = Xray::new();

        let created = xray
            .call(
                "/CreateGroup",
                &json!({
                    "GroupName": format!("notif{index}"),
                    "FilterExpression": "ok",
                    "InsightsConfiguration": configuration.clone(),
                }),
            )
            .await;
        assert_refused(
            &format!("CreateGroup with {case}"),
            NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
            &created,
        );

        // The same state is refused on the way IN to an existing group: a group
        // that was created without the configuration cannot be updated into it.
        let existing = format!("notifupd{index}");
        let made = xray
            .call(
                "/CreateGroup",
                &json!({"GroupName": &existing, "FilterExpression": "ok"}),
            )
            .await;
        assert_eq!(
            made.status, 200,
            "case {case:?}: the group to update must be created, got {made:?}"
        );
        let updated = xray
            .call(
                "/UpdateGroup",
                &json!({
                    "GroupName": &existing,
                    "InsightsConfiguration": configuration.clone(),
                }),
            )
            .await;
        assert_refused(
            &format!("UpdateGroup with {case}"),
            NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
            &updated,
        );
    }

    // The positive control: notifications ON a group whose insights are enabled
    // is the accepted state, so the rows above refuse the combination and not
    // the member.
    let xray = Xray::new();
    let accepted = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "notif-ok",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true, "NotificationsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "notifications on an insights-enabled group must be accepted, got {accepted:?}"
    );
}

// =============================================================================
// 2. The insight lookback horizon
// =============================================================================

#[tokio::test]
async fn an_insight_window_beginning_past_the_lookback_horizon_is_refused() {
    let xray = Xray::new();
    let created = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "watched",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the insights-enabled group must be created, got {created:?}"
    );

    #[allow(clippy::cast_precision_loss)]
    let horizon = f64::from(MAX_INSIGHT_LOOKBACK_DAYS) * DAY;

    // Rows differ in how far back the window begins — one day past the horizon,
    // a month past it, a year past it — and in how wide it is.
    let refused_windows: Vec<(&str, f64, f64)> = vec![
        ("a day past the horizon", horizon + DAY, 3_600.0),
        ("a window one second past the horizon", horizon + 1.0, 60.0),
        ("a month past the horizon", horizon + 30.0 * DAY, DAY),
        ("a year past the horizon, a wide window", horizon + 365.0 * DAY, DAY),
    ];
    for (case, begins_ago, width) in refused_windows {
        let start = now() - begins_ago;
        let refused = summaries(&xray, start, start + width, &json!({"GroupName": "watched"})).await;
        assert_refused(case, &insight_lookback_message(), &refused);
        assert!(
            refused.get("InsightSummaries").is_null(),
            "case {case:?}: a refused window must carry no listing, got {refused:?}"
        );
    }

    // And a window INSIDE the horizon is answered — empty, because nothing in
    // the X-Ray API creates an insight, which is what a fresh account reports.
    let answered_windows: Vec<(&str, f64, f64)> = vec![
        ("a day inside the horizon", horizon - DAY, 3_600.0),
        ("one second inside the horizon", horizon - 1.0, 60.0),
        ("the last hour", 3_600.0, 3_600.0),
    ];
    for (case, begins_ago, width) in answered_windows {
        let start = now() - begins_ago;
        let answered =
            summaries(&xray, start, start + width, &json!({"GroupName": "watched"})).await;
        let listed = answered.get("InsightSummaries").as_array().map(Vec::len);
        assert_eq!(
            (answered.status, listed),
            (200, Some(0)),
            "case {case:?}: a window inside the horizon must be answered, got {answered:?}"
        );
    }
}

// =============================================================================
// 3. The group an insight read could not resolve is NAMED
// =============================================================================

#[tokio::test]
async fn the_insight_read_names_the_group_it_could_not_resolve() {
    let xray = Xray::new();
    let created = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "insightful",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the group must be created, got {created:?}"
    );
    let arn = created
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGroup must answer a GroupARN, got {created:?}"))
        .to_string();

    // While it exists, both selectors resolve it.
    for (case, selector) in [
        ("by name", json!({"GroupName": "insightful"})),
        ("by ARN", json!({"GroupARN": arn.clone()})),
    ] {
        let answered = summaries(&xray, now() - 3_600.0, now(), &selector).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: an existing group must be resolved, got {answered:?}"
        );
    }

    let deleted = xray
        .call("/DeleteGroup", &json!({"GroupName": "insightful"}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "the group must be deleted, got {deleted:?}"
    );

    // Rows differ in which selector names the group and in whether the group was
    // deleted or never existed at all — the refusal names the group either way.
    let rows: Vec<(&str, Value, &str)> = vec![
        ("the deleted group by name", json!({"GroupName": "insightful"}), "insightful"),
        ("the deleted group by ARN", json!({"GroupARN": arn}), "insightful"),
        (
            "a group that never existed, by name",
            json!({"GroupName": "never-made"}),
            "never-made",
        ),
        (
            "a group that never existed, by ARN",
            json!({
                "GroupARN": "arn:aws:xray:us-east-1:000000000000:group/never-made/0123456789",
            }),
            "never-made",
        ),
    ];

    for (case, selector, named) in rows {
        let refused = summaries(&xray, now() - 3_600.0, now(), &selector).await;
        assert_refused(case, &named_group_not_found_message(named), &refused);
    }
}

// =============================================================================
// 4. Every absent required member is stated, not just the first
// =============================================================================

/// The clause AWS states for one absent required member at `member`.
fn absence_clause(member: &str) -> String {
    format!("Value null at '{member}' failed to satisfy constraint: Member must not be null")
}

/// The whole validation envelope for `clauses`: the count, the inflected word,
/// and the clauses joined as AWS joins them.
fn validation_message(clauses: &[String]) -> String {
    let plural = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {plural} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

#[tokio::test]
async fn a_request_omitting_several_required_members_states_a_clause_for_each() {
    let xray = Xray::new();

    // Rows differ in WHICH required members the request omits and how many: both
    // bounds of a window, each of them alone, and a required member of another
    // operation's input beside them — so the rule is about absence rather than
    // about one operation's window.
    let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
        (
            "GetServiceGraph with neither bound",
            "/ServiceGraph",
            json!({}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetServiceGraph without StartTime",
            "/ServiceGraph",
            json!({"EndTime": now()}),
            vec!["startTime"],
        ),
        (
            "GetServiceGraph without EndTime",
            "/ServiceGraph",
            json!({"StartTime": now() - 3_600.0}),
            vec!["endTime"],
        ),
        (
            "GetServiceGraph with neither bound, naming a group",
            "/ServiceGraph",
            json!({"GroupName": "Default"}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetTimeSeriesServiceStatistics with neither bound",
            "/TimeSeriesServiceStatistics",
            json!({}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetInsightSummaries with neither bound",
            "/InsightSummaries",
            json!({"GroupName": "Default"}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetInsightImpactGraph with no member at all",
            "/InsightImpactGraph",
            json!({}),
            vec!["insightId", "startTime", "endTime"],
        ),
        (
            "TagResource with neither the resource nor the tags",
            "/TagResource",
            json!({}),
            vec!["resourceARN", "tags"],
        ),
    ];

    for (case, path, body, omitted) in rows {
        let refused = xray.call(path, &body).await;
        let clauses: Vec<String> = omitted.iter().map(|member| absence_clause(member)).collect();
        let expected = validation_message(&clauses);
        assert_eq!(
            (
                refused.status,
                refused.error_type.as_deref(),
                refused.message()
            ),
            (400, Some("ValidationException"), Some(expected.as_str())),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {refused:?}"
        );
    }
}
