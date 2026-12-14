// SPDX-License-Identifier: CC0-1.0

//! The MEMBER a constraint violation is at, as the tables that word one read it.
//!
//! The framework hands a refusal the dotted path of the value it refused, spelled the way an
//! input is laid out on the wire: lowerCamel member names, a struct member following its
//! parent, and an element of a collection naming its 1-based POSITION before the step into the
//! collection (`userIds.2.member`). The position is a fact of the one request that was sent —
//! the same bad value one element later is the same fault — so a table keyed by the member
//! cannot be keyed by the path as it arrives.
//!
//! [`member_path`] is that key: the path with every position dropped, so
//! `userIds.2.member` and `userIds.7.member` both read as `userIds.member`, a bad element of a
//! list is told apart from a bad list (`userIds`), and a member nested inside a structure keeps
//! the parents that say which member it is (`cacheUsageLimits.dataStorage.unit`).
//!
//! One reading for all three tables that word a refusal by member
//! ([`super::enum_value`], [`super::pattern_value`], [`super::length_value`]), so they cannot
//! drift into different spellings of one position.

use smithy_server_runtime::Violation;

/// The member `violation` is at: its path with the position of every collection element
/// dropped.
pub fn member_path(violation: &Violation) -> String {
    violation
        .path
        .split('.')
        // A segment that is all digits is a POSITION inside a collection, which belongs to the
        // request rather than to the member. Every other segment names a member or the step
        // into a collection, both of which say WHICH member the value was at.
        .filter(|segment| !segment.chars().all(|character| character.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(".")
}
