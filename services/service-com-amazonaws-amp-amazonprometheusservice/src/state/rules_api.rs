// SPDX-License-Identifier: CC0-1.0

//! The Prometheus HTTP API's RULES report: the rule groups a workspace's rule groups
//! namespaces declare, and what the ruler's last evaluation of each rule came to.
//!
//! `GET <prometheusEndpoint>api/v1/rules` is the endpoint a client reads a workspace's
//! configured rules back from — a console listing them, an operator checking a namespace
//! really is loaded, an alerting pipeline reading which rules a workspace evaluates. What it
//! reports is composed from two pieces of this service's OWN state, and from nothing else:
//!
//! * the rule GROUPS and the rules in them, read out of the rules file each namespace holds
//!   ([`crate::state::rules_file`]) — so the report is the namespaces the workspace really
//!   holds, and a namespace whose rules change is reported as it now reads;
//! * what the last EVALUATION of each of those rules came to ([`GroupEvaluation`]), recorded
//!   by the ruler that performed it ([`crate::state::ruler`]).
//!
//! A rule nothing has evaluated is reported as exactly that: [`HEALTH_UNKNOWN`] at the zero
//! instant ([`NEVER_EVALUATED`], the instant the Prometheus HTTP API reports for a rule whose
//! first evaluation has not happened), with no evaluation time and no alerts. Nothing here
//! invents a health, an alert or a duration for an evaluation that did not run: a workspace
//! evaluates its rules once a rules-and-alerting logging configuration puts a ruler on it, and
//! until then there is no evaluation to report.
//!
//! The document's shape is the Prometheus HTTP API's own (`status` / `data.groups`, each
//! group's `rules` carrying the `type`-tagged members of a recording and an alerting rule), as
//! a client of that API reads it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use crate::state::promql::{Budget, QueryError};
use crate::state::rules_file::{self, RuleKind};

/// The health the Prometheus HTTP API reports for a rule whose last evaluation produced its
/// result, and for one whose last evaluation failed.
pub const HEALTH_OK: &str = "ok";
/// See [`HEALTH_OK`].
pub const HEALTH_ERROR: &str = "err";
/// The health of a rule nothing has evaluated yet, which is what that API reports before a
/// rule's first evaluation.
pub const HEALTH_UNKNOWN: &str = "unknown";

/// The instant the Prometheus HTTP API reports as a rule's `lastEvaluation` before its first
/// evaluation: the zero instant, rendered as that API renders it.
pub const NEVER_EVALUATED: &str = "0001-01-01T00:00:00Z";

/// The `type` the API tags each kind of rule with, and the two values its `type` FILTER takes.
pub const RECORDING_RULE_TYPE: &str = "recording";
/// See [`RECORDING_RULE_TYPE`].
pub const ALERTING_RULE_TYPE: &str = "alerting";
/// The `type` parameter's value that selects alerting rules — the API spells the filter's
/// values `alert` and `record` where it tags the rules `alerting` and `recording`.
pub const ALERT_TYPE_FILTER: &str = "alert";
/// See [`ALERT_TYPE_FILTER`].
pub const RECORD_TYPE_FILTER: &str = "record";

/// The state an alerting rule is in: `firing` while its last evaluation produced alerts, and
/// `inactive` while it produced none.
pub const ALERT_STATE_FIRING: &str = "firing";
/// See [`ALERT_STATE_FIRING`].
pub const ALERT_STATE_INACTIVE: &str = "inactive";

/// How many alert instances ONE alerting rule's last evaluation is remembered with.
///
/// THIS EMULATOR's bound: an alerting rule's expression is caller-supplied and its result has
/// one element per series it selected, so without a cap one rules file would size what the
/// store holds. The workspace's own series cap already bounds a result; this keeps what is
/// REMEMBERED about one rule small, since it is read back on every rules report.
pub const MAX_REMEMBERED_ALERTS: usize = 64;

/// What ONE rule group's last evaluation came to, as the ruler that performed it recorded it.
///
/// Held on the namespace the group is declared in ([`crate::state::RuleGroupsNamespace`]), so
/// a namespace that goes away takes its evaluations with it and no second map can disagree
/// about which namespace a group belongs to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroupEvaluation {
    /// When the group's rules were last evaluated.
    pub last_evaluation: Option<SystemTime>,
    /// How long that evaluation took — the sum of what its rules took, which is what the API
    /// reports as a group's `evaluationTime`.
    pub duration: Duration,
    /// What each rule's own last evaluation came to, keyed by the rule's name (a recording
    /// rule's `record`, an alerting rule's `alert`).
    pub rules: BTreeMap<String, RuleEvaluation>,
}

