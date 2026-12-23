// SPDX-License-Identifier: CC0-1.0

//! The other two Amazon EMR on EKS resources a stack declares — `AWS::EMRContainers::JobTemplate`
//! and `AWS::EMRContainers::SecurityConfiguration` — read back through that service's own wire.
//!
//! RULE: a resource type Amazon Web Services publishes in the CloudFormation registry belongs to
//! the catalogue a submitted template is held to, so a body declaring it is ADMITTED and then
//! PROVISIONED through the owning service's own create — the identity the stack publishes being
//! the one that service assigned — while a declared property outside the form the type's schema
//! states for it fails the RESOURCE's own pre-deployment validation and rolls the stack back.
//! `Template format error: Unrecognized resource types: [<types>]` is reserved for a type
//! CloudFormation genuinely does not support, which no row here may ever see.
//!
//! For each of these two types that identity is the `arn` its create builds around the `id` it
//! mints (`ResourceIdString`, `@pattern ^[0-9a-z]+$`) — "Ref returns the ARN" — with `Fn::GetAtt`
//! reading that `Arn`, the `Id` inside it and the `CreatedBy` that service records.
//!
//! The rows differ along what the rule generalises over: how much of the type's property tree the
//! declaration states (the three members a job template cannot be created without, versus the
//! parameter configuration, the job tags, the application configuration overrides and the
//! encryption key beside them), which form the patterned member takes (a release label, the
//! `${Parameter}` a job template parameter is stated as), whether the declaration carries the
//! type's own `Tags`, what the resource is NAMED, and the template spelling (JSON and YAML, the
//! latter with the short-form intrinsic tags).
//!
//! Everything goes over the wire each service speaks through one router carrying both of them on
//! one engine, so what is asserted is what a client that deploys the template and then calls EMR
//! on EKS observes. Nothing here waits out a span: every wait polls the CONDITION until it holds
//! or a generous deadline passes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::is_recognized;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::emr_containers_virtual_cluster_provisioning::{emr_containers, emulator, poll_until};
use crate::harness::{
    call, create_stack, member, settled_stack, settled_stack_status, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_lifecycle::output_value;
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The two types under test, as a template declares them.
const JOB_TEMPLATE: &str = "AWS::EMRContainers::JobTemplate";
const SECURITY_CONFIGURATION: &str = "AWS::EMRContainers::SecurityConfiguration";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for two types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The `StackStatus` a completed create reports, and the one a create CloudFormation refused
/// before provisioning settles at once it has been rolled back.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The logical ids the templates below declare the resources under.
const JOB_TEMPLATE_ID: &str = "JobTemplate";
const SECURITY_CONFIGURATION_ID: &str = "SecurityConfiguration";
const ROLE_ID: &str = "JobRole";

/// The capability a template declaring an `AWS::IAM::Role` is submitted under.
const CAPABILITY_IAM: &str = "CAPABILITY_IAM";

/// The validation CloudFormation names for the check that holds a declaration's properties to its
/// type's schema, the `EventType` a validation result is reported under, and the status and
/// failure mode a failed one carries. Source: the model's `EventType` enum and
/// `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
const VALIDATION_STATUS_FAILED: &str = "FAILED";
const VALIDATION_FAIL_MODE: &str = "FAIL";

/// The form a job template's release version is published in: `JobTemplateData$releaseLabel`'s
/// `@pattern` (source: `smithy_query(query="shape", shape="JobTemplateData")` of the
/// `com-amazonaws-emrcontainers-awschicagowebservice` model), which the type's schema states for
/// that member. Written out here rather than imported, so a wrong constant in the implementation
/// cannot make this suite pass.
const RELEASE_LABEL_PATTERN: &str = r"^([\.\-_/A-Za-z0-9]+|\$\{[a-zA-Z]\w*\})$";

/// The principal Amazon EMR on EKS records as having created a resource, which is the one IAM user
/// this emulator publishes (`state::caller_identity_arn` of that service).
fn created_by() -> String {
    format!("arn:aws:iam::{}:user/emulator", engine::emulator_account_id())
}

/// The ARN that service builds for one job template or security configuration around the id it
/// minted, read off the modelled `JobTemplateArn` / `SecurityConfigurationArn` patterns.
fn emr_containers_arn(path: &str, id: &str) -> String {
    format!(
        "arn:aws:emr-containers:{REGION}:{}:{path}/{id}",
        engine::emulator_account_id()
    )
}

/// The trust policy the `AWS::IAM::Role` every template here declares carries, so the role is one
/// IAM accepts and its `Arn` is an ARN EMR on EKS accepts as an execution role.
fn job_role() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": "emr-containers.amazonaws.com"},
                    "Action": "sts:AssumeRole"
                }]
            }
        }
    })
}

