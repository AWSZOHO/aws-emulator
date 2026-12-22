Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-test-execution-result-surfaces-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-test-execution-result-surfaces-refusals test-execution-result-items-end-to-end-filter-values
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListTestExecutionResultItems|2xx->4xx|$.testExecutionResults
Issue-Key: lexv2-models|ListTestExecutionResultItems|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: ea33e9c8cd4141a1f94d21c8762a57a57b80e200

# lexv2-models ListTestExecutionResultItems answers 404 ResourceNotFoundException for a test execution the account holds instead of 200 with the requested empty results view

> _Note: this issue was identified against the code base at commit `ea33e9c8cd4141a1f94d21c8762a57a57b80e200`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTestExecutionResultItems

## Description
One net-new cause on the lexv2-models test-execution results read surface. The whole read is unreachable for an execution that has produced no results of the requested type: the emulator refuses the call as a missing resource instead of serving the empty view AWS serves.

Cause 1 of 1 - ListTestExecutionResultItems refuses a readable test execution with ResourceNotFoundException (HTTP 404) where AWS answers HTTP 200 with an empty results view.

AWS: Smithy: ListTestExecutionResultItems (POST /testexecutions/{testExecutionId}/results, success code 200) takes testExecutionId (Id, @length 10..10, @pattern ^[0-9a-zA-Z]+$, @required, httpLabel) and resultFilterBy (TestExecutionResultFilterBy, @required, whose resultTypeFilter is a required TestResultTypeFilter enum selecting WHICH view of the run is served); it returns testExecutionResults (TestExecutionResultItems { overallTestResults, conversationLevelTestResults, intentClassificationTestResults, intentLevelSlotResolutionTestResults, utteranceLevelTestResults }) plus nextToken, and models ResourceNotFoundException (404, documented "You asked to describe a resource that doesn't exist. Check the resource that you are requesting and try again."), ValidationException (400), ServiceQuotaExceededException (402), ThrottlingException (429) and InternalServerException (500). Recorded behavior only for the empty case: for a testExecutionId that names an execution the account holds, AWS answers 200 and populates ONLY the member of testExecutionResults that resultTypeFilter asked for - here overallTestResults with an items list that is PRESENT and EMPTY ([]), the other four members unset - rather than refusing the read. ResourceNotFoundException is reserved for a testExecutionId no execution exists under; an execution that exists but has yielded no result rows of the requested type is a 200 with an empty items list, not a 404.

Emulator: answers HTTP 404 ResourceNotFoundException with no testExecutionResults member at all. The handler's only 404 path is the store-existence check - services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs:218-229 returns ResourceNotFoundException with crate::state::RESOURCE_NOT_FOUND_MESSAGE whenever store.test_executions.get(&input.test_execution_id) misses - so for the executions these fixtures read the emulator is holding no record under the id the read names. Hypothesis: the execution the corpus reads is either never recorded in state.test_executions (StartTestExecution's record is not durable for a run that produces no result rows, or is keyed differently from the id it returns) or is dropped from that map before the read, so the view that should come back empty comes back as a missing resource. The emulator's own aggregation path already supports the empty case correctly: crate::state::overall_test_results(results) over an empty result slice would window to an empty page and serve overallTestResults { items: [] }; it is only the existence gate in front of it that fires.

Why: a client reading test-set execution results cannot distinguish "this execution has no results of this type yet" from "this execution does not exist". Every SDK raises ResourceNotFoundException out of the 404, so polling loops that call ListTestExecutionResultItems after StartTestExecution abort with a not-found error instead of receiving an empty page and retrying, and any console or report that renders a run's overall tally shows the run as deleted. Because the status itself is wrong (404 vs 200) the response carries no testExecutionResults container at all, so even a client that tolerates emptiness has nothing to read.

Fix: the ListTestExecutionResultItems handler's existence gate and the test-execution record it reads (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs, the store.test_executions lookup, together with StartTestExecution's recording of the execution in crate::state::test_executions) - a testExecutionId that names an execution this control plane holds must reach the aggregation path and be served 200 with the requested member of testExecutionResults present (items empty where the run holds no rows of that type), and ResourceNotFoundException must be reserved for an id no execution is recorded under.

Traces: lex-models-v2-test-execution-result-surfaces-refusals#task#3 (same cluster: test-execution-result-items-end-to-end-filter-values#task#1).

Not covered by any open issue. 20261221T165812Z-lexv2-models-list-projections-diverge-from-aws-3.md covers 200-vs-200 body projections on ListSlots, ListTestSetRecords and ListBuiltInSlotTypes and carries no key for this operation; 20261216T213422Z-lexv2-models-10-net-new-causes-refusals-aws.md and 20261217T023320Z-lexv2-models-bot-analyzer-plane-refusal-messages-are.md cover refusal classes/messages on the resource-policy, import/export and bot-analyzer surfaces. None of them touches the test-execution results read.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 48 fixtures replayed, 607 steps, 568 passed, 39 mismatched, score 93.6%). One net-new divergence cluster, service=lexv2-models, operation=ListTestExecutionResultItems, verdict=mismatch, divergence_key "service=lexv2-models|ListTestExecutionResultItems|status=200->404|keys=$.testExecutionResults,status", affected_count=2, owned_by=[] and stub_path="".

Representative: fixture lex-models-v2-test-execution-result-surfaces-refusals, step task#3.
Other cluster member: test-execution-result-items-end-to-end-filter-values, step task#1.

Replay detail, verbatim:
  status: expected 200, got 404
  $.testExecutionResults: missing (expected {'conversationLevelTestResults': None, 'intentClassificationTestResults': None, 'intentLevelSlotResolutionTestResults': None, 'overallTestResults': {'items': []}, 'utteranceLevelTestResults': None}, got None)

Expected (AWS): HTTP 200, body testExecutionResults.overallTestResults.items = [] (present and empty), the other four view members unset, no error shape.
Actual (emulator): HTTP 404, ResourceNotFoundException (x-amzn-errortype ResourceNotFoundException), no testExecutionResults member; the message is the service-wide not-found sentence crate::state::RESOURCE_NOT_FOUND_MESSAGE emitted at services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs:224. The fixed text of that sentence is the service's generic "resource does not exist" wording and its only variable part is the resource label; the recorded AWS response for this call is a success, so AWS emits no message here at all.

Status 200 vs 404 and the absence of the testExecutionResults container are the requirements; the concrete testExecutionId, bot/alias ids and timestamps in the recording are per-run values and are not.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (48 fixtures).
2. Replay fixture lex-models-v2-test-execution-result-surfaces-refusals up to step task#3: after the refusal steps of that fixture, it issues POST /testexecutions/{testExecutionId}/results with resultFilterBy.resultTypeFilter selecting the overall view for a test execution the corpus established.
3. Observe the response status: the emulator answers 404 ResourceNotFoundException; the recorded AWS response is 200 with testExecutionResults.overallTestResults.items = [].
4. Replay fixture test-execution-result-items-end-to-end-filter-values step task#1 for the same call shape (overall view, conversation-level end-to-end filter values) and observe the same 404.
5. Confirm the locus: the only 404 branch in services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_test_execution_result_items.rs is the store.test_executions.get(&input.test_execution_id) miss at lines 218-229 - the id the read names is not present in the test-execution store, so the aggregation path (crate::state::overall_test_results) that would serve the empty page is never reached.
