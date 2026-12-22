// SPDX-License-Identifier: CC0-1.0

//! The AWS resources an agent space is associated with: how a supplied reference is
//! normalised into the stored record, and the one projection every agent space response
//! reports those resources through.
//!
//! One concern, one module. An agent space names resources that belong to OTHER AWS
//! services (CloudWatch log groups, S3 buckets, Secrets Manager secrets, Lambda
//! functions, VPCs and IAM roles), and a caller may name any of them either by its bare
//! resource name or by its ARN. The service keeps ONE reference per resource — its bare
//! name — and reports that resource in BOTH forms, so the two cannot disagree and a
//! client has the form each downstream call wants:
//!
//! * the NAME lists (`logGroups`, `s3Buckets`, and the recorded `secretIds` and
//!   `lambdaFunctionNames`) carry the bare resource name, which is what the owning
//!   service's own API takes;
//! * the ARN lists (`secretArns`, `lambdaFunctionArns`, and the recorded `logGroupArns`
//!   and `s3BucketArns`) carry the ARN derived from that name, which is what an IAM
//!   policy or a cross-service reference takes.
//!
//! RECORDED, not modelled, for the pairing and for the four members the model does not
//! declare at all: `AWSResources` declares `vpcs`, `logGroups`, `s3Buckets`, `secretArns`,
//! `lambdaFunctionArns` and `iamRoles` alone
//! (`smithy_query(query="shape",shape="AWSResources",
//! model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
//! and says nothing about which form a member holds; the recorded 200 of an agent space
//! carries the name list and the ARN list of every category side by side, each present —
//! empty where the space holds no resource of that kind — with the log group's ARN form
//! carrying the trailing wildcard AWS supplies for policy use.
//!
//! `iamRoles` is the one category with no companion: the model documents its member as
//! "ARN of an IAM role that the service can assume to access customer resources" (source:
//! `smithy_query(query="shape",shape="ServiceRole")`), it is the value a threat model's
//! `serviceRole` is matched against ([`super::agent_space_lists_role`]), and the recorded
//! response echoes it as supplied and leaves it out when the space lists no role — so it
//! is stored and reported verbatim.

use ::service_common::arn::parse;

use crate::ops::types::{AWSResources, AWSResourcesView, VpcConfig};

/// The AWS resources one agent space is associated with, as the store holds them: one
/// reference per resource, in the form the owning service names it by.
///
/// Every list is a plain `Vec`: "no resource of this kind" is the empty list, the state
/// an agent space whose create named none is in, so there is no second "not set" state to
/// carry.
#[derive(Debug, Clone, Default)]
pub struct AgentSpaceResources {
    /// The VPC configurations, stored as they arrived: `VpcConfig` is a structure whose
    /// members the model documents as "the ARN or ID" of each resource
    /// (`smithy_query(query="shape",shape="VpcConfig")`), so both forms are the caller's
    /// to choose and neither is derived from the other.
    pub vpcs: Vec<VpcConfig>,
    /// The CloudWatch log groups, by bare log-group name.
    pub log_groups: Vec<String>,
    /// The S3 buckets, by bare bucket name.
    pub s3_buckets: Vec<String>,
    /// The Secrets Manager secrets, by bare secret id.
    pub secret_ids: Vec<String>,
    /// The Lambda functions, by bare function name.
    pub lambda_function_names: Vec<String>,
    /// The IAM roles, as ARNs, exactly as supplied: see the module note.
    pub iam_roles: Vec<String>,
    /// The region the ARN companions of the names above are derived in — the region the
    /// call that set these resources was signed for, the same scope the agent space's own
    /// ARN is minted from. Stored rather than read per response, so every read reports
    /// the ARNs the call that wrote the resources answered, whatever region a later read
    /// arrives in.
    pub region: String,
}

