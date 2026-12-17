Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-resume-cluster-identifier-length-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-resume-cluster-identifier-length-edge redshift-snapshot-schedule-cluster-identifier-length-edge redshift-parameter-group-name-length-limit redshift-describe-reserved-nodes-oversized-filters redshift-inbound-integration-arn-length-edge
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|ResumeCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ResumeCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ResumeCluster|4xx->4xx|status
Issue-Key: redshift|ModifyClusterSnapshotSchedule|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|ModifyClusterSnapshotSchedule|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyClusterSnapshotSchedule|4xx->4xx|status
Issue-Key: redshift|DescribeClusterParameterGroups|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|DescribeClusterParameterGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeClusterParameterGroups|4xx->4xx|status
Issue-Key: redshift|DescribeReservedNodes|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|DescribeReservedNodes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeReservedNodes|4xx->4xx|status
Issue-Key: redshift|DescribeInboundIntegrations|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: redshift|DescribeInboundIntegrations|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeInboundIntegrations|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift identifier pre-validation missing on resume, snapshot-schedule, parameter-group, reserved-node and inbound-integration paths

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResumeCluster

## Description
Five further net-new root causes of the same family as the ClusterIdentifier bundle, but on other identifier kinds: the emulator resolves a syntactically INVALID identifier against its store and answers that resource's not-found fault (404) instead of refusing the malformed parameter with HTTP 400 / InvalidParameterValue before any lookup happens. Status, error code and message diverge in all five.

=== Cause 1 of 5: ResumeCluster accepts an over-long ClusterIdentifier ===
AWS: Smithy (com.amazonaws.redshift): ResumeCluster$ClusterIdentifier -> String, required; errors ClusterNotFoundFault (404, awsQuery ClusterNotFound), InvalidClusterStateFault (400), UnsupportedOperationFault (400). CreateCluster$ClusterIdentifier documents the identifier syntax, 'Must contain from 1 to 63 alphanumeric characters or hyphens'. Recorded behavior: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.' — the whole sentence is fixed text, the parameter name and the documented limit are its only variable parts, and the offending identifier is not echoed.
Emulator: HTTP 404, 'ClusterNotFound', 'Cluster <identifier> not found.'
Why: a malformed-request bug is reported as a missing resource, so a resume loop that treats 404 as 'not provisioned yet' retries forever on a request AWS rejects outright.
Fix: the ResumeCluster handler's parameter validation, ahead of the store lookup (the shared identifier-syntax rule the Redshift crate's state is missing).

=== Cause 2 of 5: ModifyClusterSnapshotSchedule accepts an over-long ClusterIdentifier ===
AWS: Smithy: ModifyClusterSnapshotSchedule$ClusterIdentifier required; errors ClusterNotFoundFault (404), SnapshotScheduleNotFoundFault, InvalidClusterSnapshotScheduleStateFault. Recorded: 400 / 'InvalidParameterValue' / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'
Emulator: 404 / 'ClusterNotFound' / "Cluster '<identifier>' not found."
Why: as cause 1.
Fix: the ModifyClusterSnapshotSchedule handler's parameter validation, ahead of the lookup.

=== Cause 3 of 5: DescribeClusterParameterGroups accepts an over-long group name ===
AWS: Smithy: DescribeClusterParameterGroups$ParameterGroupName -> String; errors ClusterParameterGroupNotFoundFault (404, ClusterParameterGroupNotFound), InvalidTagFault. CreateClusterParameterGroup$ParameterGroupName documents the group-name syntax ('Must be 1 to 255 alphanumeric characters or hyphens'). Recorded: 400 / 'InvalidParameterValue' / 'The parameter DBParameterGroupName is not a valid identifier because it is longer than 255 characters.' — AWS words this refusal with the legacy parameter name 'DBParameterGroupName' and the documented 255-character limit; that whole sentence is the fixed text and the name does not appear in it.
Emulator: 404 / 'ClusterParameterGroupNotFound' / 'ClusterParameterGroup <name> not found.'
Why: as cause 1, on the read a client uses to decide whether to create a group; a create-if-missing path proceeds to CreateClusterParameterGroup with a name AWS will never accept.
Fix: the DescribeClusterParameterGroups handler's parameter validation (and the shared group-name syntax rule), ahead of the lookup.

=== Cause 4 of 5: DescribeReservedNodes accepts a ReservedNodeId that is not a UUID ===
AWS: Smithy: DescribeReservedNodes$ReservedNodeId -> String (optional); errors ReservedNodeNotFoundFault (404, awsQuery ReservedNodeNotFound), DependentServiceUnavailableFault (400). The UUID-shape requirement is recorded behavior only: a ReservedNodeId that is not a 36-character 8-4-4-4-12 hexadecimal UUID is refused with HTTP 400 / 'InvalidParameterValue' / "The parameter ReservedNodeId is not a valid identifier. Identifiers must be valid UUID strings of the form 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' where 'x' is an ASCII character a-f or 0-9." — the entire sentence, including the quoted form template, is fixed text; nothing from the request is substituted into it.
Emulator: 404 / 'ReservedNodeNotFound' / 'ReservedNodeId <value> not found.'
Why: as cause 1; a client validating an id it holds cannot tell a typo from a reservation that no longer exists.
Fix: the DescribeReservedNodes handler's ReservedNodeId validation, ahead of the reserved-node lookup.

