// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateHubContent` and for the version a hub-content write
//! may address.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! crate-shared harness from [`crate::inference_deployment_lifecycle`]. The hub is created
//! by `CreateHub`, the content imported by `ImportHubContent`, updated by
//! `UpdateHubContent` and read back through `DescribeHubContent` — nothing is seeded into
//! the store.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: which
//! members an update writes and which it leaves alone, the version it addresses, the
//! refusals of an update that changes nothing or names a resource this account holds none
//! of, and the version ordering an import must respect.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region the harness signs for, and so the region every minted ARN names.
const REGION: &str = "us-east-1";

/// The hub every case imports into.
const HUB: &str = "update-hub";

/// A deadline far longer than the span this state gives an import's `Importing` status, so
/// a loaded runner cannot fail the wait: nothing here asserts on how long the transition
/// took, only that the version reaches the status the clock owes it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll below waits before looking again. It bounds how often the condition
/// is re-read, not how long the test waits for it.
const POLL_EVERY: Duration = Duration::from_millis(20);

/// The `HubContentType` these cases import and update: a content type the service holds a
/// document validator for, as every modelled type is
/// (`smithy_query(query="shape",shape="HubContentType")`).
const TYPE: &str = "Notebook";

/// How this service refuses an update that carries none of the members it could change.
/// The fields are `UpdateHubContent`'s own optional members, in the order the operation's
/// input declares them (`smithy_query(query="operation",operation="UpdateHubContent")`).
const UPDATE_INCOMPLETE: &str = "Update request is incomplete. You must provide a value for \
     at least one of the following fields: HubContentDisplayName, HubContentDescription, \
     HubContentMarkdown, HubContentSearchKeywords, or SupportStatus.";

/// How this service refuses an import of a version below the content's current revision.
const VERSION_BELOW_LATEST: &str =
    "You cannot import hub content with a version smaller than the latest version.";

/// The ARN one VERSION of a hub content in [`HUB`] is minted with.
fn content_arn(name: &str, version: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{TYPE}/{name}/{version}")
}

fn hub_arn() -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub/{HUB}")
}

/// An emulator holding [`HUB`], created over the wire.
async fn emulator_with_hub() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": HUB, "HubDescription": "a hub to update content in" }),
        )
        .await;
    emulator
}

/// An `ImportHubContent` body: the four required members, plus whatever `extra` carries.
fn import_request(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "HubName": HUB,
        "HubContentName": name,
        "HubContentType": TYPE,
        "DocumentSchemaVersion": "1.0.0",
        "HubContentDocument": r#"{"Notebook":"intro.ipynb"}"#,
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member.clone()] = value.clone();
    }
    body
}

/// A `DescribeHubContent` body for `name`, at `version` when one is named.
fn describe_request(name: &str, version: Option<&str>) -> Value {
    let mut body = json!({
        "HubName": HUB,
        "HubContentType": TYPE,
        "HubContentName": name,
    });
    if let Some(version) = version {
        body["HubContentVersion"] = json!(version);
    }
    body
}

/// An `UpdateHubContent` body: the four members that NAME the version, plus whatever
/// `changes` carries.
fn update_request(name: &str, version: &str, changes: &Value) -> Value {
    let mut body = json!({
        "HubName": HUB,
        "HubContentType": TYPE,
        "HubContentName": name,
        "HubContentVersion": version,
    });
    for (member, value) in changes.as_object().expect("an object of changed members") {
        body[member.clone()] = value.clone();
    }
    body
}

/// The members the import below stores, which an update that names none of them leaves
/// exactly as they are. `HubContentMarkdown` is deliberately absent, so a case can prove
/// an update ADDS a member the import never carried.
fn imported_members() -> Value {
    json!({
        "HubContentDisplayName": "the imported display name",
        "HubContentDescription": "the imported description",
        "HubContentSearchKeywords": ["imported"],
        "SupportStatus": "Supported",
    })
}

