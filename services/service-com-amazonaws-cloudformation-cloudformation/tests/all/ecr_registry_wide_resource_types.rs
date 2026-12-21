// SPDX-License-Identifier: CC0-1.0

//! The two Amazon ECR REGISTRY-WIDE resource types a stack may declare — the private registry's
//! own scanning configuration, and one repository creation template of that registry — end to
//! end over the wire each service speaks.
//!
//! RULE under test: **a resource type Amazon Web Services publishes is one a submitted template
//! may declare, and a stack that declares it CREATES the resource in the service that owns it**
//! — so `CreateStack` is accepted rather than refused `Template format error: Unrecognized
//! resource types: [<types>]`, the owning service's own read answers the configuration the
//! declaration asked for, `Ref` resolves to the type's primary identifier, a later deployment
//! that states a property differently reaches that service's own update call, and the stack's
//! deletion takes the resource away again.
//!
//! Why it matters: a type the catalogue does not carry cannot be deployed by template at all —
//! the stack never exists, so every downstream read of what it would have configured is
//! unreachable — and a type admitted but never provisioned leaves the stack claiming a resource
//! the service does not have.
//!
//! The rows differ along what the rule generalises over: WHICH of the two types the declaration
//! is of — a registry SINGLETON identified by the registry it configures, and a NAMED resource
//! identified by the prefix its declaration states — which property a second deployment states
//! differently, and the template spelling (JSON and YAML).
//!
//! Everything goes through the one router `harness.rs` builds, over each service's own wire:
//! CloudFormation's awsQuery, Amazon ECR's awsJson1.1.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioned_ecr_repository::{deploy_until_settled, ecr, update_until_settled};
use crate::stack_lifecycle::{
    call, describe_stack, member, output_value, router, xml_text, ACCOUNT_ID,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// case here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The scanning configuration Amazon ECR reports for this registry — the one every such registry
/// has, defined or not.
async fn registry_scanning_configuration(router: &MultiServiceRouter) -> Value {
    let (status, body) = ecr(router, "GetRegistryScanningConfiguration", &json!({})).await;
    assert_eq!(
        status, 200,
        "GetRegistryScanningConfiguration answered {status}: {body}"
    );
    body["scanningConfiguration"].clone()
}

/// The repository creation template Amazon ECR holds under `prefix`, or `None` when it holds
/// none.
async fn creation_template(router: &MultiServiceRouter, prefix: &str) -> Option<Value> {
    let (status, body) = ecr(
        router,
        "DescribeRepositoryCreationTemplates",
        &json!({"prefixes": [prefix]}),
    )
    .await;
    if status != 200 {
        return None;
    }
    body["repositoryCreationTemplates"]
        .as_array()
        .and_then(|held| held.first())
        .cloned()
}

/// Delete the stack `name` and wait for its deletion to settle, through the suite-wide waiter —
/// which answers the empty body for a stack this service no longer reports at all, the state a
/// completed deletion can leave behind.
async fn delete_until_settled(case: &str, router: &MultiServiceRouter, name: &str) {
    let (code, body) = call(router, "DeleteStack", &[member("StackName", name)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack({name}) answered {code}: {body}"
    );
    let settled =
        crate::harness::settled_stack(case, router, crate::stack_lifecycle::REGION, name).await;
    let reported = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert!(
        reported == status::DELETE_COMPLETE || settled.is_empty(),
        "case {case:?}: expected the stack's deletion to complete, got {reported:?}"
    );
}

/// Assert a deployment completed, naming the resource's own failure reason when it did not.
async fn assert_created(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
    settled: &str,
) {
    if settled == status::CREATE_COMPLETE {
        return;
    }
    let reason = crate::stack_lifecycle::resource_event_reason(
        router,
        stack,
        logical_id,
        "CREATE_FAILED",
    )
    .await;
    panic!("case {case:?}: expected the create to complete, got {settled:?} ({reason:?})");
}

/// The registry a configuration of this registry reports, which is the account this emulator
/// mints (`RegistryId`: `^[0-9]{12}$`).
fn registry_id() -> &'static str {
    ACCOUNT_ID
}

/// RULE, for the registry SINGLETON: the declaration reaches
/// `PutRegistryScanningConfiguration`, so that registry reports the scan type and the rules the
/// template asked for; `Ref` and `Fn::GetAtt RegistryId` both resolve to the registry it
/// configures; a later deployment that states the configuration differently replaces the one in
/// force rather than doubling it; and the stack's deletion puts the registry back to the
/// configuration a registry with none defined reports.
#[tokio::test]
async fn a_declared_registry_scanning_configuration_is_written_to_the_registry() {
    let case = "an enhanced scanning configuration over two rules";
    let router = router();
    let stack = "ecr-registry-scanning";
    let template = json!({
        "Resources": {"Scanning": {
            "Type": "AWS::ECR::RegistryScanningConfiguration",
            "Properties": {
                "ScanType": "ENHANCED",
                "Rules": [
                    {
                        "ScanFrequency": "CONTINUOUS_SCAN",
                        "RepositoryFilters": [{"Filter": "prod/*", "FilterType": "WILDCARD"}],
                    },
                    {
                        "ScanFrequency": "SCAN_ON_PUSH",
                        "RepositoryFilters": [{"Filter": "staging", "FilterType": "WILDCARD"}],
                    },
                ],
            },
        }},
        "Outputs": {
            "ScanningRef": {"Value": {"Ref": "Scanning"}},
            "Registry": {"Value": {"Fn::GetAtt": ["Scanning", "RegistryId"]}},
        },
    })
    .to_string();

    let (settled, _) = deploy_until_settled(case, &router, stack, &template, &[]).await;
    assert_created(case, &router, stack, "Scanning", &settled).await;

    let held = registry_scanning_configuration(&router).await;
    assert_eq!(
        held["scanType"],
        json!("ENHANCED"),
        "case {case:?}: expected the declared scan type, got {held}"
    );
    let rules = held["rules"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        rules.len(),
        2,
        "case {case:?}: expected the two declared rules, got {held}"
    );
    assert_eq!(
        rules[0],
        json!({
            "scanFrequency": "CONTINUOUS_SCAN",
            "repositoryFilters": [{"filter": "prod/*", "filterType": "WILDCARD"}],
        }),
        "case {case:?}: expected the first declared rule, got {held}"
    );
    assert_eq!(
        rules[1],
        json!({
            "scanFrequency": "SCAN_ON_PUSH",
            "repositoryFilters": [{"filter": "staging", "filterType": "WILDCARD"}],
        }),
        "case {case:?}: expected the second declared rule, got {held}"
    );

    // The identity the type publishes is the REGISTRY it configures, which is what both return
    // values resolve to.
    let (code, described) = describe_stack(&router, stack).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks answered {code}: {described}"
    );
    assert_eq!(
        output_value(&described, "ScanningRef").as_deref(),
        Some(registry_id()),
        "case {case:?}: expected Ref to resolve to the registry, got {described}"
    );
    assert_eq!(
        output_value(&described, "Registry").as_deref(),
        Some(registry_id()),
        "case {case:?}: expected the RegistryId attribute, got {described}"
    );

    // A second deployment states the configuration differently: the put is documented to create
    // OR update it, so the configuration in force is replaced rather than doubled.
    let after = json!({
        "Resources": {"Scanning": {
            "Type": "AWS::ECR::RegistryScanningConfiguration",
            "Properties": {
                "ScanType": "BASIC",
                "Rules": [{
                    "ScanFrequency": "SCAN_ON_PUSH",
                    "RepositoryFilters": [{"Filter": "*", "FilterType": "WILDCARD"}],
                }],
            },
        }},
    })
    .to_string();
    let (settled, reason) = update_until_settled(case, &router, stack, &after, &[]).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the in-place update to complete, got {settled:?} ({reason:?})"
    );
    let held = registry_scanning_configuration(&router).await;
    assert_eq!(
        held,
        json!({
            "scanType": "BASIC",
            "rules": [{
                "scanFrequency": "SCAN_ON_PUSH",
                "repositoryFilters": [{"filter": "*", "filterType": "WILDCARD"}],
            }],
        }),
        "case {case:?}: expected the update to replace the configuration in force, got {held}"
    );

    // ...and the stack's deletion puts the registry back to the configuration one with no
    // configuration defined reports: the BASIC scan type with no rules.
    delete_until_settled(case, &router, stack).await;
    let held = registry_scanning_configuration(&router).await;
    assert_eq!(
        held,
        json!({"scanType": "BASIC", "rules": []}),
        "case {case:?}: expected the removal to put the registry back to its default \
         configuration, got {held}"
    );
}

