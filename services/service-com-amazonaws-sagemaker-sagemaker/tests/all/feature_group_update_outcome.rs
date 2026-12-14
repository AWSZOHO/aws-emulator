// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the OUTCOME of an `UpdateFeatureGroup`, as
//! `DescribeFeatureGroup` reports it in `LastUpdateStatus`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.
//!
//! The RULES under test, asserted over a TABLE of updates rather than one recorded call:
//!
//! * a feature group no update has been made to reports NO `LastUpdateStatus` — the member
//!   is a fact about an update that happened;
//! * every accepted `UpdateFeatureGroup` records one, whichever of the operation's three
//!   update members the request stated: the group reports a `LastUpdateStatus` whose
//!   `Status` is a member of the modelled enum from the moment the update is accepted, the
//!   clock settles it to the successful outcome, and every later read still reports that
//!   outcome — so a client polling for the asynchronous update converges;
//! * the asynchrony is documented of the member that changes the group's SCHEMA and of no
//!   other, so an update that only changes a setting of the group reports the successful
//!   outcome from the accepted call on;
//! * the update the outcome reports on is the one that was applied: the change itself is
//!   readable through the same describe.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};

/// `LastUpdateStatusValue`'s members, from the model's own value list
/// (`smithy_query(query="shape",shape="LastUpdateStatusValue")`). An accepted update may
/// report any of them; which one the clock settles it in is the rule below.
const LAST_UPDATE_STATUS_VALUES: [&str; 3] = ["Successful", "Failed", "InProgress"];

/// The outcome the clock owes an update this service ACCEPTED: every update it cannot apply
/// is refused synchronously, so an accepted one lands.
const SUCCESSFUL: &str = "Successful";

/// A `CreateFeatureGroup` body for `name` that keeps an online store, so every one of the
/// operation's three update members applies to it.
fn create_body(name: &str) -> Value {
    json!({
        "FeatureGroupName": name,
        "RecordIdentifierFeatureName": "customer-id",
        "EventTimeFeatureName": "event-time",
        "FeatureDefinitions": [
            { "FeatureName": "customer-id", "FeatureType": "String" },
            { "FeatureName": "event-time", "FeatureType": "String" },
        ],
        "OnlineStoreConfig": { "EnableOnlineStore": true },
    })
}

/// `DescribeFeatureGroup` for `name`.
async fn describe(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok("DescribeFeatureGroup", &json!({ "FeatureGroupName": name }))
        .await
}

/// The `LastUpdateStatus.Status` a describe reports, or `None` where the member is absent.
fn last_update_status(described: &Value) -> Option<String> {
    described
        .get("LastUpdateStatus")
        .map(|status| str_field(status, "Status"))
}

