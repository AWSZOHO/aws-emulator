// SPDX-License-Identifier: CC0-1.0

//! What an SSM document write MINTS, and what a refused one leaves behind.
//!
//! The rules under test:
//!
//! 1. **A version is minted only by an ACCEPTED update.** Every body `UpdateDocument` refuses
//!    — a step declaring no action or no name, a schema version no document schema is
//!    published for, content that is not well-formed in the format it declares, a body in the
//!    frozen schema generation — leaves the document exactly as it was: its `LatestVersion`,
//!    its version history and its default version are the ones it already had, and the next
//!    accepted update mints the version AFTER the last accepted one rather than one numbered
//!    by the refusals in between. The listing of that history reports the versions newest
//!    first with the default marker on the version the default names, and carries a
//!    continuation token only while a version is left over. (The SENTENCE each refusal states
//!    is pinned by `all/document_body_and_parameter_limit_refusals.rs`; what is asserted here
//!    is the state a refusal leaves.)
//! 2. **A Change Calendar document's `Description` is the one its CONTENT states**: no
//!    document write carries a description member, so the description a read reports is the
//!    calendar description the entry declares, per version, and an accepted update of the
//!    entry is what changes it.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router — through the crate's one test harness (`all/parameter_store.rs`), so
//! every read follows the write it reports and nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, router};

/// A body the schema 2.2 `Command` document under test is accepted with: its one step
/// declares both the members a step is read by, and `marker` is what makes one version's
/// content differ from another's.
fn command_body(marker: &str) -> String {
    format!(
        r#"{{"schemaVersion":"2.2","description":"{marker}","mainSteps":[{{"action":"aws:runShellScript","name":"run","inputs":{{"runCommand":["echo {marker}"]}}}}]}}"#
    )
}

/// A body in the FROZEN schema generation, which gains no version: that generation declares
/// what it runs as `runtimeConfig` plugin entries rather than as steps.
fn legacy_body(marker: &str) -> String {
    format!(
        r#"{{"schemaVersion":"1.2","description":"{marker}","runtimeConfig":{{"aws:runShellScript":{{"properties":[{{"id":"0.aws:runShellScript","runCommand":["echo {marker}"]}}]}}}}}}"#
    )
}

/// An iCalendar entry for a Change Calendar document, stating `description` as the calendar's
/// own description when one is given.
fn calendar_entry(description: Option<&str>, start: &str) -> String {
    let caldesc = description.map_or_else(String::new, |text| format!("X-WR-CALDESC:{text}\r\n"));
    format!(
        "BEGIN:VCALENDAR\r\nPRODID:-//AWS//Change Calendar 1.0//EN\r\nVERSION:2.0\r\n\
         X-CALENDAR-TYPE:DEFAULT_CLOSED\r\n{caldesc}BEGIN:VEVENT\r\nDTSTART:{start}\r\n\
         DTEND:{start}\r\nSUMMARY:window\r\nUID:{start}\r\nEND:VEVENT\r\nEND:VCALENDAR"
    )
}

