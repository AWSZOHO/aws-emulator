Issue-Source: trace-sweep-divergence
Issue-Trace: context-agent-context-missing-and-invalid-refusals
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-agent-context-missing-and-invalid-refusals context-change-set-missing-and-invalid-requests context-connection-request-envelopes context-curation-proposal-missing-and-invalid-refused
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context|UpdateAgentContext|4xx->4xx|$.message
Issue-Key: context|SearchAgentContext|4xx->4xx|$.message
Issue-Key: context|ListChangeSets|4xx->4xx|$.message
Issue-Key: context|UpdateChangeSet|4xx->4xx|$.message
Issue-Key: context|CreateConnection|4xx->4xx|$.message
Issue-Key: context|ListConnections|4xx->4xx|$.message
Issue-Key: context|GetCurationProposal|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 88832b8d892dd10fdfacbb9ce63c015d952cda8a

# context ValidationException messages interpolate the rejected value and anchor the pattern (7 causes)

> _Note: this issue was identified against the code base at commit `88832b8d892dd10fdfacbb9ce63c015d952cda8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAgentContext

## Description
The context emulator returns the right status (400) and the right error shape (ValidationException) for every modelled input-constraint refusal, but it formats ValidationException.message differently from AWS in two systematic ways: (a) it splices the rejected value into the message where AWS states the constraint without echoing the value, and (b) it reproduces a @pattern constraint with the model's ^...$ anchors where AWS renders the bare expression. The 7 causes below are the distinct operation/constraint-kind combinations the corpus exercises; all of them share the one message formatter.

The AWS template for this error class is: "<n> validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must <constraint phrase>". Its fixed text is "<n> validation error detected: Value at '", "' failed to satisfy constraint: Member must "; its variable parts are the member name taken from the request and the limit/pattern taken from the model. The rejected value itself is NOT part of the template. Recorded ids, strings and numbers below are examples filling that template, not requirements.

Cause 1 of 7: UpdateAgentContext, description over its length maximum.
AWS: Smithy: UpdateAgentContext.description -> UserDefinedString @length min 0 max 1024; error ValidationException httpError 400. Recorded response: 400 with message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024" (value omitted; member name from the request, 1024 from the model).
Emulator: 400 with "1 validation error detected: Value 'dddd...[1025 bytes]' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024" - the whole rejected 1025-byte string is interpolated.
Why: a client matching AWS's refusal text (or logging it) gets an unbounded echo of its own payload instead of the documented sentence, and any assertion on the message fails.
Fix: the context service's shared ValidationException message formatter, length-maximum branch.
Traces: context-agent-context-missing-and-invalid-refusals#task#4.

Cause 2 of 7: SearchAgentContext, maxResults above its range maximum.
AWS: Smithy: SearchAgentContext.maxResults @range min 1 max 50; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50".
Emulator: 400, "1 validation error detected: Value '51' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50".
Why: same - the refusal text is not AWS's.
Fix: same formatter, range-maximum branch.
Traces: context-agent-context-missing-and-invalid-refusals#task#5.

Cause 3 of 7: ListChangeSets, required member status absent.
AWS: Smithy: ListChangeSets.status -> ChangeSetStatus, required; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must not be null".
Emulator: 400, "1 validation error detected: Value null at 'status' failed to satisfy constraint: Member must not be null" - it emits the placeholder "Value null at" where AWS emits "Value at".
Why: the missing-required-member message, the most commonly asserted of the class, does not match AWS.
Fix: same formatter, required/not-null branch.
Traces: context-change-set-missing-and-invalid-requests#task#6.

Cause 4 of 7: UpdateChangeSet, changeSetVersion below its range minimum.
AWS: Smithy: UpdateChangeSet.changeSetVersion -> ChangeSetVersionInteger @range min 1, required; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'changeSetVersion' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400, "1 validation error detected: Value '0' at 'changeSetVersion' failed to satisfy constraint: Member must have value greater than or equal to 1".
Fix: same formatter, range-minimum branch.
Traces: context-change-set-missing-and-invalid-requests#task#7.

Cause 5 of 7: CreateConnection, name below its length minimum.
AWS: Smithy: CreateConnection.name -> ResourceName @length min 3 max 63, required; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 3".
Emulator: 400, "1 validation error detected: Value 'ab' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 3".
Fix: same formatter, length-minimum branch.
Traces: context-connection-request-envelopes#task#1 (the cluster also covers task#2).

Cause 6 of 7: ListConnections, maxResults above its range maximum.
AWS: Smithy: ListConnections.maxResults -> MaxResults @range min 1 max 100; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Emulator: 400, "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Fix: same formatter, range-maximum branch (confirms the fault is not per-operation).
Traces: context-connection-request-envelopes#task#6.

Cause 7 of 7: GetCurationProposal, curationProposalId violating its pattern - two faults in one message.
AWS: Smithy: GetCurationProposal.curationProposalId -> CurationProposalId @length min 1 max 64, @pattern "^[a-z0-9]+(-[a-z0-9]+)*$", required; ValidationException 400. Recorded: 400, "1 validation error detected: Value at 'curationProposalId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]+(-[a-z0-9]+)*" - AWS omits the value AND renders the expression without the leading ^ and trailing $.
Emulator: 400, "1 validation error detected: Value 'CP_UPPER' at 'curationProposalId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]+(-[a-z0-9]+)*$" - the value is echoed and the model's anchors are left on.
Why: a client that compiles or displays the quoted expression gets a different expression from the one AWS publishes for the member.
Fix: same formatter, pattern branch - strip the anchors the model carries when rendering the expression.
Traces: context-curation-proposal-missing-and-invalid-refused#task#5.

No open issue covers the context service; the nearest-sounding open issues (e.g. 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md) are other services.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 7 mismatch clusters, all verdict=mismatch with expected_status == actual_status (status and error shape correct, $.message diverging):
- context-agent-context-missing-and-invalid-refusals#task#4 UpdateAgentContext 400->400: expected "...Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024", got "...Value 'dddd...[1025 bytes]' at 'description' ...".
- context-agent-context-missing-and-invalid-refusals#task#5 SearchAgentContext 400->400: expected "...Value at 'maxResults' ... less than or equal to 50", got "...Value '51' at 'maxResults' ...".
- context-change-set-missing-and-invalid-requests#task#6 ListChangeSets 400->400: expected "...Value at 'status' failed to satisfy constraint: Member must not be null", got "...Value null at 'status' ...".
- context-change-set-missing-and-invalid-requests#task#7 UpdateChangeSet 400->400: expected "...Value at 'changeSetVersion' ... greater than or equal to 1", got "...Value '0' at 'changeSetVersion' ...".
- context-connection-request-envelopes#task#1 (and #task#2) CreateConnection 400->400: expected "...Value at 'name' ... length greater than or equal to 3", got "...Value 'ab' at 'name' ...".
- context-connection-request-envelopes#task#6 ListConnections 400->400: expected "...Value at 'maxResults' ... less than or equal to 100", got "...Value '101' at 'maxResults' ...".
- context-curation-proposal-missing-and-invalid-refused#task#5 GetCurationProposal 400->400: expected "...Value at 'curationProposalId' ... regular expression pattern: [a-z0-9]+(-[a-z0-9]+)*", got "...Value 'CP_UPPER' at 'curationProposalId' ... regular expression pattern: ^[a-z0-9]+(-[a-z0-9]+)*$".
Model evidence: smithy_query on services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json confirms every constraint quoted above (description @length 0..1024, SearchAgentContext.maxResults @range 1..50, ListChangeSets.status required, UpdateChangeSet.changeSetVersion @range min 1, CreateConnection.name @length 3..63, ListConnections.maxResults @range 1..100, CurationProposalId @pattern ^[a-z0-9]+(-[a-z0-9]+)*$) and that ValidationException is httpError 400 with a required message member.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Inspect the ValidationException bodies of: context-agent-context-missing-and-invalid-refusals steps task#4 and task#5; context-change-set-missing-and-invalid-requests steps task#6 and task#7; context-connection-request-envelopes steps task#1 and task#6; context-curation-proposal-missing-and-invalid-refused step task#5.
4. Each returns the expected 400 and ValidationException shape but a $.message that echoes the rejected value (and, for task#5 of the curation-proposal fixture, an anchored regular expression) instead of AWS's "<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must <constraint>".
