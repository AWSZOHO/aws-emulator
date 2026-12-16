// SPDX-License-Identifier: CC0-1.0

//! What the CLOCK has already done to a device's work, as the reserved MQTT jobs exchange
//! answers it: the due timeout is settled onto the record every one of its exchanges serves
//! from.
//!
//! A job execution's step timer and its own execution timeout are the SERVICE's: no device
//! reports `TIMED_OUT`, the deadline does. The reserved jobs exchange
//! (`$aws/things/{thingName}/jobs/…`) serves the device off the very store the HTTP jobs
//! planes serve, so the transition a passed deadline already made due is materialised on the
//! record every one of its exchanges answers from — and a device is never handed, shown or
//! allowed to report on work its own timer has already finished.
//!
//! The rows span every exchange of that namespace a device can publish on, which is what the
//! rule generalises over. The deadline is put in the past on the stored record, which is the
//! state a live service reaches once the timer expires, so nothing here sleeps or reads the
//! wall clock.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::mqtt_jobs::served_jobs_request;
use service_common::iot_job_executions::{JobExecutionRecord, JobExecutionStore};
use service_common::iot_jobs::{IotJob, IotJobStore};
use service_common::iot_mqtt_broker::{broker_state, MqttSession};

/// The job these cases roll out, and the document it carries.
const JOB_ID: &str = "fleet-reboot";
/// See [`JOB_ID`].
const JOB_DOCUMENT: &str = r#"{"operation":"reboot"}"#;

/// The device that takes the work up and lets its deadline pass.
const THING: &str = "laser-1";

/// An instant long past, used as the deadline a case's timer has already reached.
const PASSED_DEADLINE: i64 = 1;

/// The instant the seeded job and its execution were created at.
const SEEDED_AT: i64 = 10;

/// A bare shared engine: the reserved exchange is served from the engine's own stores, so a
/// case needs no router — it publishes on a topic and reads the stores back.
fn engine() -> Arc<engine::InMemoryEngine> {
    Arc::new(engine::InMemoryEngine::new())
}

/// Seed a job rolling out to the device and queue its one execution of it — the write
/// `CreateJob` makes when a job targets a thing.
fn seed_job(engine: &Arc<engine::InMemoryEngine>) {
    {
        let jobs = engine.state::<IotJobStore>();
        let mut jobs = jobs.lock();
        jobs.register(IotJob::in_progress(
            JOB_ID.to_string(),
            format!("arn:aws:iot:us-east-1:111122223333:job/{JOB_ID}"),
            SEEDED_AT,
        ))
        .expect("the job registers");
    }
    let executions = engine.state::<JobExecutionStore>();
    let mut executions = executions.lock();
    executions
        .try_insert_execution(JobExecutionRecord::queued(
            JOB_ID.to_string(),
            THING.to_string(),
            Some(JOB_DOCUMENT.to_string()),
            SEEDED_AT,
        ))
        .expect("the execution is admitted");
}

/// Put an OFFLINE session for the device in the shared broker, subscribed to every topic of
/// its own jobs namespace — a persistent session, so what the service answered it with is
/// readable from the session itself rather than over a socket this suite would hold open.
fn subscribe(engine: &Arc<engine::InMemoryEngine>) {
    let session = MqttSession {
        client_id: THING.to_string(),
        subscriptions: [(format!("$aws/things/{THING}/jobs/#"), 1)]
            .into_iter()
            .collect(),
        ..MqttSession::default()
    };
    broker_state(&**engine)
        .expect("the shared MQTT broker store")
        .lock()
        .sessions
        .insert(THING.to_string(), session);
}

/// What the service has published to that device's session since this was last asked, each
/// message as its topic and its parsed body, oldest first.
fn published(engine: &Arc<engine::InMemoryEngine>) -> Vec<(String, Value)> {
    let broker = broker_state(&**engine).expect("the shared MQTT broker store");
    let mut broker = broker.lock();
    let session = broker
        .sessions
        .get_mut(THING)
        .unwrap_or_else(|| panic!("{THING} must hold an MQTT session"));
    session
        .queued_messages
        .drain(..)
        .map(|message| {
            let body: Value = serde_json::from_slice(&message.payload).unwrap_or_else(|error| {
                panic!(
                    "the message on {} is not JSON ({error}): {:?}",
                    message.topic,
                    String::from_utf8_lossy(&message.payload)
                )
            });
            (message.topic, body)
        })
        .collect()
}

/// Publish one request of the device's jobs namespace on the reserved topic `levels`,
/// asserting the exchange served it, and answer what it was answered with.
fn request(engine: &Arc<engine::InMemoryEngine>, levels: &str, body: &Value) -> (String, Value) {
    let topic = format!("$aws/things/{THING}/jobs/{levels}");
    let served = served_jobs_request(&**engine, &topic, body.to_string().as_bytes());
    assert!(served, "the exchange must serve a request on {topic}");
    let mut messages = published(engine);
    assert_eq!(
        messages.len(),
        1,
        "a request on {topic} is answered exactly once, got {messages:?}"
    );
    messages.remove(0)
}

/// The status the shared store holds for the device's execution of the job.
fn stored_status(engine: &Arc<engine::InMemoryEngine>) -> String {
    let executions = engine.state::<JobExecutionStore>();
    let executions = executions.lock();
    executions
        .executions_for(THING)
        .iter()
        .find(|record| record.job_id == JOB_ID && record.execution_number == 1)
        .unwrap_or_else(|| panic!("{THING} must hold its first attempt of {JOB_ID}"))
        .status
        .clone()
}

