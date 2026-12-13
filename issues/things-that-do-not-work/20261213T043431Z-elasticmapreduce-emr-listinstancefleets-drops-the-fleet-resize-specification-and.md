Issue-Source: trace-sweep-divergence
Issue-Trace: emr-instance-fleet-cluster-list-and-resize
Issue-Step: task#20
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-instance-fleet-cluster-list-and-resize
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|ListInstanceFleets|2xx->2xx|$.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction
Issue-Key: elasticmapreduce|ListInstanceFleets|2xx->2xx|$.InstanceFleets[Name="core"].Status.StateChangeReason.Message
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 12dd2ba5625469a41ccea35362f6cc863118630b

# EMR ListInstanceFleets drops the fleet resize specification and the resize state-change message

> _Note: this issue was identified against the code base at commit `12dd2ba5625469a41ccea35362f6cc863118630b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceFleets

## Description
The emulator's ListInstanceFleets projection of an instance fleet is incomplete in two independent ways: it never emits the Spot resize specification's timeout action, and it reports a resize state transition with an empty explanatory message. Both causes are on the same operation and the same fleet record, but they are distinct clusters with distinct missing members, so BOTH must be closed.

Cause 1 of 2: ListInstanceFleets omits InstanceFleets[].ResizeSpecifications.SpotResizeSpecification.TimeoutAction.
AWS: recorded behavior only. The checked-out Smithy model (services/service-com-amazonaws-emr-elasticmapreduce/smithy-model/com-amazonaws-emr-elasticmapreduce.json) defines InstanceFleet.ResizeSpecifications -> InstanceFleetResizingSpecifications.SpotResizeSpecification -> SpotResizingSpecification with only TimeoutDurationMinutes and AllocationStrategy, so the on-disk model does not describe this member at all; the live API is ahead of it. The recording shows AWS returning a TimeoutAction member inside SpotResizeSpecification for a fleet that carries a resize specification, with the value STOP_RESIZING. The member is present on a plain read of a freshly created fleet (task#20) and still present after a ModifyInstanceFleet resize (task#25), so it is a durable property of the fleet's resize specification, not a transient of the resize. Hypothesis: STOP_RESIZING is the value AWS stores for the Spot resize timeout action (either echoed from the fleet's resize specification in the create request or defaulted by the service when the caller does not set it); the recording does not state which, so the requirement is that the member be present and carry the fleet's stored timeout action rather than that it always be literally STOP_RESIZING.
Emulator: the member is absent. Replay reports `$.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction: missing (expected 'STOP_RESIZING', got None)` at HTTP 200 (status matches; only the body diverges).
Why: a client that reads back a fleet's resize specification to decide what happens when a Spot resize times out - or that round-trips a ListInstanceFleets result into a ModifyInstanceFleet/create call - sees no timeout action at all. It either treats the behavior as unconfigured and picks its own default, or silently drops the setting on the round-trip, so a configured resize timeout action is lost against the emulator in a way it would never be lost against AWS.
Fix: the ListInstanceFleets handler's fleet-to-wire projection in the EMR service crate, plus the instance-fleet record in its state if the resize specification's timeout action is not stored at create/modify time. The member must be carried through from the stored fleet rather than being dropped by the serializer.
Traces: emr-instance-fleet-cluster-list-and-resize#task#20 (representative) and emr-instance-fleet-cluster-list-and-resize#task#25.

Cause 2 of 2: ListInstanceFleets returns an empty InstanceFleets[].Status.StateChangeReason.Message after a resize.
AWS: Smithy: InstanceFleet.Status -> InstanceFleetStatus.StateChangeReason -> InstanceFleetStateChangeReason{Code: InstanceFleetStateChangeReasonCode, Message: String}, documented as "Provides status change reason details for the instance fleet" / "An explanatory message". The recording shows that after a ModifyInstanceFleet resize, AWS fills that message with the fixed text `Instance fleet is resized` - the whole string is fixed text for this state transition; it carries no id, capacity, timestamp or other request/state value.
Emulator: the member is present but blank. Replay reports `$.InstanceFleets[Name="core"].Status.StateChangeReason.Message: value_mismatch (expected 'Instance fleet is resized', got '')` at HTTP 200.
Why: StateChangeReason.Message is the only human-readable account of why a fleet changed state. A client, console or operator script that surfaces or asserts on it to confirm a resize was the cause of the transition gets an empty string and cannot distinguish a resize-driven transition from one with no recorded reason; log and alarm text built from this field comes out blank.
Fix: the instance-fleet state transition in the EMR service crate - whatever applies a ModifyInstanceFleet resize must record the state-change reason message alongside the new state, so the ListInstanceFleets projection has a non-empty message to serialize.
Traces: emr-instance-fleet-cluster-list-and-resize#task#25.

Note on overlap with already-open issues: the open issue "EMR DescribeCluster omits StateChangeReason and misreports applications, visibility, tags and cost" (20261209T115042Z-elasticmapreduce-emr-describecluster-omits-statechangereason-and-misreports-applications-visibility.md) covers the CLUSTER-level StateChangeReason on DescribeCluster, and "EMR accepts four inputs AWS refuses with 400" (20261209T115042Z-elasticmapreduce-emr-accepts-four-inputs-aws-refuses-with-400.md) covers ModifyInstanceFleet's missing capacity refusal. Neither covers the instance-FLEET projection members above, and neither owns these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 - fixture emr-instance-fleet-cluster-list-and-resize, step task#20, ListInstanceFleets, expected HTTP 200 / actual HTTP 200:
  $.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction: missing (expected 'STOP_RESIZING', got None)

Cause 1 + Cause 2 - fixture emr-instance-fleet-cluster-list-and-resize, step task#25, ListInstanceFleets, expected HTTP 200 / actual HTTP 200:
  $.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction: missing (expected 'STOP_RESIZING', got None)
  $.InstanceFleets[Name="core"].Status.StateChangeReason.Message: value_mismatch (expected 'Instance fleet is resized', got '')

Expected shape (AWS): InstanceFleets[].ResizeSpecifications.SpotResizeSpecification carries a TimeoutAction member, and InstanceFleets[].Status.StateChangeReason.Message carries the fixed text "Instance fleet is resized" after a resize transition.
Actual shape (emulator): SpotResizeSpecification has no TimeoutAction key; Status.StateChangeReason.Message is the empty string.

Model evidence: smithy_query query=shape shape=SpotResizingSpecification on services/service-com-amazonaws-emr-elasticmapreduce/smithy-model/com-amazonaws-emr-elasticmapreduce.json lists members TimeoutDurationMinutes and AllocationStrategy only (no TimeoutAction) - the member is recorded-behavior-only. smithy_query query=shape shape=InstanceFleetStateChangeReason lists Code and Message ("An explanatory message").

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture emr-instance-fleet-cluster-list-and-resize from trace set simparity-wire-aws-v1.
3. Cause 1: at step task#20 the fleet has just been created with a resize specification; call ListInstanceFleets for the cluster and inspect InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification - the TimeoutAction member is absent where AWS returns it.
4. Cause 2: at step task#21 a ModifyInstanceFleet resize is issued, then at step task#25 call ListInstanceFleets again and inspect InstanceFleets[Name="core"].Status.StateChangeReason.Message - it is the empty string where AWS returns "Instance fleet is resized". TimeoutAction is still absent here as well.
5. Both steps answer HTTP 200, so the divergence is in the response body only.
