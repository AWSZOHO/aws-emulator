// SPDX-License-Identifier: CC0-1.0

//! How this service CLASSIFIES and WORDS the refusals whose cause is the work a request asks
//! for rather than a value it carried, driven end to end over the same router the emulator
//! boots.
//!
//! THE RULES UNDER TEST, one per test below:
//!
//! 1. A refusal carries the `AthenaErrorCode` token (and its `ErrorCode` alias) of its own
//!    CLASS: the model enumerates none
//!    (`smithy_query(query="shape",shape="InvalidRequestException,ErrorCode",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`
//!    declares `AthenaErrorCode` an `ErrorCode` of `@length 1..256` and no value set), so the
//!    token belongs to the class and not to the operation. An operation that would have left a
//!    workgroup holding two notebooks of one name is refused `INVALID_REQUEST` with the fixed
//!    sentence `Notebook already exists.` — no name and no workgroup interpolated — whichever
//!    of the three operations that can take a name was called, while a refusal about a VALUE
//!    the request carried keeps `INVALID_INPUT`.
//! 2. `ImportNotebook` states the one-of rule its own documentation gives ("the request must
//!    specify a value for either Payload or NoteBookS3LocationUri. If neither is specified or
//!    both are specified, an InvalidRequestException occurs") as a requirement of PRESENCE
//!    naming the two members, in fixed text carrying nothing from the request.
//! 3. A constraint one ELEMENT of a list broke is stated at the LIST MEMBER, carrying the
//!    element shape's WHOLE declared constraint set nested inside `Member must satisfy
//!    constraint: [ … ]` — never at the element's own `<member>.<position>.member` path and
//!    never only the constraint that happened to fail — so two offending elements of one list
//!    are ONE validation error about one member.
//!
//! Each rule is asserted over a TABLE: the rows differ along the operation, the shape and
//! length of the name, which source an import named, the list a constrained element sits in,
//! the POSITION of that element and the constraint it breaks.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, ERROR_CODE_INVALID_INPUT, ERROR_CODE_INVALID_REQUEST, NOTEBOOK_ALREADY_EXISTS,
    NOTEBOOK_SOURCE_REQUIRED, NOTEBOOK_TYPE_IPYNB,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, message, router};

/// The Spark enabled workgroup the notebooks of this suite live in.
const WORK_GROUP: &str = "spark-refusal-classes";

/// A second Spark enabled workgroup, where the same notebook name is another notebook.
const OTHER_WORK_GROUP: &str = "spark-refusal-classes-two";

/// The PySpark engine version a Spark enabled workgroup selects.
const PYSPARK_ENGINE_VERSION: &str = "PySpark engine version 3";

/// Create a Spark enabled workgroup called `name`.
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

/// The `NotebookId` a create of `name` in `work_group` minted.
async fn given_notebook(router: &MultiServiceRouter, work_group: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateNotebook",
        &json!({ "WorkGroup": work_group, "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the notebook {name} must be created, got {status} with {created:?}"
    );
    created["NotebookId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNotebook must answer with a NotebookId, got {created:?}"))
        .to_string()
}

/// Which operation a row drives at a name the workgroup already holds.
#[derive(Debug, Clone, Copy)]
enum Taker {
    /// `CreateNotebook` of that name.
    Create,
    /// `ImportNotebook` of that name, with a payload.
    Import,
    /// `UpdateNotebookMetadata` renaming ANOTHER notebook onto that name.
    Rename,
}

