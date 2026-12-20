Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 2b758137ea3be32a79ec467e1854923b75596e42

# A merge past the TagMap entry maximum loses its precedence over a hand-applied @pattern clause, so which layer counted the bound IS readable off the answer

_Filed: 2026-12-20T09:26:51Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `2b758137ea3be32a79ec467e1854923b75596e42`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one precedence rule about refusals that involve a map past its modelled `TagMap` entry maximum, and states it so that it covers the bound `TagResource` counts ITSELF — but the code under that rule cannot hold it.

The stated rule has two halves:

1. `src/service/validation.rs:13-16` makes the schema layer's property-count finding outrank every per-member clause: a map past its modelled maximum "is a refusal of the request's SHAPE against the schema, stated as that layer's property-count finding and asked FIRST, because the members of a request whose shape that layer already refuses are never reported". `tests/all/refusal_wording/one_assembler_words_every_validation_exception.rs:15-22` pins that precedence specifically against a hand-applied `@pattern` — "such a request is answered with that finding, names no member and carries no `fieldList` — whichever applier found the violation beside the map's own".
2. `src/ops/tag_resource.rs:13-19` extends the same words to the count only the HANDLER can compute (the MERGED stored set): "a merge that would take it past that bound is refused in the words this service states the same modelled maximum in when the centralized walk counts the request's own map ... so which layer counted the bound cannot be read off the answer."

Put together, those claim that a request carrying BOTH a hand-applied `@pattern` violation and a map past the maximum is answered with the property-count finding (no member blamed), whether the map was counted by the walk or by this handler.

For the HANDLER-counted count that is impossible as the crate is wired. A `TagResource` request carrying a reserved tag key is refused by the boundary front (`src/service/validation.rs:232-235`, which registers `tag_resource::hand_applied_pattern_violations`) BEFORE the handler runs at all, and the handler's own second line of defence refuses it at `src/ops/tag_resource.rs:209-210` before it ever counts the merged set at `:240-245`. So a request carrying `aws:owner` plus enough fresh keys to push the stored set past the maximum is answered with the per-member `@pattern` envelope blaming `tags`, while the walk-counted equivalent (the same total count on the request's own map, with the same reserved key) is answered with the property-count finding blaming no member. Which layer counted the bound is therefore exactly what can be read off the answer — the opposite of the sentence in the handler's own module doc. The suite that owns the handler-counted bound avoids the combination by construction (`tests/all/refusal_wording/a_counted_entry_maximum_reads_like_a_walked_one.rs:62-65`: "The pairs the call submits — itself inside every constraint the shape declares, so nothing in front of the handler can refuse it"), so nothing pins the case either way.

Either the stated rule is narrowed to the map count the WALK applies (stating the carve-out, as `src/state/audit.rs` does for its own exception), or the handler-counted bound is given the precedence the rule promises it.

## Evidence

The precedence rule — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/service/validation.rs:13-16:
```
//! * a MAP carrying more entries than its modelled maximum is a refusal of the request's
//!   SHAPE against the schema, stated as that layer's property-count finding and asked
//!   FIRST, because the members of a request whose shape that layer already refuses are
//!   never reported;
```
The same rule stated against a hand-applied `@pattern` — tests/all/refusal_wording/one_assembler_words_every_validation_exception.rs:15-22:
```
//! The case that tells one assembler from two is a request carrying BOTH a tag map past its
//! modelled entry maximum and a violation of a `@pattern` this service applies by hand. The
//! schema layer's property-count finding is asked FIRST and is the whole message, so such a
//! request is answered with that finding, names no member and carries no `fieldList` —
//! whichever applier found the violation beside the map's own.
```
The claim extended to the count only the handler can compute — src/ops/tag_resource.rs:13-19:
```
//! ... The stored set is kept
//! inside the modelled `TagMap` bound, because `ListTagsForResource` reports it through
//! a member carrying that same bound: a merge that would take it past that bound is
//! refused in the words this service states the same modelled maximum in when the
//! centralized walk counts the request's own map
//! (`crate::state::refuse_map_over_its_entry_maximum`), so which layer counted the bound
//! cannot be read off the answer.
```
The code that contradicts it — src/ops/tag_resource.rs:209-245 (the hand-applied `@pattern` is refused first; the merged count is reached only afterwards):
```
        crate::state::refuse_pattern_violations(&hand_applied_pattern_violations(&input))
            .map_err(TagResourceErrorModeled::ValidationException)?;
...
        crate::state::refuse_map_over_its_entry_maximum(
            "tags",
            contact.tags.len() + fresh_keys,
            crate::state::MAX_TAGS_PER_CONTACT,
        )
        .map_err(TagResourceErrorModeled::ValidationException)?;
```
and the front that refuses the same `@pattern` before the handler can count anything — src/service/validation.rs:232-235:
```
    register::<crate::ops::tag_resource::TagResource<Eng>>(
        &mut front,
        Some(crate::ops::tag_resource::hand_applied_pattern_violations),
    );
```
Test coverage: tests/all/refusal_wording/a_counted_entry_maximum_reads_like_a_walked_one.rs pins the handler-counted bound only for requests with no other violation — :62-65 "The pairs the call submits — itself inside every constraint the shape declares, so nothing in front of the handler can refuse it" — and tests/all/refusal_wording/one_assembler_words_every_validation_exception.rs pins the precedence only for the WALK-counted map. Both suites must stay green.

## Steps to Reproduce

1. Create an email contact holding `crate::state::MAX_TAGS_PER_CONTACT` (200) tags, e.g. CreateEmailContact with a 200-entry `tags` map (the helper `create_tagged(&em, .., Some(&held(MAX_TAGS)))` in tests/all/refusal_wording/a_counted_entry_maximum_reads_like_a_walked_one.rs:147 does exactly this).
2. Call `POST /tags/{arn}` (TagResource) on it with a map the walk admits (<= 200 entries) that carries BOTH the reserved key `aws:owner` and one fresh key — so the merged set would hold 202 entries.
3. Observe the answer: 400 ValidationException worded as the per-member `@pattern` envelope blaming `tags` against `^(?!aws:).{1,128}$`; the merged count of 202 is never stated and no property-count finding is answered.
4. Call TagResource on a second, untagged contact with a 202-entry request map that also carries `aws:owner` — the walk counts this one, and the answer is the schema layer's property-count finding, blaming no member and carrying no `fieldList` (pinned by tests/all/refusal_wording/one_assembler_words_every_validation_exception.rs).
5. Read src/ops/tag_resource.rs:13-19 and src/service/validation.rs:13-16: both state that the map-count finding is asked FIRST "whichever applier found the violation beside the map's own" and that "which layer counted the bound cannot be read off the answer" — steps 3 and 4 answer two different refusals for the same pair of violations, so it can.
