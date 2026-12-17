Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.tag-keys-differing-only-in-case-are-distinct-tags bedrock-agentcore-control.tag-resource-aws-prefixed-key-rejected bedrock-agentcore-control.tag-resource-past-fifty-user-tags-rejected bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected bedrock-agentcore-control.create-memory-summary-namespace-without-session-rejected bedrock-agentcore-control.update-memory-add-summary-strategy-without-session-rejected bedrock-agentcore-control.create-evaluator-fifty-one-dimensions-rejected bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected bedrock-agentcore-control.create-gateway-rule-four-fallback-errors-rejected bedrock-agentcore-control.create-browser-untrusted-execution-role-rejected bedrock-agentcore-control.delete-gateway-without-iam-permission-denied bedrock-agentcore-control.get-agent-runtime-with-harness-id-not-found bedrock-agentcore-control.api-key-credential-provider-list-item-matches-get-after-update bedrock-agentcore-control.update-configuration-bundle-rotates-to-second-kms-key bedrock-agentcore-control.update-configuration-bundle-unknown-kms-key-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|TagResource|ValidationException
Issue-Key: bedrock-agentcore-control|ListTagsForResource|ValidationException
Issue-Key: bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected|_refusal#4|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: bedrock-agentcore-control.create-memory-summary-namespace-without-session-rejected|_create_refused#15|AssertionError|raise AssertionError(f"expected a refusal, but CreateMemory accepted {template!r}")
Issue-Key: bedrock-agentcore-control.update-memory-add-summary-strategy-without-session-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {got!r}")
Issue-Key: bedrock-agentcore-control.create-evaluator-fifty-one-dimensions-rejected|_rejection#11|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {out!r}")
Issue-Key: bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected|run#18|AssertionError|raise AssertionError(f"three S3 Files access points were accepted: {answer['status']!r}")
Issue-Key: bedrock-agentcore-control.create-gateway-rule-four-fallback-errors-rejected|_refused#30|AssertionError|raise AssertionError(f"call was accepted where a refusal was expected: {answer!r}")
Issue-Key: bedrock-agentcore-control.create-browser-untrusted-execution-role-rejected|run#8|AssertionError|raise AssertionError("CreateBrowser accepted a role whose trust policy names only Lambda")
Issue-Key: bedrock-agentcore-control|DeleteGateway|ValidationException
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|ResourceNotFoundException
Issue-Key: bedrock-agentcore-control.api-key-credential-provider-list-item-matches-get-after-update|run#17|AssertionError|assert (after["createdTime"], after["lastUpdatedTime"]) == (before["createdTime"], before["lastUpdatedTime"]), (
Issue-Key: bedrock-agentcore-control.update-configuration-bundle-rotates-to-second-kms-key|run#27|AssertionError|assert earlier.get("kmsKeyArn") == second_key, (
Issue-Key: bedrock-agentcore-control.update-configuration-bundle-unknown-kms-key-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected the update to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# bedrock-agentcore-control: 8 net-new causes — tagging APIs refuse dataset ARNs, memory/evaluator/code-interpreter/gateway-rule limits are not enforced, a gateway stuck in CREATING cannot be deleted, a harness names an unresolvable runtime, and bundle KMS updates diverge

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Eight distinct net-new root causes in the bedrock-agentcore-control control plane, all grounded in failing behavioral checks of this suite. Each must be closed before this issue is submitted.

