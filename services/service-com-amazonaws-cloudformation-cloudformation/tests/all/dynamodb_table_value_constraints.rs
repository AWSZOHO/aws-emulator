// SPDX-License-Identifier: CC0-1.0

//! The VALUE CONSTRAINTS the `AWS::DynamoDB::Table` type's own schema states, held before
//! anything is provisioned — end to end over the awsQuery wire.
//!
//! RULE under test: **a stack operation holds every value an `AWS::DynamoDB::Table`
//! declaration states to the condition that type's schema states about it — the closed range a
//! number lies in, the set a value is one of, the length a name is inside — wherever the
//! declaration states that value, the table's own document and the elements of its
//! secondary-index lists alike. Each condition a declaration breaks is ONE error, recorded as
//! the validation result for the resource it failed on; the stack carries the stage's summary
//! over them, and nothing is provisioned: the service that owns the table is not called at
//! all.**
//!
//! Why it matters: a declaration CloudFormation already knows that service would refuse is
//! refused with the property, the value and the bound that refuses it, before any table is
//! created — so a `cfn deploy` reports WHICH property of WHICH resource is wrong, and a
//! half-created estate is never left behind. Left to the owning service instead, the same
//! template fails mid-deployment with a message worded about the API's own member, and the
//! stack's own verdict says only that a resource failed.
//!
//! The rows differ along what the rule generalises over: WHICH condition the declaration breaks
//! (a numeric floor, a numeric ceiling, a published value set, a length bound), WHERE the judged
//! value sits (a property of the document, a member of a structured property, a member inside
//! the elements of a list — the first element and a later one), how many conditions one
//! declaration breaks (one, two) and over how many properties they are spread. The control is
//! the same estate with every value inside its condition, which deploys and is read back in the
//! service that owns it.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use crate::dynamodb_table_resources::describe_table;
use crate::stack_lifecycle::{
    call, create_stack, member, router, settled_stack, xml_blocks, xml_text,
};
use crate::validation_failure_reported_at_two_levels::validation_results;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::bounded_properties::{
    length_failure_reason, Bound,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::{
    enum_failure_reason, DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES,
    DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    maximum_failure_reason, minimum_failure_reason, DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS,
    DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    early_validation, resource_status, status,
};

/// The logical id every row declares its table under.
const TABLE: &str = "Table";

/// The lower bound the type's schema states for the length of a table's name. Source:
/// `state::property_validation::bounded_properties::BOUNDED_PROPERTIES`, whose row carries the
/// `minLength` that schema states for `TableName`.
const TABLE_NAME_MIN_LENGTH: usize = 3;

/// The `(ValidationStatusReason, ValidationPath)` of every validation result the operation
/// recorded, read through the one reader of this target's suites.
async fn reported_errors(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String)> {
    validation_results(router, case, stack)
        .await
        .into_iter()
        .map(|result| {
            // The reader answers one row per result, in the order its own doc states the
            // members: the reason is the seventh and the path the eighth.
            (
                result.get(6).cloned().unwrap_or_default(),
                result.get(7).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

/// The `ResourceStatusReason` of every stack-level `CREATE_FAILED` event of `stack`: the
/// surface a client reads a refused deployment's own verdict off.
async fn stack_failure_reasons(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(stack)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// One row: the table a template declares, and the errors the stage must report for it — one
/// `(reason, the path under the resource the result names)` per condition of the type's schema
/// the declaration breaks, in the order the stage reports them.
struct Row {
    case: &'static str,
    stack: &'static str,
    table: &'static str,
    properties: Value,
    errors: Vec<(String, String)>,
}

/// The key schema and the attribute definitions a row carries unless it states its own.
fn keys() -> (Value, Value) {
    (
        json!([{"AttributeName": "pk", "KeyType": "HASH"}]),
        json!([{"AttributeName": "pk", "AttributeType": "S"}]),
    )
}

fn rows() -> Vec<Row> {
    let (key_schema, definitions) = keys();
    // One day past the ceiling the schema states for a recovery window, and the number a
    // refusal of it quotes.
    let past_the_ceiling = DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS + 1;
    let on_demand = |read: Value, write: Value| {
        json!({"MaxReadRequestUnits": read, "MaxWriteRequestUnits": write})
    };
    let under_the_floor = |member: &[&str], value: &str| {
        (
            minimum_failure_reason(member, value, DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
            format!("Properties/{}", member.join("/")),
        )
    };
    let bogus_mode = "EVERY_KEY";
    let outside_the_modes = || {
        (
            enum_failure_reason(bogus_mode, DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES),
            "Properties/ContributorInsightsSpecification/Mode".to_string(),
        )
    };
    vec![
        Row {
            // The reported class: a request-unit ceiling of zero, which is no ceiling an
            // on-demand table could be given.
            case: "a read ceiling under the floor its schema states",
            stack: "ddb-constraints-read-ceiling",
            table: "ddb-constraints-read-ceiling-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
                "OnDemandThroughput": on_demand(json!(0), json!(5)),
            }),
            errors: vec![under_the_floor(
                &["OnDemandThroughput", "MaxReadRequestUnits"],
                "0",
            )],
        },
        Row {
            // ...the OTHER member of the same structure, under the same floor, stated as a
            // negative number rather than as zero.
            case: "a write ceiling under the same floor",
            stack: "ddb-constraints-write-ceiling",
            table: "ddb-constraints-write-ceiling-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
                "OnDemandThroughput": on_demand(json!(1), json!(-1)),
            }),
            errors: vec![under_the_floor(
                &["OnDemandThroughput", "MaxWriteRequestUnits"],
                "-1",
            )],
        },
        Row {
            // A value outside the SET its schema states, on a member of another structured
            // property.
            case: "a Contributor Insights mode outside the set its schema states",
            stack: "ddb-constraints-insights-mode",
            table: "ddb-constraints-insights-mode-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
                "ContributorInsightsSpecification": {"Enabled": true, "Mode": bogus_mode},
            }),
            errors: vec![outside_the_modes()],
        },
        Row {
            // TWO conditions, over two properties: the two errors they are, which is the count
            // the stack's own summary carries.
            case: "a mode outside its set beside a ceiling under its floor",
            stack: "ddb-constraints-two-errors",
            table: "ddb-constraints-two-errors-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
                "OnDemandThroughput": on_demand(json!(0), json!(5)),
                "ContributorInsightsSpecification": {"Enabled": true, "Mode": bogus_mode},
            }),
            errors: vec![
                outside_the_modes(),
                under_the_floor(&["OnDemandThroughput", "MaxReadRequestUnits"], "0"),
            ],
        },
        Row {
            // The same floor, judged on a member inside the ELEMENTS of a list: the index's own
            // ceiling, reported at its own element.
            case: "an index's read ceiling under the same floor",
            stack: "ddb-constraints-index-ceiling",
            table: "ddb-constraints-index-ceiling-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "tag", "AttributeType": "S"},
                ],
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [{
                    "IndexName": "by-tag",
                    "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                    "OnDemandThroughput": on_demand(json!(0), json!(1)),
                }],
            }),
            errors: vec![under_the_floor(
                &[
                    "GlobalSecondaryIndexes",
                    "0",
                    "OnDemandThroughput",
                    "MaxReadRequestUnits",
                ],
                "0",
            )],
        },
        Row {
            // ...and the SECOND index of two breaking the same floor, the first carrying a
            // ceiling the bound admits: a value inside the bound is no failure, so the walk
            // goes on to the one that is outside it, and the error names THAT element.
            case: "the second of two indexes breaking the floor, the first inside it",
            stack: "ddb-constraints-second-index-ceiling",
            table: "ddb-constraints-second-index-ceiling-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "tag", "AttributeType": "S"},
                    {"AttributeName": "note", "AttributeType": "S"},
                ],
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [
                    {
                        "IndexName": "by-tag",
                        "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "KEYS_ONLY"},
                        "OnDemandThroughput": on_demand(json!(5), json!(5)),
                    },
                    {
                        "IndexName": "by-note",
                        "KeySchema": [{"AttributeName": "note", "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "KEYS_ONLY"},
                        "OnDemandThroughput": on_demand(json!(0), json!(5)),
                    },
                ],
            }),
            errors: vec![under_the_floor(
                &[
                    "GlobalSecondaryIndexes",
                    "1",
                    "OnDemandThroughput",
                    "MaxReadRequestUnits",
                ],
                "0",
            )],
        },
        Row {
            // A value outside the set its schema states, inside the elements of a list.
            case: "an attribute type outside the three its schema states",
            stack: "ddb-constraints-attribute-type",
            table: "ddb-constraints-attribute-type-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "STRING"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            errors: vec![(
                enum_failure_reason("STRING", DYNAMODB_SCALAR_ATTRIBUTE_TYPE_VALUES),
                "Properties/AttributeDefinitions/0/AttributeType".to_string(),
            )],
        },
        Row {
            // A LENGTH bound, on a property of the document itself: a name one character short
            // of the bound its schema states, over an alphabet that bound's own pattern admits.
            case: "a table name one character short of the bound its schema states",
            stack: "ddb-constraints-short-name",
            table: "ab",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
            }),
            errors: vec![(
                length_failure_reason(
                    &["TableName"],
                    Bound::Minimum(TABLE_NAME_MIN_LENGTH),
                    TABLE_NAME_MIN_LENGTH - 1,
                ),
                "Properties/TableName".to_string(),
            )],
        },
        Row {
            // The other END of a closed range: a recovery window one day past the ceiling.
            case: "a recovery window one day past the ceiling its schema states",
            stack: "ddb-constraints-recovery-window",
            table: "ddb-constraints-recovery-window-table",
            properties: json!({
                "KeySchema": key_schema.clone(),
                "AttributeDefinitions": definitions.clone(),
                "BillingMode": "PAY_PER_REQUEST",
                "PointInTimeRecoverySpecification": {
                    "PointInTimeRecoveryEnabled": true,
                    "RecoveryPeriodInDays": past_the_ceiling,
                },
            }),
            errors: vec![(
                maximum_failure_reason(
                    &["PointInTimeRecoverySpecification", "RecoveryPeriodInDays"],
                    &past_the_ceiling.to_string(),
                    DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS,
                ),
                "Properties/PointInTimeRecoverySpecification/RecoveryPeriodInDays".to_string(),
            )],
        },
        Row {
            // The CONTROL: the same estate with every value inside its condition — each bound
            // at its own edge — which deploys and is read back in the service that owns it.
            case: "the same estate with every value inside its condition",
            stack: "ddb-constraints-admitted",
            table: "ddb-constraints-admitted-table",
            properties: json!({
                "KeySchema": key_schema,
                "AttributeDefinitions": definitions,
                "BillingMode": "PAY_PER_REQUEST",
                "OnDemandThroughput": on_demand(
                    json!(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
                    json!(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
                ),
                "ContributorInsightsSpecification": {
                    "Enabled": true,
                    "Mode": DYNAMODB_CONTRIBUTOR_INSIGHTS_MODE_VALUES[1],
                },
                "PointInTimeRecoverySpecification": {
                    "PointInTimeRecoveryEnabled": true,
                    "RecoveryPeriodInDays": DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS,
                },
            }),
            errors: Vec::new(),
        },
    ]
}