impl AgentSpaceResources {
    /// The resources a request that supplied `resources` (or nothing at all) leaves on the
    /// record, normalised: each reference reduced to the bare name of the resource it
    /// names, whichever form the caller wrote it in.
    pub fn stored(region: &str, resources: Option<&AWSResources>) -> Self {
        let mut stored = Self {
            region: region.to_string(),
            ..Self::default()
        };
        let Some(resources) = resources else {
            return stored;
        };
        stored.vpcs = resources.vpcs.clone().unwrap_or_default();
        stored.log_groups = names(resources.log_groups.as_deref(), LOG_GROUP);
        stored.s3_buckets = names(resources.s3_buckets.as_deref(), S3_BUCKET);
        stored.secret_ids = names(resources.secret_arns.as_deref(), SECRET);
        stored.lambda_function_names =
            names(resources.lambda_function_arns.as_deref(), LAMBDA_FUNCTION);
        stored.iam_roles = resources.iam_roles.clone().unwrap_or_default();
        stored
    }

    /// Whether this agent space is associated with NO AWS resource at all: the state a
    /// create or update that named none leaves, and the one an echo of the record reports
    /// by the ABSENCE of the member rather than by a structure of empty lists
    /// ([`super::AgentSpaceRecord::modelled`]).
    pub fn is_empty(&self) -> bool {
        self.vpcs.is_empty()
            && self.log_groups.is_empty()
            && self.s3_buckets.is_empty()
            && self.secret_ids.is_empty()
            && self.lambda_function_names.is_empty()
            && self.iam_roles.is_empty()
    }

    /// These resources as every agent space response reports them: each category in both
    /// the name form and the ARN form, every list present, and `iamRoles` only when the
    /// space lists a role (see the module note).
    pub fn modelled(&self) -> AWSResourcesView {
        AWSResourcesView {
            vpcs: self.vpcs.clone(),
            log_groups: self.log_groups.clone(),
            log_group_arns: self.arns(&self.log_groups, LOG_GROUP),
            s3_buckets: self.s3_buckets.clone(),
            s3_bucket_arns: self.arns(&self.s3_buckets, S3_BUCKET),
            secret_ids: self.secret_ids.clone(),
            secret_arns: self.arns(&self.secret_ids, SECRET),
            lambda_function_names: self.lambda_function_names.clone(),
            lambda_function_arns: self.arns(&self.lambda_function_names, LAMBDA_FUNCTION),
            iam_roles: (!self.iam_roles.is_empty()).then(|| self.iam_roles.clone()),
        }
    }

    /// The ARN of every name in `names`, in the region these resources were stored for.
    fn arns(&self, names: &[String], kind: ResourceKind) -> Vec<String> {
        names
            .iter()
            .map(|name| kind.arn(&self.region, name))
            .collect()
    }
}

/// How one class of AWS resource is addressed: what its ARN looks like, and therefore
/// which part of an ARN is the bare name an agent space stores.
///
/// One table rather than a rule per category, so the name read out of an ARN and the ARN
/// derived from a name are inverses of each other by construction.
#[derive(Debug, Clone, Copy)]
struct ResourceKind {
    /// The ARN's service namespace (its third field).
    vendor: &'static str,
    /// The segment the ARN's resource field opens with, separator included:
    /// `log-group:` for a CloudWatch log group, empty for an S3 bucket, whose resource
    /// field is the bucket name itself.
    resource_type: &'static str,
    /// Whether the ARN names the Region and the account. An S3 bucket's does not: a
    /// bucket name is global to the partition.
    regional: bool,
    /// What the ARN form carries after the name, and the name therefore never does.
    suffix: &'static str,
    /// Whether the ARN's resource field may be followed by a path that is NOT part of
    /// the resource's own name — an object key under an S3 bucket.
    keyed: bool,
}

impl ResourceKind {
    /// The bare resource name `value` names: the name itself when `value` is no ARN of
    /// this class, and otherwise the name inside that ARN.
    fn name(self, value: &str) -> String {
        let Some(arn) = parse(value).filter(|arn| arn.vendor == self.vendor) else {
            return value.to_string();
        };
        let mut name = arn
            .resource
            .strip_prefix(self.resource_type)
            .unwrap_or(arn.resource);
        if !self.suffix.is_empty() {
            name = name.strip_suffix(self.suffix).unwrap_or(name);
        }
        if self.keyed {
            name = name.split('/').next().unwrap_or(name);
        }
        name.to_string()
    }

