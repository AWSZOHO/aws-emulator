// SPDX-License-Identifier: CC0-1.0

//! The resource-based POLICY a toolkit bootstrap's container-assets repository carries, as
//! Amazon ECR reports it after the deployment — every character of every value the template
//! resolved to, the resource-type segment of an ARN included.
//!
//! RULE: a policy document a resource declaration states reaches the owning service as the
//! TEXT of the document the declaration RESOLVED to, value for value — a string an intrinsic
//! composed is the characters that intrinsic produced and nothing is re-written inside it, so
//! an ARN-shaped value keeps every colon-separated field it was written with (a resource
//! portion of the `<type>:<id>` form keeps its `<type>:`, one of the `<type>/<id>` form keeps
//! its `<type>/`, and a path-shaped one keeps its leading `/`). Amazon ECR then stores and
//! reports that document: `SetRepositoryPolicy` takes `policyText` (`RepositoryPolicyText`,
//! `@length(0..10240)`) and `GetRepositoryPolicy` answers `policyText` under the same bound,
//! and neither models any rewriting of the document it carries
//! (`smithy_query(query="operation",operation="SetRepositoryPolicy,GetRepositoryPolicy")`).
//!
//! That is the declaration `cdk bootstrap` gives its container-assets repository: two
//! statements whose `Condition` narrows the pull to one service's resources by an
//! `aws:sourceArn` the template composes out of the partition, Region and account pseudo
//! parameters — the Lambda one over an ARN whose resource portion is `function:*`, the EMR
//! Serverless one over `/applications/*`.
//!
//! The rows differ along what the rule generalises over: the FORM of the ARN's resource
//! portion (`<type>:<id>`, `<type>/<id>`, a leading-slash path, and an id carrying both a
//! slash and a colon), HOW the value is composed (an `Fn::Sub` over pseudo parameters, an
//! `Fn::Join` over a `Ref` to one, and a literal the template writes out), the template
//! SPELLING (JSON and the YAML a toolkit's own template file is written in) and the
//! deployment path (`CreateStack` and a change set).
//!
//! Every expected value is computed from what the row declares, against the account and
//! Region the deployment runs in; nothing is fixed to one recorded environment.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, execute_change_set};
use crate::provisioned_ecr_repository::{deploy_until_settled, ecr};
use crate::stack_lifecycle::{
    member, router, settled_stack, wait_for_the_transition, xml_text, ACCOUNT_ID, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// One statement of the declared policy: the `aws:sourceArn` the condition narrows the pull
/// to, as the template STATES it, and the value that ARN must read back as.
struct Narrowing {
    /// What the statement's `Sid` names it, which is how the read finds it again.
    sid: &'static str,
    /// The service principal the pull is granted to.
    principal: &'static str,
    /// The `aws:sourceArn` value as the template writes it (an intrinsic, or a literal).
    declared: Value,
    /// The value it must read back as, once the intrinsics resolved.
    resolved: String,
}

/// The ARN forms the rule spans, each as one statement of one policy document.
///
/// The first two are the toolkit's own; the rest add the other resource forms an AWS ARN's
/// resource portion takes and the other ways a template composes one.
fn narrowings() -> Vec<Narrowing> {
    vec![
        // The resource portion of the `<type>:<id>` form: AWS writes a Lambda function's ARN
        // as `…:function:<name>`, so the `function:` segment is part of the value.
        Narrowing {
            sid: "LambdaECRImageRetrievalPolicy",
            principal: "lambda.amazonaws.com",
            declared: json!({
                "Fn::Sub":
                    "arn:${AWS::Partition}:lambda:${AWS::Region}:${AWS::AccountId}:function:*",
            }),
            resolved: format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:*"),
        },
        // A resource portion that is a PATH, which carries no resource-type segment at all:
        // AWS writes an EMR Serverless application's ARN as `…:/applications/<id>`.
        Narrowing {
            sid: "EmrServerlessImageRetrievalPolicy",
            principal: "emr-serverless.amazonaws.com",
            declared: json!({
                "Fn::Sub":
                    "arn:${AWS::Partition}:emr-serverless:${AWS::Region}:${AWS::AccountId}:\
                     /applications/*",
            }),
            resolved: format!("arn:aws:emr-serverless:{REGION}:{ACCOUNT_ID}:/applications/*"),
        },
        // Another `<type>:<id>` resource, from a service the issue this suite was written for
        // did not name: a state machine's ARN is `…:stateMachine:<name>`.
        Narrowing {
            sid: "StatesImageRetrievalPolicy",
            principal: "states.amazonaws.com",
            declared: json!({
                "Fn::Sub":
                    "arn:${AWS::Partition}:states:${AWS::Region}:${AWS::AccountId}:stateMachine:*",
            }),
            resolved: format!("arn:aws:states:{REGION}:{ACCOUNT_ID}:stateMachine:*"),
        },
        // The `<type>/<id>` form, composed by an `Fn::Join` over a `Ref` to a pseudo parameter
        // rather than by an `Fn::Sub`: a role's ARN is `…:role/<name>`.
        Narrowing {
            sid: "BuildRoleImageRetrievalPolicy",
            principal: "codebuild.amazonaws.com",
            declared: json!({
                "Fn::Join": [
                    "",
                    [
                        "arn:",
                        {"Ref": "AWS::Partition"},
                        ":iam::",
                        {"Ref": "AWS::AccountId"},
                        ":role/image-publishing/*",
                    ],
                ],
            }),
            resolved: format!("arn:aws:iam::{ACCOUNT_ID}:role/image-publishing/*"),
        },
        // A literal the template writes out itself, whose resource portion carries BOTH a
        // slash and a colon: a task definition's ARN is `…:task-definition/<family>:<revision>`.
        Narrowing {
            sid: "TaskImageRetrievalPolicy",
            principal: "ecs-tasks.amazonaws.com",
            declared: json!(format!(
                "arn:aws:ecs:{REGION}:{ACCOUNT_ID}:task-definition/assets:7"
            )),
            resolved: format!("arn:aws:ecs:{REGION}:{ACCOUNT_ID}:task-definition/assets:7"),
        },
    ]
}

/// The actions a pull grant names, as the toolkit's own statements name them.
const PULL_ACTIONS: [&str; 2] = ["ecr:BatchGetImage", "ecr:GetDownloadUrlForLayer"];

/// One statement as the TEMPLATE states it (`declared`), or as the read must report it
/// (`resolved`).
fn statement(narrowing: &Narrowing, declared: bool) -> Value {
    let source_arn = match declared {
        true => narrowing.declared.clone(),
        false => json!(narrowing.resolved),
    };
    json!({
        "Sid": narrowing.sid,
        "Effect": "Allow",
        "Principal": {"Service": narrowing.principal},
        "Action": PULL_ACTIONS,
        "Condition": {"StringLike": {"aws:sourceArn": source_arn}},
    })
}

/// The whole policy document, in either reading.
fn policy(declared: bool) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": narrowings()
            .iter()
            .map(|narrowing| statement(narrowing, declared))
            .collect::<Vec<Value>>(),
    })
}

