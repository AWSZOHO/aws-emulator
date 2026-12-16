// SPDX-License-Identifier: CC0-1.0

//! The Prometheus HTTP API's RULES report, served beneath the endpoint a workspace announces.
//!
//! The rule under test: **the rules a workspace's data plane reports are the rule groups its
//! rule groups namespaces declare** — the groups and rules read out of each namespace's own
//! stored rules file, each reported under the namespace it is declared in (the API's `file`),
//! with the evaluation state the workspace's ruler recorded for it and nothing invented for a
//! rule nothing has evaluated. A client that deploys a namespace and then reads
//! `<prometheusEndpoint>api/v1/rules` is asking exactly that question, and a console, an
//! operator checking a namespace is loaded and an alerting pipeline all read this endpoint.
//!
//! The suites span what the rule generalises over: how many namespaces the workspace holds,
//! how many groups a file declares and how many rules a group does, both kinds of rule
//! (`record` and `alert`), whether a group declares its own evaluation interval, the status a
//! namespace is in (only an ACTIVE namespace holds rules the workspace evaluates), and each of
//! the API's own filter parameters.
//!
//! The request harness is the one `workspace_lifecycle` builds, and the namespace calls are
//! `rule_groups_namespace_lifecycle`'s own.

use std::collections::BTreeMap;

use crate::rule_groups_namespace_lifecycle::{create_body, create_namespace};
use crate::workspace_lifecycle::{text, wait_for_due_transition, Amp, Reply};
use service_com_amazonaws_amp_amazonprometheusservice::state::{
    rules_api::{
        ALERTING_RULE_TYPE, ALERT_STATE_INACTIVE, HEALTH_UNKNOWN, MAX_FILTER_SELECTORS,
        NEVER_EVALUATED, RECORDING_RULE_TYPE,
    },
    PROMETHEUS_API_VERSION,
};

/// The Region every request of this suite is signed for.
const REGION: &str = "eu-west-1";

/// One rules file declaring two groups: a group with its own interval holding two recording
/// rules, and a group holding one alerting rule.
const RULES: &str = concat!(
    "groups:\n",
    "  - name: recording\n",
    "    interval: 1m\n",
    "    rules:\n",
    "      - record: job:up:sum\n",
    "        expr: sum(up)\n",
    "        labels:\n",
    "          team: metrics\n",
    "      - record: job:requests:sum\n",
    "        expr: sum(requests)\n",
    "  - name: alerting\n",
    "    rules:\n",
    "      - alert: Down\n",
    "        expr: up == 0\n",
);

/// A second file, so a row proves the report spans every namespace the workspace holds and
/// names the one each group came from.
const OTHER_RULES: &str = concat!(
    "groups:\n",
    "  - name: capacity\n",
    "    rules:\n",
    "      - record: job:queue:sum\n",
    "        expr: sum(queue_depth)\n",
);

/// `GET <announced endpoint>api/v1/rules`, with `query` appended where a case filters the
/// report.
async fn rules(amp: &Amp, region: &str, workspace_id: &str, query: &str) -> Reply {
    let path = format!("/workspaces/{workspace_id}/{PROMETHEUS_API_VERSION}/rules");
    let uri = if query.is_empty() {
        path
    } else {
        format!("{path}?{query}")
    };
    amp.call("GET", &uri, region, "").await
}

/// The groups one report carries, as `(file, name)` pairs with the rule names of each — what a
/// client reads the document as.
fn reported(answered: &serde_json::Value) -> Vec<(String, String, Vec<String>)> {
    answered["data"]["groups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|group| {
            (
                text(&group["file"]),
                text(&group["name"]),
                group["rules"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|rule| text(&rule["name"]))
                    .collect(),
            )
        })
        .collect()
}

