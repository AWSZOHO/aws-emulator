// SPDX-License-Identifier: CC0-1.0

//! What a State Manager association reports as its `Parameters`: the runtime configuration it
//! applies the document with, RESOLVED against that document's own declared parameters.
//!
//! RULE 1 — "the parameters for the runtime configuration of the document"
//! (`smithy_query(query="doc",shape="CreateAssociationRequest",member="Parameters")`) is the
//! configuration the association RUNS the document with: the values the write supplied, plus
//! the DEFAULT the document declares for every other parameter it declares — the default is
//! what makes a declared parameter optional for the write in the first place — and nothing at
//! all for a parameter that has neither. A parameter of a type that takes several values
//! (`StringList`, `MapList`) is stated by each element of the list its default is, one of a
//! single-valued type (`String`, `Integer`, `Boolean`, `StringMap`) by the one value its
//! default is.
//!
//! RULE 2 — that resolved map is what EVERY read of the association reports: the create's own
//! answer, `DescribeAssociation`, and each row of `ListAssociationVersions`; an update's
//! answer resolves the version it appends the same way.
//!
//! RULE 3 — which DOCUMENT VERSION the association applies is the selector the write supplied,
//! or the default selector (`$DEFAULT`) where it named none ("Can be a specific version or the
//! default version", same shape's `DocumentVersion`), on every projection of the association —
//! while an `AssociationVersionInfo` reports "the version of an SSM document used when the
//! association version was created"
//! (`smithy_query(query="doc",shape="AssociationVersionInfo",member="DocumentVersion")`), so a
//! version created without one carries no such member.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — through the harness in
//! `all/state_manager_associations.rs`; nothing reaches into the state struct, so a response
//! that is not computed from the persisted document and association cannot pass.
//!
//! The rows differ along what the rule generalises over: how many parameters the document
//! declares, which of them the write supplies, whether a declared parameter has a default at
//! all, the TYPE of the parameter a default is declared for (single-valued and list-valued),
//! and the form of the default (text, empty text, a number, a list of several values).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{call, created, described, service, NODE};

/// One document this suite writes: the parameters its content declares, and the name it is
/// written under.
struct Document {
    name: &'static str,
    /// The `parameters` element of the content, verbatim.
    parameters: Value,
}

/// A `Command` document declaring `parameters`, in the schema the command-document reference
/// documents for a `aws:runShellScript` step.
fn command_content(parameters: &Value) -> String {
    let document = json!({
        "schemaVersion": "2.2",
        "description": "A command document whose parameters this suite declares.",
        "parameters": parameters,
        "mainSteps": [
            {
                "action": "aws:runShellScript",
                "name": "runShell",
                "inputs": { "runCommand": ["echo hi"] },
            }
        ],
    });
    serde_json::to_string(&document).expect("the document content serializes")
}

/// Write `document` through this service's own `CreateDocument`.
async fn write_document(router: &MultiServiceRouter, case: &str, document: &Document) {
    let (status, response) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": document.name,
            "Content": command_content(&document.parameters),
            "DocumentType": "Command",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the document the association applies must be created, got {status} \
         {response}"
    );
}

/// The `Parameters` member of a body, as a JSON object (`{}` when the body carries none, so a
/// failing assertion states what was reported rather than panicking).
fn parameters_of(body: &Value) -> Value {
    body.get("Parameters").cloned().unwrap_or(json!(null))
}

