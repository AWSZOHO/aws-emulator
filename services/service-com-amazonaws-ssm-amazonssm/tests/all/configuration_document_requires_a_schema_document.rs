// SPDX-License-Identifier: CC0-1.0

//! The document a create has to name ANOTHER document for: an AppConfig configuration.
//!
//! The rule under test, stated over a table whose rows differ along the member the rule
//! generalises over — the document TYPE, with the body and the format each type's content takes:
//!
//! **A create of a document whose content Systems Manager validates against another document is
//! admitted only when the request names that document, and mints nothing otherwise.**
//! `Requires` "is used exclusively by AppConfig. When a user creates an AppConfig configuration
//! in an SSM document, the user must also specify a required document for validation purposes.
//! In this case, an ApplicationConfiguration document requires an ApplicationConfigurationSchema
//! document for validation purposes"
//! (`smithy_query(query="doc",shape="CreateDocumentRequest",member="Requires")`) — so the
//! configuration is the one document type whose create cannot be served without it: there would
//! be nothing to validate the configuration against. Every OTHER type carries its own content
//! and names no required document at all.
//!
//! The first table spans EVERY value the model declares for `DocumentType`
//! (`smithy_query(query="shape",shape="DocumentType")`, 17 values), so the rule is read as the
//! per-type rule it is rather than as a pair of cases; the second holds the configuration's own
//! content to nothing beyond being readable in the format the request declared, because the
//! schema a configuration is validated against is the one the REQUIRED document carries and not
//! a declaration of its own.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing here reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The document type whose content is an AppConfig configuration: the one validated against
/// another document.
const CONFIGURATION: &str = "ApplicationConfiguration";

/// The document type a configuration is validated against.
const CONFIGURATION_SCHEMA: &str = "ApplicationConfigurationSchema";

/// A JSON Schema document, which is what a configuration SCHEMA document's content is.
const SCHEMA_BODY: &str = r#"{"$schema":"http://json-schema.org/draft-07/schema#","type":"object"}"#;

/// An AppConfig configuration body: configuration data, declaring no Systems Manager document
/// schema of its own.
const CONFIGURATION_BODY: &str = r#"{"flags":{"newCheckout":{"enabled":true}}}"#;

/// An iCalendar body, which is what a Change Calendar document's content is.
const CALENDAR_BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nSUMMARY:window\r\nEND:VCALENDAR";

