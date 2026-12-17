Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-describe-scheduled-actions-target-type-enum-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-describe-scheduled-actions-target-type-enum-edge redshift-node-configuration-action-type-enum-edge redshift-producer-datashare-status-filter-enum-edge redshift-usage-limit-breach-action-enum-edge
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeScheduledActions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeScheduledActions|2xx->4xx|$.DescribeScheduledActionsResponse
Issue-Key: redshift|DescribeScheduledActions|2xx->4xx|status
Issue-Key: redshift|DescribeNodeConfigurationOptions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeDataSharesForProducer|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyUsageLimit|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift enum validation reports the wrong value set: wrong order on three members and a short set that refuses valid ScheduledAction types

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScheduledActions

## Description
Five net-new root causes on enum validation. AWS's enum-violation message has a fixed template — '<N> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [<v1>, <v2>, ...]' — and the bracketed value set is PART OF THE CONTRACT: it is the set AWS accepts, in the order AWS publishes it. The emulator renders a differently ordered set on three members, and on a fourth it renders (and ENFORCES) a set that is missing values AWS accepts, so a valid request is refused with 400 where AWS answers 200.

=== Cause 1 of 5: DescribeScheduledActions.TargetActionType enumerates only three of the seven accepted types ===
AWS: Smithy: DescribeScheduledActions$TargetActionType -> ScheduledActionTypeValues, whose on-disk model values are [ResizeCluster, PauseCluster, ResumeCluster]. The RECORDED refusal, however, lists seven: 'Member must satisfy enum value set: [PauseCluster, RestoreFromClusterSnapshot, ResizeCluster, ResumeCluster, DeleteCluster, ModifyClusterParameterGroup, CreateCluster]' — so the live service accepts (and publishes) RestoreFromClusterSnapshot, DeleteCluster, ModifyClusterParameterGroup and CreateCluster as well, in that order. Recorded behavior supersedes the checked-in model revision here.
Emulator: 400 with 'Member must satisfy enum value set: [ResizeCluster, PauseCluster, ResumeCluster]' — the model's three values in the model's order.
Why: the message tells a client which filter values exist; a client reading it concludes four legitimate scheduled-action types do not exist.
Fix: the ScheduledActionTypeValues value set used by this service's validation layer (and the order the violation message renders it in), for DescribeScheduledActions and every other member targeting that enum.

=== Cause 2 of 5: DescribeScheduledActions refuses a TargetActionType AWS accepts ===
AWS: with a TargetActionType outside the emulator's three-value set but inside the seven AWS publishes, DescribeScheduledActions SUCCEEDS: recorded HTTP 200 with DescribeScheduledActionsResult.ScheduledActions empty and only ResponseMetadata.RequestId besides.
Emulator: HTTP 400 — the request is rejected by the same short enum set as cause 1, and no DescribeScheduledActionsResponse is produced at all.
Why: this is a status divergence, not just a message one. A client that lists scheduled actions filtered by, for example, RestoreFromClusterSnapshot or CreateCluster gets a hard validation error instead of an empty list, so its enumeration logic breaks even though it sent a request AWS honours.
Fix: the same enum value set, enforced in DescribeScheduledActions' input validation — widening the set fixes both causes, which is why they are one issue.

=== Cause 3 of 5: DescribeNodeConfigurationOptions.ActionType value set order ===
AWS: Smithy: ActionType values are modelled [restore-cluster, recommend-node-config, resize-cluster]; the recorded refusal publishes them as '[resize-cluster, restore-cluster, recommend-node-config]'. The published ORDER is recorded behavior only, and it is what the message must carry.
Emulator: '[restore-cluster, recommend-node-config, resize-cluster]' (model declaration order).
Why: message-text divergence only (status 400 and error code match), but any client asserting on AWS's message, or parsing the set to offer choices, sees a different list.
Fix: the enum-violation message rendering for ActionType — the value set must be emitted in AWS's published order rather than the model's declaration order.

=== Cause 4 of 5: DescribeDataSharesForProducer.Status value set order ===
AWS: Smithy: DataShareStatusForProducer values are modelled [ACTIVE, AUTHORIZED, PENDING_AUTHORIZATION, DEAUTHORIZED, REJECTED]; the recorded refusal publishes '[ACTIVE, PENDING_AUTHORIZATION, AUTHORIZED, DEAUTHORIZED, REJECTED]' (AUTHORIZED and PENDING_AUTHORIZATION transposed).
Emulator: the model's order.
Why / Fix: as cause 3, for this member.

=== Cause 5 of 5: ModifyUsageLimit.BreachAction value set order ===
AWS: Smithy: UsageLimitBreachAction values are modelled [log, emit-metric, disable]; the recorded refusal publishes '[log, disable, emit-metric]'.
Emulator: the model's order.
Why / Fix: as cause 3, for this member.