/// Read the content again until `DescribeHubContent` reports the `Available` status the
/// clock owes the import, or a generous deadline passes: the wait is on the CONDITION,
/// never on a fixed time.
async fn poll_until_available(emulator: &Emulator, case: &str, name: &str, version: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeHubContent", &describe_request(name, Some(version)))
            .await;
        let status = str_field(&described, "HubContentStatus");
        if status == "Available" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected {name} to reach Available before the deadline, \
             last reported {status:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Import `name` at `version` carrying [`imported_members`], and wait for the version the
/// clock owes its `Available` transition.
async fn imported(emulator: &Emulator, case: &str, name: &str, version: &str) -> Value {
    let mut extra = imported_members();
    extra["HubContentVersion"] = json!(version);
    emulator
        .ok("ImportHubContent", &import_request(name, extra))
        .await;
    poll_until_available(emulator, case, name, version).await
}

/// The timestamp a describe reports for `member`, as the awsJson protocols put it on the
/// wire (epoch seconds, fractional).
fn timestamp(body: &Value, member: &str) -> f64 {
    body.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("expected a timestamp member {member} in {body}"))
}

/// RULE: an update writes every member it carries onto the stored version it names and
/// leaves every member it omits exactly as stored, and the reader replays what it wrote.
#[tokio::test]
async fn an_update_writes_the_members_it_carries_and_leaves_the_rest() {
    // Rows differ along WHICH of the changeable members the request carries — every one of
    // them, one of each kind on its own (a string the import stored, a string it never
    // carried, the list, the enum), and a list emptied rather than replaced.
    let cases: Vec<(&str, Value)> = vec![
        (
            "every-member",
            json!({
                "HubContentDisplayName": "the updated display name",
                "HubContentDescription": "the updated description",
                "HubContentMarkdown": "# Retired\n\nUse the successor notebook.",
                "HubContentSearchKeywords": ["imported", "deprecated"],
                "SupportStatus": "Deprecated",
            }),
        ),
        (
            "display-name-only",
            json!({ "HubContentDisplayName": "a new display name" }),
        ),
        (
            "markdown-the-import-never-carried",
            json!({ "HubContentMarkdown": "the markdown an import omitted" }),
        ),
        (
            "keywords-only",
            json!({ "HubContentSearchKeywords": ["one", "two", "three"] }),
        ),
        (
            "keywords-emptied",
            json!({ "HubContentSearchKeywords": [] }),
        ),
        (
            "support-status-only",
            json!({ "SupportStatus": "Restricted" }),
        ),
        (
            "description-and-support-status",
            json!({
                "HubContentDescription": "deprecated in favour of the successor",
                "SupportStatus": "Deprecated",
            }),
        ),
    ];

    for (case, changes) in cases {
        let emulator = emulator_with_hub().await;
        let name = "updated-content";
        let version = "1.0.0";
        let before = imported(&emulator, case, name, version).await;

        let updated = emulator
            .ok("UpdateHubContent", &update_request(name, version, &changes))
            .await;
        assert_eq!(
            str_field(&updated, "HubArn"),
            hub_arn(),
            "case {case}: the hub's own ARN, got {updated:?}"
        );
        assert_eq!(
            str_field(&updated, "HubContentArn"),
            content_arn(name, version),
            "case {case}: the updated version's ARN, got {updated:?}"
        );

        let after = emulator
            .ok("DescribeHubContent", &describe_request(name, Some(version)))
            .await;
        // Every changeable member: the value the update carried when it carried one, and
        // the value the import stored when it did not.
        for member in [
            "HubContentDisplayName",
            "HubContentDescription",
            "HubContentMarkdown",
            "HubContentSearchKeywords",
            "SupportStatus",
        ] {
            let expected = match (changes.get(member), imported_members().get(member)) {
                (Some(carried), _) => Some(carried.clone()),
                (None, Some(stored)) => Some(stored.clone()),
                (None, None) => None,
            };
            assert_eq!(
                after.get(member).cloned(),
                expected,
                "case {case}: member {member} after the update, got {after:?}"
            );
        }
        // The document and the members an update cannot change are untouched.
        for member in [
            "HubContentDocument",
            "DocumentSchemaVersion",
            "HubContentVersion",
            "HubContentArn",
            "HubContentStatus",
            "CreationTime",
        ] {
            assert_eq!(
                after.get(member),
                before.get(member),
                "case {case}: member {member} is not an update's to change, got {after:?}"
            );
        }
        // The update is a modification, so the version's last-modified instant is at or
        // after its creation instant — compared between two values the service itself
        // reports, never against the wall clock.
        assert!(
            timestamp(&after, "LastModifiedTime") >= timestamp(&after, "CreationTime"),
            "case {case}: LastModifiedTime must not precede CreationTime, got {after:?}"
        );
    }
}

/// RULE: an update carrying none of the members it could change asks for no change and is
/// refused, and the stored version keeps every value it had.
#[tokio::test]
async fn an_update_that_changes_nothing_is_refused() {
    let emulator = emulator_with_hub().await;
    let name = "unchanged-content";
    let version = "1.0.0";
    let before = imported(&emulator, "no-changeable-member", name, version).await;

    // Rows differ along what the request carries BESIDE the four members that name the
    // version: nothing at all, and a member of the operation's input that is not one of the
    // changeable ones (the version is named twice over, which changes nothing).
    let cases: Vec<(&str, Value)> = vec![
        ("nothing-but-the-required-members", json!({})),
        (
            "only-the-members-that-name-the-version",
            json!({ "HubContentVersion": version }),
        ),
    ];
    for (case, changes) in cases {
        let (status, refused) = emulator
            .call("UpdateHubContent", &update_request(name, version, &changes))
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            UPDATE_INCOMPLETE,
            "case {case}: refusal message, got {refused:?}"
        );
    }

    let after = emulator
        .ok("DescribeHubContent", &describe_request(name, Some(version)))
        .await;
    for member in [
        "HubContentDisplayName",
        "HubContentDescription",
        "HubContentSearchKeywords",
        "SupportStatus",
        "LastModifiedTime",
    ] {
        assert_eq!(
            after.get(member),
            before.get(member),
            "case refused-update: member {member} must be untouched, got {after:?}"
        );
    }
}

