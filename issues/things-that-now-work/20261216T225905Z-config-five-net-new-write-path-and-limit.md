Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.eip-attached-rule-proactive-mode-rejected config.proactive-mode-on-multiple-eni-check-rule-rejected config.put-config-rule-proactive-mode-on-detective-only-managed-rule-rejected config.list-tags-for-resource-limit-above-range-rejected config.put-remediation-exceptions-on-conformance-pack-remediation-rejected config.retention-configurations-refuses-foreign-page-token config.start-resource-evaluation-without-schema-type-accepted
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.eip-attached-rule-proactive-mode-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: config.proactive-mode-on-multiple-eni-check-rule-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: config.put-config-rule-proactive-mode-on-detective-only-managed-rule-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: config-service|ListTagsForResource|InvalidLimitException
Issue-Key: config.put-remediation-exceptions-on-conformance-pack-remediation-rejected|_refusal#26|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Key: config.retention-configurations-refuses-foreign-page-token|_expect_error#13|AssertionError|raise AssertionError(f"{op.__name__} accepted {params!r} and returned {reply!r}")
Issue-Key: config.start-resource-evaluation-without-schema-type-accepted|run#17|AssertionError|assert (typed_keys, untyped_keys) == (expected_keys, expected_keys), (
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# config: five net-new write-path and limit divergences — PROACTIVE mode on detective-only managed rules, ListTagsForResource Limit cap, pack-owned remediation exceptions, foreign page token, schema-type echo (5 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
FIVE distinct net-new root causes on AWS Config's write/limit path, grounded in failing behavioral checks under service heading `config`. FIVE CAUSES must be closed before submitting.

None is covered by an open issue. Nearest neighbours checked: 20261022T190340Z-config-putconfigrule-and-putdeliverychannel-are-overly-permissive-inconsistent.md covers PutConfigRule scope/frequency/unknown-managed-source permissiveness, NOT the EvaluationModes rule; 20261129T064500Z-config-putconfigrule-accepts-a-custom-policy-rule-whose-policytext-is-not-a-guard-document.md covers custom-policy PolicyText; 20261216T061934Z-config-2-net-new-causes-conformance-pack-deployment.md covers conformance-pack deployment status and the StartResourceEvaluation id SHAPE, not the summary's echoed members; 20261216T214057Z-config-aggregator-reads-and-remediation-failure-lists-are-served.md covers aggregate reads and remediation failure lists, not PutRemediationExceptions authorization.

