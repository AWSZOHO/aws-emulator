Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-desired-state-halts-then-resumes-delivery
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-desired-state-halts-then-resumes-delivery|_receive_all#19|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# pipes: UpdatePipe DesiredState=STOPPED then RUNNING never completes a halt-and-resume of delivery

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Related open issues, named because a reader will find them and none of them claimed this replay key: 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md covers an UpdatePipe that REPLACES FilterCriteria on a live pipe (a configuration change the running poller must re-read), not a DesiredState toggle; 20261217T085433Z-pipes-updatepipe-stores-empty-values-instead-of-clearing.md covers empty-value clearing and whole-object replacement of the parameter objects; 20261217T153253Z-pipes-sqs-a-pipe-created-with-sourceparameters-filtercriteria.md covers a filtered SQS->SQS pipe that never relays. None of them lists this check id, and plain SQS->SQS relay IS serving in this run (pipes 105/130, pipes__sqs 14/15), so this is not a "no data plane" failure.

Cause 1 of 1: the lifecycle an IaC tool uses to pause and resume a pipe — UpdatePipe(DesiredState=STOPPED) followed by UpdatePipe(DesiredState=RUNNING), rather than StopPipe/StartPipe — never reaches an observable halt-then-resume of delivery: the check that drives exactly that sequence over an SQS source and SQS target never completes. Failing check: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#UpdatePipe, PUT /v1/pipes/{Name}, success 200, @idempotent; required input Name (PipeName, @httpLabel, @length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$) and RoleArn; DesiredState targets RequestedPipeState (RUNNING | STOPPED) and is documented as "The state the pipe should be in"; UpdatePipe's own documentation states EventBridge updates only the fields specified. UpdatePipe's output and DescribePipe both report DesiredState plus CurrentState (PipeState: CREATING, STARTING, RUNNING, STOPPING, STOPPED, UPDATING, ...), which is how a client observes the toggle settling; modeled errors ConflictException 409, NotFoundException 404, ValidationException 400, ThrottlingException 429, InternalException 500. The data-plane consequence is recorded behavior only (the model covers the control plane, and the emulator's own services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs module doc states the same rule): a pipe whose DesiredState is STOPPED consumes nothing from its source, so a message sent while it is stopped stays on the source queue — visible and counted by ApproximateNumberOfMessages — and never appears at the target; the next call that makes the pipe RUNNING again resumes consumption of everything that accumulated while it was stopped, so that withheld message is then delivered. UpdatePipe is a legitimate way to perform both halves of that toggle: DesiredState is a member of UpdatePipe, not only of StopPipe/StartPipe.

Emulator: the check never completes. Replay reports `[mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery / Error: Check timed out after 60.0s`, with no frame captured, so none of the three decisive assertions is evaluated: (a) that a message sent after UpdatePipe(DesiredState=STOPPED) has settled is absent from the target, (b) that the source queue still reports ApproximateNumberOfMessages == 1 for that withheld message, and (c) that UpdatePipe(DesiredState=RUNNING) then delivers exactly that message to the target. Control-plane handling of DesiredState is present — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs assigns `pipe.desired_state = requested_state`, then `begin_transition(UPDATING, &settled)` — and the resume branch calls `crate::state::data_plane::drive_pipe(...)` only under the comment "An update that leaves the pipe meant to RUN starts its poller if the pipe has none — an update that stopped it needs no call, because the poller ends itself as soon as the pipe is no longer RUNNING". Hypothesis (the replay reached no stage, so this is NOT confirmed by it): either the stop half is not observed by the in-flight poller (the message sent while STOPPED is consumed anyway, or the pipe does not rest in STOPPED across the hold window), or the resume half does not stand a poller up again — `drive_pipe` starts one only when the pipe has none, and the claim taken by the previous poller (PollerClaim / `release_poller` in services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs) must therefore be released on the STOP path for the resume to take, so a claim left behind leaves the resumed pipe with no poller and the withheld message never delivered.

Why: pausing and resuming a pipe through UpdatePipe is how IaC tools (CloudFormation/Terraform-style converge loops) toggle a pipe, since they re-PUT the whole resource rather than calling StopPipe/StartPipe. A client relying on AWS's behavior gets either of two wrong outcomes it cannot distinguish from outside: a pipe it believes it paused keeps draining its source (records it meant to hold back are consumed and delivered — a correctness and cost problem, and the queue it inspects reads empty), or a pipe it resumed never restarts (the backlog it accumulated while stopped is never delivered and the pipe looks RUNNING while moving nothing). Both are silent: DescribePipe reports DesiredState/CurrentState as asked either way.

