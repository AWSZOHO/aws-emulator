// SPDX-License-Identifier: CC0-1.0

//! What this service judges about the LENGTH of a structured-data document a request carries
//! — `CreateResource`'s `DesiredState`, `ListResources`' `ResourceModel` and
//! `UpdateResource`'s `PatchDocument`.
//!
//! The rule the suites here hold the service to:
//!
//! * **the size of such a document is not judged at the request boundary: one at or past the
//!   length its shape declares is read like any other and judged only by what it DESCRIBES —
//!   the resource type's schema for a model, the RFC 6902 reader for a patch — so padding a
//!   document with insignificant whitespace never decides the call**, while
//! * **the one bound of that declared length the service does apply is that the member has
//!   to carry a document at all, stated in the boundary walk's own clause**, and
//! * **what a document DESCRIBES is held to the length a resource model can be reported
//!   back with, because every answer about the resource carries that model.**
//!
//! The rows differ along where the insignificant whitespace sits, how far past the declared
//! maximum the document reaches, and which member of which operation carries it.

use serde_json::{json, Map, Value};

use super::emulator::{
    code, descriptions, message, progress, properties_of, text, Emulator, STATUS_SUCCESS,
};

/// A log group type: one whose schema this service holds a desired state to, so a padded
/// document is read and judged rather than waved through.
const GROUP: &str = "AWS::Logs::LogGroup";

/// A table type no provider of this emulator stands behind and whose schema this service
/// holds no row for, so the model a desired state describes is exactly what it spells.
const TABLE: &str = "AWS::Timestream::Table";

/// The most characters a resource model may be REPORTED with: the maximum length the model
/// declares on the `Properties` shape, which `CreateResourceInput$DesiredState`,
/// `ListResourcesInput$ResourceModel`, `ResourceDescription$Properties` and
/// `ProgressEvent$ResourceModel` all target.
///
/// Source: `smithy_query(query="shape",shape="Properties")` — `@length(min: 1, max: 262144)`.
const DECLARED_MAXIMUM: usize = 262_144;

/// Where the insignificant whitespace that pads a document sits.
#[derive(Debug, Clone, Copy)]
enum Padding {
    /// Before the document's opening bracket.
    Leading,
    /// After the document's closing bracket.
    Trailing,
    /// Between the document's last value and the bracket that closes it.
    Inside,
}

/// `document` padded with insignificant whitespace to exactly `length` characters.
///
/// JSON admits any amount of whitespace around a document and between its tokens, so every
/// padding below leaves the SAME document: what the padding changes is only the length of the
/// member carrying it.
fn padded(document: &str, length: usize, padding: Padding) -> String {
    let filler = " ".repeat(length.saturating_sub(document.chars().count()));
    let padded = match padding {
        Padding::Leading => format!("{filler}{document}"),
        Padding::Trailing => format!("{document}{filler}"),
        Padding::Inside => {
            let (body, close) = document.split_at(document.len() - 1);
            format!("{body}{filler}{close}")
        }
    };
    assert_eq!(
        padded.chars().count(),
        length,
        "the padded document must carry exactly {length} characters"
    );
    padded
}

/// One `CreateResource` request carrying `desired_state` exactly as spelled, rather than
/// rendered from a `Value` — which is what a padded document needs.
fn create_request(type_name: &str, desired_state: &str) -> Value {
    let mut request = Map::new();
    request.insert("TypeName".to_string(), json!(type_name));
    request.insert("DesiredState".to_string(), json!(desired_state));
    Value::Object(request)
}

/// The clause the boundary walk states for a document member carrying nothing: the member's
/// path as that walk spells one, and the framework's own sentence for the minimum the model
/// declares.
fn empty_document_refusal(member: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have length greater than or equal to 1"
    )
}

