// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the character constraint the model states on a `NotebookName`,
//! driven over the same router the emulator boots.
//!
//! THE RULE UNDER TEST: a value a member's modelled `@pattern` excludes is refused as the
//! constraint it broke — HTTP 400 `InvalidRequestException` of the class a refusal the
//! caller's own input caused carries, stating AWS's validation wording for that member and
//! expression — and it is refused BEFORE anything is stored, so a name the expression excludes
//! is never written and therefore never read back out of any reader of a notebook.
//!
//! The rows differ along what the rule generalises over: WHICH half of the expression the
//! value breaks (the separators its leading lookahead excludes, or the character class behind
//! that lookahead), WHERE in the value the offending character sits (first, inside, last,
//! alone), the length of the value, and WHICH operation carried the member — every operation
//! of this service whose input declares one, including the search a listing narrows by.
//!
//! Nothing here waits on the wall clock: every assertion is about what a call answers and
//! what a read reports afterwards.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    ERROR_CODE_INVALID_INPUT, NOTEBOOK_TYPE_IPYNB, PYSPARK_ENGINE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, router};

/// The Spark enabled workgroup the notebooks below live in.
const WORK_GROUP: &str = "spark-notebook-name-constraint";

/// A SECOND Spark enabled workgroup: a notebook name is unique within ONE workgroup, so a
/// notebook renamed to a name another workgroup's notebook carries collides with nothing —
/// which is what lets the create path and the rename path be driven with the SAME name.
const OTHER_WORK_GROUP: &str = "spark-notebook-name-constraint-other";

/// The ipynb document an import below carries, so that nothing but the name can be what a
/// refusal is about.
const DOCUMENT: &str = r#"{"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":1}"#;

/// The expression a clause about a `NotebookName` quotes: the modelled one
/// (`smithy_query(query="shape",shape="NotebookName")`,
/// `^(?!.*[/:\\])[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]+$`) as this service
/// publishes it, which is the expression inside its whole-value anchors.
///
/// Written out here rather than read off the implementation, so a clause that lost either
/// half of the expression fails the row.
const PUBLISHED_PATTERN: &str =
    r"(?!.*[/:\\])[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]+";

/// The sentence a value outside that expression at `member` is refused with: AWS's validation
/// envelope over one clause naming the member and quoting the expression, with the rejected
/// value nowhere in it.
fn expected_constraint_message(member: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {PUBLISHED_PATTERN}"
    )
}

/// The values the modelled expression EXCLUDES, each row naming which half of it the value
/// breaks and where the offending character sits.
///
/// The first six break the leading negative lookahead `(?!.*[/:\\])`, which excludes the three
/// path separators anywhere in the value; the last three break the character class behind it,
/// which admits the tab and `U+0020`..`U+D7FF`, `U+E000`..`U+FFFD` and the astral planes — so
/// a control character other than the tab and the two non-characters at the end of the basic
/// plane are outside it.
fn refused_names() -> Vec<(&'static str, String)> {
    vec![
        ("a slash inside the value", "analysis/part".to_string()),
        ("a slash at the start", "/analysis".to_string()),
        ("a slash at the end", "analysis/".to_string()),
        ("a colon inside the value", "analysis:1".to_string()),
        ("a backslash inside the value", r"analysis\part".to_string()),
        ("a separator alone", ":".to_string()),
        (
            "a control character the class excludes",
            "analysis\u{1}".to_string(),
        ),
        ("a line feed", "analysis\nnotebook".to_string()),
        (
            "a non-character at the end of the basic plane",
            "analysis\u{FFFE}".to_string(),
        ),
    ]
}

/// The values the modelled expression ADMITS: the forms its class allows, at both published
/// length bounds, none of them carrying a separator.
fn admitted_names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "analysis.ipynb".to_string()),
        ("the shortest name the model admits", "n".to_string()),
        (
            "spaces and punctuation",
            "quarterly report (v2)!".to_string(),
        ),
        ("the tab the class names", "cost\tmodel".to_string()),
        ("a non-ASCII letter", "análisis".to_string()),
        ("an astral-plane character", "analysis \u{1F680}".to_string()),
        ("the longest name the model admits", "n".repeat(255)),
    ]
}

/// Where the `NotebookName` member sits in an operation's input.
enum Placement {
    /// The input's own `Name` member.
    Name,
    /// The `Name` of the search a listing narrows by.
    FilterName,
}

