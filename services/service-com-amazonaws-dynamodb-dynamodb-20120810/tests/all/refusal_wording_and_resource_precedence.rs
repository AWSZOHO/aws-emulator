// SPDX-License-Identifier: CC0-1.0

//! WHAT each operation states about a member it turns down, and WHEN the resource a request
//! addresses is looked up.
//!
//! THE RULES pinned here, each asserted over a SET of inputs rather than over one recorded
//! value:
//!
//! 1. The table-naming member is the whole SELECTOR a request addresses a table by, and on the
//!    operations that read that selector through this service's own check a value OUTSIDE the
//!    bound the member declares (`smithy_query(query="shape",
//!    shape="com.amazonaws.dynamodb#TableArn")` gives `@length` 1..1024) names no table: the
//!    refusal is that check's — the member as the model spells it on the WIRE, the bound it
//!    broke, and NOTHING of the value echoed — stated alone. The keyed READ answers both ends
//!    of the bound that way, while the control-plane readers answer a value past the maximum
//!    with the validating walk's own clause, which quotes the submitted value at the lowerCamel
//!    path; the two are read back side by side here.
//! 2. A member whose value this service resolves as a TABLE's ARN carries no ARN to resolve
//!    when it carries no characters at all, which is the one value the `@length` minimum that
//!    member declares turns down — so that minimum answers for it, as the walk's clause, while
//!    every value the member CAN carry earns the resolution's own sentence.
//! 3. The VECTOR search's refusals are not aggregated: a refusal about one of its members is
//!    the constraint sentence BARE, with no `<N> validation error(s) detected: ` count in front
//!    of it, while the reads that carry the same member under the same trait count theirs.
//! 4. A refusal that counts SEVERAL clauses states them in the order the service validated the
//!    input's members, and a table declaration's KEY SCHEMA is stated before the ATTRIBUTE
//!    DEFINITIONS it draws its types from — wherever that declaration stands, in a table
//!    CREATE's own input or nested in the parameters an IMPORT declares its table with.
//! 5. The resource a request addresses outranks whatever a call made ON it would have
//!    answered: an auto scaling update that names a role of a customer's own is answered the
//!    missing global table when the name addresses none, and the role-pass refusal only once
//!    the replication group is there.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, call_in, describe_when_active, emulator, error_code, message, ok, ok_in, table_when,
    REGION,
};

/// The longest value a table-naming member admits: the `@length` maximum of the shape it
/// targets (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableArn")`).
const MEMBER_CEILING: usize = 1024;

/// The table the rows that need one address.
const TABLE: &str = "RefusalWording";

/// The head of a message, so no assertion prints a kilobyte of name.
fn head_of(text: &str) -> String {
    let head: String = text.chars().take(200).collect();
    if head.len() < text.len() {
        format!("{head}… [{} characters]", text.chars().count())
    } else {
        head
    }
}

/// Call `operation` in [`REGION`], require HTTP 400, and answer its class and message.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> (String, String) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?} ({operation}): expected HTTP 400, got {status} with {head:?}",
        head = head_of(&body.to_string())
    );
    (error_code(&body), message(&body))
}

/// The table the rows address, ready to serve.
async fn table(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "the addressed table", TABLE).await;
}

// ===========================================================================
// 1. The selector's own bound, on both ends
// ===========================================================================

/// One request of `operation` whose table-naming member carries `value` and whose every other
/// member is one this endpoint serves.
fn addressing(operation: &str, value: &str) -> Value {
    match operation {
        "GetItem" => json!({"TableName": value, "Key": {"pk": {"S": "one"}}}),
        "DeleteItem" => json!({"TableName": value, "Key": {"pk": {"S": "one"}}}),
        "PutItem" => json!({"TableName": value, "Item": {"pk": {"S": "one"}}}),
        "Scan" => json!({"TableName": value}),
        "DescribeTable" | "DeleteTable" => json!({"TableName": value}),
        other => panic!("case {other}: this suite builds no request for that operation"),
    }
}

/// The clause this service's own check of the selector states: the member as the model spells
/// it on the wire, the bound, and nothing of the value.
fn selector_clause(requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at 'TableName' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The clause the validating walk states about the same member: the lowerCamel path with the
/// submitted value quoted.
fn walked_clause(value: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'tableName' failed to satisfy \
         constraint: {requirement}"
    )
}

