Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 3a438114060751ae48d27f91df07ab2540c61370

# The taggable-resource ARN resolution is written twice in state.rs (tags_of and tags_of_mut), so the read and the write paths can drift apart

_Filed: 2026-12-16T12:59:50Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3a438114060751ae48d27f91df07ab2540c61370`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Which stored record an arbitrary `resourceArn` addresses is ONE rule of this service — a tagging request carries a bare `Arn` bound to no resource, so the handler has to try each taggable store in turn and match the stored ARN in full. That rule is implemented twice in `src/state.rs`: once in `tags_of` (the reader, used by `ListTagsForResource`) and once again, line for line, in `tags_of_mut` (the writer, used by `TagResource` and `UntagResource`). The two copies walk the same three stores in the same order (`applications`, then `event_integrations`, then `data_integrations`) and apply the same `record.arn == arn` test; only the borrow differs.

Because they are two copies, they can disagree: a fourth taggable record type, or any change to how an ARN is matched (a qualifier suffix, a region-insensitive compare), has to be made in both, and a missed copy silently splits the tag surface — `TagResource` would accept and store tags on a resource `ListTagsForResource` then answers 404 for, or the reverse. The crate already states that this is exactly what it wants to avoid: the module doc of `state.rs` says the shared helpers live there "so the operation files agree on one implementation of each instead of carrying a copy apiece that can drift apart", and the suite pins that agreement (`the_tag_set_tag_resource_wrote_is_what_every_reader_reports`).

Collapsing the two into one resolution (both accessors deriving from a single list of taggable stores) changes no response and no existing test: every call site resolves the same record from the same ARN.

## Evidence

The rule this duplication breaks — `src/state.rs:5-10`:

    //! Besides the state struct itself this module holds the few helpers the
    //! application, event-integration and data-integration handlers share — ARN
    //! construction, identifier resolution, the request's region, the not-found wording,
    //! the record-to-modelled-shape conversions and the list page size and cursor codec —
    //! so the operation files agree on one implementation of each instead of carrying a
    //! copy apiece that can drift apart.

Copy 1, the reader — `src/state.rs:1199-1214`:

    pub fn tags_of(&self, arn: &str) -> Option<&BTreeMap<String, String>> {
        if let Some(record) = self.applications.values().find(|record| record.arn == arn) {
            return Some(&record.tags);
        }
        if let Some(record) = self
            .event_integrations
            .values()
            .find(|record| record.arn == arn)
        {
            return Some(&record.tags);
        }
        self.data_integrations
            .values()
            .find(|record| record.arn == arn)
            .map(|record| &record.tags)
    }

Copy 2, the writer — `src/state.rs:1219-1238`, the same three stores in the same order with the same predicate:

    pub fn tags_of_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        if let Some(record) = self
            .applications
            .values_mut()
            .find(|record| record.arn == arn)
        {
            return Some(&mut record.tags);
        }
        if let Some(record) = self
            .event_integrations
            .values_mut()
            .find(|record| record.arn == arn)
        {
            return Some(&mut record.tags);
        }
        self.data_integrations
            .values_mut()
            .find(|record| record.arn == arn)
            .map(|record| &mut record.tags)
    }

The two call sides that must stay in step — `src/ops/tag_resource.rs:176` (`let stored = state.tags_of_mut(&input.resource_arn).ok_or_else(|| …)`), `src/ops/untag_resource.rs:173` (the same call) and `src/ops/list_tags_for_resource.rs:173` (`let Some(tags) = state.tags_of(&input.resource_arn) else { … }`).

Tests that cover both copies and must stay unchanged: `tests/all/resource_tags.rs:373 the_tag_set_tag_resource_wrote_is_what_every_reader_reports`, `:409 tagging_merges_keys_and_overwrites_the_value_of_a_key_already_carried`, `:479 untagging_removes_only_the_keys_it_names`, `:575 a_tag_set_belongs_to_one_resource_only`, `:596 an_arn_no_taggable_resource_carries_is_reported_as_not_found` (the negative case on BOTH the read and the write path) and `:980 tags_survive_a_read_and_a_delete_removes_them_with_the_resource`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:1199-1214 (tags_of) and :1219-1238 (tags_of_mut) side by side — the same three-store, full-ARN resolution, written twice.
2. Read src/state.rs:5-10 — the module doc states that the shared helpers live here so the operation files do not carry a copy apiece that can drift apart.
3. Observe that the write path (src/ops/tag_resource.rs:176, src/ops/untag_resource.rs:173) and the read path (src/ops/list_tags_for_resource.rs:173) depend on the two copies agreeing, which tests/all/resource_tags.rs:373 asserts.
4. Note that adding a fourth taggable record type, or changing the ARN match, requires editing both copies; editing only one splits the tag surface between TagResource/UntagResource and ListTagsForResource.
