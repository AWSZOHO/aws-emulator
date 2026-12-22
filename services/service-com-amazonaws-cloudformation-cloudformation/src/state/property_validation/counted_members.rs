// SPDX-License-Identifier: CC0-1.0

//! The question a resource type's registry SCHEMA makes decidable about a LIST a declaration
//! states: how many items it may hold, stated as that list's `maxItems`.
//!
//! A schema states, beside the members a structure has ([`super::nested_declared_members`]) and
//! the ones it requires ([`super::nested_required_members`]), the ITEM COUNT a list-valued
//! member is bounded by — the bound the member the list is passed to publishes, so a list
//! carrying more than that is one no handler of the type could ever be given. The stage that
//! runs before provisioning reports it and the operation deploys nothing.
//!
//! What the validator reports is the JSON POINTER of the judged list inside the property
//! document, the bound it was held to and the count it carried
//! ([`maximum_item_count_reason`]) — and nothing of the items themselves, so a list whose
//! elements carry a credential needs no redaction here.
//!
//! The catalogue is the same kind as the rest of that stage's and is read the same way: one row
//! per (resource type, structure, list member) whose schema-stated bound this emulator knows,
//! so a list no row covers is left to the service that owns the resource rather than guessed
//! at. A value that is no list at all has no items to count and is admitted, exactly as a value
//! that is no text has no length to judge ([`super::bounded_properties`]).

use super::{member_path, PropertyFailure, StoredResource};

/// One LIST-valued member whose item count its type's schema bounds.
#[derive(Debug, Clone, Copy)]
pub struct CountedMembers {
    /// The resource type the list belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the STRUCTURE
    /// that carries the list, each spelled as a template spells it — the same chain the
    /// questions about a nested structure's members carry, walked the same way
    /// ([`super::judged_at`]), so a list inside the elements of a list-valued property is judged
    /// once per element. The EMPTY chain is the property document itself, for a list-valued
    /// property of the resource.
    pub structure: &'static [&'static str],
    /// The list member of that structure, as a template spells it.
    pub member: &'static str,
    /// The most items the schema admits in it (`maxItems`).
    pub maximum: usize,
}

/// The lists this stage knows the published item-count bound of.
///
/// Source for each row: the `Maximum` the resource type's entry in the "AWS resource and
/// property types reference" publishes for that list, which the type's registry schema carries
/// as the list's `maxItems`.
pub const COUNTED_MEMBERS: &[CountedMembers] = &[
    // `AWS::Logs::MetricFilter`'s `MetricTransformation.Dimensions` is published with
    // "Maximum: 3": "you can specify up to three dimensions" for the metric a filter publishes
    // ("Dimensions", `MetricTransformation$dimensions` of the CloudWatch Logs model, whose own
    // `@length` bounds that map at 3 entries), so a transformation naming a fourth names a
    // dimension no filter could ever publish with.
    CountedMembers {
        resource_type: crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER,
        structure: &[crate::state::provisioning::logs_resources::METRIC_TRANSFORMATIONS],
        member: crate::state::provisioning::logs_resources::TRANSFORMATION_DIMENSIONS,
        maximum: METRIC_TRANSFORMATION_MAX_DIMENSIONS,
    },
];

/// The most dimensions one metric transformation may publish its metric with — see the row
/// above.
pub const METRIC_TRANSFORMATION_MAX_DIMENSIONS: usize = 3;

/// Every failure a resource's lists earn against the item-count bounds its type's schema states
/// ([`COUNTED_MEMBERS`]): one per ROW the declaration breaks, in the order the catalogue states
/// them, and within a row the first list it REFUSES — a list inside the bound is passed over,
/// so a later one past it is still judged; empty for a type with no row, for a structure or a
/// member the declaration does not carry, and for every list the bound admits.
///
/// Each row is a condition of the schema in its own right, so a document breaking two of them is
/// refused with the two errors they are ([`super::resource_failures`] says why).
pub(super) fn lists_past_their_item_counts(resource: &StoredResource) -> Vec<PropertyFailure> {
    COUNTED_MEMBERS
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .filter_map(|row| {
            let (at, found) = super::judged_at(&resource.properties, row.structure)
                .into_iter()
                .find_map(|(mut at, stated)| {
                    let items = stated.get(row.member)?.as_array()?;
                    (items.len() > row.maximum).then(|| {
                        at.push(row.member.to_string());
                        (at, items.len())
                    })
                })?;
            let at: Vec<&str> = at.iter().map(String::as_str).collect();
            Some(PropertyFailure {
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                reason: maximum_item_count_reason(&at, row.maximum, found),
                path: member_path(&resource.logical_id, &at),
            })
        })
        .collect()
}

/// How the schema validator reports a list carrying more items than its `maxItems` admits:
/// fixed text around the member that was judged, the bound it is held to and the count it
/// carried.
///
/// Every variable part comes from what was judged — the member as a pointer into the resource's
/// property document, the bound its list is held to ([`COUNTED_MEMBERS`]) and the count the
/// declaration's own — so nothing of any one deployment is in the sentence.
pub fn maximum_item_count_reason(member: &[&str], maximum: usize, found: usize) -> String {
    format!(
        "#/{}: expected maximum item count: {maximum}, found: {found}",
        member.join("/")
    )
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

    /// One dimension pair, as a template writes one.
    fn dimension(key: &str) -> Value {
        json!({"Key": key, "Value": format!("$.{key}")})
    }

    /// One transformation carrying `dimensions`.
    fn transformation(dimensions: Vec<Value>) -> Value {
        json!({
            "MetricName": "Errors",
            "MetricNamespace": "Service/Logs",
            "MetricValue": "1",
            "Dimensions": dimensions,
        })
    }

    /// RULE: a list carrying more items than its schema's `maxItems` admits fails the
    /// validation, naming the bound and the count it carried at the pointer of the list judged;
    /// a list at or inside the bound does not.
    ///
    /// The rows span the bound itself — one under it, the bound exactly, one past it and one
    /// well past it — which is what a bound generalises over.
    #[test]
    fn a_list_past_its_item_count_fails_the_validation() {
        let names = ["a", "b", "c", "d", "e"];
        for carried in 0..=names.len() {
            let dimensions: Vec<Value> = names[..carried].iter().map(|key| dimension(key)).collect();
            let resources = vec![declared(
                "R",
                crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER,
                json!({
                    "LogGroupName": "a-group",
                    "FilterPattern": "{ $.a > 0 }",
                    "MetricTransformations": [transformation(dimensions)],
                }),
            )];
            let expected = (carried > METRIC_TRANSFORMATION_MAX_DIMENSIONS).then(|| {
                maximum_item_count_reason(
                    &["MetricTransformations", "0", "Dimensions"],
                    METRIC_TRANSFORMATION_MAX_DIMENSIONS,
                    carried,
                )
            });
            let failed = super::super::failure(&resources);
            assert_eq!(
                failed.as_ref().map(|failure| failure.reason.clone()),
                expected,
                "case {carried} dimension(s): expected {expected:?}, got {failed:?}"
            );
            if let Some(failure) = failed {
                assert_eq!(
                    failure.path, "/Resources/R/Properties/MetricTransformations/0/Dimensions",
                    "case {carried} dimension(s): expected the pointer of the list judged, got \
                     {failure:?}"
                );
            }
        }
    }
}
