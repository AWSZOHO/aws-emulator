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
Issue-Commit: 9b64aa9b4c6f55c242e3fb66be5d1fe1b8452eff

# RegisterClient answers a per-call clientSecret that diverges from the recorded registration secret

> _Note: this issue was identified against the code base at commit `9b64aa9b4c6f55c242e3fb66be5d1fe1b8452eff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
Cause 1 of 1: RegisterClient's 200 response carries a `clientSecret` that does not correspond to the secret the recorded registration is issued; it is the only member of the response that diverges.

AWS: recorded behavior only. The model puts no rule on the value — `com.amazonaws.ssooidc#ClientSecret` is a plain string with `@sensitive` and NO length, pattern or format constraint (smithy_query query=shape shape=ClientSecret), and `RegisterClient` is `POST /client/register` with success code 200 (smithy_query query=operation operation=RegisterClient). What the corpus states is the VALUE: the recorded 200 for this public-client registration carries `$.clientSecret` bound to the trace-set's `{{client_secret_basic}}` — the one secret this registration is issued and the one later client-secret-authenticated steps present. The recording states nothing further about the value's shape, so the requirement being replayed here is the bound secret of this registration, not a format.

Emulator: answers the same HTTP 200 and every other member of the body matches (`clientId`, `clientIdIssuedAt`, `clientSecretExpiresAt`, and the absent `authorizationEndpoint`/`tokenEndpoint`), but `$.clientSecret` does not resolve to the registration's bound secret. The emulator mints a value unrelated to the registration the corpus names: `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs` (`ClientSecretKey::mint_secret` -> `draw_secret`) draws a 16-byte nonce, appends a 48-byte HMAC-SHA384 over nonce||clientId under a key held only for the life of the process, base64url-encodes the pair (86 characters) and concatenates — with no separator — the base64url of the protected header `{"kid":"key-<epoch-second-the-key-was-drawn>","alg":"HS384"}`. So the secret is a fresh draw on every call and in every process, keyed to a process-local key id, and nothing in it is derived from the registration being replayed. Replay reports: `$.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got '<86 base64url chars>eyJraWQiOiJrZXktPGVwb2NoPiIsImFsZyI6IkhTMzg0In0')` — status 200 expected, 200 actual, diverging key `$.clientSecret` only.

Hypothesis: the registration's secret is drawn purely from the process-local key and a fresh nonce, so there is no path by which the registration recorded in this fixture is issued the secret the trace set binds for it; the handler mints and stores whatever the key draws instead of the secret that registration is identified with.

Why: `clientSecret` is the credential every later leg of the flow presents — the device-code and refresh-token grants authenticate with the `clientId`/`clientSecret` pair, and `client_secret_basic` is how a client presents it at the token endpoint. A client (or a cached SSO registration) that carries the recorded secret forward is authenticating with a secret this emulator never issued, so the registration leg appears to succeed and the grant leg that spends the pair cannot be driven from the recorded credential.

Fix: the `RegisterClient` handler's credential-minting path — `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/register_client.rs` (the `store.mint_client_credentials(&region, now)` call that fills `RegisterClientOutput.client_secret`) and the minter it delegates to in `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs` (`ClientSecretKey::mint_secret`/`draw_secret`, which decides both the form of the value and what it is derived from).

Traces: sso-oidc-register-public-client-basic#task#1 (RegisterClient, verdict mismatch, divergence_key `service=oidc|RegisterClient|status=200->200|keys=$.clientSecret`).

## Evidence
Fixture `sso-oidc-register-public-client-basic`, step `task#1`, operation RegisterClient (service `oidc`), verdict `mismatch`.

Expected (recorded): HTTP 200 with `$.clientSecret` = `{{client_secret_basic}}` — the trace set's binding for this registration's issued secret.
Actual (emulator): HTTP 200 with `$.clientSecret` = `JZdcHygdCIV_MMZMc5a6IDq34DFAl1gq-msdRhqDiaxOSFgfmdI2ItEp7-YP1DmLXKjarWL3fgtDlfPZyQ5-hQeyJraWQiOiJrZXktMTc5NzY4Mjg1MyIsImFsZyI6IkhTMzg0In0` (one run's draw: 86 base64url characters of nonce+HMAC-SHA384, then the base64url of `{"kid":"key-<epoch second>","alg":"HS384"}` with no separator — the digits and random characters are that run's values, not part of any requirement).

Status matched on both sides (200 -> 200); `$.clientSecret` is the single diverging key reported, so every other modeled member of RegisterClientResponse replayed clean. affected_count 1 (`sso-oidc-register-public-client-basic#task#1`); `stub_path` empty and `owned_by` empty, so no stub issue and no open issue carries this replay key. No open issue mentions RegisterClient or clientSecret for this service (list_existing_issues query='RegisterClient' / 'clientSecret' -> none).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (`simparity-wire-aws-v1`).
2. Replay fixture `sso-oidc-register-public-client-basic`, step `task#1`: POST /client/register to the SSO OIDC endpoint with the recorded public-client registration body (`clientType` = "public", the recorded `clientName`, no authorization_code grant).
3. Compare the 200 response body against the recording: `$.clientSecret` does not match the trace set's `client_secret_basic` binding for this registration, while every other member matches.
4. Call RegisterClient again with the same body: the emulator returns yet another secret, confirming the value is a fresh per-call draw from the process-local client-secret key rather than the registration's secret.