/// The four outputs every job-template row reads the resource's published values out of.
fn job_template_outputs() -> Value {
    json!({
        "JobTemplateRef": { "Value": { "Ref": JOB_TEMPLATE_ID } },
        "JobTemplateArn": { "Value": { "Fn::GetAtt": [JOB_TEMPLATE_ID, "Arn"] } },
        "JobTemplateId": { "Value": { "Fn::GetAtt": [JOB_TEMPLATE_ID, "Id"] } },
        "JobTemplateCreatedBy": { "Value": { "Fn::GetAtt": [JOB_TEMPLATE_ID, "CreatedBy"] } }
    })
}

/// A template declaring the execution role and one job template with `properties` as its own.
fn job_template_template(properties: Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: job_role(),
            JOB_TEMPLATE_ID: { "Type": JOB_TEMPLATE, "Properties": properties }
        },
        "Outputs": job_template_outputs()
    })
    .to_string()
}

/// That service's own read of ONE job template, by the id it minted for it.
async fn describe_job_template(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    emr_containers(router, "GET", &format!("/jobtemplates/{id}"), None).await
}

/// ...and of ONE security configuration.
async fn describe_security_configuration(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    emr_containers(
        router,
        "GET",
        &format!("/securityconfigurations/{id}"),
        None,
    )
    .await
}

/// The `(id, name)` pairs `ListJobTemplates` reports for this account and Region.
async fn listed_job_templates(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    listed(router, case, "/jobtemplates", "templates").await
}

/// ...and the pairs `ListSecurityConfigurations` reports.
async fn listed_security_configurations(
    router: &MultiServiceRouter,
    case: &str,
) -> Vec<(String, String)> {
    listed(
        router,
        case,
        "/securityconfigurations",
        "securityConfigurations",
    )
    .await
}

