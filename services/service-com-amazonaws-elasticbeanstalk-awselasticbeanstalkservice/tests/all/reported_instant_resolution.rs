// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is rendered at, driven end to
//! end over the service's awsQuery HTTP surface.
//!
//! RULE: every timestamp member an Elastic Beanstalk response carries is a UTC
//! ISO-8601 date-time ending in `Z` with exactly THREE fractional-second digits —
//! millisecond resolution, the three digits written whether the instant falls on a
//! whole millisecond, on a whole second, or anywhere between — whichever operation
//! reports it, whichever record it belongs to and however the host clock happens to
//! be reading. The instant itself is a per-run value and is not the requirement;
//! the width is, because a client reads these with a fixed-width date-time parser,
//! compares them, sorts "newest first" on them and sends them back as window
//! bounds.
//!
//! The rows span what the rule generalises over: which operation answers (a create,
//! an update and a read of each resource the model dates), whether the record is the
//! answer's own or an element of a listed one, which element reports the instant
//! (`DateCreated` / `DateUpdated` on applications, versions, configuration sets and
//! environments, `EventDate`, `RefreshedAt`, `LaunchedAt`, `DeploymentTime`), and
//! how many records one answer reports. The remaining elements of the service's
//! catalog — a managed action's `WindowStartTime`, a history item's `ExecutedTime`
//! and `FinishedTime`, retrieved environment information's `SampleTimestamp` — are
//! rendered by the same one rule, which
//! `crate::service::reported_instants`' own unit tests drive per element; this suite
//! drives the ones a client reaches with a request alone.
//!
//! The second test is the other half of the rule: a bound a client copies out of a
//! reported instant and sends back still selects the record that instant was
//! reported for, so reporting at the millisecond does not cost a client the record
//! it read.
//!
//! The harness is the one `lifecycle.rs` owns: the same `MultiServiceRouter` the
//! production binary mounts, spoken to with a form-urlencoded `Action=…` body.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};

/// The shape of a reported instant: `d` stands for one ASCII digit and every other
/// character stands for itself — `YYYY-MM-DDThh:mm:ss.SSSZ`.
const REPORTED_FORM: &str = "dddd-dd-ddTdd:dd:dd.dddZ";

/// The application every record below belongs to.
const APPLICATION: &str = "instant-form-app";

/// Whether `text` is an instant in the form this service reports one in.
fn is_reported_instant(text: &str) -> bool {
    text.len() == REPORTED_FORM.len()
        && text
            .chars()
            .zip(REPORTED_FORM.chars())
            .all(|(got, expected)| match expected {
                'd' => got.is_ascii_digit(),
                other => got == other,
            })
}

