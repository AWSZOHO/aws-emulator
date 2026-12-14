Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 5668b4038900cc3d3171007f5a3b25fb5093bfd4

# Pagination tokens are plain hex, so the service accepts a nextToken it never issued despite its own doc claiming it cannot be constructed

_Filed: 2026-12-14T17:48:07Z_
_Operation: ListWorkloads | Class: pagination_

> _Note: this issue was identified against the code base at commit `5668b4038900cc3d3171007f5a3b25fb5093bfd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read in this crate (`ListWorkloads`, `ListDeployments`, `ListDeploymentEvents`, `ListWorkloadDeploymentPatterns`, `ListDeploymentPatternVersions`) builds its `nextToken` through `crate::state::encode_token`, which is plain `hex::encode("v1:" + cursor)`, and reads it back through `decode_token`, which accepts ANY hex string carrying the `v1:` prefix. The doc sentence directly above `encode_token` asserts the opposite property — that a caller "cannot read a position out of it or construct one" — and the `INVALID_NEXT_TOKEN_MESSAGE` doc states the rule the whole cursor/scope design rests on: "the caller may only hand back a token a previous page gave it".

Both statements are false as written. Hex is a public, reversible encoding (the same `hex` crate the handler encodes with decodes it), so a caller can read the cursor out of any token the service hands back AND mint one of its own. The result is that `paginate` resumes a listing at a position the service never offered, answering HTTP 200 with a silently short page — which is exactly the harm `filter_scope`/`scoped_cursor` are documented to prevent ("the page it answers resumes in the middle of a set no page of which ever ended there, every item of that set before the match is left out, and the response says nothing about them — HTTP 200 and a silently short listing"). The filter-scope part of a cursor is an UNKEYED SHA-256 (`service_common::page_tokens::scope_digest`), so a caller can recompute that part too and defeat the scope check as well.

The crate already holds the facility that fixes this and already uses it on another path: the state struct carries a `service_common::page_tokens::PageTokenKey` (`icon_address_key`) and the workload-icon path mints and verifies through `PageTokenKey::mint` / `cursor_of`, described there as "the one place this workspace authenticates a value a store hands out and takes back". The pagination path reaches into the SAME module for `scope_digest` but skips its authenticator. This is not a new feature: the helper, the dependency and the stated rule are all already in the crate.

## Evidence

The claim and the code that breaks it, `services/service-com-amazonaws-launchwizard-launchwizard/src/state.rs:2198-2213`:
```
/// Encode an opaque pagination token over the cursor it resumes after.
///
/// The cursor is hex-encoded so a caller cannot read a position out of it or
/// construct one: the token is only ever a value a previous page handed back.
pub fn encode_token(cursor: &str) -> String {
    ::hex::encode(format!("v1:{cursor}"))
}
...
fn decode_token(token: &str) -> Option<String> {
    let decoded = ::hex::decode(token).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    text.strip_prefix("v1:").map(ToString::to_string)
}
```

The rule the same file states, `state.rs:284-292`:
```
/// The `ValidationException` message every unusable `nextToken` is refused with.
///
/// A pagination token is OPAQUE — the caller may only hand back a token a previous
/// page gave it — so the refusal is one fixed sentence ... a token this service never
/// issued and a token that no longer names a position in the result set are the same
/// refusal to a caller
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "NextToken is not valid.";
```

The harm the design exists to avoid, `state.rs:2160-2166`: "A cursor built without the filter scope is matched against the other sequence all the same: the page it answers resumes in the middle of a set no page of which ever ended there, every item of that set before the match is left out, and the response says nothing about them — HTTP 200 and a silently short listing."

The sibling path in THIS crate that does authenticate, `src/state.rs:1063-1066`:
```
    /// The secret the addresses this store hands out for a catalogue entry's icon are
    /// authenticated under, so an address is a value only this store could have produced
    pub icon_address_key: ::service_common::page_tokens::PageTokenKey,
```
and `src/state/workload_icons.rs:139-143` / `:172-174`:
```
    /// (`service_common::page_tokens::PageTokenKey`, the one place this workspace
    /// authenticates a value a store hands out and takes back). So an address is a value
    /// only this store could have produced.
    pub fn icon_token(&self, workload_name: &str) -> String {
        ::hex::encode(self.icon_address_key.mint(workload_name))
    }
...
    let minted = store.icon_address_key.cursor_of(&::hex::decode(token).ok()?)?;
```

The shared module the crate already depends on, `services/common/src/page_tokens.rs:3-17`: "The ONE way a service tells a continuation token it ISSUED from one a caller built. ... a read that only checks the token's SHAPE honours any value of that shape, and a caller can name a position the service never offered: the first page of a report it was paging past, a position far in the future, a position under another filter. What the services' APIs document for such a value is a refusal (an invalid-token error), not a page." — and `page_tokens.rs:237-240` shows `scope_digest` (used at `state.rs:2195`) is an UNKEYED SHA-256, so the scope part is caller-computable as well.

The forgeable cursor for `ListWorkloads` is the bare workload name, `src/ops/list_workloads.rs:162-167`:
```
        let (page, next_token) = crate::state::paginate(
            catalogue,
            input.max_results,
            input.next_token.as_deref(),
            |workload| workload.workload_name.clone().unwrap_or_default(),
        )
```

Test coverage: `tests/all/validation_messages.rs:74-78,458-470` builds forged tokens through `hex::encode` and only covers tokens naming NOTHING in the result set (`forged_token("v1:NoSuchPositionAtAll")`, `"v2:SAP"`, a flipped character) — all still refused if tokens become authenticated. No test exercises a forged token naming a REAL position, which is the case that is wrongly accepted, so no existing test pins the current behaviour.

## Steps to Reproduce

1. Call POST /listWorkloads with an empty body and note the catalogue order the page reports (e.g. several entries published before the `SAP` entry).
2. Without ever paging, compute a token the service never issued: `hex::encode("v1:SAP")` = `76313a534150`.
3. Call POST /listWorkloads with `{"nextToken": "76313a534150"}`.
4. Observe HTTP 200 and a page that resumes AFTER the `SAP` catalogue entry, silently omitting every entry published before it — instead of the `ValidationException` / "NextToken is not valid." that state.rs:284-292 says a token the service never issued is answered with.
5. Repeat against POST /listDeploymentEvents with `hex::encode("v1:<deploymentId>:2")` to skip the first events of a deployment's history the same way.
