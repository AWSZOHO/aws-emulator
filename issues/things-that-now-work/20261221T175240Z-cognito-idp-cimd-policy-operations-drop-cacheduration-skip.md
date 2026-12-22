Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-cimd-policy-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-cimd-policy-lifecycle cognito-idp-cimd-policy-update-and-metadata-urls cognito-idp-describe-cimd-policy-id-constraint-violations cognito-idp-cimd-policy-list-page-size-bounds cognito-idp-cimd-invalidate-uncached-url-accepted
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateCIMDPolicy|2xx->2xx|$.CIMDPolicy.CacheDuration
Issue-Key: cognito-idp|DescribeCIMDPolicy|2xx->2xx|$.CIMDPolicy.CacheDuration
Issue-Key: cognito-idp|ListCIMDPolicies|2xx->2xx|$.CIMDPolicies[*].CacheDuration
Issue-Key: cognito-idp|DescribeCIMDPolicy|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateCIMDPolicy|4xx->4xx|$.message
Issue-Key: cognito-idp|CreateCIMDPolicy|4xx->2xx|$.__type
Issue-Key: cognito-idp|CreateCIMDPolicy|4xx->2xx|$.message
Issue-Key: cognito-idp|CreateCIMDPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateCIMDPolicy|4xx->2xx|status
Issue-Key: cognito-idp|ListCIMDPolicies|2xx->2xx|$.CIMDPolicies[*]
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 81b66621a50eb4b69d6402180ae7597a5cd40d36

# cognito-idp CIMD policy operations drop CacheDuration, skip URL-pattern validation and misword not-found

