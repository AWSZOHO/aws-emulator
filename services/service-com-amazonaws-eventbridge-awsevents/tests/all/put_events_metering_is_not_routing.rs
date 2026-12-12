// SPDX-License-Identifier: CC0-1.0

//! What EventBridge's ingestion METERING counts, read beside what its ROUTING
//! counters count over the same calls: `GetMetricStatistics` on the `AWS/Events`
//! namespace, with CloudWatch mounted beside EventBridge on one engine.
//!
//! The RULE asserted here: the metering counters of an ingestion API count the ASK
//! made of that API — one occurrence per call, one per entry the call carried and
//! one per entry it refused — so they do not move with what the published events
//! were ROUTED to: a call whose events matched no rule, one whose events matched
//! one rule and one whose events matched several are each one call carrying its own
//! entries, while the matched rules' own counters count every match. The two
//! families are told apart by their dimensions as well: the metering counters
//! belong to the account and the Region and to no bus and no rule, so a read naming
//! a rule finds no datapoint for them at all ("CloudWatch treats each unique
//! combination of dimensions as a separate metric",
//! `GetMetricStatistics$Dimensions`), where the same read finds the matched rule's
//! own matches.
//!
//! This is the property a metering counter published from the routing pass would
//! break: counting a call once per matched rule reads to a client as a publisher
//! making as many calls, or sending as many entries, as its bus happens to have
//! rules — which is why the rows differ along HOW MANY RULES match each published
//! event (none, one, three), beside how many entries the call carries and how many
//! of them the service refuses.
//!
//! The series this reads, the entries a call carries and how long a counter is
//! looked for are the `put_events_metering` suite's — the one that owns the metering
//! family and asserts each counter's value and its exact undimensioned identity —
//! so the two suites cannot disagree about what the counters are called. The
//! routing counters are the crate's own published constants, which the suites that
//! own them assert.
//!
//! The harness (the router with EventBridge, CloudWatch and the target services on
//! one engine) is the one `target_dispatch` owns.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    MATCHED_EVENTS_METRIC, TRIGGERED_RULES_METRIC,
};

use crate::put_events_metering::{
    published_entry, reserved_source_entry, POLL_INTERVAL, PUT_EVENTS, READ_BUDGET,
};
use crate::target_dispatch::{
    account_dimensions, emulator, events, metric_sum_over, rule_name_dimensions, Emulator, SOURCE,
};

/// One row: how many rules of the default bus match every accepted entry, and what
/// the one call carries.
struct Row {
    case: &'static str,
    /// The rules the row creates, each matching every accepted entry.
    rules: &'static [&'static str],
    /// How many entries naming an event the call carries.
    accepted: usize,
    /// How many entries the call carries that the service refuses — an entry
    /// claiming the reserved source namespace, which is routed nowhere.
    refused: usize,
}

impl Row {
    /// Every entry of this row's call: the accepted ones, then the refused ones.
    fn entries(&self) -> Vec<Value> {
        (0..self.accepted)
            .map(|index| published_entry(None, &format!("e-{index}")))
            .chain((0..self.refused).map(|_| reserved_source_entry()))
            .collect()
    }

    /// How many matches the row's call makes: every rule matches every accepted
    /// entry, and a refused entry is routed nowhere.
    fn matches(&self) -> f64 {
        let matches = self.rules.len() * self.accepted;
        f64::from(u32::try_from(matches).unwrap_or(u32::MAX))
    }
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one entry, no rule on the bus: nothing is routed",
            rules: &[],
            accepted: 1,
            refused: 0,
        },
        Row {
            case: "two entries, one rule matching each of them",
            rules: &["only"],
            accepted: 2,
            refused: 0,
        },
        Row {
            case: "three entries, one of them refused, three rules matching each accepted one",
            rules: &["first", "second", "third"],
            accepted: 2,
            refused: 1,
        },
    ]
}

