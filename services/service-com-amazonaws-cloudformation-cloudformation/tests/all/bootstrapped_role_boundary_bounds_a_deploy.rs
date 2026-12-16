// SPDX-License-Identifier: CC0-1.0

//! The permissions boundary a DEPLOYED execution role carries, over a LATER deployment made as
//! that role: one stack installs the role under a ceiling naming a single service — the shape a
//! bootstrapping toolkit's template installs its deployment role in — and a second stack deploys
//! a resource through it, end to end over the wire.
//!
//! RULE under test: **the permissions boundary in force on the IAM role a stack operation acts as
//! caps every call CloudFormation makes while provisioning that stack, however the boundary came
//! to be attached to the role — "a permissions boundary sets the maximum permissions that an
//! identity-based policy can grant" — so a create whose action the ceiling does not admit is
//! never made: that resource reaches `CREATE_FAILED` carrying the owning service's own 403
//! authorization answer under the `AccessDenied` handler class, and the stack ROLLS BACK.** A
//! ceiling that does admit the call takes nothing out of the role's grants, and the deployment is
//! carried out.
//!
//! The rows differ along what the rule generalises over: what the ceiling says about the create
//! (an allow naming only another service, an explicit deny of every action of the called service,
//! an allow of every action but that service's, an allow of every action OF it, no ceiling at
//! all) and which service owns the declared resource — Amazon SQS and Amazon DynamoDB, so the
//! same ceiling is read over a resource of the service it names and over one of a service it does
//! not. Three rows are controls no gate refusing every call could pass.
//!
//! Where the sibling suite `service_role_boundary_caps_the_deployment.rs` attaches the ceiling to
//! a role created through IAM's own API and keeps a failed create exactly as it failed
//! (`DisableRollback`), this one takes the ceiling off a role a STACK declared — with the boundary
//! named in the declaration — and lets the failure roll the stack back, which is what a deploying
//! client reads as a refused deploy. Its IAM helpers are that suite's, called rather than copied.
//!
//! Nothing here waits on the wall clock: every wait polls for the CONDITION it is about (a stack
//! reporting a settled status, a resource's event being recorded) under the target's own generous
//! deadlines.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::dynamodb_table_resources::dynamodb;
use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, envelope_parts, failed_resource_reason,
    is_a_request_id, member, settled_stack, settled_stack_status, xml_text, REGION,
};
use crate::service_role_boundary_caps_the_deployment::{
    excluding, managed_policy, reported_boundary, statement,
};
use crate::service_role_permissions::trusts_cloudformation;
use crate::stack_lifecycle::{output_value, resource_event_statuses, ACCOUNT_ID};

/// The role session CloudFormation makes a stack's calls under, which is what an authorization
/// refusal of one of them names the caller by: a refusal names the SESSION of an assumed role.
const SESSION: &str = "AWSCloudFormation";

/// The `HandlerErrorCode` class a call that was not permitted is reported under.
const ACCESS_DENIED_CLASS: &str = "AccessDenied";

/// The HTTP status a service answers a call the caller is not authorized to make with, which the
/// diagnostic its SDK appends states.
const UNAUTHORIZED_STATUS: u16 = 403;

/// The name Amazon SQS's own SDK client carries, which is the service the diagnostic of a refused
/// provider call names (`Service: Sqs`).
const SQS_SDK_NAME: &str = "Sqs";

/// The logical id the bootstrap stack declares its execution role under, and the output it
/// publishes that role's ARN as.
const ROLE_LOGICAL_ID: &str = "CloudFormationExecutionRole";
const ROLE_ARN_OUTPUT: &str = "ExecutionRoleArn";

/// The parameter the bootstrap template takes the ceiling's policy ARN as: a toolkit's template
/// takes the boundary the client asked for as a parameter and names it on every role it installs,
/// so the declaration reads the ARN through a `Ref` rather than carrying it inline.
const BOUNDARY_PARAMETER: &str = "ExecutionRoleBoundary";

