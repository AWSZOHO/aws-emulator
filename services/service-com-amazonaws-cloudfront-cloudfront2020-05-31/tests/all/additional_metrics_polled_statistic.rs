// SPDX-License-Identifier: CC0-1.0

//! WHICH STATISTIC a client polls each of a distribution's series with, and what that read
//! answers on each side of the monitoring-subscription gate.
//!
//! RULE: **a `GetMetricStatistics` read of one of a distribution's `AWS/CloudFront` series —
//! dimensioned by its own `DistributionId` beside `Region=Global` — answers, for every period
//! the series holds observations in, EXACTLY the statistics the request named and no others,
//! whether it named one basic statistic alone, several together, or percentiles through
//! `ExtendedStatistics`; and it answers NO datapoint at all, at any of those forms, for a series
//! that distribution does not publish — the DEFAULT per-distribution series being published
//! whatever its monitoring subscription says and the ADDITIONAL ones exactly while that
//! subscription carries
//! `RealtimeMetricsSubscriptionConfig$RealtimeMetricsSubscriptionStatus` `Enabled`.**
//!
//! The sibling suites over these series read every one of them through ONE fixed form — the
//! basic triple `SampleCount`/`Sum`/`Average` — and `additional_metrics_shared_minute_differential`
//! pins that twin distributions driven together report the same minute. Neither says what a
//! read naming a SINGLE statistic answers, which is how a dashboard actually polls: a counter is
//! watched with `Sum`, a rate with `Average`, a latency with a percentile, each on its own. A
//! client comparing a subscribed distribution against an unsubscribed twin polls each series
//! that way and has to find, for ONE and the same minute, every statistic it polled on the
//! subscribed side AND the always-on ones on the control — so a read that answers nothing
//! because the caller asked for one statistic rather than three, or that answers a statistic the
//! caller did not ask for, leaves that comparison unreachable just as a withheld series would.
//!
//! The rows differ along the form the read names: each basic statistic the modelled enumerated
//! type takes, alone and in combination, and percentiles beside each other. They cross both
//! sides of the gate — a distribution carrying an `Enabled` subscription and an identical twin
//! carrying none, fronting the same origin under the same cache policy and driven with the SAME
//! requests at the same moments, so the only thing that can differ between what the two report
//! is the opt-in.
//!
//! No row states a count or a rate of its own: every expected value is derived from the statuses
//! the edge actually answered that side's viewer requests with.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::edge_metrics;
use smithy_server_runtime::MultiServiceRouter;

// The readers, the create, the subscription call and the viewer harness the sibling suites
// already own: one definition of a `ListMetrics` filter, of the distribution both sides are
// created from, and of the emulator carrying this service beside CloudWatch on one engine — so
// the suites over these series cannot drift apart.
use crate::additional_metrics_gating::listed;
use crate::distribution_lifecycle::awaited_deployment;
use crate::edge_additional_metrics::{created, subscribe};
use crate::edge_request_metrics::{
    cloudwatch, dimensions, emulator, now_secs, view, window, PERIOD,
};

/// The `RealtimeMetricsSubscriptionStatus` value that BUYS the additional series. Asserted below
/// to be one of the modelled values, so this suite cannot drive a flag the model does not have.
const ENABLED: &str = "Enabled";

/// Every basic statistic a read can name, and so every member of a `Datapoint` that carries one:
/// the values of the modelled enumerated type `Statistic`
/// (`smithy_query(query="shape",shape="Statistic")`), which are also the members `Datapoint`
/// declares for them beside its `ExtendedStatistics` map.
const BASIC_STATISTICS: [&str; 5] = ["SampleCount", "Average", "Sum", "Minimum", "Maximum"];

/// The member a read's percentiles are answered in (`Datapoint$ExtendedStatistics`, "the
/// percentile statistic for the data point").
const EXTENDED_STATISTICS: &str = "ExtendedStatistics";

