Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__s3.browser-session-policy-read-as-caller-bucket-deny-rejected bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected bedrock-agentcore__s3.browser-session-policy-object-absent-from-bucket-rejected bedrock-agentcore__s3.browser-session-policy-version-id-reads-noncurrent-version bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied
Issue-Key: bedrock-agentcore__s3.browser-session-policy-read-as-caller-bucket-deny-rejected|_error#19|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected|_refused#17|AssertionError|raise AssertionError(f"the session start was expected to be refused, AWS answered {out!r}")
Issue-Key: bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected|_refused#7|AssertionError|raise AssertionError(f"the session start was expected to be refused, AWS answered {out!r}")
Issue-Key: bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected|_error#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-agentcore__s3.browser-session-policy-object-absent-from-bucket-rejected|_error#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-agentcore__s3.browser-session-policy-version-id-reads-noncurrent-version|_error#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied|run#34|AssertionError|assert error is not None, f"a role without S3 access still ran the skill: {len(events)} events"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.s3#AmazonS3
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__s3: browser sessions and the agent harness never really read their S3 objects — bucket denials, size caps, absent objects and versionId are all ignored (5 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
Five independent root causes: the S3 objects a browser session or an agent harness is configured with are not fetched as the caller, not size-checked, not required to exist and not version-pinned.

Cause 1 of 5: the policy/extension object is not read as the caller, so a bucket policy denying the caller is ignored.
AWS: recorded behavior only — StartBrowserSession reads the configured S3 object with the caller's authority; when the bucket policy denies that read the session start is refused.
Emulator: the session starts and returns a sessionId.
Why: a client with no access to the object gets a running session configured from data it cannot read; the authorization boundary between the caller and the object is absent. This is a security-relevant divergence.
Fix: the S3 read in the StartBrowserSession policy/extension resolution (it must be performed as the caller and its denial surfaced).
Traces: bedrock-agentcore__s3.browser-session-policy-read-as-caller-bucket-deny-rejected, bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected.

Cause 2 of 5: the object's size cap is not enforced.
AWS: recorded behavior only — an extension zip past 10 MiB and a session policy file past 5 MiB are refused and no session starts.
Emulator: the session starts (HTTP 200 with a sessionId and stream endpoints).
Why: oversize configuration is accepted here and refused in production, and the session claims to carry data that could not have been loaded.
Fix: the size check in the StartBrowserSession policy/extension resolution.
Traces: bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected, bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected.

Cause 3 of 5: a policy object absent from the bucket is accepted.
AWS: recorded behavior only — a session naming a key that does not exist is refused.
Emulator: the session starts.
Why: a typo'd key silently produces an unpoliced session.
Fix: the object-existence check in the StartBrowserSession policy resolution.
Traces: bedrock-agentcore__s3.browser-session-policy-object-absent-from-bucket-rejected.

Cause 4 of 5: a policy location's versionId is not honoured.
AWS: recorded behavior only — a policy location carrying an S3 versionId reads that noncurrent version, not the current object.
Emulator: the session start is accepted but the version is not used; the check's refusal/selection expectation is not met.
Why: a client pinning a policy version gets whatever the current object holds, so a rollback or pinned deployment silently serves the wrong policy.
Fix: the versionId argument of the S3 read in the policy resolution.
Traces: bedrock-agentcore__s3.browser-session-policy-version-id-reads-noncurrent-version.

Cause 5 of 5: an agent harness skill is fetched from S3 even though the execution role is denied that read.
AWS: recorded behavior only — the skill is fetched with the agent's execution role; when that role is denied s3:GetObject the skill does not run.
Emulator: "a role without S3 access still ran the skill: 5 events".
Why: an agent executes code it had no permission to fetch — the execution role's S3 scope is not enforced. Security-relevant.
Fix: the harness skill fetch (it must use the execution role's authority).
Traces: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied.

## Evidence
Causes 1-4 — "the session start was expected to be refused, AWS answered '1a2806118330000000000000002'" and "expected the call to be refused, but it succeeded: {'HTTPStatusCode': 200, 'sessionId': ..., 'streams': {...}}" for the bucket-deny, over-size, absent-object and versionId cases.
Cause 5 — "a role without S3 access still ran the skill: 5 events".

## Steps to Reproduce
1. Put a browser policy/extension object in S3 under a bucket policy that denies the caller, then StartBrowserSession naming it (cause 1).
2. Put a >10 MiB extension zip and a >5 MiB policy file and start sessions naming them (cause 2).
3. StartBrowserSession naming a key that does not exist (cause 3).
4. Version an object, pass the noncurrent versionId in the policy location and observe which version the session uses (cause 4).
5. Invoke an agent harness whose skill is an S3 object the execution role is denied (cause 5).
