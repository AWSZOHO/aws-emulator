// SPDX-License-Identifier: CC0-1.0

//! How the Amazon SimpleDB 2009-04-15 wire reads an INDEXED parameter group, observed
//! through an action on each side of it.
//!
//! RULE: a field belongs to an indexed parameter group when its first segment is the
//! group's prefix and its second parses as a number — whatever the numbers are, contiguous
//! or not — the group is read in numeric index order, the FIRST occurrence of a parameter
//! decides its value, and a field whose shape does not fit the group is simply not part of
//! it. That one rule governs both shapes a group of this wire takes: a group whose members
//! are named segments (`Attribute.N.Name`, `Attribute.N.Value`, `Expected.N.Name`, read by
//! `PutAttributes` and `DeleteAttributes`) and a group whose members are the values
//! themselves (`AttributeName.N`, read by `GetAttributes`).
//!
//! Every row below drives that reading through the real wire path, so neither shape can be
//! read by a rule the other does not: the actions on the two sides of the group are asked
//! for the same five clauses — prefix membership, the index read as a number, numeric
//! order, first occurrence wins, and a field of another shape skipped — and each row names
//! which clause it observes. Index order is observed where it is observable to a client:
//! the refusal of a group with two offending indexes names the LOWEST-numbered one, which
//! is the one a numeric ordering reaches first ("10" before "2" under a textual one).

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::MAX_TEXT_BYTES;

use crate::domain_export_lifecycle::{emulator, REGION};
use crate::simpledb_query_api::{attribute_pairs, create_domain, put_attribute, served, text_of};

/// The domain every row below works on.
const DOMAIN: &str = "indexed-group-domain";

/// What the API must answer a row's call with.
enum Answer<'a> {
    /// The call is served and its OWN answer reports exactly these pairs, in this order.
    Reports(Vec<(&'a str, &'a str)>),
    /// The call is served and the item it was about afterwards holds exactly these pairs.
    Holds(Vec<(&'a str, &'a str)>),
    /// The call is refused with this status, code and sentence.
    Refused {
        status: u16,
        code: &'a str,
        message: String,
    },
}

/// One row: the clause it observes, the action it drives, the pairs its item starts from,
/// the parameters the request adds beyond `DomainName`/`ItemName`, and what must come back.
struct Row<'a> {
    case: &'a str,
    action: &'a str,
    seed: Vec<(&'a str, &'a str)>,
    parameters: Vec<(&'a str, &'a str)>,
    answer: Answer<'a>,
}

