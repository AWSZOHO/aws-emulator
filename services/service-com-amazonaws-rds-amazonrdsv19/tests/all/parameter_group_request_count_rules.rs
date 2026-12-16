// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW MANY parameters one parameter-group request may name, at both
//! levels of group this front door serves.
//!
//! Two rules are under test, one per operation class:
//!
//! * a MODIFY may name at most the documented maximum of parameters ("A maximum of 20
//!   parameters can be modified in a single request", which both modify operations
//!   document). A request past it is refused with the Query API's
//!   `InvalidParameterCombination` at HTTP 400 and the service's own fixed sentence — no
//!   part of which is the count the request carried — before any parameter is applied, so
//!   the group is left exactly as it was; the maximum itself is served and every parameter
//!   it names is stored.
//! * a RESET names parameters to put BACK to their engine defaults rather than values to
//!   modify, so that maximum is no rule of it: a reset naming more parameters than one
//!   modify may carry is served, and each named parameter returns to the value its family
//!   publishes.
//!
//! The tables span what the rules generalise over: both levels of parameter group (the DB
//! cluster parameter group and the DB instance parameter group), two families of each (an
//! Aurora family and the family of the Amazon RDS engine running the same server), and the
//! request size at the maximum, one past it and well past it. The parameters each row names
//! are picked out of the GROUP's own listing rather than written down here, so a row names
//! parameters the family really publishes and sets each to a value inside its own published
//! range.
//!
//! Every call goes over the wire through `crate::db_instances::emulator`, so every assertion
//! reads the XML the emulator itself answered with.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_TYPE_DYNAMIC, MAX_PARAMETERS_PER_GROUP, MAX_PARAMETERS_PER_MODIFY, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};
use crate::engine_default_parameters::{reported, Reported};

/// The Query API code a request whose members cannot be served together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The wire code of this emulator's own refusal of a request outside a rule the model does
/// not express — what the reset's resource guard below answers.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence the service answers a modify past the documented maximum with, written out as
/// a LITERAL so a drift in the emulator's own wording fails this test rather than moving with
/// it: fixed text, with no part of the request in it.
const TOO_MANY_PARAMETERS: &str = "Cannot modify more than 20 parameters in a single request";

/// Which level of parameter group a row drives, with the operation names and the member
/// each level's group is addressed by.
#[derive(Clone, Copy)]
enum Level {
    Cluster,
    Instance,
}

impl Level {
    fn create(self) -> &'static str {
        match self {
            Self::Cluster => "CreateDBClusterParameterGroup",
            Self::Instance => "CreateDBParameterGroup",
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Cluster => "DescribeDBClusterParameters",
            Self::Instance => "DescribeDBParameters",
        }
    }

    fn modify(self) -> &'static str {
        match self {
            Self::Cluster => "ModifyDBClusterParameterGroup",
            Self::Instance => "ModifyDBParameterGroup",
        }
    }

    fn reset(self) -> &'static str {
        match self {
            Self::Cluster => "ResetDBClusterParameterGroup",
            Self::Instance => "ResetDBParameterGroup",
        }
    }

    fn member(self) -> &'static str {
        match self {
            Self::Cluster => "DBClusterParameterGroupName",
            Self::Instance => "DBParameterGroupName",
        }
    }
}

/// One row: a level, a family of it, and the group the row works in.
struct Row {
    case: &'static str,
    level: Level,
    family: &'static str,
    group: &'static str,
}

/// The rows both rules are asserted over: both levels of group, and two families of each —
/// an Aurora family and the family of the Amazon RDS engine that runs the same server, so
/// neither rule can be keyed to one family or one control plane.
///
/// Every row is a family of the MySQL-compatible vocabulary, which is the one these tables
/// need: a row drives the per-request bound, so it has to name MORE settable parameters
/// than one request may carry.
const ROWS: &[Row] = &[
    Row {
        case: "a DB cluster parameter group of an Aurora MySQL family",
        level: Level::Cluster,
        family: "aurora-mysql8.0",
        group: "emu-count-cpg-aurora",
    },
    Row {
        case: "a DB cluster parameter group of a MySQL family",
        level: Level::Cluster,
        family: "mysql8.0",
        group: "emu-count-cpg-mysql",
    },
    Row {
        case: "a DB parameter group of a MySQL family",
        level: Level::Instance,
        family: "mysql8.0",
        group: "emu-count-pg-mysql",
    },
    Row {
        case: "a DB parameter group of a MariaDB family",
        level: Level::Instance,
        family: "mariadb10.11",
        group: "emu-count-pg-mariadb",
    },
];

/// Create the row's group.
async fn create_group(router: &MultiServiceRouter, row: &Row) -> String {
    expect_ok(
        row.case,
        call(
            router,
            row.level.create(),
            &[
                (row.level.member(), row.group),
                ("DBParameterGroupFamily", row.family),
                ("Description", "a group under test"),
            ],
        )
        .await,
    );
    row.group.to_ascii_lowercase()
}