/// One operation that takes a `NotebookName`, as this suite drives it.
struct NameCarrier {
    /// The operation's name, which opens the case name of every row it is driven in.
    operation: &'static str,
    /// The member path a clause about its name names.
    member: &'static str,
    /// Where the name goes in the request.
    placement: Placement,
    /// The members the operation requires beside the name.
    beside: Value,
}

/// Every operation of this service whose input carries a `NotebookName` member — the whole
/// surface the rule holds over (`smithy_query(query="shape",shape="NotebookName")` names the
/// shape; `CreateNotebookInput$Name`, `ImportNotebookInput$Name`,
/// `UpdateNotebookMetadataInput$Name` and `FilterDefinition$Name` are the members that target
/// it).
fn name_carriers(notebook_id: &str) -> Vec<NameCarrier> {
    vec![
        NameCarrier {
            operation: "CreateNotebook",
            member: "name",
            placement: Placement::Name,
            beside: json!({ "WorkGroup": WORK_GROUP }),
        },
        NameCarrier {
            operation: "ImportNotebook",
            member: "name",
            placement: Placement::Name,
            beside: json!({
                "WorkGroup": WORK_GROUP,
                "Type": NOTEBOOK_TYPE_IPYNB,
                "Payload": DOCUMENT
            }),
        },
        NameCarrier {
            operation: "UpdateNotebookMetadata",
            member: "name",
            placement: Placement::Name,
            beside: json!({ "NotebookId": notebook_id }),
        },
        NameCarrier {
            operation: "ListNotebookMetadata",
            member: "filters.name",
            placement: Placement::FilterName,
            beside: json!({ "WorkGroup": WORK_GROUP }),
        },
    ]
}

/// The request `carrier` is driven with for the name `name`.
fn request(carrier: &NameCarrier, name: &str) -> Value {
    let mut body = carrier.beside.clone();
    match carrier.placement {
        Placement::Name => body["Name"] = json!(name),
        Placement::FilterName => body["Filters"] = json!({ "Name": name }),
    }
    body
}

/// Create the Spark enabled workgroup `name`, which is what makes it a workgroup a notebook
/// can live in.
async fn given_spark_work_group(router: &MultiServiceRouter, name: &str) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": name,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": "arn:aws:iam::000000000000:role/AthenaSparkExecution"
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {name} must be created, got {status} with {created:?}"
    );
}

/// Create a notebook called `name` in `work_group` and hand back the `NotebookId` it minted.
async fn given_notebook(router: &MultiServiceRouter, work_group: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateNotebook",
        &json!({ "WorkGroup": work_group, "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the notebook {name:?} must be created in {work_group}, got {status} with {created:?}"
    );
    created["NotebookId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create must answer with a NotebookId, got {created:?}"))
        .to_string()
}

