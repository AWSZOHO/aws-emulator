// SPDX-License-Identifier: CC0-1.0

//! WHICH point the `position` of a documentation-parts page names, and where a request
//! carrying one resumes, driven end to end over the wire.
//!
//! RULE under test: **a documentation part is addressed by the LOCATION of the API entity it
//! documents — a value the CALLER composes out of the location members, spelled
//! `<type>:<name>:<path>:<method>:<statusCode>` — so the `position` a page of them reports is
//! "the current pagination position in the paged result set"
//! (`smithy_query(query="doc",shape="DocumentationParts",member="position")`): the address the
//! collection carries on AT, which is the first part the page did NOT report, and a request
//! carrying it resumes AT the part that address names. A page that reaches the end of the
//! collection reports no position at all.**
//!
//! That is what every other `position`/`limit` collection of this service does NOT do: those
//! are addressed by an identifier this service minted, so their cursor names the element the
//! page REACHED and the next page carries on after it
//! (`crate::collection_page_envelope` holds both readings side by side).
//!
//! The rows span what the rule generalises over: the page size the collection is cut at (one
//! at a time, two at a time, a size that does not divide the collection, and the whole of it),
//! where the page falls in the collection (every window of it, by walking), and a position the
//! collection holds no part at — a point between two parts, which resolves to the parts after
//! it rather than being refused. The recorded case is ONE row of the first column.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, page_items, string_member, Gateway};

/// The parts this suite's api documents, each by the address its entity sorts at: the second
/// column is the cursor that address spells, which is what the listing hands back.
///
/// They are created in an order that is NOT the order the collection reports them in, so what
/// a row asserts is the cursor rather than the order of creation.
const PARTS: &[(&str, &str)] = &[
    ("RESOURCE::/widgets::", r#"{"type":"RESOURCE","path":"/widgets"}"#),
    ("API::::", r#"{"type":"API"}"#),
    (
        "METHOD::/widgets:GET:",
        r#"{"type":"METHOD","path":"/widgets","method":"GET"}"#,
    ),
    ("MODEL:Widget:::", r#"{"type":"MODEL","name":"Widget"}"#),
];

/// The addresses the collection reports, in order: the cursors of [`PARTS`] sorted the way the
/// listing orders them — by the entity type, then the entity's name, path, method and status
/// code.
fn ordered_cursors() -> Vec<&'static str> {
    let mut cursors: Vec<&'static str> = PARTS.iter().map(|(cursor, _)| *cursor).collect();
    cursors.sort_unstable();
    cursors
}

/// Stand up one api documenting every entity of [`PARTS`], and answer its id.
async fn documented_api(gateway: &Gateway) -> String {
    let (api, _root) = create_api(gateway, "documentation-part-cursor").await;
    for (cursor, location) in PARTS {
        let location: Value = serde_json::from_str(location).expect("a well-formed location");
        let answer = gateway
            .call(
                "POST",
                &format!("/restapis/{api}/documentation/parts"),
                Some(json!({
                    "location": location,
                    // Each part carries its own address as its description, so the part a page
                    // reports names the address it sorts at.
                    "properties": json!({ "description": *cursor }).to_string(),
                })),
            )
            .await;
        assert_eq!(
            answer.status, 201,
            "case CreateDocumentationPart({cursor}): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
    }
    api
}

/// The addresses one page reports, read off each part's own description.
fn reported_addresses(body: &Value, case: &str) -> Vec<String> {
    page_items(body, case)
        .iter()
        .map(|item| {
            let properties = string_member(item, "properties", case);
            let content: Value = serde_json::from_str(&properties).unwrap_or_else(|error| {
                panic!("case {case}: expected a content map, got {error} for {properties}")
            });
            content["description"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected a description, got {content:?}"))
                .to_string()
        })
        .collect()
}

/// RULE: every page's cursor is the address of the first part it did not report, and the page
/// that reaches the end reports none.
#[tokio::test]
async fn a_page_reports_the_address_the_collection_carries_on_at() {
    let gateway = Gateway::new();
    let api = documented_api(&gateway).await;
    let ordered = ordered_cursors();

    // The page sizes: one at a time, two at a time, a size that does not divide the
    // collection, and the whole of it.
    for size in [1_usize, 2, 3, ordered.len()] {
        let mut reached = 0_usize;
        let mut position: Option<String> = None;
        let mut walked: Vec<String> = Vec::new();
        while reached < ordered.len() {
            let query = match &position {
                None => format!("limit={size}"),
                Some(cursor) => format!("limit={size}&position={cursor}"),
            };
            let case = format!("limit={size} from {position:?}");
            let answer = gateway
                .call(
                    "GET",
                    &format!("/restapis/{api}/documentation/parts?{query}"),
                    None,
                )
                .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            let addresses = reported_addresses(&answer.body, &case);
            let end = (reached + size).min(ordered.len());
            assert_eq!(
                addresses,
                ordered[reached..end].to_vec(),
                "case {case}: expected the window {:?}, got {addresses:?}",
                &ordered[reached..end]
            );
            walked.extend(addresses);
            reached = end;
            let reported = answer.body["position"].as_str().map(str::to_owned);
            assert_eq!(
                reported.as_deref(),
                ordered.get(reached).copied(),
                "case {case}: expected the address of the first part the page did not report, \
                 got {reported:?}"
            );
            match reported {
                None => break,
                Some(cursor) => position = Some(cursor),
            }
        }
        assert_eq!(
            walked, ordered,
            "case limit={size}: the walk must report every part exactly once, in the order of \
             the addresses of the entities they document, got {walked:?}"
        );
    }
}

/// RULE: a request carrying a position resumes AT the part that address names — including at a
/// point the collection holds no part at, which resolves to the parts after it.
#[tokio::test]
async fn a_position_resumes_at_the_address_it_names() {
    let gateway = Gateway::new();
    let api = documented_api(&gateway).await;
    let ordered = ordered_cursors();

    // Every address the collection holds is a point the walk may resume at, and the page that
    // starts there begins with that very part.
    for (index, cursor) in ordered.iter().enumerate() {
        let case = format!("position={cursor}");
        let answer = gateway
            .call(
                "GET",
                &format!("/restapis/{api}/documentation/parts?position={cursor}"),
                None,
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            reported_addresses(&answer.body, &case),
            ordered[index..].to_vec(),
            "case {case}: expected the parts at and after the address it names, got {:?}",
            answer.body
        );
    }

    // A point the collection holds NO part at: a model name that sorts between two of the
    // addresses above, which resolves to the parts after it rather than being refused.
    let between = "MODEL:Aardvark:::";
    let after: Vec<&str> = ordered
        .iter()
        .copied()
        .filter(|cursor| *cursor > between)
        .collect();
    let case = format!("position={between}");
    let answer = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/documentation/parts?position={between}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: a point the collection holds no part at is a position, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        reported_addresses(&answer.body, &case),
        after.iter().map(|at| (*at).to_string()).collect::<Vec<String>>(),
        "case {case}: expected the parts after the point it names, got {:?}",
        answer.body
    );
}
