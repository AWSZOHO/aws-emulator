Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 32f2308b1c3785471bf52a90cbdf0b2b5e660066

# codecommit__events__sqs: a reference-moving CodeCommit write publishes no 'CodeCommit Repository State Change' event, so the EventBridge→SQS positive control never completes

> _Note: this issue was identified against the code base at commit `32f2308b1c3785471bf52a90cbdf0b2b5e660066`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
Cause 1 of 1: CodeCommit never publishes repository-state-change events to the EventBridge default bus, so a consumer that long-polls an SQS target of a rule matching detail-type 'CodeCommit Repository State Change' waits forever and the check burns its whole deadline before it ever reaches the refusal it is testing.

Related open issue (NOT a cover for this check — the replay report did not mark this check owned by it, so it survives as an unfiled failure): 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md describes the same emitter gap in its Cause 2, but its Issue-Key for this check no longer matches the replayed step, so this failure is not gated by it. That issue also states the wrong field contract (it says detail.referenceName carries 'refs/heads/main'); the contract asserted here is the AWS one and supersedes it — see AWS below.

AWS: recorded behavior only for the eventing itself (CodeCommit's event publication is not in the Smithy model). AWS CodeCommit publishes, with no opt-in and no subscription, an EventBridge envelope on the default bus for every accepted write that moves a reference: source 'aws.codecommit', detail-type 'CodeCommit Repository State Change', and resources containing the repository ARN that CreateRepository returned in repositoryMetadata.Arn. Its detail carries event = 'referenceCreated' when the write creates the ref and 'referenceUpdated' when the ref already existed, referenceName = the BARE branch name (e.g. 'main'), referenceFullName = the full ref ('refs/heads/main'), and commitId = exactly the commitId the accepted PutFile returned. referenceName and referenceFullName are two distinct fields, not one field spelled two ways. The Smithy model (com-amazonaws-codecommit-codecommit-20150413) grounds the API legs of the same check: PutFile returns 200 with required commitId/blobId/treeId and models ParentCommitIdOutdatedException (client, HTTP 400) for a parentCommitId that is no longer the branch tip; GetBranch models BranchDoesNotExistException; GetFile models FileDoesNotExistException (client, HTTP 400). The refused write must emit NOTHING, because it moved no reference.

Emulator: the check does not complete at all — the suite reports 'Check timed out after 60.0s'. It blocks on its first positive control: after create_repository, a put_file that creates refs/heads/main, an EventBridge rule on {'source': ['aws.codecommit'], 'detail-type': ['CodeCommit Repository State Change'], 'resources': [<repo arn>]} with an SQS target whose policy allows events.amazonaws.com, the bounded poll receives no message for that commitId and runs to the harness deadline. No 'CodeCommit Repository State Change' envelope is delivered for an accepted, reference-moving write.

Why: every event-driven CodeCommit integration sees nothing happen — a build triggered by a push, a mirroring consumer, an audit pipeline. Worse for correctness testing, a consumer cannot distinguish the property under test ('no event because the write was refused') from 'this service emits no events at all', so a silent emitter makes the negative case indistinguishable from the positive one.

Fix: event publication in the codecommit crate's reference-moving write path (the PutFile handler and its siblings DeleteFile / CreateCommit / CreateBranch / UpdateDefaultBranch), emitted into the EventBridge default bus only after the write is accepted, with the envelope fields above; and correspondingly no emission on a write refused with ParentCommitIdOutdatedException.

Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Expected: within seconds of an accepted cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed'), the SQS target of the EventBridge rule receives one message whose body is an EventBridge envelope with source 'aws.codecommit', detail-type 'CodeCommit Repository State Change', resources containing the repository ARN, detail.event 'referenceCreated', detail.referenceName 'main', detail.referenceFullName 'refs/heads/main' and detail.commitId equal to the commitId PutFile returned; then, after a second accepted PutFile with parentCommitId = the current tip, an identical envelope with detail.event 'referenceUpdated'.

Actual: no message is ever delivered. The harness reports 'Error: Check timed out after 60.0s' with the check still inside its bounded poll (_poll_until over _drain, sqs.receive_message(MaxNumberOfMessages=10, WaitTimeSeconds=5)), so the later legs — the ParentCommitIdOutdatedException refusal and its exact message, the frozen GetBranch tip, the FileDoesNotExistException 'Could not find path <path>' read, the no-leak hold, and the restored referenceUpdated event — are never evaluated.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cc.create_repository(repositoryName=R, tags={'sim2real-check': ...}) and keep repositoryMetadata.Arn.
3. sqs.create_queue(...), read QueueArn, and set a Policy allowing Principal {'Service': 'events.amazonaws.com'} to sqs:SendMessage on that ARN with ArnLike aws:SourceArn arn:*:events:<region>:<account>:rule/*.
4. events.put_rule(Name=RULE, State='ENABLED', EventPattern=json.dumps({'source': ['aws.codecommit'], 'detail-type': ['CodeCommit Repository State Change'], 'resources': [<repo arn>]})) and events.put_targets(Rule=RULE, Targets=[{'Id': 'q', 'Arn': <queue arn>}]) — assert FailedEntryCount == 0.
5. cc.put_file(repositoryName=R, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed') -> 200 with a commitId.
6. Long-poll the queue -> expect one envelope as described in Evidence within seconds; observe none, until the deadline.
7. Re-replay the check id in trace_ids.
