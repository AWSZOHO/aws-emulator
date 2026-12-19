Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-provisioned-limit-round-trip
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-provisioned-limit-round-trip cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|$.Limit
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|status
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: fbd37b01a82f2635fbd3de2eeded9fddd4e6a6bb

# cognito-idp: 2 net-new causes — UpdateProvisionedLimit refuses a valid API_CATEGORY limit update, and InitiatePointInTimeRecovery never answers

> _Note: this issue was identified against the code base at commit `fbd37b01a82f2635fbd3de2eeded9fddd4e6a6bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
Two net-new root causes on the cognito-idp account-level control plane. Both are net-new: neither is blocked by an unimplemented-operation stub, and neither is carried by any open issue (the open cognito-idp issues cover not-found error codes, validation-message pattern echoing, CreateUserPool/Client validation, admin/self-service session state, managed-login branding and UI customization, user-pool domains, GetDerivedToken and WebAuthn registration — none of them touch provisioned limits or point-in-time recovery). A fixer must close BOTH causes below before submitting.

=== Cause 1 of 2: UpdateProvisionedLimit rejects a well-formed API_CATEGORY limit update with HTTP 400 and serves no Limit ===

AWS: Smithy: UpdateProvisionedLimit input = { LimitDefinition: LimitDefinitionType (required), RequestedLimitValue: IntegerType (required, default 0) }; LimitDefinitionType = { LimitClass: LimitClass (required enum; 'For API rate limits, this is API_CATEGORY'), Attributes: StringToStringMapType (required; 'specify the Category key with a value like UserAuthentication or UserCreation') }. Output UpdateProvisionedLimitResponse.Limit is a REQUIRED LimitType = { LimitDefinition (required), ProvisionedLimitValue (required integer, 'the rate that Amazon Cognito currently enforces for your account', in RPS), FreeLimitValue (required integer, 'the default (free) limit value ... included at no additional cost') }. Modeled errors: InvalidParameterException 400, ServiceQuotaExceededException 400, NotAuthorizedException 403, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500. So a request that names a valid LimitClass (API_CATEGORY) with an Attributes map carrying a valid Category and a RequestedLimitValue inside the account's quota is accepted: AWS answers 200 and echoes the whole LimitType — the same LimitDefinition that was submitted, ProvisionedLimitValue set to the now-enforced rate, and FreeLimitValue set to the free-tier rate for that API category. The recorded response is exactly that 200 shape (LimitDefinition { LimitClass API_CATEGORY, Attributes { Category: <the submitted category> } }, ProvisionedLimitValue and FreeLimitValue both the integer RPS rate for that category). None of the modeled 400s applies to a request of that form: nothing in it violates a member constraint, and the requested value is not above the account quota.

Emulator: the same request is refused with HTTP 400 instead of 200, and the response body carries no Limit member at all ('$.Limit: missing (expected {FreeLimitValue, LimitDefinition {Attributes {Category}, LimitClass API_CATEGORY}, ProvisionedLimitValue}, got None)'). The emulator treats a valid API_CATEGORY provisioned-limit update as a client error, so the write never lands and nothing is echoed back.

Why: a client that provisions account-level Cognito API rate limits can never raise one. The first write of a provision-then-read round trip fails, so the SDK surfaces a client-side 400 for a request AWS accepts, and every later DescribeProvisionedLimit/ListProvisionedLimits read still shows the free-tier rate. Code that branches on ServiceQuotaExceededException vs success cannot distinguish 'over quota' from 'this emulator refuses all limit updates', because the refusal is a generic 400 with no Limit and no modeled discriminator the caller can act on.

Fix: the UpdateProvisionedLimit handler and its input validation — a request carrying LimitClass=API_CATEGORY with a required Attributes map must be accepted rather than rejected — plus the account-level provisioned-limit state that must record the requested value as ProvisionedLimitValue and serve the per-category FreeLimitValue, and the serializer that must emit the required Limit/LimitType member on the 200.

Traces: cognito-idp-provisioned-limit-round-trip#task#2 (UpdateProvisionedLimit, expected 200, got 400).

=== Cause 2 of 2: InitiatePointInTimeRecovery never returns a response at all ===

AWS: Smithy: InitiatePointInTimeRecovery input = { UserPoolId: UserPoolIdType (required, @length 1..55, @pattern ^[\\w-]+_[0-9a-zA-Z]+$), RestoreTimestamp: DateType (required timestamp) }; output Restoration: RestorationType = { RestoreId (@length 36, uuid @pattern), RestoreStatus (enum; the documented initial value is PREVIEW_GENERATING — 'Amazon Cognito is generating the recovery preview ... Write operations in the user pool are paused'), RestoreTimestamp, TriggerTimestamp, RestorePreview }. Modeled errors: ConcurrentModificationException 400, InvalidParameterException 400, LimitExceededException 400, OperationNotEnabledException 400, FeatureUnavailableInTierException 403, NotAuthorizedException 403, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500. Whichever way the request goes, AWS ANSWERS it promptly and synchronously: either a 200 carrying Restoration with a freshly minted RestoreId and a RestoreStatus (the preview is generated asynchronously, the call that starts it is not), or one of the modeled errors — OperationNotEnabledException when point-in-time recovery is not enabled for the pool, FeatureUnavailableInTierException when the pool's feature tier does not include it. There is no outcome in which the operation simply does not respond.

Emulator: the call produces no response whatsoever. The replayed step records no status at all (actual status None against the recorded step, verdict mismatch, detail '$: fixture budget 600s spent'): the request was issued and the emulator had not answered when the fixture's entire 600-second budget was consumed, so the remainder of the cancel-then-restore fixture — the CancelPointInTimeRecovery and the subsequent restore it sets up — never executed.

Why: an SDK call to InitiatePointInTimeRecovery hangs until the client's own socket/attempt timeout fires, rather than failing fast with a modeled, retryable error. A caller gets a timeout exception with no error code instead of the OperationNotEnabledException/FeatureUnavailableInTierException that would tell it the feature is unavailable, so it cannot branch on the condition, and a single such request stalls a whole workflow instead of letting it degrade. Because the whole fixture is consumed, no point-in-time-recovery behavior downstream of initiation is exercised at all.

Fix: the InitiatePointInTimeRecovery handler — it must terminate and answer every request, serving either the modeled 200 Restoration (RestoreId, RestoreStatus, RestoreTimestamp, TriggerTimestamp) or one of the operation's modeled errors when recovery cannot be started, instead of blocking the connection. Hypothesis: the handler waits on preview generation that never completes, which is why no status is ever written; the preview must be generated out of band from the request that initiates it.

Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4 (InitiatePointInTimeRecovery, no response within the 600s fixture budget).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200; 3982 steps, 3771 passed, score 94.7%). Two divergence clusters are net-new (empty stub_path, empty owned_by); every other cluster in the run is already owned by an open issue.

Cause 1 — fixture cognito-idp-provisioned-limit-round-trip, step task#2, operation UpdateProvisionedLimit, verdict mismatch:
  expected status 200, actual status 400
  $.Limit: missing (expected {'FreeLimitValue': <free-tier RPS for the category>, 'LimitDefinition': {'Attributes': {'Category': <submitted category>}, 'LimitClass': 'API_CATEGORY'}, 'ProvisionedLimitValue': <requested RPS>}, got None)
  (the recorded run of this step shows FreeLimitValue 120 / ProvisionedLimitValue 120 for Category 'UserRead'; those integers are that run's values filling the template, the requirement is the 200 + required LimitType shape.)
  Smithy cited: UpdateProvisionedLimit input LimitDefinition/RequestedLimitValue both @required; output member Limit @required, target LimitType with LimitDefinition/ProvisionedLimitValue/FreeLimitValue all @required; errors InvalidParameterException(400), ServiceQuotaExceededException(400), NotAuthorizedException(403), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500).

Cause 2 — fixture cognito-idp-point-in-time-recovery-cancel-then-restore, step task#4, operation InitiatePointInTimeRecovery, verdict mismatch:
  expected status from the recording, actual status None
  $: fixture budget 600s spent (no response bytes; the step never completed, and the fixture's remaining steps did not run)
  Smithy cited: InitiatePointInTimeRecovery input UserPoolId @required @length(1,55) @pattern(^[\\w-]+_[0-9a-zA-Z]+$) and RestoreTimestamp @required; output Restoration -> RestorationType {RestoreId @length(36,36) uuid pattern, RestoreStatus (initial documented value PREVIEW_GENERATING), RestoreTimestamp, TriggerTimestamp, RestorePreview}; errors ConcurrentModificationException(400), InvalidParameterException(400), LimitExceededException(400), OperationNotEnabledException(400), FeatureUnavailableInTierException(403), NotAuthorizedException(403), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500) — every modeled outcome is a prompt response.

## Steps to Reproduce
Cause 1 (UpdateProvisionedLimit):
1. Point an AWS SDK/CLI client for cognito-idp at the emulator's data listener.
2. Call UpdateProvisionedLimit with LimitDefinition={LimitClass:'API_CATEGORY', Attributes:{'Category':'UserRead'}} and RequestedLimitValue set to an RPS inside the account quota (the recorded fixture uses 120).
3. Observe HTTP 400 with no Limit member in the body. AWS answers HTTP 200 with Limit = {LimitDefinition: the submitted definition, ProvisionedLimitValue: the requested RPS, FreeLimitValue: the category's free-tier RPS}.
4. Equivalent replay: replay fixture cognito-idp-provisioned-limit-round-trip and inspect step task#2.

Cause 2 (InitiatePointInTimeRecovery):
1. Create a user pool against the emulator and note its UserPoolId.
2. Call InitiatePointInTimeRecovery with that UserPoolId and a RestoreTimestamp in the past.
3. Observe that the call never returns: no HTTP status, no body, the connection stays open until the client's own timeout. AWS answers promptly with either 200 + Restoration (RestoreId, RestoreStatus PREVIEW_GENERATING, RestoreTimestamp, TriggerTimestamp) or a modeled error such as OperationNotEnabledException (400) / FeatureUnavailableInTierException (403).
4. Equivalent replay: replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore and inspect step task#4 — the step consumes the whole 600s fixture budget and the fixture's later cancel/restore steps never run.
