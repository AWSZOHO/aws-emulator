// SPDX-License-Identifier: CC0-1.0

//! The lifecycle policy DOCUMENT: reading one, and evaluating it against a repository's
//! images.
//!
//! The format is ECR's own, so the document is read here rather than with a crates.io
//! parser: `serde_json` supplies the JSON, and what this module adds is the meaning of
//! `rules` — the schema each rule is checked against, the constraints the format states
//! across a rule's members and across a whole policy, and the priority order in which the
//! rules are then applied to the images a repository holds. `PutLifecyclePolicy` and
//! `StartLifecyclePolicyPreview` both read a document through [`parse_lifecycle_policy`],
//! and the preview's stored evaluation comes from [`evaluate_lifecycle_policy`].

use super::*;

/// One rule of a lifecycle policy document, checked against the lifecycle policy SCHEMA.
///
/// The schema states a rule in two parts, and which part a value belongs to is what
/// decides how its refusal is worded:
///
/// * the members every alternative form of a rule SHARES — `rulePriority`, and a
///   `selection`'s `tagStatus`, `countType`, `countNumber` — are checked against the
///   schema common to the alternatives, which states the constraint that failed
///   ([`missing_required`], [`below_minimum`], [`not_in_enum`]);
/// * the rule's FORM is then chosen among the alternatives
///   ([`rule_alternatives`]), and a rule in none of them is refused with the choice's own
///   outcome ([`outside_every_rule_alternative`]) — so the value it gave for a member the
///   choice is made on is not stated back to the caller.
///
/// A policy document writes `tagStatus`, `countType` and `action.type` in lower camel
/// case; the modelled enums are what they mean, so each is matched case-insensitively and
/// stored in the modelled spelling.
pub(super) fn parse_lifecycle_rule(rule: &serde_json::Value) -> Result<LifecycleRule, Fault> {
    if !rule.is_object() {
        return Err(lifecycle_unmappable());
    }

    // --- the members the alternatives share ---
    let priority_number = lifecycle_required(lifecycle_i64(rule, "rulePriority")?, "rulePriority")?;
    let priority = match i32::try_from(priority_number) {
        // "rulePriority … The priority must be a positive value".
        Ok(priority) if priority >= 1 => priority,
        Ok(priority) => return Err(lifecycle_invalid(below_minimum(1, i64::from(priority)))),
        // Outside the range the shape's integer member holds at all, so the document
        // does not map onto it.
        Err(_) => return Err(lifecycle_unmappable()),
    };

    let selection = lifecycle_required(lifecycle_object(rule, "selection")?, "selection")?;
    let tag_status_text = lifecycle_required(lifecycle_str(selection, "tagStatus")?, "tagStatus")?;
    let tag_status = TAG_STATUS_VALUES
        .iter()
        .find(|value| value.eq_ignore_ascii_case(tag_status_text))
        .ok_or_else(|| {
            lifecycle_invalid(not_in_enum(
                tag_status_text,
                &document_spellings(TAG_STATUS_VALUES),
            ))
        })?;

    let string_list = |member: &str| -> Result<Vec<String>, Fault> {
        match lifecycle_array(selection, member)? {
            None => Ok(Vec::new()),
            Some(entries) => entries
                .iter()
                .map(|entry| {
                    entry
                        .as_str()
                        .map(ToString::to_string)
                        .ok_or_else(lifecycle_unmappable)
                })
                .collect(),
        }
    };
    let tag_prefixes = string_list("tagPrefixList")?;
    let tag_patterns = string_list("tagPatternList")?;

    let count_type_text = lifecycle_required(lifecycle_str(selection, "countType")?, "countType")?;
    let count_number = lifecycle_required(lifecycle_i64(selection, "countNumber")?, "countNumber")?;
    // The format's own minimum: an `imageCountMoreThan` keeps at least one image, and a
    // `sinceImagePushed` counts at least one day.
    if count_number < 1 {
        return Err(lifecycle_invalid(below_minimum(1, count_number)));
    }
    let count_unit = lifecycle_str(selection, "countUnit")?;

    let action = lifecycle_required(lifecycle_object(rule, "action")?, "action")?;
    let action_text = lifecycle_required(lifecycle_str(action, "type")?, "type")?;
    let target_text = lifecycle_str(action, "targetStorageClass")?;

    // --- the choice among the rule's alternative forms ---
    let count_type = LIFECYCLE_COUNT_TYPES
        .iter()
        .find(|value| value.eq_ignore_ascii_case(count_type_text))
        .ok_or_else(outside_every_rule_alternative)?;
    // Each count type fixes whether the rule carries a `countUnit`, and an age count
    // counts in the one unit the format defines for it.
    let count = if *count_type == IMAGE_COUNT_MORE_THAN_COUNT_TYPE {
        if count_unit.is_some() {
            return Err(outside_every_rule_alternative());
        }
        LifecycleCount::ImageCountMoreThan {
            keep: usize::try_from(count_number).unwrap_or(usize::MAX),
        }
    } else {
        let unit = count_unit.ok_or_else(outside_every_rule_alternative)?;
        if !unit.eq_ignore_ascii_case(COUNT_UNIT_DAYS) {
            return Err(outside_every_rule_alternative());
        }
        LifecycleCount::SinceImagePushed {
            days: u64::try_from(count_number).unwrap_or(u64::MAX),
        }
    };

    let action_type: &str = IMAGE_ACTION_TYPE_VALUES
        .iter()
        .find(|value| value.eq_ignore_ascii_case(action_text))
        .ok_or_else(outside_every_rule_alternative)?;
    // And each action type fixes whether the rule carries a target storage class.
    let target_storage_class = match (action_type, target_text) {
        (TRANSITION_ACTION_TYPE, Some(target)) => Some(
            LIFECYCLE_POLICY_TARGET_STORAGE_CLASS_VALUES
                .iter()
                .find(|value| value.eq_ignore_ascii_case(target))
                .ok_or_else(outside_every_rule_alternative)?
                .to_string(),
        ),
        (TRANSITION_ACTION_TYPE, None) | (_, Some(_)) => {
            return Err(outside_every_rule_alternative())
        }
        (_, None) => None,
    };

    Ok(LifecycleRule {
        priority,
        tag_status: (*tag_status).to_string(),
        tag_prefixes,
        tag_patterns,
        count,
        action_type: action_type.to_string(),
        target_storage_class,
    })
}