/// The JSON template a row deploys: the repository's name chosen by the `Fn::If` a toolkit
/// template states it with, and the policy document above as its `RepositoryPolicyText`.
fn json_template(name: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "The toolkit stack a bootstrap installs",
        "Parameters": {
            "ContainerAssetsRepositoryName": {"Type": "String", "Default": ""},
        },
        "Conditions": {
            "HasCustomContainerAssetsRepositoryName": {
                "Fn::Not": [{"Fn::Equals": [{"Ref": "ContainerAssetsRepositoryName"}, ""]}],
            },
        },
        "Resources": {"ContainerAssetsRepository": {
            "Type": "AWS::ECR::Repository",
            "Properties": {
                "ImageTagMutability": "IMMUTABLE",
                "RepositoryName": {
                    "Fn::If": [
                        "HasCustomContainerAssetsRepositoryName",
                        {"Fn::Sub": "${ContainerAssetsRepositoryName}"},
                        {"Fn::Sub": name},
                    ],
                },
                "RepositoryPolicyText": policy(true),
            },
        }},
    })
    .to_string()
}

/// The repository the YAML row declares, whose name the template writes out.
const YAML_REPOSITORY: &str = "toolkit-yaml-container-assets";

/// The same declaration in the YAML spelling a toolkit's own template file is written in,
/// carrying the two statements that template states — each `aws:sourceArn` written as the
/// plain scalar of an `Fn::Sub`, colons and all.
const YAML_TEMPLATE: &str = concat!(
    "AWSTemplateFormatVersion: '2010-09-09'\n",
    "Resources:\n",
    "  ContainerAssetsRepository:\n",
    "    Type: AWS::ECR::Repository\n",
    "    Properties:\n",
    "      ImageTagMutability: IMMUTABLE\n",
    "      RepositoryName: toolkit-yaml-container-assets\n",
    "      RepositoryPolicyText:\n",
    "        Version: '2012-10-17'\n",
    "        Statement:\n",
    "          - Sid: LambdaECRImageRetrievalPolicy\n",
    "            Effect: Allow\n",
    "            Principal:\n",
    "              Service: lambda.amazonaws.com\n",
    "            Action:\n",
    "              - ecr:BatchGetImage\n",
    "              - ecr:GetDownloadUrlForLayer\n",
    "            Condition:\n",
    "              StringLike:\n",
    "                aws:sourceArn:\n",
    "                  Fn::Sub: arn:${AWS::Partition}:lambda:${AWS::Region}:${AWS::AccountId}:function:*\n",
    "          - Sid: EmrServerlessImageRetrievalPolicy\n",
    "            Effect: Allow\n",
    "            Principal:\n",
    "              Service: emr-serverless.amazonaws.com\n",
    "            Action:\n",
    "              - ecr:BatchGetImage\n",
    "              - ecr:GetDownloadUrlForLayer\n",
    "            Condition:\n",
    "              StringLike:\n",
    "                aws:sourceArn:\n",
    "                  Fn::Sub: arn:${AWS::Partition}:emr-serverless:${AWS::Region}:${AWS::AccountId}:/applications/*\n",
);

