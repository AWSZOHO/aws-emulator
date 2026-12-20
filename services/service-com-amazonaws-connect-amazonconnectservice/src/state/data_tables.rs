// SPDX-License-Identifier: CC0-1.0

//! The data tables of an instance: the records the data-table plane keeps, how an operation
//! resolves the one a request addresses, and the rule an attribute NAME a request names is held
//! to.
//!
//! One concern, so one file. The store hangs off the instance the tables belong to, the same way
//! every other resource inside an instance is kept, so an instance's delete drops its tables with
//! it. `CreateDataTable` — and every other writer of a table, its attributes or its values, each
//! still a scaffold of its own — is what writes a record here; until one does, an instance holds
//! no table and [`InstanceRecord::data_table`] resolves none, which is what makes an operation
//! that addresses one report it missing.

use super::InstanceRecord;

/// One data table of an instance, as this service records it.
///
/// It carries what identifies the table; the attributes and values a table holds are the
/// data-table plane's own, and the operations that record them are scaffolds of their own.
#[derive(Debug, Clone)]
pub struct DataTableRecord {
    /// `DataTableId`: this table's identifier, and this record's key in the instance.
    pub id: String,
    /// `Name`: the name the table was created with.
    pub name: String,
}

impl InstanceRecord {
    /// The table `data_table_id` names in this instance, or `None` when this instance holds no
    /// table under that identifier.
    ///
    /// A pure read of the store, so an operation that addresses a table reports it missing
    /// exactly while the store holds none under the identifier the request carried.
    #[must_use]
    pub fn data_table(&self, data_table_id: &str) -> Option<&DataTableRecord> {
        self.data_tables.get(data_table_id)
    }
}

/// The modelled `@length` bounds and `@pattern` of `com.amazonaws.connect#DataTableName`, the
/// shape every attribute NAME of this plane targets
/// (`smithy_query(query="shape",shape="AttributeNameList,DataTableName")` -> the list's member
/// targets `DataTableName`, length min 1 max 127, pattern
/// `^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$`).
///
/// They are the requirements the refusal below STATES as well as the ones it applies, so the
/// sentence and the check cannot drift: a name is admitted exactly while it satisfies all three.
pub const DATA_TABLE_NAME_MIN_LENGTH: i64 = 1;
/// See [`DATA_TABLE_NAME_MIN_LENGTH`].
pub const DATA_TABLE_NAME_MAX_LENGTH: i64 = 127;
/// See [`DATA_TABLE_NAME_MIN_LENGTH`].
pub const DATA_TABLE_NAME_PATTERN: &str = r"^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$";

/// Whether `name` is a value an attribute-name member admits: inside the `@length` bounds its
/// shape declares and matching the expression it declares.
///
/// The length is counted in CHARACTERS, as a Smithy `@length` on a string is
/// (`aws_smithy_schema_server::constraints`), and the expression is run as the MODEL writes it,
/// by the one engine every request of this tree is held to a `@pattern` by
/// (`service_common::unapplied_patterns::modelled_pattern_admits`) — so a name this service
/// admits is exactly one the request boundary would have admitted.
#[must_use]
pub fn admits_attribute_name(name: &str) -> bool {
    let length = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    (DATA_TABLE_NAME_MIN_LENGTH..=DATA_TABLE_NAME_MAX_LENGTH).contains(&length)
        && ::service_common::unapplied_patterns::modelled_pattern_admits(
            DATA_TABLE_NAME_PATTERN,
            name,
        )
}

/// The requirement a refusal of an attribute-name LIST states: every requirement that list's
/// element shape declares, nested inside `Member must satisfy constraint: [ … ]`.
///
/// A constraint one of a collection's ELEMENTS breaks is reported at the COLLECTION member, with
/// the element shape's WHOLE set rather than only the requirement the value broke — one request
/// is one validation error about one member, however many of that member's entries or rules it
/// broke. Both the nesting and each requirement sentence are the shared ones
/// (`service_common::validation_message::element_set_requirement` over
/// `service_common::validation_message::requirement`), and the order is the one those clauses
/// state: the `@length` maximum, then its minimum, then the `@pattern` — quoted as the expression
/// this service publishes, without the pair of anchors the model writes around it to make it a
/// whole-value match (`service_common::validation::unanchored`), while the CHECK above runs the
/// model's expression as written.
#[must_use]
pub fn attribute_name_requirement() -> String {
    ::service_common::validation_message::element_set_requirement(&[
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::MaxLength(
                DATA_TABLE_NAME_MAX_LENGTH,
            ),
        ),
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::MinLength(
                DATA_TABLE_NAME_MIN_LENGTH,
            ),
        ),
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::Pattern(
                ::service_common::validation::unanchored(DATA_TABLE_NAME_PATTERN),
            ),
        ),
    ])
}