Fix: the UpdatePipe handler's DesiredState hand-off to the data plane and the poller's start/stop gate — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs (the branch that calls `drive_pipe` only for a settled RUNNING state, and the UPDATING->STOPPED / UPDATING->RUNNING settle it leaves behind) together with services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (the per-read `runs_now` gate that must stop consumption the moment the record says the pipe no longer runs, and the poller claim that must be released when the poller ends so a later UpdatePipe making the pipe RUNNING again stands a new poller up and resumes the undeleted backlog).

Traces: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 206/243 passed (84.8%); Mismatched 37, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving: SQS CreateQueue/SendMessage/ReceiveMessage/GetQueueAttributes/DeleteMessage, IAM CreateRole/PutRolePolicy and pipes CreatePipe/DescribePipe/UpdatePipe/DeletePipe all answer, and pipes passed 105/130 (81%).

Failing check (the only surviving, unowned failure in this run; the other 36 are marked OWNED by an already-filed issue):
  [mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; queue/role/pipe names, ARNs and the marker bodies are per-run examples):
  1. CreatePipe(SQS source -> SQS target, RoleArn, DesiredState=RUNNING, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}) settles at CurrentState RUNNING, and a message sent to the source arrives at the target with Body equal to the sent body (positive control).
  2. UpdatePipe(Name, RoleArn, DesiredState=STOPPED) -> 200; DescribePipe then reports DesiredState=="STOPPED" and settles at CurrentState=="STOPPED" and STAYS there (re-checked across a hold window, which allows for outstanding long polls draining).
  3. A message sent after that settle must NOT appear at the target during a drain window, and the source must still report ApproximateNumberOfMessages == 1 for it (withheld, not consumed).
  4. UpdatePipe(Name, RoleArn, DesiredState=RUNNING) -> 200; DescribePipe reports DesiredState=="RUNNING" and CurrentState=="RUNNING", and the message withheld in step 3 is then delivered to the target with that exact body.
  5. DeletePipe followed by DescribePipe answering NotFoundException (404).

Actual: the check produces no verdict for steps 3 and 4 — it times out at the 60.0 s harness cap with no frame, so no delivered/withheld set and no post-resume delivery is ever observed. No modeled error is returned: the control-plane calls succeed (UpdatePipe 200 with DesiredState echoed), so the divergence is entirely that the halt-and-resume of DELIVERY is not observable.

Caveat recorded for the fixer, not a requirement: this check's own protocol contains unconditional waits — a ~40 s state-hold across the stop settle plus a ~45 s target drain window, before the 90 s source-count poll and the resume waits — so the 60.0 s harness cap is reached inside the check's own waiting. Confirm with the cap raised, or by driving the sequence by hand, which half of the toggle diverges. Generated names, ARNs, marker bodies, hosts, ports, request ids and timestamps differ every run and are examples only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe pipes.update-pipe-desired-state-halts-then-resumes-delivery failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's own ~2 minute protocol): create two SQS queues (source, target) and an IAM role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.
3. CreatePipe(Name, RoleArn, Source=<source arn>, Target=<target arn>, DesiredState=RUNNING, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}); poll DescribePipe until CurrentState==RUNNING.
4. SendMessage a 'control-<hex>' body to the source and confirm it reaches the target unchanged (positive control — this half works today).
5. UpdatePipe(Name=<name>, RoleArn=<role arn>, DesiredState=STOPPED); poll DescribePipe until CurrentState==STOPPED and DesiredState==STOPPED, then re-read DescribePipe every 2 s for ~40 s and confirm CurrentState never leaves STOPPED.
6. SendMessage a 'held-<hex>' body to the source. Drain the target for ~45 s: the held body must NOT appear. If it does, the stop half is the defect (the poller consumed a record after the pipe was stopped).
7. GetQueueAttributes(ApproximateNumberOfMessages) on the source: it must read 1 (the withheld message is still there, counted and undeleted). A 0 here means the record was consumed while the pipe was stopped.
8. UpdatePipe(Name, RoleArn, DesiredState=RUNNING); poll DescribePipe until CurrentState==RUNNING, then poll the target for the held body. If it never arrives, the resume half is the defect (no poller was stood up again for the pipe, or the backlog is not resumed).
9. DeletePipe and poll DescribePipe until it answers NotFoundException (404).
10. Re-replay pipes.update-pipe-desired-state-halts-then-resumes-delivery to confirm the fix.