--- Cause 1 of 5: PutConfigRule ACCEPTS a PROACTIVE EvaluationMode on managed rules that support DETECTIVE only.
AWS: each AWS-managed rule declares which evaluation modes it supports; putting (or updating to) a mode the rule does not support is refused HTTP 400 `InvalidParameterValueException` with the fixed message "The AWS Config rule you are enabling does not support the specified evaluation modes. Confirm the evaluation modes for the rule are valid and try again." (no value interpolated), and NO rule is created or changed — a subsequent DescribeConfigRules for the name answers NoSuchConfigRuleException "One or more ConfigRules provided in the request are invalid. Please check the configRule names." The replayed rules are detective-only managed rules (EIP_ATTACHED, the multiple-ENI check, and S3 bucket versioning on an update that ADDS PROACTIVE to an existing DETECTIVE-only rule). Smithy: PutConfigRule.ConfigRule.EvaluationModes over EvaluationMode = [DETECTIVE, PROACTIVE] and the operation models InvalidParameterValueException (httpError 400); the per-managed-rule supported-mode table is recorded/documented behavior.
Emulator: answers HTTP 200 with an empty body for EvaluationModes [PROACTIVE] and for [DETECTIVE, PROACTIVE], creating the rule (and, on the update path, widening an existing detective-only rule's modes).
Why: a caller is told a proactive rule exists when AWS would never have created one; nothing proactively evaluates, so resources pass an evaluation gate that does not run, and the state the client reads back (EvaluationModes) is unreachable in AWS.
Fix: PutConfigRule's validation for managed rules — check the requested EvaluationModes against the rule identifier's supported modes before any state is written, on create and on update.
Traces: config.eip-attached-rule-proactive-mode-rejected, config.proactive-mode-on-multiple-eni-check-rule-rejected, config.put-config-rule-proactive-mode-on-detective-only-managed-rule-rejected.

--- Cause 2 of 5: ListTagsForResource caps Limit at 50, refusing the legal value 100.
AWS: Limit's range is 0..100 (Smithy: ListTagsForResource.Limit targets Limit, @range min 0 max 100, default 0), so Limit=100 is ACCEPTED and lists the resource's tags; only 101 and above are refused, and then as a constraint ValidationException "1 validation error detected: Value '101' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 100" (fixed text apart from the submitted value and the bound).
Emulator: refuses Limit=100 with HTTP 400 `InvalidLimitException` "Limit 100 is outside the allowable range of 0 to 50." — the wrong upper bound, and therefore the wrong error for a legal request.
Why: a client paging tags at the documented maximum gets a hard failure on a request AWS serves; the stated range (0 to 50) also misinforms the caller about the real bound.
Fix: ListTagsForResource's Limit bound and its refusal — accept 0..100 per the model, and refuse above it with the modelled constraint message.
Traces: config.list-tags-for-resource-limit-above-range-rejected.

--- Cause 3 of 5: PutRemediationExceptions accepts an exception for a rule whose remediation is owned by a conformance pack.
AWS: a remediation configuration created by a conformance pack is service-linked, and PutRemediationExceptions against that rule is refused HTTP 400 `InsufficientPermissionsException` "RemediationExceptions are not allowed to be put for service-linkedRemediationConfigurations" (the whole message is fixed text, including the missing space before "RemediationConfigurations"), and no exception is stored (DescribeRemediationExceptions for that rule stays empty). The same call against a rule whose remediation the caller created directly succeeds with FailedBatches []. Smithy: PutRemediationExceptions models InsufficientPermissionsException (httpError 400) alongside InvalidParameterValueException.
Emulator: answers HTTP 200 {'FailedBatches': []} for the pack-owned rule, i.e. it stores an exception AWS refuses.
Why: the caller believes a remediation exception is in force on a pack-governed rule; the pack's remediation will still run in AWS, so the emulator's state cannot be reproduced and compliance/remediation behaviour diverges silently.
Fix: PutRemediationExceptions' authorization check — reject keys whose rule's remediation configuration is service-linked (pack-created) before writing, with the error and message above.
Traces: config.put-remediation-exceptions-on-conformance-pack-remediation-rejected.

--- Cause 4 of 5: DescribeRetentionConfigurations accepts a NextToken it never issued.
AWS: pagination tokens are honoured only by the operation that minted them; presenting a live ListStoredQueries NextToken to DescribeRetentionConfigurations is refused HTTP 400 `InvalidNextTokenException` "The nextToken provided is invalid" (whole message fixed text), and the token still resumes its own ListStoredQueries listing afterwards. Smithy: DescribeRetentionConfigurations is @paginated on NextToken and models InvalidNextTokenException (httpError 400).
Emulator: answers HTTP 200 {'RetentionConfigurations': []} for the foreign token.
Why: a caller that crosses tokens between listings is handed an empty page that reads as "no retention configurations" instead of being told the token is invalid — a silent wrong answer in a paging loop.
Fix: DescribeRetentionConfigurations' NextToken validation — verify the token was issued by this operation (and for this caller/filters) and refuse it otherwise.
Traces: config.retention-configurations-refuses-foreign-page-token.

--- Cause 5 of 5: GetResourceEvaluationSummary echoes ResourceConfigurationSchemaType in ResourceDetails.
AWS: the summary's ResourceDetails reports exactly ResourceId, ResourceType and ResourceConfiguration — the schema type submitted to StartResourceEvaluation is NOT echoed back, whether it was supplied (CFN_RESOURCE_SCHEMA) or omitted (recorded behavior; Smithy models ResourceConfigurationSchemaType as an optional member of ResourceDetails, so its presence in a response is decided by the service).
Emulator: returns ResourceDetails with keys ['ResourceConfiguration', 'ResourceConfigurationSchemaType', 'ResourceId', 'ResourceType'] for BOTH the typed and the untyped evaluation — so it also invents the member for a request that never carried it.
Why: a client comparing the summary's ResourceDetails with what it submitted, or round-tripping it, sees a member AWS does not return; for the untyped case the emulator asserts a schema type the caller never chose.
Fix: the GetResourceEvaluationSummary serializer/state projection for ResourceDetails — omit ResourceConfigurationSchemaType from the summary.
Traces: config.start-resource-evaluation-without-schema-type-accepted.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false (177/199 `config` checks passed, so the service was serving).

Cause 1 — config.eip-attached-rule-proactive-mode-rejected [mismatch]:
  PutConfigRule(ConfigRule={... Source.Owner='AWS', detective-only managed SourceIdentifier, EvaluationModes=[{'Mode':'PROACTIVE'}]}, Tags=[...])
  expected: ('InvalidParameterValueException', 'The AWS Config rule you are enabling does not support the specified evaluation modes. Confirm the evaluation modes for the rule are valid and try again.')
  got:      HTTP 200 {'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}} — AssertionError: expected a refusal, but the call succeeded
  Same expected/actual pair for EvaluationModes [DETECTIVE, PROACTIVE]; config.proactive-mode-on-multiple-eni-check-rule-rejected and config.put-config-rule-proactive-mode-on-detective-only-managed-rule-rejected assert the identical refusal (the latter on an UPDATE that adds PROACTIVE to an existing DETECTIVE-only rule, which must also leave EvaluationModes == [{'Mode': 'DETECTIVE'}]).

Cause 2 — config.list-tags-for-resource-limit-above-range-rejected [error]:
  PutStoredQuery with 3 tags, then ListTagsForResource(ResourceArn=<query arn>, Limit=100)
  File "client.py", line 1100, in _make_api_call
  botocore.errorfactory.InvalidLimitException: An error occurred (InvalidLimitException) when calling the ListTagsForResource operation: Limit 100 is outside the allowable range of 0 to 50.
  expected: HTTP 200 listing all three tags with no NextToken; only Limit=101 refused, as "1 validation error detected: Value '101' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 100".

Cause 3 — config.put-remediation-exceptions-on-conformance-pack-remediation-rejected [mismatch]:
  PutRemediationExceptions(ConfigRuleName=<pack-owned rule>, ResourceKeys=[{'ResourceType':'AWS::::Account','ResourceId':<account>}], Message=<text>)
  expected: ('InsufficientPermissionsException', 'RemediationExceptions are not allowed to be put for service-linkedRemediationConfigurations') and DescribeRemediationExceptions for that rule still empty
  got:      HTTP 200 {'FailedBatches': []}
  (the control — the same call on a directly created remediation — is expected to succeed and is unaffected.)

Cause 4 — config.retention-configurations-refuses-foreign-page-token [mismatch]:
  DescribeRetentionConfigurations(NextToken=<a live ListStoredQueries NextToken>)
  expected: ('InvalidNextTokenException', 'The nextToken provided is invalid')
  got:      HTTP 200 {'RetentionConfigurations': []} — AssertionError: describe_retention_configurations accepted {'NextToken': '<token>'} and returned {'RetentionConfigurations': []}

Cause 5 — config.start-resource-evaluation-without-schema-type-accepted [mismatch]:
  StartResourceEvaluation(EvaluationMode='PROACTIVE', EvaluationContext={...}, ResourceDetails={ResourceId, ResourceType:'AWS::S3::Bucket', ResourceConfiguration}) with and without ResourceConfigurationSchemaType='CFN_RESOURCE_SCHEMA', then GetResourceEvaluationSummary on each id
  File "check_config_start_resource_evaluation_without_schema_type_accepted.py", line 106, in run
  AssertionError: summary detail keys typed ['ResourceConfiguration', 'ResourceConfigurationSchemaType', 'ResourceId', 'ResourceType'] untyped ['ResourceConfiguration', 'ResourceConfigurationSchemaType', 'ResourceId', 'ResourceType']
  expected: ['ResourceConfiguration', 'ResourceId', 'ResourceType'] for both.

Per-run values (rule/query/bucket names from ctx.unique_name, the account id, the stored-query ARN, the page token, timestamps) are not part of any requirement.

Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): ListTagsForResource.Limit @range 0..100 (errors InvalidLimitException/InvalidNextTokenException/ResourceNotFoundException/ValidationException, all 400); PutRemediationExceptions errors = InsufficientPermissionsException + InvalidParameterValueException (400); DescribeRetentionConfigurations @paginated with InvalidNextTokenException (400); ResourceDetails = {ResourceId (req), ResourceType (req), ResourceConfiguration (req), ResourceConfigurationSchemaType (optional enum)}; EvaluationMode enum = [DETECTIVE, PROACTIVE].

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Cause 1: PutConfigRule with Source {Owner:'AWS', SourceIdentifier:'EIP_ATTACHED'} and EvaluationModes [{'Mode':'PROACTIVE'}]; expect 400 InvalidParameterValueException with the unsupported-evaluation-modes message and no rule created (DescribeConfigRules answers NoSuchConfigRuleException). Repeat with [DETECTIVE, PROACTIVE], with the multiple-ENI managed rule, and as an UPDATE adding PROACTIVE to an existing DETECTIVE-only rule.
3. Cause 2: PutStoredQuery with tags, then ListTagsForResource(ResourceArn=<arn>, Limit=100) — must succeed; Limit=101 must be refused with the 'less than or equal to 100' constraint message.
4. Cause 3: create a conformance pack that owns a remediation configuration for a rule, then PutRemediationExceptions for that rule; expect 400 InsufficientPermissionsException and no exception stored. The same call for a directly created remediation must still succeed.
5. Cause 4: ListStoredQueries(MaxResults=1) over two queries to mint a NextToken, pass that token to DescribeRetentionConfigurations; expect 400 InvalidNextTokenException 'The nextToken provided is invalid', and the token must still resume ListStoredQueries.
6. Cause 5: StartResourceEvaluation with and without ResourceConfigurationSchemaType, then GetResourceEvaluationSummary; ResourceDetails must hold only ResourceId, ResourceType and ResourceConfiguration.
7. Re-replay every check id in trace_ids to confirm the fix.
