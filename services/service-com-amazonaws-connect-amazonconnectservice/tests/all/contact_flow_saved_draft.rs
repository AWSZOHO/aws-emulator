// SPDX-License-Identifier: CC0-1.0

//! The TWO contents one Amazon Connect flow keeps — the PUBLISHED content an unqualified
//! `ContactFlowId` addresses and the SAVED (draft) content the `:$SAVED` qualifier addresses
//! — driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a write through the `$SAVED` alias replaces the flow's draft alone,
//! leaving the content a plain read serves — and the flow's `Status` — exactly as they were,
//! and is not held to the published-content rule; a write on the unqualified identifier
//! publishes, so from then on both reads serve it. Everything else about the flow (its id, its
//! ARN, its name, its state and its status) is the FLOW's, so the two reads of one flow differ
//! in the content and its checksum alone.
//!
//! Every suite asserts that rule over a TABLE: which documented label form addresses the
//! draft, how many drafts were written in turn, the size and shape of each content, and
//! whether the content is a document of the flow language at all.

use serde_json::{json, Value};

use super::harness::{
    connect_managed, label, sha256_hex, Answer, Connect, FLOW_CONTENT, SMALLEST_FLOW_CONTENT,
};

/// A flow document whose action carries nested parameters and whose document carries metadata
/// — a content of the same language, differing from the others in shape rather than in size.
const NESTED_FLOW_CONTENT: &str = r#"{"Version":"2019-10-30","StartAction":"ask","Actions":[{"Identifier":"ask","Type":"GetParticipantInput","Parameters":{"Text":"hi","Store":{"Keys":[1,2]}}}],"Metadata":{"entryPointPosition":{"x":20,"y":20}}}"#;

/// A flow document of `action_count` actions: the row that spans a LARGE content.
fn large_flow_content(action_count: usize) -> String {
    json!({
        "Version": "2019-10-30",
        "StartAction": "a0",
        "Actions": (0..action_count)
            .map(|index| json!({ "Identifier": format!("a{index}"), "Type": "MessageParticipant" }))
            .collect::<Vec<Value>>(),
    })
    .to_string()
}

/// A `CreateContactFlow` body: the name, the `Status` the request carries (if any), and the
/// content it creates the flow with.
fn flow_body(name: &str, status: Option<&str>, content: &str) -> Value {
    let mut body = json!({ "Name": name, "Type": "CONTACT_FLOW", "Content": content });
    if let Some(status) = status {
        body["Status"] = json!(status);
    }
    body
}

/// `CreateContactFlow`: `PUT /contact-flows/{InstanceId}`, asserting success and handing back
/// the minted flow id.
async fn create_flow(connect: &Connect, case: &str, instance_id: &str, body: Value) -> String {
    let created = connect
        .send_answer("PUT", &format!("/contact-flows/{instance_id}"), Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateContactFlow got {} {}",
        created.status, created.body
    );
    created.body["ContactFlowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ContactFlowId in {}", created.body))
        .to_string()
}

/// `DescribeContactFlow`: `GET /contact-flows/{InstanceId}/{ContactFlowId}`. The label travels
/// as ONE path segment, so an ARN form has its `:` and `/` percent-encoded the way a client
/// addressing that route has to send them.
async fn read_flow(connect: &Connect, instance_id: &str, flow_label: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/contact-flows/{instance_id}/{}", label(flow_label)),
            None,
        )
        .await
}

/// `UpdateContactFlowContent`: `POST /contact-flows/{InstanceId}/{ContactFlowId}/content`.
async fn write_content(
    connect: &Connect,
    instance_id: &str,
    flow_label: &str,
    content: &str,
) -> Answer {
    connect
        .send_answer(
            "POST",
            &format!("/contact-flows/{instance_id}/{}/content", label(flow_label)),
            Some(json!({ "Content": content })),
        )
        .await
}

/// The `ContactFlow` a read must have served, asserting the read was served at all.
async fn served_flow(connect: &Connect, case: &str, instance_id: &str, flow_label: &str) -> Value {
    let read = read_flow(connect, instance_id, flow_label).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: DescribeContactFlow {flow_label} got {} {}",
        read.status, read.body
    );
    read.body["ContactFlow"].clone()
}

/// Assert that `flow` reports `content` and the checksum of that same content.
fn assert_content(case: &str, which: &str, flow: &Value, content: &str) {
    assert_eq!(
        flow["Content"],
        json!(content),
        "case {case:?}: expected {which} to serve the content {content:?}, got {}",
        flow["Content"]
    );
    assert_eq!(
        flow["FlowContentSha256"],
        json!(sha256_hex(content)),
        "case {case:?}: expected {which} to report the checksum of the content it served, got {}",
        flow["FlowContentSha256"]
    );
}

/// One row of the draft table: how the write addresses the draft, the drafts written in turn
/// (the last one is what the alias must then serve), and whether that last draft is a document
/// of the flow language — which decides whether a later write that PUBLISHES it is accepted.
struct DraftRow {
    case: &'static str,
    qualified_label: fn(&str, &str) -> String,
    drafts: Vec<String>,
    publishable: bool,
}

