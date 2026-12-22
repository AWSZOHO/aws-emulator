// SPDX-License-Identifier: CC0-1.0

//! The has-this-member-at-all question asked of a structure NESTED inside a declaration's
//! property, rather than of the property document itself.
//!
//! A resource type's schema states its property types as structures of their own, each with the
//! complete set of members a declaration of that kind may carry — so a structure carrying a
//! member its own contract does not state is one no handler of the type could ever be given,
//! exactly as a document carrying a member the TYPE does not state is
//! ([`super::declared_properties`] asks that question of the document): the stage that runs
//! before provisioning reports it, naming the member it does not recognise, and the operation
//! deploys nothing. Without that answer the member is simply dropped, and the stack completes
//! reporting a configuration the owning service was never asked for — which is the one thing a
//! template typo or an unsupported field must not do.
//!
//! What it reports is the SAME sentence that question reports
//! ([`super::declared_properties::unsupported_property_reason`]) — `Unsupported property
//! [<member>]`, whose one variable part is the member the declaration wrote — and it reports it
//! at the JSON pointer of the STRUCTURE that carried the member, which is the element of the
//! submitted template the validation was applied to ([`super::member_path`] spells that
//! pointer, with the index of an element where the structure sits in a list). The sibling
//! question about a structure's required members names that same structure for the same reason
//! ([`super::nested_required_members`]): the path is the structure judged, and the member is
//! what the sentence names. (A member of the DOCUMENT ITSELF is reported at its own pointer,
//! because the document's own pointer names no member at all.)
//!
//! The catalogue is the same kind as the rest of that stage's and is read the same way: one row
//! per (resource type, nested structure), carrying the members that structure's contract
//! publishes IN FULL, so a structure no row covers is left to the service that owns the resource
//! rather than guessed at. A row has to be COMPLETE to be safe — a member the contract publishes
//! but the row omits would fail a declaration the real service accepts — which is why the rows
//! are the structures whose contracts publish few enough members to carry in full. A value that
//! is no object (an expression this service left unevaluated, a value the author wrote where the
//! schema states a structure) is passed over: what it fails is a constraint another question of
//! this stage judges.

use super::{PropertyFailure, StoredResource};

/// One nested property structure's MEMBERS: the complete set a structure of that kind may
/// carry.
#[derive(Debug, Clone, Copy)]
pub struct NestedDeclaredMembers {
    /// The resource type the structure belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the structure
    /// judged, each spelled as a template spells it — the same chain
    /// [`super::nested_required_members::NestedRequiredMembers::structure`] carries, walked the
    /// same way, so a structure nested inside a list-valued property is judged once per element.
    pub structure: &'static [&'static str],
    /// Every member that structure's contract publishes, in the order the reference publishes
    /// them (alphabetically).
    pub members: &'static [&'static str],
}