/// The service that OWNS the resource a row declares, which is the service the deployment's calls
/// about it are made to — so it is also the action namespace the ceiling is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Queue,
    Table,
}

impl Owner {
    /// The logical id the deployed template declares that resource under.
    fn logical_id(self) -> &'static str {
        match self {
            Self::Queue => "Queue",
            Self::Table => "Table",
        }
    }

    /// The IAM action a CREATE of that resource asks for, spelled as the service that refuses the
    /// call words an action in its OWN refusal: Amazon SQS words an action case-folded throughout
    /// (`sqs:createqueue`), and a service with no wording of its own names the action as its model
    /// spells the operation.
    fn created_by(self) -> &'static str {
        match self {
            Self::Queue => "sqs:createqueue",
            Self::Table => "dynamodb:CreateTable",
        }
    }
}

/// A router carrying CloudFormation, IAM — which holds the role and the managed policy that is
/// its ceiling — and the two services that own the declared resources, all on ONE engine, the
/// shape `core/router/src/lib.rs` mounts every service in.
fn bootstrapped_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
    );
    router
}

/// The template the bootstrap stack installs: ONE role trusting CloudFormation, allowed
/// everything by its own inline policy — so only the ceiling can decide anything — and, where the
/// deployment supplies one, carrying the boundary its declaration names.
fn bootstrap_template(role_name: &str, bounded: bool) -> String {
    let trust: Value =
        serde_json::from_str(&trusts_cloudformation()).expect("the trust policy is a document");
    let mut properties = json!({
        "RoleName": role_name,
        "AssumeRolePolicyDocument": trust,
        "Policies": [{
            "PolicyName": "deployment",
            "PolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [statement("Allow", "*", "*")],
            },
        }],
    });
    let mut template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {},
        "Outputs": {
            ROLE_ARN_OUTPUT: {"Value": {"Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"]}},
        },
    });
    if bounded {
        properties
            .as_object_mut()
            .expect("the declaration is an object")
            .insert(
                "PermissionsBoundary".to_string(),
                json!({"Ref": BOUNDARY_PARAMETER}),
            );
        template
            .as_object_mut()
            .expect("the template is an object")
            .insert(
                "Parameters".to_string(),
                json!({BOUNDARY_PARAMETER: {"Type": "String"}}),
            );
    }
    template["Resources"]
        .as_object_mut()
        .expect("the resources are an object")
        .insert(
            ROLE_LOGICAL_ID.to_string(),
            json!({"Type": "AWS::IAM::Role", "Properties": properties}),
        );
    template.to_string()
}

/// Deploy the bootstrap stack and answer the ARN of the execution role it installed, once IAM
/// itself reports the ceiling the declaration named as that role's boundary — the ceiling has to
/// be IAM's own record before any deployment can be judged against it.
async fn bootstrapped_execution_role(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    role_name: &str,
    boundary_arn: Option<&str>,
) -> String {
    let mut extra = vec![
        // The declaration NAMES the role it creates, which is what this capability covers.
        member("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
    ];
    if let Some(arn) = boundary_arn {
        extra.push(member("Parameters.member.1.ParameterKey", BOUNDARY_PARAMETER));
        extra.push(member("Parameters.member.1.ParameterValue", arn));
    }
    let body = bootstrap_template(role_name, boundary_arn.is_some());
    let (http_status, created) = create_stack(router, stack, &body, &extra).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: the bootstrap CreateStack must answer 200, got {http_status} {created}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the bootstrap stack must install the role, got {described}"
    );
    assert_eq!(
        reported_boundary(router, role_name).await.as_deref(),
        boundary_arn,
        "case {case:?}: IAM must report the boundary the role's declaration named"
    );
    output_value(&described, ROLE_ARN_OUTPUT).unwrap_or_else(|| {
        panic!("case {case:?}: the bootstrap stack published no {ROLE_ARN_OUTPUT}: {described}")
    })
}

