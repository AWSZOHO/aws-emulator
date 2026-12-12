// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::Budgets::Budget` or an
//! `AWS::Budgets::BudgetsAction` DEPLOYS: the budget is created in AWS Budgets itself under
//! the name the declaration states inside its `Budget` property, the stack's `Ref` is that
//! very name, the action is created on that budget with the `ActionId` AWS Budgets minted —
//! which the stack publishes through `Ref` and `Fn::GetAtt ActionId` — a re-declared budget
//! reaches the stored one, deleting the stack takes both away, and a budget AWS Budgets
//! REFUSES fails the resource and rolls the stack back.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! what the stack publishes is a handle that service resolves, and what that service refuses
//! is a FAILED RESOURCE rather than a template-format error.** Two crates have to agree for
//! that to hold (CloudFormation submits the template and makes the call, AWS Budgets serves
//! it), so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: the budget NAME
//! (one the template states, the shortest the modelled `@length(1, 100)` admits, one of the
//! full 100 characters, one carrying a space), the budget TYPE and TIME UNIT, whether the
//! declaration states a `TimePeriod` at all and in which of the two forms a template writes an
//! instant, the FORM the amount is written in (text and a number), the template spelling
//! (JSON with long-form intrinsics, YAML with the short-form tags) and the Region the stack is
//! deployed in.
//!
//! The stack's own transitions are driven through the store's clock
//! ([`crate::cloudformation_stack_clock::settle_the_stacks`]) rather than waited for, so no
//! row here races the host.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::{elements, form_encode, opt_element, outputs_of, physical_ids_of};

/// The two resource types under test, as a template declares them.
const BUDGETS_BUDGET: &str = "AWS::Budgets::Budget";
const BUDGETS_ACTION: &str = "AWS::Budgets::BudgetsAction";

/// The logical ids every template below gives its resources, so each physical id and each
/// output is read off the resource it belongs to.
const BUDGET_LOGICAL_ID: &str = "Budget";
const ACTION_LOGICAL_ID: &str = "BudgetsAction";

/// The output keys the templates publish.
const BUDGET_REF_OUTPUT: &str = "BudgetRef";
const ACTION_REF_OUTPUT: &str = "ActionRef";
const ACTION_ID_OUTPUT: &str = "ActionId";

/// The refusal a type CloudFormation does not know is answered with, which no row here may
/// ever see: the whole point of the rule is that a published type is not a template-format
/// error.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The account id this emulator mints, which every budget it holds belongs to.
const ACCOUNT: &str = "000000000000";

/// The error code AWS Budgets answers for a budget or an action it does not hold.
const BUDGETS_NOT_FOUND: &str = "NotFoundException";

/// The `HandlerErrorCode` class a provider puts a refusal of the REQUEST in, which is the
/// class every refusal below falls in.
const HANDLER_ERROR_INVALID_REQUEST: &str = "InvalidRequest";