Traces: cause 1 redshift-describe-scheduled-actions-target-type-enum-edge#task#1 (cluster also covers task#2 of that fixture); cause 2 redshift-describe-scheduled-actions-target-type-enum-edge#task#6; cause 3 redshift-node-configuration-action-type-enum-edge#task#1; cause 4 redshift-producer-datashare-status-filter-enum-edge#task#2 (cluster also covers task#3); cause 5 redshift-usage-limit-breach-action-enum-edge#task#1 (cluster also covers task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%).

Cause 1 (redshift-describe-scheduled-actions-target-type-enum-edge#task#1, DescribeScheduledActions), expected 400 / actual 400, $.ErrorResponse.Error.Message:
  expected "1 validation error detected: Value 'StopCluster' at 'targetActionType' failed to satisfy constraint: Member must satisfy enum value set: [PauseCluster, RestoreFromClusterSnapshot, ResizeCluster, ResumeCluster, DeleteCluster, ModifyClusterParameterGroup, CreateCluster]"
  got      "1 validation error detected: Value 'StopCluster' at 'targetActionType' failed to satisfy constraint: Member must satisfy enum value set: [ResizeCluster, PauseCluster, ResumeCluster]"
  Cluster members: task#1 and task#2 of this fixture.

Cause 2 (redshift-describe-scheduled-actions-target-type-enum-edge#task#6, DescribeScheduledActions):
  status: expected 200, got 400
  $.DescribeScheduledActionsResponse: missing (expected {'DescribeScheduledActionsResult': {'ScheduledActions': ''}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None)

Cause 3 (redshift-node-configuration-action-type-enum-edge#task#1, DescribeNodeConfigurationOptions), 400/400:
  expected "... Value 'resize-clusters' at 'actionType' ... Member must satisfy enum value set: [resize-cluster, restore-cluster, recommend-node-config]"
  got      "... Member must satisfy enum value set: [restore-cluster, recommend-node-config, resize-cluster]"

Cause 4 (redshift-producer-datashare-status-filter-enum-edge#task#2, DescribeDataSharesForProducer), 400/400:
  expected "... Value 'ACTIVATED' at 'status' ... enum value set: [ACTIVE, PENDING_AUTHORIZATION, AUTHORIZED, DEAUTHORIZED, REJECTED]"
  got      "... enum value set: [ACTIVE, AUTHORIZED, PENDING_AUTHORIZATION, DEAUTHORIZED, REJECTED]"
  Cluster members: task#2 and task#3.

Cause 5 (redshift-usage-limit-breach-action-enum-edge#task#1, ModifyUsageLimit), 400/400:
  expected "... Value 'suspend' at 'breachAction' ... enum value set: [log, disable, emit-metric]"
  got      "... enum value set: [log, emit-metric, disable]"
  Cluster members: task#1 and task#2.

Model check (smithy_query, shape=ScheduledActionTypeValues,ActionType,DataShareStatusForProducer,UsageLimitBreachAction): the emulator's sets are each exactly the model's `values` list in declaration order, confirming the message is rendered from the model declaration rather than from AWS's published set. The probe values ('StopCluster', 'resize-clusters', 'ACTIVATED', 'suspend') are this corpus's invalid inputs and only fill the template's Value slot.

## Steps to Reproduce
1. DescribeScheduledActions(TargetActionType='StopCluster') — expect 400 whose message lists the seven published types in AWS's order; observe a three-value set.
2. DescribeScheduledActions(TargetActionType='RestoreFromClusterSnapshot') (a type AWS accepts) — expect 200 with an empty ScheduledActions list; observe 400 from the same short enum set.
3. DescribeNodeConfigurationOptions(ActionType='resize-clusters') — expect the set '[resize-cluster, restore-cluster, recommend-node-config]'; observe the model's order.
4. DescribeDataSharesForProducer(Status='ACTIVATED') — expect '[ACTIVE, PENDING_AUTHORIZATION, AUTHORIZED, DEAUTHORIZED, REJECTED]'; observe AUTHORIZED/PENDING_AUTHORIZATION transposed.
5. ModifyUsageLimit(UsageLimitId=<any>, BreachAction='suspend') — expect '[log, disable, emit-metric]'; observe '[log, emit-metric, disable]'.
6. Re-replay redshift-describe-scheduled-actions-target-type-enum-edge#task#1 and #task#6, redshift-node-configuration-action-type-enum-edge#task#1, redshift-producer-datashare-status-filter-enum-edge#task#2 and redshift-usage-limit-breach-action-enum-edge#task#1 to confirm.