    /// The ARN of the resource of this class called `name`, in `region`.
    fn arn(self, region: &str, name: &str) -> String {
        let body = format!("{}{name}{}", self.resource_type, self.suffix);
        if self.regional {
            return ::engine::emulator_arn(self.vendor, region, &body);
        }
        // A partition-global resource writes neither the Region nor the account, the
        // form `::engine::emulator_arn`'s own doc names for Amazon S3 — but that helper
        // always writes the account, so the account-less form is written here.
        format!("arn:aws:{}:::{body}", self.vendor)
    }
}

/// A CloudWatch log group: `arn:aws:logs:<region>:<account>:log-group:<name>:*`.
///
/// RECORDED, not modelled, for the trailing wildcard: the recorded `logGroupArns` carry
/// it, which is the form a log group is named by in an IAM policy.
const LOG_GROUP: ResourceKind = ResourceKind {
    vendor: "logs",
    resource_type: "log-group:",
    regional: true,
    suffix: ":*",
    keyed: false,
};

/// An S3 bucket: `arn:aws:s3:::<bucket>`, the account-less, partition-global form Amazon
/// S3 names a bucket by.
const S3_BUCKET: ResourceKind = ResourceKind {
    vendor: "s3",
    resource_type: "",
    regional: false,
    suffix: "",
    keyed: true,
};

/// A Secrets Manager secret: `arn:aws:secretsmanager:<region>:<account>:secret:<id>`.
const SECRET: ResourceKind = ResourceKind {
    vendor: "secretsmanager",
    resource_type: "secret:",
    regional: true,
    suffix: "",
    keyed: false,
};

/// A Lambda function: `arn:aws:lambda:<region>:<account>:function:<name>`.
const LAMBDA_FUNCTION: ResourceKind = ResourceKind {
    vendor: "lambda",
    resource_type: "function:",
    regional: true,
    suffix: "",
    keyed: false,
};