/// The status CloudFront answers a method the cache behaviour does not allow with, and whose own
/// rate is one of the gated series.
const REFUSED_STATUS: u16 = 403;

/// What one viewer request contributes to the request counter: "one observation of 1 per
/// request", so the counter's smallest and largest observation in any period are both this.
const COUNTED_PER_REQUEST: f64 = 1.0;

/// How close a folded percentage has to be to the share it is a percentage of: both sides are
/// computed in floating point out of the same whole counts, so the slack only absorbs the last
/// bit of a division.
const TOLERANCE: f64 = 1e-9;

/// The form a read names the statistics it wants in: the either/or pair
/// `GetMetricStatisticsInput$Statistics` and `$ExtendedStatistics`.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// Basic statistics, named by the values of the `Statistic` enumerated type.
    Basic(&'static [&'static str]),
    /// Percentiles, named as `ExtendedStatistics` spells them.
    Percentiles(&'static [&'static str]),
}

impl Form {
    /// Whether a `Datapoint` answering this read carries `member`.
    fn names(self, member: &str) -> bool {
        match self {
            Form::Basic(statistics) => statistics.contains(&member),
            Form::Percentiles(_) => member == EXTENDED_STATISTICS,
        }
    }
}

/// One poll a client makes: a series, and the form it reads that series with.
#[derive(Debug)]
struct Poll {
    metric: &'static str,
    form: Form,
}

impl Poll {
    /// Whether this series is one the monitoring subscription gates, derived from the publisher's
    /// own list rather than restated here.
    fn gated(&self) -> bool {
        edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS.contains(&self.metric)
    }

    /// A name that says which poll this is.
    fn case(&self) -> String {
        format!("{} read as {:?}", self.metric, self.form)
    }
}

/// The series whose rate is the share of a distribution's answers that carried `status`, named by
/// the status rather than by a string written here ([`edge_metrics::STATUS_ERROR_RATE_METRICS`]).
fn status_rate_metric(status: u16) -> &'static str {
    edge_metrics::STATUS_ERROR_RATE_METRICS
        .iter()
        .find(|(code, _)| *code == status)
        .map(|(_, metric)| *metric)
        .unwrap_or_else(|| panic!("{status} is a status CloudFront reports a rate of its own for"))
}

/// The polls: each series read the way a dashboard watches it, and each basic statistic named
/// alone as well as beside the others.
fn polls() -> Vec<Poll> {
    vec![
        // A counter, summed — and the same counter read at each other basic statistic on its own.
        Poll {
            metric: edge_metrics::REQUESTS_METRIC,
            form: Form::Basic(&["Sum"]),
        },
        Poll {
            metric: edge_metrics::REQUESTS_METRIC,
            form: Form::Basic(&["SampleCount"]),
        },
        Poll {
            metric: edge_metrics::REQUESTS_METRIC,
            form: Form::Basic(&["Minimum", "Maximum"]),
        },
        // A class rate, averaged: the always-on series a control's traffic fills.
        Poll {
            metric: edge_metrics::FOUR_XX_ERROR_RATE_METRIC,
            form: Form::Basic(&["Average"]),
        },
        // The gated series, each read as a dashboard watches it.
        Poll {
            metric: edge_metrics::CACHE_HIT_RATE_METRIC,
            form: Form::Basic(&["Average"]),
        },
        Poll {
            metric: edge_metrics::CACHE_HIT_RATE_METRIC,
            form: Form::Basic(&BASIC_STATISTICS),
        },
        Poll {
            metric: status_rate_metric(REFUSED_STATUS),
            form: Form::Basic(&["Average"]),
        },
        Poll {
            metric: edge_metrics::ORIGIN_LATENCY_METRIC,
            form: Form::Percentiles(&["p90"]),
        },
        Poll {
            metric: edge_metrics::ORIGIN_LATENCY_METRIC,
            form: Form::Percentiles(&["p50", "p99"]),
        },
    ]
}

