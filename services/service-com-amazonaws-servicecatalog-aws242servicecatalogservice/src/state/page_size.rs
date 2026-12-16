// SPDX-License-Identifier: CC0-1.0

//! The page-size ceiling `ListPortfolios` enforces beyond its modelled range, and the
//! refusal a request past it is answered with.
//!
//! Most of this service's paginated inputs carry the model's narrow page-size shape
//! (`PageSize`, `@range 0..20`) and the boundary validator refuses a larger value before a
//! handler runs. The rest carry the wider `PageSizeMax100` (`@range 0..100`), and what an
//! operation accepts there is THAT operation's own: `ListPortfolios` is recorded refusing a
//! `PageSize` past [`MAX_PAGE_SIZE`] even though its member admits up to a hundred, while
//! the sibling reads that carry the same shape serve every value it admits. A ceiling is
//! therefore enforced only for the operation recorded enforcing one — a value the model
//! admits and nothing is recorded refusing is served.
//!
//! The refusal is the constraint-violation answer request validation gives — HTTP 400
//! `ValidationException` whose lowercase `message` carries the envelope over one clause —
//! built through the framework's own violation wording
//! ([`::aws_smithy_schema_server::constraints`]) so it reads exactly as the clause the
//! boundary validator renders for the narrow shape.

use ::aws_smithy_schema_server::constraints::{envelope, path, Violation, ViolationKind};

/// The largest `PageSize` `ListPortfolios` accepts: the maximum of the model's own narrow
/// page-size shape (`PageSize`, `@range 0..20`, which most of this service's paginated
/// inputs target), which that operation's request validation holds its wider member to as
/// well.
pub const MAX_PAGE_SIZE: i32 = 20;

/// The Smithy member name the ceiling is stated about; a violation path spells it in
/// lowerCamel.
const PAGE_SIZE_MEMBER: &str = "PageSize";

/// The sentence a `PageSize` past [`MAX_PAGE_SIZE`] is refused with, or `None` for one
/// within it (which includes the modelled default of 0, "no caller-imposed bound").
pub fn page_size_violation(page_size: i32) -> Option<String> {
    if page_size <= MAX_PAGE_SIZE {
        return None;
    }
    envelope(&[Violation {
        path: path::member(PAGE_SIZE_MEMBER),
        kind: ViolationKind::MaxValue(MAX_PAGE_SIZE.to_string()),
        value: Some(page_size.to_string()),
        sensitive: false,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ceiling is stated in the words the framework's own constraint walk states a
    /// `@range` maximum in, naming the member in lowerCamel and echoing the value asked
    /// for; a value within the ceiling states nothing.
    #[test]
    fn a_page_size_past_the_ceiling_is_the_constraint_envelope() {
        for within in [0, 1, 19, MAX_PAGE_SIZE] {
            assert!(
                page_size_violation(within).is_none(),
                "case {within:?}: a PageSize within the ceiling is not refused, got \
                 {:?}",
                page_size_violation(within)
            );
        }
        for past in [MAX_PAGE_SIZE + 1, 50, 100] {
            assert_eq!(
                page_size_violation(past),
                Some(format!(
                    "1 validation error detected: Value '{past}' at 'pageSize' failed to satisfy \
                     constraint: Member must have value less than or equal to 20"
                )),
                "case {past:?}: unexpected refusal sentence"
            );
        }
    }
}
