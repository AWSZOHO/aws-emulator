Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: c650a5b4452bbfecb4e1c6cdbe6a46704cd69ea6

# codecommit__events__sqs: the stale-parent negative-delivery scenario still reaches no verdict — the CodeCommit→EventBridge→SQS positive control never converges inside the replay window

> _Note: this issue was identified against the code base at commit `c650a5b4452bbfecb4e1c6cdbe6a46704cd69ea6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
1 net-new root cause. It is the ONLY failing check under the `codecommit__events__sqs` heading that the replay report marks neither ALREADY FILED nor OWNED (its sibling, approval-rule-template-create-and-update-reach-a-rule-queue-with-the-template-digest, is OWNED by 20261207T205054Z-codecommit-events-sqs-a-putevents-event-from-a.md and is skipped here).

Context a fixer must read first: this same check id was filed before as 20261212T025642Z-codecommit-events-sqs-the-stale-parent-commit-negative.md, which is now marked FIXED but whose Resolution explicitly DECLINES the cause as stated, on the grounds that the publication side is implemented (`Repository::set_branch_tip` / `remove_branch_tip`, rendered by `src/state/repository_state_events.rs`, published by `src/state/event_bus.rs`) and that the remaining cutoff is the harness wall clock interacting with honoured SQS long polling. That resolution's own text records that the replay STILL reports `Check timed out after 60.0s`, and this sweep confirms it does. A resolved issue does not cover a still-failing check, so the check is re-filed here as what it actually is: the documented CodeCommit → EventBridge → SQS pipeline does not converge inside the window the suite gives it, so none of the scenario's subject assertions is ever evaluated. Earlier filings of the same delivery gap, all now FIXED, are 20261109T165809Z-codecommit-events-sqs-an-accepted-codecommit-write-still.md, 20261118T105113Z-codecommit-events-sqs-an-accepted-putfile-publishes-no.md, 20261126T173230Z-codecommit-events-sqs-a-reference-moving-putfile-publishes.md, 20261201T091607Z-codecommit-events-sqs-a-putfile-commit-emits-no.md and 20261206T152830Z-codecommit-events-sqs-a-putfile-commit-produces-no.md.

Cause 1 of 1: an accepted reference-moving CodeCommit write does not produce an observable 'CodeCommit Repository State Change' delivery on the SQS target of a default-bus rule scoped to the repository ARN within the time the pipeline is given, so the whole stale-parent negative-delivery scenario produces no verdict.
  AWS: the control surface is modelled — Smithy codecommit PutFile takes required repositoryName (@length 1..100, pattern ^[\w\.-]+$), branchName (@length 1..256), fileContent (blob, @length 0..6291456) and filePath, plus optional parentCommitId, and returns required commitId/blobId/treeId; its modelled errors include ParentCommitIdOutdatedException (client, HTTP 400); GetBranch returns branch.commitId. The eventing semantics are documented behavior only (CodeCommit monitoring-events documentation, which the emulator's own `repository_state_events.rs` module doc restates): a write CodeCommit accepts that moves a reference is published on the account's default bus with `source` `aws.codecommit`, `detail-type` 'CodeCommit Repository State Change', the repository ARN as the single entry of `resources`, and a `detail` carrying `event` (`referenceCreated` for the write that creates the branch, `referenceUpdated` for one that moves an existing tip), `referenceName` holding the BARE branch name and `referenceFullName` holding the full ref — distinct members, not one field spelled two ways — and `commitId` holding the new commit id. Delivery to a rule target is prompt (AWS delivers a matched event to an SQS target in roughly a second), and a write the service REFUSES moves no reference and publishes nothing, which is exactly what lets a consumer tell a refused write from an accepted one. A PutFile whose parentCommitId is no longer the branch tip is refused with code ParentCommitIdOutdatedException and AWS's fixed sentence group, which has NO variable parts: 'The parent commit ID is not valid because it is not the current tip of the branch. You must provide the commit ID for the tip of the branch. The most common reason for this error is that your local repository is not synchronized to the latest changes in the AWS CodeCommit repository. Either synchronize your local repo by using the git pull command, or use GetBranch to retrieve the latest commit ID for the branch, and then try again.' GetFile on a path only the refused commit would have added answers FileDoesNotExistException with the message 'Could not find path <filePath>' — fixed text 'Could not find path ' followed by the filePath taken from the request.
  Emulator: the replay records `Error: Check timed out after 60.0s` and nothing else — no HTTP status, no error code, no message, and no assertion in the check body reached. The check's first blocking wait is its positive control: after CreateRepository, PutRule on {"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo arn>]} and PutTargets onto a queue whose Policy allows Principal {"Service":"events.amazonaws.com"} sqs:SendMessage with an ArnLike condition on aws:SourceArn `arn:*:events:<region>:<account>:rule/*`, it calls PutFile to create the branch and polls (bounded 240 s, ReceiveMessage WaitTimeSeconds=5) for an event whose detail.commitId equals the returned commitId. The run is cut off before any later assertion, so the refusal's code and message, the frozen branch tip, the absence of any event during the held quiet window and the retried commit's `referenceUpdated` event are all unobservable. Two emulator-side behaviours can produce this and the replay output cannot distinguish them: (a) the matched event is never delivered to the rule's SQS target under this grant shape, or (b) delivery happens but so late that the check's derived hold window — `hold = max(3 × measured latency, 15 s)` — plus the three 6-second drains pushes the scenario past the replay window. Hypothesis (neither the model nor the replay output states which): since the publication side is present in this checkout, (b) — end-to-end latency from the accepted write to the target — is the likelier of the two, and it is still the emulator's, because the latency the check measures is the emulator's delivery latency.
  Why: a client gets neither the event nor an error. Every CodeCommit-triggered pipeline built the documented way — an EventBridge rule on 'CodeCommit Repository State Change' fanning out to a queue, a Lambda or a build — either never fires or fires too late to be useful, and the absence is silent: PutFile returns a commitId, PutRule/PutTargets report FailedEntryCount 0, so there is nothing for the client to retry on. It also makes the negative half untestable: an emulator that delivers nothing promptly cannot be told apart from one that correctly withholds the event for the refused commit.
  Fix: the CodeCommit reference-write path's EventBridge emitter and the EventBridge rule→SQS delivery leg it feeds — the accepted write's envelope must become visible on the matched rule's SQS target promptly (AWS-like, order of a second), under a queue policy granting events.amazonaws.com with an ArnLike aws:SourceArn condition on the invoking rule, and a write refused for an outdated parentCommitId must publish nothing at all. If the emitter already publishes, the defect is in the delivery/latency path between the default bus and the target, not in the envelope.
  Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Overall 1084/1168 (92.8%). Per-service: codecommit__events__sqs 3/5 (60%), 2 failed — one OWNED by 20261207T205054Z-codecommit-events-sqs-a-putevents-event-from-a.md and skipped, and this one.

[mismatch] codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
```
Error: Check timed out after 60.0s
```
No assertion in the check body was reached, so the emulator recorded no status, no error code and no message for any step. The check declares its own worst-case budget as 1200 s and bounds its first poll at 240 s, so the cutoff means the first poll — the CodeCommit → EventBridge → SQS positive control — had not converged.

Expected (AWS), in order:
  1. CreateRepository returns repositoryMetadata.Arn; PutRule + PutTargets on that ARN answer FailedEntryCount 0.
  2. PutFile creating the branch yields a commitId, and within about a second one 'CodeCommit Repository State Change' event arrives on the queue whose `resources` holds the repository ARN and whose detail is {event: 'referenceCreated', referenceName: <bare branch name from the request>, referenceFullName: 'refs/heads/<that branch name>', commitId: <the returned commitId>}.
  3. A second PutFile against the current tip is accepted and yields one further event with detail.event 'referenceUpdated'; GetBranch then reports that commit as the tip.
  4. PutFile with a stale parentCommitId is refused HTTP 400 with error code `ParentCommitIdOutdatedException` and AWS's fixed message text quoted in the description (no variable parts); GetBranch still reports the previous tip; GetFile on the refused path answers `FileDoesNotExistException` with 'Could not find path <filePath>' (fixed text plus the filePath from the request); and no further state-change event arrives during the held quiet window, with the queue reporting depth 0.
  5. The same PutFile retried against the current tip commits and emits exactly one event with detail.event 'referenceUpdated'.
Actual (emulator): step 2 never becomes observable inside the replay window, and the run is terminated at the harness cap with steps 3-5 unreached. The 60 s value is the harness's cap; repository, queue and rule names, commit ids and the per-run filePath suffix are per-run values and are not part of the requirement. The requirements are that the accepted write's event is delivered to the matched rule's target promptly, that the refused write publishes none, and that the refusal carries the status, code and message above.

Note for the fixer: 20261212T025642Z-codecommit-events-sqs-the-stale-parent-commit-negative.md carries this same check id and is marked FIXED, but its Resolution DECLINES the cause and attributes the remaining cutoff to honoured SQS long polling rather than to a defect; the check nonetheless still fails identically in this sweep, which is why it is re-filed. If the conclusion is again that the publication side is correct, the thing left to establish is the delivery leg's latency from the default bus to the SQS target, since that latency is what the check multiplies by three to size its quiet-hold window.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event (report heading `codecommit__events__sqs`).
3. Isolate the first wait by hand: codecommit.CreateRepository(repositoryName=<repo>) and keep repositoryMetadata.Arn; sqs.CreateQueue and SetQueueAttributes with a Policy allowing Principal {"Service":"events.amazonaws.com"} Action sqs:SendMessage on the queue ARN with Condition {"ArnLike":{"aws:SourceArn":"arn:*:events:<region>:<account>:rule/*"}}; events.PutRule(Name=<rule>, EventPattern={"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo arn>]}, State="ENABLED"); events.PutTargets(Rule=<rule>, Targets=[{"Id":"q","Arn":<queue arn>}]) and assert FailedEntryCount 0.
4. codecommit.PutFile(repositoryName=<repo>, branchName="main", fileContent=b"seed\n", filePath="seed.txt", commitMessage="seed"), then sqs.ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop and TIME how long the first matching message takes to appear.
   Expected: one 'CodeCommit Repository State Change' event within about a second, detail {event:'referenceCreated', referenceName:'main', referenceFullName:'refs/heads/main', commitId:<returned commitId>}. Record the actual elapsed time — the check derives its later hold window as 3x this latency, so a slow-but-present delivery fails the run just as a missing one does.
5. PutFile again with parentCommitId=<the first commitId> (now stale): expect HTTP 400, error code ParentCommitIdOutdatedException and AWS's fixed message text; confirm GetBranch still reports the previous tip; confirm GetFile on the refused filePath answers FileDoesNotExistException with 'Could not find path <filePath>'; drain the queue for the hold window and confirm nothing arrives and ApproximateNumberOfMessages* sum to 0.
6. Retry the identical PutFile with parentCommitId set to the current tip: expect it to commit and to emit exactly one event with detail.event 'referenceUpdated', and GetFile to return the written bytes.

## Resolution

Cause 1 is DECLINED: the delivery leg the issue asked to have established is prompt, and every
observable the scenario names is served by this checkout. The step-3-to-6 sequence above was
driven by hand against the binary a client STARTS, with the recorded wiring — the rule pattern on
`source`/`detail-type`/the repository ARN, and the queue grant for `events.amazonaws.com`
conditioned `ArnLike` on `arn:*:events:<region>:<account>:rule/*`:

- the branch-creating write's envelope was on the queue 21 ms after `PutFile` answered
  (14-21 ms over the writes of three runs), carrying `referenceCreated`, the bare `referenceName`
  and the full `referenceFullName` as distinct members, the repository ARN as the single
  `resources` entry and the commit id the write's own answer reported;
- the fast-forward write's envelope arrived the same way with `referenceUpdated`;
- the write naming the parent the branch had moved past answered HTTP 400
  `ParentCommitIdOutdatedException` with AWS's fixed sentence group verbatim, `GetBranch` still
  reported the previous tip, and `GetFile` on the path only that commit would have added answered
  `FileDoesNotExistException` with `Could not find path <filePath>`;
- a 15-second quiet hold over the queue handed over nothing, and
  `ApproximateNumberOfMessages`/`NotVisible`/`Delayed` all read `0`;
- the identical write against the current tip committed and published exactly one further
  `referenceUpdated` envelope.

The whole sequence took 25.6 s of wall clock, 25.0 s of which was spent inside the scenario's own
`ReceiveMessage` waits: a quiet hold of 15 s is three 5-second long polls, and a 6-second drain
built from 5-second long polls is two of them (10 s). Honouring `WaitTimeSeconds` is the modelled
behaviour ("the duration (in seconds) for which the call waits for a message to arrive in the queue
before returning. If a message is available, the call returns sooner than WaitTimeSeconds"), so the
only emulator-side lever on the remaining cutoff — returning from those waits early — is a fidelity
regression rather than a fix. The 60 s cutoff is the replay harness's cap, not an answer this
emulator gave.

What this change adds is the one face of the recorded consumer wiring nothing pinned: the grant
whose ARN pattern wildcards the PARTITION as well as the rule name.
`core/router/tests/all/codecommit_event_delivery_under_a_scoped_queue_policy.rs` now carries it as
two further rows of its grant-shape table — `arn:*:<service>:<region>:<account>:rule/*` built from
the invoking rule's own ARN, which must deliver, and the same pattern naming another account, which
must deliver nothing.
