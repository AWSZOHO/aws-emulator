Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-stack-and-event-timestamps-utc-iso8601
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-stack-and-event-timestamps-utc-iso8601 cloudformation-change-set-create-and-execute cloudformation-kbdeps-replace-kb-export-while-imported
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackEvents|2xx->2xx|$.DescribeStackEventsResponse.DescribeStackEventsResult.StackEvents.member[*]
Issue-Key: cloudformation|DescribeEvents|2xx->2xx|$.DescribeEventsResponse.DescribeEventsResult.OperationEvents.member[*].OperationStatus
Issue-Key: cloudformation|DescribeEvents|2xx->2xx|$.DescribeEventsResponse.DescribeEventsResult.OperationEvents.member[*].OperationType
Issue-Related: 20261029T171940Z-cloudformation-change-set-previews-operation-events-and-the.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 9ae98e2e63135a328e159c195e147031a1abaf83

# CloudFormation event history diverges: DescribeStackEvents records and DescribeEvents operation sequences

> _Note: this issue was identified against the code base at commit `9ae98e2e63135a328e159c195e147031a1abaf83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Three net-new causes, all in CloudFormation's event-history read paths (DescribeStackEvents and DescribeEvents). The emulator answers 200 in every case, but the event records it serves differ from AWS's in shape, in membership and in the operation sequence they describe. All three MUST be closed before this issue is submitted.

Cause 1 of 3: DescribeStackEvents omits the ResourceStatusReason member from stack events (fixture cfn-stack-and-event-timestamps-utc-iso8601, step task#6).
AWS: Smithy model com.amazonaws.cloudformation#StackEvent member ResourceStatusReason (target ResourceStatusReason, doc "Success/failure message associated with the resource."). The recorded AWS DescribeStackEvents page carries ResourceStatusReason on the stack-level event record even when it has no reason text — the recorded value for the stack's own UPDATE_COMPLETE event is the member present with a null/empty value. Recorded behavior for everything else in the record: EventId / Timestamp / ClientRequestToken are shape-asserted only.
Emulator: the served event record for that same event carries StackId, EventId, StackName, OperationId, LogicalResourceId, PhysicalResourceId, ResourceType, Timestamp, ResourceStatus (UPDATE_COMPLETE) and ClientRequestToken, and has NO ResourceStatusReason member at all, so the comparison reports StackEvents.member[0] as missing. Every member of the returned page (member[0] through member[10]) is reported as diverging, i.e. the defect is systematic across the serialized event list, not confined to one record; only member[0]'s full diff survives in the replay output (the detail string is truncated after member[1]).
Why: a client that reads event.ResourceStatusReason to explain a stack transition (the CLI `describe-stack-events` table, CDK/CFN deploy progress printers, any rollback-diagnosis tooling) sees the member absent rather than present-and-empty, so SDKs that distinguish "absent" from "empty" take a different branch, and any assertion over the full event record fails.
Fix: the DescribeStackEvents response serializer / StackEvent record projection in the cloudformation service crate — emit every modeled StackEvent member AWS emits, including ResourceStatusReason when the stored event has no reason.
Traces: cfn-stack-and-event-timestamps-utc-iso8601#task#6 (DescribeStackEvents, 200 vs 200, keys StackEvents.member[0]..member[10]).

Cause 2 of 3: after a change set is created and executed, DescribeEvents reports the wrong operation-event sequence — wrong OperationType, wrong OperationStatus, wrong per-resource ResourceStatus and one extra event (fixture cloudformation-change-set-create-and-execute, step task#8).
AWS: Smithy model com.amazonaws.cloudformation#OperationEvent members OperationType, OperationStatus (target BeaconStackOperationStatus), EventType, ResourceStatus, StartTime, EndTime. Recorded behavior: once the change set has been executed, the operation-event stream for the stack attributes the resource transitions to the stack operation that actually provisioned them — the recorded page has OperationType CREATE_STACK with OperationStatus IN_PROGRESS at the member that the emulator renders as the change-set operation, ResourceStatus CREATE_COMPLETE at member[1] and CREATE_IN_PROGRESS at member[5], and it contains no separate trailing change-set event.
Emulator: at the same page positions it answers member[1].ResourceStatus = CREATE_IN_PROGRESS (expected CREATE_COMPLETE), member[5].ResourceStatus = REVIEW_IN_PROGRESS (expected CREATE_IN_PROGRESS), member[6].OperationStatus = SUCCEEDED (expected IN_PROGRESS), member[6].OperationType = CREATE_CHANGESET (expected CREATE_STACK), and it emits an extra member[7] (an OperationType CREATE_CHANGESET / OperationStatus IN_PROGRESS / EventType STACK_EVENT record) that the recording does not contain. Hypothesis: the emulator keeps the change-set creation as its own terminal CREATE_CHANGESET operation and leaves the stack in REVIEW_IN_PROGRESS in the event stream instead of folding the executed change set into the CREATE_STACK operation's events.
Why: a client that polls DescribeEvents to follow a change-set execution reads the provisioning operation as a CREATE_CHANGESET that already SUCCEEDED while the resources are still reported CREATE_IN_PROGRESS/REVIEW_IN_PROGRESS — so progress UIs and waiters either declare success before the stack is created or never see the CREATE_STACK operation they key on, and the extra event shifts every index a client addresses positionally.
Fix: the DescribeEvents handler and the operation-event recording in the cloudformation crate's change-set execution path (how ExecuteChangeSet attributes events to an operation id/type and advances per-resource ResourceStatus).
Traces: cloudformation-change-set-create-and-execute#task#8 (DescribeEvents, 200 vs 200, keys OperationEvents.member[1].ResourceStatus, member[5].ResourceStatus, member[6].OperationStatus, member[6].OperationType, member[7]).

Cause 3 of 3: DescribeStackEvents' page for a stack containing an AWS::CloudFormation::WaitConditionHandle does not line up with AWS's from member[9] on — an expected event carrying ResourceStatusReason is absent (fixture cloudformation-kbdeps-replace-kb-export-while-imported, step task#13).
AWS: Smithy model com.amazonaws.cloudformation#StackEvent (ResourceStatusReason, ResourceProperties, PhysicalResourceId). Recorded behavior: the AWS page for this stack carries, after the handle's CREATE_COMPLETE record, an event whose ResourceStatusReason begins "Resource cr…" (the replay detail is truncated at that point; this is CloudFormation's standard per-resource creation reason text) and a further event at member[11].
Emulator: the comparison reports StackEvents.member[9], member[10] and member[11] as missing. member[9] matches the recording field-for-field on every asserted member, so this is a membership/ordering divergence of the list rather than a per-field one at [9]: the emulator's page does not carry the ResourceStatusReason-bearing event at member[10], and every later member is displaced. Hypothesis: the emulator does not record the per-resource creation-reason event for wait-condition resources, so the tail of the page shifts. Separately visible in the same record (NOT itself the requirement): the handle's PhysicalResourceId is a presigned URL minted on the emulator's own listener authority with an `s3-endpoint` query parameter; the host and signature in a recording are per-environment values, but the URL must be a presigned wait-condition handle URL of the form AWS mints — only the event-list membership above is being asserted here.
Why: a client that reads DescribeStackEvents to explain how a wait-condition-bearing stack progressed loses the status-reason event entirely, and any consumer that walks the page by index reads the wrong event at every position past [9].
Fix: the stack-event recording for resource provisioning in the cloudformation crate's stack-create/update engine (which lifecycle events are appended for each resource, and their order), and the DescribeStackEvents serializer that pages them.
Traces: cloudformation-kbdeps-replace-kb-export-while-imported#task#13 (DescribeStackEvents, 200 vs 200, keys StackEvents.member[9], member[10], member[11]).

Related open issues that do NOT cover these causes: 20261209T114523Z-cloudformation-timestamps-are-serialized-with-microsecond-precision-instead-of.md (timestamp precision; the timestamps in these clusters are shape-asserted only), 20261029T171940Z-cloudformation-change-set-previews-operation-events-and-the.md and 20261209T114523Z-cloudformation-stackset-and-stack-read-paths-omit-modeled-output.md (own other DescribeEvents / stackset clusters in this same replay, but not these three — the replay reports these three as unowned).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 3669 steps, 2211 mismatched, score 39.7%). The three clusters below are the only net-new ones (no stub_path, empty owned_by).

Cause 1 — fixture cfn-stack-and-event-timestamps-utc-iso8601, step task#6, DescribeStackEvents, expected 200 / actual 200:
  $.DescribeStackEventsResponse.DescribeStackEventsResult.StackEvents.member[0]: missing
    expected {'EventId': '<shaped-not-asserted>', 'PhysicalResourceId': 'arn:aws:cloudformation:us-west-2:000000000000:stack/<stack>/<uuid>', 'StackId': '<same arn>', 'StackName': '<stack>', 'LogicalResourceId': '<stack>', 'ResourceStatus': 'UPDATE_COMPLETE', 'ClientRequestToken': 'update-ff6143ccfad9fde9', 'OperationId': '<uuid>', 'Timestamp': '<shaped-not-asserted>', 'ResourceType': 'AWS::CloudFormation::Stack', 'ResourceStatusReason': None}
    got      {'StackId': ..., 'EventId': ..., 'StackName': ..., 'OperationId': ..., 'LogicalResourceId': ..., 'PhysicalResourceId': ..., 'ResourceType': 'AWS::CloudFormation::Stack', 'Timestamp': ..., 'ResourceStatus': 'UPDATE_COMPLETE', 'ClientRequestToken': 'update-ff6143ccfad9fde9'}   <-- no ResourceStatusReason member
  divergence_key keys list member[0] through member[10] (the whole returned page).

Cause 2 — fixture cloudformation-change-set-create-and-execute, step task#8, DescribeEvents, expected 200 / actual 200:
  member[1].ResourceStatus: expected 'CREATE_COMPLETE', got 'CREATE_IN_PROGRESS'
  member[5].ResourceStatus: expected 'CREATE_IN_PROGRESS', got 'REVIEW_IN_PROGRESS'
  member[6].OperationStatus: expected 'IN_PROGRESS', got 'SUCCEEDED'
  member[6].OperationType: expected 'CREATE_STACK', got 'CREATE_CHANGESET'
  member[7]: extra (expected None, got an OperationType 'CREATE_CHANGESET' / OperationStatus 'IN_PROGRESS' / EventType 'STACK_EVENT' record)

Cause 3 — fixture cloudformation-kbdeps-replace-kb-export-while-imported, step task#13, DescribeStackEvents, expected 200 / actual 200:
  member[9]: missing — expected the handle's CREATE_COMPLETE record (LogicalResourceId 'Handle', ResourceType 'AWS::CloudFormation::WaitConditionHandle', ResourceProperties '{}'); the actual record at [9] matches on every asserted member, so the page's membership/order is what differs.
  member[10]: missing — expected a record carrying ResourceStatusReason 'Resource cr…' (replay detail truncated) that the actual page does not carry at that position.
  member[11]: missing.
  Also observed in the actual record: PhysicalResourceId = 'https://127.0.0.1:44489/arn%3A…/Handle?s3-endpoint=cloudformation-waitcondition-us-west-2.s3.us-west-2.amazonaws.com&X-Amz-Algorithm=…' (host/port/signature are per-environment and are not the assertion).

Model citations: smithy_query shape=StackEvent (members … ResourceStatus, ResourceStatusReason, ResourceProperties, ClientRequestToken, OperationId) and shape=OperationEvent (members OperationType, OperationStatus -> BeaconStackOperationStatus, EventType, ResourceStatus, StartTime, EndTime) on services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture cfn-stack-and-event-timestamps-utc-iso8601 and inspect step task#6 — create a stack, update it, then call DescribeStackEvents and compare each StackEvents.member against the recording; the emulator's records omit ResourceStatusReason where the recording has the member present with no reason text.
4. Cause 2: replay fixture cloudformation-change-set-create-and-execute and inspect step task#8 — create a change set on a new stack, execute it, then call DescribeEvents; compare OperationEvents.member[1]/[5].ResourceStatus and member[6].OperationType/OperationStatus and note the extra member[7].
5. Cause 3: replay fixture cloudformation-kbdeps-replace-kb-export-while-imported and inspect step task#13 — create the wait-condition-handle stack, then call DescribeStackEvents and compare the page from member[9] on; the ResourceStatusReason-bearing event expected at member[10] is absent and the tail is displaced.
6. Confirm the fix by re-replaying all three fixture steps: cfn-stack-and-event-timestamps-utc-iso8601#task#6, cloudformation-change-set-create-and-execute#task#8 and cloudformation-kbdeps-replace-kb-export-while-imported#task#13.
