// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant this service reports is stated to: ISO 8601 UTC with AT MOST a
//! thousandths fraction.
//!
//! THE RULE: Amazon EC2 Auto Scaling reports an instant to whole milliseconds — the precision
//! its own published documents carry (`"Time": "2016-09-30T19:00:36.414Z"`, the notification
//! this service's documentation shows a topic receiving) — so a timestamp member of a response
//! carries at most three fractional-second digits, never the finer remainder a clock reads. It
//! is a property of the SERVICE's rendering rather than of any one operation or member, so it
//! holds for every instant every read of this service reports; the conversion that applies it
//! is pinned over a table of instants beside the code that makes it
//! (`crate::state::to_date_time`).
//!
//! The rows below span the operations and members a client reads an instant off, each of them
//! an instant THIS SERVICE's clock set — so what a row asserts is the SHAPE of the value, the
//! instant itself being the clock's and not this suite's.

use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{borrowed, emulator, p, query, tag_values};

/// The launch source every group here is created from: a launch TEMPLATE, because no account
/// can create a launch configuration.
const LAUNCH_SOURCE: (&str, &str) = ("LaunchTemplate.LaunchTemplateName", "lt-1");

/// The zone every group here places its instances in.
const ZONE: (&str, &str) = ("AvailabilityZones.member.1", "us-west-2a");

/// The most fractional-second digits any instant this service reports may carry.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a row waits for the records the group owes before calling it a failure. A
/// BACKSTOP, not a wait: the loop below looks AGAIN until the group reports them.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The fractional-second digits of one reported instant, and `None` when it carries no
/// fraction at all — which an instant that landed on a whole second is written with.
///
/// The text is read as the wire carries it: `YYYY-MM-DDTHH:MM:SS[.fraction]Z`.
fn fraction_of(case: &str, reported: &str) -> Option<String> {
    let body = reported.strip_suffix('Z').unwrap_or_else(|| {
        panic!("case {case:?}: an instant this service reports ends in Z, got {reported:?}")
    });
    body.split_once('.')
        .map(|(_, fraction)| fraction.to_string())
}

/// Assert the shape of ONE reported instant: readable by a client, UTC, and carrying at most
/// [`MAX_FRACTIONAL_DIGITS`] fractional digits.
fn assert_reported_shape(case: &str, member: &str, reported: &str) {
    DateTime::from_str(reported, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} {reported:?} is not an instant a client can read: {error}")
    });
    if let Some(fraction) = fraction_of(case, reported) {
        assert!(
            fraction.len() <= MAX_FRACTIONAL_DIGITS
                && fraction.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected {member} to carry at most {MAX_FRACTIONAL_DIGITS} fractional \
             digits, got {reported:?}"
        );
    }
}

/// One row of the table: the operation a client reads, the members of its answer that carry an
/// instant, and how many of them the row requires to be there (so a row cannot pass by
/// reporting nothing at all).
struct Row {
    case: &'static str,
    action: &'static str,
    members: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "the group's own creation instant",
        action: "DescribeAutoScalingGroups",
        members: &["CreatedTime"],
    },
    Row {
        case: "the instants of the activities the group recorded",
        action: "DescribeScalingActivities",
        members: &["StartTime"],
    },
    Row {
        case: "the instants of the group's instance refreshes",
        action: "DescribeInstanceRefreshes",
        members: &["StartTime"],
    },
    Row {
        case: "the instant a scheduled action of the group runs at",
        action: "DescribeScheduledActions",
        members: &["StartTime", "Time"],
    },
];

/// Post one of the reads above for the group `name`.
async fn read(router: &MultiServiceRouter, action: &str, name: &str) -> String {
    let member = if action == "DescribeAutoScalingGroups" {
        "AutoScalingGroupNames.member.1"
    } else {
        "AutoScalingGroupName"
    };
    let (status, body) = query(router, action, &[(member, name)]).await;
    assert_eq!(
        status, 200,
        "{action} for {name:?} expected 200, got {status}: {body}"
    );
    body
}

/// RULE: every instant this service reports carries at most a thousandths fraction.
#[tokio::test]
async fn every_reported_instant_is_stated_at_millisecond_precision() {
    let (router, _engine) = emulator();
    let name = "asg-reported-instants";

    let create = vec![
        p("AutoScalingGroupName", name),
        p(LAUNCH_SOURCE.0, LAUNCH_SOURCE.1),
        p("MinSize", "0"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "1"),
        p(ZONE.0, ZONE.1),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&create)).await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    // One scheduled action and one instance refresh, so every row below has a record of its
    // own to report an instant off.
    let (status, body) = query(
        &router,
        "PutScheduledUpdateGroupAction",
        &[
            ("AutoScalingGroupName", name),
            ("ScheduledActionName", "later"),
            ("StartTime", "2031-06-01T00:00:00Z"),
            ("MinSize", "0"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "PutScheduledUpdateGroupAction expected 200, got {status}: {body}"
    );
    let (status, body) = query(
        &router,
        "StartInstanceRefresh",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "StartInstanceRefresh expected 200, got {status}: {body}"
    );

    for row in ROWS {
        let case = row.case;
        // The record the row reads is owed by the clock, so the row looks AGAIN until the
        // service reports at least one instant of it.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let body = read(&router, row.action, name).await;
            let reported: Vec<(&str, String)> = row
                .members
                .iter()
                .flat_map(|member| {
                    tag_values(&body, member)
                        .into_iter()
                        .map(move |value| (*member, value))
                })
                .collect();
            if !reported.is_empty() {
                for (member, value) in &reported {
                    assert_reported_shape(case, member, value);
                }
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {} to report an instant, got {body}",
                row.action
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}
