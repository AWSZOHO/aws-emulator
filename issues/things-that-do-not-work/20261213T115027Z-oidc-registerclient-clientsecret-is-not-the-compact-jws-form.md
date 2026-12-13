Issue-Source: trace-sweep-divergence
Issue-Trace: sso-oidc-register-public-client-basic
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-oidc-register-public-client-basic
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: oidc|RegisterClient|2xx->2xx|$.clientSecret
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: a8a8a6eeb1358cd5d4fde2fbc10bcb1a380477b5

# RegisterClient clientSecret is not the compact-JWS form AWS vends

> _Note: this issue was identified against the code base at commit `a8a8a6eeb1358cd5d4fde2fbc10bcb1a380477b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
One cause.

Cause 1 of 1: `RegisterClient` answers 200 with a `clientSecret` whose STRUCTURE is not the one IAM Identity Center OIDC vends, so the recorded value for the registration secret and the emulator's value are not the same kind of string.

AWS: the Smithy model puts no constraint on the secret itself — `com.amazonaws.ssooidc#ClientSecret` is a bare `string` with `@sensitive` and no `@length`/`@pattern`, and `RegisterClient` (POST /client/register, 200) documents it only as "A secret string generated for the client." So this is RECORDED BEHAVIOR ONLY, taken from the wire fixture and from the registration pair this service's own model carries in its `CreateToken` `smithy.api#examples` (the form the emulator crate itself cites in `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs`). What the recording shows is a single opaque credential whose LEADING segment is the base64url of the compact-JWS protected header (`{"kid":"key-<epoch-second>","alg":"HS384"}`, hence a value starting with the `eyJraWQiOiJrZXkt...` prefix that header's base64url always produces) with the authenticated material following it, i.e. the header-first compact serialization of RFC 7515 section 4. Fixed parts of the form: the `_`-free opaque body, the header-first ordering, and the header members `kid` then `alg` with `alg` = `HS384`. Variable parts: the `kid`'s epoch second, the nonce and the authenticator bytes — those differ per registration and per process and are NOT a requirement.

Emulator: the handler returns the two base64url runs in the OPPOSITE order and with no separator — the authenticated material first and the protected header appended at the TAIL. The replayed step answered 200 (status itself matches) with `$.clientSecret` = a dotless 86-character base64url run followed by `eyJraWQiOiJrZXktMTc5NzE2MjUwMCIsImFsZyI6IkhTMzg0In0`, i.e. the header base64url trailing the value instead of leading it. That is produced by `ClientSecretKey::draw_secret`, which formats `encode_base64url(nonce||authenticator)` and only then `encode_base64url(protected_header)`, and it is read back the same inverted way by `client_secret_protected_header`, which slices the header off the END — so minter and reader agree with each other and disagree with AWS.

Why: a client that treats the secret as the credential AWS hands back cannot work with it. Anything that inspects the registration's secret to learn which key and MAC algorithm authenticated it — the standard "read the leading protected header" step — reads random authenticator bytes instead of JSON and concludes the secret is not an Identity Center secret at all; a client that persists a registration and later validates its shape, or that asserts the secret has the `eyJ...` header-first prefix every real registration secret carries, rejects a secret the emulator says is valid. The emulator's own `CreateToken` still accepts it, so the breakage is invisible inside the emulator and only shows up against a client written for AWS.

Fix: the registration-secret minter in this service's state, `ClientSecretKey::draw_secret` in `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs`, must emit the protected header FIRST in compact-JWS order, and its reader `client_secret_protected_header` in the same file must be inverted to match so the two stay in agreement. `RegisterClient`'s handler needs no change — it already delegates minting to `store.mint_client_credentials`.

Traces: sso-oidc-register-public-client-basic#task#1.

## Evidence
Fixture `sso-oidc-register-public-client-basic`, step `task#1`, operation RegisterClient, verdict `mismatch`, divergence key `service=oidc|RegisterClient|status=200->200|keys=$.clientSecret`.

Expected status 200, actual status 200 — the status and the error channel are NOT at issue; the diverging member is the response body's `$.clientSecret`.

Replay detail, verbatim:
  $.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'E1TX15bbI03LP1v7VU8lH7YsO0rSN6IuMVvOpdYya0Aw6ECXTqzLId2aMFjhfo92N_zSYLLrnTcu8v76_O-hrQeyJraWQiOiJrZXktMTc5NzE2MjUwMCIsImFsZyI6IkhTMzg0In0')

Reading the actual value: its final 51 characters, `eyJraWQiOiJrZXktMTc5NzE2MjUwMCIsImFsZyI6IkhTMzg0In0`, are the base64url of `{"kid":"key-1797162500","alg":"HS384"}` — the compact-JWS protected header. AWS carries that header as the LEADING segment of the secret (so a real registration secret begins `eyJraWQiOiJrZXkt...`); the emulator carries it as the TRAILING segment behind 86 characters of base64url'd nonce+HMAC-SHA384 authenticator, with no separator anywhere. The particular `kid` epoch second (1797162500), the nonce and the authenticator bytes are per-run values and are not part of the requirement; the header-first ORDERING is.

Source of the inversion — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs:
  * lines 207-220 `draw_secret`: `format!("{}{}", encode_base64url(&material), encode_base64url(self.protected_header().as_bytes()))` — material (nonce||authenticator) emitted before the header.
  * lines 114-121 `client_secret_protected_header`: slices the header off the tail with `client_secret.get(material..)`, confirming the inverted layout is intentional in this crate.
  * lines 228-233 `protected_header`: emits `{"kid":"...","alg":"HS384"}`, matching the decoded tail above.
  * Reached from services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/register_client.rs:370 (`store.mint_client_credentials(&region, now)`) and returned at line 386.

Smithy consulted: RegisterClient (POST /client/register, success 200; output members clientId, clientSecret, clientIdIssuedAt, clientSecretExpiresAt, authorizationEndpoint, tokenEndpoint); shape com.amazonaws.ssooidc#ClientSecret = string, @sensitive, no length/pattern constraint; so the form is asserted from the recording and the service model's own CreateToken example pair, not from a modeled constraint.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus `simparity-wire-aws-v1` (replay_wire_corpus), or replay fixture `sso-oidc-register-public-client-basic` alone.
3. The fixture's step `task#1` issues RegisterClient to the oidc endpoint: POST /client/register registering a public client (`clientType` = `public`).
4. The emulator answers 200. Read `$.clientSecret` out of the response body.
5. Observe the value is one dotless base64url run: ~86 characters of material followed by the base64url of the JWS protected header (a tail that base64url-decodes to `{"kid":"key-<epoch>","alg":"HS384"}`). Equivalently: the value does NOT begin with the base64url of that header (`eyJraWQiOiJrZXkt...`), and base64url-decoding its LEADING 51 characters yields no JSON.
6. Expected: the secret is the compact-JWS form AWS vends, with the protected header as the leading segment, so decoding the leading segment yields the `{"kid":...,"alg":"HS384"}` object and the step passes. The step is reported as `mismatch` on `$.clientSecret` instead.
