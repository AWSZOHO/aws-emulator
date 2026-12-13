Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-dataset-examples-update-in-place
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-dataset-examples-update-in-place bedrock-agentcore-control-list-policy-engines-page-size-bounds bedrock-agentcore-control-update-policy-engine-description-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListDatasetExamples|2xx->2xx|$.examples[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_8250f3fb0f"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_8250f3fb0f"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_85ddac7f56"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_85ddac7f56"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|4xx->4xx|$.fieldList[*].message
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-identifier-constraint-violations-answer-403-accessdeniedexception-instead-of.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: aa09159304a73eb97581b75e62ba41e7914191f1

# List projections and validation messages diverge: stale example updates, sorted capability order, missing value length (3 causes)

> _Note: this issue was identified against the code base at commit `aa09159304a73eb97581b75e62ba41e7914191f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDatasetExamples

## Description
Three net-new divergences on bedrock-agentcore-control, all cases where a response reproduces the emulator's own internal representation (insertion order, an alphabetically sorted key set, a home-grown message template) instead of what AWS puts on the wire. THREE separate causes must be closed before this issue is resolved; each is listed below with its own fixture and step.

Cause 1 of 3: an in-place update of an existing dataset example is not applied - ListDatasetExamples keeps the pre-update example content and its original position.
AWS: Smithy: AddDatasetExamples (POST /datasets/{datasetId}/examples/add, 202) returns exampleIds and addedCount; ListDatasetExamples (POST /datasets/{datasetId}/examples/list, 200) returns the @required member examples -> DatasetExampleList, whose member is a free-form SensitiveJson document, so each element is the example document itself (carrying its exampleId/scenario_id and turns). The model does not constrain list order or restate replacement semantics, so for those two points this is recorded behavior only: the recording shows that re-adding an example whose example id already exists REPLACES that example's content (the listed document carries the new turns), and that the replaced example is projected in most-recently-written position - the listing orders the untouched example first and the just-updated one last.
Emulator: status 200 and the right number of elements, but the update is invisible: the example that was re-added still carries its original turns (one turn, the pre-update text) and still occupies its original index, while the untouched example is pushed to the later index. Replay reports $.examples[0] extra and $.examples[1] missing for the same two logical examples - i.e. both the content of the updated example and the order of the list are wrong.
Why: a client that updates an example and then reads the dataset back sees its write silently lost - it gets the old turns with a 200 and no error, so dataset curation (fix a bad example, re-publish) produces a version built from stale content; code that assumes the list reflects the last write, or that takes the final element as the most recently written example, picks the wrong document.
Fix: the AddDatasetExamples handler's state mutation together with the dataset-examples state (the example store must replace an existing example id in place of appending/ignoring, and must record write order), and the ListDatasetExamples projection that reads it out.
Traces: bedrock-agentcore-control-dataset-examples-update-in-place#task#7.

Cause 2 of 3: ListPolicyEngines emits the built-in guardrail capability `required` field lists in alphabetical order instead of the order AWS returns.
AWS: Smithy: ListPolicyEngines (GET /policy-engines, 200) output member policyEngines -> PolicyEngines; each PolicyEngine carries policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations (map, @length 0..7), whose provider value exposes providerCapabilities -> PolicyInformationProviderCapabilities (map, @length 0..20) of PolicyInformationProviderCapability; each capability's @required outputType targets PolicyInformationProviderParameterType, whose member `required` targets PolicyInformationProviderRequiredFields (list, @length 0..35) documented as "The names of the fields that are always present, when parameterType is record". The member is a LIST, so its order is part of the response; the specific order of the built-in BedrockGuardrails capability fields is recorded behavior only - the recording shows the Bedrock Guardrails category order for BedrockGuardrails::ContentFilter (VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS) and the corresponding documented ordering for BedrockGuardrails::SensitiveInformation, neither of which is alphabetical.
Emulator: status 200, the capability maps are present, but every `required` list is emitted sorted lexicographically - ContentFilter comes back HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE, and SensitiveInformation likewise starts AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER... where AWS has CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME at those indices. Replay reports an index-by-index value_mismatch across both capabilities' `required` lists for every listed engine.
Why: a client that reads outputType.required positionally (building a UI column order, mapping a positional result tuple from a record-typed check, or diffing the capability descriptor against a stored copy) gets fields in an order AWS never returns, so positional reads bind the wrong category and descriptor comparisons report a spurious change.
Emulator note: the capability descriptor is almost certainly built by iterating a sorted/BTree-keyed collection; the field list must be emitted in its declared order, not a derived one.
Fix: the built-in BedrockGuardrails provider-capability descriptor in the policy-engine state/catalog plus the ListPolicyEngines response projection - preserve the declared field order of PolicyInformationProviderParameterType.required rather than serializing from a sorted container.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6. Related but NOT covering: open issue 20261210T230807Z-bedrock-agentcore-control-policy-engine-and-summary-list-projections-lose-modeled.md carries replay keys for the same fixture/step on a different key ($.policyEngines[...].policyInformationProviderConfiguration missing entirely); the ordering divergence inside providerCapabilities is reported with no owner.

Cause 3 of 3: the length-constraint ValidationException message omits the offending value's length.
AWS: Smithy: UpdatePolicyEngine (PATCH /policy-engines/{policyEngineId}, 202) input member description -> UpdatedDescription, whose optionalValue targets Description with @length(min:1, max:4096); a violation is ValidationException (httpError 400). For a LENGTH constraint AWS words the message with the measured length of the supplied value: the fixed text is "<N> validation error(s) detected. Value with length <L> at '<member path>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive", and the same sentence is repeated in fieldList[].message for the offending member. The variable parts are the error count, the measured length L of the request value, the member path, and the modeled min/max; only the fixed text is literal.
Emulator: status 400 and ValidationException with the right member path and the right bounds, but the "with length <L>" clause is dropped from both $.message and $.fieldList[0].message - it answers "1 validation error detected. Value at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive" where AWS answers "1 validation error detected. Value with length 4097 at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive" (4097 being the length of the value in that request, not a literal).
Why: the message is the only place AWS reports how far over the limit the caller was; clients and operators that surface or parse it (log scrapers, retry logic that trims to the limit, test assertions on the AWS wording) lose that datum, and any client matching AWS's message text fails against the emulator.
Fix: the shared constraint-violation message formatter used by the service's input validation - the length-constraint branch must interpolate the measured value length into the "Value with length <L> at '<path>'" prefix for both the top-level message and each fieldList entry (the range/pattern branches keep their own wording).
Traces: bedrock-agentcore-control-update-policy-engine-description-bounds#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 729 steps, 630 passed, score 86.4%, 44 divergence clusters of which these 3 are reported with no owning issue and no blocking stub.

Cause 1 - ListDatasetExamples, fixture bedrock-agentcore-control-dataset-examples-update-in-place step task#7:
  expected status 200, actual status 200
  $.examples[1]: missing - expected the refund-request example in its post-update form {exampleId: 'refund-request', scenario_id: 'refund-request', turns: [{input: 'Please refund order 1001 to my original card.'}, {input: 'How long will the refund take?'}]}, got {exampleId: 'store-hours', ...}
  $.examples[0]: extra - expected {exampleId: 'store-hours', scenario_id: 'store-hours', turns: [{input: 'When does the store open on Sunday?'}]}, got the PRE-update refund-request {exampleId: 'refund-request', turns: [{input: 'I would like a refund for order 1001.'}]}
  So the re-added example kept its old single turn and its old index; the untouched example moved to the end. (The example ids and turn texts above are this fixture's payload; the requirement is that a re-added example id replaces the stored document and is projected last.)

Cause 2 - ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6:
  expected status 200, actual status 200
  $.policyEngines[...].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::ContentFilter".outputType.required[0..4]: value_mismatch - expected VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS; got HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE (lexicographic)
  ..."BedrockGuardrails::SensitiveInformation".outputType.required[2..4]: value_mismatch - expected CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME; got AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER; the cluster covers required[2]..required[30] of that list for both engines in the page.
  (The engine names in the key are per-run generated values; the divergence is the element order, which is identical for every engine.)

Cause 3 - UpdatePolicyEngine, fixture bedrock-agentcore-control-update-policy-engine-description-bounds step task#4:
  expected status 400, actual status 400 (ValidationException both sides)
  $.message: value_mismatch - expected "1 validation error detected. Value with length 4097 at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive", got "1 validation error detected. Value at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive"
  $.fieldList[0].message: value_mismatch - expected "Value with length 4097 at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive", got the same sentence without "with length 4097"
  Fixed text: "<N> validation error detected. Value with length <L> at '<path>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive". Variable: N (error count), L (length of the submitted value, 4097 in this run), the member path from the request, and min/max from the model (Description @length 1..4096).

Model basis: ListDatasetExamples output examples @required -> DatasetExampleList (member: SensitiveJson document); AddDatasetExamples returns exampleIds/addedCount; PolicyInformationProviderParameterType.required -> PolicyInformationProviderRequiredFields (list, @length 0..35); UpdatePolicyEngine input description -> UpdatedDescription.optionalValue -> Description @length(1,4096), error ValidationException (400).

## Steps to Reproduce
Cause 1: create a dataset, AddDatasetExamples with two examples (e.g. ids store-hours and refund-request), then AddDatasetExamples again with the SAME refund-request id and different turns, then call ListDatasetExamples on the DRAFT version - the emulator returns the original refund-request document at its original index, where AWS returns the replaced document last. Replay bedrock-agentcore-control-dataset-examples-update-in-place#task#7.

Cause 2: create one or more policy engines, call ListPolicyEngines, and read policyEngines[].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities["BedrockGuardrails::ContentFilter"].outputType.required (and the same for ::SensitiveInformation) - the field names come back alphabetically sorted rather than in the order AWS returns. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 3: call UpdatePolicyEngine on an existing engine with description.optionalValue one character over the limit (4097 characters) - the 400 ValidationException message and fieldList[0].message omit the "with length 4097" clause. Replay bedrock-agentcore-control-update-policy-engine-description-bounds#task#4.

All three reproduce by replaying the simparity-wire-aws-v1 corpus against the emulator built from this branch.
