Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__s3.browser-managed-policy-read-at-create-outlives-its-s3-object bedrock-agentcore__bedrock-agentcore-control__s3.start-browser-session-recommended-policy-missing-s3-object-rejected bedrock-agentcore__bedrock-agentcore-control__s3.create-agent-runtime-code-version-id-the-object-never-had-rejected bedrock-agentcore__bedrock-agentcore-control__s3.gateway-smithy-target-from-s3-object-serves-its-operation-as-tool bedrock-agentcore__bedrock-agentcore-control__s3.runtime-session-keeps-its-code-build-across-update-until-stopped
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.browser-managed-policy-read-at-create-outlives-its-s3-object|run#22|AssertionError|assert session.get("enterprisePolicies") == policies, (
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.start-browser-session-recommended-policy-missing-s3-object-rejected|_refused#16|AssertionError|raise AssertionError(f"expected StartBrowserSession to be refused; it returned {answer!r}")
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.create-agent-runtime-code-version-id-the-object-never-had-rejected|run#33|AssertionError|assert (code, msg) == ("ValidationException", expected), (
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.gateway-smithy-target-from-s3-object-serves-its-operation-as-tool|run#36|AssertionError|assert names == [tool], f"tools/list advertised {names!r}, expected the model's one operation {tool!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.runtime-session-keeps-its-code-build-across-update-until-stopped|run#37|AssertionError|assert got == "first-build", (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.s3#AmazonS3
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__bedrock-agentcore-control__s3: 5 net-new causes — session enterprisePolicies are dropped, a missing policy object is accepted, an S3 versionId refusal is mis-worded, a Smithy target advertises no tool, and a running session picks up a replaced code build

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
Five independent root causes where AgentCore resources read their configuration from S3.

Cause 1 of 5: a session's managed enterprise policy is not recorded on the session.
AWS: recorded behavior only — StartBrowserSession reads the managed policy object at create time and the session reports it, e.g. enterprisePolicies [{'type': 'MANAGED', 'location': {'s3': {'bucket': <bucket>, 'prefix': <key>}}}], and keeps reporting it after the S3 object is deleted (the read happened at create).
Emulator: the session carries enterprisePolicies None.
Why: a client cannot see which policy a session was started under; the "read at create outlives the object" contract is unobservable.
Fix: the StartBrowserSession handler's enterprise-policy capture and the GetBrowserSession projection.
Traces: bedrock-agentcore__bedrock-agentcore-control__s3.browser-managed-policy-read-at-create-outlives-its-s3-object.

Cause 2 of 5: a recommended-policy object that is absent from the bucket is accepted.
AWS: recorded behavior only — StartBrowserSession naming a policy object that does not exist is refused and no session is created.
Emulator: the session starts and returns a sessionId.
Why: a typo'd policy key yields a running session with no policy instead of the refusal AWS gives.
Fix: StartBrowserSession's policy-object resolution.
Traces: bedrock-agentcore__bedrock-agentcore-control__s3.start-browser-session-recommended-policy-missing-s3-object-rejected.

Cause 3 of 5: CreateAgentRuntime's refusal for a versionId the object never had says the object is missing.
AWS: recorded behavior only — when the bucket/key exists but the supplied S3 versionId was never a version of that object, the refusal names the version, not the object; "S3 object not found in bucket" is the wording for an absent object and misdescribes this case.
Emulator: ValidationException 'S3 object not found in bucket'.
Why: a caller debugging a bad versionId is told its key is wrong, and the two distinct failures are indistinguishable.
Fix: the CreateAgentRuntime code-location resolution's version branch and its message.
Traces: bedrock-agentcore__bedrock-agentcore-control__s3.create-agent-runtime-code-version-id-the-object-never-had-rejected.

Cause 4 of 5: a gateway target built from a Smithy model in S3 advertises no tool.
AWS: recorded behavior only — tools/list advertises the model's operation as a tool (recorded: 'controlreader___GetGateway').
Emulator: tools/list advertises [].
Why: the Smithy-target feature is unusable — no client can discover or call the modelled operation.
Fix: the gateway's Smithy-model target parsing / tool-spec projection.
Traces: bedrock-agentcore__bedrock-agentcore-control__s3.gateway-smithy-target-from-s3-object-serves-its-operation-as-tool.

Cause 5 of 5: a running runtime session picks up a code build replaced mid-session.
AWS: recorded behavior only — a session started before an UpdateAgentRuntime keeps the code build it started on until it is stopped; it answers 'first-build'.
Emulator: the already-started session answered 'second-build'.
Why: in-flight sessions change behavior under a deploy, breaking the isolation a client relies on when rolling out new code.
Fix: the runtime session's pinning of its code build in state.
Traces: bedrock-agentcore__bedrock-agentcore-control__s3.runtime-session-keeps-its-code-build-across-update-until-stopped.

## Evidence
Cause 1 — "the session carries enterprisePolicies None, expected [{'type': 'MANAGED', 'location': {'s3': {'bucket': <bucket>, 'prefix': 'chromium/managed/lockdown.json'}}}]".
Cause 2 — "expected StartBrowserSession to be refused; it returned '1a280642b1b0000000000000001'".
Cause 3 — "CreateAgentRuntime with a versionId the object never had answered 'ValidationException': 'S3 object not found in bucket'".
Cause 4 — "tools/list advertised [], expected the model's one operation 'controlreader___GetGateway'".
Cause 5 — "the session started before the update switched code mid-session and answered 'second-build'".

## Steps to Reproduce
1. Put a managed policy object in S3, StartBrowserSession naming it, GetBrowserSession and read enterprisePolicies; delete the object and read again (cause 1).
2. StartBrowserSession naming a policy key that does not exist (cause 2).
3. CreateAgentRuntime with an S3 code location whose versionId was never a version of the existing object (cause 3).
4. Put a Smithy model in S3, create a gateway target from it, call tools/list (cause 4).
5. Start a runtime session, UpdateAgentRuntime to a second build, then invoke the already-started session (cause 5).