/// Look again at the group `name` until `member` reads `value`, answering that last read.
///
/// The wait is on the CONDITION rather than on a span: the loop looks again until the clock
/// has settled what it owes, or until a deadline far longer than the span the state gives
/// that transition has passed.
async fn poll_until(emulator: &Emulator, case: &str, name: &str, reading: Reading) -> Value {
    /// Far longer than the spans the state gives a feature group's provisioning and its
    /// update, so a loaded host still settles well inside it.
    const SETTLED_DEADLINE: Duration = Duration::from_secs(120);
    /// How often the poll looks again. Only the loop's condition decides when it stops.
    const POLL_INTERVAL: Duration = Duration::from_millis(20);

    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let described = describe(emulator, name).await;
        let read = match reading {
            Reading::Status(_) => Some(str_field(&described, "FeatureGroupStatus")),
            Reading::LastUpdateStatus(_) => last_update_status(&described),
        };
        if read.as_deref() == Some(reading.expected()) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the group {name} must reach {expected:?}, last read {described:?}",
            expected = reading.expected()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What [`poll_until`] waits for: a `FeatureGroupStatus`, or the `Status` of the group's
/// `LastUpdateStatus`.
#[derive(Debug, Clone, Copy)]
enum Reading {
    Status(&'static str),
    LastUpdateStatus(&'static str),
}

impl Reading {
    fn expected(self) -> &'static str {
        match self {
            Self::Status(expected) | Self::LastUpdateStatus(expected) => expected,
        }
    }
}

/// RULE: `LastUpdateStatus` reports the outcome of the LAST update made to a feature group:
/// absent until one has been made, a member of the modelled `LastUpdateStatusValue` from the
/// moment an update is accepted, settled by the clock into the successful outcome, and still
/// reported by every later read — whichever of the operation's three update members the
/// request stated. An update of a group SETTING, which the model documents no asynchrony
/// for, reports the successful outcome from the accepted call on.
#[tokio::test]
async fn an_accepted_update_reports_its_outcome_until_the_group_is_updated_again() {
    // Rows differ along what the rule generalises over: which update member the request
    // states, what that member changes about the group, and whether the model documents the
    // change as asynchronous (so the outcome is the clock's) or not (so the accepted call
    // has already applied it).
    let cases: [(&str, Value, Option<&str>); 4] = [
        (
            "features-added",
            json!({
                "FeatureAdditions": [{ "FeatureName": "loyalty_tier", "FeatureType": "String" }],
            }),
            // "It takes some time after you've made a valid request for Feature Store to
            // update the feature group": either of the two values is correct right after the
            // call, and which one this read sees depends only on how long it took.
            None,
        ),
        (
            "a-default-ttl-set-on-the-online-store",
            json!({ "OnlineStoreConfig": { "TtlDuration": { "Unit": "Days", "Value": 7 } } }),
            Some(SUCCESSFUL),
        ),
        (
            "the-throughput-switched-to-provisioned",
            json!({
                "ThroughputConfig": {
                    "ThroughputMode": "Provisioned",
                    "ProvisionedReadCapacityUnits": 10,
                    "ProvisionedWriteCapacityUnits": 5,
                },
            }),
            Some(SUCCESSFUL),
        ),
        (
            "the-throughput-left-on-demand",
            json!({ "ThroughputConfig": { "ThroughputMode": "OnDemand" } }),
            Some(SUCCESSFUL),
        ),
    ];

    for (case, update, straight_away) in cases {
        let emulator = Emulator::new();
        let name = "customer-features";
        emulator
            .ok("CreateFeatureGroup", &create_body(name))
            .await;

        // Before any update: the member is a fact about an update that happened, and none
        // has — on a group still being provisioned and on the provisioned group alike.
        let creating = describe(&emulator, name).await;
        assert_eq!(
            creating.get("LastUpdateStatus"),
            None,
            "case {case}: a group no update has been made to reports no LastUpdateStatus, \
             got {creating:?}"
        );
        let created = poll_until(&emulator, case, name, Reading::Status("Created")).await;
        assert_eq!(
            created.get("LastUpdateStatus"),
            None,
            "case {case}: provisioning a group is not an update to it, got {created:?}"
        );

        let mut body = update.clone();
        body.as_object_mut()
            .expect("a JSON object of update members")
            .insert("FeatureGroupName".to_string(), json!(name));
        emulator.ok("UpdateFeatureGroup", &body).await;

        // From the accepted update on, the member is reported: which of the modelled values
        // it carries depends only on whether the clock has settled the update yet.
        let accepted = describe(&emulator, name).await;
        let reported = last_update_status(&accepted).unwrap_or_else(|| {
            panic!("case {case}: an updated group reports a LastUpdateStatus, got {accepted:?}")
        });
        assert!(
            LAST_UPDATE_STATUS_VALUES.contains(&reported.as_str()),
            "case {case}: LastUpdateStatus.Status is a member of LastUpdateStatusValue, got \
             {reported:?}"
        );
        if let Some(expected) = straight_away {
            assert_eq!(
                reported, expected,
                "case {case}: an update the accepted call itself applied reports its outcome \
                 straight away, got {accepted:?}"
            );
        }
        assert_eq!(
            accepted
                .get("LastUpdateStatus")
                .and_then(|status| status.get("FailureReason")),
            None,
            "case {case}: an update this service accepted reports no FailureReason, got \
             {accepted:?}"
        );

        // The outcome the clock owes, which a polling client waits for.
        let settled = poll_until(
            &emulator,
            case,
            name,
            Reading::LastUpdateStatus(SUCCESSFUL),
        )
        .await;
        // The update the outcome reports on is the one that was applied: the change itself
        // is readable through the same describe.
        for (member, stated) in update.as_object().expect("a JSON object of update members") {
            let read_back = match member.as_str() {
                // The features the update added are appended to the group's schema.
                "FeatureAdditions" => {
                    let definitions = settled
                        .get("FeatureDefinitions")
                        .and_then(Value::as_array)
                        .unwrap_or_else(|| panic!("case {case}: a FeatureDefinitions list"));
                    stated
                        .as_array()
                        .expect("a FeatureAdditions list")
                        .iter()
                        .all(|addition| definitions.contains(addition))
                }
                // The default TTL the update set is the one the online store now carries.
                "OnlineStoreConfig" => {
                    settled
                        .get("OnlineStoreConfig")
                        .and_then(|config| config.get("TtlDuration"))
                        == stated.get("TtlDuration")
                }
                // The mode the update switched to is the one the group now runs under.
                _ => {
                    settled
                        .get("ThroughputConfig")
                        .and_then(|config| config.get("ThroughputMode"))
                        == stated.get("ThroughputMode")
                }
            };
            assert!(
                read_back,
                "case {case}: the {member} the update stated ({stated}) is readable back, \
                 got {settled:?}"
            );
        }

        // The outcome is not spent by being read: every later read still reports it, which
        // is what lets a client confirm the update long after it landed.
        let reread = describe(&emulator, name).await;
        assert_eq!(
            last_update_status(&reread).as_deref(),
            Some(SUCCESSFUL),
            "case {case}: the outcome of the last update is reported by every later read, \
             got {reread:?}"
        );
    }
}
