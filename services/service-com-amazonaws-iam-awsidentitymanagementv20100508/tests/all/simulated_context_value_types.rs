// SPDX-License-Identifier: CC0-1.0

//! The CONTEXT a simulation is given, and the documents it decides from, as
//! `SimulateCustomPolicy` reads them.
//!
//! Three rules under test:
//!
//! 1. a `ContextEntry` declares "the data type of the value (or values) specified in the
//!    `ContextKeyValues` parameter" (`ContextEntry$ContextKeyType`), and that declaration is
//!    what a `Condition` clause over the key would read the value as — so a value that is not
//!    a value of the declared type is one no clause could be decided from, and the request is
//!    refused `InvalidInput` naming the key and what a value of that type would have been,
//!    rather than simulated into a verdict reached from a value the caller could not have
//!    supplied;
//! 2. IAM's BINARY operator compares the value of its key "byte for byte against a base-64
//!    encoded representation of the binary value in the policy", so a grant guarded by one
//!    applies wherever the two sides encode the same bytes — whichever base-64 spelling each
//!    is written in — and the statement that granted is reported as having determined the
//!    decision;
//! 3. the document supplied in `ResourcePolicy` is decided for the simulated caller, so a
//!    statement of it naming that caller, the action and the resource GRANTS the pair, at the
//!    action's own result and at the resource's alike, with the grant attributed to the
//!    request's `ResourcePolicy` member.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalises over: the data
//! type declared and the form of the value supplied for it (rule 1), the bytes each side
//! encodes and the spelling it is encoded in (rule 2), and where the grant comes from and how
//! the caller is named (rule 3). No single request is the specification.
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, the `SimulateCustomPolicy`
//! request builder `tests/all/custom_policy_simulation.rs`'s, and the decision values and the
//! `(action, decision)` reader `tests/all/policy_simulation.rs`'s, so every simulation suite
//! in this crate asks and reads one way.

use crate::custom_policy_simulation::simulate;
use crate::policy_simulation::{reported, ALLOWED, IMPLICIT_DENY};
use crate::simulated_resource_policy::{RESOURCE_POLICY, RESOURCE_POLICY_ID};
use crate::user_lifecycle::{account_id, element, elements, error_code, router};

/// The action every row asks about, and the resource it is asked about on: one literal pair,
/// so what a row reports is its own document's and nothing else's.
const ACTION: &str = "s3:GetObject";
const OBJECT: &str = "arn:aws:s3:::reports-2026/report.txt";

/// How a `MatchedStatements` entry identifies the single document a row supplies in
/// `PolicyInputList`: the member it arrived in and its position in that member.
const FIRST_SUPPLIED_DOCUMENT: &str = "PolicyInputList.1";

/// The `Statement$SourcePolicyType` of a document supplied in `PolicyInputList`.
const IDENTITY_POLICY: &str = "IAM Policy";

/// A document that grants nothing this suite asks about, for the rows whose grant has to come
/// from the `ResourcePolicy` member alone: `PolicyInputList` is a required member, so a
/// request that decides from a resource-based policy still carries one.
const GRANTS_NOTHING: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:ListAllMyBuckets","Resource":"*"}]}"#;

/// The caller a row names in `CallerArn`: "the ARN of the IAM user, group, or role that you
/// want to use as the simulated caller of the API operations", which "is required if you
/// include a ResourcePolicy so that the policy's Principal element has a value to use in
/// evaluating the policy".
fn caller_arn() -> String {
    format!("arn:aws:iam::{}:user/reader", account_id())
}

/// One form parameter, owned.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// The parameters one context entry arrives as, at `position` in the member.
fn context_entry(position: usize, key: &str, declared: &str, values: &[&str]) -> Vec<(String, String)> {
    let mut params = vec![
        param(
            &format!("ContextEntries.member.{position}.ContextKeyName"),
            key,
        ),
        param(
            &format!("ContextEntries.member.{position}.ContextKeyType"),
            declared,
        ),
    ];
    for (at, value) in (1..).zip(values) {
        params.push(param(
            &format!("ContextEntries.member.{position}.ContextKeyValues.member.{at}"),
            value,
        ));
    }
    params
}

/// One row of the declared-type table: the type one entry declares, the values it supplies
/// under it, and the refusal the request must be answered with — `None` for a request whose
/// values are each a value of the declared type and which is therefore simulated.
struct TypeCase {
    case: &'static str,
    declared: &'static str,
    values: &'static [&'static str],
    refused: Option<&'static str>,
}

