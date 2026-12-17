// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Security Hub **v2** resources deploys them INTO
//! Security Hub.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is deployed through the
//! owning service's own control plane — so every value the stack publishes for such a resource
//! is one that service really holds and reports from its own reads, and removing the stack
//! stops those resources existing.**
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the identifiers and makes the calls; Security Hub serves them and holds the resources), so
//! this suite lives here: a crate-local test can only ever see one side of it. It is kept to
//! the SMALLEST body that sees both sides, because every suite in this directory is linked into
//! one binary that is already at its link budget — the halves each crate owns alone (the
//! catalogue and the schema's range table, and the V2 resources' own lifecycle, quota and
//! refusals) are tested in those crates, over tables this one does not repeat.
//!
//! The rows differ along what the rule generalises over: the Region deployed in, the rule's
//! logical id and priority (each published bound of the range), and the linking mode and linked
//! Regions the aggregator states.
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]).
//!
//! The awsQuery form encoder, the XML readers and the CloudFormation caller are the test
//! crate's own ([`crate::query_wire`],
//! [`crate::cloudformation_provisions_s3vectors_resources`]), not another copy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_s3vectors_resources::{authorization, cloudformation};
use crate::query_wire::{form_encode, opt_element, outputs_of};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses
/// — and the deadline is only a safety net so a wait that will never be satisfied still ends.
/// It is far above every clock-owed span involved, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Security Hub's signing name, which is also its ARN namespace (that model's own `sigv4Name`
/// and `awsService.arnNamespace`).
const SECURITYHUB: &str = "securityhub";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The three resource types the template below declares.
const HUB_V2: &str = "AWS::SecurityHub::HubV2";
const AGGREGATOR_V2: &str = "AWS::SecurityHub::AggregatorV2";
const AUTOMATION_RULE_V2: &str = "AWS::SecurityHub::AutomationRuleV2";

/// The published bounds of a rule's priority. Source: `RuleOrder`'s own target in the Security
/// Hub model — `RuleOrderValueV2` carries `@range(min: 1.0, max: 1000.0)`
/// (`smithy_query(query="operation", operation="CreateAutomationRuleV2")`).
const MIN_RULE_ORDER: i64 = 1;
const MAX_RULE_ORDER: i64 = 1000;

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
    );
    router
}

