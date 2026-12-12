// SPDX-License-Identifier: CC0-1.0

//! RULE: a Route 53 constraint clause quotes the value the request carried WHOLE — however
//! long it was — not a prefix of it with a byte count.
//!
//! The refusal envelope is `1 validation error detected: Value '<the submitted value>' at
//! '<field>' failed to satisfy constraint: <requirement>`, and the value between the quotes
//! is the only place the service reports the offending input back: a caller comparing the
//! echo against what it sent, or fixing the parameter from it, has to see its own bytes. A
//! value elided into a prefix plus `... [<n> bytes]` is wire text AWS never emits.
//!
//! The rows span what the rule generalises over: the binding the value arrived in (a path
//! label and the query string), the member and the bound it broke, and how far past the
//! bound the value went — plus the control that bounds the rule, a value short enough that
//! there was never anything to elide.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every
//! request goes through the same router a socket-served request goes through.

use super::hosted_zone_records::{call, router};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The marker the framework's own walk writes in place of the tail of a long value
/// (`vendor/smithy-schema-server/src/constraints.rs`), which no clause may carry.
const ELISION_MARKER: &str = " bytes]";

/// One request whose value is past the bound its member declares.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The URI, with the offending value already in it.
    uri: String,
    /// The value the request submitted, which the clause has to quote whole.
    value: String,
    /// The field the clause is stated at.
    field: &'static str,
    /// The `@length` maximum the value broke.
    max: usize,
}

/// A value of `length` ASCII letters.
fn value_of(length: usize) -> String {
    "t".repeat(length)
}

#[tokio::test]
async fn a_clause_quotes_the_whole_value_the_request_carried() {
    let router = router();

    // `PaginationToken` is `@length 0..1024`, `ChangeId` `@length 1..6500` and `DNSName`
    // `@length 0..1024` (`smithy_query(query="shape",shape="PaginationToken,ChangeId,\
    // DNSName")`), so each value below is one character past the bound of the member it is
    // sent as — and each is far past the ceiling the framework's own walk elides at.
    let over_token = value_of(1025);
    let far_over_token = value_of(2048);
    let over_change_id = value_of(6501);
    let over_dns_name = value_of(1025);
    // A zone id inside `ResourceId`'s bound, so a row about another member earns ONE clause.
    let zone = "Z1D633PJN98FT9";

    let rows = vec![
        Row {
            case: "a pagination token in the query string",
            method: "GET",
            uri: format!("/2013-04-01/queryloggingconfig?nexttoken={over_token}"),
            value: over_token.clone(),
            field: "nextToken",
            max: 1024,
        },
        Row {
            case: "a pagination token twice the bound",
            method: "GET",
            uri: format!("/2013-04-01/queryloggingconfig?nexttoken={far_over_token}"),
            value: far_over_token.clone(),
            field: "nextToken",
            max: 1024,
        },
        Row {
            case: "a pagination token on another listing",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{zone}/rrsetprotection?nexttoken={over_token}"),
            value: over_token.clone(),
            field: "nextToken",
            max: 1024,
        },
        Row {
            case: "a change id at a path label",
            method: "GET",
            uri: format!("/2013-04-01/change/{over_change_id}"),
            value: over_change_id.clone(),
            field: "id",
            max: 6500,
        },
        Row {
            case: "a record name in the query string",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone/{zone}/rrset?name={over_dns_name}"),
            value: over_dns_name.clone(),
            field: "startRecordName",
            max: 1024,
        },
        Row {
            case: "the control: a value short enough to carry no elision",
            method: "GET",
            uri: format!("/2013-04-01/hostedzone?marker={}", value_of(65)),
            value: value_of(65),
            field: "marker",
            max: 64,
        },
    ];

    for row in &rows {
        let reply = call(&router, row.method, &row.uri, "").await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, INVALID_INPUT),
            "case {:?}: expected 400 {INVALID_INPUT}, got body {}",
            row.case,
            reply.body
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must have length less than or equal to {}",
            row.value, row.field, row.max
        );
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?}: the clause must quote the whole value the request carried; got a \
             message of {} characters",
            row.case,
            message.chars().count()
        );
        assert!(
            !message.contains(ELISION_MARKER),
            "case {:?}: the clause must carry no byte-count marker, got a message of {} \
             characters",
            row.case,
            message.chars().count()
        );
    }
}