/// RULE: an update addresses exactly the version its members name — the content's other
/// versions keep every value they had.
#[tokio::test]
async fn an_update_addresses_only_the_version_it_names() {
    // Rows differ along WHICH of the versions the hub holds is updated: the first, a middle
    // one, and the latest — including versions whose dotted components order differently
    // from their text.
    let held = ["1.0.0", "1.9.0", "1.10.0"];
    for updated_version in held {
        let emulator = emulator_with_hub().await;
        let name = "multi-version";
        for version in held {
            imported(&emulator, updated_version, name, version).await;
        }

        let display_name = format!("display name of {updated_version}");
        emulator
            .ok(
                "UpdateHubContent",
                &update_request(
                    name,
                    updated_version,
                    &json!({ "HubContentDisplayName": display_name }),
                ),
            )
            .await;

        for version in held {
            let described = emulator
                .ok("DescribeHubContent", &describe_request(name, Some(version)))
                .await;
            let expected = if version == updated_version {
                display_name.clone()
            } else {
                str_field(&imported_members(), "HubContentDisplayName")
            };
            assert_eq!(
                str_field(&described, "HubContentDisplayName"),
                expected,
                "case {updated_version}: version {version}'s display name, got {described:?}"
            );
        }
    }
}

/// RULE: an update of a hub, a content or a content version this account holds none of is
/// refused with the modelled `ResourceNotFound` and the family's own sentence.
#[tokio::test]
async fn an_unresolvable_update_is_refused_with_resource_not_found() {
    let emulator = emulator_with_hub().await;
    let name = "present-content";
    imported(&emulator, "present", name, "1.0.0").await;

    let changes = json!({ "HubContentDisplayName": "a name nothing takes" });
    // Rows differ along WHICH identifier resolves to nothing — the hub, the content name,
    // the content type and the version — and each carries the sentence that names what the
    // request could not resolve.
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "unknown-hub",
            update_request(name, "1.0.0", &changes),
            "Hub with name nothing-here does not exist.".to_string(),
        ),
        (
            "unknown-content-name",
            update_request("nothing-here", "1.0.0", &changes),
            "Hub content with name nothing-here does not exist.".to_string(),
        ),
        (
            "another-content-type",
            update_request(name, "1.0.0", &changes),
            format!("Hub content with name {name} does not exist."),
        ),
        (
            "version-never-imported",
            update_request(name, "2.0.0", &changes),
            format!("Hub content with name {name} does not exist."),
        ),
    ];
    for (case, mut body, expected) in cases {
        if case == "unknown-hub" {
            body["HubName"] = json!("nothing-here");
        }
        if case == "another-content-type" {
            body["HubContentType"] = json!("Model");
        }
        let (status, refused) = emulator.call("UpdateHubContent", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case}: refusal message, got {refused:?}"
        );
    }
}