> _Note: this issue was identified against the code base at commit `81b66621a50eb4b69d6402180ae7597a5cd40d36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCIMDPolicy

## Description
The emulator's Client ID Metadata Document (CIMD) policy surface diverges from Amazon Cognito in three independent ways: the CacheDuration member is never serialized on any CIMD read or write path, CreateCIMDPolicy performs no validation of the URLPatterns it is handed (so a pattern AWS refuses is persisted and then leaks into ListCIMDPolicies), and the policy-not-found refusal carries a generic message instead of the one AWS words. 8 causes.

Cause 1 of 8: CreateCIMDPolicy omits CacheDuration from the CIMDPolicy it returns.
AWS: Smithy: CreateCIMDPolicy output CIMDPolicy -> CIMDPolicyType, whose member CacheDuration targets CacheDurationType (@range min 86400, max 31556952) and is documented "The length of time, in seconds, that Amazon Cognito caches a client metadata document that it retrieved from a URL that matches the policy." The recording shows the created policy carrying CacheDuration = 86400 when the request did not set it. Hypothesis: 86400 (the range minimum) is the service default when CacheDuration is omitted from the request; the model does not declare a @default.
Emulator: returns a CIMDPolicy with CacheDuration absent entirely ($.CIMDPolicy.CacheDuration: missing, expected 86400, got None); status 200 otherwise matches.
Why: a client that reads CacheDuration back to show or re-submit the policy's cache lifetime gets null, and an SDK round trip (describe -> modify -> update) silently drops the cache duration because it was never surfaced.
Fix: the CreateCIMDPolicy handler / CIMD policy state in the cognito-idp crate — store a CacheDuration (defaulting to 86400 when the request omits it) and serialize it on the CIMDPolicyType output.
Traces: cognito-idp-cimd-policy-lifecycle#task#3 (also cognito-idp-cimd-policy-update-and-metadata-urls#task#3, cognito-idp-describe-cimd-policy-id-constraint-violations#task#3).

Cause 2 of 8: DescribeCIMDPolicy omits CacheDuration from the policy it reads back.
AWS: Smithy: DescribeCIMDPolicy output CIMDPolicy -> CIMDPolicyType with member CacheDuration (CacheDurationType, @range 86400..31556952); the recording reads back 86400 for a policy created without an explicit CacheDuration.
Emulator: $.CIMDPolicy.CacheDuration: missing (expected 86400, got None) on an otherwise matching 200.
Why: the read path cannot be used to learn the effective cache duration, so a caller cannot verify or re-apply it.
Fix: the DescribeCIMDPolicy serializer — emit CacheDuration from the stored policy.
Traces: cognito-idp-cimd-policy-lifecycle#task#4 (also cognito-idp-describe-cimd-policy-id-constraint-violations#task#4, #task#8).

Cause 3 of 8: ListCIMDPolicies omits CacheDuration from each summary.
AWS: Smithy: ListCIMDPolicies output CIMDPolicies -> CIMDPolicySummaryListType of CIMDPolicySummaryType, which carries CacheDuration (CacheDurationType, @range 86400..31556952).
Emulator: $.CIMDPolicies[0].CacheDuration: missing (expected 86400, got None).
Why: a listing client has no cache-duration column at all, and paging over policies to find ones with a non-default duration is impossible.
Fix: the ListCIMDPolicies serializer / CIMDPolicySummaryType mapping.
Traces: cognito-idp-cimd-policy-list-page-size-bounds#task#4.

Cause 4 of 8: DescribeCIMDPolicy's not-found refusal uses a generic message.
AWS: recorded behavior only (the model declares ResourceNotFoundException for DescribeCIMDPolicy but does not fix its text). The recording refuses an absent policy with HTTP 400 and message "CIMD policy <CIMDPolicyId> does not exist in user pool <UserPoolId>." — fixed text "CIMD policy ", " does not exist in user pool " and the trailing ".", with the policy id and the user pool id taken verbatim from the request.
Emulator: same 400 and same error code, but message "CIMDPolicy does not exist." — it names neither the policy nor the pool.
Why: a client (or an operator reading logs) cannot tell which policy or which pool was missing, and any client that matches on the message text to distinguish a wrong-pool from a wrong-id request fails.
Fix: the DescribeCIMDPolicy handler's not-found path — format the message from the request's CIMDPolicyId and UserPoolId.
Traces: cognito-idp-cimd-invalidate-uncached-url-accepted#task#10 (also cognito-idp-cimd-policy-lifecycle#task#11, cognito-idp-cimd-policy-update-and-metadata-urls#task#12, cognito-idp-describe-cimd-policy-id-constraint-violations#task#5).

Cause 5 of 8: UpdateCIMDPolicy's not-found refusal uses the same generic message.
AWS: recorded behavior only; HTTP 400 with message "CIMD policy <CIMDPolicyId> does not exist in user pool <UserPoolId>." — same fixed text, same two request-supplied values.
Emulator: 400 with "CIMDPolicy does not exist."
Why: identical to cause 4 on the write path — the refusal does not identify the resource it could not find.
Fix: the UpdateCIMDPolicy handler's not-found path (share the formatter with DescribeCIMDPolicy).
Traces: cognito-idp-cimd-policy-update-and-metadata-urls#task#14.

Cause 6 of 8: CreateCIMDPolicy accepts a URL pattern AWS refuses.
AWS: Smithy: CreateCIMDPolicy.URLPatterns is required, URLPatternListType (@length 1..5) of URLPatternType (@length 12..256, @pattern ^https://[!$-;=@-\[\]_a-z~]+$). Beyond that character-level constraint the recording shows AWS applying a semantic check on wildcard placement and refusing with HTTP 400, __type InvalidParameterException and message "'<url-pattern>' is not a valid CIMD policy URL pattern" — fixed text "' is not a valid CIMD policy URL pattern" with the offending pattern quoted verbatim from the request (the recorded run used a pattern with a wildcard in both the host and the path).
Emulator: answers 200 and creates the policy (status: expected 400, got 200; $.__type, $.message and x-amzn-errortype all missing).
Why: a client that relies on the service to reject an unusable CIMD URL pattern gets a policy that looks configured but matches nothing, and the refusal it tests its error handling against never arrives.
Fix: CreateCIMDPolicy's validation — validate each URLPatterns entry (character class and wildcard placement) before persisting, and refuse with InvalidParameterException.
Traces: cognito-idp-cimd-policy-lifecycle#task#8.

Cause 7 of 8: ListCIMDPolicies returns the policy whose creation should have been refused.
AWS: recorded behavior only — because the create in cause 6 is refused, the subsequent listing contains only the policies AWS accepted.
Emulator: $.CIMDPolicies[1]: extra — a summary for the policy created from the refused request is present in the listing (status 200 both sides).
Why: the user pool's policy set permanently contains a policy AWS would never have created, so every later read, page and count over CIMD policies in that pool is wrong.
Fix: follows from cause 6 — reject before writing to the CIMD policy state so nothing is persisted.
Traces: cognito-idp-cimd-policy-lifecycle#task#9.

Cause 8 of 8: the leaked policy is still listed after the pool's policies are re-read later in the flow.
AWS: recorded behavior only — the listing at this point contains only the accepted policies.
Emulator: $.CIMDPolicies[0]: extra — the same leaked summary is returned, now at index 0 after the legitimate policy is deleted, confirming it is persisted state and not a transient response artifact.
Why: the surplus entry shifts every index in the list, so a client indexing or paging the listing reads the wrong policy.
Fix: same component as cause 7 — the CIMD policy state must not contain the refused policy.
Traces: cognito-idp-cimd-policy-lifecycle#task#12.

No open issue carries any of these replay keys (the replay reports owned_by empty for all eight clusters) and no open issue mentions CIMD policies.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 3982 steps, 142 mismatched).

Cause 1 — cognito-idp-cimd-policy-lifecycle#task#3, CreateCIMDPolicy, 200 vs 200: $.CIMDPolicy.CacheDuration: missing (expected 86400, got None). Cluster of 3.
Cause 2 — cognito-idp-cimd-policy-lifecycle#task#4, DescribeCIMDPolicy, 200 vs 200: $.CIMDPolicy.CacheDuration: missing (expected 86400, got None). Cluster of 3.
Cause 3 — cognito-idp-cimd-policy-list-page-size-bounds#task#4, ListCIMDPolicies, 200 vs 200: $.CIMDPolicies[0].CacheDuration: missing (expected 86400, got None).
Cause 4 — cognito-idp-cimd-invalidate-uncached-url-accepted#task#10, DescribeCIMDPolicy, 400 vs 400: $.message: value_mismatch (expected 'CIMD policy 31f369186ced4e719af85466ed32b632 does not exist in user pool us-west-2_d77ea01a8.', got 'CIMDPolicy does not exist.'). Cluster of 4.
Cause 5 — cognito-idp-cimd-policy-update-and-metadata-urls#task#14, UpdateCIMDPolicy, 400 vs 400: $.message: value_mismatch (expected 'CIMD policy beff1ce2dfce4b6eb337e3a05504f454 does not exist in user pool us-west-2_a209a5c71.', got 'CIMDPolicy does not exist.').
Cause 6 — cognito-idp-cimd-policy-lifecycle#task#8, CreateCIMDPolicy: status: expected 400, got 200; $.__type: missing (expected 'InvalidParameterException'); $.message: missing (expected "'https://*.example.com/*/metadata.json' is not a valid CIMD policy URL pattern"); $headers.x-amzn-errortype: missing.
Cause 7 — cognito-idp-cimd-policy-lifecycle#task#9, ListCIMDPolicies, 200 vs 200: $.CIMDPolicies[1]: extra (expected None, got a summary for the policy created by the step that should have been refused).
Cause 8 — cognito-idp-cimd-policy-lifecycle#task#12, ListCIMDPolicies, 200 vs 200: $.CIMDPolicies[0]: extra (same leaked policy, still present).

(The ids, pool ids, policy names and timestamps above are this run's values; the requirement is the template, not the literals.)

## Steps to Reproduce
1. git_clone() then replay_wire_corpus() against the built emulator.
2. Cause 1-3: replay cognito-idp-cimd-policy-lifecycle#task#3 and #task#4 and cognito-idp-cimd-policy-list-page-size-bounds#task#4 — CreateCIMDPolicy a policy without CacheDuration, then DescribeCIMDPolicy and ListCIMDPolicies it: CacheDuration is absent from all three responses instead of 86400.
3. Cause 4-5: replay cognito-idp-cimd-invalidate-uncached-url-accepted#task#10 and cognito-idp-cimd-policy-update-and-metadata-urls#task#14 — DescribeCIMDPolicy / UpdateCIMDPolicy with a CIMDPolicyId that does not exist in the pool: the 400's message is 'CIMDPolicy does not exist.' instead of 'CIMD policy <id> does not exist in user pool <poolId>.'
4. Cause 6-8: replay cognito-idp-cimd-policy-lifecycle#task#8, then #task#9 and #task#12 — CreateCIMDPolicy with a URLPatterns entry whose wildcard placement AWS refuses returns 200, and the resulting policy then appears in every later ListCIMDPolicies for that pool.