/// The rows: the two documented `$SAVED` label forms, one draft and several in turn, contents
/// of three sizes and shapes, and contents that are not flow documents at all (an object that
/// is not a flow, and bytes that are not JSON).
fn draft_rows() -> Vec<DraftRow> {
    vec![
        DraftRow {
            case: "the flow id with the $SAVED qualifier, one draft",
            qualified_label: |id, _| format!("{id}:$SAVED"),
            drafts: vec![SMALLEST_FLOW_CONTENT.to_string()],
            publishable: true,
        },
        DraftRow {
            case: "the flow ARN with the $SAVED qualifier, a nested draft",
            qualified_label: |id, instance_arn| format!("{instance_arn}/contact-flow/{id}:$SAVED"),
            drafts: vec![NESTED_FLOW_CONTENT.to_string()],
            publishable: true,
        },
        DraftRow {
            case: "three drafts in turn, the newest one being the draft",
            qualified_label: |id, _| format!("{id}:$SAVED"),
            drafts: vec![
                SMALLEST_FLOW_CONTENT.to_string(),
                NESTED_FLOW_CONTENT.to_string(),
                large_flow_content(3),
            ],
            publishable: true,
        },
        DraftRow {
            case: "a large draft",
            qualified_label: |id, instance_arn| format!("{instance_arn}/contact-flow/{id}:$SAVED"),
            drafts: vec![large_flow_content(64)],
            publishable: true,
        },
        DraftRow {
            // "The PUBLISHED status will initiate validation on the content. SAVED does not
            // initiate validation of the content" (the model's ContactFlowStatus): a draft is
            // stored whatever it says.
            case: "a draft that is a JSON object but no flow document",
            qualified_label: |id, _| format!("{id}:$SAVED"),
            drafts: vec![json!({ "Version": "2019-10-30" }).to_string()],
            publishable: false,
        },
        DraftRow {
            case: "a draft that is not JSON at all",
            qualified_label: |id, _| format!("{id}:$SAVED"),
            drafts: vec!["this is not a flow".to_string()],
            publishable: false,
        },
    ]
}

/// RULE: a `$SAVED`-qualified `UpdateContactFlowContent` writes the flow's SAVED (draft)
/// content and leaves the published content alone, so the qualified read serves the draft
/// while the unqualified read still serves the content that was published — both reporting the
/// same flow (same `Id`, same `Status`) and each reporting the checksum of the content it
/// served. A draft is stored whatever it says, since only a write that publishes is validated.
#[tokio::test]
async fn a_saved_write_leaves_the_published_content_a_plain_read_serves() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("drafts")).await;

    for row in draft_rows() {
        let case = row.case;
        let flow_id = create_flow(
            &connect,
            case,
            &instance_id,
            flow_body(&format!("flow-{case}"), Some("PUBLISHED"), FLOW_CONTENT),
        )
        .await;
        let saved_label = (row.qualified_label)(&flow_id, &instance_arn);
        let last_draft = row.drafts.last().expect("a row writes a draft").clone();

        for draft in &row.drafts {
            let written = write_content(&connect, &instance_id, &saved_label, draft).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: a $SAVED write is not validated and must be accepted, got {} {}",
                written.status, written.body
            );
        }

        let published = served_flow(&connect, case, &instance_id, &flow_id).await;
        assert_content(case, "the unqualified read", &published, FLOW_CONTENT);
        let drafted = served_flow(&connect, case, &instance_id, &saved_label).await;
        assert_content(case, "the $SAVED read", &drafted, &last_draft);

        // A newer unpublished draft does not move a published flow back to SAVED, and both
        // reads report the one flow: every member but the content and its checksum is equal.
        for member in [
            "Id",
            "Arn",
            "Name",
            "Type",
            "State",
            "Status",
            "Description",
            "IsDefault",
            "Tags",
        ] {
            assert_eq!(
                published[member], drafted[member],
                "case {case:?}: the two reads of one flow must report the same {member}, got {} \
                 and {}",
                published[member], drafted[member]
            );
        }
        assert_eq!(
            published["Id"],
            json!(flow_id),
            "case {case:?}: a read of either content reports the flow's own id, got {}",
            published["Id"]
        );
        assert_eq!(
            published["Status"],
            json!("PUBLISHED"),
            "case {case:?}: a flow with an unpublished draft is still PUBLISHED, got {}",
            published["Status"]
        );

        // The unqualified write PUBLISHES: it is validated, and what it publishes is what both
        // reads serve from then on.
        let publish = write_content(&connect, &instance_id, &flow_id, &last_draft).await;
        if row.publishable {
            assert_eq!(
                publish.status, 200,
                "case {case:?}: publishing a flow document must be accepted, got {} {}",
                publish.status, publish.body
            );
            for (which, label_read) in [
                ("the unqualified read", flow_id.clone()),
                ("the $SAVED read", saved_label.clone()),
            ] {
                let flow = served_flow(&connect, case, &instance_id, &label_read).await;
                assert_content(case, which, &flow, &last_draft);
                assert_eq!(
                    flow["Status"],
                    json!("PUBLISHED"),
                    "case {case:?}: {which} of a published flow reports PUBLISHED, got {}",
                    flow["Status"]
                );
            }
        } else {
            assert_eq!(
                publish.status, 400,
                "case {case:?}: a write that publishes is validated, got {} {}",
                publish.status, publish.body
            );
            assert_eq!(
                publish.error_code, "InvalidContactFlowException",
                "case {case:?}: expected InvalidContactFlowException, got {:?} {}",
                publish.error_code, publish.body
            );
            // The refused publish committed nothing — neither content moved.
            let still_published = served_flow(&connect, case, &instance_id, &flow_id).await;
            assert_content(
                case,
                "the unqualified read after a refused publish",
                &still_published,
                FLOW_CONTENT,
            );
            let still_drafted = served_flow(&connect, case, &instance_id, &saved_label).await;
            assert_content(
                case,
                "the $SAVED read after a refused publish",
                &still_drafted,
                &last_draft,
            );
        }
    }
}

