Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 578e0a7c63165f18049ec893efac18e30ea52674

# The affectedAccountId cursor-scope contribution is written out twice, although the crate gives every shared filter one home for both halves

_Filed: 2026-12-12T23:27:29Z_
_Operation: ListOrganizationRecommendationResources | Class: maintainability_

> _Note: this issue was identified against the code base at commit `578e0a7c63165f18049ec893efac18e30ea52674`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's rule for a filter that two reads share is that ONE place owns BOTH halves of it: the row predicate (`keeps`) and the cursor-scope contribution (`scope`). `ResourceFilters` and `ClassificationFilters` follow it, and `RecommendationFilters::scope` splices the classification pairs in from their owner rather than respelling them.

`affectedAccountId` — modelled identically on `ListOrganizationRecommendationAccounts` and `ListOrganizationRecommendationResources` — has only its predicate half shared: `crate::state::affected_account_keeps` is documented as "The ONE test both organization-level lists make for that member". Its SCOPE half has no home: the (name, value) pair that puts the filter into a cursor's scope is spelled out inline in each of the two handlers, under a literal `"affectedAccountId"` key, in two different ways (an inline one-element slice in one handler, a `push` onto the sibling struct's pairs in the other).

Both copies must stay byte-identical in the key they use, or a cursor stops identifying a read uniquely in the way `list_scope` is documented to guarantee: renaming the scope key, or adding a second organization-only filter, has to be done in two places and can silently drift in one of them — and a drift changes which `nextToken` values each read accepts and refuses.

The fix is the one the crate already applied to `ClassificationFilters` (see the fixed issue `20261204T235234Z-trustedadvisor-listchecks-maintainability--r2`): give the organization-only `affectedAccountId` filter one owner that states both its `keeps` (today `affected_account_keeps`) and its scope pair, and call that from both handlers in the position each already puts the pair in. The key name, the pair's value and its position in each read's scope stay exactly as they are, so every scope string, every issued token, every refusal and every response body is byte-identical and no existing test changes.

## Evidence

Copy 1 — the accounts list spells the pair itself, `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendation_accounts.rs:227-230`:
```
        let scope = crate::state::list_scope(
            &format!("organizationRecommendationAccounts/{identifier}"),
            &[("affectedAccountId", input.affected_account_id.as_deref())],
        );
```

Copy 2 — the resources list spells the same pair again, `src/ops/list_organization_recommendation_resources.rs:207-212`:
```
        let mut scope_filters = filters.scope();
        scope_filters.push(("affectedAccountId", input.affected_account_id.as_deref()));
        let scope = crate::state::list_scope(
            &format!("organizationRecommendationResources/{identifier}"),
            &scope_filters,
        );
```

The crate's own rule for a shared filter set, stated on the struct the second handler reaches for its other three filters, `src/state.rs:1199-1204`:
```
/// The three are modelled identically on the two operations and select over the
/// resource's own stored members, so the predicate is stated once — by
/// [`Self::keeps`] — and the cursor scope the filters contribute once, by
/// [`Self::scope`]. `ListOrganizationRecommendationResources` layers its extra
/// `affectedAccountId` test on top of this one; it has no account-level
/// counterpart, because an account-level list reports one account's resources.
```

The shared half that DOES exist for this filter — the predicate only, `src/state.rs:2826-2834`:
```
/// The ONE test both organization-level lists make for that member
/// (`affectedAccountId`, modelled identically on the two operations), so the
/// rows a list keeps and the `accountId` it reports beside each of them can
/// never disagree about who owns one stored row:
///
/// * `ListOrganizationRecommendationAccounts` tests each member account
///   recommendation's own ARN;
/// * `ListOrganizationRecommendationResources` tests each member resource's own
///   ARN.
pub fn affected_account_keeps(arn: &str, affected_account_id: Option<&str>) -> bool {
```
and `ClassificationFilters::scope`'s statement of why a scope contribution belongs to one owner, `src/state.rs:1292-1301`: "These filters as [`list_scope`] names them, under the member names the requests carry and in the order every read that models them lists them — so a token issued under one filter set cannot resume a differently filtered sequence."

Existing coverage that must stay green and byte-identical: `tests/all/cursor_scope_encoding.rs::every_distinct_list_and_filter_set_encodes_to_its_own_cursor_scope` (its filter-name table is `let names = ["regionCode", "affectedAccountId", "status"];`, tests/all/cursor_scope_encoding.rs:118, so the key name and pair are directly exercised), `tests/all/affected_account_filter.rs::affected_account_id_keeps_the_same_rows_in_both_organization_lists` and `::the_shared_predicate_keeps_an_accountless_row_only_for_an_unfiltered_read`, and `tests/all/page_token_refusal_sentence.rs` (all seven paginated reads, including a cursor issued by the same list under other filters).

## Steps to Reproduce

1. Open services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendation_accounts.rs and read lines 227-230: the handler builds its cursor scope from the literal pair ("affectedAccountId", input.affected_account_id.as_deref()).
2. Open src/ops/list_organization_recommendation_resources.rs and read lines 207-212: the same literal pair is written again and pushed onto the pairs ResourceFilters::scope() returned.
3. Compare with src/state.rs:1199-1204 and src/state.rs:1229-1235 (ResourceFilters owning both keeps() and scope()) and src/state.rs:2835 (affected_account_keeps owning only the predicate half for affectedAccountId) — the shared filter has no single home for its scope contribution.
4. Rename the key in only ONE of the two copies (e.g. "affectedAccountId" -> "affected_account_id"): the crate still compiles and the suites still pass, while tokens issued by one organization-level read are now authenticated under a scope the sibling read would not build — the drift the shared-owner rule exists to prevent.
