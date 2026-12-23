Issue-Source: trace-sweep-divergence
Issue-Trace: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Shape-Id: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Key: drs|CreateRecoveryPlan|2xx->2xx|$.recoveryPlan.recoveryPlanArn
Issue-Finder-Service: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Trace-Services: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Commit: 0e837bffe4aaa13ae7884d95577783e67096bc76

# drs CreateRecoveryPlan answers a freshly minted recoveryPlanArn where the recorded service reports the plan already created in the same session

> _Note: this issue was identified against the code base at commit `0e837bffe4aaa13ae7884d95577783e67096bc76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan does not report an already-created Recovery Plan when the recorded session's create is repeated; it mints and reports a SECOND plan, so the plan identity the rest of the session is built on (recoveryPlanArn) changes under the client.

AWS: Smithy: CreateRecoveryPlan -> POST /CreateRecoveryPlan, success code 201, output member recoveryPlan (RecoveryPlan) required; RecoveryPlan.recoveryPlanArn required, target StrictDRSARN, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$; CreateRecoveryPlan.clientToken target ClientIdempotencyToken, @idempotencyToken, @length 0..64, documented as "A unique string provided to ensure request idempotency." The modelled refusal for a request that collides with the current state of the target resource is ConflictException (HTTP 409). In the recording, the second CreateRecoveryPlan of this fixture answers 201 carrying the SAME recoveryPlanArn the fixture had already bound from the earlier create in the same session (the fixture expresses that expectation as the bound value {{recovery_plan_arn}}, which is how a recorded ARN whose id segment is generated per run is expressed at all) - i.e. the repeated create is answered with the plan that already exists rather than with a new one. The requirement is the IDENTITY, not any literal ARN: the partition, region, account, the recovery-plan/ resource prefix and the plan id in the answered ARN must be the ones of the plan the session already holds. The per-run plan id and account/region labels themselves are environment values and are not part of the requirement.

Emulator: replay of drs-recovery-plan-lifecycle-and-tag-round-trip step task#1 answers 201 (status matches, and every other member of recoveryPlan matches) but $.recoveryPlan.recoveryPlanArn is a newly minted plan ARN of the form arn:aws:drs:<region>:<account>:recovery-plan/plan-<17 base-62 chars> (observed in this run as a plan id distinct from the one the session's earlier create produced) instead of the ARN of the plan the session already holds. The emulator therefore now holds TWO Recovery Plans where the recorded service holds one, and the later lifecycle steps of the fixture keep operating on the first plan while the second is left behind.

Why: a client that drives this API the way the recording does (create, then re-drive the same create on a retry/replay) gets back a plan ARN it has never seen, so its subsequent GetRecoveryPlan / UpdateRecoveryPlan / TagResource / DeleteRecoveryPlan calls address one plan while a second, orphaned plan stays in the account. Retrying a create - which an SDK does on a timeout or a throttle - stops being safe: it silently duplicates the resource and leaks it, and a client that compares the returned ARN to the one it recorded sees the create as having created a different resource.

Hypothesis (neither the model nor the recording states which member makes the second request a repeat): the emulator's repeat reading is scoped too narrowly to match the recorded repeat - crate::ops::create_recovery_plan reads a repeat ONLY from a non-empty clientToken whose stored TokenedCreate compares equal on token+name+description+tags within the request's region, and misses otherwise, falling through to minting a new id. Because the step answered 201 rather than the emulator's own name-collision ConflictException, both that token reading and the per-region name reading missed for this request.

Fix: the operation's handler and the state reading it rests on - the repeat/idempotency decision at the top of ops/create_recovery_plan.rs and ComAmazonawsDrsElasticdisasterrecoveryserviceState::recovery_plan_created_with / recovery_plan_named in state/recovery_plans.rs, which decide whether a create reports an existing plan or mints one. A create that the service already satisfied must report THAT plan's stored record through RecoveryPlanRecord::to_wire (so the ARN, id, timestamps and tags are the stored plan's), and must not reach state/recovery_plans.rs's id mint.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (CreateRecoveryPlan, expected 201 / actual 201, $.recoveryPlan.recoveryPlanArn value_mismatch; cluster key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn, 1 affected step).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture: drs-recovery-plan-lifecycle-and-tag-round-trip
Step: task#1 (index 1), operation CreateRecoveryPlan, service drs
Verdict: mismatch (not blocked, no stub_path, no owning issue)
Expected status: 201   Actual status: 201
Detail, verbatim: "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-WURFP60omWcpXTUI9')"

Expected: $.recoveryPlan.recoveryPlanArn equals the recovery_plan_arn the fixture already bound from the Recovery Plan created earlier in this same session - the repeated create reports the existing plan.
Actual: $.recoveryPlan.recoveryPlanArn is a different, freshly minted plan ARN (the id segment shown above is this run's generated value and is not itself the requirement); every other member of recoveryPlan, and the 201 status, match.

Source of the modelled facts cited: smithy_query on services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json - operation CreateRecoveryPlan (http POST /CreateRecoveryPlan, code 201, errors incl. ConflictException 409), shapes RecoveryPlan / RecoveryPlanID, and doc for CreateRecoveryPlanRequest$clientToken.

No open issue covers this step: the open issues in this repo are the ec2 GetIpamDiscoveredResourceCidrs stub, the ec2 managed prefix-list catalog issue and the ds CreateMicrosoftAD/DescribeDirectories stage issues; none names drs or CreateRecoveryPlan, and none carries this replay key.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus), or replay fixture drs-recovery-plan-lifecycle-and-tag-round-trip alone.
3. Watch step task#1 (CreateRecoveryPlan): it answers 201, but $.recoveryPlan.recoveryPlanArn is a newly minted plan ARN rather than the ARN of the Recovery Plan the fixture already created in the same session (bound as recovery_plan_arn).
4. Equivalently by hand against the data listener: POST /CreateRecoveryPlan twice with the request body the fixture's two create steps carry (same signed region), then POST /ListRecoveryPlans - the emulator lists two plans and the second create's recoveryPlanArn differs from the first's, where the recorded service answers the second create with the first plan's ARN.
