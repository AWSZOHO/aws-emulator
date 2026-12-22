// SPDX-License-Identifier: CC0-1.0

//! Which resources an external access analyzer will scan the policies of.
//!
//! `StartResourceScan` names the resource to scan by its ARN, and the model constrains that
//! member only by the shape of an ARN (`^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$`). What the analysis
//! actually reads is a RESOURCE-BASED POLICY, and the resources that carry one are exactly
//! the ones a finding can report: the model enumerates them as `ResourceType`
//! (`smithy_query(query="shape",shape="ResourceType")`, mirrored into this crate as
//! [`crate::ops::types::RESOURCE_TYPE_VALUES`]). An ARN that satisfies the pattern but names
//! a resource of any other type is therefore not a resource this action scans, and is refused
//! rather than recorded as a scan that was started.
//!
//! [`SCANNED_RESOURCE_KINDS`] is that enum read the other way round: one row per declared
//! `ResourceType`, naming the ARN the type is written with — the service namespace in the
//! ARN's third field and the resource type its sixth field addresses. The rows are the ARN
//! formats AWS publishes for those services; nothing here decides WHICH types are scanned,
//! which is the model's enum, and [`every_resource_type_has_an_arn_form`] is what holds the
//! two in step.

use super::*;

/// How the sixth field of an ARN names the resource's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArnResourceType {
    /// The field opens with the type, then `/` or `:` and the resource's own id
    /// (`role/app`, `function:report`).
    Named(&'static str),
    /// The field IS the resource's id: the service has one resource type, so an ARN of it
    /// names none (`arn:aws:s3:::bucket-name`, `arn:aws:sqs:us-east-1:111122223333:queue`).
    Unnamed,
}

/// One kind of resource an external access analyzer scans: the `ResourceType` the model
/// declares for it, and how its ARN is written.
#[derive(Debug, Clone, Copy)]
pub struct ScannedResourceKind {
    /// The declared `ResourceType`, one of [`crate::ops::types::RESOURCE_TYPE_VALUES`].
    pub resource_type: &'static str,
    /// The service namespace an ARN of this kind carries in its third field.
    pub vendor: &'static str,
    /// How the ARN's sixth field names the resource's type.
    pub arn_resource_type: ArnResourceType,
}

/// Every resource kind the model's `ResourceType` enum declares, with the ARN form that
/// names it.
///
/// Two rows share a `vendor` and an `arn_resource_type` where the service writes one ARN form
/// for a resource and for something addressed INSIDE it (a DynamoDB table and the stream of
/// that table), which is why a row is matched on the pair rather than on the type alone.
pub const SCANNED_RESOURCE_KINDS: &[ScannedResourceKind] = &[
    ScannedResourceKind {
        resource_type: "AWS::DynamoDB::Stream",
        vendor: "dynamodb",
        arn_resource_type: ArnResourceType::Named("table"),
    },
    ScannedResourceKind {
        resource_type: "AWS::DynamoDB::Table",
        vendor: "dynamodb",
        arn_resource_type: ArnResourceType::Named("table"),
    },
    ScannedResourceKind {
        resource_type: "AWS::EC2::Snapshot",
        vendor: "ec2",
        arn_resource_type: ArnResourceType::Named("snapshot"),
    },
    ScannedResourceKind {
        resource_type: "AWS::ECR::Repository",
        vendor: "ecr",
        arn_resource_type: ArnResourceType::Named("repository"),
    },
    ScannedResourceKind {
        resource_type: "AWS::EFS::FileSystem",
        vendor: "elasticfilesystem",
        arn_resource_type: ArnResourceType::Named("file-system"),
    },
    ScannedResourceKind {
        resource_type: "AWS::IAM::Role",
        vendor: "iam",
        arn_resource_type: ArnResourceType::Named("role"),
    },
    ScannedResourceKind {
        resource_type: "AWS::IAM::User",
        vendor: "iam",
        arn_resource_type: ArnResourceType::Named("user"),
    },
    ScannedResourceKind {
        resource_type: "AWS::KMS::Key",
        vendor: "kms",
        arn_resource_type: ArnResourceType::Named("key"),
    },
    ScannedResourceKind {
        resource_type: "AWS::Lambda::Function",
        vendor: "lambda",
        arn_resource_type: ArnResourceType::Named("function"),
    },
    ScannedResourceKind {
        resource_type: "AWS::Lambda::LayerVersion",
        vendor: "lambda",
        arn_resource_type: ArnResourceType::Named("layer"),
    },
    ScannedResourceKind {
        resource_type: "AWS::RDS::DBClusterSnapshot",
        vendor: "rds",
        arn_resource_type: ArnResourceType::Named("cluster-snapshot"),
    },
    ScannedResourceKind {
        resource_type: "AWS::RDS::DBSnapshot",
        vendor: "rds",
        arn_resource_type: ArnResourceType::Named("snapshot"),
    },
    ScannedResourceKind {
        resource_type: "AWS::S3::Bucket",
        vendor: "s3",
        arn_resource_type: ArnResourceType::Unnamed,
    },
    ScannedResourceKind {
        resource_type: "AWS::S3Express::DirectoryBucket",
        vendor: "s3express",
        arn_resource_type: ArnResourceType::Named("bucket"),
    },
    ScannedResourceKind {
        resource_type: "AWS::SNS::Topic",
        vendor: "sns",
        arn_resource_type: ArnResourceType::Unnamed,
    },
    ScannedResourceKind {
        resource_type: "AWS::SQS::Queue",
        vendor: "sqs",
        arn_resource_type: ArnResourceType::Unnamed,
    },
    ScannedResourceKind {
        resource_type: "AWS::SecretsManager::Secret",
        vendor: "secretsmanager",
        arn_resource_type: ArnResourceType::Named("secret"),
    },
];

