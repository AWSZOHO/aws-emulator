Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: a7f5cbb7f3843e3b71d66882da19e4b44fbf415f

# The two shared tag rules are judged in opposite order by the tag-on-create paths and by TagResource/UntagResource, so one request earns two different refusal classes

_Filed: 2026-12-13T13:05:43Z_
_Operation: CreateChannelGroup | Class: error-response_

> _Note: this issue was identified against the code base at commit `a7f5cbb7f3843e3b71d66882da19e4b44fbf415f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has exactly two caller-facing tag rules — `crate::state::reserved_tag_key_rejection` (the `aws:` namespace, answered with the `MEMBER_INVALID` discriminator) and the tag bounds (`tag_bounds_rejection` / `submitted_tag_bounds_rejection` / `tag_key_bounds_rejection`, answered with NO `ValidationExceptionType` at all). Each handler comment claims to hold the submitted tag map to the SAME rules as its siblings. But the four tag-on-create paths run the BOUNDS check first and the reserved-namespace check second, while `TagResource` and `UntagResource` run the reserved-namespace check first and the bounds second.

So a single request that breaks BOTH rules at once — e.g. `{"aws:owner": "<257 characters>"}` — is refused with the bounds message and an ABSENT `ValidationExceptionType` when it arrives at `CreateChannelGroup`/`CreateChannel`/`CreateOriginEndpoint`/`CreateHarvestJob`, and with the reserved-namespace message and `ValidationExceptionType: MEMBER_INVALID` when the identical tag map arrives at `TagResource`. Both refusals are 400 `ValidationException`, but the discriminator a client branches on differs by which operation the same malformed tag map was sent to, which is exactly what the crate's own refusal-precedence suite says must not happen.

The crate's refusal-precedence suite varies only ONE fault per row (`Fault::ALL` — reserved key, map past the ceiling, over-long key, over-long value), so nothing pins the relative order of the two rules and the divergence is untested.

## Evidence

Creates judge the BOUNDS first, the reserved namespace second — all four, identically:

- `src/ops/create_channel_group.rs:225` `if let Some(rejection) = crate::state::tag_bounds_rejection("tags", &tags) {` … then `:232` `if let Some(rejection) =\n            crate::state::reserved_tag_key_rejection("tags", tags.keys().map(String::as_str))`
- `src/ops/create_channel.rs:386` `if let Some(rejection) = crate::state::tag_bounds_rejection("tags", &tags) {` … `:393` `crate::state::reserved_tag_key_rejection("tags", …)`
- `src/ops/create_origin_endpoint.rs:452` `tag_bounds_rejection("Tags", &tags)` … `:459` `reserved_tag_key_rejection("Tags", …)`
- `src/ops/create_harvest_job.rs:307` `tag_bounds_rejection("Tags", &tags)` … `:314` `reserved_tag_key_rejection("Tags", …)`

The tagging operations judge them in the OPPOSITE order:

- `src/ops/tag_resource.rs:205-209` `if let Some(rejection) =\n            crate::state::reserved_tag_key_rejection("tags", input.tags.keys().map(String::as_str))\n        {\n            return Err(TagResourceErrorModeled::ValidationException(rejection).into());` … only then `:216` `if let Some(rejection) = crate::state::submitted_tag_bounds_rejection("tags", &input.tags) {`
- `src/ops/untag_resource.rs:191` `crate::state::reserved_tag_key_rejection(\n            "tagKeys", …)` … then `:204` `crate::state::tag_key_bounds_rejection(\n            "tagKeys", …)`

The two classes are observably different, not just differently worded:

- `src/state.rs:679-685` (reserved) — `validation_failed(\n            member_path,\n            &reserved_tag_key_requirement(),\n            "MEMBER_INVALID",\n        )`
- `src/state.rs:540-549` (bounds, over-long key) — `(characters > MAX_TAG_KEY_CHARS).then(|| ValidationException { … validation_exception_type: None, })`, and `src/state.rs:474-476` states "`ValidationExceptionType` enumerates no tag-quota member …, so the discriminator is left unset".

The crate's own stated precedence rule, from `tests/all/request_refusal_precedence.rs:6-11`: "RULE: a refusal decided from the REQUEST alone … is decided BEFORE the store is consulted, so a request that is BOTH malformed and addresses a name that does not resolve is answered with that operation's `ValidationException` (400) rather than with its not-found class (404), and every operation of the service reports one malformed request as one error class."

That suite's own fault table varies one fault at a time (`tests/all/request_refusal_precedence.rs:15-21`: "the FAULT ([`Fault::ALL`]) varies which request-level rule is broken … a tag key in the namespace AWS reserves, a tag map past the per-resource ceiling, an over-long tag key and an over-long tag value"), so no existing test covers a request that breaks both rules together.

## Steps to Reproduce

1. Create a channel group `g` in us-west-2.
2. Call `TagResource` on `arn:aws:mediapackagev2:us-west-2:<account>:channelGroup/g` with `{"tags": {"aws:owner": "<a 257-character value>"}}` and record the 400 body: it carries the reserved-namespace message and `"ValidationExceptionType": "MEMBER_INVALID"` (src/ops/tag_resource.rs:205 runs first).
3. Call `CreateChannelGroup` with `ChannelGroupName: g2` and the identical tag map `{"tags": {"aws:owner": "<the same 257-character value>"}}` and record the 400 body: it carries the tag-value bound message and NO `ValidationExceptionType` member (src/ops/create_channel_group.rs:225 runs first, and src/state.rs:548 leaves the discriminator unset).
4. Compare: the same malformed tag map is reported as two different error classes depending on which operation it reached.
