// SPDX-License-Identifier: CC0-1.0

//! The PROBLEM DETAILS a flow-content write refuses a content with, over HTTP.
//!
//! Amazon Connect refuses a flow content by naming WHERE the content is wrong: every
//! `ProblemDetail` of an `InvalidContactFlowException` is the fixed sentence `Invalid property
//! value. Path: ` followed by the path, inside the submitted `Content`, of the property that
//! is wrong — the path taken from the request's own document, one detail per offending
//! property. Authoring tools read the path off that prefix to point an author at the member,
//! so the sentence is part of the API.
//!
//! Both writes that publish a content (`CreateContactFlow` and `UpdateContactFlowContent`)
//! answer from the same rule, so every row below is driven through both.

use serde_json::{json, Value};

use super::harness::{connect_managed, label, Answer, Connect, FLOW_CONTENT};

/// The fixed text of Connect's flow-validation problem detail, written out here rather than
/// read off the implementation so the suite pins the sentence itself.
const INVALID_PROPERTY_PREFIX: &str = "Invalid property value. Path: ";

/// The modelled bounds a refusal stays inside: `com.amazonaws.connect#Problems` is `@length
/// min 1 max 50` and `com.amazonaws.connect#ProblemMessageString` `@length min 1 max 256`
/// (smithy_query(query="shape",shape="Problems,ProblemMessageString")).
const MAX_PROBLEMS: usize = 50;
const MAX_PROBLEM_MESSAGE: usize = 256;

impl Connect {
    /// `CreateContactFlow`: `PUT /contact-flows/{InstanceId}`, publishing `content`.
    async fn publish_flow(&self, instance_id: &str, name: &str, content: &str) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/contact-flows/{instance_id}"),
            Some(json!({
                "Name": name,
                "Type": "CONTACT_FLOW",
                "Status": "PUBLISHED",
                "Content": content,
            })),
        )
        .await
    }

    /// `UpdateContactFlowContent`: `POST /contact-flows/{InstanceId}/{ContactFlowId}/content`.
    async fn publish_flow_content(
        &self,
        instance_id: &str,
        flow_label: &str,
        content: &str,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/contact-flows/{instance_id}/{}/content", label(flow_label)),
            Some(json!({ "Content": content })),
        )
        .await
    }

    /// A published flow holding [`FLOW_CONTENT`], handing back its id.
    async fn a_published_flow(&self, instance_id: &str, name: &str) -> String {
        let created = self.publish_flow(instance_id, name, FLOW_CONTENT).await;
        assert_eq!(
            created.status, 200,
            "creating the flow {name:?} must succeed, got {} {}",
            created.status, created.body
        );
        created.body["ContactFlowId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateContactFlow answers a ContactFlowId, got {}", created.body))
            .to_string()
    }
}

/// The messages a refused `Content` must carry, in order: the fixed prefix plus each
/// offending property's path.
fn problems_for(paths: &[&str]) -> Vec<String> {
    paths
        .iter()
        .map(|path| format!("{INVALID_PROPERTY_PREFIX}{path}"))
        .collect()
}

