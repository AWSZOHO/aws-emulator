// SPDX-License-Identifier: CC0-1.0

//! The model one `PatchDocument` is applied to, and the model it leaves behind.
//!
//! The rules the suites here hold the service to:
//!
//! * **a patch is applied to the resource's COMPLETE current model — every property the
//!   resource type's schema declares, carried with the value the resource holds and with no
//!   value where it holds none — so an operation naming a declared property nothing has set
//!   RESOLVES, whichever operation it is: which properties a resource happens to carry values
//!   for is not something a caller composing a patch can know**, while
//! * **a pointer the type's schema declares nothing at still resolves to nothing**, and
//! * **the model the patch leaves behind carries the properties that HAVE a value and no
//!   others — which is the model a read of the resource reports — while a property the
//!   DOCUMENT ITSELF wrote carries what that document stated, null included, and the resource
//!   type's schema is what judges it.**
//!
//! The rows differ along the patch operation, the property named, and the resource type that
//! declares it — two types, because the declared set is each type's schema's own.

use serde_json::{json, Value};

use super::emulator::{message, progress, text, Emulator, STATUS_SUCCESS};

/// A log group type, whose schema declares `RetentionInDays` and `KmsKeyId` — neither of
/// which the owning service reports for a group that has never had one.
const GROUP: &str = "AWS::Logs::LogGroup";

/// A parameter type, whose schema declares a `Tags` property the owning service reports only
/// once a parameter carries tags.
const PARAMETER: &str = "AWS::SSM::Parameter";

/// One row of the complete-model table: what the row is about, the patch document it sends,
/// and the properties the resource's model must carry once the patch has been applied —
/// `None` for one it must carry no value for.
type PatchedModelRow = (
    &'static str,
    Value,
    Vec<(&'static str, Option<Value>)>,
);

/// Whether `model` carries a value for every property it names — which is what makes it the
/// model a read of the resource reports, rather than one carrying the absences the patch was
/// computed against.
fn every_property_has_a_value(model: &Value) -> bool {
    model
        .as_object()
        .is_some_and(|properties| properties.values().all(|value| !value.is_null()))
}

/// The resource model a mutating request reports it SUBMITS, parsed back from the JSON string
/// the `ProgressEvent` carries it as.
fn submitted_model(event: &Value) -> Value {
    serde_json::from_str(&text(event, "ResourceModel")).unwrap_or(Value::Null)
}

#[tokio::test]
async fn an_operation_naming_a_declared_property_with_no_value_resolves() {
    let emulator = Emulator::with_cloudwatch_logs();

    // Catalog source: the `retentionInDays` values `logs:PutRetentionPolicy` publishes, of
    // which 7 and 14 are two.
    let rows: Vec<PatchedModelRow> = vec![
        (
            "replacing a property nothing has set",
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": 7 }]),
            vec![("RetentionInDays", Some(json!(7)))],
        ),
        (
            "asserting that it holds no value, then setting it",
            json!([
                { "op": "test", "path": "/RetentionInDays", "value": null },
                { "op": "add", "path": "/RetentionInDays", "value": 14 },
            ]),
            vec![("RetentionInDays", Some(json!(14)))],
        ),
        (
            "removing it",
            json!([{ "op": "remove", "path": "/RetentionInDays" }]),
            vec![("RetentionInDays", None)],
        ),
    ];

    for (index, (case, patch, expected)) in rows.into_iter().enumerate() {
        let group = format!("complete-model-group-{index}");
        let identifier = emulator
            .provision(GROUP, &json!({ "LogGroupName": &group }))
            .await;
        // Nothing has set either property, so no read of the resource carries one.
        let before = emulator.properties(GROUP, &identifier).await;
        for (property, _) in &expected {
            assert_eq!(
                before.get(*property),
                None,
                "case {case:?}: expected {property} to carry no value yet, got {before:?}"
            );
        }

        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        let submitted = submitted_model(&accepted);
        assert!(
            every_property_has_a_value(&submitted),
            "case {case:?}: expected the submitted model to carry a value for every \
             property it names, got {submitted:?}"
        );
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the update to succeed, got {settled:?}"
        );

        let after = emulator.properties(GROUP, &identifier).await;
        for (property, wanted) in &expected {
            assert_eq!(
                after.get(*property),
                wanted.as_ref(),
                "case {case:?}: expected {property} to be {wanted:?}, got {after:?}"
            );
        }
        assert!(
            every_property_has_a_value(&after),
            "case {case:?}: expected the reported model to carry a value for every property \
             it names, got {after:?}"
        );
    }
}

