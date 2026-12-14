// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the VALUE half of a clause about a COLLECTION MEMBER on this API.
//!
//! RULE: a constraint clause of this API quotes the value the request carried at the member
//! it names, and for a member whose shape is a COLLECTION that value is the collection
//! itself — rendered the way AWS echoes a collection, `[<element>, …]` for a list — not the
//! cardinality the validating walk in front of the handler counted. It holds wherever a
//! collection member carries a constraint: for the member's own `@length`, checked ON the
//! member before the walk descends into it, and for a constraint one of its ELEMENTS broke,
//! which this API states at the collection member too.
//!
//! The rows vary what the rule generalises over: the operation (three of them carry a
//! filter list), the member the collection sits at (`Filter$Values`, plural, and
//! `DescribePackagesFilter$Value`, singular — both `@length(min: 1)`, per
//! `smithy_query(query="shape",shape="Filter,DescribePackagesFilter")`), the POSITION of the
//! offending entry in the enclosing list, which constraint was broken (the collection's own
//! bound and an element's), and how many constraints one request breaks at once.
//!
//! The control rows are the other half of the rule: a collection the bound ADMITS is carried
//! past the boundary and reaches the operation.

use serde_json::{json, Value};

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// The requirement clause for a `@length(min: 1)` collection member, as the framework words
/// one.
const AT_LEAST_ONE: &str = "Member must have length greater than or equal to 1";

/// `POST /2015-01-01/es/ccs/inboundConnection/search`.
const INBOUND: &str = "/2015-01-01/es/ccs/inboundConnection/search";

/// `POST /2015-01-01/es/ccs/outboundConnection/search`.
const OUTBOUND: &str = "/2015-01-01/es/ccs/outboundConnection/search";

/// `POST /2015-01-01/packages/describe`.
const PACKAGES: &str = "/2015-01-01/packages/describe";

/// One filter search, by route.
async fn search(route: &str, body: &Value) -> Answer {
    let router = router();
    call_in(&router, REGION, "POST", route, Some(body)).await
}

/// The whole one-clause report for `value` at `path`.
fn one_clause(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// One row: a request whose filter list carries a collection the bound rejects, and the
/// whole message it has to be refused with.
struct Row {
    case: &'static str,
    route: &'static str,
    body: Value,
    expected: String,
}

/// The rows for a collection member's OWN `@length`: an empty list, which the walk counts
/// as `0 items` and AWS quotes as `[]`.
fn empty_collection_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the first filter's Values on the inbound connection search",
            route: INBOUND,
            body: json!({"Filters": [{"Name": "status", "Values": []}]}),
            expected: one_clause("[]", "filters.1.member.values", AT_LEAST_ONE),
        },
        Row {
            case: "the SECOND filter's Values, after one the bound admits",
            route: INBOUND,
            body: json!({
                "Filters": [
                    {"Name": "status", "Values": ["APPROVED"]},
                    {"Name": "source-domain-info.domain-name", "Values": []}
                ]
            }),
            expected: one_clause("[]", "filters.2.member.values", AT_LEAST_ONE),
        },
        Row {
            case: "the same member on the outbound connection search",
            route: OUTBOUND,
            body: json!({"Filters": [{"Name": "status", "Values": []}]}),
            expected: one_clause("[]", "filters.1.member.values", AT_LEAST_ONE),
        },
        Row {
            case: "the singular Value member on the package search",
            route: PACKAGES,
            body: json!({"Filters": [{"Name": "PackageName", "Value": []}]}),
            expected: one_clause("[]", "filters.1.member.value", AT_LEAST_ONE),
        },
        Row {
            case: "the THIRD package filter's Value, after two the bound admits",
            route: PACKAGES,
            body: json!({
                "Filters": [
                    {"Name": "PackageName", "Value": ["one"]},
                    {"Name": "PackageStatus", "Value": ["AVAILABLE"]},
                    {"Name": "PackageID", "Value": []}
                ]
            }),
            expected: one_clause("[]", "filters.3.member.value", AT_LEAST_ONE),
        },
    ]
}