Cause 1 of 8: TagResource / UntagResource / ListTagsForResource refuse dataset ARNs as an untaggable resource type.
AWS: Smithy — TagResource binds `resourceArn` (`@httpLabel`, `@required`) to `TaggableResourcesArn`, `@length(20..1011)`, pattern `^arn:(?:[^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:([a-z-]+/[^/]+)(?:/[a-z-]+/[^/]+)*$`, and `tags` to `TagsMap` `@length(0..50)`; the modeled errors are AccessDenied/InternalServer/ResourceNotFound/ServiceQuotaExceeded/Throttling/ValidationException and the success is HTTP 204. A dataset ARN (`arn:aws:bedrock-agentcore:<region>:<account>:dataset/<id>`) satisfies that pattern, and CreateDataset itself accepts `tags`, so datasets are a taggable resource type. Recorded behavior: tagging a dataset succeeds; tag keys differing only in letter case are stored as distinct tags; a key with the reserved `aws:` prefix in any letter case is refused `BadRequestException` with AWS's reserved-prefix message while a key that merely begins with the letters `aws` is accepted; and going past 50 user tags is refused.
Emulator: every tagging call against a dataset ARN answers `ValidationException` with `resourceArn: tagging is not supported for this resource type` — TagResource and ListTagsForResource both, so the resource-type allow-list in the tagging path omits `dataset`.
Why: no tag-based cost allocation, access control or inventory works against datasets at all; a client receives a 400 for an operation AWS answers 204/200, and the three tag-semantics rules above (case-sensitivity, reserved prefix, 50-tag ceiling) can never be exercised.
Fix: the taggable-resource-type resolution shared by the TagResource/UntagResource/ListTagsForResource handlers, plus the tag-key rules (case-sensitive storage, `aws:` prefix refusal, 50-user-tag ceiling) those checks then assert.
Traces: bedrock-agentcore-control.tag-keys-differing-only-in-case-are-distinct-tags, .tag-resource-aws-prefixed-key-rejected, .tag-resource-past-fifty-user-tags-rejected.

Cause 2 of 8: memory strategy prerequisites are never validated, so CreateMemory/UpdateMemory accept strategies AWS refuses.
AWS: recorded behavior — CreateMemory with an override strategy (a `USER_PREFERENCE_OVERRIDE` custom strategy carrying a `customExtractionConfiguration`) and no `memoryExecutionRoleArn` is refused, because the override invokes a model on the caller's behalf and needs an execution role; and a summarization strategy whose namespace template does not include the session segment (e.g. `/digest/{actorId}/` or `/recaps/{actorId}/`, with no `{sessionId}`) is refused on both CreateMemory and UpdateMemory, because a summary is scoped per session.
Emulator: all three are accepted — CreateMemory answered HTTP 202 `status: CREATING` with the override strategy and no execution role; CreateMemory accepted the namespace `/digest/{actorId}/`; UpdateMemory answered 202 `status: UPDATING` after adding a summarization strategy namespaced `/recaps/{actorId}/`.
Why: the memory is created in a configuration that cannot work — extraction with no role to assume, or summaries with no session to key on — and the caller only discovers it when retrieval returns nothing, instead of at the create call.
Fix: the strategy validation in the CreateMemory and UpdateMemory handlers (execution-role requirement for override/custom-extraction strategies; session segment required in a summarization namespace template).
Traces: bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected, .create-memory-summary-namespace-without-session-rejected, .update-memory-add-summary-strategy-without-session-rejected.

Cause 3 of 8: documented per-resource ceilings are not enforced at create time.
AWS: Smithy and the model's own documentation — `ToolsFileSystemConfigurations` (CreateCodeInterpreter `filesystemConfigurations`, `@length(0..10)`) documents "You can specify up to 4 configurations. The maximum is 2 Amazon S3 Files access points and 2 Amazon EFS access points", so a THIRD S3 Files access point must be refused even though the list length is still legal; CreateEvaluator's `evaluatorConfig` rating dimensions are capped at 50 per recorded behavior, so a 51st dimension is refused; and a gateway rule's staticRoute `fallback.triggerOn.errors` list is capped at 3 per recorded behavior, so a 4-error list is refused. Each refusal is a `ValidationException` (400), the modeled error on all three operations.
Emulator: all three are accepted — the code interpreter with three S3 Files access points settled `READY`; CreateEvaluator with 51 dimensions answered HTTP 202 `status: ACTIVE`; CreateGatewayRule with four fallback errors answered 202 `status: CREATING` carrying `'errors': ['CONNECTION_ERROR', 'FIRST_BYTE_TIMEOUT', 'UNROUTABLE']` plus the fourth.
Why: a client developed against the emulator ships a resource shape real AWS rejects, and the failure moves from a deterministic 400 at create time to a deploy-time surprise.
Fix: the per-kind count checks in the CreateCodeInterpreter, CreateEvaluator and CreateGatewayRule handlers' validation — these bounds are sub-list/semantic limits the Smithy `@length` traits do not express.
Traces: bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected, .create-evaluator-fifty-one-dimensions-rejected, .create-gateway-rule-four-fallback-errors-rejected.

