// SPDX-License-Identifier: CC0-1.0

//! The FORM of the ipynb document Athena itself seeds, driven end to end over the same router
//! the emulator boots: `CreateNotebook` "Creates an empty ipynb file in the specified Apache
//! Spark enabled workgroup" and `ExportNotebook` reads that file back.
//!
//! THE RULE UNDER TEST: a notebook's payload is an exact byte string, so the document the
//! service seeds for a create is the COMPACT empty ipynb document — the JSON serialization with
//! no newline and no indentation between its members — declaring the nbformat revision the
//! service records, and every read of it answers those same bytes rather than a re-printed
//! copy. That is what makes a client's byte-level use of the payload work: a checksum, a diff
//! against a stored copy, or an export fed straight back through an import.
//!
//! The rows differ along what the rule generalises over — which workgroup the notebook was
//! created in, the shape and length of the notebook name, and how many times the same notebook
//! is read — and the round-trip row carries the exported bytes back through `ImportNotebook`,
//! which is the use the byte-for-byte rule exists for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_athena_amazonathena::state::NOTEBOOK_TYPE_IPYNB;

use crate::harness::{call, router as build_router};

/// The PySpark engine version a Spark enabled workgroup selects — the workgroups
/// `CreateNotebook` documents it creates a notebook in.
const PYSPARK_ENGINE_VERSION: &str = "PySpark engine version 3";

/// The nbformat revision the service records for a notebook it seeded itself, as the recorded
/// payload of a created notebook declares it: major 4, minor 1.
const SEEDED_NBFORMAT: (u64, u64) = (4, 1);

/// Create the Spark enabled workgroup `name`.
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

/// Create the notebook `name` in `work_group` and hand back its `NotebookId`.
async fn given_created_notebook(
    router: &MultiServiceRouter,
    work_group: &str,
    name: &str,
) -> String {
    let (status, created) = call(
        router,
        "CreateNotebook",
        &json!({ "WorkGroup": work_group, "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the notebook {name:?} must be created, got {status} with {created:?}"
    );
    created["NotebookId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNotebook must answer with an id, got {created:?}"))
        .to_string()
}

/// The `Payload` `ExportNotebook` answers for `notebook_id`.
async fn exported_payload(router: &MultiServiceRouter, notebook_id: &str) -> String {
    let (status, exported) = call(
        router,
        "ExportNotebook",
        &json!({ "NotebookId": notebook_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the notebook {notebook_id} must export, got {status} with {exported:?}"
    );
    exported["Payload"]
        .as_str()
        .unwrap_or_else(|| panic!("ExportNotebook must answer with a Payload, got {exported:?}"))
        .to_string()
}

/// One row: the case, the workgroup the notebook is created in, and the notebook's name.
struct SeededCase {
    case: &'static str,
    work_group: &'static str,
    name: String,
}

/// The rows: two different Spark workgroups, and names differing along their shape and their
/// length — `NotebookName` is 1 to 255 characters and excludes `/`, `:` and `\`.
fn seeded_cases() -> Vec<SeededCase> {
    let longest_name: String = "nb.0_ ".chars().cycle().take(255).collect();
    vec![
        SeededCase {
            case: "a plain notebook name",
            work_group: "seeded-form-first",
            name: "analysis.ipynb".to_string(),
        },
        SeededCase {
            case: "the shortest name the model admits",
            work_group: "seeded-form-first",
            name: "a".to_string(),
        },
        SeededCase {
            case: "a name carrying multi-byte UTF-8",
            work_group: "seeded-form-second",
            name: "ノートブック 1.ipynb".to_string(),
        },
        SeededCase {
            case: "the longest name the model admits",
            work_group: "seeded-form-second",
            name: longest_name,
        },
    ]
}

#[tokio::test]
async fn a_created_notebook_exports_the_compact_empty_ipynb_document() {
    let router = build_router();
    given_spark_work_group(&router, "seeded-form-first").await;
    given_spark_work_group(&router, "seeded-form-second").await;

    for case in seeded_cases() {
        let notebook_id = given_created_notebook(&router, case.work_group, &case.name).await;
        let payload = exported_payload(&router, &notebook_id).await;
        let case = case.case;

        // An ipynb file is a JSON document, and this one is the EMPTY notebook: no cells, no
        // metadata of its own, at the revision the service records.
        let document: Value = serde_json::from_str(&payload).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a JSON ipynb document, got {error} in {payload:?}")
        });
        let read = (
            document["cells"].as_array().map(Vec::len),
            document["metadata"].as_object().map(serde_json::Map::len),
            document["nbformat"].as_u64(),
            document["nbformat_minor"].as_u64(),
        );
        assert_eq!(
            read,
            (
                Some(0),
                Some(0),
                Some(SEEDED_NBFORMAT.0),
                Some(SEEDED_NBFORMAT.1)
            ),
            "case {case:?}: expected the empty notebook at nbformat {}.{}, got {payload:?}",
            SEEDED_NBFORMAT.0,
            SEEDED_NBFORMAT.1
        );

        // COMPACT: the document is its own members with no separator between them, which is
        // the serialization `serde_json` writes without a pretty printer — so a payload that
        // had been re-indented, or printed with one, fails here.
        let compact = serde_json::to_string(&document).expect("the document re-serializes");
        assert_eq!(
            payload, compact,
            "case {case:?}: expected the compact document {compact:?}, got {payload:?}"
        );
        assert!(
            !payload.contains('\n') && !payload.contains("  ") && !payload.contains(": "),
            "case {case:?}: a compact document carries no newline and no indentation, got \
             {payload:?}"
        );

        // The bytes are what is STORED, so reading again answers the same ones.
        let again = exported_payload(&router, &notebook_id).await;
        assert_eq!(
            again, payload,
            "case {case:?}: two exports of one notebook must answer the same bytes, got \
             {again:?} after {payload:?}"
        );
    }
}

#[tokio::test]
async fn an_export_of_a_created_notebook_imports_back_byte_for_byte() {
    let router = build_router();
    given_spark_work_group(&router, "seeded-form-first").await;

    // The use the byte-for-byte rule exists for: a client exports what the service seeded and
    // feeds those exact bytes back through an import, which must store and report them
    // unchanged.
    let created = given_created_notebook(&router, "seeded-form-first", "round-trip.ipynb").await;
    let exported = exported_payload(&router, &created).await;

    let (status, imported) = call(
        &router,
        "ImportNotebook",
        &json!({
            "WorkGroup": "seeded-form-first",
            "Name": "round-trip-copy.ipynb",
            "Type": NOTEBOOK_TYPE_IPYNB,
            "Payload": exported,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the exported document must import, got {status} with {imported:?}"
    );
    let copy = imported["NotebookId"]
        .as_str()
        .unwrap_or_else(|| panic!("ImportNotebook must answer with an id, got {imported:?}"))
        .to_string();

    let copied = exported_payload(&router, &copy).await;
    assert_eq!(
        copied, exported,
        "case {:?}: expected the imported copy to export the same bytes, got {copied:?} after \
         {exported:?}",
        "an export fed back through an import"
    );
}
