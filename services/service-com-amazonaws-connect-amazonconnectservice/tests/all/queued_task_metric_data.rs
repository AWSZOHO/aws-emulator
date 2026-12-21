// SPDX-License-Identifier: CC0-1.0

//! WHERE a queued TASK contact is reported, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: every contact an instance holds is counted by the real-time metric report,
//! whichever start recorded it — a task `StartTaskContact` started as much as a chat — on the
//! channel its own start reached the contact center on, and under the queue the FLOW it was
//! started through routes it to: the queue that flow's own stored content names, in either of the
//! two forms a queue is named by, and otherwise the instance's default queue. So a caller that has
//! just queued a task observes it through `GetCurrentMetricData`: one result per queue holding
//! one, carrying that queue's `Id` and `Arn`, reporting `CONTACTS_IN_QUEUE` as the number waiting
//! there, cut into pages by `MaxResults` with a `NextToken` only while results remain.
//!
//! Each suite is driven over a TABLE spanning what the rule generalises over — the form the flow
//! names its queue in, how many contacts one queue holds, the page size the walk is cut by, and
//! the channel the report is narrowed to — rather than over one request.

use serde_json::{json, Value};

use super::harness::{connect_managed, Answer, Connect, FLOW_CONTENT};

/// `Channel$TASK` and `Channel$CHAT`, as the model's own enum spells them.
const TASK_CHANNEL: &str = "TASK";
/// See [`TASK_CHANNEL`].
const CHAT_CHANNEL: &str = "CHAT";

/// The metric every report below asks for, in the unit its own catalog entry publishes
/// (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="CurrentMetrics")`).
const CONTACTS_IN_QUEUE: &str = "CONTACTS_IN_QUEUE";

/// A flow content that transfers the contact to the queue `queue_ref` names, written the way the
/// Amazon Connect Flow language writes it: the queue-setting action carries the queue it routes to
/// in its own parameters, and the transfer follows it.
fn transfer_flow(queue_ref: &str) -> String {
    json!({
        "Version": "2019-10-30",
        "StartAction": "set-queue",
        "Actions": [
            {
                "Identifier": "set-queue",
                "Type": "UpdateContactTargetQueue",
                "Parameters": { "QueueId": queue_ref },
                "Transitions": { "NextAction": "transfer" },
            },
            {
                "Identifier": "transfer",
                "Type": "TransferContactToQueue",
                "Parameters": {},
                "Transitions": {},
            },
        ],
    })
    .to_string()
}

/// The same flow, with another queue named OUTSIDE any action's parameters — in the document's
/// metadata and in an action's transition labels — so a row can assert that the queue a contact is
/// routed to is the one the queue-setting action parameterises rather than any mention of a queue.
fn transfer_flow_mentioning(queue_ref: &str, mentioned: &str) -> String {
    json!({
        "Version": "2019-10-30",
        "StartAction": "set-queue",
        "Metadata": { "Note": mentioned },
        "Actions": [
            {
                "Identifier": "set-queue",
                "Type": "UpdateContactTargetQueue",
                "Parameters": { "QueueId": queue_ref },
                "Transitions": { "NextAction": "transfer", "Errors": [mentioned] },
            },
            {
                "Identifier": "transfer",
                "Type": "TransferContactToQueue",
                "Parameters": {},
                "Transitions": {},
            },
        ],
    })
    .to_string()
}