#[tokio::test]
async fn the_selector_check_answers_both_ends_of_the_members_declared_bound() {
    let router = emulator();
    table(&router).await;

    // The values outside the bound the member declares, at both ends and in both spellings a
    // caller may send: a bare NAME past the maximum, a table ARN past it, and the one value
    // below the minimum.
    let arn_prefix = state::table_arn(REGION, "");
    let past_the_max: Vec<(String, String)> = vec![
        (
            "a name one character past the maximum".to_string(),
            "q".repeat(MEMBER_CEILING + 1),
        ),
        (
            "a name far past the maximum".to_string(),
            "q".repeat(MEMBER_CEILING * 2),
        ),
        (
            "an ARN one character past the maximum".to_string(),
            format!(
                "{arn_prefix}{}",
                "t".repeat(MEMBER_CEILING + 1 - arn_prefix.chars().count())
            ),
        ),
    ];
    let max_requirement = format!("Member must have length less than or equal to {MEMBER_CEILING}");

    // The keyed READ answers the maximum with the selector check: the member's wire spelling,
    // nothing echoed, and no other member's clause beside it.
    for (case, value) in &past_the_max {
        let (code, stated) = refusal(&router, case, "GetItem", addressing("GetItem", value)).await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            ("ValidationException", selector_clause(&max_requirement).as_str()),
            "case {case:?} (GetItem): expected the selector check's own clause, got {code} with \
             {head:?}",
            head = head_of(&stated)
        );
    }

    // The control-plane readers answer the same value with the walk's own clause, which quotes
    // the submitted value at the path that walk reports.
    for (case, value) in &past_the_max {
        for operation in ["DescribeTable", "DeleteTable"] {
            let (code, stated) =
                refusal(&router, case, operation, addressing(operation, value)).await;
            assert_eq!(
                (code.as_str(), head_of(&stated)),
                (
                    "ValidationException",
                    head_of(&walked_clause(value, &max_requirement))
                ),
                "case {case:?} ({operation}): expected the walk's own clause, got {code} with \
                 {head:?}",
                head = head_of(&stated)
            );
        }
    }

    // The FLOOR of the same bound is the selector check's on every operation of the group,
    // which is what makes the difference above about the end of the bound and not about the
    // check: the one value below the minimum is the name of no characters.
    let min_requirement = "Member must have length greater than or equal to 1";
    for operation in ["GetItem", "DeleteItem", "PutItem", "Scan"] {
        let (code, stated) = refusal(
            &router,
            "a name of no characters",
            operation,
            addressing(operation, ""),
        )
        .await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            (
                "ValidationException",
                selector_clause(min_requirement).as_str()
            ),
            "case \"a name of no characters\" ({operation}): expected the selector check's own \
             clause, got {code} with {head:?}",
            head = head_of(&stated)
        );
    }

    // A value the member ADMITS is held to the form a table name takes instead, whose clauses
    // quote the submitted name — so the clauses above are the member's bound and not a form
    // rule.
    let name_at_the_member_bound = "z".repeat(MEMBER_CEILING - 1);
    let (code, stated) = refusal(
        &router,
        "a name inside the member's bound and past the form's",
        "GetItem",
        addressing("GetItem", &name_at_the_member_bound),
    )
    .await;
    assert_eq!(
        (code.as_str(), head_of(&stated)),
        (
            "ValidationException",
            head_of(&walked_clause(
                &name_at_the_member_bound,
                "Member must have length less than or equal to 255"
            ))
        ),
        "case \"a name inside the member's bound\": expected the table-name form's clause, got \
         {code} with {head:?}",
        head = head_of(&stated)
    );
}

// ===========================================================================
// 2. The table-ARN member of no characters: the operation decides which answers
// ===========================================================================

/// The operations whose member takes a TABLE's ARN and nothing else.
const TABLE_ARN_ADDRESSED: &[&str] = &["ExportTableToPointInTime", "ListExports", "ListImports"];

/// The operations of that set which hold a value of NO CHARACTERS to the `@length` minimum
/// the model declares on the member, stating the validating walk's own clause about it; the
/// rest answer their ARN resolution's own sentence for it, as they do for every other value
/// that is no table ARN.
const TABLE_ARN_FLOOR_ADDRESSED: &[&str] = &["ListExports", "ListImports"];

/// One request of `operation` carrying `value` for that member.
fn arn_addressing(operation: &str, value: &str) -> Value {
    match operation {
        "ExportTableToPointInTime" => {
            json!({"TableArn": value, "S3Bucket": "refusal-wording", "ClientToken": "arn-floor"})
        }
        "ListExports" | "ListImports" => json!({"TableArn": value}),
        other => panic!("case {other}: this suite builds no request for that operation"),
    }
}