/// One call to the 2009-04-15 API, written as a client writes it: `POST "/"` with an
/// `application/x-www-form-urlencoded` body encoded by the `form_urlencoded` crate, so a
/// parameter sent TWICE really reaches the service twice.
async fn query(router: &MultiServiceRouter, parameters: &[(&str, &str)]) -> (u16, String) {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    for (name, value) in parameters {
        form.append_pair(name, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sdb.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded; charset=utf-8")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/20260101/{REGION}/sdb/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The pairs `expected` names, as the document reader reports them.
fn owned(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

#[tokio::test]
async fn both_indexed_group_shapes_are_read_by_the_one_rule() {
    let router = emulator();
    create_domain(&router, DOMAIN).await;

    // Text one byte past the maximum this API admits for an attribute name, so the row
    // that observes index ORDER is refused on the index a numeric reading reaches first.
    let too_long = "n".repeat(MAX_TEXT_BYTES + 1);
    let three_pairs = vec![("colour", "blue"), ("size", "large"), ("weight", "heavy")];

    let rows: Vec<Row<'_>> = vec![
        // ---- the group whose members are the values themselves: AttributeName.N ----
        Row {
            case: "AttributeName at non-contiguous indexes: every name asked for is read",
            action: "GetAttributes",
            seed: three_pairs.clone(),
            parameters: vec![("AttributeName.10", "size"), ("AttributeName.2", "colour")],
            answer: Answer::Reports(vec![("colour", "blue"), ("size", "large")]),
        },
        Row {
            case: "one AttributeName index sent twice: the first occurrence decides",
            action: "GetAttributes",
            seed: three_pairs.clone(),
            parameters: vec![("AttributeName.0", "colour"), ("AttributeName.0", "size")],
            answer: Answer::Reports(vec![("colour", "blue")]),
        },
        Row {
            case: "AttributeName under a non-numeric index: not part of the group, so the \
                   read asks for no name at all",
            action: "GetAttributes",
            seed: three_pairs.clone(),
            parameters: vec![("AttributeName.bad", "colour")],
            answer: Answer::Reports(three_pairs.clone()),
        },
        Row {
            case: "AttributeName carrying a further member segment: a shape that does not \
                   fit this group is not part of it",
            action: "GetAttributes",
            seed: three_pairs.clone(),
            parameters: vec![("AttributeName.0.Name", "colour")],
            answer: Answer::Reports(three_pairs.clone()),
        },
        Row {
            case: "two offending AttributeName indexes: the group is read in numeric order, \
                   so index 2 is refused before index 10",
            action: "GetAttributes",
            seed: three_pairs.clone(),
            parameters: vec![
                ("AttributeName.10", too_long.as_str()),
                ("AttributeName.2", too_long.as_str()),
            ],
            answer: Answer::Refused {
                status: 400,
                code: "InvalidParameterValue",
                message: format!(
                    "Value (\"{too_long}\") for parameter AttributeName.2 is invalid. Value \
                     exceeds maximum length of {MAX_TEXT_BYTES}."
                ),
            },
        },
        // ---- the group whose members are named segments: Attribute.N / Expected.N ----
        Row {
            case: "Attribute groups at non-contiguous indexes: every pair is written",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![
                ("Attribute.10.Name", "size"),
                ("Attribute.10.Value", "large"),
                ("Attribute.2.Name", "colour"),
                ("Attribute.2.Value", "blue"),
            ],
            answer: Answer::Holds(vec![("colour", "blue"), ("size", "large")]),
        },
        Row {
            case: "one member of one Attribute index sent twice: the first occurrence \
                   decides",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![
                ("Attribute.0.Name", "colour"),
                ("Attribute.0.Value", "blue"),
                ("Attribute.0.Value", "red"),
            ],
            answer: Answer::Holds(vec![("colour", "blue")]),
        },
        Row {
            case: "an Attribute group under a non-numeric index: not part of the group, so \
                   the write submits nothing",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![("Attribute.x.Name", "colour"), ("Attribute.x.Value", "blue")],
            answer: Answer::Refused {
                status: 400,
                code: "MissingParameter",
                message: "The request must contain the parameter Attribute.0.Name".to_string(),
            },
        },
        Row {
            case: "an Attribute field with no member segment: a shape that does not fit this \
                   group is not part of it",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![("Attribute.0", "colour")],
            answer: Answer::Refused {
                status: 400,
                code: "MissingParameter",
                message: "The request must contain the parameter Attribute.0.Name".to_string(),
            },
        },
        Row {
            case: "two incomplete Attribute indexes: the group is read in numeric order, so \
                   index 2 is refused before index 10",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![("Attribute.10.Name", "size"), ("Attribute.2.Name", "colour")],
            answer: Answer::Refused {
                status: 400,
                code: "MissingParameter",
                message: "The request must contain the parameter Attribute.2.Value".to_string(),
            },
        },
        Row {
            case: "two incomplete Expected indexes: a write's conditions are read by the \
                   same rule, index 2 before index 10",
            action: "PutAttributes",
            seed: vec![],
            parameters: vec![
                ("Attribute.0.Name", "colour"),
                ("Attribute.0.Value", "blue"),
                ("Expected.10.Value", "large"),
                ("Expected.2.Value", "blue"),
            ],
            answer: Answer::Refused {
                status: 400,
                code: "MissingParameter",
                message: "The request must contain the parameter Expected.2.Name".to_string(),
            },
        },
        Row {
            case: "a delete naming attributes at non-contiguous indexes and one under a \
                   non-numeric index: the numbered ones go, the other is not part of the \
                   group",
            action: "DeleteAttributes",
            seed: three_pairs.clone(),
            parameters: vec![
                ("Attribute.10.Name", "size"),
                ("Attribute.2.Name", "colour"),
                ("Attribute.bad.Name", "weight"),
            ],
            answer: Answer::Holds(vec![("weight", "heavy")]),
        },
    ];

    for (position, row) in rows.iter().enumerate() {
        let item = format!("item-{position}");
        for (name, value) in &row.seed {
            put_attribute(&router, DOMAIN, &item, name, value, false).await;
        }
        let mut parameters: Vec<(&str, &str)> = vec![
            ("Action", row.action),
            ("Version", API_VERSION),
            ("DomainName", DOMAIN),
            ("ItemName", item.as_str()),
        ];
        parameters.extend(row.parameters.iter().copied());
        let (status, body) = query(&router, &parameters).await;
        let case = row.case;

        match &row.answer {
            Answer::Reports(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                let reported = attribute_pairs(&body);
                assert_eq!(
                    reported,
                    owned(expected),
                    "case {case}: expected the answer to report {expected:?}, got {reported:?}"
                );
            }
            Answer::Holds(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                let read = served(
                    &router,
                    "GetAttributes",
                    &[("DomainName", DOMAIN), ("ItemName", item.as_str())],
                )
                .await;
                let held = attribute_pairs(&read);
                assert_eq!(
                    held,
                    owned(expected),
                    "case {case}: expected the item to hold {expected:?} afterwards, got \
                     {held:?}"
                );
            }
            Answer::Refused {
                status: expected_status,
                code,
                message,
            } => {
                assert_eq!(
                    status, *expected_status,
                    "case {case}: expected HTTP {expected_status}, got {status} with {body}"
                );
                let answered_code = text_of(&body, "Code").unwrap_or_default();
                assert_eq!(
                    answered_code, *code,
                    "case {case}: expected the {code} refusal, got {answered_code:?} in {body}"
                );
                let answered_message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    &answered_message, message,
                    "case {case}: expected the sentence {message:?}, got {answered_message:?}"
                );
            }
        }
    }
}
