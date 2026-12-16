// SPDX-License-Identifier: CC0-1.0

//! What Personalize SAYS when a value does not satisfy the expression its member is
//! modelled with.
//!
//! The refusal is the constraint envelope every AWS service states such a request in —
//! `N validation error(s) detected: ` over one clause per broken constraint — and the
//! expression arm of that sentence has two properties this suite pins, neither of them a
//! property of one member or one operation:
//!
//! * the clause names the INPUT POSITION and the EXPRESSION alone: no `'<submitted>'`
//!   clause sits between `Value` and `at`, so nothing of the value the caller sent is
//!   reflected back into the sentence;
//! * the expression is quoted as the service PUBLISHES it: the `^`…`$` pair a model writes
//!   around a whole-value match is how Smithy turns a find into a full match, so it is not
//!   part of the expression the message quotes — while an expression the model anchors at
//!   one end only has no such pair to drop and is quoted as written.
//!
//! The rows span what the rule generalises over — the operation, the member and its depth
//! in the request, the kind of expression (an ARN of this service, an ARN of another
//! service, a name, a dataset type, a page token), the shape of the rejected value, how
//! many anchors the model wrote, and how many clauses the one message states — so the
//! recorded case (a foreign-service ARN handed to `ListTagsForResource`) is one row among
//! them. Each expression a row states is written out here from the model rather than read
//! out of the handler, so a test asserting the emulator's own constant cannot pass itself.

use serde_json::{json, Value};

use crate::dataset_group_lifecycle::{
    create_active_group, error_code, error_message, Emulator, ACCOUNT, REGION,
};

/// The status AWS answers an input-constraint refusal with.
const REFUSED_STATUS: u16 = 400;

/// The error code it carries (`__type` on this service's awsJson1_1 envelope).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression `com.amazonaws.personalize#Arn` admits, as the message quotes it.
///
/// Source: `smithy_query(query="shape", shape="Arn")` — `@pattern
/// "^arn:([a-z\\d-]+):personalize:.*:.*:.+$"`, `@length` 0..256. Written here without the
/// whole-value pair, which is the rendering under test.
const ARN_EXPRESSION: &str = r"arn:([a-z\d-]+):personalize:.*:.*:.+";

/// The same for `com.amazonaws.personalize#Name` (`smithy_query(query="shape",
/// shape="Name")`: `@pattern "^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$"`, `@length` 1..63).
const NAME_EXPRESSION: &str = r"[a-zA-Z0-9][a-zA-Z0-9\-_]*";

/// The same for `com.amazonaws.personalize#RoleArn` (`smithy_query(query="shape",
/// shape="RoleArn")`: `@pattern
/// "^arn:([a-z\\d-]+):iam::\\d{12}:role/?[a-zA-Z_0-9+=,.@\\-_/]+$"`).
const ROLE_ARN_EXPRESSION: &str = r"arn:([a-z\d-]+):iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+";

/// The same for `com.amazonaws.personalize#DatasetType` (`smithy_query(query="shape",
/// shape="DatasetType")`: `@pattern "^[A-Za-z_]+$"`).
const DATASET_TYPE_EXPRESSION: &str = r"[A-Za-z_]+";

/// The same for `com.amazonaws.personalize#NextToken` (`smithy_query(query="shape",
/// shape="NextToken")`: `@pattern "^\\p{ASCII}{0,1500}$"`, `@length` 0..1500).
const NEXT_TOKEN_EXPRESSION: &str = r"\p{ASCII}{0,1500}";

/// `com.amazonaws.personalize#KmsKeyArn` is the one expression of this model anchored at
/// its START only (`smithy_query(query="shape", shape="KmsKeyArn")`: `@pattern
/// "^arn:aws.*:kms:.*:[0-9]{12}:key/"`): there is no pair wrapping a whole-value match, so
/// the message quotes the expression exactly as the model writes it, leading `^` included.
const KMS_KEY_ARN_EXPRESSION: &str = "^arn:aws.*:kms:.*:[0-9]{12}:key/";

/// One row: a request carrying exactly one value its member's expression does not admit.
struct PatternRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The member path the clause names, as the API spells it.
    member: &'static str,
    /// The expression the clause quotes.
    expression: &'static str,
    /// The bytes the request carried at that member, which the sentence may not echo.
    rejected: String,
}

/// A well-formed ARN of THIS service, which the `Arn` expression admits — used for the
/// members of a row that are not the one under test, so each row breaks one constraint.
fn personalize_arn(kind: &str, name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{kind}/{name}")
}

/// The sentence AWS states for `count` constraint violations.
fn envelope(count: usize, clauses: &[String]) -> String {
    let word = if count == 1 { "error" } else { "errors" };
    format!(
        "{count} validation {word} detected: {}",
        clauses.join("; ")
    )
}

/// The clause for one expression violation: the input position and the expression, and no
/// value at all.
fn pattern_clause(member: &str, expression: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {expression}"
    )
}