#[tokio::test]
async fn a_table_arn_member_of_no_characters_is_refused_as_its_operation_states_it() {
    let router = emulator();

    let floor = "1 validation error detected: Value '' at 'tableArn' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1";
    let resolution = "Invalid TableArn: Invalid Table ARN";
    for operation in TABLE_ARN_ADDRESSED {
        // The two listings over a table's tasks state the declared minimum's clause; the
        // export states the sentence its own ARN resolution words, for the empty value as for
        // any other that is no table ARN.
        let expected = match TABLE_ARN_FLOOR_ADDRESSED.contains(operation) {
            true => floor,
            false => resolution,
        };
        let (code, stated) = refusal(
            &router,
            "a table ARN of no characters",
            operation,
            arn_addressing(operation, ""),
        )
        .await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            ("ValidationException", expected),
            "case \"a table ARN of no characters\" ({operation}): expected {expected:?}, got \
             {code} with {stated:?}"
        );
    }

    // Every value the member CAN carry is resolved as an ARN, and the refusal is that
    // resolution's own sentence — at every length, on every one of these operations, so what
    // the clause above is about is the one value the member cannot carry.
    for (case, value) in [
        ("one character", "z".to_string()),
        ("a short value", "z".repeat(40)),
        ("a value at the member's maximum", "z".repeat(MEMBER_CEILING)),
        (
            "a value past the member's maximum",
            "z".repeat(MEMBER_CEILING + 1),
        ),
    ] {
        for operation in TABLE_ARN_ADDRESSED {
            let (code, stated) = refusal(&router, case, operation, arn_addressing(operation, &value))
                .await;
            assert_eq!(
                (code.as_str(), stated.as_str()),
                ("ValidationException", resolution),
                "case {case:?} ({operation}): expected the ARN resolution's own sentence, got \
                 {code} with {head:?}",
                head = head_of(&stated)
            );
        }
    }
}

// ===========================================================================
// 3. The vector search states the clause about the index it addresses bare
// ===========================================================================

/// The published `@length` maximum of the vector a search is run with
/// (`smithy_query(query="operation", operation="SearchVectors")` gives `SearchVector` a
/// `@length` 1..4096).
const SEARCH_VECTOR_CEILING: usize = 4096;

#[tokio::test]
async fn the_vector_searchs_refusals_carry_the_envelope_except_about_the_index_it_addresses() {
    let router = emulator();
    table(&router).await;

    // Rows differ in the MEMBER and in the constraint it breaks: the clause about the member
    // this surface ADDRESSES its index by is stated bare, whichever constraint of it was
    // broken — its pattern and its length floor — while the constraints the model declares on
    // the search's own parameters are counted in the envelope like every other declared bound
    // of this service.
    let bare: Vec<(&str, Value, String)> = vec![
        (
            "an index name outside the declared pattern",
            json!({"TableName": TABLE, "IndexName": "vec.idx_1+a",
                   "SearchVector": [{"N": "0.5"}], "TopK": 1}),
            "Value 'vec.idx_1+a' at 'indexName' failed to satisfy constraint: Member must \
             satisfy regular expression pattern: [a-zA-Z0-9_.-]+"
                .to_string(),
        ),
        (
            "an index name below the declared minimum",
            json!({"TableName": TABLE, "IndexName": "ab",
                   "SearchVector": [{"N": "0.5"}], "TopK": 1}),
            // This surface states its members by their WIRE spelling with nothing echoed; a
            // violated `@pattern` is the one class stated in the validator's own form, which
            // is why the row above quotes its value and this one does not.
            "Value at 'IndexName' failed to satisfy constraint: Member must have length \
             greater than or equal to 3"
                .to_string(),
        ),
    ];
    for (case, request, clause) in bare {
        let (code, stated) = refusal(&router, case, "SearchVectors", request).await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            ("ValidationException", clause.as_str()),
            "case {case:?}: expected the clause bare, got {code} with {stated:?}"
        );
        assert!(
            !stated.contains("validation error"),
            "case {case:?}: expected no counting envelope, got {stated:?}"
        );
    }

    // The search's OWN parameters: the number of neighbours asked for, below its declared
    // `@range`, and the vector itself past its declared `@length` — each counted.
    let counted: Vec<(&str, Value, String)> = vec![
        (
            "a page size below the declared minimum",
            json!({"TableName": TABLE, "IndexName": "by-vector",
                   "SearchVector": [{"N": "0.5"}], "TopK": 0}),
            "Value at 'TopK' failed to satisfy constraint: Member must have value greater than \
             or equal to 1"
                .to_string(),
        ),
        (
            "a search vector past the declared maximum",
            json!({"TableName": TABLE, "IndexName": "by-vector",
                   "SearchVector": vec![json!({"N": "0.5"}); SEARCH_VECTOR_CEILING + 1],
                   "TopK": 1}),
            format!(
                "Value at 'SearchVector' failed to satisfy constraint: Member must have \
                 length less than or equal to {SEARCH_VECTOR_CEILING}"
            ),
        ),
    ];
    for (case, request, clause) in counted {
        let (code, stated) = refusal(&router, case, "SearchVectors", request).await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            (
                "ValidationException",
                format!("1 validation error detected: {clause}").as_str()
            ),
            "case {case:?}: expected the counting envelope, got {code} with {stated:?}"
        );
    }

    // The reads that carry the same member under the same trait COUNT their clause, which is
    // what makes the rule above the vector surface's own.
    for (operation, request) in [
        (
            "Query",
            json!({"TableName": TABLE, "IndexName": "vec.idx_1+a",
                   "KeyConditionExpression": "pk = :pk",
                   "ExpressionAttributeValues": {":pk": {"S": "one"}}}),
        ),
        ("Scan", json!({"TableName": TABLE, "IndexName": "vec.idx_1+a"})),
    ] {
        let (code, stated) = refusal(
            &router,
            "an index name outside the declared pattern",
            operation,
            request,
        )
        .await;
        assert_eq!(
            (code.as_str(), stated.as_str()),
            (
                "ValidationException",
                "1 validation error detected: Value 'vec.idx_1+a' at 'indexName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9_.-]+"
            ),
            "case \"an index name outside the declared pattern\" ({operation}): expected the \
             counting envelope, got {code} with {stated:?}"
        );
    }
}