/// The key each row supplies a value for. Its name is the full name of a condition context
/// key, "including the service prefix" (`ContextEntry$ContextKeyName`); what the rows are
/// about is the TYPE declared for it, so one key carries every row.
const KEY: &str = "aws:probe-value";

/// Rows spanning every data type `ContextKeyTypeEnum` publishes
/// (`smithy_query(query="shape",shape="ContextKeyTypeEnum")`) in both its scalar and its list
/// spelling, and within each type the forms a value of it takes and the forms that are a value
/// of another type.
const TYPE_CASES: &[TypeCase] = &[
    TypeCase {
        case: "a string value of the string type",
        declared: "string",
        values: &["anything at all"],
        refused: None,
    },
    TypeCase {
        case: "every value is a value of the string type",
        declared: "stringList",
        values: &["", "not a number", "12"],
        refused: None,
    },
    TypeCase {
        case: "an integer of the numeric type",
        declared: "numeric",
        values: &["1000"],
        refused: None,
    },
    TypeCase {
        case: "a decimal of the numeric type",
        declared: "numeric",
        values: &["-0.5"],
        refused: None,
    },
    TypeCase {
        case: "words are not a number",
        declared: "numeric",
        values: &["one thousand"],
        refused: Some("numeric format."),
    },
    TypeCase {
        case: "one value of a numeric list is not a number",
        declared: "numericList",
        values: &["1", "two"],
        refused: Some("numeric format."),
    },
    TypeCase {
        case: "a truth value of the boolean type",
        declared: "boolean",
        values: &["true"],
        refused: None,
    },
    TypeCase {
        case: "the boolean literals are not distinguished by case",
        declared: "booleanList",
        values: &["FALSE", "True"],
        refused: None,
    },
    TypeCase {
        case: "a word that is not a truth value",
        declared: "boolean",
        values: &["yes"],
        refused: Some("boolean format."),
    },
    TypeCase {
        case: "an address of the ip type",
        declared: "ip",
        values: &["198.51.100.7"],
        refused: None,
    },
    TypeCase {
        case: "a block of addresses, and an address of the other version",
        declared: "ipList",
        values: &["198.51.100.0/24", "2001:db8::1"],
        refused: None,
    },
    TypeCase {
        case: "an octet past the ones an address has",
        declared: "ip",
        values: &["198.51.100.256"],
        refused: Some("IP address."),
    },
    TypeCase {
        case: "base-64 encoded data of the binary type",
        declared: "binary",
        values: &["QUJD"],
        refused: None,
    },
    TypeCase {
        case: "a padded base-64 body",
        declared: "binaryList",
        values: &["QQ==", "QUJDRA=="],
        refused: None,
    },
    TypeCase {
        case: "text that is no base-64 encoding",
        declared: "binary",
        values: &["not base 64!"],
        refused: Some("base-64 encoded binary format."),
    },
    TypeCase {
        case: "an ISO 8601 date-time of the date type",
        declared: "date",
        values: &["2026-01-02T03:04:05Z"],
        refused: None,
    },
    TypeCase {
        case: "epoch seconds, and an offset spelling, of the date type",
        declared: "dateList",
        values: &["1700000000", "2026-01-02T03:04:05+01:00"],
        refused: None,
    },
    // "One of the W3C implementations of the ISO 8601 date formats": a date with no time of day
    // is one of them.
    TypeCase {
        case: "a date written with no time of day",
        declared: "date",
        values: &["2026-01-02"],
        refused: None,
    },
    TypeCase {
        case: "a month past the ones a calendar has",
        declared: "date",
        values: &["2026-13-02"],
        refused: Some("DateTime format."),
    },
    TypeCase {
        case: "a phrase that names no instant",
        declared: "date",
        values: &["the day after"],
        refused: Some("DateTime format."),
    },
];