/// What ONE rule's last evaluation came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleEvaluation {
    /// [`HEALTH_OK`] or [`HEALTH_ERROR`] — what the evaluation came to.
    pub health: String,
    /// Why it failed, when it did; absent for an evaluation that produced the rule's result.
    pub last_error: Option<String>,
    /// When this rule was last evaluated.
    pub last_evaluation: Option<SystemTime>,
    /// How long that evaluation took.
    pub duration: Duration,
    /// The alerts an ALERTING rule's last evaluation produced — one per element of its
    /// result — bounded by [`MAX_REMEMBERED_ALERTS`]. Always empty for a recording rule,
    /// whose result is recorded as series rather than fired as alerts.
    pub alerts: Vec<AlertInstance>,
}

/// One alert an alerting rule's evaluation produced: the labels of the element that produced
/// it, with the rule's own labels applied over them, and the value that element carried.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertInstance {
    pub labels: BTreeMap<String, String>,
    pub value: f64,
    /// When the evaluation that produced this alert ran.
    pub active_at: SystemTime,
}

/// Which rules a rules report is asked for, as the Prometheus HTTP API's own filter
/// parameters name them: `file[]` (a rule groups namespace, which is the FILE a rule is
/// declared in), `rule_group[]`, `rule_name[]` and `type` (`alert` or `record`). A filter no
/// parameter states selects everything.
///
/// Each selector is a SET, so deciding whether one rule is asked for costs a lookup rather
/// than a scan of what the request named: the report's cost is then the rules the workspace
/// holds, not their product with the selectors. How many selectors one report may be filtered
/// by is [`MAX_FILTER_SELECTORS`], applied where the request is read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesFilter {
    pub files: BTreeSet<String>,
    pub groups: BTreeSet<String>,
    pub names: BTreeSet<String>,
    pub kind: Option<String>,
}

impl RulesFilter {
    /// Whether the namespace `file` is one this report is asked for.
    fn admits_file(&self, file: &str) -> bool {
        self.files.is_empty() || self.files.contains(file)
    }

    /// Whether the rule group `group` is one this report is asked for.
    fn admits_group(&self, group: &str) -> bool {
        self.groups.is_empty() || self.groups.contains(group)
    }

    /// Whether the rule `name` of kind `kind` is one this report is asked for.
    fn admits_rule(&self, name: &str, kind: RuleKind) -> bool {
        let named = self.names.is_empty() || self.names.contains(name);
        let typed = match self.kind.as_deref() {
            None => true,
            Some(ALERT_TYPE_FILTER) => kind == RuleKind::Alerting,
            Some(RECORD_TYPE_FILTER) => kind == RuleKind::Recording,
            // A `type` naming neither selects no rule, as a filter nothing matches does.
            Some(_) => false,
        };
        named && typed
    }
}

/// How many selectors ONE report may be filtered by, per parameter.
///
/// THIS EMULATOR's bound on what a request can ask of the report: the selectors come from the
/// request's own query string or form body, so without it one request would decide how much
/// the filter holds. Far above the handful of namespaces, groups or rules a client names.
/// A request past it is refused rather than served from a truncated filter, which would report
/// rules it was not asked for.
pub const MAX_FILTER_SELECTORS: usize = 128;

/// The selectors of ONE repeated filter parameter, as a SET — `Err` with the parameter's own
/// name once the request names more than [`MAX_FILTER_SELECTORS`] of them.
///
/// A value that is empty selects nothing and is no value, as it is for a scalar parameter; a
/// value stated twice is one selector, because the filter is a set.
pub fn selectors<'p, I>(name: &'static str, values: I) -> Result<BTreeSet<String>, &'static str>
where
    I: IntoIterator<Item = &'p str>,
{
    let mut selected: BTreeSet<String> = BTreeSet::new();
    for value in values {
        if value.is_empty() {
            continue;
        }
        if selected.len() >= MAX_FILTER_SELECTORS && !selected.contains(value) {
            return Err(name);
        }
        selected.insert(value.to_string());
    }
    Ok(selected)
}

/// One namespace a rules report reads: its name — the `file` a rule it declares is reported
/// under — the rules file it holds, and what the last evaluation of each of its groups came
/// to.
///
/// Copied out of the store so the report's own work — reading a caller-supplied rules file and
/// composing the document — runs with no lock held.
#[derive(Debug, Clone)]
pub struct NamespaceRules {
    pub file: String,
    pub data: Vec<u8>,
    pub evaluations: BTreeMap<String, GroupEvaluation>,
}

