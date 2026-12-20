// SPDX-License-Identifier: CC0-1.0

//! What a validation clause about a COLLECTION member states, end to end over the wire.
//!
//! The rule asserted here: a clause names the value of the MEMBER it is stated at, so a
//! clause about a collection member quotes the COLLECTION the request carried —
//! `[<element>, …]`, and `[]` for a list with no element — and a constraint broken by one
//! of a list's ELEMENTS is stated ONCE at that list member, quoting the same collection
//! and listing every constraint the element shape declares inside
//! `Member must satisfy constraint: [ … ]`. So one list whose elements are at fault is
//! one validation error about one member, however many of its elements broke however many
//! of its rules, and a caller is never shown a count (`<n> items`) where a value belongs.
//!
//! The rows differ along what the rule generalises over: which collection carries the
//! fault (a list of structures, a list of strings, a list nested under a structure, a list
//! bound to a top-level member), how deep in the request it sits, which OPERATION carries
//! it, which bound is broken (the element-count floor, the element-count ceiling, an
//! element's own `@length` ceiling, its floor and its `@pattern`), and how many elements
//! the list holds.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::{create_web_acl, visibility, Waf};

/// The awsJson error code of the request validator's own refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A logging destination WAF delivers to, so no row turns on the destination rule.
const DESTINATION: &str = "arn:aws:s3:::aws-waf-logs-collection-clauses";

/// `FieldToMatchData`'s constraint set as a clause lists it — every constraint of the
/// element shape, in the order the clause states them
/// (`smithy_query(query="shape",shape="HeaderNames,FieldToMatchData")`: `@length(1..64)`
/// and `@pattern(\S)`, the expression stated as the full match it is).
const HEADER_NAME_CONSTRAINTS: &str = "Member must have length less than or equal to 64, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: .*\\S.*";

/// `JsonPointerPath`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="JsonPointerPaths,JsonPointerPath")`:
/// `@length(1..512)` and
/// `@pattern(^([/])|([/](([^~])|(~[01]))+)$)`, stated as the whole-match expression with
/// its top-level alternation grouped).
const JSON_POINTER_PATH_CONSTRAINTS: &str = "Member must have length less than or equal to 512, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: ^(([/])|([/](([^~])|(~[01]))+))$";

/// `TagKey`'s constraint set as a clause lists it
/// (`smithy_query(query="shape",shape="TagKeyList,TagKey")`: `@length(1..128)` and
/// `@pattern(^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$)`, which is anchored at both ends and so is
/// stated as declared).
const TAG_KEY_CONSTRAINTS: &str = "Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$";

/// The element-count ceiling `HeaderNames` publishes
/// (`smithy_query(query="shape",shape="HeaderNames")`: `@length(1..199)`).
const MAX_HEADER_NAMES: usize = 199;

/// A `ByteMatchStatement` inspecting the headers `pattern` selects.
fn header_inspection(pattern: Value) -> Value {
    json!({
        "ByteMatchStatement": {
            "SearchString": "YQ==",
            "FieldToMatch": {
                "Headers": {
                    "MatchPattern": pattern,
                    "MatchScope": "ALL",
                    "OversizeHandling": "MATCH",
                }
            },
            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
            "PositionalConstraint": "CONTAINS",
        }
    })
}

/// The `PutLoggingConfiguration` body for `acl_arn` with `redacted` kept out of the logs
/// and `destinations` as the logging destination list.
fn logging_request(acl_arn: &str, destinations: Value, redacted: Option<Value>) -> Value {
    let mut configuration = json!({
        "ResourceArn": acl_arn,
        "LogDestinationConfigs": destinations,
    });
    if let Some(redacted) = redacted {
        configuration["RedactedFields"] = redacted;
    }
    json!({ "LoggingConfiguration": configuration })
}

/// A JSON-pointer path of `characters` characters, which is a legal pointer up to the
/// element shape's ceiling and one character past it beyond.
fn json_pointer(characters: usize) -> String {
    format!("/{}", "a".repeat(characters.saturating_sub(1)))
}

