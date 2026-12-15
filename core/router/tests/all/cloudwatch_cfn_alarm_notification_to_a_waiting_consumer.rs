// SPDX-License-Identifier: CC0-1.0

//! The alarm notification a consumer is ALREADY WAITING for when the alarm moves: a long-polling
//! `ReceiveMessage` in flight at the moment the deployed alarm is forced is the call that is handed
//! the notification.
//!
//! The RULE under test: **a metric alarm moved into `ALARM` executes the `AlarmActions` configured
//! for that state, so an SNS topic ARN among them is published the alarm's notification and the
//! topic hands it to every confirmed subscription, reaching whoever is consuming that queue —
//! including a consumer whose long-polling receive was already in flight when the alarm moved,
//! which is answered with the notification rather than left to a later call — and reaching nobody
//! subscribed to a topic whose access policy withholds the publish, whose consumer waits out its
//! whole poll and is handed nothing.** WHEN the consumer looks is no part of that rule: a receive
//! issued before the transition and one issued after it answer alike.
//!
//! Sources: "when the updated state differs from the previous value, the action configured for the
//! appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS
//! message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS
//! message"
//! (`smithy_query(query="operation",operation="SetAlarmState",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`),
//! and "the duration (in seconds) for which the call waits for a message to arrive in the queue
//! before returning. If a message is available, the call returns sooner than `WaitTimeSeconds`. If
//! no messages are available and the wait time expires, the call does not return a message list."
//! (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="WaitTimeSeconds",model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! — so the poll that is in flight when the notification is delivered is the one that must answer
//! it, and the poll of a queue nothing is delivered to answers no message list.
//!
//! What only this suite reaches, beside the estate driver it shares with
//! [`crate::cloudwatch_cfn_generated_alarm_notification_envelope`] and
//! [`crate::cloudwatch_cfn_unnamed_alarm_notification_grant`] (both of which read their queue only
//! after the alarm has recorded the action, with a receive that long-polls for nothing): the
//! CONSUMER's own position in time. A client waiting for an alarm notification sits in a receive
//! loop that is already blocked when the alarm moves, so a delivery that is only visible to a
//! consumer who starts looking afterwards — one an in-flight poll sleeps through — is a failure a
//! test reports rather than one only a client sees.
//!
//! The rows differ along the two axes the rule generalises over: when the consumer looks (a receive
//! already in flight when the alarm is forced, against one issued after the transition has been
//! recorded), and whether the document in force on the topic grants the publish. Nothing waits out
//! a span: the one ordering this suite needs — the consumer's poll being in flight before the force
//! — is reached by looking again for it, and every other wait is on the condition itself.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_cfn_generated_alarm_notification_envelope::{
    assert_envelope, deploy, envelopes, force_into_alarm, router, settled_action_record, sqs,
    Deployed, Grant, Row,
};

/// How the alarm's history words a publish no document allowed, as the recorded `error` carries it:
/// the action that was refused.
const REFUSED_ACTION: &str = "not authorized to perform: SNS:Publish";

/// How long one receive of this suite long-polls, which is what a consumer waiting for an alarm
/// notification does. Within "valid values: 1 to 20" (`ReceiveMessageRequest$WaitTimeSeconds`), and
/// long enough that a row expecting NOTHING has held its queue open across the whole refusal.
const WAIT_TIME_SECONDS: u32 = 5;

/// One long-polling receive of the queue at `url`, answered with the envelopes it carried.
async fn long_poll(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT_TIME_SECONDS,
        }),
    )
    .await;
    envelopes(case, &received)
}

/// One row: when its consumer looks, and what the document in force on its topic grants.
struct Observation {
    case: &'static str,
    suffix: &'static str,
    grant: Grant,
    /// Whether the consumer's receive is already in flight when the alarm is forced.
    waiting: bool,
}