/// RULE 1: whichever operation would have left the workgroup holding two notebooks of one
/// name, the refusal is one class — `INVALID_REQUEST` under both names the wire gives the code
/// — stating the one FIXED sentence, which carries neither the name nor the workgroup.
#[tokio::test]
async fn a_name_a_workgroup_already_holds_is_refused_as_one_class() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;
    given_spark_work_group(&router, OTHER_WORK_GROUP).await;

    // Rows differ along the operation that would take the name again and along the shape and
    // length of the name, within the modelled `NotebookName` (len 1..255, no `/`, `:` or `\`).
    let rows: Vec<(&str, Taker, String)> = vec![
        ("a create of a plain name", Taker::Create, "analysis".to_string()),
        (
            "an import of a name carrying spaces and an extension",
            Taker::Import,
            "quarterly report.ipynb".to_string(),
        ),
        (
            "a rename onto a name outside ASCII",
            Taker::Rename,
            "分析ノート".to_string(),
        ),
        (
            "a create of the shortest name the model admits",
            Taker::Create,
            "a".to_string(),
        ),
        (
            "an import of the longest name the model admits",
            Taker::Import,
            "n".repeat(255),
        ),
        (
            "a rename onto a plain name",
            Taker::Rename,
            "forecast".to_string(),
        ),
    ];

    for (case, taker, name) in &rows {
        // The name is taken by a notebook of THIS workgroup, and by one of the other
        // workgroup too — where it is another notebook and collides with nothing.
        given_notebook(&router, WORK_GROUP, name).await;
        given_notebook(&router, OTHER_WORK_GROUP, name).await;

        let (status, refused) = match taker {
            Taker::Create => {
                call(
                    &router,
                    "CreateNotebook",
                    &json!({ "WorkGroup": WORK_GROUP, "Name": name }),
                )
                .await
            }
            Taker::Import => {
                call(
                    &router,
                    "ImportNotebook",
                    &json!({
                        "WorkGroup": WORK_GROUP,
                        "Name": name,
                        "Type": NOTEBOOK_TYPE_IPYNB,
                        "Payload": "{}",
                    }),
                )
                .await
            }
            Taker::Rename => {
                let renamed = given_notebook(&router, WORK_GROUP, &format!("{name} to rename")).await;
                call(
                    &router,
                    "UpdateNotebookMetadata",
                    &json!({ "NotebookId": renamed, "Name": name }),
                )
                .await
            }
        };
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_REQUEST,
            NOTEBOOK_ALREADY_EXISTS,
        );
        // Fixed text end to end: nothing of the request is quoted back into it. Checked for
        // the values distinctive enough for a containment check to mean anything — a
        // one-character name is a substring of the sentence's own words.
        for quoted in [name.as_str(), WORK_GROUP]
            .into_iter()
            .filter(|quoted| quoted.len() > 3)
        {
            assert!(
                !message(&refused).contains(quoted),
                "case {case:?}: the sentence must carry no value from the request, got \
                 {refused:?} quoting {quoted:?}"
            );
        }
    }

    // A refusal about a VALUE the request carried is the OTHER class, so the two are told
    // apart by the code a client branches on.
    let (status, refused) = call(
        &router,
        "CreateNotebook",
        &json!({ "WorkGroup": "never-created", "Name": "new" }),
    )
    .await;
    assert_refusal(
        "a workgroup this account does not hold",
        status,
        &refused,
        ERROR_CODE_INVALID_INPUT,
        state::WORK_GROUP_NOT_FOUND,
    );
}

/// RULE 2: an import names exactly one source, and a request that named no single one is
/// refused with the presence requirement, in fixed text naming the two members.
#[tokio::test]
async fn an_import_that_names_no_single_source_states_the_presence_requirement() {
    let router = router();
    given_spark_work_group(&router, WORK_GROUP).await;

    // Rows differ along WHICH half of the one-of rule the request broke, and along the
    // location named beside a payload where it named both.
    let rows: Vec<(&str, Value)> = vec![
        (
            "neither Payload nor NotebookS3LocationUri",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "neither.ipynb",
                "Type": NOTEBOOK_TYPE_IPYNB,
            }),
        ),
        (
            "both Payload and NotebookS3LocationUri",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "both.ipynb",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "Payload": "{}",
                "NotebookS3LocationUri": "s3://athena-notebooks/held.ipynb",
            }),
        ),
        (
            "both, with a location in no bucket at all",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "both-elsewhere.ipynb",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "Payload": "{\"cells\":[]}",
                "NotebookS3LocationUri": "s3://no-such-bucket/absent.ipynb",
            }),
        ),
    ];

    for (case, request) in &rows {
        let (status, refused) = call(&router, "ImportNotebook", request).await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_INPUT,
            NOTEBOOK_SOURCE_REQUIRED,
        );
        // The two member names the rule is about, and nothing of the request.
        for named in ["Payload", "NotebookS3LocationUri"] {
            assert!(
                message(&refused).contains(named),
                "case {case:?}: the sentence names {named}, got {refused:?}"
            );
        }
    }
}

/// One list member of this service, with the constraint set a clause states at it.
struct ElementList {
    /// The operation whose input declares it.
    operation: &'static str,
    /// The member as the request spells it.
    member: &'static str,
    /// The member as a violation path spells it (lowerCamel).
    path: &'static str,
    /// Whether that operation also requires a `WorkGroup`.
    with_work_group: bool,
    /// Whether the LIST ITSELF declares a `@length` minimum, so an empty list is refused for
    /// the list's own constraint rather than served.
    list_declares_minimum: bool,
    /// The element shape's WHOLE declared set, in the order a clause states it.
    element_set: &'static str,
}

