Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-catalog-list-evaluators
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-catalog-list-evaluators
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 41564608172820a29363d578c7c3d3b2e4fd4090

# ListEvaluators built-in evaluator catalog is returned in the wrong order with the wrong catalog timestamps

> _Note: this issue was identified against the code base at commit `41564608172820a29363d578c7c3d3b2e4fd4090`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEvaluators

## Description
Cause 1 of 1: ListEvaluators serves the service-managed built-in evaluator catalog, and the emulator's projection of that catalog diverges from AWS's in both element order and the fixed catalog timestamps it stamps on every built-in entry.

AWS: ListEvaluators (Smithy: ListEvaluators, POST /evaluators, output ListEvaluatorsResponse.evaluators -> EvaluatorSummaryList, required; EvaluatorSummary.evaluatorId/evaluatorName/evaluatorArn/evaluatorType/status/createdAt/updatedAt all required) returns the built-in catalog as a single page in the service's own declared catalog order, which is NOT alphabetical by evaluatorId. The model says nothing about the ordering or about the catalog's timestamps, so for those two points this is recorded behavior only: the recording shows the page beginning Builtin.Correctness, then Builtin.Faithfulness, and carrying 31 entries, with every built-in entry stamped createdAt == updatedAt == the catalog's single publication instant (recorded as epoch 1729555200 for all entries alike; that constant is the catalog's publication instant as recorded, not a per-run value). Each built-in entry's description is the catalog text for THAT evaluator id (e.g. Builtin.Correctness is described as the response-quality metric that "Evaluates whether the information in the agent's response is factually accurate").

Emulator: the same call returns 200 with 31 entries ordered alphabetically by evaluatorId - the page begins Builtin.Coherence, then Builtin.Completeness - so every index from evaluators[0] through evaluators[30] holds a different evaluator than AWS serves at that index, and the description at each index therefore belongs to the wrong evaluator. Additionally every built-in entry is stamped with a different fixed instant (epoch 1764547200) than the recorded catalog publication instant, on both createdAt and updatedAt.

Why: ListEvaluators is a paginated read of a fixed catalog, so clients legitimately address it positionally - taking evaluators[0], slicing the first N, or diffing two pages - and under the emulator they silently get a different evaluator than AWS would give them at that position. Clients that cache the catalog keyed on createdAt/updatedAt, or that assert the catalog has not changed since a known publication instant, see a catalog that claims to have been created at an instant AWS never reports. Because status is ACTIVE and the HTTP status is 200, nothing signals that the ordering and the stamps are wrong.

Fix: the ListEvaluators handler's built-in catalog table and its page projection. The catalog must be stored and emitted in AWS's declared order rather than sorted by evaluatorId at projection time, and the built-in entries' createdAt/updatedAt must carry the catalog's publication instant as recorded rather than a locally chosen constant.

Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1 (the only replayed step that reads the built-in catalog).

## Evidence
Fixture bedrock-agentcore-control-catalog-list-evaluators, step task#1, operation ListEvaluators, verdict mismatch. Status matches (expected 200, got 200); the whole evaluators list diverges - the replay reports mismatching keys $.evaluators[0] through $.evaluators[30], i.e. all 31 entries.

Expected $.evaluators[0]: {evaluatorId: 'Builtin.Correctness', evaluatorName: 'Builtin.Correctness', evaluatorArn: 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Correctness', description: "Response Quality Metric. Evaluates whether the information in the agent's response is factually accurate", evaluatorType: 'Builtin', provider: 'AWS', level: 'TRACE', status: 'ACTIVE', createdAt: 1729555200, updatedAt: 1729555200, lockedForModification: true}
Actual   $.evaluators[0]: {evaluatorId: 'Builtin.Coherence', evaluatorName: 'Builtin.Coherence', evaluatorArn: 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Coherence', description: "Response Quality Metric. Evaluates whether the agent's response is internally consistent and follows a logical order", evaluatorType: 'Builtin', provider: 'AWS', level: 'TRACE', status: 'ACTIVE', createdAt: 1764547200, updatedAt: 1764547200, lockedForModification: true}

Expected $.evaluators[1]: Builtin.Faithfulness (createdAt/updatedAt 1729555200).
Actual   $.evaluators[1]: Builtin.Completeness (createdAt/updatedAt 1764547200).

Two independent facts are visible in that diff: (a) the actual page is in ascending evaluatorId order (Coherence, Completeness, ...) while the recorded page is not (Correctness, Faithfulness, ...), so the catalog is being sorted rather than emitted in declared order; (b) every actual entry carries createdAt == updatedAt == 1764547200 where every recorded entry carries 1729555200, so the built-in catalog's publication instant differs. No existing open bedrock-agentcore-control issue covers ListEvaluators or the built-in evaluator catalog (the nearest ones - '...list-response-projections-diverge...', '...list-element-encoders-bypass-the-modeled-output-shape' - are about ListPolicyEngines/ListMemories/ListPolicies member omission and timestamp encoding, not this catalog's order or stamps).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture bedrock-agentcore-control-catalog-list-evaluators.
2. At step task#1 the fixture issues ListEvaluators (POST /evaluators) with no filters.
3. Compare the returned $.evaluators list to the recording element by element: observe that the actual list is sorted ascending by evaluatorId and begins Builtin.Coherence, Builtin.Completeness, whereas the recorded list begins Builtin.Correctness, Builtin.Faithfulness.
4. Compare createdAt/updatedAt on any entry: every actual built-in entry reports epoch 1764547200 where the recording reports epoch 1729555200 for every entry.
5. All 31 indices ($.evaluators[0] .. $.evaluators[30]) therefore mismatch while the HTTP status stays 200.
