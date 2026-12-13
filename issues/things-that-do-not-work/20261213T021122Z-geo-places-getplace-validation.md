Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 5316cc3317dcafe2be10e6b348de68deda499c18

# GetPlace whitespace-trims the PlaceId, so a handle this service never issued resolves to a place

_Filed: 2026-12-13T02:11:22Z_
_Operation: GetPlace | Class: validation_

> _Note: this issue was identified against the code base at commit `5316cc3317dcafe2be10e6b348de68deda499c18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetPlace treats the `PlaceId` as an opaque handle — its own comment says a handle "this service never issued names no place" and refuses such a request with a ValidationException — but it trims the value before looking it up, so a padded handle (` <id> `) that no response of this service ever handed out is accepted and answered 200 with the place.

The crate states the opposite rule for its other opaque tokens, in one place, and enforces it: `decode_opaque` reads a payload back ONLY when the string re-encodes to exactly what the caller sent, and the NextToken path (`decode_page_token`) passes the caller's token through untouched — no trim — in both paginated handlers. A fixed issue already pinned that exactness for NextToken (an upper/mixed-case hex spelling that the minter can never emit is refused rather than resumed), and the crate's own test file states the rule as covering every opaque token it mints.

So one opaque-handle class is held character-for-character while the PlaceId class is normalised before lookup. The same leniency sits on the other minted handle in `search_text.rs:319` (`decode_query_id(query_id.trim())`), which is why the inconsistency is worth stating once: the crate has a single stated rule for what counts as a token it issued, and the PlaceId lookup does not apply it.

## Evidence

Handler side — services/service-com-amazonaws-geoplaces-placesservice/src/ops/get_place.rs:261-265:
```
        // A `PlaceId` is opaque: one this service never issued names no place, and
        // the operation models no not-found error, so it is a client-input failure.
        // The id is `@sensitive`, so the refusal names the member, not the value.
        let place_id = input.place_id.trim();
        let Some((place, handle_view)) = state.resolve_place(place_id) else {
```

The rule the crate states for a token it issued — src/state.rs:3374-3386 (`decode_opaque`):
```
/// An opaque token stands for exactly the string a response handed out, so a
/// token is this service's only when it is character-for-character one it issued.
...
pub fn decode_opaque(token: &str) -> Option<String> {
    let payload = hex::decode(token).ok()?;
    if hex::encode(&payload) != token {
        return None;
    }
```

The sibling path that upholds it (no trim) — src/ops/search_nearby.rs:300-303 and src/ops/search_text.rs:478-481:
```
        let offset = match input.next_token.as_deref() {
            None => 0,
            Some(token) => {
                match crate::state::decode_page_token(token, Self::NAME, &fingerprint) {
```

Test coverage stating the rule for the minted token classes — tests/all/opaque_token_spelling.rs:8-13:
```
//! the lower-case one the minter emits — and a token stands for exactly the string
//! a response handed out, so only that one spelling names the page or the query it
//! carries. Every other spelling of the same payload is a token no response of this
//! service ever carried: the operation refuses it as a cursor it did not issue
//! (`'NextToken' must be a valid token.`) or an id it never minted
//! (`'QueryId' must be a valid ID.`), rather than resuming from it.
```
(no test anywhere in the crate pins the PlaceId trim: `grep -n "trim"` over `tests/` matches only `trim_start_matches` on route strings)

## Steps to Reproduce

1. POST /v2/geocode with {"QueryText": "Seattle"} and copy a `PlaceId` from ResultItems[0].
2. GET /v2/place/{PlaceId} — 200, the place.
3. GET /v2/place/%20{PlaceId}%20 (the same handle with a leading and trailing space, percent-encoded in the @httpLabel path segment) — still 200 with the same place, although that string is not one any response handed out.
4. For contrast, take a `NextToken` from POST /v2/search-nearby and replay it with one hex digit upper-cased: refused with ValidationException `'NextToken' must be a valid token.` (tests/all/opaque_token_spelling.rs), because `decode_opaque` requires the exact spelling the minter emitted.