/// RULE: the clause about a collection member's own `@length` quotes the collection the
/// request carried, on every operation and at every position that member is reached at.
#[tokio::test]
async fn a_collection_members_own_length_clause_quotes_the_collection() {
    for Row {
        case,
        route,
        body,
        expected,
    } in empty_collection_rows()
    {
        let answer = search(route, &body).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} / {}",
            answer.error_type,
            answer.body
        );
        let message = answer.text(case, "/message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE, the other half of the same rule: a constraint one of a collection's ELEMENTS broke
/// is stated at the collection member too, and quotes the SAME collection — so the two
/// halves cannot quote one member two ways. Asserted on the one list of scalars this
/// model's inputs declare at their top level, which is where that grouping is reached.
#[tokio::test]
async fn an_element_clause_quotes_the_collection_as_well() {
    // (case, the DomainNames the request carries, the clause head the message has to carry)
    for (case, names, head) in [
        (
            "one name below the element shape's length floor",
            json!(["ab"]),
            "Value '[ab]' at 'domainNames' failed to satisfy constraint:",
        ),
        (
            "one offending name beside two the element shape admits",
            json!(["alpha-domain", "beta-domain", "ab"]),
            "Value '[alpha-domain, beta-domain, ab]' at 'domainNames' failed to satisfy \
             constraint:",
        ),
    ] {
        let router = router();
        let answer = call_in(
            &router,
            REGION,
            "POST",
            "/2015-01-01/es/domain-info",
            Some(&json!({"DomainNames": names})),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        let message = answer.text(case, "/message");
        assert!(
            message.contains(head),
            "case {case:?}: expected a clause opening {head:?}, got {message:?}"
        );
    }
}

/// RULE: one request breaking a SCALAR member's bound and a COLLECTION member's bound in the
/// same entry is one report naming both, each clause quoting its own member's value.
#[tokio::test]
async fn a_scalar_and_a_collection_clause_each_quote_their_own_value() {
    let case = "an empty filter name beside an empty Values list";
    let answer = search(INBOUND, &json!({"Filters": [{"Name": "", "Values": []}]})).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} {}",
        answer.status, answer.body
    );
    let message = answer.text(case, "/message");
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected two validation errors, got {message:?}"
    );
    for clause in [
        format!("Value '' at 'filters.1.member.name' failed to satisfy constraint: {AT_LEAST_ONE}"),
        format!(
            "Value '[]' at 'filters.1.member.values' failed to satisfy constraint: {AT_LEAST_ONE}"
        ),
    ] {
        assert!(
            message.contains(&clause),
            "case {case:?}: expected the clause {clause:?}, got {message:?}"
        );
    }
}

/// The other half of the rule: a collection the bound ADMITS is carried past the boundary,
/// so no clause is stated at all and the call reaches the operation — the ordering is a
/// precedence, not a replacement. Two of the three searches are still scaffolded, so what is
/// asserted is that the request got PAST the constraint, not which answer the handler gives.
#[tokio::test]
async fn a_collection_the_bound_admits_is_carried_past_the_boundary() {
    for (case, route, body) in [
        (
            "one value on the inbound connection search",
            INBOUND,
            json!({"Filters": [{"Name": "status", "Values": ["APPROVED"]}]}),
        ),
        (
            "two values on the outbound connection search",
            OUTBOUND,
            json!({"Filters": [{"Name": "status", "Values": ["ACTIVE", "DELETED"]}]}),
        ),
        (
            "one value on the package search",
            PACKAGES,
            json!({"Filters": [{"Name": "PackageName", "Value": ["one"]}]}),
        ),
        ("no filter list at all", PACKAGES, json!({})),
    ] {
        let answer = search(route, &body).await;
        assert_ne!(
            answer.status, 400,
            "case {case:?}: an admitted collection is not refused, got {} {}",
            answer.status, answer.body
        );
        assert!(
            !answer.body.to_string().contains("validation error"),
            "case {case:?}: an admitted collection states no clause, got {}",
            answer.body
        );
    }

    // The one search that is implemented answers it.
    let case = "the implemented package search";
    let served = search(
        PACKAGES,
        &json!({"Filters": [{"Name": "PackageName", "Value": ["one"]}]}),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: expected 200, got {} {}",
        served.status, served.body
    );
}
