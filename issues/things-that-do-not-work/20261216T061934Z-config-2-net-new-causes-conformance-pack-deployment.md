Issue-Source: trace-sweep-divergence
Issue-Trace: config-conformance-pack-create-inspect-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-conformance-pack-create-inspect-delete config-list-evaluations-by-context-identifier config-proactive-evaluation-lifecycle config-proactive-resource-evaluation-lifecycle config-resource-evaluation-context-grouping config-resource-evaluation-grouped-by-context config-start-resource-evaluation-smoke
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*]
Issue-Key: config|StartResourceEvaluation|2xx->2xx|$.ResourceEvaluationId
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9

# config: 2 net-new causes — conformance-pack deployment always settles CREATE_COMPLETE, and StartResourceEvaluation mints an id of the wrong shape

> _Note: this issue was identified against the code base at commit `98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackStatus

## Description
Two net-new root causes in the AWS Config emulator, both found by replaying the wire corpus (trace set simparity-wire-aws-v1). Each is independent and must be closed separately.

Cause 1 of 2: DescribeConformancePackStatus reports every conformance pack as CREATE_COMPLETE with a minted CloudFormation StackArn, never as CREATE_FAILED with a ConformancePackStatusReason (fixture config-conformance-pack-create-inspect-delete, step task#3).

  AWS: Smithy: DescribeConformancePackStatus -> ConformancePackStatusDetailsList of ConformancePackStatusDetail; ConformancePackStatusDetail requires ConformancePackName, ConformancePackId, ConformancePackArn, ConformancePackState and LastUpdateRequestedTime, and carries the OPTIONAL StackArn ("Custom conformance packs populate this field. Managed conformance packs leave it empty."), ConformancePackStatusReason ("The reason of conformance pack creation failure."), LastUpdateCompletedTime and Type. ConformancePackState enum values: CREATE_IN_PROGRESS, CREATE_COMPLETE, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED. The recorded response for a CUSTOM pack whose underlying CloudFormation deployment could not be performed is HTTP 200 carrying ConformancePackState "CREATE_FAILED", a populated ConformancePackStatusReason (value redacted by the recorder as a shape assertion), LastUpdateRequestedTime and LastUpdateCompletedTime, Type "CUSTOM" and NO StackArn member at all — the failure reason is the status detail's explanation of why nothing was created, and no stack exists to name. Hypothesis: in the recorded environment the pack's generated stack fails to deploy, which is the general case this status detail exists to report.

  Emulator: the status detail is derived purely from the clock. crate::state::CONFORMANCE_PACK_DEPLOY_SETTLE_AFTER (500 ms) moves every pack from CREATE_IN_PROGRESS to CREATE_COMPLETE, and ConformancePackEntry::to_status_detail then publishes ConformancePackState "CREATE_COMPLETE", a self-minted StackArn (crate::state::conformance_pack_stack_arn, i.e. arn:aws:cloudformation:<region>:<account>:stack/awsconfigconforms-<pack name>-<pack id>/<stack id>) and no ConformancePackStatusReason. Nothing in the handler or the state ever settles a deployment to CREATE_FAILED, so the CREATE_FAILED/UPDATE_FAILED/DELETE_FAILED half of the modelled enum is unreachable, and a pack that AWS could not deploy is reported as a successful deployment. The replay reports the whole $.ConformancePackStatusDetails[0] object as diverging: expected ConformancePackState CREATE_FAILED + ConformancePackStatusReason, got ConformancePackState CREATE_COMPLETE + StackArn.

  Why: a client that polls DescribeConformancePackStatus for a terminal state to decide whether its pack deployed reads success for a deployment that failed. It never surfaces the failure reason AWS returns, never retries or rolls back, and then issues reads against rules the pack never deployed; a test that asserts the CREATE_FAILED path can never pass against the emulator.

  Fix: the conformance-pack state in crate::state (ConformancePackEntry::state_at and to_status_detail) plus the PutConformancePack path that seeds the entry — the settled state has to be decided from whether the pack's deployment could be performed, and a failed one must carry ConformancePackStatusReason and omit StackArn, instead of every pack settling CREATE_COMPLETE with a minted stack ARN.

  Traces: config-conformance-pack-create-inspect-delete#task#3.

Cause 2 of 2: StartResourceEvaluation's ResourceEvaluationId does not have the shape the recorded AWS responses carry (fixture config-list-evaluations-by-context-identifier, step task#1, plus 8 further steps across 6 more fixtures).

  AWS: Smithy: StartResourceEvaluation output member ResourceEvaluationId targets ResourceEvaluationId, a string with @length(min: 1, max: 128) and NO @pattern — the model states no spelling, so this is recorded behavior only. Every recording of StartResourceEvaluation redacts the literal id (the corpus asserts its SHAPE, not its characters, as '<shaped-not-asserted>'), and the replay comparator reports the emulator's value as not matching that recorded shape. The requirement is therefore the id's FORM as AWS vends it, not any one run's characters — the literal id in any recording is a per-run value and is never part of the contract.

  Emulator: crate::state::mint_resource_evaluation_id() returns uuid_id(), i.e. a bare lowercase hyphenated 36-character UUID (observed: 'e1e3654f-d718-4890-b5c9-69e01e8b82a7'), which the handler in src/ops/start_resource_evaluation.rs stores and returns. The replay verdict is value_mismatch on $.ResourceEvaluationId: expected '<shaped-not-asserted>' (the recorded shape), got the UUID. The same minted form is then echoed by ListResourceEvaluations and GetResourceEvaluationSummary, so the divergence reappears on every read of the evaluation.

  Why: a client that persists, logs, routes or validates a resource-evaluation id against the form AWS vends (length/charset of the handle, pattern checks in client-side code or in a fixture's own assertions) rejects or mis-handles the emulator's id, and any recorded-shape comparison of the evaluation handle fails even though the lifecycle itself works. The id is the single handle on the execution, so its form is observable on every subsequent read.

  Fix: the id minting in crate::state (mint_resource_evaluation_id), which StartResourceEvaluation's handler calls — it must mint an id of the form AWS's recordings carry rather than this crate's generic uuid_id() form. No change to how the id is stored or echoed is needed; only the drawn form.

  Traces: config-list-evaluations-by-context-identifier#task#1, config-list-evaluations-by-context-identifier#task#2, config-proactive-evaluation-lifecycle#task#1, config-proactive-resource-evaluation-lifecycle#task#1, config-resource-evaluation-context-grouping#task#1, config-resource-evaluation-context-grouping#task#2, config-resource-evaluation-grouped-by-context#task#1, config-resource-evaluation-grouped-by-context#task#3, config-start-resource-evaluation-smoke#task#1.

Neither cause is covered by an open issue. The only open config conformance-pack issue, 20261214T130121Z-config-getaggregateconformancepackcompliancesummary-synthesizes-an-all-zero-group-for.md, owns a different operation (GetAggregateConformancePackComplianceSummary synthesising an all-zero group) and does not carry either replay key above; no open issue mentions ResourceEvaluation at all.

## Evidence
Replay of trace set simparity-wire-aws-v1 (104 fixtures, 526 steps, 503 passed, score 95.6%), emulator up (/__admin/health 200).

Cause 1 — DescribeConformancePackStatus, fixture config-conformance-pack-create-inspect-delete step task#3, verdict mismatch, status 200 -> 200, divergence_key service=config|DescribeConformancePackStatus|status=200->200|keys=$.ConformancePackStatusDetails[0]:
  expected: {'ConformancePackArn': 'arn:aws:config:<region>:<account>:conformance-pack/<pack name>/<pack id>', 'ConformancePackId': '<pack id>', 'ConformancePackName': '<pack name>', 'ConformancePackState': 'CREATE_FAILED', 'ConformancePackStatusReason': '<shaped-not-asserted>', 'LastUpdateCompletedTime': '<shaped-not-asserted>', 'LastUpdateRequestedTime': '<shaped-not-asserted>', 'Type': 'CUSTOM'}  (no StackArn member)
  actual:   same name/id/ARN, but 'ConformancePackState': 'CREATE_COMPLETE', an added 'StackArn': 'arn:aws:cloudformation:<region>:<account>:stack/awsconfigconforms-<pack name>-<pack id>/<stack id>', numeric LastUpdateRequestedTime/LastUpdateCompletedTime 500 ms apart, 'Type': 'CUSTOM', and NO ConformancePackStatusReason.
  Differences that are requirements: ConformancePackState must be able to settle CREATE_FAILED, a failed pack must carry ConformancePackStatusReason, and StackArn must be absent when no stack was created. The pack name, pack id, stack id, account, region and the timestamps are per-run values, not requirements.

Cause 2 — StartResourceEvaluation, fixture config-list-evaluations-by-context-identifier step task#1 (cluster of 9 steps), verdict mismatch, status 200 -> 200, divergence_key service=config|StartResourceEvaluation|status=200->200|keys=$.ResourceEvaluationId:
  detail: "$.ResourceEvaluationId: value_mismatch (expected '<shaped-not-asserted>', got 'e1e3654f-d718-4890-b5c9-69e01e8b82a7')" — the emulator's bare hyphenated UUID does not satisfy the recorded id's shape assertion. The specific UUID is one run's value; the diverging property is the form.
  Source: services/service-com-amazonaws-configservice-starlingdoveservice/src/state.rs:4221 mint_resource_evaluation_id() -> uuid_id(); src/ops/start_resource_evaluation.rs:275 calls it and returns it as resource_evaluation_id.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).

Cause 1: replay fixture config-conformance-pack-create-inspect-delete and inspect step task#3. Equivalently, by hand: PutConformancePack for a CUSTOM pack (template body as the fixture sends), wait past the 500 ms settle window, then call DescribeConformancePackStatus naming that pack. The emulator answers 200 with ConformancePackState CREATE_COMPLETE, a minted StackArn and no ConformancePackStatusReason; the recording requires CREATE_FAILED with ConformancePackStatusReason and no StackArn.

Cause 2: replay fixture config-list-evaluations-by-context-identifier step task#1 (or any of config-proactive-evaluation-lifecycle, config-proactive-resource-evaluation-lifecycle, config-resource-evaluation-context-grouping, config-resource-evaluation-grouped-by-context, config-start-resource-evaluation-smoke). By hand: StartResourceEvaluation with EvaluationMode PROACTIVE and a JSON-object ResourceDetails.ResourceConfiguration, then look at ResourceEvaluationId in the 200 response — it is a bare lowercase hyphenated UUID, which is not the shape the recorded AWS responses carry.