/// The format's rule ACROSS one rule's members about its tag filters: a rule selecting
/// TAGGED images names exactly one of the two tag lists, and a rule selecting anything
/// else names neither.
///
/// Checked once `rule` is through the schema and worded by ECR itself, so the sentence
/// names the `tagStatus` the rule asked for and carries no validator terminator.
pub(super) fn tag_filters_stated(rule: &LifecycleRule) -> Result<(), Fault> {
    let tag_status = &rule.tag_status;
    let tagged = tag_status == TAGGED_TAG_STATUS;
    let names_tags = !rule.tag_prefixes.is_empty() || !rule.tag_patterns.is_empty();
    if tagged && !names_tags {
        return Err(lifecycle_invalid(format!(
            "Must specify tagPrefixList or tagPatternList when tagStatus={tag_status}."
        )));
    }
    if !rule.tag_prefixes.is_empty() && !rule.tag_patterns.is_empty() {
        return Err(lifecycle_invalid(format!(
            "Must specify only one of tagPrefixList or tagPatternList when \
             tagStatus={tag_status}."
        )));
    }
    if !tagged && names_tags {
        return Err(lifecycle_invalid(format!(
            "Must not specify tagPrefixList or tagPatternList when tagStatus={tag_status}."
        )));
    }
    Ok(())
}

/// The rules a lifecycle policy document declares, in the order they are applied, or
/// [`Fault::InvalidParameter`] stating the constraint the document failed.
///
/// Every check below is a documented requirement of the policy format: a `rules` array;
/// a unique `rulePriority` of 1 or more per rule; a `selection` naming a `TagStatus`, a
/// count type and a `countNumber` of 1 or more (the format's own minimum — an
/// `imageCountMoreThan` keeps at least one image, and a `sinceImagePushed` counts at
/// least one day); exactly one of the two tag lists on a rule selecting tagged images,
/// and neither anywhere else; `countUnit` on `sinceImagePushed` and only there; and an
/// `action` naming an `ImageActionType`, with a target storage class on a transition and
/// only there.
///
/// Those checks run in the order the SERVICE makes them, which is what decides which
/// constraint a document breaking several of them is refused with: the document's own
/// schema first (each rule against the alternatives the schema chooses between, see
/// [`parse_lifecycle_rule`]), then the format's rules ACROSS one rule's members
/// ([`tag_filters_stated`]), then the rules across the whole policy — a unique rule
/// priority and the evaluation order of a catch-all rule.
///
/// A refusal is worded by [`lifecycle_unmappable`] when the document cannot be mapped
/// onto the policy shape at all, and by [`lifecycle_invalid`] when it maps but breaks
/// one of those constraints — so no refusal carries a position in this emulator's parse
/// of the document.
pub fn parse_lifecycle_policy(text: &str) -> Result<Vec<LifecycleRule>, Fault> {
    let document: serde_json::Value =
        serde_json::from_str(text).map_err(|_| lifecycle_unmappable())?;
    // The document maps onto the LifecyclePolicy shape, which is an object; anything
    // else cannot be mapped at all.
    if !document.is_object() {
        return Err(lifecycle_unmappable());
    }
    let rules = lifecycle_required(lifecycle_array(&document, "rules")?, "rules")?;
    if rules.is_empty() {
        return Err(lifecycle_invalid(array_too_short(1, rules.len())));
    }

    // The schema check, rule by rule.
    let mut parsed: Vec<LifecycleRule> = Vec::new();
    for rule in rules {
        parsed.push(parse_lifecycle_rule(rule)?);
    }

    // Then the format's own rules across one rule's members.
    for rule in &parsed {
        tag_filters_stated(rule)?;
        tag_patterns_within_the_wildcard_limit(rule)?;
    }

    // A rule priority is unique within a policy, so each one is recorded as it is read.
    // The constraint a policy breaking that rule is refused with is one of the closed set
    // of validation failures ECR publishes for the policy format
    // ([`DUPLICATE_RULE_PRIORITY_DETAIL`]): it states the rule that was broken and no
    // priority value, so every such policy is refused with the one phrase a client can
    // classify.
    let mut seen_priorities: BTreeSet<i32> = BTreeSet::new();
    for rule in &parsed {
        if !seen_priorities.insert(rule.priority) {
            return Err(lifecycle_invalid(
                DUPLICATE_RULE_PRIORITY_DETAIL.to_string(),
            ));
        }
    }

    // Rules are applied in ascending rule priority, whatever order the document lists
    // them in.
    parsed.sort_by_key(|rule| rule.priority);

    // "A lifecycle policy rule with a tagStatus value of any must have the highest value
    // for rulePriority and be evaluated last", so a catch-all rule is refused exactly
    // when another rule sorts after it. Checked once the rules are in applied order: the
    // last one is the one with the highest priority. The constraint ECR states for it is
    // one of the closed set of validation failures it publishes for the policy format
    // ([`CATCH_ALL_RULE_PRIORITY_DETAIL`]): entirely fixed text, carrying neither of the
    // two priorities that are in the wrong order.
    if let Some(last) = parsed.last() {
        if parsed
            .iter()
            .any(|rule| rule.tag_status == ANY_TAG_STATUS && rule.priority < last.priority)
        {
            return Err(lifecycle_invalid(CATCH_ALL_RULE_PRIORITY_DETAIL.to_string()));
        }
    }

    Ok(parsed)
}

