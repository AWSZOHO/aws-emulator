// SPDX-License-Identifier: CC0-1.0

//! Which row a reported endpoint service carries, driven over the wire this service speaks:
//! `ec2Query` — an `application/x-www-form-urlencoded` POST answered with XML (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule under test: `DescribeVpcEndpointServices` reports "information about the service"
//! (`smithy_query(query="doc",shape="DescribeVpcEndpointServicesResult",member="ServiceDetails")`)
//! for each endpoint service the request selects, and "the supported services"
//! (`$ServiceNames`) is the SAME selection as names — so the row at a position of
//! `serviceDetailSet` is the row OF the name at that position of `serviceNameSet`, whichever
//! page it is reported on. A row the catalogue does not hold is a published service a consumer
//! is told does not exist, and it also moves every row after it, which is why the catalogue has
//! to hold one entry per published endpoint service.
//!
//! The rows span what the rule generalises over: a selection asked for by name, the same
//! selection asked for by a `service-name` wildcard, and that selection read one page at a time,
//! so neither the filter nor the page cursor can hand a client another service's row.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, emulator, indexed};
use super::wire::{child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// A span of the catalogue around the label a consumer is told exists: Amazon GameLift Servers,
/// published between Amazon FSx and Amazon Location Service in the name order the catalogue
/// reports in. Written in that order, which is the order the report has to carry them in.
const SPAN: &[&str] = &["fsx", "gamelift", "geo", "glue"];

/// The endpoint service name of `label` in the Region under test.
fn service_name(label: &str) -> String {
    format!("com.amazonaws.{REGION}.{label}")
}

/// One call that has to answer 200, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, "DescribeVpcEndpointServices", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// The `(serviceNameSet, the serviceName of each serviceDetailSet row)` a body reports, each in
/// the order it reported them.
fn reported(case: &str, body: &str) -> (Vec<String>, Vec<String>) {
    let parsed = document(case, body);
    let root = parsed.root_element();
    let names = set_items(root, "serviceNameSet")
        .into_iter()
        .map(|item| item.text().unwrap_or_default().to_string())
        .collect();
    let rows = set_items(root, "serviceDetailSet")
        .into_iter()
        .map(|detail| child_text(detail, "serviceName").unwrap_or_default())
        .collect();
    (names, rows)
}

/// The `nextToken` of a body, or `None` when it carries none.
fn next_token(case: &str, body: &str) -> Option<String> {
    let parsed = document(case, body);
    child_text(parsed.root_element(), "nextToken").filter(|token| !token.is_empty())
}

/// Rule: every name the request selects is answered with the row of THAT service, by name and by
/// wildcard alike — so a published service the catalogue holds no row for would be missing from
/// the answer rather than answered with its neighbour's row.
#[tokio::test]
async fn each_selected_name_is_answered_with_its_own_row() {
    let (router, _engine) = emulator();

    let expected: Vec<String> = SPAN.iter().map(|label| service_name(label)).collect();
    let selectors: Vec<(&str, Vec<Param>)> = vec![
        (
            "asked for by name",
            indexed(
                "ServiceName",
                &expected.iter().map(String::as_str).collect::<Vec<&str>>(),
            ),
        ),
        (
            "asked for by a service-name wildcard",
            vec![
                param("Filter.1.Name", "service-name"),
                param("Filter.1.Value.1", &service_name("f*")),
                param("Filter.1.Value.2", &service_name("g*")),
            ],
        ),
    ];

    for (case, params) in selectors {
        let body = ok(case, &router, &params).await;
        let (names, rows) = reported(case, &body);
        assert_eq!(
            names, rows,
            "case {case:?}: every reported row is the row of the name at its own position, got \
             the names {names:?} against the rows {rows:?}"
        );
        for name in &expected {
            assert!(
                names.contains(name),
                "case {case:?}: expected {name} among the published services, got {names:?}"
            );
        }
        // A selection is reported in name order, whichever way it was asked for.
        let mut ordered = names.clone();
        ordered.sort();
        assert_eq!(
            names, ordered,
            "case {case:?}: expected the selection in name order, got {names:?}"
        );
    }
}

/// Rule, read one page at a time: the pages of a selection carry the same rows in the same
/// order, each still bound to its own name, so a client reading page by page is handed exactly
/// what the whole selection holds.
#[tokio::test]
async fn paging_a_selection_keeps_each_row_with_its_name() {
    let (router, _engine) = emulator();

    let selector = vec![
        param("Filter.1.Name", "service-name"),
        param("Filter.1.Value.1", &service_name("g*")),
    ];
    let whole = ok("the whole selection", &router, &selector).await;
    let (expected_names, expected_rows) = reported("the whole selection", &whole);
    assert_eq!(
        expected_names, expected_rows,
        "case \"the whole selection\": the rows are the names' own, got {expected_names:?} \
         against {expected_rows:?}"
    );
    assert!(
        expected_names.contains(&service_name("gamelift")),
        "case \"the whole selection\": expected {} among the published services, got \
         {expected_names:?}",
        service_name("gamelift")
    );

    // Two rows at a time, following the cursor to the end: a page whose rows were taken from
    // another position would report a name it was not asked about, or lose one.
    let mut paged_names: Vec<String> = Vec::new();
    let mut paged_rows: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let case = format!("page {pages} of the selection");
        let mut params = selector.clone();
        params.push(param("MaxResults", "2"));
        if let Some(cursor) = &token {
            params.push(param("NextToken", cursor));
        }
        let body = ok(&case, &router, &params).await;
        let (names, rows) = reported(&case, &body);
        assert_eq!(
            names, rows,
            "case {case:?}: a page's rows are its own names' rows, got {names:?} against {rows:?}"
        );
        paged_names.extend(names);
        paged_rows.extend(rows);
        token = next_token(&case, &body);
        pages += 1;
        assert!(
            pages <= expected_names.len() + 1,
            "case {case:?}: the pages of {} services must end, got {paged_names:?}",
            expected_names.len()
        );
        if token.is_none() {
            break;
        }
    }

    assert_eq!(
        paged_names, expected_names,
        "case \"the paged selection\": expected the same names the whole selection reports, got \
         {paged_names:?}"
    );
    assert_eq!(
        paged_rows, expected_rows,
        "case \"the paged selection\": expected the same rows, got {paged_rows:?}"
    );
}