/// The `Resources` section a deployment installs: the one resource its owner names.
fn declared(owner: Owner, resource: &str) -> Value {
    match owner {
        Owner::Queue => json!({
            Owner::Queue.logical_id(): {
                "Type": "AWS::SQS::Queue",
                "Properties": {"QueueName": resource},
            },
        }),
        Owner::Table => json!({
            Owner::Table.logical_id(): {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "TableName": resource,
                    "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                    "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                    "BillingMode": "PAY_PER_REQUEST",
                    "StreamSpecification": {"StreamEnabled": false},
                },
            },
        }),
    }
}

/// One deployed template around `resources`.
fn template(resources: Value) -> String {
    json!({"AWSTemplateFormatVersion": "2010-09-09", "Resources": resources}).to_string()
}

/// The ARN a policy statement — and an authorization refusal — names the row's resource by: the
/// ARN its owning service keys it under, built from the account and the name the declaration asked
/// for ("arn:aws:sqs:<region>:<account>:<queue name>";
/// "arn:aws:dynamodb:<region>:<account>:table/<table name>").
fn target_of(owner: Owner, resource: &str) -> String {
    match owner {
        Owner::Queue => format!("arn:aws:sqs:{REGION}:{ACCOUNT_ID}:{resource}"),
        Owner::Table => format!("arn:aws:dynamodb:{REGION}:{ACCOUNT_ID}:table/{resource}"),
    }
}

/// Whether the owning service holds the row's resource right now, read through that service's OWN
/// wire — which is what says whether the call was made at all.
async fn owning_service_holds(
    router: &MultiServiceRouter,
    case: &str,
    owner: Owner,
    resource: &str,
) -> bool {
    let (http_status, body) = match owner {
        Owner::Queue => sqs(router, "GetQueueUrl", &json!({"QueueName": resource})).await,
        Owner::Table => dynamodb(router, "DescribeTable", &json!({"TableName": resource})).await,
    };
    assert!(
        matches!(http_status, 200 | 400 | 404),
        "case {case:?}: the owning service answered {http_status} for {resource:?}: {body}"
    );
    http_status == 200
}

/// What one row expects of the deployment, and — where the ceiling withheld the call — which of
/// IAM's rules withheld it.
enum Expected {
    Created,
    /// An explicit `Deny` in the boundary, whose refusal NAMES the boundary.
    RefusedByTheCeilingsDeny,
    /// A ceiling that admits no action of the called service at all.
    RefusedForWantOfTheCeilingsAllow,
}

/// One row: what the role's declared ceiling says, which resource the deployment declares, and
/// whether it is carried out.
struct Row {
    case: &'static str,
    /// The stack this row deploys, which also names its role, its ceiling and its resource.
    stack: &'static str,
    /// The statements of the managed policy the role declaration names as its permissions
    /// boundary; `None` for a declaration naming no boundary at all.
    ceiling: Option<fn() -> Value>,
    owner: Owner,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        // The shape the rule exists for: a ceiling scoped to ONE service, over a deployment of a
        // resource of another.
        Row {
            case: "a ceiling naming only the other service of the app, over a queue",
            stack: "bnd-queue-elsewhere",
            ceiling: Some(|| json!([statement("Allow", "dynamodb:*", "*")])),
            owner: Owner::Queue,
            expected: Expected::RefusedForWantOfTheCeilingsAllow,
        },
        // A CONTROL over the SAME ceiling: it admits the service it names, so a resource of that
        // service is created under it.
        Row {
            case: "that same ceiling, over a table of the service it names",
            stack: "bnd-table-named",
            ceiling: Some(|| json!([statement("Allow", "dynamodb:*", "*")])),
            owner: Owner::Table,
            expected: Expected::Created,
        },
        Row {
            case: "a ceiling explicitly denying every action of the called service",
            stack: "bnd-queue-denied",
            ceiling: Some(|| {
                json!([
                    statement("Allow", "*", "*"),
                    statement("Deny", "sqs:*", "*"),
                ])
            }),
            owner: Owner::Queue,
            expected: Expected::RefusedByTheCeilingsDeny,
        },
        Row {
            case: "a ceiling over every action but the called service's",
            stack: "bnd-queue-not-this-service",
            ceiling: Some(|| json!([excluding("Allow", "sqs:*", "*")])),
            owner: Owner::Queue,
            expected: Expected::RefusedForWantOfTheCeilingsAllow,
        },
        // A CONTROL: a ceiling admitting every action of the called service takes nothing back out
        // of the role's grants.
        Row {
            case: "a ceiling over every action of the called service",
            stack: "bnd-queue-admitted",
            ceiling: Some(|| json!([statement("Allow", "sqs:*", "*")])),
            owner: Owner::Queue,
            expected: Expected::Created,
        },
        // A CONTROL: a declaration naming no boundary leaves the role capped by nothing.
        Row {
            case: "a declared role carrying no boundary at all",
            stack: "bnd-queue-unbounded",
            ceiling: None,
            owner: Owner::Queue,
            expected: Expected::Created,
        },
    ]
}