/// Whether `resource_arn` names a resource an external access analyzer scans the policies
/// of: a well-formed ARN ([`is_resource_arn`]) whose service namespace and resource type are
/// one of [`SCANNED_RESOURCE_KINDS`].
///
/// An ARN of a service with ONE resource type names no type in its sixth field, so the field
/// is the resource's own id and must be a single segment: `arn:aws:s3:::reports` is a bucket
/// and `arn:aws:s3:::reports/quarter.csv` is an object inside it, which carries no policy of
/// its own. A NAMED type must be followed by an id for the same reason — `…:role/` addresses
/// no role.
pub fn scans_resource(resource_arn: &str) -> bool {
    if !is_resource_arn(resource_arn) {
        return false;
    }
    let Some(arn) = ::service_common::arn::parse(resource_arn) else {
        return false;
    };
    SCANNED_RESOURCE_KINDS.iter().any(|kind| {
        kind.vendor == arn.vendor
            && match kind.arn_resource_type {
                ArnResourceType::Named(named) => {
                    arn.resource_type() == named && arn.resource.len() > named.len() + 1
                }
                // The whole field is the resource's id, so it addresses nothing inside
                // the resource.
                ArnResourceType::Unnamed => !arn.resource.contains(['/', ':']),
            }
    })
}

#[cfg(test)]
mod tests {
    //! The half of the rule no request can drive: that the ARN forms listed here cover
    //! exactly the resource types the model declares.

    use super::*;

    /// RULE: every `ResourceType` the model declares has an ARN form here, and no row names
    /// a type the model does not declare — so the set of resources a scan accepts is the
    /// model's enum and not a list that drifted from it.
    #[test]
    fn every_resource_type_has_an_arn_form() {
        for declared in crate::ops::types::RESOURCE_TYPE_VALUES {
            assert!(
                SCANNED_RESOURCE_KINDS
                    .iter()
                    .any(|kind| kind.resource_type == *declared),
                "case {declared:?}: expected an ARN form for every declared ResourceType, got \
                 {SCANNED_RESOURCE_KINDS:?}"
            );
        }
        for kind in SCANNED_RESOURCE_KINDS {
            assert!(
                crate::ops::types::RESOURCE_TYPE_VALUES.contains(&kind.resource_type),
                "case {:?}: a row must name a ResourceType the model declares, got {:?}",
                kind.resource_type,
                crate::ops::types::RESOURCE_TYPE_VALUES
            );
        }
        assert_eq!(
            SCANNED_RESOURCE_KINDS.len(),
            crate::ops::types::RESOURCE_TYPE_VALUES.len(),
            "case the whole table: expected one row per declared ResourceType, got {} rows for \
             {} types",
            SCANNED_RESOURCE_KINDS.len(),
            crate::ops::types::RESOURCE_TYPE_VALUES.len()
        );
    }
}