/// Every instant `answer` reports, as `(element, value)` pairs in document order —
/// read through the service's OWN catalog of the elements a document reports an
/// instant in, so a timestamp member this suite did not think of is still asserted.
fn reported_instants(answer: &Answer) -> Vec<(&'static str, String)> {
    eb::service::reported_instants::DOCUMENT_INSTANT_ELEMENTS
        .iter()
        .flat_map(|element| {
            answer
                .values_at(element)
                .into_iter()
                .map(move |value| (*element, value.to_string()))
                .collect::<Vec<(&'static str, String)>>()
        })
        .collect()
}

/// Assert that every instant `answer` reports is in the reported form, and that it
/// reports at least one value in each of `expected` elements.
fn assert_reported_form(answer: &Answer, case: &str, expected: &[&str]) {
    let reported = reported_instants(answer);
    for (element, value) in &reported {
        assert!(
            is_reported_instant(value),
            "case {case:?}: expected {element} as {REPORTED_FORM} (an ISO-8601 UTC instant \
             with three fractional digits), got {value:?} in body {}",
            answer.body
        );
    }
    for element in expected {
        assert!(
            reported.iter().any(|(reported, _)| reported == element),
            "case {case:?}: expected the answer to report {element}, got {reported:?} in body {}",
            answer.body
        );
    }
}

/// Call `action` with `params`, failing `case` unless it answered 200.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answer = emulator.call(action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

#[tokio::test]
async fn every_instant_a_response_reports_carries_three_fractional_digits() {
    let emulator = Emulator::new();
    let environment = "instant-form-env";

    // Each row is one operation that reports an instant, with the elements its
    // answer must carry one in. The fixtures below are driven in order because
    // each record is the next one's precondition; the assertion is the same for
    // every row.
    let created = ok(
        &emulator,
        "CreateApplication",
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    assert_reported_form(&created, "CreateApplication", &["DateCreated", "DateUpdated"]);

    let updated = ok(
        &emulator,
        "UpdateApplication",
        "UpdateApplication",
        &[
            ("ApplicationName", APPLICATION),
            ("Description", "dated by an update"),
        ],
    )
    .await;
    assert_reported_form(&updated, "UpdateApplication", &["DateCreated", "DateUpdated"]);

    let applications = ok(
        &emulator,
        "DescribeApplications",
        "DescribeApplications",
        &[("ApplicationNames.member.1", APPLICATION)],
    )
    .await;
    assert_reported_form(
        &applications,
        "DescribeApplications",
        &["DateCreated", "DateUpdated"],
    );

    // Two versions, so the read below reports the element once per listed record.
    for label in ["v1", "v2"] {
        let version = ok(
            &emulator,
            "CreateApplicationVersion",
            "CreateApplicationVersion",
            &[
                ("ApplicationName", APPLICATION),
                ("VersionLabel", label),
                ("SourceBundle.S3Bucket", "bundles"),
                ("SourceBundle.S3Key", "app.zip"),
            ],
        )
        .await;
        assert_reported_form(
            &version,
            "CreateApplicationVersion",
            &["DateCreated", "DateUpdated"],
        );
    }

    let versions = ok(
        &emulator,
        "DescribeApplicationVersions",
        "DescribeApplicationVersions",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    assert_eq!(
        versions.elements_at("ApplicationVersions/member").len(),
        2,
        "case \"DescribeApplicationVersions\": expected both versions reported, got body {}",
        versions.body
    );
    assert_reported_form(
        &versions,
        "DescribeApplicationVersions",
        &["DateCreated", "DateUpdated"],
    );

    let template = ok(
        &emulator,
        "CreateConfigurationTemplate",
        "CreateConfigurationTemplate",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", "instant-form-template"),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ],
    )
    .await;
    assert_reported_form(
        &template,
        "CreateConfigurationTemplate",
        &["DateCreated", "DateUpdated"],
    );

    let settings = ok(
        &emulator,
        "DescribeConfigurationSettings",
        "DescribeConfigurationSettings",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", "instant-form-template"),
        ],
    )
    .await;
    assert_reported_form(
        &settings,
        "DescribeConfigurationSettings",
        &["DateCreated", "DateUpdated"],
    );

    let launched = ok(
        &emulator,
        "CreateEnvironment",
        "CreateEnvironment",
        &[
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", environment),
            ("VersionLabel", "v1"),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ],
    )
    .await;
    assert_reported_form(&launched, "CreateEnvironment", &["DateCreated", "DateUpdated"]);

    // The CONDITION the health reads below wait on: an environment that has
    // finished launching is the one that runs instances to report.
    wait_for_status(&emulator, "CreateEnvironment", environment, "Ready").await;

    let environments = ok(
        &emulator,
        "DescribeEnvironments",
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment)],
    )
    .await;
    assert_reported_form(
        &environments,
        "DescribeEnvironments",
        &["DateCreated", "DateUpdated"],
    );

    let instances = ok(
        &emulator,
        "DescribeInstancesHealth",
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", environment),
            ("AttributeNames.member.1", "All"),
        ],
    )
    .await;
    assert_reported_form(
        &instances,
        "DescribeInstancesHealth",
        &["RefreshedAt", "LaunchedAt", "DeploymentTime"],
    );

    let health = ok(
        &emulator,
        "DescribeEnvironmentHealth",
        "DescribeEnvironmentHealth",
        &[
            ("EnvironmentName", environment),
            ("AttributeNames.member.1", "All"),
        ],
    )
    .await;
    assert_reported_form(&health, "DescribeEnvironmentHealth", &["RefreshedAt"]);

    // The log the calls above recorded: many events, each dated by the same rule.
    let events = ok(&emulator, "DescribeEvents", "DescribeEvents", &[]).await;
    assert_reported_form(&events, "DescribeEvents", &["EventDate"]);
    let dates = events.values_at("Events/member/EventDate");
    assert!(
        dates.len() > 1,
        "case \"DescribeEvents\": expected the lifecycle above to be logged, got body {}",
        events.body
    );
}

#[tokio::test]
async fn a_bound_copied_from_a_reported_instant_still_selects_its_record() {
    let emulator = Emulator::new();

    // Several activities, so the log holds events inside one millisecond as well as
    // events milliseconds apart — the two cases a bound at millisecond resolution
    // has to get right.
    for name in ["bound-app-a", "bound-app-b", "bound-app-c"] {
        ok(
            &emulator,
            name,
            "CreateApplication",
            &[("ApplicationName", name)],
        )
        .await;
    }

    let all = ok(&emulator, "DescribeEvents", "DescribeEvents", &[]).await;
    let dates: Vec<String> = all
        .values_at("Events/member/EventDate")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !dates.is_empty(),
        "expected the activities above to be logged, got body {}",
        all.body
    );

    // Each row is one reported instant used as the inclusive lower bound: the event
    // it was read from must be reported under it, and nothing the report dates
    // before it may be.
    for bound in &dates {
        let case = format!("StartTime={bound}");
        let selected = ok(
            &emulator,
            &case,
            "DescribeEvents",
            &[("StartTime", bound.as_str())],
        )
        .await;
        let reported = selected.values_at("Events/member/EventDate");
        assert!(
            reported.iter().any(|date| date == bound),
            "case {case:?}: the event the bound was read from occurs on that instant, so \
             StartTime must select it, got {reported:?}"
        );
        let expected: Vec<&String> = dates
            .iter()
            .filter(|date| {
                crate::harness::instant(date, &case) >= crate::harness::instant(bound, &case)
            })
            .collect();
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: expected the {} events the report dates at or after it, got \
             {reported:?}",
            expected.len()
        );
    }
}