/// The `(id, name)` pairs one of that service's own listings reports, which is where a client sees
/// whether a stack really created the resource.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    uri: &str,
    collection: &str,
) -> Vec<(String, String)> {
    let (status, answered) = emr_containers(router, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the listing at {uri}, got {status} with {answered}"
    );
    answered[collection]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .map(|summary| {
                    (
                        summary["id"].as_str().unwrap_or_default().to_string(),
                        summary["name"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Deploy `template` as `stack_name`, assert it was ADMITTED and completed, and answer the settled
/// `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(
        router,
        stack_name,
        template,
        &[member("Capabilities.member.1", CAPABILITY_IAM)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — both EMR on EKS types are types a \
         template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the type to be recognised, got {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// One row of the job-template deploy table.
struct JobTemplateRow {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The `Name` the declaration states, which is what the job template is called.
    name: &'static str,
    /// The `ReleaseLabel` it states, as the stored template reports it back.
    release_label: &'static str,
    /// The tags the declaration's own `Tags` asks for.
    tags: &'static [(&'static str, &'static str)],
    /// The members of the stored `jobTemplateData` the row expects beyond the role and the
    /// release, each as a JSON pointer into that document and the value it must carry.
    carried: &'static [(&'static str, &'static str)],
}

fn job_template_rows() -> Vec<JobTemplateRow> {
    vec![
        // The three members `JobTemplateData` cannot be created without, and nothing else: no
        // tags, no key, no overrides.
        JobTemplateRow {
            case: "a job template stating only the members its data requires",
            stack_name: "emr-containers-jobtemplate-minimal",
            name: "minimal-template",
            release_label: "emr-6.10.0-latest",
            tags: &[],
            carried: &[("/jobDriver/sparkSubmitJobDriver/entryPoint", "s3://jobs/min.py")],
            template: job_template_template(json!({
                "Name": "minimal-template",
                "JobTemplateData": {
                    "ExecutionRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "ReleaseLabel": "emr-6.10.0-latest",
                    "JobDriver": {
                        "SparkSubmitJobDriver": { "EntryPoint": "s3://jobs/min.py" }
                    }
                }
            })),
        },
        // The whole property tree: the type's own `Tags`, the encryption key, the job tags a run
        // started from the template carries, the parameters it declares and the application
        // configuration overrides — the three documents whose MAP keys are the author's own.
        JobTemplateRow {
            case: "a job template with parameters, job tags, overrides and a key",
            stack_name: "emr-containers-jobtemplate-full",
            name: "analytics.jobs_1/daily",
            release_label: "emr-7.0.0-latest",
            tags: &[("team", "analytics"), ("tier", "batch")],
            carried: &[
                ("/jobTags/Workload", "nightly"),
                ("/parameterConfiguration/InputPath/type", "STRING"),
                ("/parameterConfiguration/InputPath/defaultValue", "s3://in/"),
                (
                    "/configurationOverrides/applicationConfiguration/0/classification",
                    "spark-defaults",
                ),
                (
                    "/configurationOverrides/applicationConfiguration/0/properties/spark.executor.instances",
                    "4",
                ),
                (
                    "/configurationOverrides/monitoringConfiguration/s3MonitoringConfiguration/logUri",
                    "s3://emr-logs/",
                ),
                (
                    "/kmsKeyArn",
                    "arn:aws:kms:us-east-1:000000000000:key/9f1a2b3c4d5e6f70",
                ),
            ],
            template: job_template_template(json!({
                "Name": "analytics.jobs_1/daily",
                "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/9f1a2b3c4d5e6f70",
                "JobTemplateData": {
                    "ExecutionRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "ReleaseLabel": "emr-7.0.0-latest",
                    "JobDriver": {
                        "SparkSubmitJobDriver": {
                            "EntryPoint": "s3://jobs/daily.py",
                            "EntryPointArguments": ["--input", "s3://in/"],
                            "SparkSubmitParameters": "--conf spark.executor.cores=2"
                        }
                    },
                    "JobTags": { "Workload": "nightly" },
                    "ParameterConfiguration": {
                        "InputPath": { "Type": "STRING", "DefaultValue": "s3://in/" }
                    },
                    "ConfigurationOverrides": {
                        "ApplicationConfiguration": [{
                            "Classification": "spark-defaults",
                            "Properties": { "spark.executor.instances": "4" }
                        }],
                        "MonitoringConfiguration": {
                            "PersistentAppUI": "ENABLED",
                            "S3MonitoringConfiguration": { "LogUri": "s3://emr-logs/" }
                        }
                    }
                },
                "Tags": [
                    { "Key": "team", "Value": "analytics" },
                    { "Key": "tier", "Value": "batch" }
                ]
            })),
        },
        // The OTHER form the release label's published pattern admits — the `${Parameter}` a job
        // template parameter is stated as — declared in YAML with the short-form intrinsics.
        JobTemplateRow {
            case: "a parametric release label, declared in YAML with the short-form intrinsics",
            stack_name: "emr-containers-jobtemplate-yaml",
            name: "yaml/template-2#a",
            release_label: "${ReleaseVersion}",
            tags: &[("owner", "platform")],
            carried: &[(
                "/parameterConfiguration/ReleaseVersion/defaultValue",
                "emr-6.15.0-latest",
            )],
            template: format!(
                "\
Resources:
  {ROLE_ID}:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: emr-containers.amazonaws.com
            Action: sts:AssumeRole
  {JOB_TEMPLATE_ID}:
    Type: {JOB_TEMPLATE}
    Properties:
      Name: yaml/template-2#a
      JobTemplateData:
        ExecutionRoleArn: !GetAtt {ROLE_ID}.Arn
        ReleaseLabel: ${{ReleaseVersion}}
        JobDriver:
          SparkSubmitJobDriver:
            EntryPoint: s3://jobs/yaml.py
        ParameterConfiguration:
          ReleaseVersion:
            Type: STRING
            DefaultValue: emr-6.15.0-latest
      Tags:
        - Key: owner
          Value: platform
Outputs:
  JobTemplateRef:
    Value: !Ref {JOB_TEMPLATE_ID}
  JobTemplateArn:
    Value: !GetAtt {JOB_TEMPLATE_ID}.Arn
  JobTemplateId:
    Value: !GetAtt {JOB_TEMPLATE_ID}.Id
  JobTemplateCreatedBy:
    Value: !GetAtt {JOB_TEMPLATE_ID}.CreatedBy
"
            ),
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_job_template_emr_on_eks_minted() {
    for row in job_template_rows() {
        let router = emulator();
        let case = row.case;
        let body = deployed(&router, case, row.stack_name, &row.template).await;

        // Every published value is the one that service assigned, and `Ref` is the ARN it built.
        let published_ref = output_value(&body, "JobTemplateRef")
            .unwrap_or_else(|| panic!("case {case:?}: no JobTemplateRef output in {body}"));
        let published_arn = output_value(&body, "JobTemplateArn")
            .unwrap_or_else(|| panic!("case {case:?}: no JobTemplateArn output in {body}"));
        let published_id = output_value(&body, "JobTemplateId")
            .unwrap_or_else(|| panic!("case {case:?}: no JobTemplateId output in {body}"));
        let published_created_by = output_value(&body, "JobTemplateCreatedBy")
            .unwrap_or_else(|| panic!("case {case:?}: no JobTemplateCreatedBy output in {body}"));
        assert!(
            !published_id.is_empty()
                && published_id
                    .chars()
                    .all(|character| character.is_ascii_lowercase()
                        || character.is_ascii_digit()),
            "case {case:?}: expected an id inside the ResourceIdString pattern ^[0-9a-z]+$, got \
             {published_id:?}"
        );
        assert_eq!(
            (published_ref.as_str(), published_arn.as_str()),
            (
                emr_containers_arn("/jobtemplates", &published_id).as_str(),
                emr_containers_arn("/jobtemplates", &published_id).as_str()
            ),
            "case {case:?}: expected Ref and the Arn attribute to be the ARN EMR on EKS builds \
             around the id it minted"
        );
        assert_eq!(
            published_created_by,
            created_by(),
            "case {case:?}: expected the principal EMR on EKS recorded for the template, got \
             {published_created_by:?}"
        );

        // And it resolves THERE: that service's own read answers the job template the template
        // declared, with every member the declaration carried onto the create.
        let (status, answered) = describe_job_template(&router, &published_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected EMR on EKS to resolve the published identity \
             {published_id:?}, got {status} with {answered}"
        );
        let reported = &answered["jobTemplate"];
        assert_eq!(
            (
                reported["name"].as_str(),
                reported["arn"].as_str(),
                reported["createdBy"].as_str(),
                reported["jobTemplateData"]["releaseLabel"].as_str(),
            ),
            (
                Some(row.name),
                Some(published_arn.as_str()),
                Some(created_by().as_str()),
                Some(row.release_label),
            ),
            "case {case:?}: expected the job template the stack declared, got {answered}"
        );
        // The execution role is the role of the SAME stack, so the ARN stored is the one IAM
        // minted rather than a value the template invented.
        let execution_role = reported["jobTemplateData"]["executionRoleArn"]
            .as_str()
            .unwrap_or_default();
        assert!(
            execution_role.starts_with(&format!(
                "arn:aws:iam::{}:role/",
                engine::emulator_account_id()
            )),
            "case {case:?}: expected the execution role ARN IAM minted, got {execution_role:?}"
        );
        for (pointer, expected) in row.carried {
            assert_eq!(
                reported["jobTemplateData"]
                    .pointer(pointer)
                    .or_else(|| reported.pointer(pointer))
                    .and_then(Value::as_str),
                Some(*expected),
                "case {case:?}: expected {pointer:?} to be carried onto the create as \
                 {expected:?}, got {answered}"
            );
        }
        assert!(
            listed_job_templates(&router, case)
                .await
                .contains(&(published_id.clone(), row.name.to_string())),
            "case {case:?}: expected ListJobTemplates to report the job template the stack created"
        );

        // The tags the declaration asked for are on the resource, beside the ones CloudFormation
        // records for every resource it provisions.
        for (key, value) in row.tags {
            assert_eq!(
                reported["tags"][*key].as_str(),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}, got {answered}"
            );
        }
        assert_eq!(
            (
                reported["tags"]["aws:cloudformation:logical-id"].as_str(),
                reported["tags"]["aws:cloudformation:stack-name"].as_str(),
            ),
            (Some(JOB_TEMPLATE_ID), Some(row.stack_name)),
            "case {case:?}: expected the stack's own tags on the resource, got {answered}"
        );
    }
}

/// One row of the security-configuration deploy table.
struct SecurityConfigurationRow {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    name: &'static str,
    tags: &'static [(&'static str, &'static str)],
    /// The members of the stored `securityConfigurationData` the row expects, each as a JSON
    /// pointer into that document and the value it must carry.
    carried: Vec<(String, String)>,
    /// The members the row declares as a REFERENCE to a secret of the same stack, each as a JSON
    /// pointer into that document: what each must carry is the ARN Secrets Manager minted, which
    /// is not a value the template states.
    referenced_secrets: &'static [&'static str],
}

/// A template declaring one security configuration with `properties` as its own.
fn security_configuration_template(properties: Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: job_role(),
            SECURITY_CONFIGURATION_ID: {
                "Type": SECURITY_CONFIGURATION,
                "Properties": properties
            }
        },
        "Outputs": {
            "SecurityConfigurationRef": { "Value": { "Ref": SECURITY_CONFIGURATION_ID } },
            "SecurityConfigurationArn": {
                "Value": { "Fn::GetAtt": [SECURITY_CONFIGURATION_ID, "Arn"] }
            },
            "SecurityConfigurationId": {
                "Value": { "Fn::GetAtt": [SECURITY_CONFIGURATION_ID, "Id"] }
            }
        }
    })
    .to_string()
}

fn security_configuration_rows() -> Vec<SecurityConfigurationRow> {
    let secret = |name: &str| {
        format!(
            "arn:aws:secretsmanager:{REGION}:{}:secret:{name}",
            engine::emulator_account_id()
        )
    };
    vec![
        // The whole authorization tree: the Lake Formation configuration and the in-transit TLS
        // certificate configuration, with the type's own `Tags` beside them.
        SecurityConfigurationRow {
            case: "a security configuration with Lake Formation and in-transit TLS",
            stack_name: "emr-containers-securityconfig-full",
            name: "lake-formation_config.1",
            tags: &[("owner", "platform")],
            carried: vec![
                (
                    "/authorizationConfiguration/lakeFormationConfiguration/authorizedSessionTagValue"
                        .to_string(),
                    "emr-lf-session".to_string(),
                ),
                (
                    "/authorizationConfiguration/lakeFormationConfiguration/secureNamespaceInfo/clusterId"
                        .to_string(),
                    "eks-analytics".to_string(),
                ),
                (
                    "/authorizationConfiguration/lakeFormationConfiguration/secureNamespaceInfo/namespace"
                        .to_string(),
                    "emr-system".to_string(),
                ),
                (
                    "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/certificateProviderType"
                        .to_string(),
                    "PEM".to_string(),
                ),
                (
                    "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/publicCertificateSecretArn"
                        .to_string(),
                    secret("emr-public"),
                ),
                (
                    "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/privateCertificateSecretArn"
                        .to_string(),
                    secret("emr-private"),
                ),
            ],
            referenced_secrets: &[],
            template: security_configuration_template(json!({
                "Name": "lake-formation_config.1",
                "SecurityConfigurationData": {
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf-session",
                            "QueryEngineRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                            "SecureNamespaceInfo": {
                                "ClusterId": "eks-analytics",
                                "Namespace": "emr-system"
                            }
                        },
                        "EncryptionConfiguration": {
                            "InTransitEncryptionConfiguration": {
                                "TlsCertificateConfiguration": {
                                    "CertificateProviderType": "PEM",
                                    "PublicCertificateSecretArn": secret("emr-public"),
                                    "PrivateCertificateSecretArn": secret("emr-private")
                                }
                            }
                        }
                    }
                },
                "Tags": [{ "Key": "owner", "Value": "platform" }]
            })),
        },
        // The smallest declaration the type admits: the authorization half alone, no tags at all.
        SecurityConfigurationRow {
            case: "a security configuration stating the Lake Formation half alone",
            stack_name: "emr-containers-securityconfig-minimal",
            name: "minimal-config",
            tags: &[],
            carried: vec![(
                "/authorizationConfiguration/lakeFormationConfiguration/authorizedSessionTagValue"
                    .to_string(),
                "minimal session".to_string(),
            )],
            template: security_configuration_template(json!({
                "Name": "minimal-config",
                "SecurityConfigurationData": {
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "minimal session",
                            "QueryEngineRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] }
                        }
                    }
                }
            })),
            referenced_secrets: &[],
        },
        // The certificate secrets declared as RESOURCES of the same stack and referenced, so what
        // the configuration carries for each is the ARN Secrets Manager minted rather than a value
        // the template states — a nested member whose value only the owning service can produce.
        SecurityConfigurationRow {
            case: "certificate secrets declared beside the configuration and referenced",
            stack_name: "emr-containers-securityconfig-secrets",
            name: "referenced-secrets-config",
            tags: &[],
            carried: vec![(
                "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/certificateProviderType"
                    .to_string(),
                "PEM".to_string(),
            )],
            referenced_secrets: &[
                "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/publicCertificateSecretArn",
                "/authorizationConfiguration/encryptionConfiguration/inTransitEncryptionConfiguration/tlsCertificateConfiguration/privateCertificateSecretArn",
            ],
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    ROLE_ID: job_role(),
                    "PublicCertificate": {
                        "Type": "AWS::SecretsManager::Secret",
                        "Properties": { "SecretString": "public-certificate" }
                    },
                    "PrivateCertificate": {
                        "Type": "AWS::SecretsManager::Secret",
                        "Properties": { "SecretString": "private-certificate" }
                    },
                    SECURITY_CONFIGURATION_ID: {
                        "Type": SECURITY_CONFIGURATION,
                        "Properties": {
                            "Name": "referenced-secrets-config",
                            "SecurityConfigurationData": {
                                "AuthorizationConfiguration": {
                                    "LakeFormationConfiguration": {
                                        "AuthorizedSessionTagValue": "referenced session",
                                        "QueryEngineRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] }
                                    },
                                    "EncryptionConfiguration": {
                                        "InTransitEncryptionConfiguration": {
                                            "TlsCertificateConfiguration": {
                                                "CertificateProviderType": "PEM",
                                                "PublicCertificateSecretArn": {
                                                    "Ref": "PublicCertificate"
                                                },
                                                "PrivateCertificateSecretArn": {
                                                    "Fn::GetAtt": ["PrivateCertificate", "Id"]
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                "Outputs": {
                    "SecurityConfigurationRef": { "Value": { "Ref": SECURITY_CONFIGURATION_ID } },
                    "SecurityConfigurationArn": {
                        "Value": { "Fn::GetAtt": [SECURITY_CONFIGURATION_ID, "Arn"] }
                    },
                    "SecurityConfigurationId": {
                        "Value": { "Fn::GetAtt": [SECURITY_CONFIGURATION_ID, "Id"] }
                    }
                }
            })
            .to_string(),
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_security_configuration_emr_on_eks_minted() {
    for row in security_configuration_rows() {
        let router = emulator();
        let case = row.case;
        let body = deployed(&router, case, row.stack_name, &row.template).await;

        let published_ref = output_value(&body, "SecurityConfigurationRef")
            .unwrap_or_else(|| panic!("case {case:?}: no SecurityConfigurationRef output"));
        let published_arn = output_value(&body, "SecurityConfigurationArn")
            .unwrap_or_else(|| panic!("case {case:?}: no SecurityConfigurationArn output"));
        let published_id = output_value(&body, "SecurityConfigurationId")
            .unwrap_or_else(|| panic!("case {case:?}: no SecurityConfigurationId output"));
        assert_eq!(
            (published_ref.as_str(), published_arn.as_str()),
            (
                emr_containers_arn("/securityconfigurations", &published_id).as_str(),
                emr_containers_arn("/securityconfigurations", &published_id).as_str()
            ),
            "case {case:?}: expected Ref and the Arn attribute to be the ARN EMR on EKS built \
             around the id {published_id:?} it minted"
        );

        let (status, answered) = describe_security_configuration(&router, &published_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected EMR on EKS to resolve the published identity \
             {published_id:?}, got {status} with {answered}"
        );
        let reported = &answered["securityConfiguration"];
        assert_eq!(
            (
                reported["name"].as_str(),
                reported["arn"].as_str(),
                reported["createdBy"].as_str(),
            ),
            (
                Some(row.name),
                Some(published_arn.as_str()),
                Some(created_by().as_str()),
            ),
            "case {case:?}: expected the security configuration the stack declared, got {answered}"
        );
        for (pointer, expected) in &row.carried {
            assert_eq!(
                reported["securityConfigurationData"]
                    .pointer(pointer)
                    .and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {pointer:?} to be carried onto the create as \
                 {expected:?}, got {answered}"
            );
        }
        // A referenced secret's value is the ARN Secrets Manager minted for the secret the same
        // stack created, so what the configuration carries is an ARN of that service.
        let secrets_prefix = format!(
            "arn:aws:secretsmanager:{REGION}:{}:secret:",
            engine::emulator_account_id()
        );
        for pointer in row.referenced_secrets {
            let carried = reported["securityConfigurationData"]
                .pointer(pointer)
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                carried.starts_with(&secrets_prefix),
                "case {case:?}: expected {pointer:?} to carry the ARN Secrets Manager minted, got \
                 {carried:?} in {answered}"
            );
        }
        for (key, value) in row.tags {
            assert_eq!(
                reported["tags"][*key].as_str(),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}, got {answered}"
            );
        }
        assert_eq!(
            reported["tags"]["aws:cloudformation:logical-id"].as_str(),
            Some(SECURITY_CONFIGURATION_ID),
            "case {case:?}: expected the stack's own logical-id tag on the resource, got \
             {answered}"
        );
        assert!(
            listed_security_configurations(&router, case)
                .await
                .contains(&(published_id.clone(), row.name.to_string())),
            "case {case:?}: expected ListSecurityConfigurations to report what the stack created"
        );
    }
}

#[tokio::test]
async fn a_release_label_outside_its_published_form_rolls_the_stack_back() {
    // The issue's own case, generalised: the template is ADMITTED — the refusal belongs to the
    // DECLARATION's value and never to the submit — and the rows differ along WHICH part of the
    // published form the value breaks.
    for (case, rejected) in [
        (
            "a release label carrying a character its alphabet does not admit",
            "emr-6.10.0-latest!",
        ),
        (
            "a release label carrying a space",
            "emr 6.10.0",
        ),
        (
            "a parameter reference whose name does not open with a letter",
            "${1Release}",
        ),
        ("an empty release label", ""),
    ] {
        let router = emulator();
        let stack_name = "emr-containers-jobtemplate-bad-release";
        let template = job_template_template(json!({
            "Name": "refused-template",
            "JobTemplateData": {
                "ExecutionRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                "ReleaseLabel": rejected,
                "JobDriver": { "SparkSubmitJobDriver": { "EntryPoint": "s3://jobs/bad.py" } }
            }
        }));

        let (status, created) = create_stack(
            &router,
            stack_name,
            &template,
            &[member("Capabilities.member.1", CAPABILITY_IAM)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — {JOB_TEMPLATE} is a type a \
             template may declare — got {status} with body {created}"
        );
        assert!(
            xml_text(&created, "StackId").is_some_and(|stack_id| !stack_id.is_empty()),
            "case {case:?}: expected CreateStack to answer a StackId, got {created}"
        );
        assert!(
            !created.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {created}"
        );

        let body = settled_stack(case, &router, REGION, stack_name).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to be rolled back, got {body}"
        );
        assert!(
            output_value(&body, "JobTemplateRef").is_none(),
            "case {case:?}: expected no output for a resource nothing created, got {body}"
        );

        // The DETAIL: the operation event naming the validation, its status, how its failure was
        // handled, the value it rejected beside the form that value is held to, and the member of
        // the template it was carried at.
        assert_eq!(
            validation_results(&router, case, stack_name).await,
            vec![vec![
                JOB_TEMPLATE_ID.to_string(),
                JOB_TEMPLATE.to_string(),
                VALIDATION_ERROR.to_string(),
                PROPERTY_VALIDATION.to_string(),
                VALIDATION_STATUS_FAILED.to_string(),
                VALIDATION_FAIL_MODE.to_string(),
                format!(
                    "Property value [{rejected}] does not match pattern: {RELEASE_LABEL_PATTERN}"
                ),
                format!(
                    "/Resources/{JOB_TEMPLATE_ID}/Properties/JobTemplateData/ReleaseLabel"
                ),
            ]],
            "case {case:?}: expected the validation result for the rejected release label"
        );
        // And nothing was created: that service holds no job template at all.
        assert!(
            listed_job_templates(&router, case).await.is_empty(),
            "case {case:?}: expected EMR on EKS to hold no job template"
        );
    }
}

#[tokio::test]
async fn deleting_the_stack_tears_both_resources_down() {
    let router = emulator();
    let case = "a job template and a security configuration deleted with their stack";
    let stack_name = "emr-containers-estate-deleted";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: job_role(),
            JOB_TEMPLATE_ID: {
                "Type": JOB_TEMPLATE,
                "Properties": {
                    "Name": "deleted-template",
                    "JobTemplateData": {
                        "ExecutionRoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                        "ReleaseLabel": "emr-6.10.0-latest",
                        "JobDriver": {
                            "SparkSubmitJobDriver": { "EntryPoint": "s3://jobs/del.py" }
                        }
                    }
                }
            },
            SECURITY_CONFIGURATION_ID: {
                "Type": SECURITY_CONFIGURATION,
                "Properties": {
                    "Name": "deleted-config",
                    "SecurityConfigurationData": {
                        "AuthorizationConfiguration": {
                            "LakeFormationConfiguration": {
                                "AuthorizedSessionTagValue": "deleted-session"
                            }
                        }
                    }
                }
            }
        },
        "Outputs": {
            "JobTemplateId": { "Value": { "Fn::GetAtt": [JOB_TEMPLATE_ID, "Id"] } },
            "SecurityConfigurationId": {
                "Value": { "Fn::GetAtt": [SECURITY_CONFIGURATION_ID, "Id"] }
            }
        }
    })
    .to_string();

    let body = deployed(&router, case, stack_name, &template).await;
    let job_template_id = output_value(&body, "JobTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no JobTemplateId output in {body}"));
    let security_configuration_id = output_value(&body, "SecurityConfigurationId")
        .unwrap_or_else(|| panic!("case {case:?}: no SecurityConfigurationId output in {body}"));
    assert_eq!(
        (
            listed_job_templates(&router, case).await.len(),
            listed_security_configurations(&router, case).await.len(),
        ),
        (1, 1),
        "case {case:?}: expected the stack to have created both resources"
    );

    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    // The teardown is asynchronous, so the wait is on the CONDITION: that service no longer
    // holding either resource, which is what `DescribeSecurityConfiguration` refuses as
    // `ResourceNotFoundException` once the configuration is gone.
    poll_until(case, "EMR on EKS to hold neither resource", || {
        let router = &router;
        let job_template_id = job_template_id.clone();
        let security_configuration_id = security_configuration_id.clone();
        async move {
            let (job_status, job) = describe_job_template(router, &job_template_id).await;
            let (configuration_status, configuration) =
                describe_security_configuration(router, &security_configuration_id).await;
            (
                job_status != 200 && configuration_status != 200,
                format!("HTTP {job_status} with {job}, HTTP {configuration_status} with {configuration}"),
            )
        }
    })
    .await;
    let (status, answered) = describe_security_configuration(&router, &security_configuration_id)
        .await;
    assert_eq!(
        (status, answered["message"].as_str()),
        (
            400,
            Some(
                format!("Security Configuration {security_configuration_id} doesn't exist.")
                    .as_str()
            )
        ),
        "case {case:?}: expected the owning service to report the configuration gone in its own \
         words, got {answered}"
    );
    assert_eq!(
        (
            listed_job_templates(&router, case).await.len(),
            listed_security_configurations(&router, case).await.len(),
        ),
        (0, 0),
        "case {case:?}: expected EMR on EKS to hold neither resource after the stack was deleted"
    );
}

/// The catalogue entries the admission above rests on: two types a template may declare, whose
/// published return values, primary identifier and create-only properties are the ones each type's
/// own "Return values" section and the owning API state.
#[test]
fn both_types_are_catalogued_with_the_values_they_publish() {
    for resource_type in [JOB_TEMPLATE, SECURITY_CONFIGURATION] {
        assert!(
            is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue of recognised types to carry it"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            &["Arn", "CreatedBy", "Id"],
            "case {resource_type:?}: expected the three values that service decides for one, got \
             {:?}",
            published_attribute_names(resource_type)
        );
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the one EMR on EKS mints"
        );
    }
    // That service publishes no update of either resource, and no call of its tag plane addresses
    // one, so every property of each is fixed once it exists.
    assert_eq!(
        replacement_properties(JOB_TEMPLATE),
        &["JobTemplateData", "KmsKeyArn", "Tags"],
        "case {JOB_TEMPLATE:?}: expected every create-only property of the type, got {:?}",
        replacement_properties(JOB_TEMPLATE)
    );
    assert_eq!(
        replacement_properties(SECURITY_CONFIGURATION),
        &["ContainerProvider", "SecurityConfigurationData", "Tags"],
        "case {SECURITY_CONFIGURATION:?}: expected every create-only property of the type, got \
         {:?}",
        replacement_properties(SECURITY_CONFIGURATION)
    );
}
