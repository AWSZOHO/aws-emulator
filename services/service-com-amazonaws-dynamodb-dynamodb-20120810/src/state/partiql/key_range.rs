// SPDX-License-Identifier: CC0-1.0

//! What RANGE of one partition of a source a statement's `WHERE` clause bounds the plan
//! serving it to — the sort-key key condition of the read, told apart from the predicate
//! the rows that read are then judged by.

use super::*;

/// The KEY CONDITION a `WHERE` clause states on `sort_key`, as the predicate the range of
/// the source a plan READS is bounded by — `None` when the clause states none.
///
/// A read of one partition of a source is a read of a RANGE of that partition: "Use the
/// KeyConditionExpression parameter to provide a specific value for the partition key. The
/// Query operation will return all of the items from the table or index with that partition
/// key value. You can optionally narrow the scope of the Query operation by specifying a
/// sort key value and a comparison operator" (`QueryInput$KeyConditionExpression`), whose
/// sort-key forms are "sortKeyName = :sortkeyval", "sortKeyName < :sortkeyval", "<=", ">",
/// ">=", "sortKeyName BETWEEN :sortkeyval1 AND :sortkeyval2" and
/// "begins_with ( sortKeyName, :sortkeyval )". An entry outside that range is no part of
/// what the plan reads, so it is neither evaluated nor charged for — which is what makes a
/// bound on the KEY of the source cheaper than the same bound on any other attribute, where
/// every entry of the partition is read and only then judged.
///
/// Only the top-level conjunction bounds the read, for the reason
/// [`super::pinned_equalities`] reads only that: an `OR` branch requires none of its terms.
/// A term that names the sort key in a form no key condition takes — a `<>`, a negation, a
/// membership test, a comparison against another path or against a document path, a question
/// about its size — states no range of its own and stays what it is, a predicate over
/// whatever the plan read.
pub fn pinned_key_range(predicate: &Predicate, sort_key: &str) -> Option<Predicate> {
    let bounds = |operand: &PredicateOperand| {
        matches!(
            operand,
            PredicateOperand::Path(path)
                if path.is_attribute() && path.attribute() == sort_key
        )
    };
    let stated = |operand: &PredicateOperand| matches!(operand, PredicateOperand::Value(_));

    let mut terms: Vec<Predicate> = Vec::new();
    let mut pending = vec![predicate];
    while let Some(predicate) = pending.pop() {
        let bounding = match predicate {
            Predicate::All(branches) => {
                pending.extend(branches.iter());
                false
            }
            Predicate::Compare(left, op, right) => {
                !matches!(op, CompareOp::NotEqual)
                    && ((bounds(left) && stated(right)) || (bounds(right) && stated(left)))
            }
            Predicate::Between(value, low, high) => bounds(value) && stated(low) && stated(high),
            Predicate::BeginsWith(path, prefix) => {
                path.is_attribute() && path.attribute() == sort_key && stated(prefix)
            }
            _ => false,
        };
        if bounding {
            terms.push(predicate.clone());
        }
    }
    (!terms.is_empty()).then_some(Predicate::All(terms))
}