Cause 4 of 8: CreateBrowser accepts an execution role that does not trust the AgentCore service.
AWS: recorded behavior — CreateBrowser with an `executionRoleArn` whose trust policy names only `lambda.amazonaws.com` is refused, because AgentCore must be able to assume the role it is handed; the create does not succeed and no browser is left behind.
Emulator: the role is accepted and the browser is created ("CreateBrowser accepted a role whose trust policy names only Lambda").
Why: the browser is created in a state where the service can never assume its execution role, so the first session fails at run time instead of the create failing deterministically.
Fix: the execution-role trust validation in the CreateBrowser handler.
Traces: bedrock-agentcore-control.create-browser-untrusted-execution-role-rejected. (The open issue 20261217T010516Z-bedrock-agentcore-control-iam-bedrock-agentcore-control-plane-accepts-create-calls-aws.md covers the same family for the checks filed under the bedrock-agentcore-control__iam heading; it does not carry this check's replay key.)

Cause 5 of 8: a gateway never leaves CREATING, so its own owner cannot delete it.
AWS: recorded behavior — after CreateGateway the gateway settles out of CREATING, and DeleteGateway by the owning caller is then accepted (it answers with the `gatewayId`), after which GetGateway answers `ResourceNotFoundException` with `Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier.` AWS only refuses DeleteGateway with `ValidationException` while the gateway is genuinely in a transitional state.
Emulator: the gateway created with `authorizerType='NONE'` is still reported in CREATING when read back, and the owner's DeleteGateway is refused with `ValidationException`: `DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state.` — the gateway is unreachable and undeletable. (The denied-caller half of the same check passed, so the AccessDenied path is correct; the defect is the stuck lifecycle.)
Why: a resource created by a client can never be torn down, leaking state for the rest of the emulator's life and breaking any teardown that waits for it to be gone.
Fix: the gateway lifecycle/status transition in the CreateGateway handler and the gateway state (a gateway with `authorizerType: NONE` must reach READY), and the state gate in the DeleteGateway handler.
Traces: bedrock-agentcore-control.delete-gateway-without-iam-permission-denied.

Cause 6 of 8: a harness reports an agentRuntimeId that GetAgentRuntime cannot resolve.
AWS: recorded behavior — a READY harness reports `environment.agentCoreRuntimeEnvironment.agentRuntimeId` / `agentRuntimeArn` for the runtime it actually runs on, and GetAgentRuntime with that id resolves to that runtime (same id, same ARN). Only a harness id passed to GetAgentRuntime is a miss, answering `ResourceNotFoundException` with a message opening `Agent with agentId: ` and closing `, and version: null not found!`.
Emulator: GetAgentRuntime with the id the harness itself reported answers `ResourceNotFoundException`: `Agent with agentId: harness_sim2real_hrn_cd2a01ea5cb8-6ujwtu3o6w, accountId: <account>, and version: null not found!` — the harness names a runtime that was never registered, so the positive control fails before the negative case is reached.
Why: a client that reads a harness and then follows its runtime reference to manage, invoke or inspect that runtime gets a 404 for a resource the service told it exists.
Fix: the managed-runtime creation in the CreateHarness handler and the agent-runtime state — the runtime the harness advertises must be registered under the id and ARN it reports. (Related open issue: 20261213T092400Z-bedrock-agentcore-control-harness-representations-omit-required-systemprompt-and-mis-derive.md, which does not carry this replay key.)
Traces: bedrock-agentcore-control.get-agent-runtime-with-harness-id-not-found.

Cause 7 of 8: an API key credential provider update that changes only the key moves lastUpdatedTime, and the list item then disagrees with the get.
AWS: recorded behavior — UpdateApiKeyCredentialProvider that supplies only a new API key leaves both `createdTime` and `lastUpdatedTime` as the get and the list item reported them before the update, so the ListApiKeyCredentialProviders item continues to match GetApiKeyCredentialProvider field for field.
Emulator: `createdTime` is preserved but `lastUpdatedTime` advances on the key-only update, so the two views diverge. (The divergence is in WHICH timestamp field is rewritten by a key-only update, not in any particular clock value.)
Why: a client that reconciles a provider list against a get, or that uses `lastUpdatedTime` to detect real configuration drift, sees a change that did not happen.
Fix: the timestamp handling in the UpdateApiKeyCredentialProvider handler (a secret-only rotation must not touch the provider's lastUpdatedTime) and the list projection that must mirror it.
Traces: bedrock-agentcore-control.api-key-credential-provider-list-item-matches-get-after-update.

Cause 8 of 8: UpdateConfigurationBundle accepts a kmsKeyArn naming no key, and a key rotation does not re-wrap the versions written before it.
AWS: Smithy — UpdateConfigurationBundle binds `kmsKeyArn` to `KmsKeyArn`, `@length(1..2048)`, pattern `^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$`, and models `ValidationException` (400) and `ResourceNotFoundException` (404). Recorded behavior: an update naming a key that does not exist is REFUSED (no new version is minted), and an update that rotates the bundle to a second CMK re-wraps the bundle's earlier versions, so a version written before the rotation reports the SECOND key when read back.
Emulator: the unknown-key update was accepted — HTTP 200 with a new `versionId` — and after a rotation the pre-rotation version still reports the first key ARN, so earlier versions are left wrapped under the old key.
Why: a caller can point a bundle at a nonexistent key and only discover it when a read fails, and a key rotation performed for a compliance or incident reason does not actually move the existing versions off the old key.
Fix: the kmsKeyArn resolution/validation in the UpdateConfigurationBundle handler and the re-wrap step over the bundle's existing versions in the configuration-bundle state. (The open issue 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md covers the checks filed under the bedrock-agentcore-control__kms heading; it does not carry these two replay keys.)
Traces: bedrock-agentcore-control.update-configuration-bundle-unknown-kms-key-rejected, .update-configuration-bundle-rotates-to-second-kms-key.

## Evidence
Replayed against the emulator by suite simparity-behavioral-aws-v1.

Cause 1 — `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the TagResource operation: resourceArn: tagging is not supported for this resource type` and the same for ListTagsForResource, raised on a dataset ARN returned by CreateDataset (schemaType AGENTCORE_EVALUATION_PREDEFINED_V1) that had already settled ACTIVE. Expected: 204/200 and the tags stored.

Cause 2 — "the call was expected to be refused but returned {... 'HTTPStatusCode': 202 ... 'status': 'CREATING', 'strategies': [{'strategyId': 'PreferenceOverride-...', 'configuration': {'type': 'USER_PREFERENCE_OVERRIDE', 'extraction': {'customExtractionConfiguration': ...}}}]}" (no memoryExecutionRoleArn); "expected a refusal, but CreateMemory accepted '/digest/{actorId}/'"; "expected a refusal, but the call succeeded: {... 'status': 'UPDATING', 'strategies': [{'strategyId': 'runningRecap-...', 'type': 'SUMMARIZATION', 'namespaces': ['/recaps/{actorId}/']}]}".

Cause 3 — "three S3 Files access points were accepted: 'READY'"; "expected a refusal, the call was accepted: {... 'HTTPStatusCode': 202 ... 'status': 'ACTIVE'}" for 51 evaluator dimensions; "call was accepted where a refusal was expected: {... 202 ... 'fallback': {'triggerOn': {'errors': [...]}}, 'status': 'CREATING'}" for four fallback errors.

Cause 4 — "CreateBrowser accepted a role whose trust policy names only Lambda".

Cause 5 — `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the DeleteGateway operation: DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state.` raised on the OWNING caller's delete, after the denied caller correctly got AccessDeniedException and GetGateway still reported the gateway present.

Cause 6 — `botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetAgentRuntime operation: Agent with agentId: harness_sim2real_hrn_cd2a01ea5cb8-6ujwtu3o6w, accountId: 000000000000, and version: null not found!` — raised on the positive control, i.e. GetAgentRuntime with the agentRuntimeId the READY harness itself reported.

Cause 7 — "a key-only update moved the timestamps from <createdTime>/<lastUpdatedTime> to <same createdTime>/<later lastUpdatedTime>": createdTime unchanged, lastUpdatedTime advanced.

Cause 8 — "expected the update to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200 ...}, 'bundleArn': ..., 'versionId': '7c363c11-8fc7-4e39-a9ab-282a31b5650c', 'updatedAt': ...}" for an unknown kmsKeyArn; "the version written before rotation should report the second key, got 'arn:aws:kms:us-west-2:000000000000:key/dce33e7d-...'" (the first key).

## Steps to Reproduce
Boot the emulator and replay these bedrock-agentcore-control behavioral checks:

1. CreateDataset (schemaType AGENTCORE_EVALUATION_PREDEFINED_V1, with tags), wait for ACTIVE, then TagResource / ListTagsForResource / UntagResource on the returned datasetArn. Checks: tag-keys-differing-only-in-case-are-distinct-tags, tag-resource-aws-prefixed-key-rejected, tag-resource-past-fifty-user-tags-rejected.
2. CreateMemory with a USER_PREFERENCE_OVERRIDE custom strategy carrying customExtractionConfiguration and no memoryExecutionRoleArn; CreateMemory with a SUMMARIZATION strategy namespaced '/digest/{actorId}/'; UpdateMemory adding a SUMMARIZATION strategy namespaced '/recaps/{actorId}/'. Checks: create-memory-override-strategy-without-execution-role-rejected, create-memory-summary-namespace-without-session-rejected, update-memory-add-summary-strategy-without-session-rejected.
3. CreateCodeInterpreter with three S3 Files access points in filesystemConfigurations; CreateEvaluator with 51 rating dimensions; CreateGatewayRule with a staticRoute fallback triggerOn.errors list of four. Checks: code-interpreter-third-s3-files-access-point-rejected, create-evaluator-fifty-one-dimensions-rejected, create-gateway-rule-four-fallback-errors-rejected.
4. CreateBrowser with an executionRoleArn whose trust policy names only lambda.amazonaws.com. Check: create-browser-untrusted-execution-role-rejected.
5. CreateGateway(authorizerType='NONE'), read it back, then DeleteGateway as the owning caller. Check: delete-gateway-without-iam-permission-denied.
6. CreateHarness, wait for READY, read environment.agentCoreRuntimeEnvironment.agentRuntimeId, then GetAgentRuntime with that id. Check: get-agent-runtime-with-harness-id-not-found.
7. CreateApiKeyCredentialProvider, Get it and list it, then UpdateApiKeyCredentialProvider supplying only a new apiKey, then Get and list again and compare createdTime/lastUpdatedTime. Check: api-key-credential-provider-list-item-matches-get-after-update.
8. UpdateConfigurationBundle with a kmsKeyArn naming no existing key; and UpdateConfigurationBundle rotating a bundle to a second CMK, then read a version written before the rotation. Checks: update-configuration-bundle-unknown-kms-key-rejected, update-configuration-bundle-rotates-to-second-kms-key.