/// One row of the document-type table: the type, the content a document of that type carries and
/// the format that content is written in.
///
/// The bodies are the ones each type's schema generation requires — the generations are the
/// per-type schema versions Systems Manager publishes ("Systems Manager document schemas and
/// features" in the AWS Systems Manager User Guide), so a step document declares the steps member
/// of its generation and the types carrying no Systems Manager schema carry free-form content.
const TYPE_ROWS: &[(&str, &str, &str)] = &[
    (
        "Command",
        r#"{"schemaVersion":"2.2","mainSteps":[{"name":"run","action":"aws:runShellScript",
            "inputs":{"runCommand":["echo hi"]}}]}"#,
        "JSON",
    ),
    (
        "Policy",
        r#"{"schemaVersion":"2.2","mainSteps":[{"name":"gather",
            "action":"aws:softwareInventory","inputs":{}}]}"#,
        "JSON",
    ),
    (
        "Automation",
        r#"{"schemaVersion":"0.3","mainSteps":[{"name":"wait","action":"aws:sleep",
            "inputs":{"Duration":"PT0S"}}]}"#,
        "JSON",
    ),
    (
        "Automation.ChangeTemplate",
        r#"{"schemaVersion":"0.3","mainSteps":[{"name":"wait","action":"aws:sleep",
            "inputs":{"Duration":"PT0S"}}]}"#,
        "JSON",
    ),
    (
        "Session",
        r#"{"schemaVersion":"1.0","sessionType":"Standard_Stream"}"#,
        "JSON",
    ),
    (
        "Package",
        r#"{"schemaVersion":"2.0","packages":{"amazon":{"_any":{"_any":{"file":"pkg.zip"}}}}}"#,
        "JSON",
    ),
    ("ChangeCalendar", CALENDAR_BODY, "TEXT"),
    (CONFIGURATION, CONFIGURATION_BODY, "JSON"),
    (CONFIGURATION_SCHEMA, SCHEMA_BODY, "JSON"),
    ("AutoApprovalPolicy", r#"{"approve":"always"}"#, "JSON"),
    ("ManualApprovalPolicy", r#"{"approvers":["ops"]}"#, "JSON"),
    (
        "CloudFormation",
        r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
        "JSON",
    ),
    (
        "ConformancePackTemplate",
        r#"{"Resources":{"Rule":{"Type":"AWS::Config::ConfigRule"}}}"#,
        "JSON",
    ),
    ("DeploymentStrategy", r#"{"GrowthFactor":25}"#, "JSON"),
    ("ProblemAnalysis", r#"{"analysis":"latency"}"#, "JSON"),
    ("ProblemAnalysisTemplate", r#"{"analysis":"template"}"#, "JSON"),
    ("QuickSetup", r#"{"ConfigurationType":"SSM"}"#, "JSON"),
];

/// `CreateDocument` with `body`, returning `(status, body)`.
async fn create(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "CreateDocument", body).await
}

/// `DescribeDocument` of `name`, returning `(status, body)`.
async fn describe(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "DescribeDocument", &json!({ "Name": name })).await
}

/// What a create naming no required document is refused with, for the type that has to name
/// one: fixed text and the document TYPE the request stated.
fn requires_empty_message(document_type: &str) -> String {
    format!("DocumentRequires cannot be empty when creating a document of type {document_type}")
}

/// RULE: of every document type the model declares, the AppConfig CONFIGURATION is the one whose
/// create has to name the document that validates it — a create of one naming none is refused
/// `ValidationException` and mints nothing, while a create of every other type is served without
/// naming a required document.
#[tokio::test]
async fn only_the_configuration_document_has_to_name_the_document_that_validates_it() {
    let router = router();

    for (index, (document_type, content, format)) in TYPE_ROWS.iter().enumerate() {
        let name = format!("RequiredDocumentRule{index}");
        let (status, response) = create(
            &router,
            &json!({
                "Name": name,
                "Content": content,
                "DocumentType": document_type,
                "DocumentFormat": format,
            }),
        )
        .await;
        if *document_type == CONFIGURATION {
            let expected = requires_empty_message(document_type);
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (400, "ValidationException".to_string(), expected.clone()),
                "case {document_type:?}: expected 400 ValidationException {expected:?}, got \
                 {status} {response}"
            );
            let (read_status, read) = describe(&router, &name).await;
            assert_eq!(
                (read_status, error_code(&read)),
                (400, "InvalidDocument".to_string()),
                "case {document_type:?}: a refused create mints no document, got {read_status} \
                 {read}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {document_type:?}: a type that names no required document is created, got \
             {status} {response}"
        );
        let (read_status, read) = describe(&router, &name).await;
        assert_eq!(
            (read_status, read["Document"]["DocumentType"].clone()),
            (200, json!(document_type)),
            "case {document_type:?}: the created document reads back as its own type, got \
             {read_status} {read}"
        );
    }

    // The create the rule refused is served once it names the document that validates it, which
    // is what makes the refusal a rule about the REQUEST rather than about the name: the one
    // name is still free, because the refused create minted nothing under it.
    let schema = "RequiredDocumentRuleSchema";
    let (status, response) = create(
        &router,
        &json!({
            "Name": schema,
            "Content": SCHEMA_BODY,
            "DocumentType": CONFIGURATION_SCHEMA,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the document a configuration is validated against is created without requiring one \
         itself, got {status} {response}"
    );
    let refused_name = TYPE_ROWS
        .iter()
        .position(|(document_type, _, _)| *document_type == CONFIGURATION)
        .map(|index| format!("RequiredDocumentRule{index}"))
        .expect("the table carries the configuration type");
    let (status, response) = create(
        &router,
        &json!({
            "Name": refused_name,
            "Content": CONFIGURATION_BODY,
            "DocumentType": CONFIGURATION,
            "Requires": [{ "Name": schema }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the refused create is served once it names the document that validates it, got \
         {status} {response}"
    );
    let (read_status, read) = describe(&router, &refused_name).await;
    assert_eq!(
        (
            read_status,
            read["Document"]["DocumentType"].clone(),
            read["Document"]["Requires"].clone(),
        ),
        (
            200,
            json!(CONFIGURATION),
            json!([{ "Name": schema, "Version": "1" }]),
        ),
        "the created configuration reads back naming the document that validates it, got \
         {read_status} {read}"
    );
}

/// RULE: a configuration's own content is held to nothing beyond being readable in the format
/// the request declared — the schema it is validated against is the REQUIRED document's, not a
/// declaration of its own — so a body that declares no Systems Manager document schema is
/// registered and read back with the empty `SchemaVersion`.
///
/// The rows differ along the shape of the configuration data (a flat member, nested members, a
/// list-valued member, a number), whether the body declares a JSON Schema dialect of its own, and
/// the format it is written in.
#[tokio::test]
async fn a_configuration_body_declaring_no_schema_is_registered_against_the_required_document() {
    let router = router();
    let schema = "ConfigurationBodySchema";
    let (status, response) = create(
        &router,
        &json!({
            "Name": schema,
            "Content": SCHEMA_BODY,
            "DocumentType": CONFIGURATION_SCHEMA,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the document the configurations are validated against is created first, got {status} \
         {response}"
    );

    // (case, the configuration content, the format it is written in)
    let rows: &[(&str, &str, &str)] = &[
        ("a flat configuration", r#"{"enabled":true}"#, "JSON"),
        (
            "nested configuration data",
            r#"{"flags":{"newCheckout":{"enabled":true,"weight":5}}}"#,
            "JSON",
        ),
        (
            "a list-valued member",
            r#"{"regions":["us-east-1","eu-west-1"]}"#,
            "JSON",
        ),
        ("a number-valued member", r#"{"retries":3}"#, "JSON"),
        (
            "a body declaring a JSON Schema dialect of its own",
            r#"{"$schema":"http://json-schema.org/draft-07/schema#","enabled":true}"#,
            "JSON",
        ),
        (
            "configuration data written as YAML",
            "enabled: true\nretries: 3\n",
            "YAML",
        ),
        ("configuration data written as free text", "enabled = true", "TEXT"),
    ];

    for (index, (case, content, format)) in rows.iter().enumerate() {
        let name = format!("ConfigurationBody{index}");
        let (status, response) = create(
            &router,
            &json!({
                "Name": name,
                "Content": content,
                "DocumentType": CONFIGURATION,
                "DocumentFormat": format,
                "Requires": [{ "Name": schema }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the configuration is registered, got {status} {response}"
        );
        let (read_status, read) = describe(&router, &name).await;
        let document = &read["Document"];
        assert_eq!(
            (
                read_status,
                document["DocumentType"].clone(),
                document["DocumentFormat"].clone(),
                document["SchemaVersion"].clone(),
                document["LatestVersion"].clone(),
                document["Requires"].clone(),
            ),
            (
                200,
                json!(CONFIGURATION),
                json!(format),
                json!(""),
                json!("1"),
                json!([{ "Name": schema, "Version": "1" }]),
            ),
            "case {case:?}: the configuration reads back on its first version, reporting the \
             empty schema version and the document that validates it, got {read_status} {read}"
        );
    }
}
