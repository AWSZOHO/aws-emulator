// SPDX-License-Identifier: CC0-1.0

//! The bound a lifecycle policy's `tagPatternList` entry is held to, and the refusal of an
//! entry past it.
//!
//! A tag pattern selects images by a tag with wildcards in it, and ECR publishes a maximum
//! number of wildcards one pattern may carry ("There is a maximum of four wildcards (*)
//! per string", the Amazon ECR lifecycle policy's `tagPatternList`). The rule belongs to
//! ONE entry of the list, so it is checked per entry, after the document is through the
//! policy schema and with the format's other rules across a rule's members
//! (`super::parse_lifecycle_policy`) — a policy breaking it is refused and nothing of it is
//! stored.

use super::*;

/// How many wildcards one `tagPatternList` entry may carry.
pub const MAX_TAG_PATTERN_WILDCARDS: usize = 4;

/// The wildcard a tag pattern matches a run of characters with — the only metacharacter the
/// pattern language has, and therefore the one the bound counts.
pub const TAG_PATTERN_WILDCARD: char = '*';

/// The validation failure ECR states for a `tagPatternList` entry carrying more wildcards
/// than a pattern may: the clause after
/// [`LIFECYCLE_POLICY_VALIDATION_CONSTRAINT_PREFIX`] names the rule that was broken and
/// the limit it states, and nothing of the document — neither the pattern that broke it nor
/// how many wildcards it carried — so one phrase covers every such policy. The number in it
/// is [`MAX_TAG_PATTERN_WILDCARDS`], the bound the rule is enforced against, so the
/// sentence and the rule cannot drift apart.
pub fn tag_pattern_wildcards_detail() -> String {
    format!(
        "Invalid tag pattern provided. Total number of {TAG_PATTERN_WILDCARD} must not \
         exceed {MAX_TAG_PATTERN_WILDCARDS}"
    )
}

/// Refuse a rule whose `tagPatternList` carries an entry with more wildcards than a tag
/// pattern may.
///
/// Every entry of the list is held to the bound, so a list is admitted only when all of its
/// patterns are inside it; the refusal states the rule and the limit rather than the entry
/// that broke it ([`tag_pattern_wildcards_detail`]), so which entry it was does not change
/// the answer.
pub(super) fn tag_patterns_within_the_wildcard_limit(rule: &LifecycleRule) -> Result<(), Fault> {
    let over_the_limit = rule.tag_patterns.iter().any(|pattern| {
        pattern.chars().filter(|c| *c == TAG_PATTERN_WILDCARD).count() > MAX_TAG_PATTERN_WILDCARDS
    });
    if over_the_limit {
        return Err(lifecycle_invalid(tag_pattern_wildcards_detail()));
    }
    Ok(())
}