/// RULE 1: a refused update appends nothing, and the accepted one that follows mints the next
/// version — whatever the refusals before it were.
#[tokio::test]
async fn a_refused_update_mints_no_version() {
    let router = router();
    let name = "MintingCommandDocument";
    let created = create_ok(
        &router,
        "the first version",
        &json!({ "Name": name, "Content": command_body("one"), "DocumentType": "Command" }),
    )
    .await;
    assert_eq!(
        (created["DocumentVersion"].clone(), created["LatestVersion"].clone()),
        (json!("1"), json!("1")),
        "the create mints version 1, got {created}"
    );

    // (case, the body the update carries, the format it declares, the error class)
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "a step declaring no action",
            r#"{"schemaVersion":"2.2","mainSteps":[{"name":"run"}]}"#.to_string(),
            "JSON",
            "InvalidDocumentContent",
        ),
        (
            "a step declaring no name",
            r#"{"schemaVersion":"2.2","mainSteps":[{"action":"aws:runShellScript"}]}"#.to_string(),
            "JSON",
            "InvalidDocumentContent",
        ),
        (
            "a step declaring neither, in a YAML body",
            "schemaVersion: '2.2'\nmainSteps:\n  - {inputs: {}}\n".to_string(),
            "YAML",
            "InvalidDocumentContent",
        ),
        (
            "a schema version no document schema is published for",
            r#"{"schemaVersion": "9.9", "description": "unsupported"}"#.to_string(),
            "JSON",
            "InvalidDocumentContent",
        ),
        (
            "content that is not well-formed JSON",
            r#"{"schemaVersion": "2.2", "description": "#.to_string(),
            "JSON",
            "InvalidDocumentContent",
        ),
        (
            "a body in the frozen schema generation",
            legacy_body("legacy"),
            "JSON",
            "InvalidDocumentSchemaVersion",
        ),
        (
            "content a version of this document already holds",
            command_body("one"),
            "JSON",
            "DuplicateDocumentContent",
        ),
    ];

    for (case, content, format, expected_code) in &rows {
        let (status, refused) = call(
            &router,
            "UpdateDocument",
            &json!({ "Name": name, "Content": content, "DocumentFormat": format }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, *expected_code),
            "case {case:?}: expected the refusal, got {status} {refused}"
        );

        // Nothing was appended: the document still has the one version, it is still the
        // default, and the history still holds exactly it.
        let described = describe_ok(&router, case, &json!({ "Name": name })).await;
        assert_eq!(
            (described["DocumentVersion"].clone(), described["LatestVersion"].clone()),
            (json!("1"), json!("1")),
            "case {case:?}: a refused update appends no version, got {described}"
        );
        let listed = list_versions_ok(&router, case, &json!({ "Name": name })).await;
        assert_eq!(
            (version_numbers(&listed), default_flags(&listed)),
            (vec!["1".to_string()], vec![true]),
            "case {case:?}: the history still holds the one default version, got {listed}"
        );
    }

    // The accepted update that follows mints the version after the one the create minted —
    // not one numbered by the refusals above.
    let (status, updated) = call(
        &router,
        "UpdateDocument",
        &json!({ "Name": name, "Content": command_body("two"), "DisplayName": "second" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an accepted update must succeed, got {status} {updated}"
    );
    let appended = updated["DocumentDescription"].clone();
    assert_eq!(
        (appended["DocumentVersion"].clone(), appended["LatestVersion"].clone()),
        (json!("2"), json!("2")),
        "the accepted update mints version 2, got {appended}"
    );
    let described = describe_ok(
        &router,
        "after the accepted update",
        &json!({ "Name": name, "DocumentVersion": "$LATEST" }),
    )
    .await;
    assert_eq!(
        (described["DocumentVersion"].clone(), described["LatestVersion"].clone()),
        (json!("2"), json!("2")),
        "the read confirms version 2, got {described}"
    );
    assert_eq!(
        described["DisplayName"],
        json!("second"),
        "the read reports the display name the accepted update set, got {described}"
    );

    // The update appended a version without moving the DEFAULT one, so a read naming no
    // selector still reports the version the default names, beside the new latest.
    let by_default = describe_ok(&router, "the default version", &json!({ "Name": name })).await;
    assert_eq!(
        (by_default["DocumentVersion"].clone(), by_default["LatestVersion"].clone()),
        (json!("1"), json!("2")),
        "the default version did not move with the update, got {by_default}"
    );

    // The history is the two versions, newest first, with the default marker on the version
    // the default still names — and a page that holds every version left carries NO token,
    // whether or not it is as large as the page asked for.
    for max_results in [None, Some(2), Some(50)] {
        let case = format!("a page of at most {max_results:?}");
        let mut request = json!({ "Name": name });
        if let Some(max_results) = max_results {
            request["MaxResults"] = json!(max_results);
        }
        let listed = list_versions_ok(&router, &case, &request).await;
        assert_eq!(
            version_numbers(&listed),
            vec!["2".to_string(), "1".to_string()],
            "case {case:?}: both versions, newest first, got {listed}"
        );
        assert_eq!(
            default_flags(&listed),
            vec![false, true],
            "case {case:?}: the default marker stays on the version the default names, got \
             {listed}"
        );
        assert_eq!(
            listed["NextToken"],
            Value::Null,
            "case {case:?}: a complete page carries no token, got {listed}"
        );
    }

    // A page SMALLER than the history does carry one, and following it reaches the rest.
    let first = list_versions_ok(
        &router,
        "a page of one",
        &json!({ "Name": name, "MaxResults": 1 }),
    )
    .await;
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("an incomplete page must carry a token, got {first}"))
        .to_string();
    let second = list_versions_ok(
        &router,
        "the page after it",
        &json!({ "Name": name, "MaxResults": 1, "NextToken": token }),
    )
    .await;
    assert_eq!(
        (version_numbers(&first), version_numbers(&second)),
        (vec!["2".to_string()], vec!["1".to_string()]),
        "following the token walks the history once, got {first} then {second}"
    );
    assert_eq!(
        second["NextToken"],
        Value::Null,
        "the last page carries no token, got {second}"
    );
}

