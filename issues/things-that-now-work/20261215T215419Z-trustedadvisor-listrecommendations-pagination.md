Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 1d98fbe1e6db24777f2d645d2e5a20487170bb3c

# Continuation tokens carry the stored recommendation ARN in the clear, although the shared page-token module states that such a cursor must be sealed

_Filed: 2026-12-15T21:54:19Z_
_Operation: ListRecommendations | Class: pagination_

> _Note: this issue was identified against the code base at commit `1d98fbe1e6db24777f2d645d2e5a20487170bb3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read of this service builds its cursor as `<scope digest><US><stored key>` and renders it with `service_common::page_tokens::page_token`, which only AUTHENTICATES the cursor — the cursor bytes travel in the clear inside the base64 `nextToken`. The key this service pages on is, by the crate's own statement, "a stored id or ARN": for `ListRecommendations` it is the full `AccountRecommendationArn` (`arn:aws:trustedadvisor::<12-digit account>:recommendation/<id>`), so base64-decoding any `nextToken` this read hands out yields the stored recommendation ARN and the owning account id verbatim.

The shared module the crate already depends on and re-exports from states the rule for exactly this case and offers the function for it (`PageTokenKey::seal` / `sealed_page_token` / `sealed_page_cursor`): a cursor whose position is the NAME of a stored record must be sealed, not minted in the clear. The crate calls the clear-text `page_token`/`page_cursor` pair instead. The same cursor form is used by all seven paginated reads, so the organization-level reads disclose a MEMBER account's resource ARN (and that member account's id) the same way — `ListOrganizationRecommendationResources` pages on a member account's recommendation-resource ARN.

The fix keeps the crate's "one shared rendering" principle that issue 20261208T165940Z established: `sealed_page_token`/`sealed_page_cursor` live in the same `service_common::page_tokens` module, authenticate exactly as `mint` does (so a token this store did not produce still names no position), and are deterministic per cursor ("one position of one listing always travels as the same token"), so the pagination sequence, the malformed-token refusal and every response body other than the opaque token string are unchanged.

## Evidence

The rule, in the shared module this crate already uses — `services/common/src/page_tokens.rs:112-118`:

    /// [`Self::mint`] authenticates a cursor that travels in the clear, which is all a
    /// continuation token needs where the position is a number or an instant. Where the
    /// position is the NAME of a stored record, a token that carries it in the clear
    /// discloses stored content to everyone who sees a paging cursor — a client log, a
    /// request trace — so the cursor is sealed instead: the service reads its own position
    /// back and nobody else reads anything out of the token, and the seal authenticates it
    /// as [`Self::mint`] does, so a value this key did not produce still names no position.

and `services/common/src/page_tokens.rs:61-66`, on the function this crate actually calls:

    /// The bytes a `NextToken` carries for `cursor`: the authenticator over the cursor,
    /// then the cursor itself.
    ///
    /// The cursor is not hidden — a continuation token is opaque, not confidential —

This crate states that its cursor position IS such a stored name — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1921-1925`:

    /// The separator between the digest of a cursor's scope and its key. ASCII unit
    /// separator: a key this service pages on is a stored id or ARN, which cannot
    /// contain it, and the digest ahead of it is hexadecimal ([`scope_digest`]) — so
    /// the split is unambiguous.
    const TOKEN_SEPARATOR: char = '\u{1f}';

and mints with the clear-text pair anyway — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:158`:

    use ::service_common::page_tokens::{page_cursor, page_token};

`services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1997-2002`:

    pub fn encode_token(token_key: &PageTokenKey, scope: &str, last_key: &str) -> String {
        page_token(
            token_key,
            &format!("{}{TOKEN_SEPARATOR}{last_key}", scope_digest(scope)),
        )
    }

The sealing alternative is in the same module the crate already imports — `services/common/src/page_tokens.rs:181-191`:

    pub fn sealed_page_token(key: &PageTokenKey, cursor: &str) -> String { ... }
    pub fn sealed_page_cursor(key: &PageTokenKey, token: &str) -> Option<String> { ... }

The key `ListRecommendations` pages on is the stored ARN — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_recommendations.rs:274-295` collects `(arn.clone(), recommendation_summary(..))` and hands it to `crate::state::paginate` at lines 300-306, whose doc (`state.rs:2026-2027`) says `entries` "must be in key order (a `BTreeMap` walk, filtered)" — the map keyed by recommendation ARN (`state.rs:1509-1512`).

Test coverage today: `tests/all/shared_page_token_rendering.rs:120-149` reads the cursor back out of an issued token with `page_cursor` and asserts `page_token(&store_key, &cursor) == issued`, i.e. the suite itself demonstrates that a holder of the token can recover the cleartext cursor (it uses the store key only to re-render, and `cursor` is split into digest + stored key at lines 126-139). `tests/all/cursor_scope_encoding.rs` and `tests/all/page_token_refusal_sentence.rs` pin the scope encoding and the refusal sentence, neither of which changes under sealing.

## Steps to Reproduce

1. Mount the emulator with a support plan that includes the Trusted Advisor API (`EMULATOR_TRUSTEDADVISOR_SUPPORT_PLAN=business`).
2. Call `GET /v1/recommendations?maxResults=1` and take the `nextToken` from the response.
3. base64-decode that token: after the 32 authenticator bytes and the 64 hex characters of the scope digest and the 0x1F separator, the remainder is the stored recommendation ARN in the clear — e.g. `arn:aws:trustedadvisor::<account id>:recommendation/low-utilization-ec2-instances-recommendation`.
4. Compare with `services/common/src/page_tokens.rs:112-118`, which says a cursor whose position is the NAME of a stored record is to be sealed (`sealed_page_token`) rather than minted in the clear (`page_token`), and with `src/state.rs:1921-1925`, which states that the key this service pages on is exactly such a stored id or ARN.
5. Repeat with `GET /v1/organization-recommendations/{id}/resources?maxResults=1`: the decoded cursor is a member account's recommendation-resource ARN, so the token also discloses that member account's id.
