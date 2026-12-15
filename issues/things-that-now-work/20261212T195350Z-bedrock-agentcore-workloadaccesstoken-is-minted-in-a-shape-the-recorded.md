Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation resource-api-key-served-to-workload resource-payment-token-request-validation workload-token-exchanged-for-user-pool-jwt
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetWorkloadAccessToken|2xx->2xx|$.workloadAccessToken
Issue-Key: bedrock-agentcore|GetWorkloadAccessTokenForJWT|2xx->2xx|$.workloadAccessToken
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: e50b3054d189cddb50c7306ce3061c7ec6b69774

# workloadAccessToken is minted in a shape the recorded AWS response does not carry (2 causes)

> _Note: this issue was identified against the code base at commit `e50b3054d189cddb50c7306ce3061c7ec6b69774`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadAccessToken

## Description
2 causes, both net-new (neither is marked blocked-by-a-stub nor owned by an open issue in this replay). Both are the SAME shared fault on the AgentCore identity plane: the single minting routine crate::state::mint_workload_access_token builds the workloadAccessToken as a dotted three-segment compact JWS with emulator-authored claims, and every operation that hands a workload access token back therefore serves a credential whose shape is not the shape the recorded AWS response carries for that member. The two causes are the two operations the corpus exercises that mint through it; they must BOTH be closed, because each is a separately-replayed response member.

Cause 1 of 2: GetWorkloadAccessToken returns a workloadAccessToken whose shape diverges from the recorded one.
AWS: Smithy: GetWorkloadAccessToken, POST /identities/GetWorkloadAccessToken, success 200; output member workloadAccessToken targets WorkloadIdentityTokenType, @required @sensitive @length 1..131072, with NO @pattern, documented as "An opaque token representing the identity of both the workload and the user." The recording asserts this member by SHAPE and not by value (the corpus reports its expectation as '<shaped-not-asserted>', because the token bytes are a per-run credential), and the emulator's value fails that shape assertion — so the recorded token is of a different shape class than a dotted three-segment JWS. Hypothesis: AWS issues this member as the single opaque blob its documentation names (no '.'-separated JWS segments, nothing a client can decode), which is why a compact-JWS value does not satisfy the recorded shape.
Emulator: 200 with $.workloadAccessToken = a signed RS256 compact JWS, `base64url(header).base64url(claims).base64url(signature)` — header {"alg":"RS256","kid":"<region>-<64 hex>","typ":"JWT"} and claims iss/aud/sub/workloadName/iat/exp/jti, with jti a zero-padded 16-hex engine sequence counter. The replay verdict is `$.workloadAccessToken: value_mismatch (expected '<shaped-not-asserted>', got 'eyJhbGciOiJSUzI1NiIs...')`. The per-run token bytes are NOT the requirement; the structural class of the value is.
Why: a client relying on AWS's behavior treats this member as opaque and only presents it back, but a client (or a conformance test, or a middleware that inspects bearer credentials) that distinguishes an AWS workload access token from a JWT sees a decodable JWT here. Anything that keys off the shape — "is this a JWT, and if so verify it against a published JWKS" — takes a branch against the emulator it never takes against AWS, and the emulator additionally exposes internal state (the issuance sequence counter in jti, the signing key id) in a member AWS discloses nothing through.
Fix: the identity plane's single token minter — crate::state::mint_workload_access_token and the signer it calls (signed_identity_token / WORKLOAD_ACCESS_TOKEN_HEADER_TYPE) — together with the reader that resolves a minted token back (state::workload_identity_tokens / IssuedWorkloadAccessTokens), which must keep accepting whatever form the minter is changed to. No change is needed in the GetWorkloadAccessToken handler's authorization or issuance-recording steps.
Traces: resource-api-key-provider-name-validation#task#3 (cluster also covers resource-api-key-served-to-workload#task#3 and resource-payment-token-request-validation#task#3).