/// RULE: a content's versions only move forward — an import naming a `HubContentVersion`
/// that orders below the greatest version the hub already holds of that content is refused
/// and records nothing, while the greatest version itself is the collision the operation
/// models and anything above it is imported.
#[tokio::test]
async fn an_import_below_the_latest_version_is_refused() {
    let emulator = emulator_with_hub().await;
    let name = "forward-only";
    // The hub holds these two, so the content's current revision is the second — whose
    // dotted components order ABOVE the first even though its text does not.
    for version in ["1.9.0", "1.10.0"] {
        emulator
            .ok(
                "ImportHubContent",
                &import_request(name, json!({ "HubContentVersion": version })),
            )
            .await;
    }

    // Rows differ along where the requested version sits relative to the greatest held one:
    // far below, just below in component order (and above it in text order), the greatest
    // itself, the next revision above it, and far above.
    let cases: [(&str, u16, &str); 6] = [
        ("far-below", 400, "0.0.1"),
        ("below-in-component-order", 400, "1.9.9"),
        ("below-but-above-in-text-order", 400, "1.2.0"),
        ("the-greatest-held", 400, "1.10.0"),
        ("the-next-revision", 200, "1.10.1"),
        ("far-above", 200, "9999.0.0"),
    ];
    for (case, expected_status, version) in cases {
        let (status, answered) = emulator
            .call(
                "ImportHubContent",
                &import_request(name, json!({ "HubContentVersion": version })),
            )
            .await;
        assert_eq!(
            status, expected_status,
            "case {case}: version {version}, got {status} {answered}"
        );
        if expected_status == 200 {
            assert_eq!(
                str_field(&answered, "HubContentArn"),
                content_arn(name, version),
                "case {case}: the imported version's ARN, got {answered:?}"
            );
            continue;
        }
        if case == "the-greatest-held" {
            // A version the hub already holds is the collision this operation models, not
            // a version below the latest.
            assert_eq!(
                error_code(&answered),
                "ResourceInUse",
                "case {case}: error code, got {answered:?}"
            );
            continue;
        }
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case}: error code, got {answered:?}"
        );
        assert_eq!(
            message(&answered),
            VERSION_BELOW_LATEST,
            "case {case}: refusal message, got {answered:?}"
        );
        let (described, refused) = emulator
            .call("DescribeHubContent", &describe_request(name, Some(version)))
            .await;
        assert_eq!(
            described, 400,
            "case {case}: a refused import must record nothing, got {described} {refused}"
        );
    }

    // An import that names NO version is never below the latest: it mints the next
    // revision above whatever the hub now holds.
    let minted = emulator
        .ok("ImportHubContent", &import_request(name, json!({})))
        .await;
    assert_eq!(
        str_field(&minted, "HubContentArn"),
        content_arn(name, "9999.0.1"),
        "case no-version-named: the next revision above the greatest held, got {minted:?}"
    );
}