/// The constrained scalar lists this service's inputs declare, with the set each element shape
/// declares — read off the model
/// (`smithy_query(query="shape",shape="PreparedStatementNameList,QueryExecutionIdList,NamedQueryIdList",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`):
/// a `StatementName` is 1 to 256 characters matching `^[a-zA-Z_][a-zA-Z0-9_@:]{1,256}$`, and a
/// `QueryExecutionId` and a `NamedQueryId` are each 1 to 128 characters matching `^\S+$`. The
/// clause states the `@length` maximum, then its minimum, then the expression — without the
/// whole-value anchors, as every clause of this service quotes an expression this model
/// declares. Of the three lists, only the two id lists declare a `@length` of their own.
const ELEMENT_LISTS: &[ElementList] = &[
    ElementList {
        operation: "BatchGetPreparedStatement",
        member: "PreparedStatementNames",
        path: "preparedStatementNames",
        with_work_group: true,
        list_declares_minimum: false,
        element_set: "Member must have length less than or equal to 256, Member must have length \
                      greater than or equal to 1, Member must satisfy regular expression \
                      pattern: [a-zA-Z_][a-zA-Z0-9_@:]{1,256}",
    },
    ElementList {
        operation: "BatchGetQueryExecution",
        member: "QueryExecutionIds",
        path: "queryExecutionIds",
        with_work_group: false,
        list_declares_minimum: true,
        element_set: "Member must have length less than or equal to 128, Member must have length \
                      greater than or equal to 1, Member must satisfy regular expression \
                      pattern: \\S+",
    },
    ElementList {
        operation: "BatchGetNamedQuery",
        member: "NamedQueryIds",
        path: "namedQueryIds",
        with_work_group: false,
        list_declares_minimum: true,
        element_set: "Member must have length less than or equal to 128, Member must have length \
                      greater than or equal to 1, Member must satisfy regular expression \
                      pattern: \\S+",
    },
];

/// The request `list.operation` takes, carrying `elements` under that list's own member.
fn batch_request(list: &ElementList, elements: &[String]) -> Value {
    let mut request = serde_json::Map::new();
    request.insert(list.member.to_string(), json!(elements));
    if list.with_work_group {
        request.insert("WorkGroup".to_string(), json!("primary"));
    }
    Value::Object(request)
}

/// RULE 3: a constraint one element of a list broke is stated at the LIST MEMBER with the
/// element shape's whole set, whichever list it is, wherever in the list the element sat and
/// whichever of the element's constraints it broke — and two offending elements are one
/// clause.
#[tokio::test]
async fn a_constraint_a_list_element_breaks_is_stated_at_the_list_member() {
    let router = router();

    // A value every element shape above admits, so the elements AROUND the offending one are
    // inside their constraints and the refusal is about the one element the row placed.
    let held = "statement_one";

    for list in ELEMENT_LISTS {
        // Rows differ along the constraint the element breaks and along its POSITION in the
        // list: last, first, in the middle, and two of them at once.
        let rows: Vec<(&str, Vec<String>)> = vec![
            (
                "an element one character past the element maximum, last",
                vec![held.to_string(), "x".repeat(257)],
            ),
            (
                "an element of no characters at all, first",
                vec![String::new(), held.to_string()],
            ),
            (
                "an element outside the element pattern, in the middle",
                vec![held.to_string(), "has a space".to_string(), held.to_string()],
            ),
            (
                "two offending elements of one list",
                vec![" ".to_string(), held.to_string(), "y".repeat(300)],
            ),
        ];

        for (case, elements) in &rows {
            let case = format!("{}, {case}", list.operation);
            let (status, refused) =
                call(&router, list.operation, &batch_request(list, elements)).await;
            assert_refusal(
                &case,
                status,
                &refused,
                ERROR_CODE_INVALID_INPUT,
                &format!(
                    "1 validation error detected: Value at '{}' failed to satisfy constraint: \
                     Member must satisfy constraint: [{}]",
                    list.path, list.element_set
                ),
            );
            // The element's own synthetic path is not what a clause names, and neither are the
            // bytes the request carried.
            assert!(
                !message(&refused).contains(".member'"),
                "case {case:?}: the clause must not name the element's own path, got {refused:?}"
            );
            for element in elements.iter().filter(|element| element.len() > 3) {
                assert!(
                    !message(&refused).contains(element.as_str()),
                    "case {case:?}: the clause states the requirement, not the bytes the \
                     request carried, got {refused:?}"
                );
            }
        }

        // A bound on the LIST ITSELF is not an element's, so it keeps its own clause: the
        // member is named with the requirement it broke and no nested set.
        if !list.list_declares_minimum {
            continue;
        }
        let (status, refused) = call(&router, list.operation, &batch_request(list, &[])).await;
        let case = format!("{}, a list of no elements at all", list.operation);
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert!(
            message(&refused).contains(&format!("Value at '{}'", list.path))
                && !message(&refused).contains("Member must satisfy constraint: ["),
            "case {case:?}: a constraint on the list itself keeps its own clause, got \
             {refused:?}"
        );
    }
}