/// The device takes its work up over the reserved `start-next` topic with a step timer, and
/// that deadline is then put in the past — the state a live service reaches once it expires.
fn take_up_and_let_the_deadline_pass(engine: &Arc<engine::InMemoryEngine>) {
    let (topic, answered) = request(engine, "start-next", &json!({"stepTimeoutInMinutes": 1}));
    assert_eq!(
        topic,
        format!("$aws/things/{THING}/jobs/start-next/accepted"),
        "the device must be able to take the work up, got {topic} with {answered}"
    );
    let executions = engine.state::<JobExecutionStore>();
    let mut executions = executions.lock();
    let index = executions
        .execution_index(THING, JOB_ID, None)
        .unwrap_or_else(|| panic!("{THING} must hold the execution {JOB_ID}"));
    executions
        .record_mut(THING, index)
        .expect("the index came from this store")
        .step_timeout_expires_at = Some(PASSED_DEADLINE);
}

/// RULE: a deadline the clock has already passed is materialised on the record every exchange
/// of the reserved jobs namespace answers from, so what the device is handed, shown and
/// allowed to report on is never work its own timer has already finished.
#[test]
fn every_reserved_jobs_exchange_answers_from_the_timer_the_clock_already_fired() {
    struct Row {
        case: &'static str,
        /// The levels under the device's jobs namespace the request is published on.
        levels: &'static str,
        /// The request body, as a device sends it.
        body: Value,
        /// The levels the answer arrives on, which says whether the request was carried out.
        expect_answer: &'static str,
        /// What that answer must say about the device's finished work.
        expect: fn(&Value) -> bool,
        /// How that expectation reads when it does not hold.
        expectation: &'static str,
    }
    // The rows span every exchange of the namespace a device can publish on: its pending
    // list, one execution by id, the `$next` label, the start of its next execution, and the
    // status it reports.
    let rows = vec![
        Row {
            case: "the device asking for its pending executions",
            levels: "get",
            body: json!({}),
            expect_answer: "get/accepted",
            // A finished execution is in neither list: both report what is "not in a
            // terminal status".
            expect: |answered| {
                answered["queuedJobs"] == json!([]) && answered["inProgressJobs"] == json!([])
            },
            expectation: "neither pending list carries the finished execution",
        },
        Row {
            case: "the device reading the execution by job id",
            levels: "fleet-reboot/get",
            body: json!({}),
            expect_answer: "fleet-reboot/get/accepted",
            expect: |answered| answered["execution"]["status"] == json!("TIMED_OUT"),
            expectation: "the execution is reported TIMED_OUT",
        },
        Row {
            case: "the device reading whichever execution is next",
            levels: "$next/get",
            body: json!({}),
            // `$next` names whichever execution is PENDING, and the device holds none, so
            // the read is refused as the label resolving to nothing.
            expect_answer: "$next/get/rejected",
            expect: |answered| answered["code"].is_string(),
            expectation: "the refusal names the class of the request it declines",
        },
        Row {
            case: "the device polling for work",
            levels: "start-next",
            body: json!({}),
            expect_answer: "start-next/accepted",
            // "If the next job execution does not exist" the device is answered with no
            // execution at all — a device with nothing to do was not wrong to ask.
            expect: |answered| answered.get("execution").is_none(),
            expectation: "no execution is handed out",
        },
        Row {
            case: "the device reporting a status on work the timer finished",
            levels: "fleet-reboot/update",
            body: json!({"status": "SUCCEEDED"}),
            expect_answer: "fleet-reboot/update/rejected",
            expect: |answered| answered["code"].is_string(),
            expectation: "the report is refused as a transition the execution does not admit",
        },
    ];

    for row in rows {
        let case = row.case;
        let engine = engine();
        seed_job(&engine);
        subscribe(&engine);
        take_up_and_let_the_deadline_pass(&engine);

        let (topic, answered) = request(&engine, row.levels, &row.body);
        assert_eq!(
            topic,
            format!("$aws/things/{THING}/jobs/{}", row.expect_answer),
            "case {case:?}: expected the answer on {:?}, got {topic} with {answered}",
            row.expect_answer
        );
        assert!(
            (row.expect)(&answered),
            "case {case:?}: expected that {}, got {answered}",
            row.expectation
        );

        // The move itself is on the SHARED record, which is what every other reader of this
        // execution — the HTTP jobs planes included — reports from.
        let stored = stored_status(&engine);
        assert_eq!(
            stored, "TIMED_OUT",
            "case {case:?}: expected the passed deadline materialised on the stored record, \
             got {stored:?}"
        );
    }
}

/// RULE: a deadline that has NOT passed finishes nothing — the same exchanges serve the work
/// as the device left it, so the materialisation above is the clock's doing and not the
/// exchange's.
#[test]
fn an_armed_deadline_that_has_not_passed_leaves_the_work_alone() {
    let engine = engine();
    seed_job(&engine);
    subscribe(&engine);
    let (topic, answered) = request(&engine, "start-next", &json!({"stepTimeoutInMinutes": 10}));
    assert_eq!(
        topic,
        format!("$aws/things/{THING}/jobs/start-next/accepted"),
        "the device must be able to take the work up, got {topic} with {answered}"
    );

    let (topic, answered) = request(&engine, "fleet-reboot/get", &json!({}));
    assert_eq!(
        topic,
        format!("$aws/things/{THING}/jobs/fleet-reboot/get/accepted"),
        "the read must be served, got {topic} with {answered}"
    );
    assert_eq!(
        answered["execution"]["status"],
        json!("IN_PROGRESS"),
        "a timer that has not expired leaves the execution as the device took it up, \
         got {answered}"
    );
    let stored = stored_status(&engine);
    assert_eq!(
        stored, "IN_PROGRESS",
        "a timer that has not expired writes nothing on the record, got {stored:?}"
    );
}
