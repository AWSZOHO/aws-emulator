Issue-Source: trace-sweep-divergence
Issue-Trace: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-workflow-trigger-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartDataQualityRulesetEvaluationRun|2xx->2xx|$.RunId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].DestinationId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].SourceId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Nodes[*].UniqueId
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f3bd3e60bbf1ce11327160d1e74de7de381716b7

# glue identifier allocators: StartDataQualityRulesetEvaluationRun RunId and GetWorkflow graph node ids diverge from the recorded issued forms

> _Note: this issue was identified against the code base at commit `f3bd3e60bbf1ce11327160d1e74de7de381716b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDataQualityRulesetEvaluationRun

## Description
Two net-new causes, one shared fault: identifiers these Glue responses MINT are composed by the emulator as bare 32-character lowercase hex digests (optionally behind an emulator-chosen prefix), which is not the form the service issues for those members. Both responses answer 200 and every other member matches; the divergence is confined to the issued FORM of the generated identifier. Both causes are service glue, and the replay reports owned_by: [] and stub_path: "" for each, so no OPEN issue carries either replay key.

Note on prior art: the issue 20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md carried both of these replay keys but is RESOLVED (its causes 1, 2 and 4 were DECLINED there, and 20261130T033634Z-glue-3-net-new-causes-read-responses-carry.md is likewise resolved after declining the graph-node keys), so neither covers these failures and the corpus still diverges on them. The open issue 20261216T003124Z-glue-listconnectiontypes-catalogue-capabilities-and-publishdataqualityresultv2-resultid-are.md records the SAME minting fault for PublishDataQualityResultV2's ResultId ('dqresult-' + 32 hex) and names the data-quality id allocator, but it carries neither of these operations nor either of these replay keys.

Cause 1 of 2: StartDataQualityRulesetEvaluationRun returns a RunId that is not the form Glue issues for a data-quality ruleset-evaluation run.
AWS: Smithy: StartDataQualityRulesetEvaluationRun output member RunId targets HashString, @length 1..255, pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$ — the model states a length and a printable-character class and nothing that fixes the issued form; errors ConflictException / EntityNotFoundException / InvalidInputException / OperationTimeoutException (400) and InternalServiceException (500); the operation is @idempotent and takes a ClientToken. The issued form is therefore recorded behavior only: the fixture step asserts the SHAPE of the run identifier (reported as '<shaped-not-asserted>'), not a literal value, and the recording is the statement of what AWS issues. The run id is the handle every subsequent GetDataQualityRulesetEvaluationRun / CancelDataQualityRulesetEvaluationRun call addresses the run by.
Emulator: 200 with $.RunId a value_mismatch against that shape assertion — the handler mints the literal prefix 'dqrun-' followed by 32 lowercase hexadecimal characters. The particular digest in any one replay is a per-run value and is NOT the requirement; the composed FORM is (fixed text 'dqrun-' plus a 32-char hex digest supplied by the emulator's id generator).
Why: a client that validates, stores, routes on or parses the run identifier — or a tool that round-trips it into a data-quality read — is handed a value AWS would never issue, so any consumer that checks the identifier's form rejects it, and run ids recorded from real AWS cannot be replayed against the emulator (or vice versa).
Fix: the data-quality run-identifier allocator used by the StartDataQualityRulesetEvaluationRun handler (the same id-minting component that mints PublishDataQualityResultV2's 'dqresult-' ResultId); the member is present and well-typed, so this is the allocator, not the serializer.
Traces: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9.

Cause 2 of 2: GetWorkflow returns workflow-graph node identifiers (and the edge endpoints that reference them) in a form Glue does not issue.
AWS: Smithy: Workflow.Graph is a WorkflowGraph of Nodes (NodeList of Node) and Edges (EdgeList of Edge); Node.UniqueId targets NameString, @length 1..255, pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$, documented as "The unique Id assigned to the node within the workflow"; Edge.SourceId and Edge.DestinationId target the same NameString and are documented as the unique id of the node the edge starts/ends at. GetWorkflow's errors are EntityNotFoundException / InvalidInputException / OperationTimeoutException (400) and InternalServiceException (500). The model fixes no pattern on the id, so the issued form is recorded behavior only: the fixture asserts the shape of each node id ('<shaped-not-asserted>'), and the recording states the form AWS assigns a node within a workflow graph. The structural invariant the recording also carries is that an edge's SourceId/DestinationId equal the UniqueId of the nodes they join.
Emulator: 200 with four value_mismatches in one response — $.Workflow.Graph.Nodes[0].UniqueId, $.Workflow.Graph.Nodes[1].UniqueId and the $.Workflow.Graph.Edges[0].SourceId / $.Workflow.Graph.Edges[0].DestinationId that reference them are each a bare 32-character lowercase hex digest. The digests are internally consistent (the edge endpoints do equal the node ids) and are per-run values, so the defect is the composed form itself, not the specific digests.
Why: a client or console that renders or resolves a workflow graph resolves nodes by UniqueId; given an identifier form AWS never issues, any consumer that validates or pattern-matches the node id (or correlates a node id back to the trigger/job/crawler component it represents) fails to resolve the graph, even though the edges are self-consistent inside the one response.
Fix: the workflow graph node/edge id allocator that the GetWorkflow handler (or the workflow state that stores the graph) uses when assigning a node's UniqueId and the edge endpoints derived from it.
Traces: glue-workflow-trigger-lifecycle#task#7.

## Evidence
Cause 1 (glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9, StartDataQualityRulesetEvaluationRun, expected 200 -> actual 200): divergence_key service=glue|StartDataQualityRulesetEvaluationRun|status=200->200|keys=$.RunId. detail: "$.RunId: value_mismatch (expected '<shaped-not-asserted>', got 'dqrun-4c44ce68ac8e8db47d6710be099a461e')". The step asserts the issued form of the run identifier; the emulator's 'dqrun-' + 32 lowercase hex fails it. affected_count 1. owned_by [], stub_path "".

Cause 2 (glue-workflow-trigger-lifecycle#task#7, GetWorkflow, expected 200 -> actual 200): divergence_key service=glue|GetWorkflow|status=200->200|keys=$.Workflow.Graph.Edges[0].DestinationId,$.Workflow.Graph.Edges[0].SourceId,$.Workflow.Graph.Nodes[0].UniqueId,$.Workflow.Graph.Nodes[1].UniqueId. detail: "$.Workflow.Graph.Edges[0].DestinationId: value_mismatch (expected '<shaped-not-asserted>', got '81926c9f73c37e92f09bc43d54931c54')\n$.Workflow.Graph.Edges[0].SourceId: value_mismatch (expected '<shaped-not-asserted>', got '2b978b3f4429fd1a0e67ee4e01d92a76')\n$.Workflow.Graph.Nodes[0].UniqueId: value_mismatch (expected '<shaped-not-asserted>', got '2b978b3f4429fd1a0e67ee4e01d92a76')\n$.Workflow.Graph.Nodes[1].UniqueId: value_mismatch (expected '<shaped-not-asserted>', got '81926c9f73c37e92f09bc43d54931c54')". All four are 32-char lowercase hex digests; the edge endpoints do match the node ids, so only the issued form diverges. affected_count 1. owned_by [], stub_path "".

Replay summary for this run: trace_set simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, 2385 steps (2173 passed, 199 mismatched), score 91.1%, 55 divergence clusters — 53 of which are already owned by open issues or filed stubs; these 2 are the net-new ones.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect the two steps below; both must be re-replayed and must pass before this issue is closed.
(1) glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9 — call StartDataQualityRulesetEvaluationRun with a valid DataSource, Role and RulesetNames, and compare the issued form of $.RunId against the recorded shape (the emulator returns 'dqrun-' + 32 lowercase hex).
(2) glue-workflow-trigger-lifecycle#task#7 — create a workflow with triggers/jobs, then call GetWorkflow with IncludeGraph=true and compare the issued form of $.Workflow.Graph.Nodes[*].UniqueId and $.Workflow.Graph.Edges[*].SourceId/DestinationId against the recorded shape (the emulator returns bare 32-char lowercase hex digests).

## Resolution

Both causes are DECLINED, and the rule each one is about is now pinned end to end.

Cause 1, the ruleset evaluation `RunId`, and cause 2, the workflow graph `Node$UniqueId` with the
`Edge$SourceId`/`DestinationId` that reference it, are values the SERVICE generates per creation.
Neither member's shape fixes a form (`HashString` and `NameString`, length and a printable-character
class, no pattern), so what is left to require of such a value are its invariants, and the service
holds all of them: the id is minted when the record is created or the node enters the graph, stored
with it, reported unchanged by every later read (the single read and the batch read of a run alike),
unique among the records or nodes of its scope, opaque — nothing of the request that created it can
be read out of it — and it is the handle every later call addresses that record by. The run id
additionally carries the one grammar the service's OWN recorded refusal states for it
(`Invalid RunId: must start with 'dqrun-'`), so a minted id is never one the reads reject.

The recorded assertion accepts no issued form this service composes, which is why neither cause is a
form this fix could reach: for the run id, `dqrun-` over 32 lowercase hexadecimal characters (in
place today), over 64, and a v4 UUID were each replayed by the closed report
20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md and diverged identically; for
the graph node ids, ten forms — the component-derived `<type>_<name>`, the bare component name, an
upper-cased `<TYPE>_<name>`, a 16-, 32- and 64-hex digest, a v4 UUID, the component's Glue ARN, a
`wnode-`-prefixed digest, a `<workflow>_<name>` composition and a per-graph ordinal — were replayed
by 20261130T033634Z-glue-3-net-new-causes-read-responses-carry.md and diverged identically. The
replay withholds the recorded values and compares them literally, so what the fixture pins is one
environment's generated digits, which no rule reproduces.

Pinned by `tests/all/generated_identifier_form.rs`: the suite already held the graph-node half (a
node is addressed by the id the workflow assigned it, the edges reference exactly those ids, two
reads of an unchanged graph agree, and a node placed again is a new node with an id of its own), and
this round adds the run half — a table of starts differing in which `DataSource` member carries the
table, how many rulesets the start evaluates and which optional members it names, each asserting the
minted `RunId`'s grammar, its uniqueness, that both reads of the run report it under that id, that
nothing of the start can be read out of it, and that the same start made again is another run with
an id of its own.