/// RULE 1: a value that is not a value of the type its entry declares refuses the whole
/// request, and one that is leaves the simulation to be run.
#[tokio::test]
async fn a_context_value_is_checked_against_the_data_type_its_entry_declares() {
    let router = router();
    for case in TYPE_CASES {
        let extra = context_entry(1, KEY, case.declared, case.values);
        let (status, body) = simulate(&router, &[GRANTS_NOTHING], &[ACTION], &[], &extra).await;
        match case.refused {
            None => assert_eq!(
                status, 200,
                "case {}: a value of the {} type must be simulated, got {status}: {body}",
                case.case, case.declared
            ),
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {}: a value that is no {} must be refused, got {status}: {body}",
                    case.case, case.declared
                );
                assert_eq!(
                    error_code(&body),
                    "InvalidInput",
                    "case {}: expected the InvalidInput refusal, got {body}",
                    case.case
                );
                let message = element(&body, "Message");
                assert_eq!(
                    message,
                    format!("Invalid context value for key {KEY}: expected {expected}"),
                    "case {}: expected the refusal to name the key and the type, got \
                     {message:?}",
                    case.case
                );
            }
        }
    }
}

/// One row of the binary-clause table: the value the clause states, the value the request
/// supplies for the key, and the decision the simulation must report.
struct BinaryCase {
    case: &'static str,
    /// What the clause states, as the document carries it.
    stated: &'static str,
    /// What the request supplies for the key.
    supplied: &'static str,
    expected: &'static str,
}

/// The key the binary rows are written over.
const BINARY_KEY: &str = "aws:probe-bytes";

/// Rows spanning what the rule generalises over: whether the two sides encode the same bytes,
/// and whether each is written in the same base-64 spelling of them — `QUJD` and `QUJD\n`
/// encode `ABC`, `QUJDRA==` encodes one byte more, and `QQ` and `QQ==` are the padded and
/// unpadded spellings of one byte.
const BINARY_CASES: &[BinaryCase] = &[
    BinaryCase {
        case: "the same base-64 body on both sides",
        stated: "QUJD",
        supplied: "QUJD",
        expected: ALLOWED,
    },
    BinaryCase {
        case: "the same bytes, the supplied side padded",
        stated: "QQ==",
        supplied: "QQ==",
        expected: ALLOWED,
    },
    BinaryCase {
        case: "a longer body than the clause states",
        stated: "QUJD",
        supplied: "QUJDRA==",
        expected: IMPLICIT_DENY,
    },
    BinaryCase {
        case: "other bytes of the same length",
        stated: "QUJD",
        supplied: "WFla",
        expected: IMPLICIT_DENY,
    },
    BinaryCase {
        case: "a clause stating what is no base-64 encoding at all",
        stated: "not base 64!",
        supplied: "QUJD",
        expected: IMPLICIT_DENY,
    },
];