=== Cause 5 of 5: DescribeInboundIntegrations accepts an invalid IntegrationArn ===
AWS: Smithy: DescribeInboundIntegrations$IntegrationArn -> InboundIntegrationArn with @length(min 1, max 255) and @pattern '^arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]*:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'; errors IntegrationNotFoundFault (404, IntegrationNotFoundFault), InvalidNamespaceFault (400), UnsupportedOperationFault (400). Recorded: an ARN that breaches the modelled length/shape is refused with HTTP 400 / 'InvalidParameterValue' / 'The integration ARN is not valid. Provide another ARN and try again.' — fixed text, no variable part.
Emulator: 404 / 'IntegrationNotFoundFault' / "The requested integration doesn't exist."
Why: as cause 1; the constraint is MODELLED here, so an SDK-level validation story diverges too — the emulator serves a resource answer for input the model itself rejects.
Fix: the DescribeInboundIntegrations handler's IntegrationArn validation (the modelled @length/@pattern constraints enforced before the integration lookup).

Traces: cause 1 redshift-resume-cluster-identifier-length-edge#task#2; cause 2 redshift-snapshot-schedule-cluster-identifier-length-edge#task#2; cause 3 redshift-parameter-group-name-length-limit#task#4; cause 4 redshift-describe-reserved-nodes-oversized-filters#task#2; cause 5 redshift-inbound-integration-arn-length-edge#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%). All five clusters: verdict 'mismatch', expected 400 / actual 404.

Cause 1 ResumeCluster (redshift-resume-cluster-identifier-length-edge#task#2):
  status: expected 400, got 404
  $.ErrorResponse.Error.Code: expected 'InvalidParameterValue', got 'ClusterNotFound'
  $.ErrorResponse.Error.Message: expected 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.', got 'Cluster sim2real-probe-rs-154e5eaf202ce2d6593557bfda455431a893eced6e3a44 not found.'

Cause 2 ModifyClusterSnapshotSchedule (redshift-snapshot-schedule-cluster-identifier-length-edge#task#2):
  status 400->404; Code 'InvalidParameterValue'->'ClusterNotFound'; Message same expected sentence, got "Cluster 'sim2real-probe-rs-48c43fd1fbbc60be2699dfd35aaa5bd46d5cdbcb18014e' not found."

Cause 3 DescribeClusterParameterGroups (redshift-parameter-group-name-length-limit#task#4):
  status 400->404; Code 'InvalidParameterValue'->'ClusterParameterGroupNotFound'; Message expected 'The parameter DBParameterGroupName is not a valid identifier because it is longer than 255 characters.', got 'ClusterParameterGroup sim2real-probe-redshift-pgn-09d7e42dxxxx...(256 chars) not found.'

Cause 4 DescribeReservedNodes (redshift-describe-reserved-nodes-oversized-filters#task#2):
  status 400->404; Code 'InvalidParameterValue'->'ReservedNodeNotFound'; Message expected "The parameter ReservedNodeId is not a valid identifier. Identifiers must be valid UUID strings of the form 'xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx' where 'x' is an ASCII character a-f or 0-9.", got 'ReservedNodeId d0b0a366-0b5b-fe00-511a-911b115b61390 not found.' (the probe id has a 13-character last group, i.e. it is not a UUID)

Cause 5 DescribeInboundIntegrations (redshift-inbound-integration-arn-length-edge#task#2):
  status 400->404; Code 'InvalidParameterValue'->'IntegrationNotFoundFault'; Message expected 'The integration ARN is not valid. Provide another ARN and try again.', got "The requested integration doesn't exist."

In every case the generated probe identifier in the 'got' message is this run's value and is not part of any requirement — AWS's refusal messages here echo nothing from the request.

## Steps to Reproduce
1. ResumeCluster(ClusterIdentifier=<64+ characters>) against a store with no such cluster — expect 400 / InvalidParameterValue / 'The parameter ClusterIdentifier is not a valid identifier because it is longer than 63 characters.'; observe 404 / ClusterNotFound.
2. ModifyClusterSnapshotSchedule(ClusterIdentifier=<64+ characters>, ScheduleIdentifier=<any>) — same expectation; observe 404 / ClusterNotFound.
3. DescribeClusterParameterGroups(ParameterGroupName=<256+ characters>) — expect 400 / InvalidParameterValue / 'The parameter DBParameterGroupName is not a valid identifier because it is longer than 255 characters.'; observe 404 / ClusterParameterGroupNotFound.
4. DescribeReservedNodes(ReservedNodeId='d0b0a366-0b5b-fe00-511a-911b115b61390') or any non-UUID string — expect 400 / InvalidParameterValue / the UUID-form sentence; observe 404 / ReservedNodeNotFound.
5. DescribeInboundIntegrations(IntegrationArn=<ARN breaching the modelled 255-char max or the modelled pattern>) — expect 400 / InvalidParameterValue / 'The integration ARN is not valid. Provide another ARN and try again.'; observe 404 / IntegrationNotFoundFault.
6. Re-replay redshift-resume-cluster-identifier-length-edge#task#2, redshift-snapshot-schedule-cluster-identifier-length-edge#task#2, redshift-parameter-group-name-length-limit#task#4, redshift-describe-reserved-nodes-oversized-filters#task#2 and redshift-inbound-integration-arn-length-edge#task#2 to confirm.
