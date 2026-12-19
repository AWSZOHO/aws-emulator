// SPDX-License-Identifier: CC0-1.0

//! The FORM a `ShardId` is written in, and which sentence the push reader refuses an unknown
//! one with.
//!
//! Every shard this service lays down carries an id of ONE form: the literal
//! [`SHARD_ID_PREFIX`] and the shard's index written in [`SHARD_ID_INDEX_DIGITS`] decimal
//! digits ([`super::shard_id`] is what mints it). The model's `ShardId` admits far more than
//! that (`smithy_query(query="shape", shape="com.amazonaws.kinesis#ShardId")` -> `@length
//! 1..128`, pattern `^[a-zA-Z0-9_.-]+$`), so a request may name a shard id no shard map of
//! this service could ever have held.
//!
//! The push reader (`SubscribeToShard`) words its unknown-shard refusal by exactly that
//! distinction, which is the contract recorded for it: a shard id written in the minted form
//! that the resolved stream's map does not carry IS a shard id — it names a shard of the
//! account that this stream does not hold — so the refusal is stated at the subject, `Shard
//! <shardId> in stream <streamName> under account <accountId> does not exist`
//! ([`super::shard_not_found_message`]); a shard id written in no such form names no shard
//! this service could have minted at all, and the refusal is stated as the search of the
//! resolved map that came up empty, `Could not find shard <shardId> in stream <streamName>
//! under account <accountId>.` ([`super::could_not_find_shard_message`]).
//!
//! The pull reader (`GetShardIterator`) words its own search with the search sentence whatever
//! form the shard id takes, so the choice belongs to the push reader and lives HERE, beside the
//! form it is made on, rather than inside either sentence — and both sentences stay one
//! statement each, reachable by every operation that words that condition.

use super::{could_not_find_shard_message, shard_not_found_message};

/// The literal every shard id this service mints begins with.
pub const SHARD_ID_PREFIX: &str = "shardId-";

/// How many decimal digits the shard's index is written in after that prefix.
pub const SHARD_ID_INDEX_DIGITS: usize = 12;

/// Whether `shard_id` is written in the form this service mints a shard id in — the prefix
/// followed by exactly [`SHARD_ID_INDEX_DIGITS`] decimal digits, and nothing else.
///
/// Asked of the id a REQUEST carried, so it answers whether that id could name a shard of any
/// stream of this account at all, independently of which stream was addressed: an id of some
/// other shape (a bare word, punctuation the pattern admits, a padding of another width, a
/// prefix in another case) names no shard this service ever laid down.
pub fn names_a_minted_shard_id(shard_id: &str) -> bool {
    shard_id.strip_prefix(SHARD_ID_PREFIX).is_some_and(|index| {
        index.len() == SHARD_ID_INDEX_DIGITS && index.bytes().all(|digit| digit.is_ascii_digit())
    })
}

/// How the PUSH reader (`SubscribeToShard`) states that the stream its `ConsumerARN` resolved
/// holds no shard under the `ShardId` the request named.
///
/// One sentence per input class, by the form of the id asked for
/// ([`names_a_minted_shard_id`]): an id of the minted form is stated at the shard
/// ([`super::shard_not_found_message`]), and an id of no such form is stated as the search of
/// the resolved stream's shard map that came up empty
/// ([`super::could_not_find_shard_message`]). Either sentence is filled from the request and
/// from this emulator's own state: the shard id the request carried verbatim, the NAME of the
/// stream the `ConsumerARN` resolved — the consumer's own stream, never the stream whose map
/// happens to carry such a shard — and the account the caller speaks for.
pub fn push_reader_shard_not_found_message(shard_id: &str, stream_name: &str) -> String {
    if names_a_minted_shard_id(shard_id) {
        shard_not_found_message(shard_id, stream_name)
    } else {
        could_not_find_shard_message(shard_id, stream_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::shard_id;

    /// RULE: the minted form is the prefix and exactly twelve decimal digits. The rows span
    /// what the rule generalises over — the width of the padding, what the digits are, what
    /// else the model's pattern admits in their place, and the case of the prefix.
    #[test]
    fn the_minted_form_is_the_prefix_and_twelve_digits() {
        // (case, the shard id, whether it is written in the minted form).
        let rows: Vec<(&str, String, bool)> = vec![
            ("the first shard of a map", shard_id(0), true),
            ("a shard far into a map", shard_id(4321), true),
            (
                "the widest index the minter can write",
                shard_id(u32::MAX),
                true,
            ),
            (
                "twelve digits written out",
                "shardId-000000000001".to_string(),
                true,
            ),
            (
                "eleven digits, one short of the padding",
                "shardId-00000000001".to_string(),
                false,
            ),
            (
                "thirteen digits, one past the padding",
                "shardId-0000000000001".to_string(),
                false,
            ),
            ("no index at all", SHARD_ID_PREFIX.to_string(), false),
            (
                "an index that is not written in digits",
                "shardId-00000000000a".to_string(),
                false,
            ),
            (
                "the prefix in another case",
                "ShardId-000000000001".to_string(),
                false,
            ),
            ("a bare word", "shard-9".to_string(), false),
            (
                "only the punctuation the pattern admits",
                "_.-".to_string(),
                false,
            ),
            (
                "the longest id the model admits",
                "s".repeat(128),
                false,
            ),
            (
                "the minted form with something after it",
                "shardId-000000000001-x".to_string(),
                false,
            ),
        ];

        for (case, shard, minted) in rows {
            let actual = names_a_minted_shard_id(&shard);
            assert_eq!(
                actual, minted,
                "case {case:?}: expected names_a_minted_shard_id({shard:?}) to be {minted}, \
                 got {actual}"
            );
        }
    }

    /// RULE: the push reader's unknown-shard sentence is chosen by that form — the subject-first
    /// sentence for a minted id, the search sentence for anything else — and each one carries
    /// the shard id and the stream name it was given.
    #[test]
    fn the_push_reader_words_each_input_class_with_its_own_sentence() {
        let stream = "shard-id-form-probe";
        for shard in [shard_id(0), shard_id(99)] {
            let said = push_reader_shard_not_found_message(&shard, stream);
            assert_eq!(
                said,
                shard_not_found_message(&shard, stream),
                "case {shard:?}: a minted shard id is stated at the shard, got {said:?}"
            );
            assert!(
                !said.ends_with('.'),
                "case {shard:?}: that sentence carries no terminating period, got {said:?}"
            );
        }

        for shard in ["shard-9", "_.-", &"s".repeat(128)] {
            let said = push_reader_shard_not_found_message(shard, stream);
            assert_eq!(
                said,
                could_not_find_shard_message(shard, stream),
                "case {shard:?}: an id of no minted form is stated as the search that came up \
                 empty, got {said:?}"
            );
            assert!(
                said.contains(shard) && said.contains(stream),
                "case {shard:?}: the sentence states the shard asked for and the stream it was \
                 searched in, got {said:?}"
            );
        }
    }
}