/// A clause about a COLLECTION member quotes the collection: the empty list and the empty
/// map AWS writes as `[]` and `{}`, whatever member carries it and whatever operation it
/// reached.
#[tokio::test]
async fn an_empty_collections_clause_quotes_the_collection_and_never_a_count() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "collection-clause-acl", json!([])).await;

    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a list of structures nested three members deep",
            "CreateWebACL",
            json!({
                "Name": "empty-response-headers",
                "Scope": "REGIONAL",
                "DefaultAction": {
                    "Block": {
                        "CustomResponse": {
                            "ResponseCode": 403,
                            "ResponseHeaders": [],
                        }
                    }
                },
                "VisibilityConfig": visibility("empty-response-headers"),
                "Rules": [],
            }),
            "defaultAction.block.customResponse.responseHeaders",
            "Member must have length greater than or equal to 1",
        ),
        (
            "a list of strings nested under the configuration it belongs to",
            "PutLoggingConfiguration",
            logging_request(&acl_arn, json!([]), None),
            "loggingConfiguration.logDestinationConfigs",
            "Member must have length greater than or equal to 1",
        ),
        (
            "a list of strings bound to a top-level member",
            "UntagResource",
            json!({ "ResourceARN": &acl_arn, "TagKeys": [] }),
            "tagKeys",
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, operation, request, path, requirement) in rows {
        let (status, body) = waf.call(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must answer 400, got status {status} and body {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let expected = format!(
            "1 validation error detected: Value '[]' at '{path}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }
}

/// A list past its element-count ceiling is quoted as the list the request carried, not
/// as how many elements it held.
#[tokio::test]
async fn a_collections_clause_quotes_the_elements_the_request_carried() {
    let waf = Waf::new();
    let names: Vec<String> = (0..=MAX_HEADER_NAMES).map(|at| format!("h{at}")).collect();
    let (status, body) = waf
        .call(
            "CheckCapacity",
            json!({
                "Scope": "REGIONAL",
                "Rules": [crate::web_acl_lifecycle::rule(
                    "too-many-headers",
                    header_inspection(json!({ "IncludedHeaders": names })),
                )],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "a header list past its ceiling must be refused, got status {status} and body {body}"
    );
    let expected = format!(
        "1 validation error detected: Value '[{}]' at \
         'rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.matchPattern.\
         includedHeaders' failed to satisfy constraint: Member must have length less than \
         or equal to {MAX_HEADER_NAMES}",
        names.join(", ")
    );
    assert_eq!(
        error_message(&body),
        expected,
        "expected {expected:?}, got {:?}",
        error_message(&body)
    );
}

/// One row: a request whose list holds an element outside the element shape's own
/// constraints.
struct Elements {
    case: &'static str,
    operation: &'static str,
    /// The list the request carries, as the clause must quote it.
    elements: Vec<String>,
    /// The member path the clause is stated at.
    path: &'static str,
    /// The element shape's whole constraint set, as the clause lists it.
    constraints: &'static str,
}

/// A constraint broken by one of a list's ELEMENTS is stated once at the LIST member,
/// quoting the whole list and listing the element shape's whole constraint set.
#[tokio::test]
async fn an_element_constraint_is_stated_at_the_list_member_with_the_whole_set() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "element-clause-acl", json!([])).await;

    let rows = vec![
        Elements {
            case: "one header name past the element ceiling",
            operation: "CheckCapacity",
            elements: vec!["a".repeat(65)],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "two header names, each breaking a different constraint",
            operation: "CheckCapacity",
            elements: vec!["a".repeat(65), " ".to_string()],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "a legal header name beside an illegal one",
            operation: "CheckCapacity",
            elements: vec!["user-agent".to_string(), " ".to_string()],
            path: "rules.1.member.statement.byteMatchStatement.fieldToMatch.headers.\
                   matchPattern.includedHeaders",
            constraints: HEADER_NAME_CONSTRAINTS,
        },
        Elements {
            case: "one JSON pointer past the element ceiling, kept out of the logs",
            operation: "PutLoggingConfiguration",
            elements: vec![json_pointer(513)],
            path: "loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.\
                   includedPaths",
            constraints: JSON_POINTER_PATH_CONSTRAINTS,
        },
        Elements {
            case: "a JSON pointer carrying no pointer step at all",
            operation: "PutLoggingConfiguration",
            elements: vec!["dogs".to_string()],
            path: "loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.\
                   includedPaths",
            constraints: JSON_POINTER_PATH_CONSTRAINTS,
        },
        Elements {
            case: "one tag key past the element ceiling, at a top-level member",
            operation: "UntagResource",
            elements: vec!["k".repeat(129)],
            path: "tagKeys",
            constraints: TAG_KEY_CONSTRAINTS,
        },
    ];

    for row in &rows {
        let request = match row.operation {
            "CheckCapacity" => json!({
                "Scope": "REGIONAL",
                "Rules": [crate::web_acl_lifecycle::rule(
                    "element-clause",
                    header_inspection(json!({ "IncludedHeaders": row.elements })),
                )],
            }),
            "PutLoggingConfiguration" => logging_request(
                &acl_arn,
                json!([DESTINATION]),
                Some(json!([{
                    "JsonBody": {
                        "MatchPattern": { "IncludedPaths": row.elements },
                        "MatchScope": "ALL",
                    }
                }])),
            ),
            _ => json!({ "ResourceARN": &acl_arn, "TagKeys": row.elements }),
        };
        let (status, body) = waf.call(row.operation, request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got status {status} and body {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {body}",
            row.case
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{}' failed to satisfy \
             constraint: Member must satisfy constraint: [{}]",
            row.elements.join(", "),
            row.path,
            row.constraints
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            error_message(&body)
        );
    }
}

/// The clause is about the list being at fault and nothing else: a list every element of
/// which the element shape admits reaches the operation.
#[tokio::test]
async fn a_list_the_element_shape_admits_reaches_the_operation() {
    let waf = Waf::new();
    let (_id, acl_arn, _lock) =
        create_web_acl(&waf, "REGIONAL", "admitted-elements-acl", json!([])).await;

    for admitted in [
        vec!["/dogs/0/name".to_string()],
        vec![json_pointer(512)],
        vec!["/a".to_string(), "/b~0c".to_string()],
    ] {
        let (status, body) = waf
            .call(
                "PutLoggingConfiguration",
                logging_request(
                    &acl_arn,
                    json!([DESTINATION]),
                    Some(json!([{
                        "JsonBody": {
                            "MatchPattern": { "IncludedPaths": admitted },
                            "MatchScope": "ALL",
                        }
                    }])),
                ),
            )
            .await;
        assert_ne!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {admitted:?}: a list the element shape admits must not be refused by the \
             request validator, got status {status} and body {body}"
        );
    }
}