/// The sentence AWS refuses an unauthorized call with: the principal that asked, the action it
/// asked for, the resource it asked for, and which of IAM's rules withheld the call.
fn refusal_sentence(principal: &str, action: &str, resource: &str, clause: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {clause}"
    )
}

/// The principal a session of the role `role_name` is, which is what the refusal names.
fn session_principal(role_name: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT_ID}:assumed-role/{role_name}/{SESSION}")
}

/// Hold the resource's own `CREATE_FAILED` event to the refusal the owning service would have
/// answered: the class a call that was not permitted is filed under, the token of the resource
/// request, the diagnostic that service's SDK appends, and the sentence itself.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    resource: &str,
    sentence: &str,
) {
    let reason = failed_resource_reason(
        case,
        router,
        REGION,
        row.stack,
        row.owner.logical_id(),
        resource_status::CREATE_FAILED,
    )
    .await;
    let (quoted, token, class) = envelope_parts(case, &reason);
    assert_eq!(
        class, ACCESS_DENIED_CLASS,
        "case {case:?}: expected the failure classified as a call that was not permitted, got \
         {class:?} out of {reason:?}"
    );
    assert!(
        is_a_request_id(&token),
        "case {case:?}: expected the token of the resource request, got {token:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, SQS_SDK_NAME, UNAUTHORIZED_STATUS);
    assert!(
        quoted.contains(sentence),
        "case {case:?}: expected the refusal {sentence:?} for {resource:?} in the reason, got \
         {quoted:?}"
    );
}

/// RULE: a deployment's call the ceiling declared on its execution role does not admit is not
/// made, the resource fails with the refusal naming the rule — and the boundary — that withheld
/// it, and the stack rolls back; a ceiling that admits the call carries the deployment out.
#[tokio::test]
async fn a_deploy_outside_the_declared_ceiling_fails_that_resource_and_rolls_back() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: each row bootstraps into the one account its engine holds,
        // and the role, the ceiling and the resource are named per row inside it.
        let router = bootstrapped_router();
        let role_name = format!("{}-exec", row.stack);
        let boundary_arn = match row.ceiling {
            Some(build) => Some(
                managed_policy(&router, &format!("{}-ceiling", row.stack), build()).await,
            ),
            None => None,
        };
        let role_arn = bootstrapped_execution_role(
            &router,
            case,
            &format!("{}-bootstrap", row.stack),
            &role_name,
            boundary_arn.as_deref(),
        )
        .await;

        let resource = format!("{}-resource", row.stack);
        let (http_status, created) = create_stack(
            &router,
            row.stack,
            &template(declared(row.owner, &resource)),
            &[member("RoleARN", &role_arn)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: CreateStack must be accepted — the decision is the RESOURCE's, not \
             the request's — got {http_status} {created}"
        );

        let (wanted, clause) = match row.expected {
            Expected::Created => (status::CREATE_COMPLETE, None),
            Expected::RefusedByTheCeilingsDeny => {
                let arn = boundary_arn
                    .clone()
                    .unwrap_or_else(|| panic!("case {case:?}: this row states a ceiling"));
                (
                    status::ROLLBACK_COMPLETE,
                    Some(format!("with an explicit deny in a permissions boundary: {arn}")),
                )
            }
            Expected::RefusedForWantOfTheCeilingsAllow => (
                status::ROLLBACK_COMPLETE,
                Some(format!(
                    "because no permissions boundary allows the {} action",
                    row.owner.created_by()
                )),
            ),
        };
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, wanted,
            "case {case:?}: expected the deployment to settle {wanted}, got {settled}"
        );

        // What the owning service really holds, which is the point of the rule: a call that was
        // not made created nothing, and one that was made created the resource.
        let held = owning_service_holds(&router, case, row.owner, &resource).await;
        assert_eq!(
            held,
            clause.is_none(),
            "case {case:?}: expected the owning service to hold {resource:?} = {}, got {held}",
            clause.is_none()
        );

        let Some(clause) = clause else {
            continue;
        };
        let sentence = refusal_sentence(
            &session_principal(&role_name),
            row.owner.created_by(),
            &target_of(row.owner, &resource),
            &clause,
        );
        assert_refused(&router, case, &row, &resource, &sentence).await;
    }
}