/// Every parameter the group reports under `source` (all of them when `source` is `None`),
/// at the largest page the model admits.
async fn listed(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    source: Option<&str>,
) -> Vec<Reported> {
    let mut params: Vec<(String, String)> = vec![
        (row.level.member().to_string(), group.to_string()),
        ("MaxRecords".to_string(), "100".to_string()),
    ];
    if let Some(source) = source {
        params.push(("Source".to_string(), source.to_string()));
    }
    let body = expect_ok(row.case, call(router, row.level.describe(), &params).await);
    reported(&body)
}

/// The parameters of the group a row may SET, each with a value inside its own published
/// domain: the modifiable rows whose `AllowedValues` publishes a value this suite can pick.
///
/// Picked from the group's own listing so a row never names a parameter the family does not
/// publish, and never a value the parameter does not admit.
fn settable(rows: &[Reported]) -> Vec<(String, String)> {
    rows.iter()
        .filter(|row| row.is_modifiable.as_deref() == Some("true"))
        .filter_map(|row| Some((row.name.clone(), value_from_published_domain(row)?)))
        .collect()
}

/// A value the parameter's own published domain admits: the FIRST value of a comma-separated
/// enumeration, or the LOW end of a numeric `<lo>-<hi>` range — the two forms a published
/// `AllowedValues` takes (`ClusterParameterSpec::admits` reads them the same way, so a value
/// picked here is one the service accepts).
///
/// A parameter the published list bounds by nothing — an IAM role ARN, a free-form string —
/// has no published value to pick, so no row of these tables names it.
fn value_from_published_domain(row: &Reported) -> Option<String> {
    let allowed = row.allowed_values.as_deref()?;
    if allowed.contains(',') {
        return allowed
            .split(',')
            .map(str::trim)
            .find(|value| !value.is_empty())
            .map(str::to_string);
    }
    let (low, high) = allowed.split_once('-')?;
    let (low, high) = (low.parse::<u64>().ok()?, high.parse::<u64>().ok()?);
    (high > low).then(|| low.to_string())
}

/// [`settable`] narrowed to the parameters a change to which takes effect AT ONCE (`ApplyType`
/// `dynamic`), so a group filled from them is left with no change waiting on a reboot — which
/// is what the reset rule below needs, since a reset is refused while a change is pending.
fn settable_at_once(rows: &[Reported]) -> Vec<(String, String)> {
    let at_once: Vec<Reported> = rows
        .iter()
        .filter(|row| row.apply_type.as_deref() == Some(APPLY_TYPE_DYNAMIC))
        .cloned()
        .collect();
    settable(&at_once)
}

/// The request members a modify carries for `settings`.
fn modify_members(settings: &[(String, String)]) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = Vec::new();
    for (index, (name, value)) in settings.iter().enumerate() {
        params.push((
            format!("Parameters.Parameter.{}.ParameterName", index + 1),
            name.clone(),
        ));
        params.push((
            format!("Parameters.Parameter.{}.ParameterValue", index + 1),
            value.clone(),
        ));
    }
    params
}

/// The request members a reset carries for `names`.
fn reset_members(names: &[String]) -> Vec<(String, String)> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                format!("Parameters.Parameter.{}.ParameterName", index + 1),
                name.clone(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_modify_past_the_documented_maximum_is_refused_and_writes_nothing() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let group = create_group(&router, row).await;
        let settable = settable(&listed(&router, row, &group, None).await);
        assert!(
            settable.len() > MAX_PARAMETERS_PER_MODIFY,
            "case {case:?}: the row needs more settable parameters than one modify may \
             carry to drive the bound, got {}",
            settable.len()
        );

        // One past the maximum, and well past it: the same refusal either way, since the
        // sentence carries no part of the request.
        for over in [MAX_PARAMETERS_PER_MODIFY + 1, settable.len()] {
            let mut params: Vec<(String, String)> =
                vec![(row.level.member().to_string(), group.clone())];
            params.extend(modify_members(&settable[..over]));
            let refused = expect_error(
                case,
                call(&router, row.level.modify(), &params).await,
                400,
                INVALID_PARAMETER_COMBINATION,
            );
            assert_eq!(
                text(&refused, "Message"),
                TOO_MANY_PARAMETERS,
                "case {case:?}: a request naming {over} parameters must be refused with the \
                 service's own sentence, got {refused}"
            );
            let held = listed(&router, row, &group, Some(PARAMETER_SOURCE_USER)).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a refused modify must write nothing at all, got {:?}",
                held.iter().map(|entry| &entry.name).collect::<Vec<_>>()
            );
        }

        // The maximum itself is served, and every parameter it names is stored.
        let at_bound = &settable[..MAX_PARAMETERS_PER_MODIFY];
        let mut params: Vec<(String, String)> =
            vec![(row.level.member().to_string(), group.clone())];
        params.extend(modify_members(at_bound));
        expect_ok(case, call(&router, row.level.modify(), &params).await);
        let held = listed(&router, row, &group, Some(PARAMETER_SOURCE_USER)).await;
        let mut stored: Vec<(String, String)> = held
            .iter()
            .map(|entry| {
                (
                    entry.name.clone(),
                    entry.value.clone().unwrap_or_default(),
                )
            })
            .collect();
        stored.sort();
        let mut expected: Vec<(String, String)> = at_bound.to_vec();
        expected.sort();
        assert_eq!(
            stored, expected,
            "case {case:?}: every parameter the request at the maximum named must be stored"
        );
    }
}

