// SPDX-License-Identifier: CC0-1.0

//! The opaque identifiers CloudWatch Logs names a log group and a log stream BY inside a
//! retrieved log record — the `@logGroupId` and `@logStreamId` system fields of
//! `GetLogRecord`'s `logRecord`.
//!
//! An id of this kind is not an ARN: the ARN of the group and of the stream is what the
//! ARN-valued members of this API carry, and these two fields name the same resources by the
//! service's own identifier instead — an opaque id a reader round-trips rather than parses. So
//! the value states nothing about where the resource lives and nothing a caller could build one
//! from, and it is rendered the way every identifier of this service that is not a name is: as a
//! canonical hyphenated UUID.
//!
//! What an id has to be is therefore: STABLE (the same resource reads the same id on every
//! retrieval, so records can be keyed on it), UNIQUE (two resources never share one) and
//! opaque. Each is derived from the resource's own identity — the account and Region holding
//! it, its log group's name and, for a stream, the stream's name — so it needs no stored
//! counter and survives a restart, and a re-created resource of another name is a different
//! resource with a different id.
//!
//! The derivation and the layout are the shared ones
//! ([`::service_common::stable_uuid_bytes`], [`::service_common::uuid_from_random_bytes`]): the
//! digest over the parts and the UUID's own version and variant bits, so nothing here spells out
//! a bit mask or a group boundary.

/// The kind tag each id is derived under, so the id of a log group and the id of a log stream
/// are drawn from disjoint spaces even where one names the other's name.
const LOG_GROUP_KIND: &str = "log-group";
const LOG_STREAM_KIND: &str = "log-stream";

/// The identifier the parts of one resource's identity derive, as the canonical hyphenated UUID
/// those parts name — so the value is one identifier and nothing of the identity behind it is
/// readable in it.
///
/// The parts are joined under a separator that cannot appear in a log group or log stream name
/// (`LogGroupName` is `^[\.\-_/#A-Za-z0-9]+$` and `LogStreamName` `^[^:*]*$`), so no two
/// different identities can be written as the same input — which is what the shared derivation
/// does with the NUL it writes after each part.
fn opaque_id(parts: &[&str]) -> String {
    ::service_common::uuid_from_random_bytes(::service_common::stable_uuid_bytes(parts))
}

/// The `@logGroupId` of the log group `name` of `account` in `region`.
#[must_use]
pub fn log_group_system_id(region: &str, account: &str, name: &str) -> String {
    opaque_id(&[LOG_GROUP_KIND, account, region, name])
}

/// The `@logStreamId` of the log stream `stream` of the log group `group`, of `account` in
/// `region`.
#[must_use]
pub fn log_stream_system_id(region: &str, account: &str, group: &str, stream: &str) -> String {
    opaque_id(&[LOG_STREAM_KIND, account, region, group, stream])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 8-4-4-4-12 lowercase-hex form of a canonical UUID.
    fn uuid_form(id: &str) -> bool {
        let groups: Vec<&str> = id.split('-').collect();
        groups.len() == 5
            && [8usize, 4, 4, 4, 12]
                .iter()
                .zip(&groups)
                .all(|(length, group)| {
                    group.len() == *length
                        && group
                            .chars()
                            .all(|held| held.is_ascii_hexdigit() && !held.is_ascii_uppercase())
                })
    }

    /// An id is stable, opaque and unique: the same resource reads the same id every time, the
    /// value is no ARN and states no part of the resource's identity, and resources differing in
    /// any one part of that identity read different ids.
    #[test]
    fn an_identifier_is_stable_opaque_and_unique() {
        const ACCOUNT: &str = "000000000000";
        const REGION: &str = "eu-west-2";
        const GROUP: &str = "/aws/ids/group";
        const STREAM: &str = "stream-one";

        let group_id = log_group_system_id(REGION, ACCOUNT, GROUP);
        assert_eq!(
            group_id,
            log_group_system_id(REGION, ACCOUNT, GROUP),
            "case \"the same log group twice\": expected one stable id, got {group_id:?}"
        );
        let stream_id = log_stream_system_id(REGION, ACCOUNT, GROUP, STREAM);
        assert_eq!(
            stream_id,
            log_stream_system_id(REGION, ACCOUNT, GROUP, STREAM),
            "case \"the same log stream twice\": expected one stable id, got {stream_id:?}"
        );

        // Opaque: each id is an identifier of its own rather than an ARN, and spells no part of
        // what it names.
        for (case, id) in [("the group", &group_id), ("the stream", &stream_id)] {
            assert!(
                uuid_form(id),
                "case {case:?}: expected a canonical UUID rather than an ARN, got {id:?}"
            );
            for part in [ACCOUNT, REGION, GROUP, STREAM] {
                assert!(
                    !id.contains(part),
                    "case {case:?}: expected {part:?} nowhere in the id, got {id:?}"
                );
            }
        }

        // Unique: every way two resources can differ gives two different ids, and a group's id
        // is never a stream's.
        let cases: [(&str, String); 5] = [
            (
                "another log group of the same account",
                log_group_system_id(REGION, ACCOUNT, "/aws/ids/other"),
            ),
            (
                "the same name in another Region",
                log_group_system_id("us-east-1", ACCOUNT, GROUP),
            ),
            (
                "the same name in another account",
                log_group_system_id(REGION, "000000000001", GROUP),
            ),
            (
                "another stream of the same group",
                log_stream_system_id(REGION, ACCOUNT, GROUP, "stream-two"),
            ),
            (
                "the same stream name under another group",
                log_stream_system_id(REGION, ACCOUNT, "/aws/ids/other", STREAM),
            ),
        ];
        for (case, other) in cases {
            assert!(
                uuid_form(&other),
                "case {case:?}: expected a canonical UUID, got {other:?}"
            );
            assert_ne!(
                other, group_id,
                "case {case:?}: expected an id of its own, got the group's {group_id:?}"
            );
            assert_ne!(
                other, stream_id,
                "case {case:?}: expected an id of its own, got the stream's {stream_id:?}"
            );
        }
    }
}
