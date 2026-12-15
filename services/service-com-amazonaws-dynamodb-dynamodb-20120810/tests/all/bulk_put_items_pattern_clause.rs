// SPDX-License-Identifier: CC0-1.0

//! WHICH EXPRESSION a `@pattern` refusal quotes, read back member by member.
//!
//! RULE under test: a refusal that states a member's `@pattern` quotes the expression the
//! service PUBLISHES for that member — for the S3 location members and the idempotency-token
//! member, the model's own expression VERBATIM, anchors included, and for the table-naming and
//! pagination-cursor members the same expression with the `^` / `$` the model spells it with
//! removed. Everything else about such a clause is the request validator's: the lowerCamel
//! member path, the rejected value echoed as the request sent it, and the
//! `<N> validation error(s) detected: ` envelope that counts it.
//!
//! The rows span what the rule generalises over: WHICH member carries the pattern (the source
//! bucket, the source bucket's owner, the destination bucket one level down a second
//! structure, the client token, the page cursor), WHICH WAY the value falls outside the
//! expression (empty, too short for the expression's own floor, a character the class does not
//! admit, a character the negated class excludes, the wrong length for a fixed-width class),
//! and WHERE in the input the member stands (at the top of it and nested inside a structure).
//! The two groups are read back SIDE BY SIDE, so neither published expression can drift into
//! the other.
//!
//! Every expression below is quoted from the model
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#S3Bucket")`,
//! `#S3BucketOwner`, `#ClientToken`, `#BulkOperationNextToken`), which is the contract a
//! client compiles the reported expression against.
//!
//! Amazon S3 is mounted beside DynamoDB, exactly as `core/router` assembles them, so the
//! positive control's source is a real staged object.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, create_bucket, emulator_with_s3, error_type, message, ok, put_object,
    validation_envelope,
};
use crate::table_items::create_active_table;

/// The bucket the positive control's source object is staged in, and the table it writes
/// into.
const BUCKET: &str = "bulk-put-pattern-clause";
const TABLE: &str = "BulkPutPatternClause";

/// The `__type` the service framework names a refusal of a request's own contents by.
const VALIDATION_TYPE: &str = "com.amazon.coral.validate#ValidationException";

/// The expression `S3Bucket` declares, as the model spells it.
const S3_BUCKET_PATTERN: &str = r"^[a-z0-9A-Z]+[\.\-\w]*[a-z0-9A-Z]+$";

/// The expression `S3BucketOwner` declares, as the model spells it.
const S3_BUCKET_OWNER_PATTERN: &str = "^[0-9]{12}$";

/// The expression `ClientToken` declares, as the model spells it.
const CLIENT_TOKEN_PATTERN: &str = r"^[^\$]+$";

/// The expression `BulkOperationNextToken` declares, WITHOUT the anchoring this service
/// publishes that member's expression without.
const NEXT_TOKEN_PUBLISHED: &str = "([0-9a-f]{16})+";

/// One `StartBulkPutItems` body, every required member stated
/// (`smithy_query(query="closure", operation="StartBulkPutItems")` gives `TableName`,
/// `InputS3Configuration` and `OutputS3Configuration` as `@required`), with `overrides`
/// applied on top of it: each row changes exactly the member it is about, so the clause the
/// refusal states is that member's.
fn start_body(overrides: &[(&str, Value)]) -> Value {
    let mut body = json!({
        "TableName": TABLE,
        "InputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": "source/",
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": "outcomes/",
            "OutputType": ["ERROR"],
        },
    });
    for (path, value) in overrides {
        match path.split_once('.') {
            Some((structure, member)) => body[structure][member] = value.clone(),
            None => body[*path] = value.clone(),
        }
    }
    body
}

/// The emulator with Amazon S3 beside it, the bucket created, the table `ACTIVE` and one item
/// staged under the source prefix.
async fn seeded() -> MultiServiceRouter {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    put_object(
        &router,
        BUCKET,
        "source/items.json",
        format!("{}\n", json!({"Item": {"pk": {"S": "one"}}})).into_bytes(),
    )
    .await;
    router
}

/// Call `operation` with `body` and read back the whole refusal it answered.
async fn refusal(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answered) = call(router, operation, body).await;
    assert_eq!(
        (status, error_type(&answered)),
        (400, VALIDATION_TYPE.to_string()),
        "case {case:?}: expected 400 {VALIDATION_TYPE}, got {status} with {answered}"
    );
    message(&answered)
}

