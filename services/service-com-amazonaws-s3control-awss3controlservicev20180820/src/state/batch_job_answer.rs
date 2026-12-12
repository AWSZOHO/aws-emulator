// SPDX-License-Identifier: CC0-1.0

//! The containers every answer about a Batch Operations job CARRIES, whether or
//! not the job holds anything in them.
//!
//! An S3 Control answer about a job reports the modelled containers of the
//! job's own record as PRESENT elements holding their empty value, rather than
//! leaving them out: the grant list of a copy action a create named no grants
//! for is reported as `<AccessControlGrants/>`, and the filter of a manifest
//! generator that was given none as `<Filter/>`. A client reads
//! `Operation.S3PutObjectCopy.AccessControlGrants` as the empty list it is
//! instead of meeting a missing key, which is exactly the case of a job created
//! with the plainest configuration.
//!
//! What is filled in here is the container, never a value inside it: a member
//! the create DID name is reported exactly as it was submitted, and a container
//! the create left unset is reported empty — a list with no entry, a filter
//! selecting on nothing. The job's RECORD keeps what the create submitted, so
//! this is the reading of that record every reader shares
//! ([`crate::state::JobRecord::descriptor`]) rather than a rewrite of what was
//! stored.

use crate::ops::types::{JobManifestGenerator, JobOperation, S3JobManifestGenerator};

/// `operation` as an answer about the job reports it: the action the create
/// named, with the containers S3 Control always carries present.
pub fn reported_operation(operation: &JobOperation) -> JobOperation {
    let mut reported = operation.clone();
    if let Some(copy) = reported.s3_put_object_copy.as_mut() {
        // "Specifies the destination bucket … for the batch copy operation" —
        // the copy action's access-control grants are reported with the action,
        // and a copy created with none has an empty grant list rather than no
        // list at all.
        copy.access_control_grants = Some(copy.access_control_grants.clone().unwrap_or_default());
    }
    reported
}

/// `generator` as an answer about the job reports it: the generator the create
/// named, with its filter present.
pub fn reported_manifest_generator(generator: &JobManifestGenerator) -> JobManifestGenerator {
    match generator {
        JobManifestGenerator::S3JobManifestGenerator(s3) => {
            JobManifestGenerator::S3JobManifestGenerator(S3JobManifestGenerator {
                // A generator given no filter selects every object of its
                // source bucket, which is the filter that constrains nothing —
                // reported as the empty element rather than left out.
                filter: Some(s3.filter.clone().unwrap_or_default()),
                ..s3.clone()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        JobManifestGeneratorFilter, KeyNameConstraint, S3CopyObjectOperation, S3Grant, S3Grantee,
        S3SetObjectTaggingOperation, S3Tag,
    };

    /// One grant, as a create that names one submits it.
    fn grant(permission: &str) -> S3Grant {
        S3Grant {
            grantee: Some(S3Grantee {
                type_identifier: Some("CanonicalUser".to_string()),
                identifier: Some("canonical-user-id".to_string()),
                display_name: None,
            }),
            permission: Some(permission.to_string()),
        }
    }

    #[test]
    fn a_copy_action_is_reported_with_its_grant_list_whatever_the_create_named() {
        // The rows differ along what the rule generalises over: how many grants
        // the create named — none at all, the member carried as an empty list,
        // one grant, several — and whether the action is one that carries a
        // grant list at all.
        let cases: [(&str, Option<Vec<S3Grant>>, usize); 4] = [
            ("no grant member at all", None, 0),
            ("the member carried empty", Some(Vec::new()), 0),
            ("one grant", Some(vec![grant("READ")]), 1),
            (
                "several grants",
                Some(vec![grant("READ"), grant("WRITE"), grant("FULL_CONTROL")]),
                3,
            ),
        ];

        for (case, submitted, expected) in cases {
            let operation = JobOperation {
                s3_put_object_copy: Some(S3CopyObjectOperation {
                    target_resource: Some("arn:aws:s3:::destination-bucket".to_string()),
                    access_control_grants: submitted.clone(),
                    ..S3CopyObjectOperation::default()
                }),
                ..JobOperation::default()
            };
            let reported = reported_operation(&operation);
            let grants = reported
                .s3_put_object_copy
                .as_ref()
                .and_then(|copy| copy.access_control_grants.clone());
            assert_eq!(
                grants.as_ref().map(Vec::len),
                Some(expected),
                "case {case:?}: expected the grant list to be reported with {expected} entries, \
                 got {grants:?}"
            );
            // Nothing else about the action is rewritten.
            assert_eq!(
                reported
                    .s3_put_object_copy
                    .as_ref()
                    .and_then(|copy| copy.target_resource.clone()),
                Some("arn:aws:s3:::destination-bucket".to_string()),
                "case {case:?}: expected the submitted target resource to be reported unchanged"
            );
        }

        // An action with no grant list of its own gains no member: only the
        // containers the action declares are reported.
        let tagging = JobOperation {
            s3_put_object_tagging: Some(S3SetObjectTaggingOperation {
                tag_set: Some(vec![S3Tag {
                    key: "stage".to_string(),
                    value: "archived".to_string(),
                }]),
            }),
            ..JobOperation::default()
        };
        let reported = reported_operation(&tagging);
        assert!(
            reported.s3_put_object_copy.is_none()
                && reported
                    .s3_put_object_tagging
                    .as_ref()
                    .and_then(|tagging| tagging.tag_set.as_ref())
                    .is_some_and(|tags| tags.len() == 1),
            "expected a tagging action to be reported as submitted, got {reported:?}"
        );
    }

    #[test]
    fn a_manifest_generator_is_reported_with_its_filter_whatever_the_create_named() {
        // The rows differ in what the create's filter constrained: nothing at
        // all, one criterion, and several.
        let cases: [(&str, Option<JobManifestGeneratorFilter>); 4] = [
            ("no filter member at all", None),
            (
                "the member carried empty",
                Some(JobManifestGeneratorFilter::default()),
            ),
            (
                "one criterion",
                Some(JobManifestGeneratorFilter {
                    object_size_greater_than_bytes: Some(1024),
                    ..JobManifestGeneratorFilter::default()
                }),
            ),
            (
                "several criteria",
                Some(JobManifestGeneratorFilter {
                    eligible_for_replication: Some(true),
                    object_size_less_than_bytes: Some(4096),
                    key_name_constraint: Some(KeyNameConstraint {
                        match_any_prefix: Some(vec!["logs/".to_string()]),
                        ..KeyNameConstraint::default()
                    }),
                    ..JobManifestGeneratorFilter::default()
                }),
            ),
        ];

        for (case, submitted) in cases {
            let generator = JobManifestGenerator::S3JobManifestGenerator(S3JobManifestGenerator {
                source_bucket: "arn:aws:s3:::source-bucket".to_string(),
                filter: submitted.clone(),
                ..S3JobManifestGenerator::default()
            });
            let JobManifestGenerator::S3JobManifestGenerator(reported) =
                reported_manifest_generator(&generator);
            let filter = reported.filter.as_ref();
            assert!(
                filter.is_some(),
                "case {case:?}: expected the filter to be reported, got none"
            );
            assert_eq!(
                filter.and_then(|filter| filter.object_size_greater_than_bytes),
                submitted
                    .as_ref()
                    .and_then(|filter| filter.object_size_greater_than_bytes),
                "case {case:?}: expected the submitted criteria to be reported unchanged"
            );
            assert_eq!(
                reported.source_bucket, "arn:aws:s3:::source-bucket",
                "case {case:?}: expected the generator's source bucket to be reported unchanged"
            );
        }
    }
}