/// The rows of `ListAssociationVersions` for `association_id`, newest version first.
async fn versions(router: &MultiServiceRouter, case: &str, association_id: &str) -> Vec<Value> {
    let (status, response) = call(
        router,
        "ListAssociationVersions",
        &json!({ "AssociationId": association_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the association's versions must be listed, got {status} {response}"
    );
    response["AssociationVersions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row: the document the association applies, what the create supplies for it and the
/// parameter map every read of the association then has to report.
struct Row {
    case: &'static str,
    document: Document,
    /// The `Parameters` the create carries, or `None` for a create that carries the member not
    /// at all.
    supplied: Option<Value>,
    /// The resolved map every read reports.
    resolved: Value,
}

/// RULES 1 and 2: the create's answer, the describe and every version row report the document's
/// declared parameters resolved — supplied values first, each other declared parameter at its
/// own default.
#[tokio::test]
async fn an_association_reports_the_documents_parameters_resolved() {
    let rows: Vec<Row> = vec![
        Row {
            case: "one declared parameter with a text default the create does not supply",
            document: Document {
                name: "DefaultedText",
                parameters: json!({
                    "Colour": { "type": "String", "default": "blue" },
                }),
            },
            supplied: None,
            resolved: json!({ "Colour": ["blue"] }),
        },
        Row {
            case: "the same parameter, supplied: the value supplied stands, not the default",
            document: Document {
                name: "DefaultedOverridden",
                parameters: json!({
                    "Colour": { "type": "String", "default": "blue" },
                }),
            },
            supplied: Some(json!({ "Colour": ["green"] })),
            resolved: json!({ "Colour": ["green"] }),
        },
        Row {
            case: "a required parameter supplied beside two defaulted ones",
            document: Document {
                name: "DefaultedBeside",
                parameters: json!({
                    "Script": { "type": "StringList" },
                    "WorkingDirectory": { "type": "String", "default": "" },
                    "TimeoutSeconds": { "type": "String", "default": "3600" },
                }),
            },
            supplied: Some(json!({ "Script": ["echo one", "echo two"] })),
            resolved: json!({
                "Script": ["echo one", "echo two"],
                "WorkingDirectory": [""],
                "TimeoutSeconds": ["3600"],
            }),
        },
        Row {
            case: "a list-typed parameter whose default states several values",
            document: Document {
                name: "DefaultedList",
                parameters: json!({
                    "Commands": { "type": "StringList", "default": ["echo one", "echo two"] },
                }),
            },
            supplied: None,
            resolved: json!({ "Commands": ["echo one", "echo two"] }),
        },
        Row {
            case: "a list-typed parameter whose default states no value at all",
            document: Document {
                name: "DefaultedEmptyList",
                parameters: json!({
                    "Commands": { "type": "StringList", "default": [] },
                }),
            },
            supplied: None,
            resolved: json!({ "Commands": [] }),
        },
        Row {
            case: "a default written as a number, reported as the value it states",
            document: Document {
                name: "DefaultedNumber",
                parameters: json!({
                    "Retries": { "type": "Integer", "default": 3 },
                }),
            },
            supplied: None,
            resolved: json!({ "Retries": ["3"] }),
        },
        Row {
            case: "a document declaring one parameter with no default, supplied by the create",
            document: Document {
                name: "UndefaultedOnly",
                parameters: json!({
                    "Script": { "type": "StringList" },
                }),
            },
            supplied: Some(json!({ "Script": ["echo only"] })),
            resolved: json!({ "Script": ["echo only"] }),
        },
    ];

    for row in rows {
        let (router, _engine) = service();
        write_document(&router, row.case, &row.document).await;

        let mut request = json!({ "Name": row.document.name, "InstanceId": NODE });
        if let Some(supplied) = &row.supplied {
            request["Parameters"] = supplied.clone();
        }
        let created = created(&router, row.case, &request).await;
        assert_eq!(
            parameters_of(&created),
            row.resolved,
            "case {:?}: the create reports the document's parameters resolved, got {}",
            row.case,
            parameters_of(&created)
        );

        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: the create reports an id, got {created}", row.case))
            .to_string();
        let read = described(
            &router,
            row.case,
            &json!({ "AssociationId": &association_id }),
        )
        .await;
        assert_eq!(
            parameters_of(&read),
            row.resolved,
            "case {:?}: the read reports what the create persisted, got {}",
            row.case,
            parameters_of(&read)
        );

        let listed = versions(&router, row.case, &association_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {:?}: a create mints one version, got {listed:?}",
            row.case
        );
        assert_eq!(
            parameters_of(&listed[0]),
            row.resolved,
            "case {:?}: the version row carries the parameters that version applies, got {}",
            row.case,
            parameters_of(&listed[0])
        );
    }
}

/// RULES 1 and 2 for an UPDATE: the version an update appends carries the parameters that call
/// supplied, resolved against the document that version applies.
#[tokio::test]
async fn an_update_resolves_the_parameters_of_the_version_it_appends() {
    let case = "an update supplying one of three declared parameters";
    let (router, _engine) = service();
    let document = Document {
        name: "UpdatedDefaults",
        parameters: json!({
            "Script": { "type": "StringList" },
            "WorkingDirectory": { "type": "String", "default": "/tmp" },
        }),
    };
    write_document(&router, case, &document).await;

    let created = created(
        &router,
        case,
        &json!({
            "Name": document.name,
            "Targets": [{ "Key": "InstanceIds", "Values": [NODE] }],
            "Parameters": { "Script": ["echo first"] },
        }),
    )
    .await;
    let association_id = created["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports an id, got {created}"))
        .to_string();

    let (status, updated) = call(
        &router,
        "UpdateAssociation",
        &json!({
            "AssociationId": &association_id,
            "Name": document.name,
            "Parameters": { "Script": ["echo second"] },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update must be served, got {status} {updated}"
    );
    let applied = updated["AssociationDescription"].clone();
    let resolved = json!({ "Script": ["echo second"], "WorkingDirectory": ["/tmp"] });
    assert_eq!(
        parameters_of(&applied),
        resolved,
        "case {case:?}: the update reports the parameters of the version it appended, got {}",
        parameters_of(&applied)
    );

    let read = described(
        &router,
        case,
        &json!({ "AssociationId": &association_id }),
    )
    .await;
    assert_eq!(
        parameters_of(&read),
        resolved,
        "case {case:?}: a read of the association reports what the update persisted, got {}",
        parameters_of(&read)
    );
    let listed = versions(&router, case, &association_id).await;
    let reported: Vec<Value> = listed.iter().map(parameters_of).collect();
    assert_eq!(
        reported,
        vec![
            resolved,
            json!({ "Script": ["echo first"], "WorkingDirectory": ["/tmp"] }),
        ],
        "case {case:?}: each version row carries the parameters that version applied, got \
         {reported:?}"
    );
}

/// RULE 3: the version selector a read reports is the one the write supplied, defaulted where
/// it named none — while a version row reports the selector that write stated and nothing for a
/// version created without one.
#[tokio::test]
async fn the_reported_document_version_is_the_selector_the_write_supplied() {
    // (case, the DocumentVersion the create carries, what the description reports, what the
    // version row reports)
    let rows: [(&str, Option<&str>, &str, Option<&str>); 2] = [
        (
            "a create naming no document version",
            None,
            "$DEFAULT",
            None,
        ),
        (
            "a create naming the document's first version",
            Some("1"),
            "1",
            Some("1"),
        ),
    ];

    for (case, supplied, described_version, row_version) in rows {
        let (router, _engine) = service();
        let document = Document {
            name: "VersionedParameters",
            parameters: json!({ "Colour": { "type": "String", "default": "blue" } }),
        };
        write_document(&router, case, &document).await;

        let mut request = json!({ "Name": document.name, "InstanceId": NODE });
        if let Some(supplied) = supplied {
            request["DocumentVersion"] = json!(supplied);
        }
        let created = created(&router, case, &request).await;
        assert_eq!(
            created["DocumentVersion"].as_str(),
            Some(described_version),
            "case {case:?}: the create reports which version the association applies, got \
             {created}"
        );

        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports an id, got {created}"))
            .to_string();
        let read = described(&router, case, &json!({ "AssociationId": &association_id })).await;
        assert_eq!(
            read["DocumentVersion"].as_str(),
            Some(described_version),
            "case {case:?}: the read reports the same selector the create did, got {read}"
        );

        let listed = versions(&router, case, &association_id).await;
        assert_eq!(
            listed[0]["DocumentVersion"].as_str(),
            row_version,
            "case {case:?}: the version row reports the selector its own write stated, got {}",
            listed[0]
        );
    }
}