/// RULE 2: a grant guarded by the binary operator applies exactly where the two sides encode
/// the same bytes, and the statement that granted is reported as having determined it.
#[tokio::test]
async fn a_binary_clause_compares_the_bytes_each_side_encodes() {
    let router = router();
    for case in BINARY_CASES {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{ACTION}","Resource":"*","Condition":{{"BinaryEquals":{{"{BINARY_KEY}":"{}"}}}}}}]}}"#,
            case.stated
        );
        let extra = context_entry(1, BINARY_KEY, "binary", &[case.supplied]);
        let (status, body) = simulate(&router, &[&document], &[ACTION], &[], &extra).await;
        assert_eq!(
            status, 200,
            "case {}: the simulation must be answered, got {status}: {body}",
            case.case
        );
        assert_eq!(
            reported(&body),
            vec![(ACTION.to_string(), case.expected.to_string())],
            "case {}: expected {} for {:?} against {:?}, got {body}",
            case.case,
            case.expected,
            case.supplied,
            case.stated
        );
        let attributed: Vec<(String, String)> = elements(&body, "SourcePolicyId")
            .into_iter()
            .zip(elements(&body, "SourcePolicyType"))
            .collect();
        let expected_attribution: Vec<(String, String)> = if case.expected == ALLOWED {
            vec![(
                FIRST_SUPPLIED_DOCUMENT.to_string(),
                IDENTITY_POLICY.to_string(),
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            attributed, expected_attribution,
            "case {}: expected the matched statements {expected_attribution:?}, got {body}",
            case.case
        );
    }
}

/// One row of the resource-policy table: the principal its statement names, the resource it
/// scopes the grant to, and the decision the simulation must report.
struct ResourcePolicyCase {
    case: &'static str,
    /// The `Principal` element, written as the document carries it; `{caller}` stands for the
    /// ARN the request names in `CallerArn`.
    principal: &'static str,
    /// The `Resource` element, with `{object}` standing for the resource the request asks
    /// about.
    resource: &'static str,
    expected: &'static str,
}

/// Rows spanning how a resource-based grant names the caller and the resource: the caller's
/// own ARN, the whole-element wildcard, a list carrying it, another principal, and a grant
/// scoped to another resource.
const RESOURCE_POLICY_CASES: &[ResourcePolicyCase] = &[
    ResourcePolicyCase {
        case: "the caller's own ARN and the resource asked about",
        principal: r#"{"AWS":"{caller}"}"#,
        resource: "{object}",
        expected: ALLOWED,
    },
    ResourcePolicyCase {
        case: "every principal, every object of the bucket",
        principal: r#""*""#,
        resource: "arn:aws:s3:::reports-2026/*",
        expected: ALLOWED,
    },
    ResourcePolicyCase {
        case: "a list naming the caller among others",
        principal: r#"{"AWS":["{other}","{caller}"]}"#,
        resource: "{object}",
        expected: ALLOWED,
    },
    ResourcePolicyCase {
        case: "another principal than the caller",
        principal: r#"{"AWS":"{other}"}"#,
        resource: "{object}",
        expected: IMPLICIT_DENY,
    },
    ResourcePolicyCase {
        case: "the caller, scoped to another object",
        principal: r#"{"AWS":"{caller}"}"#,
        resource: "arn:aws:s3:::reports-2026/other.txt",
        expected: IMPLICIT_DENY,
    },
];

/// RULE 3: a resource-based statement about the simulated caller's call grants it, reported
/// at the action's own result and at the resource's, and attributed to the `ResourcePolicy`
/// member — while the identity-based documents the request supplies grant nothing.
#[tokio::test]
async fn a_resource_policy_grant_to_the_simulated_caller_is_matched_at_both_levels() {
    let router = router();
    let caller = caller_arn();
    let other = format!("arn:aws:iam::{}:user/other", account_id());
    for case in RESOURCE_POLICY_CASES {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{},"Action":"{ACTION}","Resource":"{}"}}]}}"#,
            case.principal
                .replace("{caller}", &caller)
                .replace("{other}", &other),
            case.resource.replace("{object}", OBJECT),
        );
        let extra = vec![
            param("ResourcePolicy", &document),
            param("CallerArn", &caller),
        ];
        let (status, body) =
            simulate(&router, &[GRANTS_NOTHING], &[ACTION], &[OBJECT], &extra).await;
        assert_eq!(
            status, 200,
            "case {}: the simulation must be answered, got {status}: {body}",
            case.case
        );
        assert_eq!(
            reported(&body),
            vec![(ACTION.to_string(), case.expected.to_string())],
            "case {}: expected the action's own result to be {}, got {body}",
            case.case,
            case.expected
        );
        assert_eq!(
            elements(&body, "EvalResourceDecision"),
            vec![case.expected.to_string()],
            "case {}: expected the resource's own result to be {}, got {body}",
            case.case,
            case.expected
        );
        // Both results report the grant, so the attribution is reported once per result.
        let attributed: Vec<(String, String)> = elements(&body, "SourcePolicyId")
            .into_iter()
            .zip(elements(&body, "SourcePolicyType"))
            .collect();
        let expected_attribution: Vec<(String, String)> = if case.expected == ALLOWED {
            vec![
                (RESOURCE_POLICY_ID.to_string(), RESOURCE_POLICY.to_string()),
                (RESOURCE_POLICY_ID.to_string(), RESOURCE_POLICY.to_string()),
            ]
        } else {
            Vec::new()
        };
        assert_eq!(
            attributed, expected_attribution,
            "case {}: expected the grant attributed to the ResourcePolicy member, got {body}",
            case.case
        );
    }
}

/// The published maximum LENGTH of a policy document, in characters: `policyDocumentType` is
/// length 1..131,072 (`smithy_query(query="shape",shape="policyDocumentType")`), and that is
/// "the maximum length of the policy document that you can pass in this operation, including
/// whitespace" (`SimulateCustomPolicyRequest$ResourcePolicy`).
const MAX_DOCUMENT_CHARACTERS: usize = 131_072;