#[tokio::test]
async fn a_desired_state_at_or_past_the_declared_length_creates_the_resource() {
    let emulator = Emulator::with_cloudwatch_logs();

    for (case, length, padding) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside),
        (
            "one character past it",
            DECLARED_MAXIMUM + 1,
            Padding::Trailing,
        ),
        (
            "far past it, padded before the document",
            DECLARED_MAXIMUM * 2,
            Padding::Leading,
        ),
    ] {
        let group = format!("padded-{length}-group");
        let document = padded(
            &json!({ "LogGroupName": &group, "RetentionInDays": 7 }).to_string(),
            length,
            padding,
        );
        let (status, body) = emulator
            .cc("CreateResource", create_request(GROUP, &document))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        assert_eq!(
            text(&accepted, "Operation"),
            "CREATE",
            "case {case:?}: expected a CREATE event, got {accepted:?}"
        );
        assert_eq!(
            text(&accepted, "Identifier"),
            group,
            "case {case:?}: expected the identifier the document names, got {accepted:?}"
        );

        // The create is a create: the resource reads back through `GetResource`, carrying
        // the properties the padded document described and nothing the padding added.
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the create to succeed, got {settled:?}"
        );
        let model = emulator.properties(GROUP, &group).await;
        assert_eq!(
            model.get("LogGroupName"),
            Some(&json!(group)),
            "case {case:?}: expected the group the document named, got {model:?}"
        );
        assert_eq!(
            model.get("RetentionInDays"),
            Some(&json!(7)),
            "case {case:?}: expected the retention the document named, got {model:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_model_selector_at_or_past_the_declared_length_narrows_the_listing() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "padded-selector-group" }))
        .await;
    emulator
        .provision(GROUP, &json!({ "LogGroupName": "other-selector-group" }))
        .await;

    for (case, length, padding) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside),
        ("one character past it", DECLARED_MAXIMUM + 1, Padding::Leading),
        (
            "far past it",
            DECLARED_MAXIMUM * 2,
            Padding::Trailing,
        ),
    ] {
        let selector = padded(
            &json!({ "LogGroupName": &group }).to_string(),
            length,
            padding,
        );
        let mut request = Map::new();
        request.insert("TypeName".to_string(), json!(GROUP));
        request.insert("ResourceModel".to_string(), json!(selector));
        let (status, body) = emulator.cc("ListResources", Value::Object(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        assert_eq!(
            text(&body, "TypeName"),
            GROUP,
            "case {case:?}: expected the type listed to be echoed, got {body:?}"
        );
        let listed: Vec<String> = descriptions(&body)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert_eq!(
            listed,
            vec![group.clone()],
            "case {case:?}: expected the selector to narrow the page to the group it \
             names, got {listed:?}"
        );
        let reported = properties_of(&descriptions(&body)[0]);
        assert_eq!(
            reported.get("LogGroupName"),
            Some(&json!(group)),
            "case {case:?}: expected the group's own model, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_patch_document_at_or_past_the_declared_length_is_applied() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "padded-patch-group" }))
        .await;

    // Catalog source: the `retentionInDays` values `logs:PutRetentionPolicy` publishes, of
    // which 1, 7 and 14 are three.
    for (case, length, padding, retention) in [
        ("at the declared maximum", DECLARED_MAXIMUM, Padding::Inside, 1),
        (
            "one character past it",
            DECLARED_MAXIMUM + 1,
            Padding::Trailing,
            7,
        ),
        (
            "far past it",
            DECLARED_MAXIMUM * 2,
            Padding::Leading,
            14,
        ),
    ] {
        let document = padded(
            &json!([{ "op": "replace", "path": "/RetentionInDays", "value": retention }])
                .to_string(),
            length,
            padding,
        );
        let mut request = Map::new();
        request.insert("TypeName".to_string(), json!(GROUP));
        request.insert("Identifier".to_string(), json!(&group));
        request.insert("PatchDocument".to_string(), json!(document));
        let (status, body) = emulator.cc("UpdateResource", Value::Object(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        assert_eq!(
            text(&accepted, "Operation"),
            "UPDATE",
            "case {case:?}: expected an UPDATE event, got {accepted:?}"
        );
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the update to succeed, got {settled:?}"
        );
        let model = emulator.properties(GROUP, &group).await;
        assert_eq!(
            model.get("RetentionInDays"),
            Some(&json!(retention)),
            "case {case:?}: expected the retention the patch asked for, got {model:?}"
        );
    }
}

#[tokio::test]
async fn a_document_member_carrying_nothing_is_refused_in_the_boundary_walks_own_clause() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = emulator
        .provision(GROUP, &json!({ "LogGroupName": "empty-document-group" }))
        .await;

    let mut create = Map::new();
    create.insert("TypeName".to_string(), json!(GROUP));
    create.insert("DesiredState".to_string(), json!(""));
    let mut list = Map::new();
    list.insert("TypeName".to_string(), json!(GROUP));
    list.insert("ResourceModel".to_string(), json!(""));
    let mut update = Map::new();
    update.insert("TypeName".to_string(), json!(GROUP));
    update.insert("Identifier".to_string(), json!(&group));
    update.insert("PatchDocument".to_string(), json!(""));

    for (case, operation, request, member) in [
        (
            "a desired state carrying no document",
            "CreateResource",
            Value::Object(create),
            "desiredState",
        ),
        (
            "a selector carrying no document",
            "ListResources",
            Value::Object(list),
            "resourceModel",
        ),
        (
            "a patch carrying no document",
            "UpdateResource",
            Value::Object(update),
            "patchDocument",
        ),
    ] {
        let (status, body) = emulator.cc(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            empty_document_refusal(member),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
    }
}

#[tokio::test]
async fn a_desired_state_describing_an_unreportable_model_is_refused() {
    let emulator = Emulator::new();

    for (case, length, reportable) in [
        ("a model that renders inside the bound", DECLARED_MAXIMUM / 2, true),
        ("a model that renders past it", DECLARED_MAXIMUM, false),
    ] {
        let name = format!("unreportable-{length}-table");
        let desired = json!({
            "TableName": &name,
            "Comment": "c".repeat(length),
        });
        let (status, body) = emulator.create(TABLE, &desired, None).await;
        if reportable {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "InvalidRequestException",
            "case {case:?}: expected an InvalidRequestException, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            format!(
                "Invalid request provided: DesiredState describes a resource model longer \
                 than {DECLARED_MAXIMUM} characters"
            ),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
    }
}
