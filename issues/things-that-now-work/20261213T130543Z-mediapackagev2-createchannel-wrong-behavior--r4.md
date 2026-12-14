Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: a7f5cbb7f3843e3b71d66882da19e4b44fbf415f

# A channel's ETag digest omits MultiviewConfiguration, although the store's own rule says the tag is a function of the channel's content

_Filed: 2026-12-13T13:05:43Z_
_Operation: CreateChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a7f5cbb7f3843e3b71d66882da19e4b44fbf415f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Channel::recompute_etag` is documented as the single derivation of a channel's entity tag "from its own content", and the state module states the rule for the whole service: "A resource's `ETag` is a function of its content and of the commit count the store holds it at". The digest it builds lists the ARN, the description, the input type, the output locking mode, the applied input-switch/output-header state, the version and the tags — but NOT `multiview_configuration`, even though that member is part of a channel's content: it is persisted on the record, reported by `CreateChannel`, `GetChannel`, `UpdateChannel` and `ListChannels`, and is one of the three members `UpdateChannel` is allowed to write.

The omission is doubly inconsistent inside the one function: the comment immediately below the omitted member explains that the switching and CMSD-header state IS folded in precisely because "a channel that differs only in it has a different ETag", and the sibling `origin_endpoint_etag` is documented as "a digest over everything the endpoint is made of" and does fold every mutable endpoint member in. Three of the four members `UpdateChannel` writes reach the digest; the fourth does not.

What masks it today is only the commit count: `commit_if_changed` detects a multiview change through the `Debug`-based `configuration_fingerprint`, so the version bump alone rotates the tag. The content half of the stated rule is nevertheless not implemented, which is a trap for any later change to how the version participates (for example a write that is committed without bumping the version, or a tag re-derivation outside `commit`).

## Evidence

The rule the crate states for every resource — `src/state.rs:14-16`:
"A resource's `ETag` is a
 function of its content and of the commit count the store holds it at (see
 [`ChannelGroup::version`]), so a write that changed the resource rotates it."

The channel's derivation, which omits `multiview_configuration` — `src/state.rs:1299-1330`:
```
    /// Recompute this channel's entity tag from its own content. See
    /// [`ChannelGroup::recompute_etag`].
    pub fn recompute_etag(&mut self) {
        self.etag = etag(&[
            self.arn.clone(),
            self.description.clone().unwrap_or_default(),
            self.input_type.clone(),
            self.output_locking_mode.clone().unwrap_or_default(),
            // The APPLIED switching and CMSD-header state is part of the channel's
            // content, so a channel that differs only in it has a different ETag. …
            format!(…),
            self.version.to_string(),
            tag_fingerprint(&self.tags),
        ]);
    }
```
`multiview_configuration` is a stored channel member — `src/state.rs:1259` `pub multiview_configuration: Option<MultiviewConfiguration>,` — and a member `UpdateChannel` writes — `src/ops/update_channel.rs:429-431`:
```
        if let Some(requested) = input.multiview_configuration {
            channel.multiview_configuration = Some(requested);
        }
```
The sibling endpoint derivation folds in every mutable member it has, and says so — `src/state.rs:4378-4380`: "The ETag of an origin endpoint: a digest over everything the endpoint is made of, so an update that changes any of it rotates the tag and one that changes none keeps it" — and `src/state.rs:4422-4426` indeed renders `force_endpoint_error_configuration`, `uri_separator` and `stream_name_output_mode` into it.

The handler that first calls the channel derivation is `CreateChannel` — `src/ops/create_channel.rs:545-546`:
```
        // One derivation of the ETag, shared with every update path.
        channel.recompute_etag();
```
Test coverage of the surrounding behaviour: `tests/all/entity_tag_encoding.rs`, `tests/all/refusal_text_and_entity_tags.rs`, `tests/all/no_op_write_commits_nothing.rs` and `tests/all/channel_update.rs` pin the tag's encoding and that an unchanged write keeps it; none asserts what the channel digest is a function of.

## Steps to Reproduce

1. Read `src/state.rs:1301-1330` and list the fields passed to `etag(...)`.
2. Read `src/state.rs:1259` and `src/ops/update_channel.rs:429-431`: `multiview_configuration` is a persisted channel member that `UpdateChannel` writes.
3. Observe that it appears in neither list, while the comment at `src/state.rs:1307-1310` and the module rule at `src/state.rs:14-16` both say a channel's ETag is a function of its content.
4. Compare with `src/state.rs:4384-4432`, where the origin-endpoint derivation folds in every mutable endpoint member.
