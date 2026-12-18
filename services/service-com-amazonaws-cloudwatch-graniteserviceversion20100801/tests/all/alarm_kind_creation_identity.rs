// SPDX-License-Identifier: CC0-1.0

//! The creation identity a read reports for EVERY KIND of alarm this service holds.
//!
//! One rule, asserted over a table whose rows differ along the KIND of alarm — a metric alarm, a
//! composite alarm and a log alarm, the three `AlarmType` values this service stores — and along
//! the phase of the alarm's life the read happens in: every read of an alarm carries the
//! `CreationId` of the write that CREATED it, a uuid naming that write and the epoch
//! milliseconds it happened at ([`creation_identity_millis`]). It is the identity of the CREATE,
//! so a write that only replaces an existing alarm's configuration keeps it and an alarm deleted
//! and written again carries a new one.
//!
//! The metric-alarm row is the half `describe_alarms_creation_identity.rs` and
//! `alarm_read_projection.rs` already state; what this suite adds is that the rule is a rule
//! about an ALARM rather than about one kind of alarm, so the composite-alarm and log-alarm
//! readers answer with the same member the metric-alarm reader does.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, creation_identity_millis, described_alarm, ok, reported_creation_id, AlarmKind,
};

/// The three kinds of alarm the rule generalises over.
const KINDS: [AlarmKind; 3] = [AlarmKind::Metric, AlarmKind::Composite, AlarmKind::Log];

/// The `CreationId` `DescribeAlarms` reports for the alarm `name` of `kind`, failing `case`
/// unless the member is present and of the one form a creation identity of this service takes.
async fn creation_identity(
    router: &MultiServiceRouter,
    kind: AlarmKind,
    name: &str,
    case: &str,
) -> String {
    let alarm = described_alarm(router, kind, name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name:?}"));
    let reported = reported_creation_id(&alarm).map(str::to_string);
    assert!(
        reported
            .as_deref()
            .and_then(creation_identity_millis)
            .is_some(),
        "case {case:?}: expected a CreationId of the form <uuid>/<epoch-millis>, got \
         {reported:?} on {alarm}"
    );
    reported.unwrap_or_default()
}

#[tokio::test]
async fn every_kind_of_alarm_reports_the_creation_identity_of_the_write_that_created_it() {
    let mut identities: BTreeSet<String> = BTreeSet::new();

    for kind in KINDS {
        // One store per row, so a row's deletes cannot leave another row's alarms behind.
        let router = build_router();
        let case = kind.alarm_type();
        let name = format!("identity-{case}");

        kind.create(&router, &name, None).await;
        let created = creation_identity(&router, kind, &name, case).await;
        assert!(
            identities.insert(created.clone()),
            "case {case:?}: every alarm carries a creation identity of its own, got the \
             repeated {created:?}"
        );

        // A read is stable: the identity is the one the write minted, not one the read makes.
        let read_again = creation_identity(&router, kind, &name, case).await;
        assert_eq!(
            read_again, created,
            "case {case:?}: an alarm's creation identity is the same on every read"
        );

        // A write that REPLACES the alarm's configuration keeps it — this is the read cause 2
        // of the issue reaches, after a replacing write rather than after a create.
        kind.create(&router, &name, Some(false)).await;
        let replaced = creation_identity(&router, kind, &name, case).await;
        assert_eq!(
            replaced, created,
            "case {case:?}: a write that replaces an alarm's configuration keeps the identity \
             of the write that created it"
        );

        // And an alarm deleted and written again is CREATED again, so it carries a new one.
        ok(&router, "DeleteAlarms", &json!({"AlarmNames": [&name]})).await;
        assert!(
            described_alarm(&router, kind, &name).await.is_none(),
            "case {case:?}: the deleted alarm is gone"
        );
        kind.create(&router, &name, None).await;
        let recreated = creation_identity(&router, kind, &name, case).await;
        assert_ne!(
            recreated, created,
            "case {case:?}: an alarm created again after a delete carries a new creation \
             identity"
        );
        assert!(
            identities.insert(recreated.clone()),
            "case {case:?}: the re-created alarm's identity is its own, got the repeated \
             {recreated:?}"
        );
    }
}

#[tokio::test]
async fn one_read_reports_the_identity_of_every_alarm_it_lists() {
    // Every kind in ONE store, read by ONE call that asks for all three types: the member is
    // reported per alarm, so a read that spans the kinds carries one identity per alarm rather
    // than one for the kind the reader happened to start with.
    let router = build_router();
    for kind in KINDS {
        kind.create(&router, &format!("listed-{}", kind.alarm_type()), None)
            .await;
    }

    let body = ok(
        &router,
        "DescribeAlarms",
        &json!({"AlarmTypes": KINDS.map(AlarmKind::alarm_type)}),
    )
    .await;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for kind in KINDS {
        let listed = body
            .get(kind.member())
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            !listed.is_empty(),
            "case {:?}: expected the read to list the alarm of that kind, got {body}",
            kind.alarm_type()
        );
        for alarm in listed {
            let reported = reported_creation_id(&alarm).map(str::to_string);
            assert!(
                reported
                    .as_deref()
                    .and_then(creation_identity_millis)
                    .is_some(),
                "case {:?}: every listed alarm carries a CreationId of the form \
                 <uuid>/<epoch-millis>, got {reported:?} on {alarm}",
                kind.alarm_type()
            );
            assert!(
                seen.insert(reported.unwrap_or_default()),
                "case {:?}: no two alarms of one read share a creation identity, got {alarm}",
                kind.alarm_type()
            );
        }
    }
}
