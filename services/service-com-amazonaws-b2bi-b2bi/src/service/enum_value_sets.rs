// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enumerated type's admissible values in when it refuses a
//! value outside that type.
//!
//! RULE: a refusal of a value outside an enumerated type states that type's whole value set
//! in the order the front door's own TABLE of the admissible values is walked — ascending
//! bucket, the bucket being the low bits of the value's own string hash, and a bucket
//! holding more than one value read from the head each was pushed onto, so the LATER of two
//! that share a bucket is stated first
//! ([`::service_common::validation_message::hashed_enum_order`]) — and not in the order the
//! model declares the type's members in.
//!
//! The order is computed from the declared values themselves, so it belongs to the
//! enumerated TYPE and not to a member, an operation or a depth: every member of every
//! operation targeting one enum is listed alike, at whatever depth and in whatever binding
//! the value arrived, and a type the model gains needs nothing added here. It is the type's
//! up to the chain order of values that COLLIDE, which follows the order they were declared
//! in, so a model revision that reorders a type's declaration moves the stated set only
//! where two of its values share a bucket.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause and the
//! requirement's own words come from the framework and from the shared home for
//! boundary-refusal wording ([`::service_common::validation_message::requirement`]), so
//! this service cannot word the constraint differently from the services that state the
//! same sentence. Only the order inside the enum clause is chosen here.

use ::service_common::validation_message::hashed_enum_order;

/// `declared` — an enumerated type's admissible values as the validating walk collected
/// them, which is the order the model declares them in — in the order this service states
/// them.
pub(crate) fn stated_value_set(declared: &[String]) -> Vec<String> {
    hashed_enum_order(declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::validation_message::enum_value_bucket;

    /// The model's `X12Version` (`smithy_query(query="shape",shape="X12Version")`), a type
    /// the issue under fix did not cite, in the order the model declares it.
    fn x12_version() -> Vec<String> {
        [
            "VERSION_4010",
            "VERSION_4030",
            "VERSION_4050",
            "VERSION_4060",
            "VERSION_5010",
            "VERSION_5010_HIPAA",
        ]
        .iter()
        .map(|value| (*value).to_string())
        .collect()
    }

    /// The order belongs to the VALUES, not to the order they reach the clause in: the same
    /// set presented declared and reversed is stated alike, and the stated set holds
    /// exactly the declared values.
    #[test]
    fn one_type_is_stated_alike_whatever_order_it_is_presented_in() {
        let declared = x12_version();
        let stated = stated_value_set(&declared);
        let mut reversed = declared.clone();
        reversed.reverse();
        let from_reversed = stated_value_set(&reversed);
        assert_eq!(
            from_reversed, stated,
            "case \"X12Version reversed\": expected {stated:?}, got {from_reversed:?}"
        );
        let mut held = stated.clone();
        held.sort();
        let mut all = declared.clone();
        all.sort();
        assert_eq!(
            held, all,
            "case \"X12Version\": the stated set must hold every declared value and no \
             other, got {stated:?}"
        );
    }

    /// The set is stated in ascending bucket, whatever the type: the invariant the order is
    /// defined by, checked over the types this service's model declares at three different
    /// sizes.
    #[test]
    fn the_stated_set_ascends_by_bucket() {
        // Source: `smithy_query(query="shape",shape="TransformerStatus,FileFormat,
        // X12Version")` — the declared values of three of this model's enumerated types.
        let types: Vec<(&str, Vec<String>)> = vec![
            (
                "TransformerStatus",
                ["active", "inactive"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            (
                "FileFormat",
                ["XML", "JSON", "NOT_USED"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            ("X12Version", x12_version()),
        ];
        for (case, declared) in types {
            let stated = stated_value_set(&declared);
            let buckets: Vec<u32> = stated
                .iter()
                .map(|value| enum_value_bucket(value.as_str()))
                .collect();
            assert!(
                buckets.windows(2).all(|pair| pair[0] <= pair[1]),
                "case {case:?}: expected the set stated in ascending bucket, got \
                 {stated:?} at buckets {buckets:?}"
            );
        }
    }
}