/// RULE: a flow that has never been published holds a draft and no published content, so an
/// unqualified read is `ContactFlowNotPublishedException` (404) however many drafts have been
/// saved, the `$SAVED` read serves the newest draft with `Status` `SAVED`, and the write on the
/// unqualified identifier is the one that publishes it — after which both reads serve that
/// content and every read of the flow reports `PUBLISHED`.
#[tokio::test]
async fn a_flow_that_was_never_published_serves_its_draft_through_the_alias_alone() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect.create_instance(connect_managed("saved")).await;

    // (case, the content the flow is created with, the drafts saved onto it in turn) — spanning
    // content sizes and shapes, and a flow with no later draft at all.
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        ("created SAVED, no later draft", FLOW_CONTENT, Vec::new()),
        (
            "created SAVED, one later draft",
            SMALLEST_FLOW_CONTENT,
            vec![NESTED_FLOW_CONTENT.to_string()],
        ),
        (
            "created SAVED, two later drafts",
            NESTED_FLOW_CONTENT,
            vec![large_flow_content(8), SMALLEST_FLOW_CONTENT.to_string()],
        ),
    ];

    for (case, created_with, drafts) in rows {
        let flow_id = create_flow(
            &connect,
            case,
            &instance_id,
            flow_body(&format!("flow-{case}"), Some("SAVED"), created_with),
        )
        .await;
        let saved_label = format!("{instance_arn}/contact-flow/{flow_id}:$SAVED");

        for draft in &drafts {
            let written = write_content(&connect, &instance_id, &saved_label, draft).await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: a $SAVED write of an unpublished flow got {} {}",
                written.status, written.body
            );
        }
        let newest_draft = drafts
            .last()
            .map_or_else(|| created_with.to_string(), Clone::clone);

        let unpublished = read_flow(&connect, &instance_id, &flow_id).await;
        assert_eq!(
            unpublished.status, 404,
            "case {case:?}: a flow with no published content has none to serve, got {} {}",
            unpublished.status, unpublished.body
        );
        assert_eq!(
            unpublished.error_code, "ContactFlowNotPublishedException",
            "case {case:?}: expected ContactFlowNotPublishedException, got {:?} {}",
            unpublished.error_code, unpublished.body
        );

        let drafted = served_flow(&connect, case, &instance_id, &saved_label).await;
        assert_content(case, "the $SAVED read", &drafted, &newest_draft);
        assert_eq!(
            drafted["Status"],
            json!("SAVED"),
            "case {case:?}: a flow with no published content reports SAVED, got {}",
            drafted["Status"]
        );

        // The write on the unqualified identifier publishes the content it carries.
        let published = write_content(&connect, &instance_id, &flow_id, &newest_draft).await;
        assert_eq!(
            published.status, 200,
            "case {case:?}: publishing the draft got {} {}",
            published.status, published.body
        );
        for (which, label_read) in [
            ("the unqualified read", flow_id.clone()),
            ("the $SAVED read", saved_label.clone()),
        ] {
            let flow = served_flow(&connect, case, &instance_id, &label_read).await;
            assert_content(case, which, &flow, &newest_draft);
            assert_eq!(
                flow["Status"],
                json!("PUBLISHED"),
                "case {case:?}: {which} of the now-published flow reports PUBLISHED, got {}",
                flow["Status"]
            );
        }

        // The listing reports the same status the reads do: it is the flow's, not a copy.
        let listed = connect
            .send_answer(
                "GET",
                &format!("/contact-flows-summary/{instance_id}?maxResults=100"),
                None,
            )
            .await;
        let summary = listed.body["ContactFlowSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no listing in {}", listed.body))
            .iter()
            .find(|entry| entry["Id"] == json!(flow_id))
            .unwrap_or_else(|| panic!("case {case:?}: the flow is not listed in {}", listed.body))
            .clone();
        assert_eq!(
            summary["ContactFlowStatus"],
            json!("PUBLISHED"),
            "case {case:?}: the summary reports the flow's status, got {}",
            summary["ContactFlowStatus"]
        );
    }
}