/// RULE, for the NAMED resource: the declaration reaches
/// `CreateRepositoryCreationTemplate`, so that registry reports the template under the prefix the
/// declaration states; `Ref` resolves to that prefix, which is the type's primary identifier; a
/// later deployment that states a property differently reaches
/// `UpdateRepositoryCreationTemplate` and the template keeps its prefix; and the stack's deletion
/// takes it off the registry.
///
/// The rows differ along the template spelling and along WHICH property the second deployment
/// states differently — the description a client reads, and the tag mutability every repository
/// created under the prefix is given.
#[tokio::test]
async fn a_declared_repository_creation_template_is_registered_in_the_registry() {
    // (case, the stack, the prefix, the template bodies the two deployments submit, the
    // description and the tag mutability the registry must then report)
    struct Row {
        case: &'static str,
        stack: &'static str,
        prefix: &'static str,
        first: String,
        second: String,
        description: &'static str,
        mutability: &'static str,
    }
    let rows = vec![
        Row {
            case: "a template whose description the update re-words, JSON spelling",
            stack: "ecr-creation-template-json",
            prefix: "platform",
            first: json!({
                "Resources": {"Template": {
                    "Type": "AWS::ECR::RepositoryCreationTemplate",
                    "Properties": {
                        "Prefix": "platform",
                        "AppliedFor": ["PULL_THROUGH_CACHE"],
                        "Description": "the first wording",
                        "ImageTagMutability": "MUTABLE",
                        "EncryptionConfiguration": {"EncryptionType": "AES256"},
                        "ResourceTags": [{"Key": "team", "Value": "platform"}],
                    },
                }},
                "Outputs": {"TemplateRef": {"Value": {"Ref": "Template"}}},
            })
            .to_string(),
            second: json!({
                "Resources": {"Template": {
                    "Type": "AWS::ECR::RepositoryCreationTemplate",
                    "Properties": {
                        "Prefix": "platform",
                        "AppliedFor": ["PULL_THROUGH_CACHE"],
                        "Description": "the second wording",
                        "ImageTagMutability": "MUTABLE",
                        "EncryptionConfiguration": {"EncryptionType": "AES256"},
                        "ResourceTags": [{"Key": "team", "Value": "platform"}],
                    },
                }},
            })
            .to_string(),
            description: "the second wording",
            mutability: "MUTABLE",
        },
        Row {
            case: "a template whose tag mutability the update hardens, YAML spelling",
            stack: "ecr-creation-template-yaml",
            prefix: "mirror/docker",
            first: "\
Resources:
  Template:
    Type: AWS::ECR::RepositoryCreationTemplate
    Properties:
      Prefix: mirror/docker
      AppliedFor:
        - PULL_THROUGH_CACHE
        - CREATE_ON_PUSH
      Description: the cached upstream
      ImageTagMutability: MUTABLE
Outputs:
  TemplateRef:
    Value: !Ref Template
"
            .to_string(),
            second: "\
Resources:
  Template:
    Type: AWS::ECR::RepositoryCreationTemplate
    Properties:
      Prefix: mirror/docker
      AppliedFor:
        - PULL_THROUGH_CACHE
        - CREATE_ON_PUSH
      Description: the cached upstream
      ImageTagMutability: IMMUTABLE
"
            .to_string(),
            description: "the cached upstream",
            mutability: "IMMUTABLE",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let (settled, _) = deploy_until_settled(case, &router, row.stack, &row.first, &[]).await;
        assert_created(case, &router, row.stack, "Template", &settled).await;

        let held = creation_template(&router, row.prefix).await;
        assert_eq!(
            held.as_ref()
                .and_then(|held| held.get("prefix"))
                .and_then(Value::as_str),
            Some(row.prefix),
            "case {case:?}: expected Amazon ECR to hold the template under {:?}, got {held:?}",
            row.prefix
        );

        // "Ref returns the Prefix": the primary identifier of the type is the namespace the
        // template applies to, which is the handle every later call addresses it by.
        let (code, described) = describe_stack(&router, row.stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks answered {code}: {described}"
        );
        assert_eq!(
            output_value(&described, "TemplateRef").as_deref(),
            Some(row.prefix),
            "case {case:?}: expected Ref to resolve to the prefix, got {described}"
        );
        let (code, resources) = call(
            &router,
            "DescribeStackResources",
            &[
                member("StackName", row.stack),
                member("LogicalResourceId", "Template"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackResources answered {code}: {resources}"
        );
        assert_eq!(
            xml_text(&resources, "PhysicalResourceId").as_deref(),
            Some(row.prefix),
            "case {case:?}: expected the prefix as the physical id, got {resources}"
        );

        // The second deployment states a property the update call carries, so the template the
        // stack registered is re-stated rather than replaced.
        let (settled, reason) =
            update_until_settled(case, &router, row.stack, &row.second, &[]).await;
        assert_eq!(
            settled,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the in-place update to complete, got {settled:?} \
             ({reason:?})"
        );
        let held = creation_template(&router, row.prefix).await;
        assert_eq!(
            held.as_ref()
                .and_then(|held| held.get("description"))
                .and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected the description the update states, got {held:?}"
        );
        assert_eq!(
            held.as_ref()
                .and_then(|held| held.get("imageTagMutability"))
                .and_then(Value::as_str),
            Some(row.mutability),
            "case {case:?}: expected the tag mutability the update states, got {held:?}"
        );
        assert_eq!(
            held.as_ref()
                .and_then(|held| held.get("prefix"))
                .and_then(Value::as_str),
            Some(row.prefix),
            "case {case:?}: expected the template to keep its prefix, got {held:?}"
        );

        // ...and the stack's deletion takes the template off the registry.
        delete_until_settled(case, &router, row.stack).await;
        let held = creation_template(&router, row.prefix).await;
        assert!(
            held.is_none(),
            "case {case:?}: expected the removal to take the template off the registry, got \
             {held:?}"
        );
    }
}

/// Neither declaration is ever answered with the refusal a type CloudFormation does not know
/// gets: the catalogue carries both types, whichever operation a client submits the body to.
#[tokio::test]
async fn both_registry_wide_types_are_admitted_by_every_operation_that_takes_a_template() {
    let router = router();
    // (case, the body declaring the type)
    let rows: [(&str, String); 2] = [
        (
            "the registry's scanning configuration",
            json!({"Resources": {"Scanning": {
                "Type": "AWS::ECR::RegistryScanningConfiguration",
                "Properties": {"ScanType": "BASIC"},
            }}})
            .to_string(),
        ),
        (
            "one repository creation template",
            json!({"Resources": {"Template": {
                "Type": "AWS::ECR::RepositoryCreationTemplate",
                "Properties": {"Prefix": "admitted", "AppliedFor": ["REPLICATION"]},
            }}})
            .to_string(),
        ),
    ];
    for (case, template) in rows {
        for operation in ["ValidateTemplate", "GetTemplateSummary"] {
            let (code, body) = call(
                &router,
                operation,
                &[member("TemplateBody", &template)],
            )
            .await;
            let message = xml_text(&body, "Message").unwrap_or_default();
            assert!(
                !message.starts_with(UNRECOGNIZED_PREFIX),
                "case {case:?}: expected {operation} to recognise the type, got {message:?}"
            );
            assert_eq!(
                code, 200,
                "case {case:?}: expected {operation} to answer 200, got {code} with {body}"
            );
        }
    }
}
