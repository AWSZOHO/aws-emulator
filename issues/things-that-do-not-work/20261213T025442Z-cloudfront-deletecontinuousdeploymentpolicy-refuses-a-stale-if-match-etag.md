Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-deleteContinuousDeploymentPolicy
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-deleteContinuousDeploymentPolicy|run#20|AssertionError|assert stale_code == "InvalidIfMatchVersion", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 7f976a4c400caa82c329faef66863aa4925a3445

# CloudFront DeleteContinuousDeploymentPolicy refuses a stale If-Match ETag with 412 PreconditionFailed instead of 400 InvalidIfMatchVersion

> _Note: this issue was identified against the code base at commit `7f976a4c400caa82c329faef66863aa4925a3445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteContinuousDeploymentPolicy

## Description
One net-new root cause in the CloudFront control plane's If-Match refusal path, grounded in a failing behavioral check under '### cloudfront' that the replay marked neither OWNED by an open issue nor ALREADY FILED behind an unimplemented scaffold stub.

Cause 1 of 1: DeleteContinuousDeploymentPolicy classifies a well-formed version token the policy never stood at as a failed precondition (412 PreconditionFailed) where AWS classifies it as an invalid If-Match version (400 InvalidIfMatchVersion).
Failing check: cloudfront.op-contract-deleteContinuousDeploymentPolicy

AWS:      Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): DeleteContinuousDeploymentPolicy = DELETE /2020-05-31/continuous-deployment-policy/{Id}, success 204; Id @httpLabel @required, IfMatch @httpHeader("If-Match"); modelled errors AccessDenied (403), ContinuousDeploymentPolicyInUse (409), InvalidArgument (400), InvalidIfMatchVersion (400, doc "The If-Match version is missing or not valid."), NoSuchContinuousDeploymentPolicy (404), PreconditionFailed (412, doc "The precondition in one or more of the request fields evaluated to false."). Recorded behavior: this operation collapses "no If-Match at all" and "an If-Match naming a version this policy never stood at" onto the SAME refusal — error code InvalidIfMatchVersion, HTTP 400, message "The If-Match version is missing or not valid for the resource." That sentence is entirely FIXED text for this error class: it interpolates no id, no ETag and no member name. The refusal is non-destructive: an independent GetContinuousDeploymentPolicy still returns the policy. 412 PreconditionFailed is reserved for the propagation condition AWS reports while the referenced staging distribution's recent changes are not yet deployed to the edge locations — not for an unknown version token. (The emulator's own fix note for the sibling operation states this reading: a token the resource never held names no version for a precondition to be evaluated against, so it is InvalidIfMatchVersion; a token the resource HAS held that is not the current one is the failed precondition, 412.)
Emulator: the same call — DeleteContinuousDeploymentPolicy on an existing policy with a well-formed ETag the policy never held — is refused with error code PreconditionFailed (HTTP 412). The ETag literal in the check is a probe value filling the template; the divergence is the error class chosen for "a version token this resource never stood at".
Why:      a client branches on exactly this distinction. 412 PreconditionFailed means an optimistic-concurrency conflict — re-read the current ETag and retry the delete — and, for this operation specifically, it is also the signal AWS uses for "the staging distribution is still propagating, retry in a while"; the check's own teardown helper retries a 412 for up to 900 s. So against the emulator a delete carrying a bogus or stale version token is read as a transient conflict and retried in a loop that can never succeed, instead of surfacing immediately as a bad If-Match (400). Code matching on the documented InvalidIfMatchVersion code string never matches at all, and the "missing or not valid for the resource" message a caller logs or asserts is never produced on this path (the emulator DOES produce it for a wholly unknown Id, so the two sibling refusals of one operation disagree).
Fix:      the If-Match validation in DeleteContinuousDeploymentPolicy's handler (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/delete_continuous_deployment_policy.rs and whatever shared If-Match comparison it calls): resolve the submitted token against the versions the policy has held — a missing token, or a token the policy never stood at, must be the modelled InvalidIfMatchVersion (400) with its fixed message, leaving the policy present; keep 412 PreconditionFailed for the held-but-superseded token and for the staging-propagation condition. The same reading was applied to DeleteFunction by the fixed issue 20261115T110550Z-cloudfront-5-net-new-causes-the-edge-ignores.md (its Cause 2), which did NOT cover this operation; applying it consistently across CloudFront's If-Match delete paths belongs in this change. Related but NOT covering, named as context only: open issue 20261209T124220Z-cloudfront-4-net-new-refusal-fidelity-causes-the.md (its Causes 3-4 are UpdateContinuousDeploymentPolicy refusal MESSAGES, not Delete's error class) and open issue 20261202T020006Z-cloudfront-reopens-deletepublickey-refuses-a-current-etag-delete.md (a CURRENT ETag being refused 412 on DeletePublicKey; here the token is stale and the wrong class is the issue).
Traces:   cloudfront.op-contract-deleteContinuousDeploymentPolicy.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 682/722 passed (94.5%); 36 mismatched, 4 errored, 0 skipped; bootstrap_signal false. Under '### cloudfront': 462/482 (96%), 20 failed — 18 carry an OWNED-by marker and none carries ALREADY FILED; this check carries neither.

[mismatch] cloudfront.op-contract-deleteContinuousDeploymentPolicy
  File "check_cloudfront_op_contract_deleteContinuousDeploymentPolicy.py", line 89, in run
    assert stale_code == "InvalidIfMatchVersion", (
  AssertionError: expected InvalidIfMatchVersion for a stale ETag, got PreconditionFailed

What PASSES before the failure, which isolates the defect:
  - CreateDistribution (disabled custom origin) + CopyDistribution(Staging=True) + CreateContinuousDeploymentPolicy with TrafficConfig={'Type':'SingleWeight','SingleWeightConfig':{'Weight':0.1}} over the staging DomainName all succeed.
  - Positive control: GetContinuousDeploymentPolicy returns the policy and its StagingDistributionDnsNames.Items equals [<staging DomainName>].
  - Error boundary #1 PASSES: DeleteContinuousDeploymentPolicy(Id='sim2real-nonexistent-cdp-id') with NO If-Match is refused with code InvalidIfMatchVersion AND the exact message "The If-Match version is missing or not valid for the resource." So the emulator already owns that code/message pair for this operation — it just does not use it for a stale token.

The diverging call: DeleteContinuousDeploymentPolicy(Id=<the live policy id>, IfMatch='E000000000000A') — a well-formed version token the policy never stood at (the literal is the check's probe value).
  Expected (AWS): HTTP 400, code InvalidIfMatchVersion, message "The If-Match version is missing or not valid for the resource." (all fixed text), and the policy left in place so an independent GetContinuousDeploymentPolicy still returns it.
  Actual (emulator): HTTP 412, code PreconditionFailed.

The check's remaining assertions (delete with the CORRECT ETag succeeds; GetContinuousDeploymentPolicy then answers 404 NoSuchContinuousDeploymentPolicy with "The specified continuous deployment policy does not exist."; re-deleting the dead Id with the once-valid ETag answers NoSuchContinuousDeploymentPolicy rather than InvalidIfMatchVersion) are not reached because the assertion above aborts the check; they must also hold after the fix.

Model facts used: Smithy com-amazonaws-cloudfront-cloudfront2020-05-31 — DeleteContinuousDeploymentPolicy (DELETE /2020-05-31/continuous-deployment-policy/{Id}, code 204; IfMatch @httpHeader('If-Match'); errors AccessDenied 403, ContinuousDeploymentPolicyInUse 409, InvalidArgument 400, InvalidIfMatchVersion 400, NoSuchContinuousDeploymentPolicy 404, PreconditionFailed 412); shape docs InvalidIfMatchVersion "The If-Match version is missing or not valid.", PreconditionFailed "The precondition in one or more of the request fields evaluated to false."

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and drive it with a botocore/boto3 'cloudfront' client.
2. CreateDistribution with a disabled, single custom-origin DistributionConfig (OriginProtocolPolicy='https-only', OriginSslProtocols=['TLSv1.2'], DefaultCacheBehavior.CachePolicyId='658327ea-f89d-4fab-a63d-7e88639e58f6'); note Distribution.Id and the ETag.
3. CopyDistribution(PrimaryDistributionId=<id>, IfMatch=<etag>, Staging=True, CallerReference=<unique>, Enabled=True); note the copy's DomainName.
4. CreateContinuousDeploymentPolicy(ContinuousDeploymentPolicyConfig={'Enabled': False, 'StagingDistributionDnsNames': {'Quantity': 1, 'Items': [<staging DomainName>]}, 'TrafficConfig': {'Type': 'SingleWeight', 'SingleWeightConfig': {'Weight': 0.1}}}); note the policy Id and ETag.
5. Control A: GetContinuousDeploymentPolicy(Id=<policy id>) returns the policy (passes today).
6. Control B: DeleteContinuousDeploymentPolicy(Id='sim2real-nonexistent-cdp-id') with no IfMatch -> 400 InvalidIfMatchVersion, message "The If-Match version is missing or not valid for the resource." (passes today).
7. The divergence: DeleteContinuousDeploymentPolicy(Id=<policy id>, IfMatch='E000000000000A') — a well-formed token the policy never held. Observed: 412 PreconditionFailed. Expected: 400 InvalidIfMatchVersion with the same fixed message as step 6, and GetContinuousDeploymentPolicy(Id=<policy id>) still returning the policy afterwards.
8. Then DeleteContinuousDeploymentPolicy(Id=<policy id>, IfMatch=<the correct ETag>) must succeed (204), GetContinuousDeploymentPolicy must answer 404 NoSuchContinuousDeploymentPolicy with "The specified continuous deployment policy does not exist.", and re-deleting that id with the once-valid ETag must answer NoSuchContinuousDeploymentPolicy — not InvalidIfMatchVersion.
9. Re-replay cloudfront.op-contract-deleteContinuousDeploymentPolicy to confirm the fix.