/// The rules report for `namespaces`, in the Prometheus HTTP API's own envelope.
///
/// The groups are reported in the order the workspace holds its namespaces and each file
/// lists its groups, so one stored state is reported one way.
///
/// Every namespace read, group considered and rule reported is CHARGED to `budget` — the same
/// step count and wall clock one instant query is served under, since both are legs of the
/// same data plane — so the composition stops where that budget runs out instead of running on
/// to the end of whatever the store holds. [`QueryError::Exhausted`] is the one error it
/// answers.
pub fn rules_document(
    namespaces: &[NamespaceRules],
    filter: &RulesFilter,
    budget: &mut Budget,
) -> Result<::serde_json::Value, QueryError> {
    let mut groups: Vec<::serde_json::Value> = Vec::new();
    for namespace in namespaces {
        budget.charge(1)?;
        if !filter.admits_file(&namespace.file) {
            continue;
        }
        for group in rules_file::rule_groups(&namespace.data) {
            budget.charge(1)?;
            if !filter.admits_group(&group.name) {
                continue;
            }
            let evaluated = namespace.evaluations.get(&group.name);
            let mut rules: Vec<::serde_json::Value> = Vec::new();
            for rule in &group.rules {
                budget.charge(1)?;
                if !filter.admits_rule(&rule.name, rule.kind) {
                    continue;
                }
                rules.push(rule_json(
                    rule,
                    evaluated.and_then(|evaluated| evaluated.rules.get(&rule.name)),
                ));
            }
            groups.push(::serde_json::json!({
                "name": group.name,
                "file": namespace.file,
                "rules": rules,
                "interval": evaluation_interval(&group).as_secs_f64(),
                // The rule limit a group may declare. This reader takes none from a rules
                // file and nothing here caps a group's rules, which is what the API reports
                // as no limit.
                "limit": 0,
                "evaluationTime": evaluated.map_or(0.0, |evaluated| {
                    evaluated.duration.as_secs_f64()
                }),
                "lastEvaluation": instant(
                    evaluated.and_then(|evaluated| evaluated.last_evaluation),
                ),
            }));
        }
    }
    Ok(::serde_json::json!({ "status": "success", "data": { "groups": groups } }))
}

/// How often a group is evaluated: its own `interval` where it states one, held to the floor
/// and the default the RULER applies — the one place that rule lives, so the interval a
/// client reads is the interval its rules are really evaluated on.
fn evaluation_interval(group: &rules_file::RuleGroup) -> Duration {
    group
        .interval
        .unwrap_or(crate::state::ruler::DEFAULT_EVALUATION_INTERVAL)
        .max(crate::state::ruler::MIN_EVALUATION_INTERVAL)
}

/// One rule as the API reports it: what the file declares, and what its last evaluation came
/// to.
fn rule_json(rule: &rules_file::Rule, evaluated: Option<&RuleEvaluation>) -> ::serde_json::Value {
    let labels: ::serde_json::Map<String, ::serde_json::Value> = rule
        .labels
        .iter()
        .map(|(label, value)| (label.clone(), ::serde_json::Value::from(value.clone())))
        .collect();
    let mut reported = ::serde_json::Map::new();
    reported.insert("name".to_string(), ::serde_json::Value::from(rule.name.clone()));
    reported.insert(
        "query".to_string(),
        ::serde_json::Value::from(rule.expression.clone()),
    );
    reported.insert("labels".to_string(), ::serde_json::Value::Object(labels));
    reported.insert(
        "health".to_string(),
        ::serde_json::Value::from(
            evaluated.map_or(HEALTH_UNKNOWN, |evaluated| evaluated.health.as_str()),
        ),
    );
    if let Some(reason) = evaluated.and_then(|evaluated| evaluated.last_error.clone()) {
        reported.insert("lastError".to_string(), ::serde_json::Value::from(reason));
    }
    reported.insert(
        "evaluationTime".to_string(),
        ::serde_json::Value::from(evaluated.map_or(0.0, |evaluated| evaluated.duration.as_secs_f64())),
    );
    reported.insert(
        "lastEvaluation".to_string(),
        ::serde_json::Value::from(instant(
            evaluated.and_then(|evaluated| evaluated.last_evaluation),
        )),
    );
    match rule.kind {
        RuleKind::Recording => {
            reported.insert(
                "type".to_string(),
                ::serde_json::Value::from(RECORDING_RULE_TYPE),
            );
        }
        RuleKind::Alerting => {
            let alerts: Vec<::serde_json::Value> = evaluated
                .map(|evaluated| evaluated.alerts.as_slice())
                .unwrap_or_default()
                .iter()
                .map(alert_json)
                .collect();
            // An alerting rule is FIRING while its last evaluation produced alerts; one whose
            // evaluation produced none, and one nothing has evaluated, is in neither of the
            // states an alert puts it in.
            let state = if alerts.is_empty() {
                ALERT_STATE_INACTIVE
            } else {
                ALERT_STATE_FIRING
            };
            reported.insert("state".to_string(), ::serde_json::Value::from(state));
            reported.insert("alerts".to_string(), ::serde_json::Value::Array(alerts));
            reported.insert(
                "type".to_string(),
                ::serde_json::Value::from(ALERTING_RULE_TYPE),
            );
        }
    }
    ::serde_json::Value::Object(reported)
}