/// RULE 2: the `Description` a Change Calendar document reports is the calendar description
/// its own entry states, and an accepted update of the entry changes it.
#[tokio::test]
async fn a_change_calendar_reports_the_description_its_entry_states() {
    let router = router();

    // (case, the description the entry states, what a read must report)
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "an entry stating a calendar description",
            Some("weekly change window"),
            json!("weekly change window"),
        ),
        (
            "an entry stating one with punctuation and spaces",
            Some("Q3 freeze: no changes, 09:00-17:00"),
            json!("Q3 freeze: no changes, 09:00-17:00"),
        ),
        ("an entry stating none at all", None, Value::Null),
    ];

    for (index, (case, description, expected)) in rows.iter().enumerate() {
        let name = format!("CalendarDescription{index}");
        let created = create_ok(
            &router,
            case,
            &json!({
                "Name": name,
                "Content": calendar_entry(*description, "20260302T090000Z"),
                "DocumentType": "ChangeCalendar",
                "DocumentFormat": "TEXT",
            }),
        )
        .await;
        assert_eq!(
            created["Description"], *expected,
            "case {case:?}: the create reports the entry's own description, got {created}"
        );
        let described = describe_ok(&router, case, &json!({ "Name": name })).await;
        assert_eq!(
            described["Description"], *expected,
            "case {case:?}: the read reports the entry's own description, got {described}"
        );
    }

    // An accepted update of the entry is what changes the description a read reports: the
    // write carries no description member of its own.
    let name = "CalendarDescriptionUpdated";
    create_ok(
        &router,
        "the calendar before the update",
        &json!({
            "Name": name,
            "Content": calendar_entry(Some("weekly change window"), "20260302T090000Z"),
            "DocumentType": "ChangeCalendar",
            "DocumentFormat": "TEXT",
        }),
    )
    .await;
    let (status, updated) = call(
        &router,
        "UpdateDocument",
        &json!({
            "Name": name,
            "Content": calendar_entry(Some("monthly change window"), "20260309T090000Z"),
            "DocumentFormat": "TEXT",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the calendar update must succeed, got {status} {updated}"
    );
    let described = describe_ok(
        &router,
        "the calendar after the update",
        &json!({ "Name": name, "DocumentVersion": "2" }),
    )
    .await;
    assert_eq!(
        described["Description"],
        json!("monthly change window"),
        "the read reports the description the accepted update stated, got {described}"
    );
    let first = describe_ok(
        &router,
        "the calendar's first version",
        &json!({ "Name": name, "DocumentVersion": "1" }),
    )
    .await;
    assert_eq!(
        first["Description"],
        json!("weekly change window"),
        "each version reports the description its own entry states, got {first}"
    );
}

/// The `DocumentVersion` of every entry of a version listing, in the order it reports them.
fn version_numbers(listed: &Value) -> Vec<String> {
    listed["DocumentVersions"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["DocumentVersion"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `IsDefaultVersion` flag of every entry of a version listing, in the same order.
fn default_flags(listed: &Value) -> Vec<bool> {
    listed["DocumentVersions"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["IsDefaultVersion"].as_bool().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default()
}

/// `CreateDocument`, asserting it succeeded, and returning its `DocumentDescription`.
async fn create_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, response) = call(router, "CreateDocument", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateDocument {body} must succeed, got {status} {response}"
    );
    response["DocumentDescription"].clone()
}

/// `DescribeDocument`'s `Document`, asserting the read succeeded.
async fn describe_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, response) = call(router, "DescribeDocument", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeDocument {body} must succeed, got {status} {response}"
    );
    response["Document"].clone()
}

/// `ListDocumentVersions`' whole response, asserting the read succeeded.
async fn list_versions_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, response) = call(router, "ListDocumentVersions", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListDocumentVersions {body} must succeed, got {status} {response}"
    );
    response
}