/// The nested structures this stage knows the COMPLETE member set of.
///
/// Source for each row: the property type's entry in the "AWS resource and property types
/// reference" of the CloudFormation User Guide, which lists every member the type's registry
/// schema states for that structure — the whole list, since a member missing from a row would
/// be reported as one the structure does not have.
///
/// The member names are the SAME constants the deployment reads those structures through
/// ([`crate::state::provisioner::declared_logging_status`] and its siblings), so the set a
/// declaration is held to cannot drift from the set the deployment carries onto the owning
/// service's call.
pub const NESTED_DECLARED_MEMBERS: &[NestedDeclaredMembers] = &[
    // `AWS::S3::Bucket`'s `LoggingConfiguration` publishes exactly three members: the
    // destination bucket the server access logs are delivered to, the prefix their keys carry
    // and the key format they are delivered under. (The owning API's own `LoggingEnabled` also
    // takes `TargetGrants`, and names the first two `TargetBucket` and `TargetPrefix` — none of
    // which this structure publishes, so a declaration naming one names a member it does not
    // have.)
    NestedDeclaredMembers {
        resource_type: crate::state::template::S3_BUCKET,
        structure: &[crate::state::provisioner::LOGGING_CONFIGURATION],
        members: &[
            crate::state::provisioner::DESTINATION_BUCKET_NAME,
            crate::state::provisioner::LOG_FILE_PREFIX,
            crate::state::provisioner::TARGET_OBJECT_KEY_FORMAT,
        ],
    },
    // ...and its `AccelerateConfiguration` publishes ONE member, the Transfer Acceleration
    // state to put the bucket in, which the owning API names `Status`.
    NestedDeclaredMembers {
        resource_type: crate::state::template::S3_BUCKET,
        structure: &[crate::state::provisioner::ACCELERATE_CONFIGURATION],
        members: &[ACCELERATION_STATUS],
    },
    // `AWS::Logs::MetricFilter`'s `MetricTransformations` are `MetricTransformation`
    // structures, each publishing exactly six members: the metric's name, namespace, value and
    // unit, the value it publishes for a log event that matched nothing, and the dimensions it
    // is published with. (The owning API's own `MetricTransformation` takes the same six up to
    // case and nothing else, so a declaration naming a member beside them names one the
    // structure does not have.)
    NestedDeclaredMembers {
        resource_type: crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER,
        structure: &[crate::state::provisioning::logs_resources::METRIC_TRANSFORMATIONS],
        members: crate::state::provisioning::logs_resources::METRIC_TRANSFORMATION_MEMBERS,
    },
    // ...and each `Dimension` inside one publishes exactly two: the dimension's name, and the
    // field of the log event its value is taken from. The pair IS the dimension — the API's own
    // member is a MAP from the one to the other — so a declaration naming a third member names
    // one the structure does not have.
    NestedDeclaredMembers {
        resource_type: crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER,
        structure: &[
            crate::state::provisioning::logs_resources::METRIC_TRANSFORMATIONS,
            crate::state::provisioning::logs_resources::TRANSFORMATION_DIMENSIONS,
        ],
        members: crate::state::provisioning::logs_resources::DIMENSION_MEMBERS,
    },
];

/// The one member an `AccelerateConfiguration` publishes, which is also the member whose value
/// set this stage holds a declaration to ([`super::enum_properties`]).
pub const ACCELERATION_STATUS: &str = "AccelerationStatus";

