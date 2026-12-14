// SPDX-License-Identifier: CC0-1.0

//! How this module WORDS the two classes of constraint refusal it states, which differ in
//! their COUNT PREFIX.
//!
//! A refusal of a resource NAME outside the pattern `ClusterName`, `QueueName` and
//! `ComputeNodeGroupName` all carry is stated with the parenthesised plural written whatever
//! the count is (`crate::state::resource_name_violation`), and a refusal of a value outside a
//! bound the MODEL declares with the inflected count word
//! (`crate::state::constraint_violations`). Each is the prefix that class's own refusals are
//! recorded with, so neither is derived from the other and neither is derived from the count.
//!
//! What the two halves of the service make of these refusals end to end over the wire is
//! `tests/all/refusal_wording.rs`; here the choice itself is pinned, where it is made.

use super::*;

/// The constraint clause stated for a resource name outside its member's `@pattern`.
///
/// Spelled out rather than built from [`RESOURCE_NAME_PATTERN`] and
/// [`pattern_constraint`], so this pins the WORDING a client reads and not just the
/// composition. `ClusterName`, `QueueName` and `ComputeNodeGroupName` all target the same
/// expression (`smithy_query(query="shape", shape="ClusterName,QueueName,
/// ComputeNodeGroupName")`: `^(?!pcs_)^[A-Za-z][A-Za-z0-9-]+$`), quoted here as the service
/// publishes it — without the `^`/`$` pair the model wraps a full-match expression in.
const NAME_PATTERN_CONSTRAINT: &str =
    "Member must satisfy regular expression pattern: (?!pcs_)^[A-Za-z][A-Za-z0-9-]+";

/// The count prefix a refusal of a resource NAME is stated with.
const FIXED_PLURAL_PREFIX: &str = "1 validation error(s) detected: ";

/// RULE: a resource name outside that pattern is refused with the modelled
/// `ValidationException` whose sentence is the parenthesised-plural count prefix over the
/// member path and the pattern clause, and which carries the same `reason` and one
/// `fieldList` entry every constraint refusal of this service carries.
///
/// The rows span what the rule generalises over: the three name members that carry the
/// pattern, and the FORMS a name can miss it in — the reserved generated-id prefix, an
/// underscore anywhere, a leading digit, a leading hyphen, an inner space, another
/// punctuation character, a name too short to have a remainder at all, and a non-ASCII
/// letter.
#[test]
fn a_resource_name_refusal_is_stated_with_the_parenthesised_plural() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a cluster name carrying the reserved generated-id prefix",
            "clusterName",
            "pcs_reserved-name",
        ),
        (
            "a cluster name starting with a digit",
            "clusterName",
            "9-lives",
        ),
        (
            "a cluster name starting with a hyphen",
            "clusterName",
            "-leading-hyphen",
        ),
        ("a cluster name carrying a space", "clusterName", "two words"),
        ("a cluster name carrying a dot", "clusterName", "cluster.one"),
        ("a cluster name of one character", "clusterName", "c"),
        (
            "a cluster name carrying a non-ASCII letter",
            "clusterName",
            "clüster",
        ),
        (
            "a queue name carrying the reserved prefix",
            "queueName",
            "pcs_work",
        ),
        ("a queue name carrying an underscore", "queueName", "work_queue"),
        (
            "a compute node group name carrying the reserved prefix",
            "computeNodeGroupName",
            "pcs_nodes",
        ),
        (
            "a compute node group name carrying an underscore",
            "computeNodeGroupName",
            "node_group",
        ),
    ];

    for (case, member, name) in rows {
        let refused = resource_name_violation(member, name)
            .unwrap_or_else(|| panic!("case {case:?}: {name:?} must be refused"));
        let clause = format!(
            "Value at '{member}' failed to satisfy constraint: {NAME_PATTERN_CONSTRAINT}"
        );
        let expected = format!("{FIXED_PLURAL_PREFIX}{clause}");
        assert_eq!(
            refused.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason, REASON_FIELD_VALIDATION_FAILED,
            "case {case:?}: expected the field-validation reason, got {:?}",
            refused.reason
        );
        let fields: Vec<(String, String)> = refused
            .field_list
            .unwrap_or_default()
            .into_iter()
            .map(|field| (field.name, field.message))
            .collect();
        assert_eq!(
            fields,
            vec![(member.to_string(), clause)],
            "case {case:?}: expected one fieldList entry naming {member:?}, got {fields:?}"
        );
    }
}

/// RULE: a name INSIDE the pattern is not refused at all — the check states a refusal for
/// what the expression rules out and nothing else.
///
/// The rows span the forms the expression admits: either case of the leading letter, digits
/// and hyphens in the remainder, the shortest name the member's `@length(min: 3)` admits,
/// the longest its `@length(max: 40)` admits, and a `pcs`-prefixed name whose fourth
/// character is a hyphen rather than the underscore the reserved prefix carries.
#[test]
fn a_resource_name_inside_the_pattern_is_not_refused() {
    let longest = format!("c{}", "a".repeat(39));
    let rows: Vec<(&str, &str)> = vec![
        ("a lower-case name", "cluster"),
        ("an upper-case leading letter", "MyCluster-1"),
        ("digits and hyphens in the remainder", "a-9-b-0"),
        ("the shortest name the member admits", "pcs"),
        ("the longest name the member admits", longest.as_str()),
        (
            "a hyphen where the reserved prefix has an underscore",
            "pcs-cluster",
        ),
    ];

    for (case, name) in rows {
        for member in ["clusterName", "queueName", "computeNodeGroupName"] {
            let refused = resource_name_violation(member, name);
            assert!(
                refused.is_none(),
                "case {case:?} at {member:?}: expected {name:?} to be accepted, got {:?}",
                refused.map(|exception| exception.message)
            );
        }
    }
}

/// RULE: a refusal of a value outside a bound the MODEL declares keeps the INFLECTED count
/// word, so the two classes of refusal are not collapsed into one prefix in either
/// direction.
#[test]
fn a_modelled_bound_refusal_keeps_the_inflected_count_word() {
    let one = constraint_violations(&[("tags", length_at_least_constraint(1))]);
    assert_eq!(
        one.message,
        "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member \
         must have length greater than or equal to 1",
        "case \"one modelled bound\": got {:?}",
        one.message
    );

    let two = constraint_violations(&[
        ("networking.subnetIds", length_at_most_constraint(1)),
        ("networking.securityGroupIds", length_at_most_constraint(50)),
    ]);
    assert!(
        two.message.starts_with("2 validation errors detected: "),
        "case \"two modelled bounds\": expected the inflected plural, got {:?}",
        two.message
    );
    for member in ["networking.subnetIds", "networking.securityGroupIds"] {
        let clause = format!("Value at '{member}' failed to satisfy constraint: ");
        assert!(
            two.message.contains(&clause),
            "case \"two modelled bounds\": expected a clause about {member:?}, got {:?}",
            two.message
        );
    }
}