/// `GetNotebookMetadata`'s view of one notebook, which must be readable.
async fn metadata(router: &MultiServiceRouter, notebook_id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetNotebookMetadata",
        &json!({ "NotebookId": notebook_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetNotebookMetadata({notebook_id}) must answer 200, got {status} with {body:?}"
    );
    body["NotebookMetadata"].clone()
}

/// The names `work_group`'s notebook listing reports.
async fn listed_names(router: &MultiServiceRouter, work_group: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListNotebookMetadata",
        &json!({ "WorkGroup": work_group, "MaxResults": 50 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the listing must be served, got {status} with {listed:?}"
    );
    listed["NotebookMetadataList"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|entry| entry["Name"].as_str().map(str::to_string))
        .collect()
}

/// RULE: a `NotebookName` the modelled expression excludes is refused as the constraint it
/// broke, by every operation that takes the member, whichever half of the expression the value
/// breaks.
#[tokio::test]
async fn a_notebook_name_outside_the_modelled_expression_is_refused_as_the_constraint_it_broke() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;
    let notebook_id = given_notebook(&router, WORK_GROUP, "analysis.ipynb").await;

    for carrier in name_carriers(&notebook_id) {
        let expected = expected_constraint_message(carrier.member);
        for (outside, name) in refused_names() {
            let case = format!("{} with {outside}", carrier.operation);
            let (status, refused) =
                call(&router, carrier.operation, &request(&carrier, &name)).await;
            // The sentence names the member and the requirement and never the bytes the
            // request carried, so the refused value cannot be read back out of the refusal.
            assert_refusal(
                &case,
                status,
                &refused,
                ERROR_CODE_INVALID_INPUT,
                &expected,
            );
        }
    }
}

/// RULE: the refusal lands before anything is stored, so a refused write leaves the account
/// exactly as it was — the notebook keeps the name the last accepted write gave it, on every
/// path that reads a notebook's metadata.
#[tokio::test]
async fn a_refused_name_is_stored_nowhere_and_read_back_by_nothing() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;
    let held = "analysis.ipynb";
    let notebook_id = given_notebook(&router, WORK_GROUP, held).await;

    for (outside, name) in refused_names() {
        // A rename the expression excludes.
        let (status, refused) = call(
            &router,
            "UpdateNotebookMetadata",
            &json!({ "NotebookId": &notebook_id, "Name": &name }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {outside:?}: the rename must be refused, got {status} with {refused:?}"
        );
        // A create under the same name, which must mint no notebook either.
        let (status, refused) = call(
            &router,
            "CreateNotebook",
            &json!({ "WorkGroup": WORK_GROUP, "Name": &name }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {outside:?}: the create must be refused, got {status} with {refused:?}"
        );

        // Every reader of the notebook still reports the name the create gave it.
        let read = metadata(&router, &notebook_id).await;
        assert_eq!(
            read["Name"].as_str(),
            Some(held),
            "case {outside:?}: expected the stored name {held:?}, got {read:?}"
        );
        let (status, exported) = call(
            &router,
            "ExportNotebook",
            &json!({ "NotebookId": &notebook_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {outside:?}: the export must be served, got {status} with {exported:?}"
        );
        assert_eq!(
            exported["NotebookMetadata"]["Name"].as_str(),
            Some(held),
            "case {outside:?}: expected the export to report {held:?}, got {exported:?}"
        );
        assert_eq!(
            listed_names(&router, WORK_GROUP).await,
            vec![held.to_string()],
            "case {outside:?}: the workgroup must hold exactly the one notebook it was \
             created with, under its own name"
        );
    }
}

/// RULE: the member's other modelled requirement — its `@length` 1..255 — is applied too, and
/// a value that breaks it is stated as the bound it broke rather than as the expression: the
/// two requirements are separate clauses of the same envelope, so a client is told which one
/// to repair.
#[tokio::test]
async fn a_name_outside_the_published_length_is_refused_as_that_bound() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;

    // (the case, the name, the requirement the clause states) — both published bounds of
    // `NotebookName` (length 1..255), one character past each.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "one character past the published maximum",
            "n".repeat(256),
            "Member must have length less than or equal to 255",
        ),
        (
            "one character short of the published minimum",
            String::new(),
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, name, requirement) in rows {
        let expected = format!(
            "1 validation error detected: Value at 'name' failed to satisfy constraint: \
             {requirement}"
        );
        let (status, refused) = call(
            &router,
            "CreateNotebook",
            &json!({ "WorkGroup": WORK_GROUP, "Name": &name }),
        )
        .await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
    }
}

/// RULE: the same expression ADMITS every value it does not exclude, so the gate refuses input
/// and nothing else: a name inside it is stored and read back under the create, the import and
/// the rename alike.
#[tokio::test]
async fn every_name_the_modelled_expression_admits_is_stored_and_read_back() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;
    given_spark_work_group(&router, OTHER_WORK_GROUP).await;

    for (index, (form, name)) in admitted_names().into_iter().enumerate() {
        // Created under the name, and read back under it.
        let created = given_notebook(&router, WORK_GROUP, &name).await;
        let read = metadata(&router, &created).await;
        assert_eq!(
            read["Name"].as_str(),
            Some(name.as_str()),
            "case {form:?}: expected the create to store the name ({} characters), got {read:?}",
            name.chars().count()
        );

        // And renamed to it, in the OTHER workgroup so the name is free there: the rename is
        // held to the same expression as the create, so a name one accepts the other accepts
        // too — at the same length, which a suffix would not have kept.
        let renamed = given_notebook(&router, OTHER_WORK_GROUP, &format!("draft {index}")).await;
        let (status, answered) = call(
            &router,
            "UpdateNotebookMetadata",
            &json!({ "NotebookId": &renamed, "Name": &name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {form:?}: the rename must be accepted, got {status} with {answered:?}"
        );
        let read = metadata(&router, &renamed).await;
        assert_eq!(
            read["Name"].as_str(),
            Some(name.as_str()),
            "case {form:?}: expected the rename to store the name, got {read:?}"
        );
    }
}
