Issue-Source: trace-sweep-divergence
Issue-Trace: events-poller-schedule-rule-target-introspection
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-poller-schedule-rule-target-introspection
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|PutTargets|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 910e3bbe782a3469b3d9f37b05cd7a47dbb18885

# events PutTargets: the role-less Step Functions target refusal is worded "Rule <rule> does not have RoleArn assigned to invoke target <arn>." instead of "RoleArn is required for target <arn>."

> _Note: this issue was identified against the code base at commit `910e3bbe782a3469b3d9f37b05cd7a47dbb18885`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause in EventBridge's PutTargets refusal wording, reached by the wire corpus on a scheduled-rule / Step Functions target introspection fixture.

Cause 1 of 1: PutTargets correctly REFUSES a role-invoked target (a Step Functions state machine) that carries no RoleArn, and correctly classifies the refusal 400 / ValidationException, but it renders its own sentence instead of the one AWS words for this error class.

AWS: Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json) — PutTargets input {Rule: RuleName required @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, EventBusName: EventBusNameOrArn @length 1..1600, Targets: TargetList required @length 1..100}; output {FailedEntryCount: Integer default 0, FailedEntries: PutTargetsResultEntryList}. The operation models only ConcurrentModificationException, InternalException, LimitExceededException, ManagedRuleException and ResourceNotFoundException, so this refusal travels on the protocol ValidationException channel at HTTP 400 — the status and code the emulator already answers. Target$RoleArn is the IAM role EventBridge assumes to invoke that target when the rule fires. The MESSAGE text is not modeled — recorded behavior only: the recorded response is HTTP 400, __type ValidationException, message `RoleArn is required for target <target ARN>.` The FIXED text is `RoleArn is required for target ` plus the trailing `.`; the ONLY variable part is the target ARN, copied verbatim from the offending entry of the request's Targets list. The rule name does NOT appear in AWS's message for this class at all, and the refusal is a whole-request exception rather than a FailedEntries row.

Emulator: the HTTP status (400) and the error code (ValidationException) match, but $.message is `Rule <rule name> does not have RoleArn assigned to invoke target <target ARN>.` — a different sentence built from a different pair of values, interpolating the rule name from the request that AWS's message omits. On this fixture step it answered `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:states:<region>:<account>:stateMachine:<name>.` where AWS answered `RoleArn is required for target arn:aws:states:<region>:<account>:stateMachine:<name>.` (The rule name, state-machine name, region and account id in the recording are per-run filler values and are NOT part of the requirement.)

Why: an error message is a requirement. A client, IaC provider or test layer that recognizes EventBridge's role-less-target refusal — by matching the whole string, by matching the `RoleArn is required for target ` prefix, or by parsing the target ARN out of a known template — does not recognize the emulator's sentence, so a deliberately role-less PutTargets is refused with text that neither matches AWS nor names the member to repair in AWS's terms. Log and alarm rules keyed on AWS's wording never fire, and an operator reading the message is pointed at the rule rather than at the target's RoleArn member.

Fix: the wording of the role-less-target refusal in the events service's request validation — the shared role-less-target helper reached from the PutTargets handler's target-role gate, not the handler's classification (which is already right). Note the scope: that ONE helper words the refusal identically for EVERY role-invoked target class (Step Functions state machines, Kinesis streams, EC2 instances, ECS clusters, SSM automation definitions) and for cross-account targets, so it needs AWS's per-class message rather than one shared sentence.

Traces: events-poller-schedule-rule-target-introspection#task#3 (the single cluster member; affected_count 1).

Related open issue that does NOT own this wire step (named for the fixer): 20261212T013838Z-events-puttargets-the-role-less-target-refusal-is.md records the same wording fault from the BEHAVIORAL corpus (check ids events.bus-target-without-role-arn-rejected-in-both-regions-and-the-rule-keeps-its-targets and events.put-targets-omitted-role-arn-rejected-leaves-prior-target-unchanged) and carries no replay key for this fixture; 20261211T221518Z-events-ssm-events-puttargets-the-refusal-of-a-role-less.md carries the SSM automation-definition class only and 20261211T214931Z / 20261212T013838Z cloudwatch-events-lambda issues carry the cross-account Lambda class only. The replay report marks this step OWNED BY NOTHING (owned_by empty), so it is filed here with its own fixture/step binding.

## Evidence
Wire corpus simparity-wire-aws-v1: 190 fixtures replayed, 1610 steps, 1591 passed, 19 mismatched, 0 errored, 0 blocked, score 98.8%, bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the :34801 data listener accepts). 16 divergence clusters; 15 of them are marked owned_by an existing open issue and are skipped. This is the ONE cluster with an empty owned_by and an empty stub_path.

[mismatch] fixture events-poller-schedule-rule-target-introspection, step task#3, service events, operation PutTargets
  divergence_key: service=events|PutTargets|status=400->400|keys=$.message
  affected: ["events-poller-schedule-rule-target-introspection#task#3"], affected_count 1
  status: expected 400, got 400 (status and $.__type ValidationException both match)
  $.message: value_mismatch
    expected 'RoleArn is required for target arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-probe-poller-sm-a20d62ac.'
    got      'Rule sim2real-probe-poller-rule-a20d62ac does not have RoleArn assigned to invoke target arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-probe-poller-sm-a20d62ac.'

Expected (AWS, recorded): HTTP 400, code ValidationException, message `RoleArn is required for target <target ARN from the request>.`
Actual (emulator):        HTTP 400, code ValidationException, message `Rule <rule name from the request> does not have RoleArn assigned to invoke target <target ARN from the request>.`

Fixed text vs values: `RoleArn is required for target ` and the trailing `.` are the fixed text; the target ARN is the one variable part, taken verbatim from the request's Targets entry. The rule name sim2real-probe-poller-rule-a20d62ac, the state-machine name sim2real-probe-poller-sm-a20d62ac, the region us-west-2 and the account id 000000000000 are per-run values and are NOT part of the requirement; the emulator's defect is that the template interpolates the rule name at all and uses a different sentence.

Smithy consulted: PutTargets signature (input/output members and their constraints) + modeled errors — ValidationException is NOT modeled on the operation, so it travels on the protocol channel at 400, which matches; only the message diverges.

Bootstrap gate: get_bootstrap_status() reports NO pending services (pending == []), and EventBridge is stood up (bootstrapped carries service-com-amazonaws-eventbridge-awsevents and service-com-amazonaws-cloudwatchevents-awsevents), so this is a fidelity finding on a serving service.

## Steps to Reproduce
1. events PutRule Name=<rule> ScheduleExpression=<a schedule, e.g. rate(5 minutes)> State=ENABLED — accepted.
2. events PutTargets Rule=<rule> Targets=[{Id:"<id>", Arn:"arn:aws:states:<region>:<account>:stateMachine:<name>"}] with NO Target RoleArn on that entry (a Step Functions state machine is a role-invoked target class).
   Expect: refused as a whole-request exception — HTTP 400, __type ValidationException, message exactly `RoleArn is required for target arn:aws:states:<region>:<account>:stateMachine:<name>.`
   Observe: HTTP 400, __type ValidationException (both correct), message `Rule <rule> does not have RoleArn assigned to invoke target arn:aws:states:<region>:<account>:stateMachine:<name>.`
3. Re-issue the same PutTargets WITH a Target RoleArn — accepted, FailedEntryCount 0 (unaffected, for context).
4. Replay to confirm: wire fixture events-poller-schedule-rule-target-introspection, step task#3.
