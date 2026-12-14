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
Issue-Commit: 3081286dbf8618deea52076d51fbd550ba1ed82b

# oidc RegisterClient vends a clientSecret the recorded registration secret does not match

> _Note: this issue was identified against the code base at commit `3081286dbf8618deea52076d51fbd550ba1ed82b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
One cause (Cause 1 of 1): the `clientSecret` member IAM Identity Center OIDC vends from RegisterClient is minted in a form the recorded registration secret does not match, so the 200 response body diverges on $.clientSecret while every other member of the response agrees.

AWS: recorded behavior only for the VALUE's form — the model constrains it not at all. `smithy_query(query="shape", shape="ClientSecret")` on services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json gives `com.amazonaws.ssooidc#ClientSecret` = plain string with `smithy.api#sensitive` and NO @length/@pattern, and `RegisterClient` (POST /client/register, success 200) models `clientSecret` as an optional output member beside `clientId`, `clientIdIssuedAt`, `clientSecretExpiresAt`, `authorizationEndpoint`, `tokenEndpoint`. The only wire-level statement of the form a registration secret takes is this service's own model examples, where a RegisterClient-issued pair is replayed into CreateToken (`com.amazonaws.ssooidc#CreateToken`, `smithy.api#examples`, title "Call OAuth/OIDC /token endpoint for Device Code grant with Secret authentication"): clientId `_yzkThXVzLWVhc3QtMQEXAMPLECLIENTID`, clientSecret `VERYLONGSECRETeyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0` — a long opaque secret whose tail is the base64url of a compact-JWS protected header `{"kid":"key-<epoch-seconds>","alg":"HS384"}`. The replayed step records HTTP 200 and the registration secret of that response as the corpus value `{{client_secret_basic}}`; the status (200) and the member set are NOT in dispute, only the value of $.clientSecret.

Emulator: answers HTTP 200 with the right members but a $.clientSecret the recorded expectation for that member does not accept. Replay reports `$.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'XpU65NgAvMRQk0tnmRCJlfsPYeiYYV8Uczer9K4wdY9AlGrUO3SfNOcjHUp8cs2iOW1mobkMOnKRw7Y0w66jpAeyJraWQiOiJrZXktMTc5NzIzODc5NiIsImFsZyI6IkhTMzg0In0')`. The value the emulator mints is fully determined by its own minter: exactly 86 base64url characters encoding a 16-byte nonce followed by a 48-byte HMAC-SHA384 authenticator, then exactly 51 base64url characters encoding the protected header `{"kid":"key-<epoch second the emulator PROCESS minted its key>","alg":"HS384"}` — a 137-character value in total, with `kid` drawn from the replay run's own clock rather than naming a service key. In the recorded value the generated entropy is a per-run value and is not a requirement; what IS the emulator's own choice, and what a consumer reads, is the LAYOUT (how long each segment is, which segment carries the protected header, and that the header is appended with no separator) and the `kid` form the header names its key by.

Why: a client persists the pair RegisterClient hands back and presents it verbatim to CreateToken/CreateTokenWithIAM as `clientSecret` (the model: "This value should come from the persisted result of the RegisterClient API"), and tooling that reads a persisted IAM Identity Center registration recognises the credential by exactly this form. A secret whose form the recorded registration does not match is one a recorded client-secret flow cannot be replayed against: a caller driving register -> device-authorize -> token against the emulator gets a credential structurally unlike the one AWS vends, so anything that inspects or round-trips the persisted secret (the corpus's own later steps, an SSO cache written by the CLI) diverges even though every status code on the path is 200.

Hypothesis: the corpus's `{{client_secret_basic}}` binding carries a declared form for a registration secret, and it is the emulator-chosen parts of the value — the per-process `kid` (`key-<epoch second of this process>`) and/or the fixed 86+51 character segmentation with the header glued to the tail — that fail it, not the random bytes, which no replay can reproduce. The model's recorded example is the only published statement of that form and is what the minter should be reconciled against.

Fix: the registration-secret minter in this service's state, not the handler's control flow — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs (`ClientSecretKey::mint_secret` / `draw_secret`, the segment widths `CLIENT_SECRET_NONCE_BYTES` / `CLIENT_SECRET_AUTHENTICATOR_BYTES`, and `ClientSecretKey::protected_header`'s `kid`), reached from services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/register_client.rs where `store.mint_client_credentials(&region, now)` fills `RegisterClientOutput.client_secret`. No open issue covers this: the open list carries cognito-idp/iam/sts/cloudformation OIDC findings only, none of them against the sso-oidc (`oidc`) service or RegisterClient.

Traces: sso-oidc-register-public-client-basic#task#1 (RegisterClient, verdict mismatch, expected 200 / actual 200, divergence key `service=oidc|RegisterClient|status=200->200|keys=$.clientSecret`).

## Evidence
Replay cluster (trace set simparity-wire-aws-v1): fixture `sso-oidc-register-public-client-basic`, step `task#1`, service `oidc`, operation `RegisterClient`, verdict `mismatch`, expected_status 200, actual_status 200, affected_count 1.

Detail, verbatim: `$.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'XpU65NgAvMRQk0tnmRCJlfsPYeiYYV8Uczer9K4wdY9AlGrUO3SfNOcjHUp8cs2iOW1mobkMOnKRw7Y0w66jpAeyJraWQiOiJrZXktMTc5NzIzODc5NiIsImFsZyI6IkhTMzg0In0')`.

Expected (AWS, recorded form, from com.amazonaws.ssooidc#CreateToken smithy.api#examples): clientSecret of a RegisterClient-issued pair looks like `VERYLONGSECRETeyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0` — opaque secret + base64url of `{"kid":"key-<epoch-seconds>","alg":"HS384"}`. Fixed text of that form: the `kid`/`alg` header members and the `key-` prefix; variable parts: the secret material and the epoch second naming the key.

Actual (emulator): 86 base64url chars (16-byte nonce + 48-byte HMAC-SHA384 authenticator, services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs:197-220) + 51 base64url chars of `{"kid":"key-1797238796","alg":"HS384"}` (same file, :228-233), where `key-1797238796` is the epoch second of the replay process (ClientSecretKey::new, :176-181). Status 200 and the response member set match; only $.clientSecret diverges.

Not in dispute and NOT filed: the generated entropy inside the secret and the specific epoch second in `kid` are per-run values no replay reproduces.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus: `replay_wire_corpus()` against trace set `simparity-wire-aws-v1`.
2. The step `sso-oidc-register-public-client-basic#task#1` POSTs `/client/register` to the `oidc` (sso-oidc) endpoint with a public-client registration (`clientType: "public"`, a `clientName`, no authorization_code grant).
3. The emulator answers HTTP 200; compare the response body against the recorded one.
4. $.clientSecret diverges: the recorded registration secret (corpus value `{{client_secret_basic}}`) is not matched by the value the emulator mints (86 base64url chars of nonce+HMAC-SHA384 then 51 base64url chars of `{"kid":"key-<process epoch second>","alg":"HS384"}`). Every other member — clientId, clientIdIssuedAt, clientSecretExpiresAt and the absent authorizationEndpoint/tokenEndpoint — agrees, and the status is the recorded 200.
5. Cross-check the recorded form with `smithy_query(query="shape", shape="ClientSecret", model_path="services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json")` (no constraints) and the `smithy.api#examples` on `com.amazonaws.ssooidc#CreateToken`, whose clientId/clientSecret are a RegisterClient-issued pair.