/// Call one Security Hub read over its restJson1 wire, signed for `region`.
async fn securityhub(router: &MultiServiceRouter, region: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("{SECURITYHUB}.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(SECURITYHUB, region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The `DescribeStacks` answer once the stack rests in a status that is not in progress — or
/// once it is GONE, which a delete leaves it — or the last one read when the deadline passes.
async fn settled_stack(router: &MultiServiceRouter, region: &str, stack: &str) -> (u16, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        let settled = status != 200
            || opt_element(&body, "StackStatus")
                .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= deadline {
            return (status, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the Region it deploys in, the logical ids and the values the template declares.
struct Row {
    case: &'static str,
    region: &'static str,
    rule_logical_id: &'static str,
    rule_name: &'static str,
    rule_order: i64,
    region_linking_mode: &'static str,
    linked_regions: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the reported estate: hub, aggregator and rule, deployed in us-east-1",
            region: "us-east-1",
            rule_logical_id: "Rule",
            rule_name: "elevate-critical",
            rule_order: MIN_RULE_ORDER,
            region_linking_mode: "ALL_REGIONS",
            linked_regions: "",
        },
        Row {
            case: "another Region and logical id, the ceiling of the range, linked Regions",
            region: "eu-west-2",
            rule_logical_id: "OcsfRule",
            rule_name: "tag-findings",
            rule_order: MAX_RULE_ORDER,
            region_linking_mode: "SPECIFIED_REGIONS",
            linked_regions: r#", "LinkedRegions": ["us-east-1", "ap-south-1"]"#,
        },
    ]
}

/// A stack declaring the three Security Hub v2 types reaches `CREATE_COMPLETE`, publishes the
/// ARNs that service answered, and the rule reads back through Security Hub's own read with the
/// values the template declared — then stops existing with the stack.
#[tokio::test]
async fn a_stack_deploys_the_security_hub_v2_resources_it_declares() {
    for row in rows() {
        let case = row.case;
        let region = row.region;
        // An emulator of its own per row: the subscription and the aggregator are one per
        // account, so what each case is about is its own deployment.
        let router = build_router();
        let stack = "securityhub-v2-round-trip";
        let template = format!(
            r#"{{"Resources": {{
                 "Hub": {{"Type": "{HUB_V2}", "Properties": {{"Tags": {{"owner": "soc"}}}}}},
                 "Aggregator": {{"Type": "{AGGREGATOR_V2}", "DependsOn": "Hub",
                   "Properties": {{"RegionLinkingMode": "{mode}"{linked}}}}},
                 "{rule}": {{"Type": "{AUTOMATION_RULE_V2}", "DependsOn": "Hub",
                   "Properties": {{
                     "RuleName": "{name}",
                     "Description": "{name} description",
                     "RuleOrder": {order},
                     "Criteria": {{"OcsfFindingCriteria": {{"CompositeOperator": "AND"}}}},
                     "Actions": [{{"Type": "FINDING_FIELDS_UPDATE",
                       "FindingFieldsUpdate": {{"SeverityId": 1}}}}]}}}}}},
               "Outputs": {{
                 "RuleRef": {{"Value": {{"Ref": "{rule}"}}}},
                 "HubArn": {{"Value": {{"Ref": "Hub"}}}},
                 "AggregatorArn": {{"Value": {{"Ref": "Aggregator"}}}}}}}}"#,
            mode = row.region_linking_mode,
            linked = row.linked_regions,
            rule = row.rule_logical_id,
            name = row.rule_name,
            order = row.rule_order,
        );

        let (status, created) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must accept a body declaring types AWS publishes, got \
             {status} with {created}"
        );

        let (_, described) = settled_stack(&router, region, stack).await;
        let settled = opt_element(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {settled:?} \
             ({described})"
        );

        // Every identifier the stack published is the one Security Hub answers for the
        // resource, in the form that service's own ARNs carry.
        let outputs = outputs_of(&described);
        let rule_arn = outputs.get("RuleRef").cloned().unwrap_or_default();
        let prefix = format!("arn:aws:{SECURITYHUB}:{region}:{ACCOUNT}:");
        assert_eq!(
            (
                outputs.get("HubArn").map(String::as_str),
                rule_arn.starts_with(&format!("{prefix}automation-rulev2/")),
                outputs
                    .get("AggregatorArn")
                    .is_some_and(|arn| arn.starts_with(&format!("{prefix}aggregatorv2/"))),
            ),
            (Some(format!("{prefix}hubv2/default").as_str()), true, true),
            "case {case:?}: expected the ARNs Security Hub answers for the three resources, got \
             {outputs:?}"
        );

        // The RULE reads back through Security Hub's own read, with what the template declared.
        // Its `Identifier` is a SINGLE path segment, so the ARN's own `/` is escaped
        // ([`form_encode`]) and the server decodes the label back to the ARN.
        let (status, read) = securityhub(
            &router,
            region,
            &format!("/automationrulesv2/{}", form_encode(&rule_arn)),
        )
        .await;
        assert_eq!(
            (
                status,
                read["RuleName"].as_str(),
                read["Description"].as_str(),
                read["RuleOrder"].as_f64(),
                read["Actions"][0]["Type"].as_str(),
            ),
            (
                200,
                Some(row.rule_name),
                Some(format!("{} description", row.rule_name).as_str()),
                Some(row.rule_order as f64),
                Some("FINDING_FIELDS_UPDATE"),
            ),
            "case {case:?}: expected GetAutomationRuleV2({rule_arn}) to report what the template \
             declared, got {status} with {read}"
        );

        // Deleting the stack removes what it created: the subscription its resources lived
        // inside is disabled, so that service holds none of them.
        let (status, deleted) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} with {deleted}"
        );
        settled_stack(&router, region, stack).await;
        let (status, hub) = securityhub(&router, region, "/hubv2").await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the subscription to be gone with the stack, got {status} \
             with {hub}"
        );
    }
}