/// (case, the submitted `Content`, the paths the refusal must name).
///
/// The rows span what the rule generalises over: WHICH property is wrong (every required
/// member of the flow document, an action's own members, `StartAction`), how DEEP it sits
/// (a top-level member, a member of the first action, a member of a LATER action), HOW MANY
/// are wrong at once (one, three, and more than one action contributing), and the kind the
/// offending value has (absent, the wrong JSON type, an empty string, a duplicate
/// identifier, an identifier that resolves to nothing).
fn refused_contents() -> Vec<(&'static str, String, Vec<String>)> {
    let action = r#"{"Identifier":"a1","Type":"DisconnectParticipant"}"#;
    vec![
        (
            // The case the recorded trace exercises.
            "a StartAction naming no action of the document",
            format!(r#"{{"Version":"2019-10-30","StartAction":"nowhere","Actions":[{action}]}}"#),
            problems_for(&["StartAction"]),
        ),
        (
            "a StartAction that is not a string",
            format!(r#"{{"Version":"2019-10-30","StartAction":7,"Actions":[{action}]}}"#),
            problems_for(&["StartAction"]),
        ),
        (
            "no StartAction at all",
            format!(r#"{{"Version":"2019-10-30","Actions":[{action}]}}"#),
            problems_for(&["StartAction"]),
        ),
        (
            "no Version",
            format!(r#"{{"StartAction":"a1","Actions":[{action}]}}"#),
            problems_for(&["Version"]),
        ),
        (
            "no Actions",
            r#"{"Version":"2019-10-30","StartAction":"a1"}"#.to_string(),
            problems_for(&["Actions"]),
        ),
        (
            "an Actions that is not a list",
            r#"{"Version":"2019-10-30","StartAction":"a1","Actions":{}}"#.to_string(),
            problems_for(&["Actions"]),
        ),
        (
            "an Actions declaring no action",
            r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[]}"#.to_string(),
            problems_for(&["Actions"]),
        ),
        (
            "an action missing its Type",
            r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1"}]}"#
                .to_string(),
            problems_for(&["Actions[0].Type"]),
        ),
        (
            "a LATER action missing its Type",
            format!(
                r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action},{{"Identifier":"a2"}}]}}"#
            ),
            problems_for(&["Actions[1].Type"]),
        ),
        (
            "an action whose Identifier is empty",
            r#"{"Version":"2019-10-30","StartAction":"","Actions":[{"Identifier":"","Type":"DisconnectParticipant"}]}"#
                .to_string(),
            problems_for(&["Actions[0].Identifier"]),
        ),
        (
            "two actions under one identifier",
            format!(
                r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action},{action}]}}"#
            ),
            problems_for(&["Actions[1].Identifier"]),
        ),
        (
            "an action that is not an object",
            r#"{"Version":"2019-10-30","StartAction":"a1","Actions":["step"]}"#.to_string(),
            problems_for(&["Actions[0]"]),
        ),
        (
            "an empty document",
            "{}".to_string(),
            problems_for(&["Version", "StartAction", "Actions"]),
        ),
        (
            "several offending properties at once",
            format!(
                r#"{{"Version":"2019-10-30","StartAction":"nowhere","Actions":[{{"Identifier":"a1"}},7,{action}]}}"#
            ),
            problems_for(&[
                "Actions[0].Type",
                "Actions[1]",
                "Actions[2].Identifier",
                "StartAction",
            ]),
        ),
        (
            "a content that is not JSON at all",
            "this is not a flow".to_string(),
            problems_for(&["Content"]),
        ),
        (
            "a content that is JSON but not an object",
            "[]".to_string(),
            problems_for(&["Content"]),
        ),
    ]
}

/// The `problems[].message` list of a refusal, asserting it is a 400
/// `InvalidContactFlowException` carrying a list inside the modelled bounds.
fn problem_messages(case: &str, operation: &str, answer: &Answer) -> Vec<String> {
    assert_eq!(
        answer.status, 400,
        "case {case:?} ({operation}): expected a 400, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code, "InvalidContactFlowException",
        "case {case:?} ({operation}): expected InvalidContactFlowException, got {:?} {}",
        answer.error_code, answer.body
    );
    let problems = answer.body["problems"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?} ({operation}): no problems in {}", answer.body));
    assert!(
        (1..=MAX_PROBLEMS).contains(&problems.len()),
        "case {case:?} ({operation}): expected 1..={MAX_PROBLEMS} problems, got {}",
        problems.len()
    );
    problems
        .iter()
        .map(|problem| {
            let message = problem["message"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?} ({operation}): every problem carries a message, got {}",
                        answer.body
                    )
                })
                .to_string();
            assert!(
                (1..=MAX_PROBLEM_MESSAGE).contains(&message.chars().count()),
                "case {case:?} ({operation}): expected a message of 1..={MAX_PROBLEM_MESSAGE} \
                 characters, got {} in {message:?}",
                message.chars().count()
            );
            message
        })
        .collect()
}