/// `document` laid out to `characters` in all, by writing the padding as the whitespace a
/// document may carry between its values — the same document, stating the same statement.
fn laid_out_to(document: &str, characters: usize) -> String {
    let padding = characters.saturating_sub(document.chars().count());
    let (open, rest) = document.split_at(1);
    format!("{open}{}{rest}", " ".repeat(padding))
}

/// One row of the layout table: how long the document is laid out to be, and which member it
/// arrives in.
struct LayoutCase {
    case: &'static str,
    characters: usize,
    /// Whether the padded document is the resource-based one; otherwise it is the
    /// identity-based document the request supplies.
    in_resource_policy: bool,
}

/// Rows spanning the lengths a document the API admits may be laid out to — compact, longer
/// than any compact document, one character under the published maximum and exactly at it —
/// and the two members such a document arrives in.
const LAYOUT_CASES: &[LayoutCase] = &[
    LayoutCase {
        case: "a compact identity document",
        characters: 0,
        in_resource_policy: false,
    },
    LayoutCase {
        case: "an identity document laid out to 100,000 characters",
        characters: 100_000,
        in_resource_policy: false,
    },
    LayoutCase {
        case: "an identity document laid out to the published maximum",
        characters: MAX_DOCUMENT_CHARACTERS,
        in_resource_policy: false,
    },
    LayoutCase {
        case: "a resource policy laid out to one character under the maximum",
        characters: MAX_DOCUMENT_CHARACTERS - 1,
        in_resource_policy: true,
    },
    LayoutCase {
        case: "a resource policy laid out to the published maximum",
        characters: MAX_DOCUMENT_CHARACTERS,
        in_resource_policy: true,
    },
];

/// RULE 4: a document the API ADMITS is decided, however it is laid out — a grant written in a
/// document carrying whitespace up to the published maximum length still grants, and the
/// statement that granted is still located in the text it was read from.
#[tokio::test]
async fn a_document_laid_out_to_the_published_maximum_length_is_still_decided() {
    let router = router();
    let caller = caller_arn();
    let grant = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{caller}"}},"Action":"{ACTION}","Resource":"{OBJECT}"}}]}}"#
    );
    let identity_grant = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{ACTION}","Resource":"{OBJECT}"}}]}}"#
    );
    for case in LAYOUT_CASES {
        let (documents, extra, attributed_to) = if case.in_resource_policy {
            (
                vec![GRANTS_NOTHING.to_string()],
                vec![
                    param("ResourcePolicy", &laid_out_to(&grant, case.characters)),
                    param("CallerArn", &caller),
                ],
                (RESOURCE_POLICY_ID.to_string(), RESOURCE_POLICY.to_string()),
            )
        } else {
            (
                vec![laid_out_to(&identity_grant, case.characters)],
                Vec::new(),
                (
                    FIRST_SUPPLIED_DOCUMENT.to_string(),
                    IDENTITY_POLICY.to_string(),
                ),
            )
        };
        let borrowed: Vec<&str> = documents.iter().map(String::as_str).collect();
        let (status, body) = simulate(&router, &borrowed, &[ACTION], &[OBJECT], &extra).await;
        assert_eq!(
            status, 200,
            "case {}: a document of {} characters must be simulated, got {status}: {body}",
            case.case, case.characters
        );
        assert_eq!(
            reported(&body),
            vec![(ACTION.to_string(), ALLOWED.to_string())],
            "case {}: a grant in a document of {} characters must still grant, got {body}",
            case.case,
            case.characters
        );
        assert_eq!(
            elements(&body, "EvalResourceDecision"),
            vec![ALLOWED.to_string()],
            "case {}: the resource's own result must be {ALLOWED}, got {body}",
            case.case
        );
        let reported_sources: Vec<(String, String)> = elements(&body, "SourcePolicyId")
            .into_iter()
            .zip(elements(&body, "SourcePolicyType"))
            .collect();
        assert_eq!(
            reported_sources,
            vec![attributed_to.clone(), attributed_to],
            "case {}: expected the grant attributed to the member it arrived in, got {body}",
            case.case
        );
        // The statement is located in the text it was read from however long that text is.
        assert_eq!(
            body.matches("<StartPosition>").count(),
            reported_sources.len(),
            "case {}: every matched statement must carry a StartPosition, got {body}",
            case.case
        );
        assert_eq!(
            body.matches("<EndPosition>").count(),
            reported_sources.len(),
            "case {}: every matched statement must carry an EndPosition, got {body}",
            case.case
        );
    }
}
