// SPDX-License-Identifier: CC0-1.0

//! `CreateScript` over WHAT A NODE DOES, and over the nodes an edge names.
//!
//! RULE: the graph is checked before any of it is written out, and a graph the model's own
//! shapes cannot describe earns 400 `InvalidInputException` — a node whose `NodeType` names
//! no transformation a Glue ETL script can apply ("Unknown transformation type <type>") names
//! a call the generated script could not make, and an edge naming an end no node of the graph
//! defines ("Missing Node Definition for <id>") names a frame the script could not read.
//! Nothing is generated for either, and the refusal names the part of the graph at fault,
//! read off the request.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: WHICH transformation a node names (a
//! dataset node type, transforms the Glue ETL library publishes, a name outside the catalog,
//! one differing from a published name by its case alone, one carrying a character a class
//! name does not), where in the graph the faulty node stands, and which end of an edge names
//! no node.

use serde_json::{json, Value};

use crate::wire::{call, emulator, error_code, error_message, ok};

/// One node of a graph a request states, carrying no properties: what each row here varies is
/// the node's TYPE, so every row sends the same properties — none.
fn node(id: &str, node_type: &str) -> Value {
    json!({ "Id": id, "NodeType": node_type, "Args": [] })
}

/// One edge of a graph a request states.
fn edge(source: &str, target: &str) -> Value {
    json!({ "Source": source, "Target": target, "TargetParameter": "frame" })
}

/// Transformations a Glue ETL script applies that the recorded trace does NOT name, so the
/// catalog is exercised beyond the one value the trace cites.
///
/// SOURCE: the AWS Glue PySpark transforms reference — the transform classes the Glue ETL
/// library publishes, which is what a generated script applies as `<Type>.apply(…)`. The
/// model states no value set for the member (`CodeGenNodeType` is a plain string,
/// `smithy_query(query="shape",shape="CodeGenNode")`), so these are the names the service's
/// own catalog carries.
const PUBLISHED_TRANSFORMS: [&str; 8] = [
    "Relationalize",
    "Unbox",
    "FillMissingValues",
    "SelectFromCollection",
    "SplitRows",
    "ErrorsAsDynamicFrame",
    "MapToCollection",
    "RenameField",
];

/// A node naming a transformation the Glue ETL library publishes is written out: the script
/// carries the node's own type in its codegen annotation and the call that type names.
///
/// The rows are the two dataset node types and each published transform above, so what is
/// asserted is the CATALOG and not one value of it.
#[tokio::test]
async fn a_node_naming_a_published_transformation_is_written_out() {
    let router = emulator();
    let mut cases: Vec<&str> = vec!["DataSource", "DataSink"];
    cases.extend(PUBLISHED_TRANSFORMS);

    for node_type in cases {
        let answered = ok(
            &router,
            "CreateScript",
            &json!({ "DagNodes": [node("only", node_type)] }),
        )
        .await;
        let script = answered["PythonScript"].as_str().unwrap_or_else(|| {
            panic!("case {node_type}: the answer must carry a PythonScript, got {answered}")
        });
        assert!(
            script.contains(&format!("@type: {node_type}")),
            "case {node_type}: the script must annotate the node with its own type, got \
             {script}"
        );
        assert!(
            script.contains("only = "),
            "case {node_type}: the script must bind the name the node binds, got {script}"
        );
    }
}

/// A node naming a transformation outside that catalog is refused, with the type the request
/// sent, and nothing is generated.
///
/// The rows differ along WHY the value names no transformation: a name nothing publishes, a
/// published name in another case (a transform is a class name, so the case is part of it), a
/// published name with something appended, a name carrying a character no class name does,
/// and the empty value.
#[tokio::test]
async fn a_node_naming_an_unknown_transformation_is_refused() {
    let router = emulator();
    let unknown = [
        ("a name nothing publishes", "NoSuchNodeType"),
        ("a published name in lower case", "applymapping"),
        ("a published name in upper case", "SELECTFIELDS"),
        ("a published name with something appended", "JoinTwo"),
        ("a name carrying a space", "Apply Mapping"),
        ("a name carrying a dot", "awsglue.transforms.Filter"),
        ("no type at all", ""),
    ];

    for (case, node_type) in unknown {
        let (status, refused) = call(
            &router,
            "CreateScript",
            &json!({ "DagNodes": [node("only", node_type)] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {refused}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            format!("Unknown transformation type {node_type}"),
            "case {case}: expected the type the request sent to be named, got {refused}"
        );
        assert!(
            refused.get("PythonScript").is_none() && refused.get("ScalaCode").is_none(),
            "case {case}: a refused graph generates no code, got {refused}"
        );
    }
}

/// The faulty node is found WHEREVER it stands in the graph, and the refusal names that
/// node's own type — not the first node's.
#[tokio::test]
async fn the_unknown_transformation_is_found_wherever_the_node_stands() {
    let router = emulator();
    let graphs = [
        (
            "the first node of a chain",
            vec![node("head", "NotATransform"), node("tail", "SelectFields")],
            vec![edge("head", "tail")],
            "NotATransform",
        ),
        (
            "the last node of a chain",
            vec![node("head", "DataSource"), node("tail", "AlsoNotATransform")],
            vec![edge("head", "tail")],
            "AlsoNotATransform",
        ),
        (
            "a node in the middle of a chain",
            vec![
                node("head", "DataSource"),
                node("middle", "MiddleIsNotATransform"),
                node("tail", "DataSink"),
            ],
            vec![edge("head", "middle"), edge("middle", "tail")],
            "MiddleIsNotATransform",
        ),
        (
            "a node no edge touches",
            vec![node("head", "DataSource"), node("loose", "LooseIsNotATransform")],
            vec![],
            "LooseIsNotATransform",
        ),
    ];

    for (case, nodes, edges, expected) in graphs {
        let (status, refused) = call(
            &router,
            "CreateScript",
            &json!({ "DagNodes": nodes, "DagEdges": edges }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!("Unknown transformation type {expected}"),
            "case {case}: expected the faulty node's own type to be named, got {refused}"
        );
    }
}

/// An edge naming an end no node of the graph defines is refused with the DEFINITION that is
/// missing, whichever end of the edge names it.
#[tokio::test]
async fn an_edge_naming_an_undefined_node_is_refused() {
    let router = emulator();
    let graphs = [
        (
            "the source of the edge",
            vec![node("tail", "SelectFields")],
            vec![edge("absent_source", "tail")],
            "absent_source",
        ),
        (
            "the target of the edge",
            vec![node("head", "DataSource")],
            vec![edge("head", "absent_target")],
            "absent_target",
        ),
        (
            "both ends of the edge, the source being the one named",
            vec![node("head", "DataSource")],
            vec![edge("absent_both_a", "absent_both_b")],
            "absent_both_a",
        ),
        (
            "an end of the second edge of the graph",
            vec![node("head", "DataSource"), node("tail", "DataSink")],
            vec![edge("head", "tail"), edge("tail", "absent_later")],
            "absent_later",
        ),
    ];

    for (case, nodes, edges, missing) in graphs {
        let (status, refused) = call(
            &router,
            "CreateScript",
            &json!({ "DagNodes": nodes, "DagEdges": edges }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {refused}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            format!("Missing Node Definition for {missing}"),
            "case {case}: expected the missing node to be named, got {refused}"
        );
    }
}