/// One viewer request both sides are driven with, and the status the edge answers it with — a
/// check that the burst drove the traffic it meant to, never where an expectation comes from.
struct Step {
    method: &'static str,
    path: &'static str,
    status: u16,
}

/// The burst each side is driven with: a read the origin answers, the same read again (which the
/// edge cache holds, so the hit rate has a hit), a read of an object the origin does not hold,
/// and a method the cache behaviour does not allow, which CloudFront refuses itself.
fn burst() -> [Step; 4] {
    [
        Step {
            method: "GET",
            path: "/2020-05-31/distribution",
            status: 200,
        },
        Step {
            method: "GET",
            path: "/2020-05-31/distribution",
            status: 200,
        },
        Step {
            method: "GET",
            path: "/2020-05-31/distribution/E0NOSUCHDISTRIB",
            status: 404,
        },
        Step {
            method: "DELETE",
            path: "/2020-05-31/distribution",
            status: REFUSED_STATUS,
        },
    ]
}

/// One `GetMetricStatistics` read of one series in one form, answering the raw `Datapoints` list:
/// what a client sees, emptiness included.
async fn polled(
    router: &MultiServiceRouter,
    case: &str,
    distribution_id: &str,
    poll: &Poll,
    at: f64,
) -> Vec<Value> {
    let (start, end) = window(at);
    let mut request = json!({
        "Namespace": edge_metrics::NAMESPACE,
        "MetricName": poll.metric,
        "Dimensions": dimensions(distribution_id),
        "StartTime": start,
        "EndTime": end,
        "Period": PERIOD,
    });
    match poll.form {
        Form::Basic(statistics) => request["Statistics"] = json!(statistics),
        Form::Percentiles(percentiles) => request["ExtendedStatistics"] = json!(percentiles),
    }
    let answered = cloudwatch(router, case, "GetMetricStatistics", &request).await;
    answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Assert that every datapoint of `answered` carries exactly the statistics `poll` named.
fn assert_only_what_was_named(case: &str, poll: &Poll, answered: &[Value]) {
    for point in answered {
        for member in BASIC_STATISTICS
            .iter()
            .copied()
            .chain(std::iter::once(EXTENDED_STATISTICS))
        {
            let carried = !point[member].is_null();
            assert_eq!(
                carried,
                poll.form.names(member),
                "case {case:?}: a datapoint carries the statistics the read named and no others, \
                 so {member} must be {}, got {point:?}",
                if poll.form.names(member) {
                    "answered"
                } else {
                    "absent"
                }
            );
        }
        if let Form::Percentiles(percentiles) = poll.form {
            for percentile in percentiles {
                let measured = point[EXTENDED_STATISTICS][*percentile].as_f64();
                assert!(
                    measured.is_some_and(|value| value >= 0.0 && value.is_finite()),
                    "case {case:?}: expected a measured {percentile}, got {point:?}"
                );
            }
        }
    }
}

/// The minutes `answered` holds a datapoint for: "the time stamp used for the data point"
/// (`Datapoint$Timestamp`), which for a read at this period is the start of the minute the
/// datapoint folds.
fn minutes(case: &str, answered: &[Value]) -> BTreeSet<i64> {
    answered
        .iter()
        .map(|point| {
            let stamp = point["Timestamp"].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}: every datapoint carries its instant, got {point:?}")
            });
            let period = PERIOD as f64;
            assert!(
                (stamp / period).fract() == 0.0,
                "case {case:?}: a period-{PERIOD} read is answered on the minute grid, got a \
                 datapoint stamped {stamp}"
            );
            (stamp / period) as i64
        })
        .collect()
}

