// SPDX-License-Identifier: CC0-1.0

//! Tests for [`super::member_path`]: WHICH member of this API a framework violation is at, over
//! every shape of path the framework spells one with.
//!
//! The three tables that word a refusal by member ([`super::enum_value`],
//! [`super::pattern_value`], [`super::length_value`]) are keyed by that reading, so a change to
//! it silently re-keys all three. These rows pin it directly, beside the end-to-end suites that
//! drive the same seam over the wire.

#![cfg(test)]

use super::member_path::member_path;
use smithy_server_runtime::{Violation, ViolationKind};

/// A violation at `path`, of a kind these rows do not read.
fn at(path: &str) -> Violation {
    Violation {
        path: path.to_string(),
        kind: ViolationKind::UniqueItems,
        value: None,
        sensitive: false,
    }
}

/// The paths the framework spells, in every shape a member of this API arrives under: a scalar
/// member, a list, an element of a list at either end of it and past the first ten, a member
/// nested two structures deep, and a map entry whose key is a value the caller chose.
#[test]
fn an_element_position_names_no_member() {
    let cases: &[(&str, &str)] = &[
        ("sourceType", "sourceType"),
        ("serviceUpdateStatus", "serviceUpdateStatus"),
        ("serviceUpdateStatus.1.member", "serviceUpdateStatus.member"),
        ("serviceUpdateStatus.12.member", "serviceUpdateStatus.member"),
        ("userIds.2.member", "userIds.member"),
        (
            "cacheUsageLimits.dataStorage.unit",
            "cacheUsageLimits.dataStorage.unit",
        ),
        ("parameterNameValues.a-key.member", "parameterNameValues.a-key.member"),
    ];
    for (path, expected) in cases {
        let member = member_path(&at(path));
        assert_eq!(
            &member, expected,
            "case {path:?}: expected the member {expected:?}, got {member:?}"
        );
    }
}

/// The POSITION is the only thing dropped: the same bad value one element later is the same
/// member, so two positions of one list read alike while the list itself reads differently from
/// its elements.
#[test]
fn two_positions_of_one_list_name_the_same_member() {
    let first = member_path(&at("userIdsToAdd.1.member"));
    let seventh = member_path(&at("userIdsToAdd.7.member"));
    assert_eq!(
        first, seventh,
        "two positions of one list must name one member, got {first:?} and {seventh:?}"
    );
    let whole = member_path(&at("userIdsToAdd"));
    assert_ne!(
        first, whole,
        "an element must not read as the list itself, got {first:?} for both"
    );
}