/// Every member a resource's declaration carries in a nested structure it STATES that that
/// structure's contract does not publish ([`NESTED_DECLARED_MEMBERS`]) — the rows of the
/// catalogue in the order it holds them, within a row the structures in the order the
/// declaration states them, and within a structure the first member the contract does not
/// publish, in the document's own order; empty for a type with no row, for a structure the
/// declaration does not state, and for one carrying only members its row names.
///
/// The structures a row is about are found by the ONE walk of this stage that steps a property
/// document down a chain of members ([`super::judged_at`]), so a structure nested in a
/// list-valued property is judged once per element and reported at that element's own pointer,
/// and how many structures one declaration is judged on is bounded there rather than by the
/// document.
///
/// A value that is no structure at all judges nothing, and neither does an INTRINSIC FUNCTION
/// written where a structure belongs ([`crate::state::template::is_intrinsic`] reads what one
/// looks like) — an expression this service left unevaluated is not a structure carrying
/// members the contract does not publish.
pub(super) fn undeclared_nested_members(resource: &StoredResource) -> Vec<PropertyFailure> {
    NESTED_DECLARED_MEMBERS
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .flat_map(|row| {
            super::judged_at(&resource.properties, row.structure)
                .into_iter()
                .filter_map(|(at, stated)| {
                    stated
                        .as_object()
                        .filter(|members| !crate::state::template::is_intrinsic(members))
                        .map(|members| (at, members))
                })
                .filter_map(|(at, members)| {
                    let unsupported = members
                        .keys()
                        .find(|member| !row.members.contains(&member.as_str()))?;
                    let at: Vec<&str> = at.iter().map(String::as_str).collect();
                    Some(PropertyFailure {
                        logical_id: resource.logical_id.clone(),
                        resource_type: resource.resource_type.clone(),
                        reason: super::declared_properties::unsupported_property_reason(
                            unsupported,
                        ),
                        path: super::member_path(&resource.logical_id, &at),
                    })
                })
                .collect::<Vec<PropertyFailure>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::{json, Value};
    use ::std::collections::BTreeMap;

    /// One declared resource of `resource_type` carrying `properties`.
    fn declared(logical_id: &str, resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: logical_id.to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: format!("{logical_id}-physical"),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// One row: the case, the type judged, the declaration, and the member the stage must name
    /// with the pointer it must name it at — `None` for a declaration it passes.
    type Row = (
        &'static str,
        &'static str,
        Value,
        Option<(&'static str, &'static str)>,
    );

    /// RULE: a member a nested structure's contract does not publish fails the validation,
    /// naming that member in its sentence and the STRUCTURE that carried it in its pointer; a
    /// structure made only of members the contract publishes does not.
    ///
    /// The rows differ along what the rule generalises over: which structure carries the
    /// member, whether it is the owning API's own spelling of a published member or a name the
    /// contract publishes nothing for, and the form the property's value takes at all.
    #[test]
    fn a_member_a_nested_structure_does_not_publish_fails_the_validation() {
        // (case, type, properties, the member the stage must name with its pointer).
        let rows: &[Row] = &[
            (
                "a logging configuration naming the owning API's spelling of the destination",
                crate::state::template::S3_BUCKET,
                json!({"LoggingConfiguration": {"TargetBucket": "audit", "TargetPrefix": "a/"}}),
                Some(("TargetBucket", "LoggingConfiguration")),
            ),
            (
                "a logging configuration naming a member beside the published ones",
                crate::state::template::S3_BUCKET,
                json!({
                    "LoggingConfiguration": {
                        "DestinationBucketName": "audit",
                        "LogFilePrefix": "a/",
                        "TargetGrants": [],
                    }
                }),
                Some(("TargetGrants", "LoggingConfiguration")),
            ),
            (
                "a logging configuration naming only published members",
                crate::state::template::S3_BUCKET,
                json!({
                    "LoggingConfiguration": {
                        "DestinationBucketName": "audit",
                        "LogFilePrefix": "a/",
                        "TargetObjectKeyFormat": {"SimplePrefix": {}},
                    }
                }),
                None,
            ),
            (
                "an acceleration configuration naming the API's own member name",
                crate::state::template::S3_BUCKET,
                json!({"AccelerateConfiguration": {"Status": "Enabled"}}),
                Some(("Status", "AccelerateConfiguration")),
            ),
            (
                "an acceleration configuration naming the published member",
                crate::state::template::S3_BUCKET,
                json!({"AccelerateConfiguration": {"AccelerationStatus": "Enabled"}}),
                None,
            ),
            (
                "a bucket declaring neither structure",
                crate::state::template::S3_BUCKET,
                json!({"BucketName": "assets"}),
                None,
            ),
            (
                "a property whose value is no structure at all",
                crate::state::template::S3_BUCKET,
                json!({"LoggingConfiguration": "audit"}),
                None,
            ),
            (
                "a property whose value this service left unevaluated",
                crate::state::template::S3_BUCKET,
                json!({"LoggingConfiguration": {"Ref": "LogBucket"}}),
                None,
            ),
            (
                "the same structure on a type this catalogue holds no row for",
                "AWS::StepFunctions::StateMachine",
                json!({
                    "DefinitionString": "{}",
                    "RoleArn": "arn:aws:iam::000000000000:role/r",
                    "LoggingConfiguration": {"Level": "ALL"},
                }),
                None,
            ),
        ];
        for (case, resource_type, properties, unsupported) in rows {
            let resources = vec![declared("R", resource_type, properties.clone())];
            let failed = super::super::failure(&resources);
            assert_eq!(
                failed.as_ref().map(|failure| failure.reason.clone()),
                unsupported.map(|(member, _)| {
                    super::super::declared_properties::unsupported_property_reason(member)
                }),
                "case {case:?}: expected the unsupported member {unsupported:?}, got {failed:?}"
            );
            if let (Some(failure), Some((_, at))) = (&failed, unsupported) {
                assert_eq!(
                    failure.path,
                    format!("/Resources/R/Properties/{at}"),
                    "case {case:?}: expected the pointer of the structure judged, got \
                     {failure:?}"
                );
            }
        }
    }
}
