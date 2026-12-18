Issue-Source: trace-sweep-divergence
Issue-Trace: connect-flow-and-module-alias-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-flow-and-module-alias-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|UpdateContactFlowContent|4xx->4xx|$.problems[*].message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 771217e3716f0eceaf3cd38ff6f86104c26aff69

# connect UpdateContactFlowContent: InvalidContactFlowException problem detail is emulator-authored prose instead of AWS's "Invalid property value. Path: <property>"

> _Note: this issue was identified against the code base at commit `771217e3716f0eceaf3cd38ff6f86104c26aff69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContactFlowContent

## Description
Cause 1 of 1: UpdateContactFlowContent refuses flow content whose StartAction does not name one of the actions declared in the same content. The HTTP status (400) and the error shape (InvalidContactFlowException, with a non-empty `problems` list of ProblemDetail) are correct, but the text inside problems[0].message is written by the emulator rather than taken from AWS's flow-validation vocabulary.

AWS: Smithy model services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json — UpdateContactFlowContent (POST /contact-flows/{InstanceId}/{ContactFlowId}/content) models InvalidContactFlowException (client, httpError 400), whose single member `problems` targets Problems (@length min 1 max 50) of ProblemDetail{message: ProblemMessageString @length min 1 max 256, doc "The problem detail's message"}. The model does not spell the message text, so for the wording this is recorded behavior only: the recorded AWS response for a flow whose StartAction does not resolve to a declared action is 400 with problems[0].message = "Invalid property value. Path: StartAction". The requirement is that template: the fixed text "Invalid property value. Path: " followed by the variable part — the dotted/JSON path of the offending property inside the submitted Content (here the top-level "StartAction" member; for a nested defect it is that member's path). The path is taken from the request's Content, it is not a constant. One ProblemDetail is emitted per offending property.

Emulator: for the same request the emulator answers 400 InvalidContactFlowException but serves problems[0].message = "The flow content's StartAction must name one of its actions" — a sentence describing the rule rather than AWS's "Invalid property value. Path: <property-path>" form. Replay detail: `$.problems[0].message: value_mismatch (expected 'Invalid property value. Path: StartAction', got "The flow content's StartAction must name one of its actions")`.

Why: flow authoring tools and CI pipelines parse problems[].message to point an author at the offending property — the Connect console and the AWS-provided flow linters key on the "Invalid property value. Path: " prefix and read the path that follows it to highlight the field. Against the emulator the prefix never appears and no path is extractable, so a client that relies on AWS's behavior reports an unlocalizable "unknown validation failure" and cannot attribute the defect to StartAction. Any assertion or diff on the refusal text also fails, even though the status and the error shape look right.

Fix: the UpdateContactFlowContent handler's flow-content validation, where the InvalidContactFlowException ProblemDetail list is built — each failing content property should emit a ProblemDetail whose message is the "Invalid property value. Path: " prefix plus that property's path within Content, instead of a hand-written explanation of the rule. The same builder serves the other flow-content writes (CreateContactFlow / UpdateContactFlowMetadata-adjacent validation), so it should be fixed once at the shared problem-detail construction. No open issue covers this: the nearest connect issues (20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry, 20261214T152541Z-connect-prompt-not-found-refusals-serve-the-constant) cover MaxResults/not-found refusal text on queue and prompt operations, not the flow-content ProblemDetail vocabulary, and the replay marks this cluster as owned by neither.

Traces: connect-flow-and-module-alias-lifecycle#task#5 (UpdateContactFlowContent, expected 400 / actual 400, key $.problems[0].message).

## Evidence
Fixture connect-flow-and-module-alias-lifecycle, step task#5, operation UpdateContactFlowContent (service connect).
Expected status 400, actual status 400 — shape and status agree; only the problem-detail text diverges.
Expected: $.problems[0].message == "Invalid property value. Path: StartAction"
Actual:   $.problems[0].message == "The flow content's StartAction must name one of its actions"
Fixed text of the AWS message: "Invalid property value. Path: ". Variable part: "StartAction", the path of the offending property inside the submitted Content (taken from the request, not a constant).
Divergence key: service=connect|UpdateContactFlowContent|status=400->400|keys=$.problems[0].message
Model citation: InvalidContactFlowException{problems: Problems @length 1..50 of ProblemDetail{message: ProblemMessageString @length 1..256}}, bound as a client error with httpError 400 on UpdateContactFlowContent.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture connect-flow-and-module-alias-lifecycle.
2. At step task#5 the fixture POSTs /contact-flows/{InstanceId}/{ContactFlowId}/content with flow Content whose StartAction does not name any action declared in that same Content.
3. Observe the 400 InvalidContactFlowException body: problems[0].message is "The flow content's StartAction must name one of its actions".
4. AWS answers 400 InvalidContactFlowException with problems[0].message = "Invalid property value. Path: StartAction" — the fixed prefix "Invalid property value. Path: " followed by the offending property's path from the request Content.
5. Equivalently: replay_wire_corpus() reports the cluster service=connect|UpdateContactFlowContent|status=400->400|keys=$.problems[0].message.