/// RULE (what the rollback owes): a deployment one call outside the ceiling fails is rolled back
/// as a whole, so the resources it HAD created under that ceiling are deleted again and the stack
/// publishes none of them.
#[tokio::test]
async fn a_rolled_back_deploy_removes_what_it_created_inside_the_ceiling() {
    let case = "a ceiling naming one service, over a deployment that declares two";
    let stack = "bnd-mixed-estate";
    let router = bootstrapped_router();
    let role_name = format!("{stack}-exec");
    let boundary_arn = managed_policy(
        &router,
        &format!("{stack}-ceiling"),
        json!([statement("Allow", "dynamodb:*", "*")]),
    )
    .await;
    let role_arn = bootstrapped_execution_role(
        &router,
        case,
        &format!("{stack}-bootstrap"),
        &role_name,
        Some(&boundary_arn),
    )
    .await;

    let table = format!("{stack}-table");
    let queue = format!("{stack}-queue");
    let mut resources = declared(Owner::Table, &table);
    let declared_queue = declared(Owner::Queue, &queue);
    resources
        .as_object_mut()
        .expect("the resources are an object")
        .insert(
            Owner::Queue.logical_id().to_string(),
            declared_queue[Owner::Queue.logical_id()].clone(),
        );
    let (http_status, created) = create_stack(
        &router,
        stack,
        &template(resources),
        &[member("RoleARN", &role_arn)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: CreateStack must be accepted, got {http_status} {created}"
    );

    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the deployment to be rolled back, got {settled}"
    );
    let holds_queue = owning_service_holds(&router, case, Owner::Queue, &queue).await;
    assert!(
        !holds_queue,
        "case {case:?}: expected no queue {queue:?} — the create the ceiling withheld was never \
         made"
    );

    // The table the ceiling DOES admit was really created and then taken down again, which is
    // what makes this a rollback rather than a deployment that never got that far: its own events
    // carry the completed create and then the deletion.
    let recorded = resource_event_statuses(&router, case, stack, Owner::Table.logical_id()).await;
    assert!(
        recorded.contains(&resource_status::CREATE_COMPLETE.to_string()),
        "case {case:?}: expected the table {table:?} inside the ceiling to have been created, got \
         {recorded:?}"
    );
    assert!(
        recorded.contains(&resource_status::DELETE_COMPLETE.to_string()),
        "case {case:?}: expected the rollback to delete the table {table:?}, got {recorded:?}"
    );
    let holds_table = owning_service_holds(&router, case, Owner::Table, &table).await;
    assert!(
        !holds_table,
        "case {case:?}: expected the table {table:?} the deployment created to be removed again \
         by the rollback"
    );
}
