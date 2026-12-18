// SPDX-License-Identifier: CC0-1.0

//! What the record of an EXECUTION of a self-service action reports, read back over the wire
//! through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: an execution of a self-service action is performed ON what a launch
//! already stood up and RUNS an automation Systems Manager owns, so the record of one reports
//!
//! * as its `RecordTags`, the five service-managed `aws:servicecatalog:*` tags recording the
//!   graph the provisioning of that provisioned product went through — the product, the
//!   principal, the version, the portfolio and the provisioned product itself — from the
//!   instant the execution has been performed; and
//! * as its `RecordOutputs`, the resource it affected (the stack the launch stood up, under
//!   `CloudformationStackARN`), the action it ran (`ProvisionedProductActionId`), the outputs
//!   the AUTOMATION produced, each under the step-and-output name the runbook defines, and
//!   the automation itself (`AutomationExecutionID`) — with Service Catalog's own fixed
//!   description on each of its own three entries.
//!
//! Every expected value is read back from the service that OWNS it: the stack from
//! CloudFormation through the launch's own record, the automation and its outputs from
//! Systems Manager, and the ARNs of the portfolio and the product from the catalogue itself.
//! So an assertion can only pass if the record names the very resources that produced it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_with_info, create_template_bucket,
    emulator_with_automation_and_launch_services, first_provisioning_artifact_id,
    harness_principal_arn, seed_launch_path, ssm, stage_template, staged_template_url,
};

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: every loop below waits for the CONDITION, never for a fixed
/// time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// `ProvisionedProductStatus`'s stable value, "ready to perform any operation"
/// (`smithy_query query="shape" shape="ProvisionedProductStatus"`).
const AVAILABLE: &str = "AVAILABLE";

/// `RecordStatus`'s terminal value for an operation that completed
/// (`smithy_query query="shape" shape="RecordStatus"`).
const SUCCEEDED: &str = "SUCCEEDED";

/// The value the parameter the runbook reads back holds, which is therefore the value the
/// automation produces as its own output.
const STORED_VALUE: &str = "final";

/// The step of the runbook that reads it, and the output that step declares: the automation's
/// outputs are keyed `<step>.<output>`, which is what a record reports them under.
const READ_BACK_OUTPUT: &str = "readBack.Stored";