impl Connect {
    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`.
    async fn current_metrics(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("POST", &format!("/metrics/current/{instance_id}"), Some(body))
            .await
    }

    /// `CreateQueue` of `name` against the hours of operation `hours_id`, handing back
    /// `(QueueId, QueueArn)`.
    async fn queue_of(&self, instance_id: &str, name: &str, hours_id: &str) -> (String, String) {
        let arn = self
            .queue_arn(
                instance_id,
                json!({ "Name": name, "HoursOfOperationId": hours_id }),
            )
            .await;
        let id = arn
            .rsplit('/')
            .next()
            .expect("a queue ARN ends in the queue id")
            .to_string();
        (id, arn)
    }

    /// The hours of operation a new instance is born with, read off `ListHoursOfOperations`.
    async fn born_hours(&self, instance_id: &str) -> String {
        let listed = self
            .send_answer(
                "GET",
                &format!("/hours-of-operations-summary/{instance_id}"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "ListHoursOfOperations: got {} {}",
            listed.status, listed.body
        );
        listed.body["HoursOfOperationSummaryList"][0]["Id"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "a new instance holds an hours of operation, got {}",
                    listed.body
                )
            })
            .to_string()
    }

    /// `CreateContactFlow` of `name` carrying `content`, handing back its `ContactFlowId`.
    async fn flow_of(&self, instance_id: &str, name: &str, content: &str) -> String {
        let arn = self
            .contact_flow_arn(
                instance_id,
                json!({ "Name": name, "Type": "CONTACT_FLOW", "Content": content }),
            )
            .await;
        arn.rsplit('/')
            .next()
            .expect("a flow ARN ends in the flow id")
            .to_string()
    }

    /// `StartTaskContact` of `name` through `flow_id`, handing back the contact id it minted.
    async fn start_task(&self, instance_id: &str, flow_id: &str, name: &str) -> String {
        let answer = self
            .send_answer(
                "PUT",
                "/contact/task",
                Some(json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "Name": name,
                })),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "StartTaskContact {name}: got {} {}",
            answer.status, answer.body
        );
        answer.body["ContactId"]
            .as_str()
            .unwrap_or_else(|| panic!("StartTaskContact answers a ContactId, got {}", answer.body))
            .to_string()
    }

    /// `StopContact`, asserting success.
    async fn stop_task(&self, instance_id: &str, contact_id: &str) {
        let answer = self
            .send_answer(
                "POST",
                "/contact/stop",
                Some(json!({ "InstanceId": instance_id, "ContactId": contact_id })),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "StopContact {contact_id}: got {} {}",
            answer.status, answer.body
        );
    }

    /// Every page of the report `body` asks for, walked by following `NextToken` to the end the
    /// way a paginating client does.
    ///
    /// The walk is bounded, so a token chain that never ends fails the case instead of running
    /// forever, and every page but the last has to carry a token.
    async fn report_pages(&self, instance_id: &str, case: &str, body: &Value) -> Vec<Vec<Value>> {
        let mut pages: Vec<Vec<Value>> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut request = body.clone();
            if let Some(token) = next.as_deref() {
                request["NextToken"] = json!(token);
            }
            let answer = self.current_metrics(instance_id, request).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: GetCurrentMetricData got {} {}",
                answer.status, answer.body
            );
            let results = answer.body["MetricResults"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: MetricResults is always a list, got {}",
                        answer.body
                    )
                })
                .clone();
            pages.push(results);
            next = answer.body["NextToken"].as_str().map(str::to_string);
            if next.is_none() {
                return pages;
            }
            assert!(
                pages.len() < 32,
                "case {case:?}: expected the token chain to end, got {} pages still tokened",
                pages.len()
            );
        }
    }
}

/// A `GetCurrentMetricData` body narrowed to `queues` on `channel`, grouped by `groupings` and cut
/// by `max_results`.
fn report_body(queues: &[String], channel: &str, groupings: Value, max_results: i32) -> Value {
    json!({
        "Filters": { "Queues": queues, "Channels": [channel] },
        "Groupings": groupings,
        "CurrentMetrics": [{ "Name": CONTACTS_IN_QUEUE, "Unit": "COUNT" }],
        "MaxResults": max_results,
    })
}

/// The `CONTACTS_IN_QUEUE` value one result reports.
fn counted(case: &str, result: &Value) -> f64 {
    let collection = result["Collections"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a result carries its collections, got {result}"))
        .iter()
        .find(|collection| collection["Metric"]["Name"] == json!(CONTACTS_IN_QUEUE))
        .unwrap_or_else(|| {
            panic!("case {case:?}: every result reports every metric asked for, got {result}")
        });
    assert_eq!(
        collection["Metric"],
        json!({ "Name": CONTACTS_IN_QUEUE, "Unit": "COUNT" }),
        "case {case:?}: a collection carries the metric exactly as the request named it, got \
         {collection}"
    );
    collection["Value"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a counted value, got {collection}"))
}

/// RULE: a task contact just queued is reported in the queue its own flow routes it to, one result
/// per queue, and the report is walked to its end by `NextToken`.
///
/// The rows span the page size the walk is cut by — one queue per page, two, and more than the
/// whole report — because the results a walk reports are the same whichever page size cut them.
/// The flows span both forms a flow may name its queue in: its identifier and its ARN.
#[tokio::test]
async fn every_queue_holding_a_queued_task_is_reported_once() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("task-queues")).await;
    let hours_id = connect.born_hours(&instance_id).await;

    // Three queues, each reached through a flow of its own: two naming the queue by its
    // identifier and one by its ARN, which are the two forms a queue is named by.
    let mut queues: Vec<(String, String)> = Vec::new();
    for (index, by_arn) in [false, false, true].into_iter().enumerate() {
        let (queue_id, queue_arn) = connect
            .queue_of(&instance_id, &format!("Queue{index}"), &hours_id)
            .await;
        let named = if by_arn { &queue_arn } else { &queue_id };
        let flow_id = connect
            .flow_of(
                &instance_id,
                &format!("Transfer{index}"),
                &transfer_flow(named),
            )
            .await;
        connect
            .start_task(&instance_id, &flow_id, &format!("task-{index}"))
            .await;
        queues.push((queue_id, queue_arn));
    }
    let filtered: Vec<String> = queues.iter().map(|(id, _)| id.clone()).collect();

    // (case, the page size, how many pages the walk takes)
    let rows: [(&str, i32, usize); 3] = [
        ("one queue per page", 1, 3),
        ("two queues per page", 2, 2),
        ("the whole report in one page", 100, 1),
    ];
    for (case, max_results, expected_pages) in rows {
        let body = report_body(&filtered, TASK_CHANNEL, json!(["QUEUE"]), max_results);
        let pages = connect.report_pages(&instance_id, case, &body).await;
        assert_eq!(
            pages.len(),
            expected_pages,
            "case {case:?}: expected {expected_pages} pages, got {pages:?}"
        );
        for (position, page) in pages.iter().enumerate() {
            let expected = if position + 1 == pages.len() {
                queues.len() - position * max_results as usize
            } else {
                max_results as usize
            };
            assert_eq!(
                page.len(),
                expected,
                "case {case:?}: expected {expected} results on page {position}, got {page:?}"
            );
        }

        // Every queue is listed exactly once across the walk, with its own dimensions and the one
        // task waiting in it.
        let mut reported: Vec<Value> = pages.concat();
        reported.sort_by_key(|result| result["Dimensions"]["Queue"]["Id"].to_string());
        assert_eq!(
            reported.len(),
            queues.len(),
            "case {case:?}: expected one result per queue, got {reported:?}"
        );
        let mut expected_dimensions: Vec<Value> = queues
            .iter()
            .map(|(id, arn)| json!({ "Id": id, "Arn": arn }))
            .collect();
        expected_dimensions.sort_by_key(|dimensions| dimensions["Id"].to_string());
        for (result, dimensions) in reported.iter().zip(&expected_dimensions) {
            assert_eq!(
                result["Dimensions"]["Queue"], *dimensions,
                "case {case:?}: expected the queue its flow routes to, got {result}"
            );
            let value = counted(case, result);
            assert!(
                (value - 1.0).abs() < f64::EPSILON,
                "case {case:?}: expected the one task waiting in {dimensions}, got {value}"
            );
        }
    }
}

/// RULE: the value a queue reports is the number of contacts waiting in it right now — it follows
/// the tasks started into that queue, and a task a call has ended is waiting in it no longer.
///
/// The rows span the count one queue holds, which is what the value generalises over.
#[tokio::test]
async fn the_value_follows_the_tasks_waiting_in_the_queue() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("task-counts")).await;
    let hours_id = connect.born_hours(&instance_id).await;
    let (queue_id, _) = connect.queue_of(&instance_id, "Counted", &hours_id).await;
    let flow_id = connect
        .flow_of(&instance_id, "Counted", &transfer_flow(&queue_id))
        .await;
    let filtered = vec![queue_id.clone()];

    let mut started: Vec<String> = Vec::new();
    for expected in 1..=3u32 {
        started.push(
            connect
                .start_task(&instance_id, &flow_id, &format!("task-{expected}"))
                .await,
        );
        let case = format!("{expected} waiting");
        let body = report_body(&filtered, TASK_CHANNEL, json!(["QUEUE"]), 100);
        let pages = connect.report_pages(&instance_id, &case, &body).await;
        let results = pages.concat();
        assert_eq!(
            results.len(),
            1,
            "case {case:?}: expected the one queue holding them, got {results:?}"
        );
        let value = counted(&case, &results[0]);
        assert!(
            (value - f64::from(expected)).abs() < f64::EPSILON,
            "case {case:?}: expected {expected} counted, got {value}"
        );
    }

    // Ending the tasks takes them out of the queue one at a time, and with none left waiting the
    // report holds no result for that queue at all.
    for (position, contact_id) in started.iter().enumerate() {
        connect.stop_task(&instance_id, contact_id).await;
        let remaining = started.len() - position - 1;
        let case = format!("{remaining} left waiting");
        let body = report_body(&filtered, TASK_CHANNEL, json!(["QUEUE"]), 100);
        let results = connect
            .report_pages(&instance_id, &case, &body)
            .await
            .concat();
        if remaining == 0 {
            assert!(
                results.is_empty(),
                "case {case:?}: expected no result at all, got {results:?}"
            );
            continue;
        }
        let value = counted(&case, &results[0]);
        assert!(
            (value - remaining as f64).abs() < f64::EPSILON,
            "case {case:?}: expected {remaining} counted, got {value}"
        );
    }
}

/// RULE: the queue a flow routes a contact to is the one its queue-setting ACTION parameterises —
/// a queue mentioned anywhere else in the document, in either form, is no routing decision.
///
/// The rows span the two forms the mention may take, because the rule holds for a mention however
/// the document names the queue.
#[tokio::test]
async fn the_routing_queue_is_the_one_an_action_parameterises() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("task-parameters"))
        .await;
    let hours_id = connect.born_hours(&instance_id).await;
    let (routed_id, _) = connect.queue_of(&instance_id, "Routed", &hours_id).await;
    let (mentioned_id, mentioned_arn) =
        connect.queue_of(&instance_id, "Mentioned", &hours_id).await;
    let filtered = vec![routed_id.clone(), mentioned_id.clone()];

    // (case, the form the other queue is mentioned in)
    let rows: [(&str, &String); 2] = [
        ("mentioned by its id", &mentioned_id),
        ("mentioned by its ARN", &mentioned_arn),
    ];
    for (index, (case, mentioned)) in rows.into_iter().enumerate() {
        let flow_id = connect
            .flow_of(
                &instance_id,
                &format!("Mentioning{index}"),
                &transfer_flow_mentioning(&routed_id, mentioned),
            )
            .await;
        let contact_id = connect
            .start_task(&instance_id, &flow_id, &format!("task-{index}"))
            .await;
        let body = report_body(&filtered, TASK_CHANNEL, json!(["QUEUE"]), 100);
        let results = connect
            .report_pages(&instance_id, case, &body)
            .await
            .concat();
        assert_eq!(
            results.len(),
            1,
            "case {case:?}: expected the one queue its action parameterises, got {results:?}"
        );
        assert_eq!(
            results[0]["Dimensions"]["Queue"]["Id"],
            json!(routed_id),
            "case {case:?}: expected the parameterised queue {routed_id}, got {}",
            results[0]
        );
        // Taken out of the queue again, so the next row starts from an empty report.
        connect.stop_task(&instance_id, &contact_id).await;
    }
}

/// RULE: the queue a task waits in is the one its own flow names; a flow that names no queue of
/// its instance leaves the task in the instance's default queue, and a report narrowed to another
/// channel or to another queue reports it nowhere.
#[tokio::test]
async fn a_task_is_reported_under_the_queue_its_flow_names() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("task-routing")).await;
    let hours_id = connect.born_hours(&instance_id).await;
    let (born_queue, _) = connect.born_queue(&instance_id).await;
    let (queue_id, _) = connect.queue_of(&instance_id, "Named", &hours_id).await;
    let named_flow = connect
        .flow_of(&instance_id, "Named", &transfer_flow(&queue_id))
        .await;
    // A flow of the documented form that names no queue at all.
    let plain_flow = connect
        .flow_of(&instance_id, "Plain", FLOW_CONTENT)
        .await;
    connect
        .start_task(&instance_id, &named_flow, "routed")
        .await;
    connect
        .start_task(&instance_id, &plain_flow, "unrouted")
        .await;

    // (case, the queues the report narrows to, the channel, the queue each result must carry)
    let rows: Vec<(&str, Vec<String>, &str, Vec<String>)> = vec![
        (
            "the queue the flow names",
            vec![queue_id.clone()],
            TASK_CHANNEL,
            vec![queue_id.clone()],
        ),
        (
            "the default queue, for the flow that names none",
            vec![born_queue.clone()],
            TASK_CHANNEL,
            vec![born_queue.clone()],
        ),
        (
            "both queues at once",
            vec![queue_id.clone(), born_queue.clone()],
            TASK_CHANNEL,
            vec![born_queue.clone(), queue_id.clone()],
        ),
        (
            "a channel no task of this instance was started on",
            vec![queue_id.clone(), born_queue.clone()],
            CHAT_CHANNEL,
            Vec::new(),
        ),
    ];
    for (case, filtered, channel, expected) in rows {
        let body = report_body(&filtered, channel, json!(["QUEUE"]), 100);
        let results = connect
            .report_pages(&instance_id, case, &body)
            .await
            .concat();
        let mut reported: Vec<String> = results
            .iter()
            .map(|result| {
                result["Dimensions"]["Queue"]["Id"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a grouped result names its queue, got {result}")
                    })
                    .to_string()
            })
            .collect();
        reported.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the queues {expected:?}, got {reported:?}"
        );
    }

    // Grouped by the channel instead, the two tasks are reported together under the channel their
    // own start reached the contact center on.
    let body = json!({
        "Filters": { "Queues": [queue_id, born_queue], "Channels": [TASK_CHANNEL] },
        "Groupings": ["CHANNEL"],
        "CurrentMetrics": [{ "Name": CONTACTS_IN_QUEUE, "Unit": "COUNT" }],
    });
    let results = connect
        .report_pages(&instance_id, "grouped by channel", &body)
        .await
        .concat();
    assert_eq!(
        results.len(),
        1,
        "case grouped by channel: expected the one channel, got {results:?}"
    );
    assert_eq!(
        results[0]["Dimensions"]["Channel"],
        json!(TASK_CHANNEL),
        "case grouped by channel: expected the TASK channel, got {}",
        results[0]
    );
    let value = counted("grouped by channel", &results[0]);
    assert!(
        (value - 2.0).abs() < f64::EPSILON,
        "case grouped by channel: expected both tasks counted, got {value}"
    );
}
