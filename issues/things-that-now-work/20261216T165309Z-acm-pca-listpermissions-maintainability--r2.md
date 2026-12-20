Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: a1ccb586c861a9e732678779f89b85426c72327b

# The per-CA page-cut rule (resume-after, truncate, mint NextToken) is open-coded in four list handlers, in two different forms

_Filed: 2026-12-16T16:53:08Z_
_Operation: ListPermissions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a1ccb586c861a9e732678779f89b85426c72327b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every listing of one private CA's items follows one rule — resume at the first item sorting strictly after the cursor, emit at most `page_size_within(max_results, MAX_RESULTS_CEILING)` items, and mint a `NextToken` naming the last item emitted only when the page stopped short. The crate already shares the two leaf helpers (`page_size_within`, `encode_page_token`/`decode_page_token`) but the rule itself is written out four times: three handlers express it with `position(... > cursor)` + `page.len().min(limit)` + `if emitted < page.len()`, and `ListTags` expresses the SAME rule differently, with `skip_while(|tag| key <= cursor)` + `take(page_size + 1)` + `truncate`. Four copies in two shapes can drift (a fix to the truncation or token condition in one form does not reach the other), which is exactly the risk the crate's own test module calls "the one pagination rule every listing of ONE private CA's items follows". Extracting one helper taking the ordered items, the cursor, `MaxResults` and a key accessor would leave every response and every existing test unchanged.

## Evidence

Copy 1 — `src/ops/list_permissions.rs:228-260`: "let start = match resume_after.as_ref() { None => 0, Some(cursor) => ordered.iter().position(|permission| permission.key() > (cursor.0.as_str(), cursor.1.as_str())).unwrap_or(ordered.len()) }; let page = &ordered[start.min(ordered.len())..]; ... let limit = crate::state::page_size_within(input.max_results, crate::state::MAX_RESULTS_CEILING); let emitted = page.len().min(limit); ... let next_token = if emitted < page.len() { page[..emitted].last().map(...) } else { None };"

Copy 2 — `src/ops/list_certificate_authority_associations.rs:219-252`: same five steps, `position(|association| association.associated_resource_arn.as_str() > cursor)` / `page.len().min(limit)` / `if emitted < page.len()`.

Copy 3 — `src/ops/list_certificate_authority_replicas.rs:230-259`: same five steps, `position(|replica| replica.region.as_deref().unwrap_or_default() > cursor)` / `page.len().min(limit)` / `if emitted < page.len()`.

Copy 4, the SAME rule in a different shape — `src/ops/list_tags.rs:241-263`: "let remaining = ordered.into_iter().skip_while(|tag| resume_after.as_deref().is_some_and(|cursor| tag.key.as_str() <= cursor)); let page_size = crate::state::page_size_within(input.max_results, crate::state::MAX_RESULTS_CEILING); let mut page: Vec<Tag> = remaining.take(page_size.saturating_add(1)).collect(); let truncated = page.len() > page_size; page.truncate(page_size);"

The crate treats it as one rule: `tests/all/listing_cursor_codec.rs:3-10` — "//! The one pagination rule every listing of ONE private CA's items follows ... such a listing cuts its page by the one page-size rule the crate holds ... and mints its `NextToken` with the one cursor codec the crate holds", and `:40-41` — "The two listings this suite drives the shared path through: `ListTags`, and `ListPermissions` as one of the four listings that already called the shared helpers."

Existing tests that cover all four copies and must stay green unchanged: `tests/all/listing_cursor_codec.rs` (ListTags + ListPermissions paging and cursor scoping), `tests/all/permissions.rs:381-515`, `tests/all/tag_listing.rs:189-262`, `tests/all/private_ca_lifecycle.rs:3729-3756` and `:4049-4180` (the page-size rule across every listing, replicas and associations included).

## Steps to Reproduce

1. Read `src/ops/list_permissions.rs:228-260`, `src/ops/list_certificate_authority_associations.rs:219-252` and `src/ops/list_certificate_authority_replicas.rs:230-259`: the same resume/limit/truncate/next-token sequence appears verbatim in all three, differing only in the key accessor.
2. Read `src/ops/list_tags.rs:241-263`: the same rule written with `skip_while`/`take(page_size + 1)`/`truncate`, a second expression of one rule.
3. Change the truncation or token condition in one of the two forms and observe the other form is untouched — the copies can disagree about when a `NextToken` is issued.