/// The document the YAML row must read back: the first two narrowings, resolved.
fn yaml_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": narrowings()
            .iter()
            .take(2)
            .map(|narrowing| statement(narrowing, false))
            .collect::<Vec<Value>>(),
    })
}

/// The policy Amazon ECR holds for `name`, as the document it parses back to.
async fn held_policy(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (http_status, answer) = ecr(
        router,
        "GetRepositoryPolicy",
        &json!({"repositoryName": name}),
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: ecr:GetRepositoryPolicy({name:?}) must answer 200 with the declared \
         policy, got {http_status} {answer}"
    );
    let reported = answer["policyText"].as_str().unwrap_or_default();
    serde_json::from_str(reported).unwrap_or_else(|_| json!(reported))
}

/// Assert the document the registry holds is the one the declaration resolved to, and name
/// each narrowing's own value beside it so a regression says WHICH ARN form moved.
fn assert_held(case: &str, held: &Value, expected: &Value, narrowings: &[Narrowing]) {
    for narrowing in narrowings {
        let sid = narrowing.sid;
        let actual = held["Statement"]
            .as_array()
            .and_then(|statements| {
                statements
                    .iter()
                    .find(|statement| statement["Sid"] == json!(sid))
            })
            .map(|statement| statement["Condition"]["StringLike"]["aws:sourceArn"].clone())
            .unwrap_or(Value::Null);
        assert_eq!(
            actual,
            json!(narrowing.resolved),
            "case {case:?}: statement {sid:?} must narrow the pull to {:?}, got {actual:?} \
             (the whole document was {held})",
            narrowing.resolved
        );
    }
    assert_eq!(
        held, expected,
        "case {case:?}: expected the declared policy document on the repository, got {held}"
    );
}

/// RULE: the policy document the declaration resolved to is what the repository carries —
/// every ARN form intact — whether the template is JSON or YAML.
#[tokio::test]
async fn a_declared_repository_policy_keeps_every_arn_form_it_was_written_with() {
    // (case, stack, repository, template, the document the read must answer)
    let rows: Vec<(&str, &str, &str, String, Value)> = vec![
        (
            "json, the five ARN forms under a name the template's Fn::If composed",
            "toolkit-policy-json",
            "toolkit-json-container-assets",
            json_template("toolkit-json-container-assets"),
            policy(false),
        ),
        (
            "yaml, the toolkit's own two statements as plain scalars",
            "toolkit-policy-yaml",
            YAML_REPOSITORY,
            YAML_TEMPLATE.to_string(),
            yaml_policy(),
        ),
    ];

    for (case, stack, repository, template, expected) in rows {
        // A router of its own per row, as the sibling registry suites build one, so a row
        // reads only what its own deployment created.
        let router = router();
        let (settled, reason) = deploy_until_settled(case, &router, stack, &template, &[]).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?} ({reason:?}); \
             the template was {template}"
        );
        let held = held_policy(&router, case, repository).await;
        let declared = narrowings();
        let asserted = match expected["Statement"].as_array().map(Vec::len) {
            Some(count) => &declared[..count],
            None => &declared[..],
        };
        assert_held(case, &held, &expected, asserted);
    }
}

/// RULE (the other deployment path): a change set deploys the same declaration, so the
/// document the repository carries is the same one — the plan path a deploying tool takes
/// changes nothing about the values it installs.
#[tokio::test]
async fn a_policy_deployed_through_a_change_set_carries_the_same_arns() {
    let case = "json, deployed through a CREATE change set";
    let stack = "toolkit-policy-change-set";
    let repository = "toolkit-plan-container-assets";
    let router = router();

    let (http_status, created) = create_change_set(
        &router,
        stack,
        "toolkit-deploy",
        &[
            member("ChangeSetType", "CREATE"),
            member("TemplateBody", &json_template(repository)),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: CreateChangeSet must answer 200, got {http_status} {created}"
    );
    wait_for_the_transition().await;
    let (http_status, executed) = execute_change_set(&router, "toolkit-deploy", Some(stack)).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: ExecuteChangeSet must answer 200, got {http_status} {executed}"
    );
    let described = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {described}"
    );

    let held = held_policy(&router, case, repository).await;
    assert_held(case, &held, &policy(false), &narrowings());
}