/// The record of an execution of a self-service action reports the resource it affected, the
/// action it ran, what the automation produced and the automation itself — and the tags
/// recording the launch graph of the provisioned product it ran on.
#[tokio::test]
async fn the_record_of_an_execution_reports_the_stack_the_action_and_what_the_automation_produced()
{
    let router = emulator_with_automation_and_launch_services();
    create_template_bucket(&router).await;

    // The parameter the runbook writes and reads back: state the automation itself changes,
    // which is where the output value comes from.
    let parameter = "/service-catalog/record-outputs/stored";
    let (status, stored) = ssm(
        &router,
        "PutParameter",
        &json!({"Name": parameter, "Value": "initial", "Type": "String", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter the runbook reads must be stored first, got {status} with {stored}"
    );

    // The runbook the self-service action names: one step that writes the value and one that
    // reads it back, DECLARING what it produces, projected as the document's own output.
    let document = "ServiceCatalog-ReadBackParameter";
    let content = json!({
        "schemaVersion": "0.3",
        "description": "Writes one parameter and reads it back.",
        "outputs": [READ_BACK_OUTPUT],
        "mainSteps": [
            {
                "name": "setValue",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "PutParameter",
                    "Name": parameter,
                    "Value": STORED_VALUE,
                    "Type": "String",
                    "Overwrite": true,
                },
            },
            {
                "name": "readBack",
                "action": "aws:executeAwsApi",
                "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": parameter},
                "outputs": [{"Name": "Stored", "Selector": "$.Parameter.Value", "Type": "String"}],
            },
        ],
    });
    let (status, created) = ssm(
        &router,
        "CreateDocument",
        &json!({
            "Name": document,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook must be created first, got {status} with {created}"
    );

    // The launch the action is executed on: a CloudFormation-backed product, so the launch
    // stands a stack up and the record of the execution has a resource to report.
    let name = "record-projection";
    let portfolio_id =
        create_portfolio(&router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let template_key = format!("{name}/template.json");
    stage_template(
        &router,
        &template_key,
        &json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Description": "A product whose launch stands one bucket up",
            "Resources": {
                "Data": {
                    "Type": "AWS::S3::Bucket",
                    "Properties": {"BucketName": format!("{name}-data")},
                }
            },
        })
        .to_string(),
    )
    .await;
    let product_id = create_product_with_info(
        &router,
        &format!("{name}-product"),
        "CLOUD_FORMATION_TEMPLATE",
        &json!({"LoadTemplateFromURL": staged_template_url(&template_key)}),
        name,
    )
    .await;
    let version = first_provisioning_artifact_id(&router, &product_id).await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;
    let provisioned_name = format!("{name}-pp");
    let (status, provisioned) = call(
        &router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": version,
            "ProvisionedProductName": provisioned_name,
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "provisioning the product: expected 200, got {status} with {provisioned}"
    );
    let provisioning_record_id = provisioned["RecordDetail"]["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RecordId in {provisioned}"))
        .to_string();
    let provisioned_product_id = provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("no ProvisionedProductId in {provisioned}"))
        .to_string();
    // The action is performed on the RESOURCES the launch stood up, so it is executed once
    // that launch has settled.
    poll_until(
        "the launch",
        || async {
            let detail = provisioned_product(&router, &provisioned_product_id).await;
            (detail["Status"].as_str() == Some(AVAILABLE)).then_some(detail)
        },
        "the provisioned product to be ready for an action",
    )
    .await;

    // The stack that launch stood up, as the record of the LAUNCH reports it: the same
    // resource the execution's record must name.
    let launch_record = record_settles_to(&router, &provisioning_record_id, SUCCEEDED).await;
    let stack_arn = launch_record["RecordOutputs"]
        .as_array()
        .and_then(|outputs| outputs.first())
        .cloned()
        .unwrap_or_else(|| panic!("no launched stack in {launch_record}"));
    assert_eq!(
        stack_arn["OutputKey"].as_str(),
        Some("CloudformationStackARN"),
        "the launch's own record must report the stack it stood up, got {launch_record}"
    );
    let stack_arn = stack_arn["OutputValue"]
        .as_str()
        .unwrap_or_else(|| panic!("the launched stack has no value in {launch_record}"))
        .to_string();

    // The action, associated with the version the provisioned product was provisioned from.
    let (status, action) = call(
        &router,
        "CreateServiceAction",
        &json!({
            "Name": "read-back",
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": document, "Version": "1"},
            "IdempotencyToken": format!("{name}-action"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the self-service action: expected 200, got {status} with {action}"
    );
    let action_id = action["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("no action id in {action}"))
        .to_string();
    let (status, associated) = call(
        &router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": version,
            "ServiceActionId": action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "associating the action with the version: expected 200, got {status} with {associated}"
    );

    let (status, executed) = call(
        &router,
        "ExecuteProvisionedProductServiceAction",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ServiceActionId": action_id,
            "ExecuteToken": format!("{name}-execute"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "executing the action: expected 200, got {status} with {executed}"
    );
    let record_id = executed["RecordDetail"]["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RecordId in {executed}"))
        .to_string();
    // Nothing has been done when the request is accepted, so the record it answers with
    // carries none of the service's own tags.
    assert_eq!(
        executed["RecordDetail"]["RecordTags"],
        json!([]),
        "the accepted record must carry no tag of the service's own, got {executed}"
    );

    let settled = record_settles_to(&router, &record_id, SUCCEEDED).await;

    // The five tags recording the graph the PROVISIONING of this provisioned product went
    // through: the execution was performed on what that launch stood up, so the record of it
    // reports the same graph — each value read back from the API that owns the resource.
    let (status, described_portfolio) =
        call(&router, "DescribePortfolio", &json!({"Id": portfolio_id})).await;
    assert_eq!(
        status, 200,
        "describing the portfolio: expected 200, got {status} with {described_portfolio}"
    );
    let portfolio_arn = described_portfolio["PortfolioDetail"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("no portfolio ARN in {described_portfolio}"))
        .to_string();
    let (status, described_product) = call(
        &router,
        "DescribeProductAsAdmin",
        &json!({"Id": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "describing the product: expected 200, got {status} with {described_product}"
    );
    let product_arn = described_product["ProductViewDetail"]["ProductARN"]
        .as_str()
        .unwrap_or_else(|| panic!("no ProductARN in {described_product}"))
        .to_string();
    let provisioned_product_arn = provisioned_product(&router, &provisioned_product_id).await
        ["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the provisioned product reports no ARN"))
        .to_string();
    let expected_tags: Vec<(String, String)> = [
        ("aws:servicecatalog:productArn", product_arn),
        (
            "aws:servicecatalog:provisioningPrincipalArn",
            harness_principal_arn(),
        ),
        (
            "aws:servicecatalog:provisioningArtifactIdentifier",
            version.clone(),
        ),
        ("aws:servicecatalog:portfolioArn", portfolio_arn),
        (
            "aws:servicecatalog:provisionedProductArn",
            provisioned_product_arn,
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    let reported_tags: Vec<(String, String)> = settled["RecordDetail"]["RecordTags"]
        .as_array()
        .unwrap_or_else(|| panic!("no RecordTags list in {settled}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        reported_tags, expected_tags,
        "case \"a settled execution\": expected the launch graph as RecordTags {expected_tags:?}, \
         got {reported_tags:?} in {settled}"
    );

    // The automation Systems Manager ran for this execution, and what it produced, read back
    // from the service that owns it.
    let (status, listed) = ssm(&router, "DescribeAutomationExecutions", &json!({})).await;
    assert_eq!(
        status, 200,
        "listing the automations: expected 200, got {status} with {listed}"
    );
    let automation_execution_id = listed["AutomationExecutionMetadataList"]
        .as_array()
        .unwrap_or_else(|| panic!("no automation list in {listed}"))
        .iter()
        .find(|execution| execution["DocumentName"].as_str() == Some(document))
        .and_then(|execution| execution["AutomationExecutionId"].as_str())
        .unwrap_or_else(|| panic!("the execution must have started the automation: {listed}"))
        .to_string();
    let (status, read) = ssm(
        &router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": automation_execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "reading the automation: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["AutomationExecution"]["Outputs"][READ_BACK_OUTPUT],
        json!([STORED_VALUE]),
        "the automation must have produced the output the runbook declares, got {read}"
    );

    // The record's outputs: the resource the action affected, the action, what the automation
    // produced, and the automation — in that order, each of the service's own entries carrying
    // its own fixed description and the automation's output carrying none.
    let reported: Vec<(String, Option<String>, String)> = settled["RecordOutputs"]
        .as_array()
        .unwrap_or_else(|| panic!("no RecordOutputs list in {settled}"))
        .iter()
        .map(|output| {
            (
                output["OutputKey"].as_str().unwrap_or_default().to_string(),
                output["Description"].as_str().map(str::to_string),
                output["OutputValue"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let expected = vec![
        (
            "CloudformationStackARN".to_string(),
            Some("The ARN of the launched Cloudformation Stack".to_string()),
            stack_arn,
        ),
        (
            "ProvisionedProductActionId".to_string(),
            Some("The id of provisioned product action.".to_string()),
            action_id,
        ),
        (
            READ_BACK_OUTPUT.to_string(),
            None,
            format!("['{STORED_VALUE}']"),
        ),
        (
            "AutomationExecutionID".to_string(),
            Some("The execution id for SSM automation.".to_string()),
            automation_execution_id,
        ),
    ];
    assert_eq!(
        reported, expected,
        "case \"a settled execution\": expected the record outputs {expected:?}, got \
         {reported:?} in {settled}"
    );

    // A read changes nothing a later caller sees.
    let (status, again) = call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
    assert_eq!(
        status, 200,
        "reading the record again: expected 200, got {status} with {again}"
    );
    assert_eq!(
        (
            again["RecordOutputs"].clone(),
            again["RecordDetail"]["RecordTags"].clone()
        ),
        (
            settled["RecordOutputs"].clone(),
            settled["RecordDetail"]["RecordTags"].clone()
        ),
        "case \"a second read\": a read must report what the first one did, got {again}"
    );
}

/// The stored `ProvisionedProductDetail` of one provisioned product.
async fn provisioned_product(router: &MultiServiceRouter, provisioned_product_id: &str) -> Value {
    let (status, described) = call(
        router,
        "DescribeProvisionedProduct",
        &json!({"Id": provisioned_product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeProvisionedProduct({provisioned_product_id}): expected 200, got {status} with \
         {described}"
    );
    described["ProvisionedProductDetail"].clone()
}

/// Look at one record until it reports `wanted`, or the deadline passes, and answer the whole
/// `DescribeRecord` body reported then.
async fn record_settles_to(router: &MultiServiceRouter, record_id: &str, wanted: &str) -> Value {
    poll_until(
        record_id,
        || async {
            let (status, described) = call(router, "DescribeRecord", &json!({"Id": record_id})).await;
            assert_eq!(
                status, 200,
                "DescribeRecord({record_id}): expected 200, got {status} with {described}"
            );
            (described["RecordDetail"]["Status"].as_str() == Some(wanted)).then_some(described)
        },
        wanted,
    )
    .await
}

/// Look again until `look` answers, or the deadline passes: the loop waits for the CONDITION,
/// never for a fixed time, so a loaded host cannot fail a case a fast one passes.
async fn poll_until<T, F, Fut>(case: &str, mut look: F, wanted: &str) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let started = std::time::Instant::now();
    loop {
        if let Some(answered) = look().await {
            return answered;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected {wanted}, which it never reached"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