#[tokio::test]
async fn a_value_a_document_moves_from_a_property_with_none_is_judged_by_the_schema() {
    let emulator = Emulator::with_cloudwatch_logs();

    // A `move` or a `copy` whose source is a declared property the resource holds no value
    // for RESOLVES — there is a value to read, and it is no value at all — and what the
    // document writes at its destination is then judged by the type's schema, exactly as any
    // other value a document states is.
    for (index, (case, patch, property, declared)) in [
        (
            "moving it into a property the schema declares as text",
            json!([{ "op": "move", "from": "/RetentionInDays", "path": "/KmsKeyId" }]),
            "KmsKeyId",
            "String",
        ),
        (
            "copying it into a property the schema declares as text",
            json!([{ "op": "copy", "from": "/RetentionInDays", "path": "/KmsKeyId" }]),
            "KmsKeyId",
            "String",
        ),
        (
            "moving it into a property the schema declares as a document",
            json!([{ "op": "move", "from": "/KmsKeyId", "path": "/DataProtectionPolicy" }]),
            "DataProtectionPolicy",
            "JSONObject",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let identifier = emulator
            .provision(
                GROUP,
                &json!({ "LogGroupName": format!("moved-null-group-{index}") }),
            )
            .await;
        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            message(&body),
            format!(
                "Model validation failed (#/{property}: expected type: {declared}, found: Null)"
            ),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
        let model = emulator.properties(GROUP, &identifier).await;
        assert!(
            every_property_has_a_value(&model),
            "case {case:?}: a refused patch must leave the reported model as it was, got \
             {model:?}"
        );
    }
}

#[tokio::test]
async fn the_complete_model_is_the_declaring_types_own() {
    let emulator = Emulator::with_ssm();
    let identifier = emulator
        .provision(
            PARAMETER,
            &json!({ "Name": "/complete/model", "Type": "String", "Value": "v1" }),
        )
        .await;
    let before = emulator.properties(PARAMETER, &identifier).await;
    assert_eq!(
        before.get("Tags"),
        None,
        "a parameter carrying no tags must report no Tags, got {before:?}"
    );

    // `Tags` is declared by this type's schema, so an operation naming it resolves against
    // the complete model exactly as `RetentionInDays` does for a log group.
    let settled = emulator
        .update_and_settle(
            PARAMETER,
            &identifier,
            &json!([{ "op": "replace", "path": "/Tags", "value": { "team": "orders" } }]),
        )
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the patch to succeed, got {settled:?}"
    );
    let after = emulator.properties(PARAMETER, &identifier).await;
    assert_eq!(
        after.get("Tags"),
        Some(&json!({ "team": "orders" })),
        "expected the tags the patch asked for, got {after:?}"
    );
    assert!(
        every_property_has_a_value(&after),
        "expected the reported model to carry a value for every property it names, got \
         {after:?}"
    );
}

#[tokio::test]
async fn a_pointer_the_schema_declares_nothing_at_still_resolves_to_nothing() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(GROUP, &json!({ "LogGroupName": "undeclared-pointer-group" }))
        .await;

    for (case, patch, operation, path) in [
        (
            "replacing a property the type does not declare",
            json!([{ "op": "replace", "path": "/NoSuchProperty", "value": 1 }]),
            "REPLACE",
            "/NoSuchProperty",
        ),
        (
            "moving from one",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/RetentionInDays" }]),
            "MOVE",
            "/NoSuchProperty",
        ),
        (
            "naming a member INSIDE a declared property that holds no value",
            json!([{ "op": "replace", "path": "/RetentionInDays/Days", "value": 1 }]),
            "REPLACE",
            "/RetentionInDays/Days",
        ),
    ] {
        let (status, body) = emulator.update(GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            message(&body),
            format!("[{operation} Operation] noSuchPath in source, path provided : /{path}"),
            "case {case:?}: unexpected wording, got {:?}",
            message(&body)
        );
        let model = emulator.properties(GROUP, &identifier).await;
        assert!(
            every_property_has_a_value(&model),
            "case {case:?}: a refused patch must leave the reported model as it was, got \
             {model:?}"
        );
    }
}