#[tokio::test]
async fn a_pattern_refusal_quotes_the_expression_the_member_publishes() {
    let router = seeded().await;

    // Each row: the case, the member the request breaks (as the request spells its path), the
    // value it carries, the path the refusal names the member by, and the expression the
    // refusal quotes.
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a source bucket stating nothing",
            "InputS3Configuration.S3Bucket",
            json!(""),
            "inputS3Configuration.s3Bucket",
            S3_BUCKET_PATTERN,
        ),
        (
            "a source bucket shorter than the expression's own floor",
            "InputS3Configuration.S3Bucket",
            json!("a"),
            "inputS3Configuration.s3Bucket",
            S3_BUCKET_PATTERN,
        ),
        (
            "a source bucket holding a character the class does not admit",
            "InputS3Configuration.S3Bucket",
            json!("bucket!"),
            "inputS3Configuration.s3Bucket",
            S3_BUCKET_PATTERN,
        ),
        (
            "a source bucket that does not end in the class",
            "InputS3Configuration.S3Bucket",
            json!("bucket-"),
            "inputS3Configuration.s3Bucket",
            S3_BUCKET_PATTERN,
        ),
        (
            "a DESTINATION bucket, the same member one structure over",
            "OutputS3Configuration.S3Bucket",
            json!("-outcomes"),
            "outputS3Configuration.s3Bucket",
            S3_BUCKET_PATTERN,
        ),
        (
            "an owner that is not twelve digits",
            "InputS3Configuration.S3BucketOwner",
            json!("12345"),
            "inputS3Configuration.s3BucketOwner",
            S3_BUCKET_OWNER_PATTERN,
        ),
        (
            "an owner that is not digits at all",
            "InputS3Configuration.S3BucketOwner",
            json!("owner-account"),
            "inputS3Configuration.s3BucketOwner",
            S3_BUCKET_OWNER_PATTERN,
        ),
        (
            "a client token holding the one character its class excludes",
            "ClientToken",
            json!("to$ken"),
            "clientToken",
            CLIENT_TOKEN_PATTERN,
        ),
        (
            "a client token stating nothing",
            "ClientToken",
            json!(""),
            "clientToken",
            CLIENT_TOKEN_PATTERN,
        ),
    ];

    for (case, member, value, path, expression) in rows {
        let stated = refusal(
            &router,
            case,
            "StartBulkPutItems",
            start_body(&[(member, value.clone())]),
        )
        .await;
        let echoed = value.as_str().unwrap_or_default();
        let expected = validation_envelope(&[format!(
            "Value '{echoed}' at '{path}' failed to satisfy constraint: Member must satisfy \
             regular expression pattern: {expression}"
        )]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_cursor_member_publishes_its_expression_without_the_anchoring() {
    let router = seeded().await;

    // The OTHER half of the rule, read back beside the rows above: the page cursor's
    // expression is published without the anchors the model spells it with, so the two
    // groups cannot drift into one.
    for (case, cursor) in [
        ("a value that is not hex at all", "not-a-cursor"),
        ("hex in the other case", "ABCDEF0123456789"),
        ("a part-filled second group", "0011223344556677aabb"),
    ] {
        let stated = refusal(
            &router,
            case,
            "ListBulkOperations",
            json!({"NextToken": cursor}),
        )
        .await;
        let expected = validation_envelope(&[format!(
            "Value '{cursor}' at 'nextToken' failed to satisfy constraint: Member must satisfy \
             regular expression pattern: {NEXT_TOKEN_PUBLISHED}"
        )]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("pattern: ^"),
            "case {case:?}: this member's published expression carries no anchoring, got \
             {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_request_inside_every_pattern_is_served() {
    let router = seeded().await;

    // The positive control for both suites above: a request whose every patterned member is
    // inside its expression — the source bucket, its owner (the canonical emulator account,
    // twelve digits) and a token holding no excluded character — starts the operation rather
    // than being refused, so the rows above are about the values and not about the members
    // being unusable.
    let answered = ok(
        &router,
        "StartBulkPutItems",
        start_body(&[
            ("ClientToken", json!("bulk-put-pattern-clause-token")),
            (
                "InputS3Configuration.S3BucketOwner",
                json!(engine::emulator_account_id()),
            ),
        ]),
    )
    .await;
    assert!(
        answered["BulkOperationDescription"]["BulkOperationArn"].is_string(),
        "a request inside every expression starts the operation, got {answered}"
    );
}
