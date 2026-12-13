Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.batch-put-scheduled-action-duplicate-fails
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.batch-put-scheduled-action-duplicate-fails|run#19|AssertionError|assert existing_name in failed_names, (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: f77085a45f0141aecf849fc9e02f83f253c5a2cb

# autoscaling: BatchPutScheduledUpdateGroupAction upserts an entry whose ScheduledActionName already exists instead of reporting it in FailedScheduledUpdateGroupActions and rejecting the batch (1 cause)

> _Note: this issue was identified against the code base at commit `f77085a45f0141aecf849fc9e02f83f253c5a2cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutScheduledUpdateGroupAction

## Description
One net-new root cause in the Auto Scaling scheduled-action batch path. A previous fix made the operation report SOMETHING in FailedScheduledUpdateGroupActions (it used to report an empty list — see the resolved 20261118T191234Z-autoscaling-4-net-new-causes-batchputscheduledupdategroupaction-never-reports.md, Cause 1, and the resolved 20261209T103655Z-autoscaling-scheduled-action-duplicate-start-time-and-batch-failure.md, Cause 3), but it now reports the WRONG entry: the conflicting pre-existing name is silently applied and only the batch's brand-new, non-conflicting name is failed. The call still returns HTTP 200, so this is not a refusal regression of those issues; it is a different, still-diverging cause in the same handler.

Cause 1 of 1 — an entry naming a scheduled action the group ALREADY holds is treated as an ordinary upsert, so it is absent from FailedScheduledUpdateGroupActions, the stored action is overwritten, and the per-entry failure is attributed to the other (new) name instead.

AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01) models BatchPutScheduledUpdateGroupAction with input ScheduledUpdateGroupActions (ScheduledUpdateGroupActionRequests, required, "The maximum number allowed is 50") and output FailedScheduledUpdateGroupActions (list of FailedScheduledUpdateGroupActionRequest{ScheduledActionName required XmlStringMaxLen255, ErrorCode XmlStringMaxLen64, ErrorMessage XmlString}; shape doc: "Describes a scheduled action that could not be created, updated, or deleted"), and binds AlreadyExistsFault / LimitExceededFault (HTTP 400). The conflict rule itself is recorded behavior only: for a batch submitted against a group that already holds a scheduled action under one of the batch's names with DIFFERENT parameters, AWS answers HTTP 200 and reports EVERY entry of that batch in FailedScheduledUpdateGroupActions — each member naming its OWN ScheduledActionName, with ErrorCode 'ValidationError' and the short reason for that entry (the start-time-collision reason is the fixed sentence 'A future action already exists with the same scheduled start time'; no part of it is interpolated). The batch is applied atomically on failure: the pre-existing action keeps its stored MinSize/MaxSize/DesiredCapacity, and the brand-new name submitted in the same batch is NOT created. A batch of only brand-new, non-conflicting names on a group that has seen no conflict succeeds with FailedScheduledUpdateGroupActions empty and the action readable through DescribeScheduledActions.

Emulator: HTTP 200 with FailedScheduledUpdateGroupActions containing exactly ONE member — the batch's brand-new name — {ScheduledActionName: <new-name>, ErrorCode: 'ValidationError', ErrorMessage: 'A future action already exists with the same scheduled start time'}. The entry naming the pre-existing action is NOT reported at all: services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/ops/batch_put_scheduled_update_group_action.rs documents and implements an existing name as an upsert ("an action the group already holds under that name is UPDATED by it"), so it is written through crate::state::put_scheduled_action first, and the group's start-time uniqueness rule then fires against that just-written action and fails the NEXT entry. The failure is therefore attributed to the only entry AWS would have had no independent quarrel with, while the conflicting entry is committed (the pre-existing action's MaxSize moves from its stored value to the batch entry's value). Only per-entry name/attribution and the write differ here; the ErrorCode and the start-time sentence themselves match AWS.

Why: a client reconciles its schedule by submitting a batch and resubmitting exactly the names FailedScheduledUpdateGroupActions returns. Here it is told the one name it had never scheduled failed, and told nothing about the name that actually conflicted — so it retries the wrong entry forever while an existing schedule AWS would have preserved has been silently overwritten with the rejected batch's parameters. The atomicity the batch API advertises is also gone: AWS applies none of the batch, the emulator applies part of it, so a half-written schedule is neither detectable nor reversible from the response.

Fix: services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/ops/batch_put_scheduled_update_group_action.rs together with the scheduled-action store it writes through (crate::state::scheduled_actions / put_scheduled_action) — evaluate every entry of the batch against the group's PRE-CALL state before any entry is committed, so a name the group already holds is reported as a failed entry under its own name, and when any entry fails no entry of the batch is written (the pre-existing action keeps its stored sizes and the new name is not created). The start-time uniqueness check must be taken against the group's committed actions, not against actions written earlier in the same batch pass.

Traces: autoscaling.batch-put-scheduled-action-duplicate-fails.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout, service heading '### autoscaling'.

[mismatch] autoscaling.batch-put-scheduled-action-duplicate-fails: a launch template and a zero-capacity Auto Scaling group are created; PutScheduledUpdateGroupAction creates <existing-name> with Recurrence '0 0 1 1 *', MinSize=0, MaxSize=2 (read back as MaxSize 2); BatchPutScheduledUpdateGroupAction is then called with two entries — <existing-name> (Recurrence '0 0 1 1 *', MinSize=0, MaxSize=9) and a brand-new <new-name> (same recurrence, MinSize=0, MaxSize=3).

AssertionError at check_autoscaling_batch_put_scheduled_action_duplicate_fails.py line 88: "a batch reusing an existing scheduled-action name must be reported in FailedScheduledUpdateGroupActions, got: [{'ScheduledActionName': 'sim2real-sched-new-9174ff560ba4', 'ErrorCode': 'ValidationError', 'ErrorMessage': 'A future action already exists with the same scheduled start time'}]".

Expected: FailedScheduledUpdateGroupActions contains BOTH <existing-name> and <new-name>; DescribeScheduledActions then shows <existing-name> still MaxSize=2 and no action named <new-name>. Actual: FailedScheduledUpdateGroupActions contains only <new-name>, so the <existing-name> entry was applied as an upsert. The names quoted ('sim2real-sched-new-9174ff560ba4', the group and template names) are one run's generated values filling the response; only the member set, the ErrorCode, the fixed sentence and the unchanged stored state are requirements.

The check's positive control (a batch of one brand-new name on a second, conflict-free group must return FailedScheduledUpdateGroupActions == [] and leave the action readable with MaxSize=3) is not reached because the run aborts at the assertion above.

Model: smithy_query(query='shape', shape='FailedScheduledUpdateGroupActionRequest,ScheduledUpdateGroupActionRequest', model_path='services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json') — ScheduledActionName required on both; ErrorCode/ErrorMessage optional. Emulator source: batch_put_scheduled_update_group_action.rs lines 17-22 (upsert rule as documented) and lines 241-276 (per-entry loop writing through state.put_scheduled_action inside the same lock, so an earlier entry's write influences a later entry's refusal).

## Steps to Reproduce
1. Replay the behavioral suite (simparity-behavioral-aws-v1) against the emulator built from this checkout and observe check autoscaling.batch-put-scheduled-action-duplicate-fails under service heading '### autoscaling'.
2. Create an EC2 launch template and an Auto Scaling group with MinSize=0, MaxSize=1, DesiredCapacity=0 in one AZ.
3. PutScheduledUpdateGroupAction(AutoScalingGroupName=<group>, ScheduledActionName=A, Recurrence='0 0 1 1 *', MinSize=0, MaxSize=2) and confirm DescribeScheduledActions reports A with MaxSize=2.
4. BatchPutScheduledUpdateGroupAction(AutoScalingGroupName=<group>, ScheduledUpdateGroupActions=[{ScheduledActionName: A, Recurrence: '0 0 1 1 *', MinSize: 0, MaxSize: 9}, {ScheduledActionName: B (a name the group does not hold), Recurrence: '0 0 1 1 *', MinSize: 0, MaxSize: 3}]).
5. Read FailedScheduledUpdateGroupActions: the emulator lists only B; A must be listed too (each member under its own ScheduledActionName, ErrorCode 'ValidationError').
6. DescribeScheduledActions(AutoScalingGroupName=<group>, ScheduledActionNames=[A]) — A's MaxSize must still be 2 (the batch must not have been applied), and DescribeScheduledActions for B must return no action.
7. On a SECOND, conflict-free group, BatchPutScheduledUpdateGroupAction with one brand-new name must return FailedScheduledUpdateGroupActions == [] and the action must read back with the requested MaxSize.
