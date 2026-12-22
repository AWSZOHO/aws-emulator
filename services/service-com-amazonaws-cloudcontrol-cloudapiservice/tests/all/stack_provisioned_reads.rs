// SPDX-License-Identifier: CC0-1.0

//! Reading a resource a CLOUDFORMATION STACK provisioned, end to end over the wire.
//!
//! RULE: `GetResource` "can be used to return information about an existing resource in your
//! account and Amazon Web Services Region, whether those resources were provisioned using Cloud
//! Control API" — so a resource created in the service that OWNS it is the same resource this
//! API reads, addressed by the identifier that service minted, which is the
//! `PhysicalResourceId` the stack publishes for it. An identifier the owning service holds
//! nothing under still reads as the handler's own not-found verdict.
//!
//! Why a client cares: the documented deploy-then-operate pattern is exactly this — deploy with
//! a template, then read or patch the individual resources through this API. Refused, every
//! resource of every such deployment is unreadable, and a caller cannot tell a deleted resource
//! from one the emulator simply cannot see.
//!
//! The rows span what the rule generalises over: the FORM of the identifier the owning service
//! mints (a name the declaration chose, and an id Amazon EC2 assigned), and therefore the
//! owning service itself. Each row's expectation is read back from that service's OWN API, so
//! nothing is pinned to a value one run happened to mint.
//!
//! Nothing here waits out a span: the stack is polled to its terminal status.

use crate::emulator::{code, element, text, Emulator};

/// The template the one stack of these cases deploys: a role of this account and a VPC of this
/// Region, each of a type this service has no provider of its own for.
const TEMPLATE: &str = r#"{"Resources":{
    "Role":{"Type":"AWS::IAM::Role","Properties":{
      "RoleName":"stack-provisioned-role",
      "AssumeRolePolicyDocument":{"Version":"2012-10-17","Statement":[{
        "Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},
        "Action":"sts:AssumeRole"}]}}},
    "Net":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.70.0.0/16"}}
}}"#;

/// Deploy that template and answer the emulator it was deployed in.
async fn deployed(case: &str) -> Emulator {
    let emulator = Emulator::with_stack_provisioned_estate();
    let stack = "cc-stack-provisioned";
    let body = emulator
        .cfn_ok(
            "CreateStack",
            &[
                ("StackName", stack),
                ("TemplateBody", TEMPLATE),
                // A template that names an IAM resource of its own choosing is one
                // CloudFormation requires the caller to acknowledge.
                ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ],
        )
        .await;
    assert!(
        !element(&body, "StackId").is_empty(),
        "case {case:?}: the stack must be created, got {body}"
    );
    // Wait for the CONDITION — the stack has reached a terminal status — never for a span.
    let started = ::std::time::Instant::now();
    loop {
        let described = emulator
            .cfn_ok("DescribeStacks", &[("StackName", stack)])
            .await;
        let reached = element(&described, "StackStatus");
        if reached == "CREATE_COMPLETE" {
            return emulator;
        }
        assert!(
            reached.ends_with("_IN_PROGRESS"),
            "case {case:?}: expected the stack to complete, it reached {reached:?}: {described}"
        );
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the stack is still {reached:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(100)).await;
    }
}

/// The `PhysicalResourceId` the stack publishes for one of its resources.
async fn physical_id(emulator: &Emulator, logical_id: &str) -> String {
    let body = emulator
        .cfn_ok(
            "DescribeStackResources",
            &[
                ("StackName", "cc-stack-provisioned"),
                ("LogicalResourceId", logical_id),
            ],
        )
        .await;
    let id = element(&body, "PhysicalResourceId");
    assert!(
        !id.is_empty(),
        "expected the stack to publish a physical id for {logical_id:?}, got {body}"
    );
    id
}

#[tokio::test]
async fn a_resource_a_stack_provisioned_reads_by_the_identifier_its_owning_service_minted() {
    let case = "a role and a VPC a stack created";
    let emulator = deployed(case).await;

    // The role, addressed by the name IAM holds it under. The expectation is what IAM's OWN
    // read reports for that name.
    let role_name = physical_id(&emulator, "Role").await;
    let (status, iam) = emulator
        .iam("GetRole", &[("RoleName", role_name.as_str())])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: IAM must hold the role the stack created, got {status} {iam}"
    );
    let role_arn = element(&iam, "Arn");
    assert!(
        !role_arn.is_empty(),
        "case {case:?}: expected IAM to report the role's ARN, got {iam}"
    );

    let (status, read) = emulator.get("AWS::IAM::Role", &role_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the role to read through this API, got {status} {read:?}"
    );
    let description = read
        .get("ResourceDescription")
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        text(&description, "Identifier"),
        role_name,
        "case {case:?}: expected the read to report the identifier it was asked about, got \
         {read:?}"
    );
    let model: serde_json::Value =
        serde_json::from_str(&text(&description, "Properties")).unwrap_or_default();
    assert_eq!(
        text(&model, "Path"),
        element(&iam, "Path"),
        "case {case:?}: expected the model to carry the path IAM reports for the role, got \
         {model:?}"
    );

    // ...and the VPC, addressed by the id Amazon EC2 assigned, read back against that
    // service's own report of the same id.
    let vpc_id = physical_id(&emulator, "Net").await;
    let (status, ec2) = emulator
        .ec2("DescribeVpcs", &[("VpcId.1", vpc_id.as_str())])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 must hold the VPC the stack created, got {status} {ec2}"
    );
    let cidr = element(&ec2, "cidrBlock");

    let (status, read) = emulator.get("AWS::EC2::VPC", &vpc_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the VPC to read through this API, got {status} {read:?}"
    );
    let description = read
        .get("ResourceDescription")
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        text(&description, "Identifier"),
        vpc_id,
        "case {case:?}: expected the read to report the identifier it was asked about, got \
         {read:?}"
    );
    let model: serde_json::Value =
        serde_json::from_str(&text(&description, "Properties")).unwrap_or_default();
    assert_eq!(
        text(&model, "CidrBlock"),
        cidr,
        "case {case:?}: expected the model to carry the address range Amazon EC2 reports for \
         the VPC, got {model:?}"
    );
}

#[tokio::test]
async fn an_identifier_the_owning_service_holds_nothing_under_still_reads_as_not_found() {
    let case = "identifiers no owning service holds";
    let emulator = deployed(case).await;

    // One row per form of identifier the rule covers, each naming a resource of the right form
    // that neither this service nor the owning service holds: the read establishes nothing, so
    // it is still the owning handler's own not-found verdict.
    for (type_name, identifier) in [
        ("AWS::IAM::Role", "a-role-nothing-created"),
        ("AWS::EC2::VPC", "vpc-0ffffffffffffffff"),
    ] {
        let (status, body) = emulator.get(type_name, identifier).await;
        assert_ne!(
            status, 200,
            "case {case:?} / {type_name}: expected a resource nothing holds to be refused, got \
             {body:?}"
        );
        assert_eq!(
            code(&body),
            "ResourceNotFoundException",
            "case {case:?} / {type_name}: expected the modelled refusal, got {body:?}"
        );
    }

    // ...and the resources the stack DID create still read, so the refusal above is about the
    // identifier rather than about the type.
    let role_name = physical_id(&emulator, "Role").await;
    let (status, read) = emulator.get("AWS::IAM::Role", &role_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the role the stack created to read, got {status} {read:?}"
    );
}