/// One statistic of a read, folded across every minute it answered: the sum of that member over
/// the read's datapoints. Which minutes the traffic fell in is the clock's business, so what a
/// side can be compared against the requests it served is the fold.
fn folded(answered: &[Value], member: &str) -> f64 {
    answered
        .iter()
        .map(|point| point[member].as_f64().unwrap_or_default())
        .sum()
}

#[tokio::test]
async fn each_series_answers_the_statistics_a_poll_names_and_the_subscription_decides_which_series_answer_at_all(
) {
    // The flag this suite calls the buying one is a value of the modelled enumerated type.
    assert!(
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES.contains(&ENABLED),
        "expected {ENABLED:?} to be one of the modelled values, which are {:?}",
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES
    );

    let router = emulator();

    // Twins over one origin under one cache policy: both are created first, so the clock owes
    // them their deployment while the suite waits for the CONDITION of each.
    let (subscribed_id, subscribed_domain) = created(&router, "polled-statistic-subscribed").await;
    let (control_id, control_domain) = created(&router, "polled-statistic-control").await;
    awaited_deployment(&router, "the subscribed distribution", &subscribed_id).await;
    awaited_deployment(&router, "the control", &control_id).await;
    subscribe(
        &router,
        "the subscribed distribution",
        &subscribed_id,
        Some(ENABLED),
    )
    .await;

    // ONE burst, INTERLEAVED request by request, so neither side is served in a minute the other
    // was not. Every expected value below is derived from the statuses collected here.
    let at = now_secs();
    let mut subscribed_answers: Vec<u16> = Vec::new();
    let mut control_answers: Vec<u16> = Vec::new();
    for (index, step) in burst().iter().enumerate() {
        for (which, domain, answers) in [
            (
                "the subscribed distribution",
                &subscribed_domain,
                &mut subscribed_answers,
            ),
            ("the control", &control_domain, &mut control_answers),
        ] {
            let (status, _bytes) = view(&router, step.method, domain, step.path).await;
            assert_eq!(
                status, step.status,
                "case {which:?} (request {index}): expected the edge to answer {} {} with {}, got \
                 {status}",
                step.method, step.path, step.status
            );
            answers.push(status);
        }
    }

    // What the recorded answers say the always-on series must hold for a side.
    let requests = subscribed_answers.len() as f64;
    assert_eq!(
        control_answers.len() as f64,
        requests,
        "both sides are driven with the same burst, got {subscribed_answers:?} against \
         {control_answers:?}"
    );
    let client_errors = control_answers
        .iter()
        .filter(|status| (400..500).contains(*status))
        .count() as f64;
    assert!(
        client_errors > 0.0,
        "this burst must answer an error class so a rate has something to be a rate of, got \
         {control_answers:?}"
    );

    // The minutes the barrier's own polls hold a datapoint in: the subscribed side's gated series
    // and the control's always-on ones, which is the set a client comparing the two reads.
    let mut barrier: Vec<(String, BTreeSet<i64>)> = Vec::new();

    for poll in polls() {
        let case = poll.case();

        // The SUBSCRIBED side publishes every series, so every poll of it answers — and answers
        // exactly the statistics it named.
        let subscribed = polled(&router, &case, &subscribed_id, &poll, at).await;
        assert!(
            !subscribed.is_empty(),
            "case {case:?}: a distribution publishing this series answers the statistics a poll \
             names, got {subscribed:?}"
        );
        assert_only_what_was_named(&case, &poll, &subscribed);
        let served_minutes = minutes(&case, &subscribed);

        // The CONTROL publishes only the default series: a poll of one of those answers in the
        // same form, and a poll of a gated one answers nothing whichever form it names.
        let control = polled(&router, &case, &control_id, &poll, at).await;
        if poll.gated() {
            assert!(
                control.is_empty(),
                "case {case:?}: a distribution carrying no monitoring subscription answers no \
                 datapoint of a gated series at any statistic, got {control:?}"
            );
            barrier.push((format!("the subscribed distribution: {case}"), served_minutes));
        } else {
            assert!(
                !control.is_empty(),
                "case {case:?}: a default series is published whatever the subscription says, got \
                 {control:?}"
            );
            assert_only_what_was_named(&case, &poll, &control);
            barrier.push((format!("the control: {case}"), minutes(&case, &control)));
        }

        // What a client LISTS agrees with what it can read, on both sides.
        for (which, id, publishes) in [
            ("the subscribed distribution", &subscribed_id, true),
            ("the control", &control_id, !poll.gated()),
        ] {
            let series = listed(&router, &case, id, poll.metric).await;
            assert_eq!(
                series.len(),
                usize::from(publishes),
                "case {case:?} ({which}): a series is listed exactly where it is published, got \
                 {series:?}"
            );
        }
    }

    // The always-on series reproduce what each side's edge answered, read at the ONE statistic a
    // client watches each of them with.
    for (which, id, answers) in [
        (
            "the subscribed distribution",
            &subscribed_id,
            &subscribed_answers,
        ),
        ("the control", &control_id, &control_answers),
    ] {
        let counter = Poll {
            metric: edge_metrics::REQUESTS_METRIC,
            form: Form::Basic(&["Sum"]),
        };
        let counted = polled(&router, which, id, &counter, at).await;
        assert_eq!(
            folded(&counted, "Sum"),
            answers.len() as f64,
            "case {which:?}: every answer the edge served is counted once, got {counted:?} for \
             {answers:?}"
        );
        let extremes = Poll {
            metric: edge_metrics::REQUESTS_METRIC,
            form: Form::Basic(&["Minimum", "Maximum"]),
        };
        for point in polled(&router, which, id, &extremes, at).await {
            for member in ["Minimum", "Maximum"] {
                assert_eq!(
                    point[member].as_f64(),
                    Some(COUNTED_PER_REQUEST),
                    "case {which:?}: the counter observes {COUNTED_PER_REQUEST} per request, so \
                     its {member} in a period is that, got {point:?}"
                );
            }
        }
        let rate = Poll {
            metric: edge_metrics::FOUR_XX_ERROR_RATE_METRIC,
            form: Form::Basic(&["SampleCount", "Sum", "Average"]),
        };
        let held = polled(&router, which, id, &rate, at).await;
        let observed = folded(&held, "SampleCount");
        let expected = 100.0
            * answers
                .iter()
                .filter(|status| (400..500).contains(*status))
                .count() as f64
            / answers.len() as f64;
        assert_eq!(
            observed,
            answers.len() as f64,
            "case {which:?}: a class rate is observed by every answer, got {held:?}"
        );
        assert!(
            (folded(&held, "Sum") / observed - expected).abs() < TOLERANCE,
            "case {which:?}: expected a 4xx rate of {expected} for {answers:?}, got {held:?}"
        );
    }

    // THE DIFFERENTIAL: the burst was interleaved, so a client polling each series with its own
    // statistic finds ONE minute whose datapoints it can read together — the subscribed side's
    // gated series beside the control's always-on ones. Without such a minute it is left
    // comparing minutes that saw different traffic.
    let shared: BTreeSet<i64> = barrier
        .iter()
        .map(|(_, held)| held.clone())
        .reduce(|left, right| left.intersection(&right).copied().collect())
        .unwrap_or_default();
    assert!(
        !shared.is_empty(),
        "the polls a client compares the two sides with must share a minute, got {barrier:?}"
    );

    // And in that shared minute the gate still holds: the control's gated series are absent
    // there as everywhere, which is the claim the differential exists to make.
    for poll in polls().iter().filter(|poll| poll.gated()) {
        let case = poll.case();
        let control = polled(&router, &case, &control_id, poll, at).await;
        assert!(
            minutes(&case, &control).is_disjoint(&shared),
            "case {case:?}: the shared minute {shared:?} holds nothing of the control's gated \
             series, got {control:?}"
        );
    }
}