#[tokio::test]
async fn a_reset_is_not_bound_by_the_modify_maximum() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let group = create_group(&router, row).await;
        let fresh = listed(&router, row, &group, None).await;
        let before = projection(&fresh);
        // The parameters the group is filled with: the ones a change to which takes effect at
        // once, so the reset below is not refused for a change waiting on a reboot.
        let settings = settable_at_once(&fresh);
        assert!(
            !settings.is_empty(),
            "case {case:?}: the row needs parameters it can set to have settings to put back"
        );
        // What the reset NAMES: every parameter the group reports, which is more of them than
        // one modify may carry — the whole point of the rule under test.
        let names: Vec<String> = fresh.iter().map(|entry| entry.name.clone()).collect();
        assert!(
            names.len() > MAX_PARAMETERS_PER_MODIFY,
            "case {case:?}: the row needs more parameters than one modify may carry to show \
             that a reset is not bound by that maximum, got {}",
            names.len()
        );

        // Fill the group in batches the modify admits, so the reset below has settings of
        // its own to put back.
        for batch in settings.chunks(MAX_PARAMETERS_PER_MODIFY) {
            let mut params: Vec<(String, String)> =
                vec![(row.level.member().to_string(), group.clone())];
            params.extend(modify_members(batch));
            expect_ok(case, call(&router, row.level.modify(), &params).await);
        }

        // A reset naming MORE parameters than one modify may carry is served.
        let mut params: Vec<(String, String)> =
            vec![(row.level.member().to_string(), group.clone())];
        params.extend(reset_members(&names));
        let answered = expect_ok(case, call(&router, row.level.reset(), &params).await);
        assert_eq!(
            text(&answered, row.level.member()),
            group,
            "case {case:?}: the reset answers with the group it was asked for, got {answered}"
        );

        // The one bound a reset DOES carry is this emulator's own resource guard: a request
        // naming more parameters than a group can hold at all names parameters the group
        // cannot be carrying, and is refused without resolving any of them.
        let past_the_group: Vec<String> = (0..=MAX_PARAMETERS_PER_GROUP)
            .map(|index| format!("p_{index:03}"))
            .collect();
        let mut params: Vec<(String, String)> =
            vec![(row.level.member().to_string(), group.clone())];
        params.extend(reset_members(&past_the_group));
        let refused = expect_error(
            case,
            call(&router, row.level.reset(), &params).await,
            400,
            VALIDATION_EXCEPTION,
        );
        assert!(
            text(&refused, "Message").contains(&MAX_PARAMETERS_PER_GROUP.to_string()),
            "case {case:?}: expected the guard to name the count it allows, got {refused}"
        );

        // …and every parameter it named is back where it started: the group reports exactly
        // what a fresh group of the family reports, each value under the source it came
        // from, and carries no caller value at all.
        let held = listed(&router, row, &group, Some(PARAMETER_SOURCE_USER)).await;
        assert!(
            held.is_empty(),
            "case {case:?}: the reset must leave no caller value behind, got {:?}",
            held.iter().map(|entry| &entry.name).collect::<Vec<_>>()
        );
        let after = projection(&listed(&router, row, &group, None).await);
        assert_eq!(
            after, before,
            "case {case:?}: after the reset the group must report its family's published \
             parameters again"
        );
        // The published half really is published: every parameter the reset named is
        // reported again under the source its value comes from — the engine's own build, or
        // the managed service for a parameter whose value that service supplies — and under
        // the caller's source for none of them.
        for name in &names {
            let source = after
                .iter()
                .find(|(reported, _, _)| reported == name)
                .map(|(_, _, source)| source.clone())
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {name} in the group's listing after the reset"
                    )
                });
            assert!(
                source
                    .as_deref()
                    .is_some_and(|source| source != PARAMETER_SOURCE_USER),
                "case {case:?}: {name} must be reported under a published source after the \
                 reset, got {source:?}"
            );
        }
    }
}

/// Each reported row as what this suite compares: its name, the value in force and the
/// source that value came from.
fn projection(rows: &[Reported]) -> Vec<(String, Option<String>, Option<String>)> {
    rows.iter()
        .map(|row| (row.name.clone(), row.value.clone(), row.source.clone()))
        .collect()
}