/// The template one row deploys: its properties, under the table name it declares.
fn template(table: &str, properties: &Value) -> String {
    let mut declared = properties.clone();
    declared
        .as_object_mut()
        .expect("a row's properties are an object")
        .insert("TableName".to_string(), json!(table));
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {TABLE: {"Type": "AWS::DynamoDB::Table", "Properties": declared}},
    })
    .to_string()
}

#[tokio::test]
async fn a_value_outside_the_condition_its_schema_states_refuses_the_deployment() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let (code, body) = create_stack(
            &router,
            row.stack,
            &template(row.table, &row.properties),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted — the request is valid and the stack \
             exists — got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();

        if row.errors.is_empty() {
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: a declaration every condition admits must deploy, got {described}"
            );
            assert!(
                describe_table(&router, row.table).await.is_some(),
                "case {case:?}: expected Amazon DynamoDB to hold the table {:?} the completed \
                 stack published, got nothing",
                row.table
            );
            continue;
        }

        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: a declaration the stage refuses must roll the stack back, got \
             {described}"
        );
        // The DETAIL: one validation result per condition the declaration breaks, each quoting
        // the value and the condition at the pointer of the member that carries it.
        let reported = reported_errors(&router, case, row.stack).await;
        let expected: Vec<(String, String)> = row
            .errors
            .iter()
            .map(|(reason, path)| (reason.clone(), format!("/Resources/{TABLE}/{path}")))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected one validation result per condition the declaration breaks, \
             got {reported:?}"
        );
        // ...and the SUMMARY on the stack, counting them.
        let reasons = stack_failure_reasons(&router, case, row.stack).await;
        assert_eq!(
            reasons,
            vec![early_validation::validation_failure_summary(row.errors.len())],
            "case {case:?}: expected the stack to report the {} error(s) the stage collected, got \
             {reasons:?}",
            row.errors.len()
        );
        // ...and NOTHING was provisioned: the stage ran before the service that owns the table
        // was called, so that service holds no table of the declared name.
        let table = describe_table(&router, row.table).await;
        assert!(
            table.is_none(),
            "case {case:?}: expected Amazon DynamoDB to hold no table {:?} for a declaration the \
             stage refused, got {table:?}",
            row.table
        );
    }
}