/// Create a rule on the default bus whose `EventPattern` selects the source the
/// accepted entries name. It carries no target: a match is counted because the
/// pattern selected the event, not because anything was delivered.
async fn given_rule(emulator: &Emulator, case: &str, name: &str) {
    let (status, body) = events(
        emulator,
        "PutRule",
        &json!({
            "Name": name,
            "EventPattern": json!({ "source": [SOURCE] }).to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: PutRule answered {status} {body}");
}

/// Make the row's ONE `PutEvents` call, asserting it was answered and that its
/// answer accounts for the entries the row carried.
async fn publish(emulator: &Emulator, case: &str, row: &Row, entries: &[Value]) {
    let (status, body) = events(emulator, "PutEvents", &json!({ "Entries": entries })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents answered {status} {body}"
    );
    assert_eq!(
        body["Entries"].as_array().map_or(0, Vec::len),
        entries.len(),
        "case {case:?}: expected one answered row per entry, got {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(row.refused),
        "case {case:?}: expected {} refused entr(ies), got {body}",
        row.refused
    );
}

/// Look for the call counter and the account's match counter until both account for
/// what the call owes them, so a count still being written is looked for again
/// rather than read as missing.
async fn settled(emulator: &Emulator, case: &str, matches: f64) {
    let deadline = Instant::now() + READ_BUDGET;
    loop {
        let calls = metric_sum_over(emulator, PUT_EVENTS.calls, &account_dimensions()).await;
        let matched = metric_sum_over(emulator, MATCHED_EVENTS_METRIC, &account_dimensions()).await;
        if (calls >= 1.0 && matched >= matches) || Instant::now() >= deadline {
            assert_eq!(
                (calls, matched),
                (1.0, matches),
                "case {case:?}: expected the account to hold one metered call and {matches} \
                 match(es), got {calls} and {matched}"
            );
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn the_ingestion_counters_count_the_call_rather_than_what_it_was_routed_to() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        for rule in row.rules {
            given_rule(&emulator, case, rule).await;
        }
        let entries = row.entries();
        publish(&emulator, case, &row, &entries).await;

        let matches = row.matches();
        settled(&emulator, case, matches).await;

        // The metering counters account for the ASK: one call, every entry it
        // carried — refused ones included, since the call carried them — and the
        // ones it refused. However many rules matched.
        let carried = f64::from(u32::try_from(entries.len()).unwrap_or(u32::MAX));
        let refused = f64::from(u32::try_from(row.refused).unwrap_or(u32::MAX));
        for (metric, want) in [
            (PUT_EVENTS.calls, 1.0),
            (PUT_EVENTS.entries, carried),
            (PUT_EVENTS.failed, refused),
        ] {
            let got = metric_sum_over(&emulator, metric, &account_dimensions()).await;
            assert_eq!(
                got, want,
                "case {case:?}: expected {metric} to account for {want}, got {got}"
            );
        }

        // What the ROUTING counters hold over the very same call is the matches
        // themselves, which is the count that moves with the bus's rules.
        for metric in [MATCHED_EVENTS_METRIC, TRIGGERED_RULES_METRIC] {
            let got = metric_sum_over(&emulator, metric, &account_dimensions()).await;
            assert_eq!(
                got, matches,
                "case {case:?}: expected {metric} to account for {matches} match(es), got {got}"
            );
        }

        // And the two families are told apart by their dimensions: each rule's own
        // matches are read under its name, where the metering counters hold nothing
        // at all.
        let accepted = f64::from(u32::try_from(row.accepted).unwrap_or(u32::MAX));
        for rule in row.rules {
            let dimensions = rule_name_dimensions(rule);
            let got = metric_sum_over(&emulator, MATCHED_EVENTS_METRIC, &dimensions).await;
            assert_eq!(
                got, accepted,
                "case {case:?}: expected rule {rule:?} to have matched {accepted} event(s), \
                 got {got}"
            );
            for metric in [PUT_EVENTS.calls, PUT_EVENTS.entries, PUT_EVENTS.failed] {
                let got = metric_sum_over(&emulator, metric, &dimensions).await;
                assert_eq!(
                    got, 0.0,
                    "case {case:?}: expected {metric} read under rule {rule:?} to answer \
                     nothing, got {got}"
                );
            }
        }
    }
}