fn rows() -> Vec<PatternRow> {
    let group_arn = personalize_arn("dataset-group", "pattern-rule-group");
    let schema_arn = personalize_arn("schema", "pattern-rule-schema");
    vec![
        // The recorded case: an ARN of ANOTHER service handed to the tag lookup.
        PatternRow {
            case: "a tag lookup of an Amazon S3 ARN",
            operation: "ListTagsForResource",
            body: json!({"resourceArn": "arn:aws:s3:::pattern-rule-tagged"}),
            member: "resourceArn",
            expression: ARN_EXPRESSION,
            rejected: "arn:aws:s3:::pattern-rule-tagged".to_string(),
        },
        // The same expression on another operation and member, broken another way: a
        // value that is no ARN at all.
        PatternRow {
            case: "a dataset-group read of a value that is no ARN",
            operation: "DescribeDatasetGroup",
            body: json!({"datasetGroupArn": "pattern-rule-not-an-arn"}),
            member: "datasetGroupArn",
            expression: ARN_EXPRESSION,
            rejected: "pattern-rule-not-an-arn".to_string(),
        },
        // A NAME, which admits a different character class and only at its first position.
        PatternRow {
            case: "a dataset group named with a leading separator",
            operation: "CreateDatasetGroup",
            body: json!({"name": "-pattern-rule-group"}),
            member: "name",
            expression: NAME_EXPRESSION,
            rejected: "-pattern-rule-group".to_string(),
        },
        // An ARN of a DIFFERENT service than this one: IAM, whose expression names a role.
        PatternRow {
            case: "a dataset group handed an IAM user ARN where a role is modelled",
            operation: "CreateDatasetGroup",
            body: json!({
                "name": "pattern-rule-role",
                "roleArn": format!("arn:aws:iam::{ACCOUNT}:user/pattern-rule-user"),
            }),
            member: "roleArn",
            expression: ROLE_ARN_EXPRESSION,
            rejected: format!("arn:aws:iam::{ACCOUNT}:user/pattern-rule-user"),
        },
        // The one expression anchored at its start alone: nothing is dropped from it.
        PatternRow {
            case: "a dataset group handed a bucket ARN where a key is modelled",
            operation: "CreateDatasetGroup",
            body: json!({
                "name": "pattern-rule-kms",
                "kmsKeyArn": "arn:aws:s3:::pattern-rule-key",
            }),
            member: "kmsKeyArn",
            expression: KMS_KEY_ARN_EXPRESSION,
            rejected: "arn:aws:s3:::pattern-rule-key".to_string(),
        },
        // A non-ARN, non-name expression, in a request whose other members are admitted.
        PatternRow {
            case: "a dataset type carrying a digit",
            operation: "CreateDataset",
            body: json!({
                "datasetGroupArn": group_arn,
                "datasetType": "Interactions2",
                "name": "pattern-rule-dataset",
                "schemaArn": schema_arn,
            }),
            member: "datasetType",
            expression: DATASET_TYPE_EXPRESSION,
            rejected: "Interactions2".to_string(),
        },
        // A page token, whose expression constrains the character SET of the whole value.
        PatternRow {
            case: "a page token carrying a non-ASCII character",
            operation: "ListDatasetGroups",
            body: json!({"nextToken": "pattern-rüle-token"}),
            member: "nextToken",
            expression: NEXT_TOKEN_EXPRESSION,
            rejected: "pattern-rüle-token".to_string(),
        },
    ]
}

#[tokio::test]
async fn an_expression_refusal_names_the_member_and_the_published_expression_only() {
    let emulator = Emulator::new();

    for row in rows() {
        let PatternRow {
            case,
            operation,
            body,
            member,
            expression,
            rejected,
        } = row;
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected {operation} to answer HTTP {REFUSED_STATUS}, got {status} \
             {answered:?}"
        );
        assert!(
            error_code(&answered).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {operation} to answer {VALIDATION_EXCEPTION}, got {answered:?}"
        );
        let message = error_message(&answered);
        let expected = envelope(1, &[pattern_clause(member, expression)]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&rejected),
            "case {case:?}: expected the sentence to echo nothing of {rejected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_request_breaking_two_expressions_states_both_clauses_and_counts_them() {
    let emulator = Emulator::new();

    // Two members of ONE request, each outside its own expression: the envelope counts the
    // clauses it carries, and each of them withholds its value exactly as a lone clause
    // does.
    let case = "a dataset create whose name and type are both outside their expressions";
    let (status, answered) = emulator
        .call(
            "CreateDataset",
            json!({
                "datasetGroupArn": personalize_arn("dataset-group", "pattern-rule-pair"),
                "datasetType": "Interactions-2",
                "name": "_pattern-rule-pair",
                "schemaArn": personalize_arn("schema", "pattern-rule-pair"),
            }),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    let message = error_message(&answered);
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected two counted clauses, got {message:?}"
    );
    for clause in [
        pattern_clause("datasetType", DATASET_TYPE_EXPRESSION),
        pattern_clause("name", NAME_EXPRESSION),
    ] {
        assert!(
            message.contains(&clause),
            "case {case:?}: expected the sentence to state {clause:?}, got {message:?}"
        );
    }
    for rejected in ["Interactions-2", "_pattern-rule-pair"] {
        assert!(
            !message.contains(rejected),
            "case {case:?}: expected the sentence to echo nothing of {rejected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_value_the_expression_admits_is_not_refused_by_it() {
    let emulator = Emulator::new();

    // The rendering above changes how a refusal READS; the check itself still runs the
    // model's expression as written, so an ARN this service minted is admitted and its
    // tags are served, while the foreign-service ARN of the same request shape is not.
    let case = "a tag lookup of an ARN this service minted";
    let arn = create_active_group(&emulator, "pattern-rule-admitted", case).await;
    let (status, answered) = emulator
        .call("ListTagsForResource", json!({"resourceArn": arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {status} {answered:?}"
    );
    assert!(
        !error_message(&answered).contains("failed to satisfy constraint"),
        "case {case:?}: expected no constraint clause, got {answered:?}"
    );
}