// ===========================================================================
// 4. Which of a declaration's two attribute-name lists is stated first
// ===========================================================================

/// A name one character past the 255 an attribute name of a key schema or a definition may
/// carry, spelled with `filler` so the two clauses of one refusal are told apart.
fn over_long_attribute(filler: char) -> String {
    std::iter::repeat_n(filler, 256).collect()
}

#[tokio::test]
async fn each_declaration_states_its_two_attribute_name_lists_in_its_own_order() {
    let router = emulator();

    // Both lists carry an attribute name past the bound, so one refusal counts two clauses —
    // and the rows drive the same declaration where a table CREATE carries it and where an
    // IMPORT carries it nested in the parameters it declares its table with, plus the import
    // whose over-long name sits in a secondary INDEX's own key schema.
    let schema_name = over_long_attribute('k');
    let definition_name = over_long_attribute('d');
    // Each row: the case, the operation, the request, and the two member paths in the ORDER
    // that operation states them in.
    let rows: Vec<(&str, &str, Value, String, String)> = vec![
        (
            // The create states the SCHEMA's clause first, though the model declares the
            // definitions before it.
            "a table create",
            "CreateTable",
            json!({
                "TableName": "DeclarationOrder",
                "KeySchema": [{"AttributeName": schema_name, "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": definition_name,
                                          "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            "keySchema.1.member.attributeName".to_string(),
            "attributeDefinitions.1.member.attributeName".to_string(),
        ),
        (
            // The import states the DEFINITIONS' clause first, which is the order its
            // table-creation parameters declare the two lists in.
            "an import's table-creation parameters",
            "ImportTable",
            json!({
                "S3BucketSource": {"S3Bucket": "declaration-order"},
                "InputFormat": "DYNAMODB_JSON",
                "TableCreationParameters": {
                    "TableName": "DeclarationOrder.Imported",
                    "KeySchema": [{"AttributeName": schema_name, "KeyType": "HASH"}],
                    "AttributeDefinitions": [{"AttributeName": definition_name,
                                              "AttributeType": "S"}],
                    "BillingMode": "PAY_PER_REQUEST",
                },
            }),
            "tableCreationParameters.attributeDefinitions.1.member.attributeName".to_string(),
            "tableCreationParameters.keySchema.1.member.attributeName".to_string(),
        ),
        (
            // And the import states a clause about an INDEX's own key schema ahead of the
            // definitions', which is where that list sits in the same order.
            "an import whose index key schema carries the name",
            "ImportTable",
            json!({
                "S3BucketSource": {"S3Bucket": "declaration-order"},
                "InputFormat": "DYNAMODB_JSON",
                "TableCreationParameters": {
                    "TableName": "DeclarationOrder.Indexed",
                    "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                    "AttributeDefinitions": [{"AttributeName": definition_name,
                                              "AttributeType": "S"}],
                    "BillingMode": "PAY_PER_REQUEST",
                    "GlobalSecondaryIndexes": [{
                        "IndexName": "by-indexed",
                        "KeySchema": [{"AttributeName": schema_name, "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "KEYS_ONLY"},
                    }],
                },
            }),
            "tableCreationParameters.globalSecondaryIndexes.1.member.keySchema.1.member\
             .attributeName"
                .to_string(),
            "tableCreationParameters.attributeDefinitions.1.member.attributeName".to_string(),
        ),
    ];

    for (case, operation, request, first_path, second_path) in rows {
        let (code, stated) = refusal(&router, case, operation, request).await;
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected a validation refusal, got {code} with {head:?}",
            head = head_of(&stated)
        );
        assert!(
            stated.starts_with("2 validation errors detected: "),
            "case {case:?}: expected both clauses counted in one envelope, got {head:?}",
            head = head_of(&stated)
        );
        let first_at = stated.find(first_path.as_str());
        let second_at = stated.find(second_path.as_str());
        assert!(
            first_at.is_some_and(|first| second_at.is_some_and(|second| first < second)),
            "case {case:?}: expected {first_path} before {second_path}, got \
             {head:?}",
            head = head_of(&stated)
        );
    }
}

// ===========================================================================
// 5. The addressed resource outranks the call made on it
// ===========================================================================

/// One auto scaling settings update naming `role`, which is a role of the account's own rather
/// than the service-linked role the scaling is performed under.
fn settings_update(role: &str) -> Value {
    json!({
        "MinimumUnits": 5,
        "MaximumUnits": 15,
        "AutoScalingRoleArn": role,
        "ScalingPolicyUpdate": {
            "TargetTrackingScalingPolicyConfiguration": {"TargetValue": 70.0},
        },
    })
}

/// A provisioned table in [`REGION`], ready to serve.
async fn provisioned(router: &MultiServiceRouter, name: &str) {
    ok_in(
        router,
        REGION,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Id", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
        }),
    )
    .await;
    table_when(router, name, REGION, name, |table| {
        table["TableStatus"] == json!("ACTIVE")
    })
    .await;
}

#[tokio::test]
async fn a_missing_global_table_outranks_the_role_the_update_asks_to_be_passed() {
    let router = emulator();
    let global = "RoleOrder.Global";
    let standalone = "RoleOrder.Standalone";
    provisioned(&router, global).await;
    provisioned(&router, standalone).await;
    ok_in(
        &router,
        REGION,
        "UpdateTable",
        json!({
            "TableName": global,
            "ReplicaUpdates": [{"Create": {"RegionName": "eu-west-1"}}],
        }),
    )
    .await;
    table_when(&router, "the replication group", REGION, global, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && table["Replicas"].as_array().is_some_and(|replicas| {
                !replicas.is_empty()
                    && replicas
                        .iter()
                        .all(|replica| replica["ReplicaStatus"] == json!("ACTIVE"))
            })
    })
    .await;

    let role = ::engine::emulator_arn("iam", "", "role/scaling-of-the-callers-own");
    // A name no replication group answers to — a table that is no global table, and a name no
    // table answers to at all — is the miss this operation models, whatever the update asked
    // for beside it.
    for name in [standalone, "RoleOrder.NoSuchTable"] {
        let (status, body) = call_in(
            &router,
            REGION,
            "UpdateTableReplicaAutoScaling",
            json!({"TableName": name,
                   "ProvisionedWriteCapacityAutoScalingUpdate": settings_update(&role)}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Global table with name: '{name}' does not exist.")
            ),
            "case {name:?}: expected the missing global table, got {status} with {body}"
        );
    }

    // Once the group IS there, the same update is answered by the refusal the pass of that
    // role earns — so the precedence above is an ORDER and not a dropped check.
    let (status, body) = call_in(
        &router,
        REGION,
        "UpdateTableReplicaAutoScaling",
        json!({"TableName": global,
               "ProvisionedWriteCapacityAutoScalingUpdate": settings_update(&role)}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException".to_string()),
        "case \"the global table\": expected the pass refusal, got {status} with {body}"
    );
    assert!(
        message(&body).contains("iam:PassRole") && message(&body).contains(&role),
        "case \"the global table\": expected the refusal of the role's pass, got {:?}",
        message(&body)
    );
}