/// A workspace holding `files` as namespaces, each settled ACTIVE, and its id.
async fn workspace_holding(amp: &Amp, files: &[(&str, &str)]) -> String {
    let workspace_id = amp.active_workspace(REGION, "rules-report").await;
    for (name, data) in files {
        let created = create_namespace(
            amp,
            REGION,
            &workspace_id,
            &create_body(name, data.as_bytes(), &[]),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "creating the namespace {name:?} must be accepted, got {created:?}"
        );
    }
    wait_for_due_transition();
    workspace_id
}

/// Every group of every namespace the workspace holds is reported, under the namespace it is
/// declared in, with the rules that namespace's file declares — and a rule nothing has
/// evaluated is reported as not evaluated rather than as healthy.
#[tokio::test]
async fn the_report_carries_every_group_the_workspaces_namespaces_declare() {
    let amp = Amp::new();
    let workspace_id =
        workspace_holding(&amp, &[("alpha", RULES), ("beta", OTHER_RULES)]).await;

    let answered = rules(&amp, REGION, &workspace_id, "").await;
    assert_eq!(
        answered.status, 200,
        "the rules report must answer 200, got {answered:?}"
    );
    assert_eq!(
        text(&answered.body["status"]),
        "success",
        "the report is a success, got {answered:?}"
    );
    assert_eq!(
        reported(&answered.body),
        vec![
            (
                "alpha".to_string(),
                "recording".to_string(),
                vec!["job:up:sum".to_string(), "job:requests:sum".to_string()],
            ),
            (
                "alpha".to_string(),
                "alerting".to_string(),
                vec!["Down".to_string()],
            ),
            (
                "beta".to_string(),
                "capacity".to_string(),
                vec!["job:queue:sum".to_string()],
            ),
        ],
        "every group of every namespace must be reported under its own file, got {answered:?}"
    );

    let groups = answered.body["data"]["groups"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // The interval a group is evaluated on: the one its file declares, in seconds.
    assert_eq!(
        groups[0]["interval"].as_f64(),
        Some(60.0),
        "a group's declared interval must be the one reported, got {answered:?}"
    );
    // A group that declares none is evaluated on the span this emulator applies, which is
    // positive whatever it is.
    assert!(
        groups[1]["interval"].as_f64().unwrap_or_default() > 0.0,
        "a group declaring no interval is still evaluated on one, got {answered:?}"
    );

    // Each rule reports what its own declaration states, and nothing about an evaluation
    // that has not happened: this workspace has no logging configuration, so no ruler has
    // evaluated a rule of it.
    let recording = &groups[0]["rules"][0];
    assert_eq!(
        text(&recording["query"]),
        "sum(up)",
        "a rule reports the expression it evaluates, got {answered:?}"
    );
    assert_eq!(
        text(&recording["type"]),
        RECORDING_RULE_TYPE,
        "a `record` rule is a recording rule, got {answered:?}"
    );
    assert_eq!(
        text(&recording["labels"]["team"]),
        "metrics",
        "a rule reports the labels it states, got {answered:?}"
    );
    let alerting = &groups[1]["rules"][0];
    assert_eq!(
        text(&alerting["type"]),
        ALERTING_RULE_TYPE,
        "an `alert` rule is an alerting rule, got {answered:?}"
    );
    assert_eq!(
        text(&alerting["state"]),
        ALERT_STATE_INACTIVE,
        "an alerting rule nothing evaluated has fired nothing, got {answered:?}"
    );
    assert_eq!(
        alerting["alerts"].as_array().map(Vec::len),
        Some(0),
        "an alerting rule nothing evaluated carries no alerts, got {answered:?}"
    );
    for (case, rule) in [("a recording rule", recording), ("an alerting rule", alerting)] {
        assert_eq!(
            text(&rule["health"]),
            HEALTH_UNKNOWN,
            "case {case:?}: a rule nothing evaluated has no health, got {answered:?}"
        );
        assert_eq!(
            text(&rule["lastEvaluation"]),
            NEVER_EVALUATED,
            "case {case:?}: a rule nothing evaluated was never evaluated, got {answered:?}"
        );
        assert_eq!(
            rule["evaluationTime"].as_f64(),
            Some(0.0),
            "case {case:?}: a rule nothing evaluated spent no time, got {answered:?}"
        );
    }
}

/// One row of the filter table: the case, the query string it filters with, and the
/// `(file, group)` pairs the report must then carry.
type FilterRow = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

/// Each filter parameter the API publishes selects what it names, over one workspace holding
/// two namespaces: the rows differ along which parameter filters, how many values it states,
/// and whether what it names is held at all.
#[tokio::test]
async fn every_published_filter_parameter_selects_the_rules_it_names() {
    let amp = Amp::new();
    let workspace_id =
        workspace_holding(&amp, &[("alpha", RULES), ("beta", OTHER_RULES)]).await;

    let rows: &[FilterRow] = &[
        (
            "no filter at all",
            "",
            &[("alpha", "recording"), ("alpha", "alerting"), ("beta", "capacity")],
        ),
        (
            "one namespace by file",
            "file[]=beta",
            &[("beta", "capacity")],
        ),
        (
            "both namespaces by file",
            "file[]=alpha&file[]=beta",
            &[("alpha", "recording"), ("alpha", "alerting"), ("beta", "capacity")],
        ),
        (
            "a namespace this workspace does not hold",
            "file[]=gamma",
            &[],
        ),
        (
            "one group by name",
            "rule_group[]=alerting",
            &[("alpha", "alerting")],
        ),
        (
            "a group no file declares",
            "rule_group[]=nothing",
            &[],
        ),
        (
            "one rule by name",
            "rule_name[]=job:queue:sum",
            &[("beta", "capacity")],
        ),
        (
            "the alerting rules",
            "type=alert",
            &[("alpha", "alerting")],
        ),
        (
            "the recording rules",
            "type=record",
            &[("alpha", "recording"), ("beta", "capacity")],
        ),
        (
            "a file and a type together",
            "file[]=alpha&type=record",
            &[("alpha", "recording")],
        ),
    ];

    for (case, query, expected) in rows {
        let answered = rules(&amp, REGION, &workspace_id, query).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the rules report must answer 200, got {answered:?}"
        );
        // A group whose every rule the filter left out carries no rule, so what a row names
        // is the groups that still carry one.
        let carried: Vec<(String, String)> = reported(&answered.body)
            .into_iter()
            .filter(|(_, _, rules)| !rules.is_empty())
            .map(|(file, group, _)| (file, group))
            .collect();
        let wanted: Vec<(String, String)> = expected
            .iter()
            .map(|(file, group)| ((*file).to_string(), (*group).to_string()))
            .collect();
        assert_eq!(
            carried, wanted,
            "case {case:?}: expected the groups {wanted:?}, got {answered:?}"
        );
    }
}