/// RULE: a flow-content write that refuses a `Content` reports one problem detail per
/// offending property of the submitted document, each the fixed sentence `Invalid property
/// value. Path: ` followed by that property's path inside the `Content` the request carried
/// — and `CreateContactFlow` and `UpdateContactFlowContent` state it identically.
#[tokio::test]
async fn refused_contents_name_the_offending_property_by_path() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("problems")).await;
    let flow_id = connect.a_published_flow(&instance_id, "validated").await;

    for (index, (case, content, expected)) in refused_contents().iter().enumerate() {
        let updated = connect
            .publish_flow_content(&instance_id, &flow_id, content)
            .await;
        assert_eq!(
            problem_messages(case, "UpdateContactFlowContent", &updated),
            *expected,
            "case {case:?}: UpdateContactFlowContent must name the offending properties, got {}",
            updated.body
        );

        let created = connect
            .publish_flow(&instance_id, &format!("refused-{index}"), content)
            .await;
        assert_eq!(
            problem_messages(case, "CreateContactFlow", &created),
            *expected,
            "case {case:?}: CreateContactFlow must state the same problems, got {}",
            created.body
        );

        // The refusal committed nothing: the flow still holds the content it was created
        // with, so the paths above describe the REQUEST's document and not the stored one.
        let read = connect
            .send_answer("GET", &format!("/contact-flows/{instance_id}/{flow_id}"), None)
            .await;
        assert_eq!(
            read.body["ContactFlow"]["Content"],
            json!(FLOW_CONTENT),
            "case {case:?}: a refused write must leave the stored content alone, got {}",
            read.body
        );
    }
}

/// RULE: the path a problem names is read out of the submitted document, so the SAME defect
/// at a different position in the actions list is reported at that position — and a content
/// with more offending properties than the modelled `Problems` list can carry reports the
/// first fifty of them.
#[tokio::test]
async fn the_reported_path_follows_the_position_in_the_submitted_document() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("paths")).await;
    let flow_id = connect.a_published_flow(&instance_id, "positions").await;

    // One defect — an action declaring no `Type` — placed at each position of a growing
    // actions list: the path must follow the position, never a fixed index.
    for position in [0usize, 1, 2, 7] {
        let actions: Vec<Value> = (0..=position)
            .map(|index| {
                if index == position {
                    json!({ "Identifier": format!("a{index}") })
                } else {
                    json!({ "Identifier": format!("a{index}"), "Type": "MessageParticipant" })
                }
            })
            .collect();
        let content = json!({
            "Version": "2019-10-30",
            "StartAction": "a0",
            "Actions": actions,
        })
        .to_string();
        let case = format!("an action with no Type at position {position}");
        let answer = connect
            .publish_flow_content(&instance_id, &flow_id, &content)
            .await;
        assert_eq!(
            problem_messages(&case, "UpdateContactFlowContent", &answer),
            vec![format!("{INVALID_PROPERTY_PREFIX}Actions[{position}].Type")],
            "case {case:?}: the path must name the position the request put the action at, got {}",
            answer.body
        );
    }

    // More offending properties than the list admits: every action lacks its `Type`, so the
    // refusal reports the first `MAX_PROBLEMS` of them and stays inside the modelled bound.
    for action_count in [MAX_PROBLEMS - 1, MAX_PROBLEMS, MAX_PROBLEMS + 11] {
        let actions: Vec<Value> = (0..action_count)
            .map(|index| json!({ "Identifier": format!("a{index}") }))
            .collect();
        let content = json!({
            "Version": "2019-10-30",
            "StartAction": "a0",
            "Actions": actions,
        })
        .to_string();
        let case = format!("{action_count} actions with no Type");
        let answer = connect
            .publish_flow_content(&instance_id, &flow_id, &content)
            .await;
        let messages = problem_messages(&case, "UpdateContactFlowContent", &answer);
        let expected: Vec<String> = (0..action_count.min(MAX_PROBLEMS))
            .map(|index| format!("{INVALID_PROPERTY_PREFIX}Actions[{index}].Type"))
            .collect();
        assert_eq!(
            messages, expected,
            "case {case:?}: expected the first {} problems, got {} of them",
            expected.len(),
            messages.len()
        );
    }
}
