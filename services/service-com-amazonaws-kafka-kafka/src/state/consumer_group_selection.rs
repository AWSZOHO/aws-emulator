// SPDX-License-Identifier: CC0-1.0

//! Which consumer groups one replication flow replicates, and the refusal a
//! pattern list this service could not select groups by earns.
//!
//! `ConsumerGroupsToReplicate` and `ConsumerGroupsToExclude` are documented as
//! "List of regular expression patterns indicating the consumer groups to copy" /
//! "that should not be replicated" — the same kind of member as a flow's topic
//! selection — so they are admitted by the same reading of a selection pattern
//! ([`super::topic_pattern_error`]) and refused in the same words
//! ([`super::invalid_regex_message`]). One reading, so a create and an update
//! cannot disagree about which pattern lists a replicator may hold, and a stored
//! flow holds only patterns groups can actually be selected by.
//!
//! Its own file because a flow's consumer-group selection is its own concern:
//! the state module keeps to the records.

use super::*;

/// Why a replication flow's consumer-group selection pattern lists cannot be
/// stored: WHICH member is at fault and why, or `None` when they are admissible.
///
/// The one rule `CreateReplicator` and `UpdateReplicationInfo` admit these lists
/// by, so both refuse the same values and name the same member — spelled as the
/// wire carries it (`jsonName`), which is how every refusal of this service names
/// a parameter.
///
/// Each list is held to the same three bounds a flow's topic selection is
/// ([`super::topic_patterns_violation`]): no more patterns than
/// [`MAX_TOPIC_PATTERNS_PER_FLOW`], every one of them a pattern groups can be
/// selected by, and the list usable together as the matcher the selection builds
/// — so what one create can cost is bounded by this rather than by what the
/// caller wrote.
pub fn consumer_group_patterns_violation(
    consumer_groups_to_replicate: &[String],
    consumer_groups_to_exclude: &[String],
) -> Option<SelectionPatternsViolation> {
    for (member, patterns) in [
        (
            CONSUMER_GROUPS_TO_REPLICATE_MEMBER,
            consumer_groups_to_replicate,
        ),
        (CONSUMER_GROUPS_TO_EXCLUDE_MEMBER, consumer_groups_to_exclude),
    ] {
        if patterns.len() > MAX_TOPIC_PATTERNS_PER_FLOW {
            return Some(SelectionPatternsViolation {
                member,
                message: format!(
                    "{member} may hold at most {MAX_TOPIC_PATTERNS_PER_FLOW} patterns, not {}.",
                    patterns.len()
                ),
            });
        }
        // The selection-pattern reading of this service, so a consumer-group
        // pattern and a topic pattern are the same kind of value and a caller is
        // told the same thing about either.
        if let Some(message) = patterns
            .iter()
            .find_map(|pattern| crate::state::topic_pattern_error(pattern))
        {
            return Some(SelectionPatternsViolation { member, message });
        }
        if crate::state::topic_matcher(patterns).is_none() {
            return Some(SelectionPatternsViolation {
                member,
                message: format!(
                    "{member} holds patterns too large to be used together as a consumer group \
                     filter."
                ),
            });
        }
    }
    None
}

/// The member a flow names the consumer groups it copies in, as the wire spells
/// it.
pub const CONSUMER_GROUPS_TO_REPLICATE_MEMBER: &str = "consumerGroupsToReplicate";

/// The member a flow names the consumer groups it does not copy in, as the wire
/// spells it.
pub const CONSUMER_GROUPS_TO_EXCLUDE_MEMBER: &str = "consumerGroupsToExclude";