/// The envelopes the row's consumer was handed, read the way that row's consumer reads.
///
/// A `waiting` row issues its receive FIRST and forces the alarm while it is in flight, so the
/// notification is delivered to a call that is already waiting; the force is made only once that
/// receive has begun, which this looks again for rather than sleeping a span for. Every other row
/// reads the queue after the alarm's own account of the action is there, which is what makes a row
/// expecting nothing an absence rather than a delivery still in flight.
async fn observed(
    router: &MultiServiceRouter,
    row: &Observation,
    estate: &Deployed,
) -> (Vec<Value>, Value) {
    let case = row.case;
    if !row.waiting {
        force_into_alarm(router, case, &estate.alarm).await;
        let record = settled_action_record(router, case, &estate.alarm).await;
        return (long_poll(router, case, &estate.queue_url).await, record);
    }
    let polling = AtomicBool::new(false);
    let consumer = async {
        polling.store(true, Ordering::SeqCst);
        long_poll(router, case, &estate.queue_url).await
    };
    let driver = async {
        while !polling.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        force_into_alarm(router, case, &estate.alarm).await;
    };
    let (held, ()) = tokio::join!(consumer, driver);
    // The record is read after the poll answered: by then the dispatcher has executed — or refused
    // — the action, so a row that was handed nothing can say which.
    let record = settled_action_record(router, case, &estate.alarm).await;
    (held, record)
}

/// RULE: the notification a deployed alarm's action publishes reaches the consumer of the
/// subscribed queue whose long-polling receive was already in flight when the alarm moved, exactly
/// as it reaches one that looks afterwards — and a topic whose declared policy withholds the
/// publish hands neither of them anything, the refusal standing in the alarm's own history.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_poll_in_flight_when_the_alarm_moves_is_handed_the_notification() {
    let rows = [
        Observation {
            case: "a receive already in flight when the alarm is forced, the publish granted",
            suffix: "waiting-granted",
            grant: Grant::Undeclared,
            waiting: true,
        },
        Observation {
            case: "a receive already in flight when the alarm is forced, the publish withheld",
            suffix: "waiting-withheld",
            grant: Grant::WithoutPublish,
            waiting: true,
        },
        Observation {
            case: "a receive issued after the transition was recorded, the publish granted",
            suffix: "afterwards-granted",
            grant: Grant::Undeclared,
            waiting: false,
        },
        Observation {
            case: "a receive issued after the transition was recorded, the publish withheld",
            suffix: "afterwards-withheld",
            grant: Grant::WithoutPublish,
            waiting: false,
        },
    ];

    let router = router();
    // Every estate stands before any alarm is forced, so each row is driven beside the others — the
    // position a client that deploys a control estate and a withholding twin is in.
    let mut deployments: Vec<Deployed> = Vec::new();
    for row in &rows {
        deployments.push(
            deploy(
                &router,
                &Row {
                    case: row.case,
                    suffix: row.suffix,
                    named: true,
                    grant: row.grant,
                },
            )
            .await,
        );
    }

    for (row, estate) in rows.iter().zip(&deployments) {
        let case = row.case;
        let wanted = row.grant.delivered();
        let (held, record) = observed(&router, row, estate).await;
        assert_eq!(
            held.len(),
            wanted,
            "case {case:?}: expected the receive to be handed {wanted} notification(s), got \
             {held:?}"
        );
        if wanted == 0 {
            // Nothing was handed over, and the alarm's own history says WHY: the publish was
            // refused for this service principal on this topic, so an absence a policy decided is
            // not read as a delivery that never came.
            assert_eq!(
                record["actionState"].as_str(),
                Some("Failed"),
                "case {case:?}: a withheld action is recorded as Failed, got {record}"
            );
            let error = record["error"].as_str().unwrap_or_default();
            assert!(
                error.contains(REFUSED_ACTION) && error.contains(&estate.topic_arn),
                "case {case:?}: the recorded error must name the refused publish and the topic \
                 {:?}, got {error:?}",
                estate.topic_arn
            );
            continue;
        }
        assert_eq!(
            record["actionState"].as_str(),
            Some("Succeeded"),
            "case {case:?}: an executed action is recorded as Succeeded, got {record}"
        );
        assert_envelope(case, &held[0], estate);
    }
}