/// What the report does NOT carry, and how it refuses what it cannot serve: a namespace that
/// has not settled yet holds no rules the workspace evaluates, a workspace this Region does
/// not hold has no rules at all, and a method the endpoint does not serve is refused in the
/// API's own envelope.
#[tokio::test]
async fn the_report_refuses_what_it_cannot_serve() {
    let amp = Amp::new();
    let workspace_id = amp.active_workspace(REGION, "rules-refusals").await;

    // A namespace is CREATING until the clock owes it ACTIVE, and until then the workspace
    // evaluates none of its rules — so none of them is reported.
    let created = create_namespace(
        &amp,
        REGION,
        &workspace_id,
        &create_body("settling", RULES.as_bytes(), &[]),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "creating the namespace must be accepted, got {created:?}"
    );
    let answered = rules(&amp, REGION, &workspace_id, "").await;
    assert_eq!(
        answered.status, 200,
        "the rules report must answer 200, got {answered:?}"
    );
    assert_eq!(
        reported(&answered.body),
        Vec::new(),
        "a namespace that has not settled holds no rules to report, got {answered:?}"
    );

    // Once it settles, its groups are reported.
    wait_for_due_transition();
    let answered = rules(&amp, REGION, &workspace_id, "").await;
    assert_eq!(
        reported(&answered.body)
            .into_iter()
            .map(|(file, group, _)| (file, group))
            .collect::<Vec<_>>(),
        vec![
            ("settling".to_string(), "recording".to_string()),
            ("settling".to_string(), "alerting".to_string()),
        ],
        "a settled namespace's groups must be reported, got {answered:?}"
    );

    // A workspace this Region does not hold has no endpoint to report rules at.
    let absent = rules(&amp, REGION, "ws-00000000-0000-4000-8000-000000000000", "").await;
    assert_eq!(
        absent.status, 404,
        "a workspace this Region does not hold answers 404, got {absent:?}"
    );
    assert_eq!(
        text(&absent.body["status"]),
        "error",
        "the refusal is the API's own envelope, got {absent:?}"
    );
    assert_eq!(
        text(&absent.body["errorType"]),
        "not_found",
        "the refusal names the class, got {absent:?}"
    );

    // And a method this endpoint does not serve is refused in that same envelope.
    let refused = amp
        .call(
            "DELETE",
            &format!("/workspaces/{workspace_id}/{PROMETHEUS_API_VERSION}/rules"),
            REGION,
            "",
        )
        .await;
    assert_eq!(
        refused.status, 405,
        "a method the endpoint does not serve answers 405, got {refused:?}"
    );
    assert_eq!(
        text(&refused.body["status"]),
        "error",
        "that refusal is the API's own envelope too, got {refused:?}"
    );

    // A request naming more selectors of one parameter than a report is filtered by is
    // refused rather than served from a truncated filter. One row per repeated parameter,
    // each at the bound (served) and one past it (refused).
    for parameter in ["file[]", "rule_group[]", "rule_name[]"] {
        for (case, count, expected) in [
            ("at the bound", MAX_FILTER_SELECTORS, 200),
            ("one past the bound", MAX_FILTER_SELECTORS + 1, 400),
        ] {
            let query = (0..count)
                .map(|index| format!("{parameter}=selector-{index}"))
                .collect::<Vec<_>>()
                .join("&");
            let answered = rules(&amp, REGION, &workspace_id, &query).await;
            assert_eq!(
                answered.status, expected,
                "case {parameter:?} / {case:?}: expected HTTP {expected}, got {answered:?}"
            );
            if expected == 400 {
                assert_eq!(
                    text(&answered.body["errorType"]),
                    "bad_data",
                    "case {parameter:?} / {case:?}: the refusal is the caller's parameter, \
                     got {answered:?}"
                );
            }
        }
    }
}

/// The report is a READ: two reads in a row report the same rules, and reading it changes
/// nothing a later caller sees.
#[tokio::test]
async fn reading_the_report_changes_nothing() {
    let amp = Amp::new();
    let workspace_id = workspace_holding(&amp, &[("alpha", RULES)]).await;

    let first = rules(&amp, REGION, &workspace_id, "").await;
    let second = rules(&amp, REGION, &workspace_id, "").await;
    assert_eq!(
        first.body["data"], second.body["data"],
        "two reads in a row must report the same rules, got {first:?} then {second:?}"
    );

    // The namespace itself is untouched by the read: its own describe reports what it held.
    let described = crate::rule_groups_namespace_lifecycle::describe_namespace(
        &amp,
        REGION,
        &workspace_id,
        "alpha",
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the namespace must still be there, got {described:?}"
    );
    let reported_tags: BTreeMap<String, String> =
        crate::workspace_lifecycle::tags_of(&described.body["ruleGroupsNamespace"]["tags"]);
    assert_eq!(
        reported_tags,
        BTreeMap::new(),
        "the read must not have tagged the namespace, got {described:?}"
    );
}
