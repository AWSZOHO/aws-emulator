Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: ce267a6245f8f09104169a5a60c9d4508582589b

# Fold the two copies of "a Document object's members are read in KEY ORDER" into one helper

_Filed: 2026-12-16T02:51:55Z_
_Operation: SearchDiscoverableRegistryRecords | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ce267a6245f8f09104169a5a60c9d4508582589b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a `Document` object is an unordered map, so this service reads its members in key order" is implemented twice in this crate, in two modules, each with its own copy of the sort. One copy orders the members of a `filters` expression while the request's metadata filter is validated and evaluated (`in_key_order` in the handler); the other orders the members of the same `filters` document while the search's pagination fingerprint is canonicalised (`canonical_document` in `state/search_page.rs`). Both copies state the identical justification in their doc comments and both are applied to the SAME request member, but each sorts independently, so they can drift: if either one's ordering changes (a case-insensitive comparison, a different collation, dropping `sort_unstable` for insertion order) the two stop agreeing about what "the members of this filter expression, in order" means — the term a malformed expression is refused by and the canonical text a resuming token is matched against would then be computed from two different orders of the same document, with nothing in the crate forcing them back together. Reading both through one helper removes the second copy; every response and every existing test stays byte-identical, because the helper would produce exactly the same order both call sites produce today.

## Evidence

Copy 1 — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:757-770:

    /// The members of one `Document` object in KEY ORDER, because the object is an unordered
    /// map whose own iteration order says nothing — so what this service reads out of one, and
    /// how it answers for it, is the same for every container holding the same members.
    fn in_key_order(entries: &HashMap<String, Document>) -> Vec<(&str, &Document)> {
        let mut members: Vec<(&str, &Document)> = entries
            .iter()
            .map(|(key, value)| (key.as_str(), value))
            .collect();
        members.sort_unstable_by_key(|(key, _)| *key);
        members
    }

Copy 2 — services/service-com-amazonaws-agentregistry-agentregistry/src/state/search_page.rs:217-220 and 256-267:

    /// A filter expression's canonical text: an object's members in KEY ORDER, because a
    /// `Document` object is an unordered map — so one filter expression has one text whatever
    /// order a request wrote its members in, and a resuming request that repeats its filter is
    /// recognised however its JSON was serialized.
    ...
            Step::Value(Document::Object(members)) => {
                let mut keys: Vec<&String> = members.keys().collect();
                keys.sort_unstable();

Both are reached from the one handler for the one input member: `validate_filter(filters)` / `matches_metadata_filter(...)` go through copy 1 (search_discoverable_registry_records.rs:905 `for (key, value) in in_key_order(entries)` and :995 `for (operator, operand) in in_key_order(operators)`), while `SearchFingerprint::of(&input.search_query, &input.registry_ids, filter_expression(input.filters.as_ref()), search_type.as_str())` (search_discoverable_registry_records.rs:230-235) goes through copy 2.

Test coverage that pins the behaviour both copies produce, and that must stay unchanged: services/service-com-amazonaws-agentregistry-agentregistry/tests/all/discovery_read_path.rs:1705 `a_malformed_filter_expression_is_refused_by_its_first_term_in_key_order` (copy 1), :2831 `a_search_token_resumes_only_the_search_it_was_issued_for` and :3312 `a_metadata_filter_container_carries_between_one_operand_and_the_stated_breadth` (copy 2 / copy 1).

## Steps to Reproduce

1. Open services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs and read `in_key_order` at lines 757-770: it sorts a `Document` object's members by key, with the doc comment 'The members of one `Document` object in KEY ORDER, because the object is an unordered map'.
2. Open services/service-com-amazonaws-agentregistry-agentregistry/src/state/search_page.rs and read `canonical_document` at lines 227-269: its `Document::Object` arm at 256-258 collects and sorts the same members' keys itself, with the doc comment at 217-220 giving the same justification ('an object's members in KEY ORDER, because a `Document` object is an unordered map').
3. Observe both are applied to the same request member — `SearchDiscoverableRegistryRecordsRequest$filters` — one while validating/evaluating it (handler lines 219-221, 905, 995) and one while fingerprinting it (handler lines 230-235).
4. Change the ordering in only one of the two copies (for example sort case-insensitively) and note nothing in the crate detects that the other copy now orders the same document differently.