/// One alert instance as the API reports it.
fn alert_json(alert: &AlertInstance) -> ::serde_json::Value {
    ::serde_json::json!({
        "labels": alert.labels.iter()
            .map(|(label, value)| (label.clone(), ::serde_json::Value::from(value.clone())))
            .collect::<::serde_json::Map<String, ::serde_json::Value>>(),
        "state": ALERT_STATE_FIRING,
        "activeAt": instant(Some(alert.active_at)),
        "value": format!("{}", alert.value),
    })
}

/// One instant as the Prometheus HTTP API renders it, and [`NEVER_EVALUATED`] for an
/// evaluation that has not happened.
fn instant(at: Option<SystemTime>) -> String {
    match at {
        None => NEVER_EVALUATED.to_string(),
        Some(at) => ::chrono::DateTime::<::chrono::Utc>::from(at)
            .to_rfc3339_opts(::chrono::SecondsFormat::Millis, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rules file declaring one recording and one alerting rule, under one group.
    fn file() -> Vec<u8> {
        concat!(
            "groups:\n",
            "  - name: example\n",
            "    interval: 1m\n",
            "    rules:\n",
            "      - record: job:up:sum\n",
            "        expr: sum(up)\n",
            "        labels:\n",
            "          team: metrics\n",
            "      - alert: Down\n",
            "        expr: up == 0\n",
        )
        .as_bytes()
        .to_vec()
    }

    fn namespace(evaluations: BTreeMap<String, GroupEvaluation>) -> NamespaceRules {
        NamespaceRules {
            file: "alpha".to_string(),
            data: file(),
            evaluations,
        }
    }

    /// The document for `namespaces` under `filter`, composed inside the budget one report is
    /// served under.
    fn document(namespaces: &[NamespaceRules], filter: &RulesFilter) -> ::serde_json::Value {
        rules_document(namespaces, filter, &mut Budget::for_one_query())
            .expect("a report of this size is inside the budget one report is served under")
    }

    /// A filter selecting the stated values of one parameter, as the plane builds one.
    fn selecting(name: &'static str, values: &[&str]) -> BTreeSet<String> {
        selectors(name, values.iter().copied()).unwrap_or_else(|parameter| {
            panic!("case {parameter:?}: {values:?} is inside the selector bound")
        })
    }

    /// A rule nothing has evaluated is reported as not evaluated — never as healthy — and
    /// every declared member of it is the file's own.
    #[test]
    fn an_unevaluated_rule_is_reported_as_unevaluated() {
        let document = document(&[namespace(BTreeMap::new())], &RulesFilter::default());
        let groups = document["data"]["groups"].as_array().cloned().unwrap_or_default();
        assert_eq!(groups.len(), 1, "case \"one group\": got {document}");
        assert_eq!(
            groups[0]["file"], "alpha",
            "case \"the file is the namespace\": got {document}"
        );
        assert_eq!(
            groups[0]["interval"], 60.0,
            "case \"the declared interval\": got {document}"
        );
        let rules = groups[0]["rules"].as_array().cloned().unwrap_or_default();
        assert_eq!(rules.len(), 2, "case \"both rules\": got {document}");
        for rule in &rules {
            assert_eq!(
                rule["health"], HEALTH_UNKNOWN,
                "case \"health of an unevaluated rule\": got {rule}"
            );
            assert_eq!(
                rule["lastEvaluation"], NEVER_EVALUATED,
                "case \"lastEvaluation of an unevaluated rule\": got {rule}"
            );
            assert_eq!(
                rule["evaluationTime"], 0.0,
                "case \"evaluationTime of an unevaluated rule\": got {rule}"
            );
        }
        assert_eq!(
            rules[0]["type"], RECORDING_RULE_TYPE,
            "case \"a record rule's type\": got {document}"
        );
        assert_eq!(
            rules[0]["query"], "sum(up)",
            "case \"a rule's query\": got {document}"
        );
        assert_eq!(
            rules[0]["labels"]["team"], "metrics",
            "case \"a rule's labels\": got {document}"
        );
        assert_eq!(
            rules[1]["type"], ALERTING_RULE_TYPE,
            "case \"an alert rule's type\": got {document}"
        );
        assert_eq!(
            rules[1]["state"], ALERT_STATE_INACTIVE,
            "case \"an unevaluated alert rule's state\": got {document}"
        );
        assert_eq!(
            rules[1]["alerts"],
            ::serde_json::json!([]),
            "case \"an unevaluated alert rule's alerts\": got {document}"
        );
    }

    /// What the ruler recorded is what the report carries: the health of each rule, the reason
    /// a failing one gives, and the alerts an alerting rule's evaluation produced.
    #[test]
    fn a_recorded_evaluation_is_what_the_report_carries() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut rules = BTreeMap::new();
        rules.insert(
            "job:up:sum".to_string(),
            RuleEvaluation {
                health: HEALTH_OK.to_string(),
                last_error: None,
                last_evaluation: Some(at),
                duration: Duration::from_millis(2),
                alerts: Vec::new(),
            },
        );
        rules.insert(
            "Down".to_string(),
            RuleEvaluation {
                health: HEALTH_ERROR.to_string(),
                last_error: Some("the rule was not evaluated".to_string()),
                last_evaluation: Some(at),
                duration: Duration::from_millis(1),
                alerts: vec![AlertInstance {
                    labels: BTreeMap::from([("job".to_string(), "api".to_string())]),
                    value: 1.0,
                    active_at: at,
                }],
            },
        );
        let evaluations = BTreeMap::from([(
            "example".to_string(),
            GroupEvaluation {
                last_evaluation: Some(at),
                duration: Duration::from_millis(3),
                rules,
            },
        )]);
        let document = document(&[namespace(evaluations)], &RulesFilter::default());
        let groups = document["data"]["groups"].as_array().cloned().unwrap_or_default();
        let reported = groups[0]["rules"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            groups[0]["lastEvaluation"], "2023-11-14T22:13:20.000Z",
            "case \"the group's last evaluation\": got {document}"
        );
        assert_eq!(
            reported[0]["health"], HEALTH_OK,
            "case \"a healthy rule\": got {document}"
        );
        assert_eq!(
            reported[1]["health"], HEALTH_ERROR,
            "case \"a failing rule\": got {document}"
        );
        assert_eq!(
            reported[1]["lastError"], "the rule was not evaluated",
            "case \"a failing rule's reason\": got {document}"
        );
        assert_eq!(
            reported[1]["state"], ALERT_STATE_FIRING,
            "case \"an alerting rule with alerts\": got {document}"
        );
        assert_eq!(
            reported[1]["alerts"][0]["labels"]["job"], "api",
            "case \"an alert's labels\": got {document}"
        );
    }

    /// Each filter parameter selects what it names, and a `type` naming neither kind selects
    /// nothing.
    #[test]
    fn every_filter_parameter_selects_what_it_names() {
        let namespaces = [namespace(BTreeMap::new())];
        let cases: &[(&str, RulesFilter, usize, usize)] = &[
            ("no filter", RulesFilter::default(), 1, 2),
            (
                "the namespace it is declared in",
                RulesFilter {
                    files: selecting("file[]", &["alpha"]),
                    ..RulesFilter::default()
                },
                1,
                2,
            ),
            (
                "another namespace",
                RulesFilter {
                    files: selecting("file[]", &["beta"]),
                    ..RulesFilter::default()
                },
                0,
                0,
            ),
            (
                "the group it declares",
                RulesFilter {
                    groups: selecting("rule_group[]", &["example"]),
                    ..RulesFilter::default()
                },
                1,
                2,
            ),
            (
                "another group",
                RulesFilter {
                    groups: selecting("rule_group[]", &["other"]),
                    ..RulesFilter::default()
                },
                0,
                0,
            ),
            (
                "one rule by name",
                RulesFilter {
                    names: selecting("rule_name[]", &["Down"]),
                    ..RulesFilter::default()
                },
                1,
                1,
            ),
            (
                "the recording rules",
                RulesFilter {
                    kind: Some(RECORD_TYPE_FILTER.to_string()),
                    ..RulesFilter::default()
                },
                1,
                1,
            ),
            (
                "the alerting rules",
                RulesFilter {
                    kind: Some(ALERT_TYPE_FILTER.to_string()),
                    ..RulesFilter::default()
                },
                1,
                1,
            ),
            (
                "a type that is neither",
                RulesFilter {
                    kind: Some("neither".to_string()),
                    ..RulesFilter::default()
                },
                1,
                0,
            ),
        ];
        for (case, filter, expected_groups, expected_rules) in cases {
            let document = document(&namespaces, filter);
            let groups = document["data"]["groups"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                groups.len(),
                *expected_groups,
                "case {case:?}: expected {expected_groups} group(s), got {document}"
            );
            let rules = groups
                .first()
                .and_then(|group| group["rules"].as_array().cloned())
                .unwrap_or_default();
            assert_eq!(
                rules.len(),
                *expected_rules,
                "case {case:?}: expected {expected_rules} rule(s), got {document}"
            );
        }
    }

    /// A request may name at most [`MAX_FILTER_SELECTORS`] selectors of one parameter: the
    /// rows differ in how many values it states and in how many of them are distinct, since a
    /// filter is a SET and a value stated twice is one selector.
    #[test]
    fn a_filter_takes_at_most_the_selectors_one_report_is_filtered_by() {
        let at_bound: Vec<String> = (0..MAX_FILTER_SELECTORS)
            .map(|index| format!("file-{index}"))
            .collect();
        let past_bound: Vec<String> = (0..MAX_FILTER_SELECTORS + 1)
            .map(|index| format!("file-{index}"))
            .collect();
        let repeated: Vec<String> = (0..MAX_FILTER_SELECTORS * 4)
            .map(|index| format!("file-{}", index % MAX_FILTER_SELECTORS))
            .collect();
        // (case, the values the request states, how many selectors it leaves, or None for a
        // request past the bound)
        let cases: &[(&str, &Vec<String>, Option<usize>)] = &[
            ("none at all", &Vec::new(), Some(0)),
            ("as many as the bound allows", &at_bound, Some(MAX_FILTER_SELECTORS)),
            ("one past the bound", &past_bound, None),
            (
                "the bound's worth, each stated four times",
                &repeated,
                Some(MAX_FILTER_SELECTORS),
            ),
        ];
        for (case, values, expected) in cases {
            let selected = selectors("file[]", values.iter().map(String::as_str));
            match expected {
                Some(count) => assert_eq!(
                    selected.as_ref().map(BTreeSet::len),
                    Ok(*count),
                    "case {case:?}: expected {count} selector(s), got {selected:?}"
                ),
                None => assert_eq!(
                    selected,
                    Err("file[]"),
                    "case {case:?}: a request past the bound must be refused, got {selected:?}"
                ),
            }
        }

        // An empty value selects nothing, as it does for a scalar parameter.
        let empty = selectors("file[]", ["", "alpha", ""]);
        assert_eq!(
            empty.as_ref().map(BTreeSet::len),
            Ok(1),
            "case \"an empty value\": it is no selector, got {empty:?}"
        );
    }

    /// The composition is charged to the budget one report is served under, so a store holding
    /// more than that budget covers is answered as the work it would be rather than run to the
    /// end.
    #[test]
    fn a_composition_past_its_budget_is_refused_rather_than_run() {
        let namespaces: Vec<NamespaceRules> = (0..8)
            .map(|index| NamespaceRules {
                file: format!("file-{index}"),
                data: file(),
                evaluations: BTreeMap::new(),
            })
            .collect();
        // The budget one report is served under covers this store many times over.
        let inside = rules_document(
            &namespaces,
            &RulesFilter::default(),
            &mut Budget::for_one_query(),
        );
        assert!(
            inside.is_ok(),
            "case \"inside the budget\": expected a report, got {inside:?}"
        );
        // Charged against a budget that is already spent, the same composition stops instead.
        let mut spent = Budget::for_one_query();
        let _ = spent.charge(u64::MAX);
        let outside = rules_document(&namespaces, &RulesFilter::default(), &mut spent);
        assert_eq!(
            outside,
            Err(QueryError::Exhausted),
            "case \"past the budget\": expected the budget spent, got {outside:?}"
        );
    }
}