Cause 2 of 2: GetWorkloadAccessTokenForJWT returns a workloadAccessToken of the same diverging shape.
AWS: Smithy: GetWorkloadAccessTokenForJWT, POST /identities/GetWorkloadAccessTokenForJWT, success 200; input userToken targets UserTokenType @required @sensitive @length 1..131072 @pattern ^[A-Za-z0-9-_=]+.[A-Za-z0-9-_=]+.[A-Za-z0-9-_=]+$ (the PRESENTED user token is modeled as three dot-separated segments), while the OUTPUT member workloadAccessToken targets WorkloadIdentityTokenType, @required @sensitive @length 1..131072, no @pattern, documented as "An opaque token representing the identity of both the workload and the user." The model deliberately constrains the inbound JWT's form and does NOT constrain the minted token's; the recording asserts the minted token by shape ('<shaped-not-asserted>') and the emulator's value fails it.
Emulator: 200 with $.workloadAccessToken again a signed RS256 compact JWS carrying iss/aud/sub/workloadName/iat/exp/jti (sub here being the user's subject claim taken from the presented token). Replay verdict: `$.workloadAccessToken: value_mismatch (expected '<shaped-not-asserted>', got 'eyJhbGciOiJSUzI1NiIs...')`.
Why: the JWT-exchange flow is the one a client reaches with a real user token in hand, so a client here holds TWO JWTs — the one it presented and the one it got back — and cannot tell the minted credential apart from a user token by shape, where against AWS the minted credential is an opaque blob. A client that mistakes the minted token for a user token and re-presents it as userToken is accepted by the emulator's input pattern and refused by AWS's.
Fix: the same single minter (crate::state::mint_workload_access_token, shared by GetWorkloadAccessToken, GetWorkloadAccessTokenForJWT and GetWorkloadAccessTokenForUserId) — fixing it in one place closes both causes, but both replay steps must be re-run because they are separate recorded responses.
Traces: workload-token-exchanged-for-user-pool-jwt#task#7 (cluster also covers workload-token-exchanged-for-user-pool-jwt#task#8).

Note on neighbouring open issues: 20261210T004344Z-bedrock-agentcore-2-net-new-causes-getworkloadaccesstokenforjwt-accepts.md reports that GetWorkloadAccessTokenForJWT ACCEPTS a tampered-signature user token — that is about validating the INBOUND userToken, not about the shape of the minted outbound workloadAccessToken, and this replay marks neither step here as owned by it. 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md covers mis-shaped values on bedrock-agentcore-CONTROL (the API-key secret ARN), a different service token.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout (301/353 steps passed; 33 divergence clusters, of which these two carry an empty owned_by and an empty stub_path).

Cause 1 — service=bedrock-agentcore|GetWorkloadAccessToken|status=200->200|keys=$.workloadAccessToken, fixture resource-api-key-provider-name-validation step task#3, expected_status 200, actual_status 200, verdict mismatch, affected_count 3 (resource-api-key-provider-name-validation#task#3, resource-api-key-served-to-workload#task#3, resource-payment-token-request-validation#task#3):
  $.workloadAccessToken: value_mismatch (expected '<shaped-not-asserted>', got 'eyJhbGciOiJSUzI1NiIsImtpZCI6InVzLXdlc3QtMi03NzVjNWZlOTVkMWQxZmRlYjFjNjEyYjNmNjhjNzczMDIxNGZkZmU2YjAxYzMyMzc1Y2E0YjRjNGM3NjZmMDM1IiwidHlwIjoiSldUIn0.<claims>.<signature>')
The emulator's header decodes to {"alg":"RS256","kid":"us-west-2-<64 hex>","typ":"JWT"} and its claims to {"iss":"https://bedrock-agentcore.us-west-2.amazonaws.com","aud":"arn:aws:bedrock-agentcore:<region>:<account>:workload-identity-directory/default/workload-identity/<workloadName>","sub":"<workloadName>","workloadName":"<workloadName>","iat":<epoch>,"exp":<epoch>,"jti":"<16 hex sequence>"}. The individual values (region, account, workload name, epochs, sequence) are per-run and are not the finding; the three-segment JWS structure is.

Cause 2 — service=bedrock-agentcore|GetWorkloadAccessTokenForJWT|status=200->200|keys=$.workloadAccessToken, fixture workload-token-exchanged-for-user-pool-jwt step task#7, expected_status 200, actual_status 200, verdict mismatch, affected_count 2 (workload-token-exchanged-for-user-pool-jwt#task#7, workload-token-exchanged-for-user-pool-jwt#task#8):
  $.workloadAccessToken: value_mismatch (expected '<shaped-not-asserted>', got 'eyJhbGciOiJSUzI1NiIsImtpZCI6InVzLXdlc3QtMi0wZGJjZjQ5NDc0MDFlNTg2OTg4OTczYTkxN2FkMzRmYTE4MzI4NWYwYWZlYzUwZWEyYjZhNzFhNjU1ZjM4MGIwIiwidHlwIjoiSldUIn0.<claims>.<signature>')
Here the claims' sub is the user-pool subject ('8c2ec095-a4d1-4719-a51e-01edfa8f11aa' in this run) rather than the workload name, confirming both responses come from the one minter.

Source of the shape: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/state.rs, mint_workload_access_token (around lines 2839-2881), whose doc comment states the token "is a SIGNED JWS in compact serialization (RFC 7515 3.1): base64url(header) '.' base64url(claims) '.' base64url(signature)" and whose claims object sets iss/aud/sub/workloadName/iat/exp/jti with jti = format!("{seq:016x}"); it is called from services/.../src/ops/get_workload_access_token.rs (handle, around lines 217-229) and from the JWT-exchange sibling. Model: WorkloadIdentityTokenType is a plain @sensitive string, @length 1..131072, with no @pattern, documented as an opaque token.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay simparity-wire-aws-v1.
2. Cause 1: replay fixture resource-api-key-provider-name-validation step task#3 (GetWorkloadAccessToken, 200). Observe $.workloadAccessToken is a dotted three-segment compact JWS (base64url header '.' base64url claims '.' base64url signature) and fails the recording's shape assertion for that member. The same divergence reproduces on resource-api-key-served-to-workload#task#3 and resource-payment-token-request-validation#task#3.
3. Cause 2: replay fixture workload-token-exchanged-for-user-pool-jwt step task#7 (GetWorkloadAccessTokenForJWT, 200) — exchange a Cognito user-pool access token for a workload access token and observe the minted $.workloadAccessToken is again a three-segment JWS, failing the same shape assertion. Reproduces again at step task#8.
4. Decode the first segment of either value to see {"alg":"RS256","kid":"<region>-<64 hex>","typ":"JWT"} and the second to see the emulator-authored iss/aud/sub/workloadName/iat/exp/jti claims; the token bytes differ every run but the structural class does not.
5. After changing crate::state::mint_workload_access_token, re-replay BOTH steps (resource-api-key-provider-name-validation#task#3 and workload-token-exchanged-for-user-pool-jwt#task#7) and confirm the plane still resolves a token it minted back to its workload identity (GetResourceApiKey / GetResourcePaymentToken on the same fixtures must keep succeeding).
