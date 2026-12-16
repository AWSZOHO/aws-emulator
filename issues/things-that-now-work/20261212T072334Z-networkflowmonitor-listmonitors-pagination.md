Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: f4d4a349bbc4d223de67b7c553ffc357135d2e2e

# Listing nextTokens carry the stored monitor name in the clear, where the page-token module this crate defers to states a NAME cursor must be sealed

_Filed: 2026-12-12T07:23:33Z_
_Operation: ListMonitors | Class: pagination_

> _Note: this issue was identified against the code base at commit `f4d4a349bbc4d223de67b7c553ffc357135d2e2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three paginated listings of this crate (`ListMonitors`, `ListPerformanceMonitors`, `ListScopes`) mint their `nextToken` through `crate::state::page_token`, which calls `PageTokenKey::mint`. `mint` puts an HMAC authenticator AHEAD of the cursor and leaves the cursor itself readable in the token bytes, which the crate then hex-encodes — so the token a client receives is `hex(<32-byte authenticator> || "monitors/1:" || <monitorName>)` and the stored record's name can be read straight out of it with `hex -d`.

The page-token module this crate's own module doc names as the authority for its cursors states the opposite rule for exactly this case: `mint` is for a position that is "a number or an instant", and "Where the position is the NAME of a stored record, a token that carries it in the clear discloses stored content to everyone who sees a paging cursor — a client log, a request trace — so the cursor is sealed instead". The same module vends `PageTokenKey::seal` for that purpose and states that sealing authenticates the token exactly as `mint` does.

The cursor these listings mint IS the name of a stored record: `page()` builds the token from the walk's `BTreeMap` key, and for `ListMonitors`/`ListPerformanceMonitors` that key is the caller-chosen `monitorName` (`state.rs`: "Every monitor, keyed by `monitorName`"), so a cursor handed to one caller, written to a client log or captured in a request trace spells out a monitor name that caller may not otherwise be able to enumerate. `ListScopes`' cursor is the generated `scopeId`, carried in the clear for the same reason.

The one reason the crate states for keeping the position readable does not require the clear text: `src/state/page_tokens.rs:17-19` says the position "stays readable to the service that minted it, which is what lets a listing resume from a token it issued even after the record the previous page stopped at was deleted" — and `seal` gives the service exactly that ("the service reads its own position back") while giving nobody else the name. So the stated justification is satisfied by the sealed form too; the clear text buys nothing the crate says it needs.

This does not reverse the fixed issue that introduced the authenticator (20261210T124452Z-networkflowmonitor-listscopes-pagination): that issue required a token the listing never issued to be refused, and `seal` authenticates a cursor just as `mint` does, so the forged/foreign/re-spelled-token refusals it pinned still hold.

## Evidence

The rule, in the module this crate's page-token module names as its authority — services/common/src/page_tokens.rs:112-118:
```
    /// [`Self::mint`] authenticates a cursor that travels in the clear, which is all a
    /// continuation token needs where the position is a number or an instant. Where the
    /// position is the NAME of a stored record, a token that carries it in the clear
    /// discloses stored content to everyone who sees a paging cursor — a client log, a
    /// request trace — so the cursor is sealed instead: the service reads its own position
    /// back and nobody else reads anything out of the token, and the seal authenticates it
    /// as [`Self::mint`] does, so a value this key did not produce still names no position.
```
(and services/common/src/page_tokens.rs:108-110 names the method that does it: "The bytes a `NextToken` carries for `cursor` when the cursor itself must not be READABLE in the token".)

The crate naming that module as its authority — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state/page_tokens.rs:11-14:
```
//! What tells the two apart is the workspace's one authenticated-cursor rendering
//! ([`::service_common::page_tokens`]): the position travels inside the token behind
//! an authenticator computed under a secret this store drew and never reveals
//! ([`PageTokenKey`]), so a caller cannot produce the authenticator of a position the
//! store did not hand it.
```

The minting that takes the other branch — src/state/page_tokens.rs:33-35:
```
pub fn page_token(token_key: &PageTokenKey, tag: &str, key: &str) -> String {
    ::hex::encode(token_key.mint(&format!("{tag}{key}")))
}
```

The cursor it is handed is the store key of the record the next page starts at — src/state/page_tokens.rs:85-87:
```
    let next = remaining
        .next()
        .map(|(key, _)| page_token(token_key, tag, key));
```

and for this operation that key is the monitor NAME — src/ops/list_monitors.rs:190-200:
```
        let matching = state.monitors.iter().filter(|(_, monitor)| {
            wanted.is_none_or(|status| monitor.monitor_status.as_wire() == status)
        });

        let (page, next_token) = crate::state::page(
            matching,
            &token_key,
            crate::state::MONITORS_PAGE_TAG,
            after.as_deref(),
            input.max_results,
        );
```
with src/state.rs:1088-1091:
```
    /// Every monitor, keyed by `monitorName`, for the same reason. The name is the
    /// key because the API addresses a monitor by it (`GET /monitors/{monitorName}`),
    /// which is also what makes a second create of one name a conflict.
    pub monitors: BTreeMap<String, Monitor>,
```
(`ListPerformanceMonitors` is the same over `performance_monitors`, src/ops/list_performance_monitors.rs:194-205; `ListScopes` over `scopes`, src/ops/list_scopes.rs:183-189.)

The crate's own stated reason for a readable position, which `seal` also satisfies — src/state/page_tokens.rs:17-19: "The position itself stays readable to the service that minted it, which is what lets a listing resume from a token it issued even after the record the previous page stopped at was deleted — the cursor is compared as a lower bound on the walk's key order rather than looked up."

Test coverage: the authenticity rules are pinned by src/state/page_tokens.rs:116-216 (`a_minted_token_resumes_the_position_it_names`, `a_token_this_store_did_not_issue_resumes_nothing`) and tests/all/page_cursor_authenticity.rs (the forgery table at lines 262-320), plus tests/all/scope_listing.rs:124-174 for the paging walk itself. Noted honestly: tests/all/page_cursor_authenticity.rs:181-193 builds its forgeries by splicing an issued token's authenticator in front of another position — "That is the forgery a client can actually build, since a cursor travels in the clear behind its authenticator (`service_common::page_tokens`)" — so that helper is written against the clear-text layout and would have to be re-expressed against the sealed form; it asserts cleartext as a means of building a forgery, not as required wire behaviour.

## Steps to Reproduce

1. Create 26 monitors under a SUCCEEDED scope (two pages' worth, since a page holds at most MAX_PAGE_SIZE = 25), naming them something a caller would not want disclosed, e.g. monitorName = "prod-billing-db-27".
2. GET /monitors?maxResults=1 and take the `nextToken` from the response.
3. Hex-decode the token (`printf %s "<token>" | xxd -r -p | strings`) — the last bytes read `monitors/1:<the next monitor's name>`, i.e. the stored record's name in plain text, although services/common/src/page_tokens.rs:112-118 states a NAME cursor "discloses stored content to everyone who sees a paging cursor" and "so the cursor is sealed instead".
4. Repeat on GET /performance-monitors?maxResults=1 and GET /scopes?maxResults=1 — the same helper (src/state/page_tokens.rs:33-35) yields the performance monitor's name and the scopeId in the clear.
5. Confirm the fix target: `PageTokenKey::seal`/the matching reader in the same module give the service the same resumable position (services/common/src/page_tokens.rs:116-118, "the service reads its own position back and nobody else reads anything out of the token"), so the resume-after-delete property src/state/page_tokens.rs:17-19 relies on, and every forged/foreign/re-spelled-token refusal the existing tests pin, are unchanged.