/// The `X-Amz-Target` prefix AWS Budgets' awsJson1_1 wire names its operations under (its
/// service shape, `AWSBudgetServiceGateway`), and the media type that wire carries.
const BUDGETS_TARGET_PREFIX: &str = "AWSBudgetServiceGateway";
const BUDGETS_MEDIA_TYPE: &str = "application/x-amz-json-1.1";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with the engine the stack clock is driven through.
fn build_router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_budgets_awsbudgetservicegateway::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS Budgets operation over its awsJson1_1 wire — the read a client of that
/// service makes for the budget or the action a stack published.
async fn budgets(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("budgets.{region}.amazonaws.com"))
        .header("content-type", BUDGETS_MEDIA_TYPE)
        .header("x-amz-target", format!("{BUDGETS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("budgets", region))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The modelled error code an awsJson answer carries (`__type`), without the namespace it may
/// be qualified with.
fn error_code(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit(['#', ':']).next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// The message a refusal carries, under either spelling of the member an awsJson answer
/// renders it in.
fn error_message(payload: &Value) -> String {
    payload
        .get("Message")
        .or_else(|| payload.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert that AWS Budgets holds no budget or action the read `answered` asked about: the
/// refusal is a client error carrying that service's own code, and the sentence it words that
/// class with.
///
/// The STATUS is asserted as a class rather than as one number: which 4xx this emulator
/// renders a modelled `NotFoundException` as is the framework's, and no row here is about it.
fn assert_not_found(case: &str, what: &str, status: u16, answered: &Value, sentence: &str) {
    assert!(
        (400..500).contains(&status),
        "case {case:?}: expected {what} to be refused as a client error, got {status} with \
         body {answered}"
    );
    assert_eq!(
        (error_code(answered).as_str(), error_message(answered).as_str()),
        (BUDGETS_NOT_FOUND, sentence),
        "case {case:?}: expected {what} to be refused with that service's own wording, got \
         {answered}"
    );
}

/// The sentence AWS Budgets words a budget it does not hold with — fixed text either side of
/// the name the request asked about.
fn budget_not_found(budget_name: &str) -> String {
    format!("Unable to get budget: {budget_name} - the budget doesn't exist.")
}

/// `DescribeBudget` for one name of this emulator's one account.
async fn describe_budget(
    router: &MultiServiceRouter,
    region: &str,
    budget_name: &str,
) -> (u16, Value) {
    budgets(
        router,
        region,
        "DescribeBudget",
        &json!({ "AccountId": ACCOUNT, "BudgetName": budget_name }),
    )
    .await
}

/// The names `DescribeBudgets` reports for this emulator's one account, in the order it
/// reports them — the listing the client in the issue filters by the name it declared.
async fn listed_budget_names(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let (_, listed) = budgets(
        router,
        region,
        "DescribeBudgets",
        &json!({ "AccountId": ACCOUNT }),
    )
    .await;
    listed
        .get("Budgets")
        .and_then(Value::as_array)
        .map(|budgets| {
            budgets
                .iter()
                .filter_map(|budget| budget.get("BudgetName").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the deploy table: a stack declaring one budget, and what AWS Budgets must then
/// hold for it.
struct Row {
    case: &'static str,
    /// The Region the stack is deployed in. A budget is an account-scoped resource of that
    /// service, so every Region's read resolves the same name — which is what the rows
    /// deployed elsewhere check.
    region: &'static str,
    /// The name the declaration states inside its `Budget` property, which is the resource's
    /// physical id and the one handle every AWS Budgets call on the budget takes.
    name: &'static str,
    /// What the budget tracks and how often it resets.
    budget_type: &'static str,
    time_unit: &'static str,
    /// The `BudgetLimit` the declaration states, in the form it writes it.
    limit: fn() -> Value,
    /// The `TimePeriod` the declaration states, or `Value::Null` for one that states none.
    period: fn() -> Value,
    /// The template body, built from the row's own values.
    template: fn(&Row) -> String,
}

/// The `Budget` property one row declares.
fn budget_property(row: &Row) -> Value {
    let mut budget = json!({
        "BudgetName": row.name,
        "BudgetLimit": (row.limit)(),
        "TimeUnit": row.time_unit,
        "BudgetType": row.budget_type,
    });
    let period = (row.period)();
    if !period.is_null() {
        budget
            .as_object_mut()
            .expect("an object")
            .insert("TimePeriod".to_string(), period);
    }
    budget
}

/// The JSON spelling of a row's template, with a long-form `Ref` in its output.
fn json_template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "one AWS Budgets budget",
        "Resources": {
            BUDGET_LOGICAL_ID: {
                "Type": BUDGETS_BUDGET,
                "Properties": { "Budget": budget_property(row) },
            },
        },
        "Outputs": { BUDGET_REF_OUTPUT: { "Value": { "Ref": BUDGET_LOGICAL_ID } } },
    })
    .to_string()
}

/// The YAML spelling of the same template, with the short-form intrinsic tag, so the rule is
/// checked over both of the spellings a template body is written in.
fn yaml_template(row: &Row) -> String {
    let limit = (row.limit)();
    let amount = yaml_scalar(limit.get("Amount").expect("a declared amount"));
    let unit = yaml_scalar(limit.get("Unit").expect("a declared unit"));
    let declared_period = (row.period)();
    let mut period = String::new();
    if !declared_period.is_null() {
        period.push_str("        TimePeriod:\n");
        for member in ["Start", "End"] {
            if let Some(value) = declared_period.get(member) {
                period.push_str(&format!("          {member}: {}\n", yaml_scalar(value)));
            }
        }
    }
    format!(
        "\
Resources:
  {BUDGET_LOGICAL_ID}:
    Type: {BUDGETS_BUDGET}
    Properties:
      Budget:
        BudgetName: {name}
        BudgetLimit:
          Amount: {amount}
          Unit: {unit}
        TimeUnit: {time_unit}
        BudgetType: {budget_type}
{period}Outputs:
  {BUDGET_REF_OUTPUT}:
    Value: !Ref {BUDGET_LOGICAL_ID}
",
        name = yaml_scalar(&Value::String(row.name.to_string())),
        time_unit = row.time_unit,
        budget_type = row.budget_type,
    )
}

/// One declared value as the YAML scalar a template writes it with: text inside single
/// quotes, so a name carrying a space or made only of digits stays text, and a number bare.
fn yaml_scalar(value: &Value) -> String {
    match value {
        Value::String(text) => format!("'{}'", text.replace('\'', "''")),
        other => other.to_string(),
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: a monthly cost budget with the amount written as text and no
        // period at all, in JSON with a long-form intrinsic.
        Row {
            case: "a monthly COST budget, the amount as text, no declared period",
            region: "us-east-1",
            name: "sim2real-cfnbudget-monthly",
            budget_type: "COST",
            time_unit: "MONTHLY",
            limit: || json!({ "Amount": "50.0", "Unit": "USD" }),
            period: || Value::Null,
            template: json_template,
        },
        // The issue's second stack: the same budget with the period stated as the epoch
        // seconds a template writes a budget's window in.
        Row {
            case: "the same budget with a period stated as epoch seconds",
            region: "us-east-1",
            name: "sim2real-cfnbudget-windowed",
            budget_type: "COST",
            time_unit: "MONTHLY",
            limit: || json!({ "Amount": "50.0", "Unit": "USD" }),
            period: || json!({ "Start": "1704067200", "End": "1861920000" }),
            template: json_template,
        },
        // Another kind of budget, another time unit, the amount written as a NUMBER, the
        // period as the ISO-8601 text a template's own date value resolves to, and the
        // SHORTEST name the modelled `@length(1, 100)` admits — in YAML.
        Row {
            case: "a daily USAGE budget, a numeric amount, an ISO-8601 period, a one-character name",
            region: "eu-west-1",
            name: "b",
            budget_type: "USAGE",
            time_unit: "DAILY",
            limit: || json!({ "Amount": 7, "Unit": "GB" }),
            period: || json!({ "Start": "2024-01-01T00:00:00Z", "End": "2029-01-01T00:00:00Z" }),
            template: yaml_template,
        },
        // A name carrying a SPACE, which the modelled pattern admits as readily as a hyphen,
        // in another Region again.
        Row {
            case: "an annual cost budget whose name carries a space",
            region: "us-west-2",
            name: "my annual budget",
            budget_type: "COST",
            time_unit: "ANNUALLY",
            limit: || json!({ "Amount": "1200", "Unit": "USD" }),
            period: || Value::Null,
            template: json_template,
        },
        // The LONGEST name the modelled `@length(1, 100)` admits: 100 characters.
        Row {
            case: "a name of the full 100 characters the constraint admits",
            region: "ap-southeast-2",
            name: "budget-0123456789-0123456789-0123456789-0123456789-0123456789-0123456789-0123456789-012345678",
            budget_type: "COST",
            time_unit: "QUARTERLY",
            limit: || json!({ "Amount": "0.01", "Unit": "USD" }),
            period: || Value::Null,
            template: yaml_template,
        },
    ]
}

/// Submit a template, drive the stack's clock past `settles` transitions, and answer the
/// `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    region: &str,
    stack_name: &str,
    template: &str,
    settles: usize,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the AWS::Budgets::* types to be types a template may \
         declare, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    for _ in 0..settles {
        settle_the_stacks(router, engine, case).await;
    }
    let (status, described) =
        cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body \
         {described}"
    );
    described
}

/// The number one answer carries at `pointer`, whichever way the wire spelled it.
fn number_at(document: &Value, pointer: &str) -> Option<f64> {
    document.pointer(pointer).and_then(Value::as_f64)
}

#[tokio::test]
async fn a_deployed_stack_creates_the_budget_aws_budgets_serves() {
    for (index, row) in rows().into_iter().enumerate() {
        let (router, engine) = build_router_and_engine();
        let case = row.case;
        let stack_name = format!("budgets-budget-stack-{index}");
        let template = (row.template)(&row);
        let described = create_and_settle(
            &router,
            &engine,
            case,
            row.region,
            &stack_name,
            &template,
            1,
        )
        .await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {described}"
        );

        // `Ref` is the budget's NAME — the value a client passes straight to
        // `DescribeBudget` — never a generated `<stack>-<logical id>-<unique id>`.
        let outputs = outputs_of(&described);
        assert_eq!(
            outputs.get(BUDGET_REF_OUTPUT).map(String::as_str),
            Some(row.name),
            "case {case:?}: expected the {BUDGET_REF_OUTPUT} output to be the declared budget \
             name {:?}, got {outputs:?}",
            row.name
        );
        let (_, resources) = cloudformation(
            &router,
            row.region,
            "DescribeStackResources",
            &[("StackName", &stack_name)],
        )
        .await;
        let physical = physical_ids_of(&resources);
        assert_eq!(
            physical.get(BUDGET_LOGICAL_ID).map(String::as_str),
            Some(row.name),
            "case {case:?}: expected the resource's physical id to be the budget name, got \
             {physical:?}"
        );

        // The budget really is in AWS Budgets, under that name, with the limit, the unit and
        // the kind the template declared.
        let (status, read) = describe_budget(&router, row.region, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Budgets to serve the published budget, got {status} \
             with body {read}"
        );
        let reported = (
            read.pointer("/Budget/BudgetName").and_then(Value::as_str),
            read.pointer("/Budget/BudgetType").and_then(Value::as_str),
            read.pointer("/Budget/TimeUnit").and_then(Value::as_str),
            read.pointer("/Budget/BudgetLimit/Unit")
                .and_then(Value::as_str),
        );
        let declared_limit = (row.limit)();
        let expected_unit = declared_limit
            .get("Unit")
            .and_then(Value::as_str)
            .expect("a declared unit");
        assert_eq!(
            reported,
            (
                Some(row.name),
                Some(row.budget_type),
                Some(row.time_unit),
                Some(expected_unit),
            ),
            "case {case:?}: expected the declared budget stored under {:?}, got {read}",
            row.name
        );
        // The AMOUNT is a `NumericValue` — text on that wire — so it is compared as the
        // number it denotes, whichever form the template wrote it in.
        let declared_amount: f64 = declared_limit
            .get("Amount")
            .map(|amount| match amount {
                Value::String(text) => text.parse().expect("a numeric amount"),
                other => other.as_f64().expect("a numeric amount"),
            })
            .expect("a declared amount");
        let reported_amount = read
            .pointer("/Budget/BudgetLimit/Amount")
            .and_then(|amount| match amount {
                Value::String(text) => text.parse::<f64>().ok(),
                other => other.as_f64(),
            });
        assert_eq!(
            reported_amount,
            Some(declared_amount),
            "case {case:?}: expected the declared amount {declared_amount}, got {read}"
        );

        // A declared TIME PERIOD reaches that service as the instant it names: the member is
        // a timestamp, and the two forms a template writes one in name the same instant.
        let declared_period = (row.period)();
        if let Some(start) = declared_period.get("Start") {
            let expected = expected_epoch_seconds(start);
            assert_eq!(
                number_at(&read, "/Budget/TimePeriod/Start"),
                Some(expected),
                "case {case:?}: expected the declared period start {expected}, got {read}"
            );
        }
        if let Some(end) = declared_period.get("End") {
            let expected = expected_epoch_seconds(end);
            assert_eq!(
                number_at(&read, "/Budget/TimePeriod/End"),
                Some(expected),
                "case {case:?}: expected the declared period end {expected}, got {read}"
            );
        }

        // And the account's own listing carries EXACTLY one entry under that name, which is
        // the assertion the client in the issue makes.
        let listed = listed_budget_names(&router, row.region).await;
        let matching: Vec<&String> = listed.iter().filter(|name| *name == row.name).collect();
        assert_eq!(
            matching.len(),
            1,
            "case {case:?}: expected exactly one DescribeBudgets entry named {:?}, got {listed:?}",
            row.name
        );
    }
}

/// The seconds since the epoch one declared instant names: a template writes a budget's
/// window either as those seconds or as the ISO-8601 text a date value resolves to, and both
/// forms name the same instant.
fn expected_epoch_seconds(declared: &Value) -> f64 {
    let text = declared.as_str().expect("a declared instant");
    if let Ok(seconds) = text.parse::<f64>() {
        return seconds;
    }
    // The four ISO-8601 instants this suite declares, as the seconds they name — computed
    // from the days since the epoch rather than parsed, so the expectation is this test's own.
    match text {
        "2024-01-01T00:00:00Z" => 1_704_067_200.0,
        "2029-01-01T00:00:00Z" => 1_861_920_000.0,
        other => panic!("no epoch seconds recorded for the declared instant {other:?}"),
    }
}

#[tokio::test]
async fn a_declared_budget_action_carries_the_identity_aws_budgets_minted() {
    let (router, engine) = build_router_and_engine();
    let region = "us-east-1";
    let case = "an APPLY_IAM_POLICY action on the budget declared beside it";
    let stack_name = "budgets-action-stack";
    let budget_name = "sim2real-cfnaction-budget";
    let execution_role = format!("arn:aws:iam::{ACCOUNT}:role/BudgetsExecutionRole");
    let policy_arn = format!("arn:aws:iam::{ACCOUNT}:policy/DenyEverything");
    let topic_arn = format!("arn:aws:sns:{region}:{ACCOUNT}:budget-alerts");
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUDGET_LOGICAL_ID: {
                "Type": BUDGETS_BUDGET,
                "Properties": {
                    "Budget": {
                        "BudgetName": budget_name,
                        "BudgetLimit": { "Amount": "100.0", "Unit": "USD" },
                        "TimeUnit": "MONTHLY",
                        "BudgetType": "COST",
                    },
                },
            },
            ACTION_LOGICAL_ID: {
                "Type": BUDGETS_ACTION,
                "Properties": {
                    "BudgetName": { "Ref": BUDGET_LOGICAL_ID },
                    "NotificationType": "ACTUAL",
                    "ActionType": "APPLY_IAM_POLICY",
                    "ActionThreshold": { "Type": "PERCENTAGE", "Value": 80 },
                    "Definition": {
                        "IamActionDefinition": {
                            "PolicyArn": policy_arn,
                            "Roles": ["TargetRole"],
                        },
                    },
                    "ExecutionRoleArn": execution_role,
                    "ApprovalModel": "MANUAL",
                    "Subscribers": [{ "Type": "SNS", "Address": topic_arn }],
                },
            },
        },
        "Outputs": {
            BUDGET_REF_OUTPUT: { "Value": { "Ref": BUDGET_LOGICAL_ID } },
            ACTION_REF_OUTPUT: { "Value": { "Ref": ACTION_LOGICAL_ID } },
            ACTION_ID_OUTPUT: { "Value": { "Fn::GetAtt": [ACTION_LOGICAL_ID, "ActionId"] } },
        },
    })
    .to_string();

    // The action depends on the budget, so the two are created one level after the other.
    let described = create_and_settle(
        &router, &engine, case, region, stack_name, &template, 2,
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described}"
    );

    let outputs = outputs_of(&described);
    assert_eq!(
        outputs.get(BUDGET_REF_OUTPUT).map(String::as_str),
        Some(budget_name),
        "case {case:?}: expected the budget's Ref to be its name, got {outputs:?}"
    );
    let action_id = outputs
        .get(ACTION_ID_OUTPUT)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {ACTION_ID_OUTPUT} output in {described}"));
    // "A system-generated universally unique identifier (UUID) for the action": 36
    // characters, the length `ActionId`'s own `@length(36, 36)` fixes.
    assert_eq!(
        action_id.len(),
        36,
        "case {case:?}: expected a 36-character ActionId, got {action_id:?}"
    );
    assert_eq!(
        outputs.get(ACTION_REF_OUTPUT).map(String::as_str),
        Some(format!("{action_id}|{budget_name}").as_str()),
        "case {case:?}: expected the action's Ref to be <ActionId>|<BudgetName>, got {outputs:?}"
    );
    let (_, resources) = cloudformation(
        &router,
        region,
        "DescribeStackResources",
        &[("StackName", stack_name)],
    )
    .await;
    let physical = physical_ids_of(&resources);
    assert_eq!(
        physical.get(ACTION_LOGICAL_ID).map(String::as_str),
        Some(format!("{action_id}|{budget_name}").as_str()),
        "case {case:?}: expected the action's physical id to be that same pair, got {physical:?}"
    );

    // The action really is in AWS Budgets, on the declared budget, with everything the
    // template asked for and the status that service armed it at.
    let (status, read) = budgets(
        &router,
        region,
        "DescribeBudgetAction",
        &json!({
            "AccountId": ACCOUNT,
            "BudgetName": budget_name,
            "ActionId": action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AWS Budgets to serve the published action, got {status} with \
         body {read}"
    );
    let reported = (
        read.pointer("/Action/ActionId").and_then(Value::as_str),
        read.pointer("/Action/BudgetName").and_then(Value::as_str),
        read.pointer("/Action/Status").and_then(Value::as_str),
        read.pointer("/Action/ApprovalModel").and_then(Value::as_str),
        read.pointer("/Action/ActionType").and_then(Value::as_str),
        read.pointer("/Action/NotificationType")
            .and_then(Value::as_str),
        read.pointer("/Action/ExecutionRoleArn")
            .and_then(Value::as_str),
    );
    assert_eq!(
        reported,
        (
            Some(action_id.as_str()),
            Some(budget_name),
            Some("STANDBY"),
            Some("MANUAL"),
            Some("APPLY_IAM_POLICY"),
            Some("ACTUAL"),
            Some(execution_role.as_str()),
        ),
        "case {case:?}: expected the declared action stored on {budget_name:?}, got {read}"
    );
    // The threshold, the definition and the subscriber are the ones the template declared,
    // each under the member AWS Budgets' own shapes carry it in.
    assert_eq!(
        (
            read.pointer("/Action/ActionThreshold/ActionThresholdType")
                .and_then(Value::as_str),
            number_at(&read, "/Action/ActionThreshold/ActionThresholdValue"),
            read.pointer("/Action/Definition/IamActionDefinition/PolicyArn")
                .and_then(Value::as_str),
            read.pointer("/Action/Definition/IamActionDefinition/Roles/0")
                .and_then(Value::as_str),
            read.pointer("/Action/Subscribers/0/SubscriptionType")
                .and_then(Value::as_str),
            read.pointer("/Action/Subscribers/0/Address")
                .and_then(Value::as_str),
        ),
        (
            Some("PERCENTAGE"),
            Some(80.0),
            Some(policy_arn.as_str()),
            Some("TargetRole"),
            Some("SNS"),
            Some(topic_arn.as_str()),
        ),
        "case {case:?}: expected the declared threshold, definition and subscriber, got {read}"
    );

    // And the budget's own listing of its actions carries exactly that one action.
    let (status, listed) = budgets(
        &router,
        region,
        "DescribeBudgetActionsForBudget",
        &json!({ "AccountId": ACCOUNT, "BudgetName": budget_name }),
    )
    .await;
    let listed_ids: Vec<&str> = listed
        .get("Actions")
        .and_then(Value::as_array)
        .map(|actions| {
            actions
                .iter()
                .filter_map(|action| action.get("ActionId").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, listed_ids.as_slice()),
        (200, [action_id.as_str()].as_slice()),
        "case {case:?}: expected the budget to list exactly the action the stack created, got \
         {listed}"
    );

    // Dropping the ACTION from the template leaves the budget where it is and takes only the
    // action away — and the action is then refused by its own id.
    let without_the_action = json!({
        "Resources": {
            BUDGET_LOGICAL_ID: {
                "Type": BUDGETS_BUDGET,
                "Properties": {
                    "Budget": {
                        "BudgetName": budget_name,
                        "BudgetLimit": { "Amount": "100.0", "Unit": "USD" },
                        "TimeUnit": "MONTHLY",
                        "BudgetType": "COST",
                    },
                },
            },
        },
        "Outputs": { BUDGET_REF_OUTPUT: { "Value": { "Ref": BUDGET_LOGICAL_ID } } },
    })
    .to_string();
    let (status, body) = cloudformation(
        &router,
        region,
        "UpdateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &without_the_action),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    settle_the_stacks(&router, &engine, case).await;
    let (status, read) = budgets(
        &router,
        region,
        "DescribeBudgetAction",
        &json!({
            "AccountId": ACCOUNT,
            "BudgetName": budget_name,
            "ActionId": action_id,
        }),
    )
    .await;
    // The sentence AWS Budgets words an action it does not hold with, naming the account and
    // the id the request asked about.
    assert_not_found(
        case,
        "the dropped action",
        status,
        &read,
        &format!("Action for [AccountId: {ACCOUNT}, ActionId: {action_id}] is not found!"),
    );
    let (status, read) = describe_budget(&router, region, budget_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the budget the action hung off to stay where it is, got \
         {status} with body {read}"
    );
}

#[tokio::test]
async fn a_re_declared_budget_reaches_the_one_aws_budgets_holds() {
    let (router, engine) = build_router_and_engine();
    let region = "us-east-1";
    let name = "sim2real-cfnbudget-updated";
    let stack_name = "budgets-budget-updated";
    let row = Row {
        case: "the first deployment",
        region,
        name,
        budget_type: "COST",
        time_unit: "MONTHLY",
        limit: || json!({ "Amount": "50.0", "Unit": "USD" }),
        period: || Value::Null,
        template: json_template,
    };
    let described = create_and_settle(
        &router,
        &engine,
        row.case,
        region,
        stack_name,
        &json_template(&row),
        1,
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case \"the first deployment\": expected the create to complete, got {described}"
    );

    // The rows differ along what the re-declaration changes about the budget: its amount, its
    // unit and the window it covers.
    let rows: [(&str, Value, Value); 3] = [
        (
            "a larger amount in the same unit",
            json!({ "Amount": "500.0", "Unit": "USD" }),
            Value::Null,
        ),
        (
            "an amount written as a number",
            json!({ "Amount": 250, "Unit": "USD" }),
            Value::Null,
        ),
        (
            "a declared window beside the amount",
            json!({ "Amount": "75.5", "Unit": "USD" }),
            json!({ "Start": "1704067200", "End": "1861920000" }),
        ),
    ];
    for (case, limit, period) in rows {
        let mut budget = json!({
            "BudgetName": name,
            "BudgetLimit": limit.clone(),
            "TimeUnit": "MONTHLY",
            "BudgetType": "COST",
        });
        if !period.is_null() {
            budget
                .as_object_mut()
                .expect("an object")
                .insert("TimePeriod".to_string(), period.clone());
        }
        let template = json!({
            "Resources": {
                BUDGET_LOGICAL_ID: {
                    "Type": BUDGETS_BUDGET,
                    "Properties": { "Budget": budget },
                },
            },
            "Outputs": { BUDGET_REF_OUTPUT: { "Value": { "Ref": BUDGET_LOGICAL_ID } } },
        })
        .to_string();
        let (status, body) = cloudformation(
            &router,
            region,
            "UpdateStack",
            &[("StackName", stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
        );
        settle_the_stacks(&router, &engine, case).await;

        let (_, described) =
            cloudformation(&router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the update to complete, got {described}"
        );
        assert_eq!(
            outputs_of(&described)
                .get(BUDGET_REF_OUTPUT)
                .map(String::as_str),
            Some(name),
            "case {case:?}: expected the budget to keep the name it was created under, got \
             {described}"
        );

        // The change reached the budget THAT service holds, in place, rather than leaving the
        // one the create stored.
        let (status, read) = describe_budget(&router, region, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Budgets to still serve the budget, got {status} with \
             body {read}"
        );
        let expected_amount: f64 = match limit.get("Amount") {
            Some(Value::String(text)) => text.parse().expect("a numeric amount"),
            Some(other) => other.as_f64().expect("a numeric amount"),
            None => panic!("case {case:?}: the row states no amount"),
        };
        let reported_amount =
            read.pointer("/Budget/BudgetLimit/Amount")
                .and_then(|amount| match amount {
                    Value::String(text) => text.parse::<f64>().ok(),
                    other => other.as_f64(),
                });
        assert_eq!(
            reported_amount,
            Some(expected_amount),
            "case {case:?}: expected the re-declared amount {expected_amount}, got {read}"
        );
        if let Some(start) = period.get("Start") {
            let expected = expected_epoch_seconds(start);
            assert_eq!(
                number_at(&read, "/Budget/TimePeriod/Start"),
                Some(expected),
                "case {case:?}: expected the re-declared window start {expected}, got {read}"
            );
        }
    }
}

#[tokio::test]
async fn deleting_the_stack_deletes_the_budgets_it_created() {
    let (router, engine) = build_router_and_engine();
    let region = "us-east-1";
    let case = "two budgets deleted with their stack";
    let stack_name = "budgets-budget-deleted";
    let names = ["sim2real-first-budget", "sim2real-second-budget"];
    let template = json!({
        "Resources": {
            "First": {
                "Type": BUDGETS_BUDGET,
                "Properties": {
                    "Budget": {
                        "BudgetName": names[0],
                        "BudgetLimit": { "Amount": "10", "Unit": "USD" },
                        "TimeUnit": "MONTHLY",
                        "BudgetType": "COST",
                    },
                },
            },
            "Second": {
                "Type": BUDGETS_BUDGET,
                "Properties": {
                    "Budget": {
                        "BudgetName": names[1],
                        "BudgetLimit": { "Amount": "20", "Unit": "USD" },
                        "TimeUnit": "DAILY",
                        "BudgetType": "COST",
                    },
                },
            },
        },
        "Outputs": {
            "FirstRef": { "Value": { "Ref": "First" } },
            "SecondRef": { "Value": { "Ref": "Second" } },
        },
    })
    .to_string();

    let described =
        create_and_settle(&router, &engine, case, region, stack_name, &template, 1).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described}"
    );
    for name in names {
        let (status, read) = describe_budget(&router, region, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Budgets to hold {name}, got {status} with body {read}"
        );
    }

    let (status, body) =
        cloudformation(&router, region, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    settle_the_stacks(&router, &engine, case).await;

    for name in names {
        let (status, read) = describe_budget(&router, region, name).await;
        assert_not_found(case, name, status, &read, &budget_not_found(name));
    }
    assert!(
        listed_budget_names(&router, region).await.is_empty(),
        "case {case:?}: expected the account to list no budget at all after the delete"
    );
}

#[tokio::test]
async fn a_budget_aws_budgets_refuses_fails_the_resource_and_rolls_the_stack_back() {
    let region = "us-east-1";
    // The rows differ along the CLASS of budget AWS Budgets will not create: a window whose
    // start does not come before its end, and a cost budget stating no amount at all.
    let rows: [(&str, &str, Value, &str); 2] = [
        (
            "a time period whose start does not come before its end",
            "sim2real-bad-period",
            json!({
                "BudgetLimit": { "Amount": "50.0", "Unit": "USD" },
                "TimeUnit": "MONTHLY",
                "BudgetType": "COST",
                "TimePeriod": { "Start": "1861920000", "End": "1704067200" },
            }),
            "Unable to create/update budget - end time has to be after start time.",
        ),
        (
            "a cost budget stating no amount at all",
            "sim2real-no-amount",
            json!({ "TimeUnit": "MONTHLY", "BudgetType": "COST" }),
            "Unable to create/update budget: BudgetLimit is required for cost or usage budgets.",
        ),
    ];
    for (index, (case, name, budget, sentence)) in rows.into_iter().enumerate() {
        let (router, engine) = build_router_and_engine();
        let stack_name = format!("budgets-budget-refusal-{index}");
        let mut declared = budget;
        declared
            .as_object_mut()
            .expect("an object")
            .insert("BudgetName".to_string(), Value::String(name.to_string()));
        let template = json!({
            "Resources": {
                BUDGET_LOGICAL_ID: {
                    "Type": BUDGETS_BUDGET,
                    "Properties": { "Budget": declared },
                },
            },
            "Outputs": { BUDGET_REF_OUTPUT: { "Value": { "Ref": BUDGET_LOGICAL_ID } } },
        })
        .to_string();

        // The create fails, so the stack owes its own conclusion and then the rollback that
        // conclusion makes due: two transitions on the stack's own clock.
        let described = create_and_settle(
            &router,
            &engine,
            case,
            region,
            &stack_name,
            &template,
            2,
        )
        .await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the failed create to be rolled back rather than publish a \
             budget AWS Budgets never created, got {described}"
        );

        // The failure is the OWNING service's own refusal, on the resource that failed — never
        // a refusal of the template.
        let (_, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", &stack_name)],
        )
        .await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        // The reason is that service's own sentence followed by the diagnostic its SDK words a
        // refused call with, inside the envelope every handler refusal is reported in.
        let envelope = "(Service: Budgets, Status Code: 400, Request ID: ";
        let attempts = "(SDK Attempt Count: ";
        let suffix = format!("HandlerErrorCode: {HANDLER_ERROR_INVALID_REQUEST}");
        assert!(
            reasons.iter().any(|reason| reason.contains(sentence)
                && reason.contains(envelope)
                && reason.contains(attempts)
                && reason.contains(&suffix)),
            "case {case:?}: expected a failure reason carrying that service's own refusal \
             {sentence:?}, {envelope:?}, {attempts:?} and {suffix:?}, got {reasons:?}"
        );

        // And nothing was created: AWS Budgets holds no budget under the declared name.
        let (status, read) = describe_budget(&router, region, name).await;
        assert_not_found(case, "the declared budget", status, &read, &budget_not_found(name));
    }
}