/// Every value of one supplied list as the bare name of the resource it names.
fn names(supplied: Option<&[String]>, kind: ResourceKind) -> Vec<String> {
    supplied
        .unwrap_or_default()
        .iter()
        .map(|value| kind.name(value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a resource reference is stored by its bare name whichever form it arrived
    /// in, and the ARN the response reports is derived from that name — so normalising an
    /// ARN and then deriving one again is the identity on the canonical ARN form.
    #[test]
    fn a_reference_normalises_to_the_name_and_back_to_the_arn() {
        // Rows: the class, a reference by name, and that resource's canonical ARN.
        let rows: Vec<(&str, ResourceKind, &str, &str)> = vec![
            (
                "a log group under a path",
                LOG_GROUP,
                "/aws/securityagent/space",
                "arn:aws:logs:eu-west-2:000000000000:log-group:/aws/securityagent/space:*",
            ),
            (
                "a log group with a bare name",
                LOG_GROUP,
                "audit",
                "arn:aws:logs:eu-west-2:000000000000:log-group:audit:*",
            ),
            (
                "a bucket",
                S3_BUCKET,
                "sec-agent-artifacts",
                "arn:aws:s3:::sec-agent-artifacts",
            ),
            (
                "a secret",
                SECRET,
                "prod/token-AbCdEf",
                "arn:aws:secretsmanager:eu-west-2:000000000000:secret:prod/token-AbCdEf",
            ),
            (
                "a function",
                LAMBDA_FUNCTION,
                "scan-handler",
                "arn:aws:lambda:eu-west-2:000000000000:function:scan-handler",
            ),
        ];

        for (case, kind, name, arn) in rows {
            assert_eq!(
                kind.arn("eu-west-2", name),
                arn,
                "case {case:?}: expected the ARN {arn:?}, got {:?}",
                kind.arn("eu-west-2", name)
            );
            assert_eq!(
                kind.name(arn),
                name,
                "case {case:?}: expected the ARN to name {name:?}, got {:?}",
                kind.name(arn)
            );
            assert_eq!(
                kind.name(name),
                name,
                "case {case:?}: expected a bare name to stay {name:?}, got {:?}",
                kind.name(name)
            );
        }
    }

    /// RULE: a reference that is no ARN of its own class is the resource's name already —
    /// including one that is an ARN of some OTHER service, which names no resource of this
    /// class.
    #[test]
    fn an_arn_of_another_class_is_not_read_as_one() {
        // Rows: the class, and a value it must not read a name out of.
        let rows: Vec<(&str, ResourceKind, &str)> = vec![
            ("a bucket named like a log group", S3_BUCKET, "log-group:x"),
            (
                "a log group reference holding a bucket ARN",
                LOG_GROUP,
                "arn:aws:s3:::not-a-log-group",
            ),
            (
                "a function reference holding a role ARN",
                LAMBDA_FUNCTION,
                "arn:aws:iam::000000000000:role/SecurityAgent",
            ),
            ("a secret reference that is empty", SECRET, ""),
        ];

        for (case, kind, value) in rows {
            assert_eq!(
                kind.name(value),
                value,
                "case {case:?}: expected {value:?} to be taken as the name, got {:?}",
                kind.name(value)
            );
        }
    }

    /// RULE: the log group's ARN form carries exactly one trailing wildcard, whether the
    /// caller supplied the name, the ARN, or the ARN with the wildcard already on it.
    #[test]
    fn the_log_group_arn_carries_one_wildcard() {
        let canonical = "arn:aws:logs:us-east-1:000000000000:log-group:/sec/agent:*";
        // Rows: the three forms one log group can arrive in.
        let rows = [
            ("the bare name", "/sec/agent"),
            (
                "the ARN without the wildcard",
                "arn:aws:logs:us-east-1:000000000000:log-group:/sec/agent",
            ),
            ("the ARN with the wildcard", canonical),
        ];

        for (case, supplied) in rows {
            let stored = AgentSpaceResources::stored(
                "us-east-1",
                Some(&AWSResources {
                    log_groups: Some(vec![supplied.to_string()]),
                    ..AWSResources::default()
                }),
            );
            assert_eq!(
                stored.log_groups,
                vec!["/sec/agent".to_string()],
                "case {case:?}: expected the bare log-group name, got {:?}",
                stored.log_groups
            );
            assert_eq!(
                stored.modelled().log_group_arns,
                vec![canonical.to_string()],
                "case {case:?}: expected the ARN {canonical:?}, got {:?}",
                stored.modelled().log_group_arns
            );
        }
    }

    /// RULE: an agent space that names no resource of a kind reports that kind as an
    /// empty list, and `iamRoles` — the one category with no companion — only when it
    /// holds a role.
    #[test]
    fn an_agent_space_with_no_resources_reports_empty_lists() {
        // Rows: the two ways a create names no resources at all.
        for (case, supplied) in [
            ("no awsResources member", None),
            ("an empty awsResources structure", Some(AWSResources::default())),
        ] {
            let view = AgentSpaceResources::stored("us-east-1", supplied.as_ref()).modelled();
            for (member, list) in [
                ("logGroups", &view.log_groups),
                ("logGroupArns", &view.log_group_arns),
                ("s3Buckets", &view.s3_buckets),
                ("s3BucketArns", &view.s3_bucket_arns),
                ("secretIds", &view.secret_ids),
                ("secretArns", &view.secret_arns),
                ("lambdaFunctionNames", &view.lambda_function_names),
                ("lambdaFunctionArns", &view.lambda_function_arns),
            ] {
                assert!(
                    list.is_empty(),
                    "case {case:?}: expected an empty {member}, got {list:?}"
                );
            }
            assert!(
                view.vpcs.is_empty(),
                "case {case:?}: expected an empty vpcs, got {:?}",
                view.vpcs.len()
            );
            assert!(
                view.iam_roles.is_none(),
                "case {case:?}: expected no iamRoles member, got {:?}",
                view.iam_roles
            );
        }
    }
}