/// The images `rules` acts on, evaluated against `images` as they stand at `now` and
/// keyed by digest.
///
/// Rules are applied in ascending `rulePriority`, and an image whose tags meet a rule's
/// TAGGING requirements is shielded from every rule of lower priority — it cannot be acted
/// on by one, whether or not the rule that matched it acted on it itself. So every
/// previewed image carries exactly one `appliedRulePriority`, and a policy's two rules can
/// select overlapping tag sets without the lower one reaching the images the higher one
/// speaks for.
///
/// A lower-priority rule still EVALUATES the images a higher-priority rule shields: they
/// count towards its own `countType`, so an `imageCountMoreThan` keeps the newest images
/// its own selection matched, shielded or not, and simply acts on none of the shielded
/// ones.
pub fn evaluate_lifecycle_policy(
    rules: &[LifecycleRule],
    images: &BTreeMap<String, ImageRecord>,
    now: SystemTime,
) -> BTreeMap<String, PreviewedImage> {
    let mut acted: BTreeMap<String, PreviewedImage> = BTreeMap::new();
    // The digests every rule read so far matched, which is what shields them from the
    // rules below: a superset of the images those rules acted on.
    let mut shielded: BTreeSet<String> = BTreeSet::new();
    for rule in rules {
        let selected: Vec<&ImageRecord> = images
            .values()
            .filter(|image| rule.selects(image))
            .collect();
        let claimed: Vec<&ImageRecord> = match rule.count {
            LifecycleCount::SinceImagePushed { days } => {
                let age = Duration::from_secs(days.saturating_mul(SECONDS_PER_DAY));
                selected
                    .iter()
                    .copied()
                    .filter(|image| {
                        now.duration_since(image.pushed_at).unwrap_or_default() > age
                    })
                    .collect()
            }
            LifecycleCount::ImageCountMoreThan { keep } => {
                // The newest `keep` images the selection matched stay; everything older
                // is what the rule acts on. The digest breaks a tie between two images
                // pushed at the same instant, so the choice is deterministic.
                let mut ordered = selected.clone();
                ordered.sort_by(|left, right| {
                    right
                        .pushed_at
                        .cmp(&left.pushed_at)
                        .then_with(|| left.digest.cmp(&right.digest))
                });
                ordered.into_iter().skip(keep).collect()
            }
        };
        for image in claimed {
            if shielded.contains(&image.digest) {
                continue;
            }
            acted.insert(
                image.digest.clone(),
                PreviewedImage {
                    digest: image.digest.clone(),
                    tags: image.tags.clone(),
                    pushed_at: image.pushed_at,
                    applied_rule_priority: rule.priority,
                    action_type: rule.action_type.clone(),
                    target_storage_class: rule.target_storage_class.clone(),
                    storage_class: storage_class_of_status(&image.status).to_string(),
                },
            );
        }
        // Whatever this rule did with them, the images it matched are now spoken for.
        shielded.extend(selected.iter().map(|image| image.digest.clone()));
    }
    acted
}