/// The position — counted from one, the way the validation layer counts a collection's entries —
/// of the first evaluation set of `sets` carrying an attribute name its member does not admit, or
/// `None` when every name of every set is one it admits.
///
/// The first one alone, because the envelope states ONE validation error: the refusal names the
/// set the caller has to correct, and a set is named once however many of its names broke a rule.
#[must_use]
pub fn attribute_names_refusal<'name>(
    sets: impl IntoIterator<Item = &'name [String]>,
) -> Option<usize> {
    sets.into_iter()
        .position(|names| names.iter().any(|name| !admits_attribute_name(name)))
        .map(|position| position + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an attribute name is admitted exactly while it satisfies every requirement its
    /// element shape declares, and the refusal of a list carrying one that does not names the
    /// whole set of them.
    ///
    /// The rows span both ends of the published bound and one past each, a name the published
    /// expression admits that the issue did not cite (one carrying punctuation the class names),
    /// and one it refuses.
    #[test]
    fn an_attribute_name_satisfies_every_requirement_its_shape_declares() {
        let at_length = |count: usize| "a".repeat(count);
        let maximum = usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).expect("a positive maximum");
        let minimum = usize::try_from(DATA_TABLE_NAME_MIN_LENGTH).expect("a positive minimum");
        // (case, the name, whether the member admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a name at the minimum length", at_length(minimum), true),
            ("a name at the maximum length", at_length(maximum), true),
            ("a name one past the maximum", at_length(maximum + 1), false),
            ("a name far past the maximum", at_length(maximum * 8), false),
            ("an empty name", String::new(), false),
            // The published expression names letters, separators, numbers and this punctuation:
            // `- _ . : = @ ' |`.
            ("a name of letters and spaces", "price per unit".to_string(), true),
            ("a name carrying the published punctuation", "a-b_c.d:e=f@g'h|i".to_string(), true),
            ("a name of digits", "2026".to_string(), true),
            ("a name carrying punctuation the expression does not name", "price!".to_string(), false),
            ("a name carrying a slash", "a/b".to_string(), false),
        ];

        for (case, name, admitted) in rows {
            assert_eq!(
                admits_attribute_name(&name),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {}",
                admits_attribute_name(&name)
            );
        }

        let stated = attribute_name_requirement();
        let expected = "Member must satisfy constraint: [Member must have length less than or \
                        equal to 127, Member must have length greater than or equal to 1, Member \
                        must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}\\-_.:=@'|]+]";
        assert_eq!(
            stated, expected,
            "the refusal states every requirement the element shape declares: expected \
             {expected:?}, got {stated:?}"
        );
    }

    /// RULE: the refusal names the FIRST set whose names break a rule, counted from one, and a
    /// request whose every name is admitted is not refused at all.
    #[test]
    fn the_refusal_names_the_first_set_the_member_does_not_admit() {
        let long = "a".repeat(usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).unwrap_or(127) + 1);
        let good: Vec<String> = vec!["price".to_string()];
        let bad: Vec<String> = vec!["price".to_string(), long];
        /// (case, the sets of attribute names, the set position the refusal names).
        type Row = (&'static str, Vec<Vec<String>>, Option<usize>);
        let rows: Vec<Row> = vec![
            ("one set of admitted names", vec![good.clone()], None),
            ("no set at all", Vec::new(), None),
            ("the only set", vec![bad.clone()], Some(1)),
            (
                "the second of two sets",
                vec![good.clone(), bad.clone()],
                Some(2),
            ),
            (
                "the third of three sets, with the first two admitted",
                vec![good.clone(), good.clone(), bad.clone()],
                Some(3),
            ),
            (
                "two offending sets, of which the first is named",
                vec![bad.clone(), good.clone(), bad.clone()],
                Some(1),
            ),
        ];

        for (case, sets, position) in rows {
            let actual = attribute_names_refusal(sets.iter().map(Vec::as_slice));
            assert_eq!(
                actual, position,
                "case {case:?}: expected {position:?}, got {actual:?}"
            );
        }
    }
}
