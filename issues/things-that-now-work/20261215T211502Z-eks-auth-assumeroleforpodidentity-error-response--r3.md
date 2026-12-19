Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 7d3e57be621a3a587a284c0c79a761f29e619b57

# A blank `alg` JOSE header is refused as "invalid header" although the crate's own rule makes a blank header the "missing header"

_Filed: 2026-12-15T21:15:02Z_
_Operation: AssumeRoleForPodIdentity | Class: error-response_

> _Note: this issue was identified against the code base at commit `7d3e57be621a3a587a284c0c79a761f29e619b57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`parse_service_account_token` reads the two JOSE headers it requires by two different rules, and only `kid` gets the one the crate documents.

`string_header` is this crate's reading of "a JOSE header parameter that has to be a non-blank string", and its own doc says it covers the ALGORITHM as well as the key id. The `kid` path calls it (state.rs:1103) and answers `MissingHeader("kid")` for an absent, `null`, empty or whitespace-only value. The `alg` path does NOT call it (state.rs:1080-1082): it uses a raw `Value::as_str`, so an `alg` that is there but blank (`""` or `"   "`) passes layer 1, reaches layer 2, compares unequal to `RS256`, and is answered `InvalidHeader("alg")` — "The token included in the request has invalid header - alg."

By the rule the crate states on `TokenMalformation::MissingHeader` (state.rs:1011-1013), a required JOSE header that is "there holding `null`, the empty string or whitespace only" selects nothing and "is therefore the same as absent", i.e. the missing-header answer. `alg` is such a required header (it is the one parameter layer 1 insists on). So `MissingHeader(ALGORITHM_HEADER)` is never constructed anywhere in the crate, and a caller whose projected-token volume produced an empty `alg` is told the header is *invalid* (fix the value) rather than *missing* (add it) — the exact distinction the two variants exist to draw.

This is the pattern the instructions call out: one path calls an existing helper that another path needing it does not.

## Evidence

The rule, stated in this crate — `services/.../src/state.rs:1011`:
```
/// A JOSE header this service requires names nothing: it is absent from the header
/// object, or it is there holding `null`, the empty string or whitespace only, each
/// of which selects nothing and is therefore the same as absent.
MissingHeader(&'static str),
```

The helper that implements it, which names the ALGORITHM explicitly — `services/.../src/state.rs:1120`:
```
/// A JOSE header parameter that has to be a non-blank string. A parameter of any other
/// JSON type names no algorithm and no key, and neither does one that is empty or all
/// whitespace — a key id selects a key, and no key is selected by blank space.
fn string_header<'a>(
```

The `kid` path calls it — `services/.../src/state.rs:1103`:
```
    let Some(key_id) = string_header(&header, KEY_ID_HEADER) else {
        return Err(TokenMalformation::MissingHeader(KEY_ID_HEADER));
    };
```

The `alg` path does not — `services/.../src/state.rs:1080` and `:1097`:
```
    let Some(algorithm) = header
        .get(ALGORITHM_HEADER)
        .and_then(::serde_json::Value::as_str)
    else {
        return Err(TokenMalformation::NotJoseHeader);
    };
...
    if algorithm != TOKEN_SIGNING_ALGORITHM {
        return Err(TokenMalformation::InvalidHeader(ALGORITHM_HEADER));
    }
```

Test coverage: `tests/all/rejection_errors.rs:224-308` tables every header malformation — it pins `"an empty kid header"`, `"a kid header that is JSON null"` and `"a blank kid header"` to `TokenMalformation::MissingHeader("kid")` (lines 232-245), and `"an alg header naming another algorithm"` (`"HS256"`) to `TokenMalformation::InvalidHeader("alg")` (lines 305-307). There is NO row for an empty or whitespace-only `alg` anywhere in `tests/all/`, so nothing pins the behaviour this issue reports; `grep -n 'MissingHeader' src/state.rs` shows the variant is constructed only at line 1104, for `kid`.

## Steps to Reproduce

1. Build a header segment `encode_jwt_segment(r#"{"alg":"","kid":"<43 base64url chars>"}"#)` and join it with two non-empty segments to form a value the modelled `JwtToken` pattern admits.
2. Call `parse_service_account_token(&token)`.
3. Observe `Err(TokenMalformation::InvalidHeader("alg"))`, which the handler words as "The token included in the request has invalid header - alg." (`src/ops/assume_role_for_pod_identity.rs:521`).
4. Compare with the same value carrying `"kid":""`, which yields `Err(TokenMalformation::MissingHeader("kid"))` -> "... has missing header - kid.", the answer the `MissingHeader` doc at `src/state.rs:1011` prescribes for an empty required header.
5. Confirm `MissingHeader(ALGORITHM_HEADER)` is unreachable: it is constructed nowhere in the crate.
