Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable
Issue-Key: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable|run#39|AssertionError|assert state == "Successful", f"the flow run ended {state!r}, expected 'Successful'"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.customerprofiles#CustomerProfiles_20200815 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81

# appflow__customer-profiles__sqs: an on-demand S3 → Customer Profiles flow run ends 'Error' instead of 'Successful' — a row that fails ingestion fails the whole run instead of being dead-lettered

> _Note: this issue was identified against the code base at commit `4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartFlow

## Description
1 cause.

Cause 1 of 1: StartFlow on the AppFlow flow that Customer Profiles PutIntegration materialises for an S3 source records a run whose terminal executionStatus is `Error`, where AWS ends the same run `Successful`. The file being transferred holds one well-formed row and one row whose UNIQUE-key field is empty; in AWS that single bad row is dead-lettered and the run still succeeds, so the emulator is turning a per-record ingestion failure into a whole-run failure (or failing the transfer outright).
Failing check: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable

AWS: Smithy (com.amazonaws.appflow) models StartFlow as POST /start-flow, success 200, output {flowArn, flowStatus, executionId}, errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(402); DescribeFlowExecutionRecords returns ExecutionRecord{executionId, executionStatus, executionResult, startedAt, lastUpdatedAt, ...} with ExecutionStatus one of InProgress | Successful | Error | CancelStarted | Canceled, documented as "the flow run status and whether it is in progress, has completed successfully, or has failed", and ExecutionResult{errorInfo: ErrorInfo{putFailuresCount, executionMessage}, bytesProcessed, bytesWritten, recordsProcessed, ...}. The model says nothing about how a single unusable record is classified, so for that part: recorded behavior only — the recording shows an OnDemand S3-source flow created through customer-profiles PutIntegration (FlowDefinition with SourceFlowConfig S3 + Projection/NO_OP Map tasks) whose run over a 2-row CSV ends executionStatus 'Successful', with the row lacking the UNIQUE-key field delivered to the domain's DeadLetterQueueUrl as one SQS message whose body is the row object and whose message attributes are DomainName = <the domain>, ObjectTypeName = <the object type> and Message = "The UNIQUE key or PROFILE key does not exist in the profile object" (that sentence is fixed text; the domain and object-type values come from the request/state), while the keyed row attaches to a profile. Per AWS's Customer Profiles S3-integration documentation the dead-letter queue is exactly the channel for records the ingestion cannot key, which is why the run itself is not failed by one.

Emulator: DescribeFlowExecutionRecords for the executionId returned by StartFlow reports executionStatus 'Error' — `AssertionError: the flow run ended 'Error', expected 'Successful'` (check line 284). Every prerequisite call succeeded (kms CreateKey, sqs CreateQueue/SetQueueAttributes granting profile.amazonaws.com sqs:SendMessage, s3 CreateBucket/PutBucketPolicy granting appflow.amazonaws.com, customer-profiles CreateDomain with DeadLetterQueueUrl, PutProfileObjectType with a PROFILE key on `owner` and a UNIQUE key on `ticket`, PutIntegration with the FlowDefinition, StartFlow itself 200 with an executionId), and the domain's one-off empty `{}` test message did arrive on the queue, so the run's terminal status is the first divergence. Because the run is Error, nothing after it is observable: the dead-letter message for the keyless row, the absence of a profile for that row's owner, the keyed row's profile and its ticket list, and the re-ingestion of the corrected object via PutProfileObject are all unreached.

Why: a client wiring the standard S3 → Customer Profiles ingestion path sees its flow run fail wholesale because one record in the file was unusable. The 200 from StartFlow is followed by a terminal 'Error' with no per-record accounting, so good records in the same file are presumed not ingested, the dead-letter queue — the only channel AWS gives for inspecting and re-submitting bad records — stays empty, and automation that gates on executionStatus == 'Successful' (or alerts on 'Error') fires spuriously and never gets a reprocessing path.

Fix: the AppFlow run-execution component — `crate::state::perform_run` and the outcome it hands to `Flow::attach_run_outcome` (reached from services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/start_flow.rs), together with the Customer Profiles ingestion side of that transfer. A record the destination cannot key must be counted as a put failure (ExecutionResult.errorInfo.putFailuresCount / recordsProcessed) and sent to the domain's dead-letter queue with the DomainName, ObjectTypeName and Message attributes, while the run still settles 'Successful' when the transfer itself completed; only a transfer-level failure settles 'Error'.

Traces: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable. Related but not covering this: open issue 20261209T111040Z-appflow-customer-profiles-sqs-customer-profiles-putintegration-answers-501-notimplemented-so-no.md describes this same check failing earlier, at PutIntegration answering 501; PutIntegration now succeeds in this build and the check advances to the flow run's terminal status, which is a different cause in a different component.

## Evidence
Check: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable (verdict: mismatch)

PASSED legs (emulator == AWS): kms CreateKey with a profile.amazonaws.com key policy; sqs CreateQueue + GetQueueAttributes(QueueArn) + SetQueueAttributes with a policy allowing Service profile.amazonaws.com sqs:SendMessage on that ARN; s3 CreateBucket + PutBucketTagging + PutBucketPolicy allowing appflow.amazonaws.com s3:ListBucket/s3:GetObject; customer-profiles CreateDomain(DefaultExpirationDays=2, DefaultEncryptionKey=<key arn>, DeadLetterQueueUrl=<queue url>); the domain's single '{}' test message on the dead-letter queue; PutProfileObjectType(Fields owner/ticket/summary, Keys {_account: [PROFILE on owner], ticketKey: [UNIQUE on ticket]}); s3 PutObject of a 2-row CSV (header owner,ticket,summary; row A = <owner>,<ticket>,'kettle leaks'; row B = <owner-2>,,'lid cracked'); customer-profiles PutIntegration with a FlowDefinition (TriggerType OnDemand, SourceFlowConfig S3 bucket/prefix, Filter+Map tasks) returning a Uri whose flow/<name> was then started; appflow StartFlow -> 200 with an executionId.

FAILING leg: appflow DescribeFlowExecutionRecords(flowName=<flow>) polled until the run reached a terminal status.
  Expected: the ExecutionRecord for that executionId carries executionStatus 'Successful' (and, downstream, exactly one dead-letter message whose body is {"owner": <row B owner>, "ticket": "", "summary": "lid cracked"} with attributes {DomainName: <domain>, ObjectTypeName: <object type>, Message: "The UNIQUE key or PROFILE key does not exist in the profile object"}, no profile for row B's owner, and a profile for row A holding only row A's ticket).
  Actual: executionStatus 'Error' — AssertionError: the flow run ended 'Error', expected 'Successful' (check frame: `state = _until(_run_state, "the flow run never finished", _wait_budget(ctx, 300))` then `assert state == "Successful"`).

Model basis: Smithy com.amazonaws.appflow StartFlow (POST /start-flow, 200; errors Conflict 409 / InternalServer 500 / ResourceNotFound 404 / ServiceQuotaExceeded 402), ExecutionStatus enum [InProgress, Successful, Error, CancelStarted, Canceled], ExecutionRecord.executionResult -> ExecutionResult{errorInfo: ErrorInfo{putFailuresCount, executionMessage}, bytesProcessed, bytesWritten, recordsProcessed}.

Per-run values (bucket, queue, domain, flow, object-type and owner/ticket names, the KMS key ARN, the account id, executionId and timestamps) are not part of the requirement; the terminal executionStatus of a run whose only failure is one unkeyable record, the dead-letter delivery of that record, and the fixed sentence "The UNIQUE key or PROFILE key does not exist in the profile object" are.

## Steps to Reproduce
1. Boot the emulator.
2. kms CreateKey; sqs CreateQueue, GetQueueAttributes for QueueArn, SetQueueAttributes with a Policy allowing Principal {Service: profile.amazonaws.com} sqs:SendMessage on that ARN.
3. s3 CreateBucket and PutBucketPolicy allowing appflow.amazonaws.com s3:ListBucket/s3:GetObject on the bucket and its objects.
4. customer-profiles CreateDomain(DomainName=<domain>, DefaultExpirationDays=2, DefaultEncryptionKey=<key arn>, DeadLetterQueueUrl=<queue url>); drain the one '{}' test message from the queue.
5. customer-profiles PutProfileObjectType(DomainName=<domain>, ObjectTypeName=<type>, AllowProfileCreation=true, Fields owner/ticket/summary, Keys {_account: [{StandardIdentifiers:[PROFILE], FieldNames:[owner]}], ticketKey: [{StandardIdentifiers:[UNIQUE], FieldNames:[ticket]}]}).
6. s3 PutObject(Key="tickets/batch.csv") with header `owner,ticket,summary` and two rows: one complete, one whose ticket column is empty.
7. customer-profiles PutIntegration(DomainName=<domain>, ObjectTypeName=<type>, FlowDefinition={FlowName:<flow>, KmsArn:<key arn>, TriggerConfig:{TriggerType:"OnDemand"}, SourceFlowConfig:{ConnectorType:"S3", SourceConnectorProperties:{S3:{BucketName:<bucket>, BucketPrefix:"tickets"}}}, Tasks:[Filter PROJECTION over the three columns, one NO_OP Map per column]}) -> expect 200; take the flow name from the returned Uri.
8. appflow StartFlow(flowName=<flow>) -> 200 with executionId.
9. appflow DescribeFlowExecutionRecords(flowName=<flow>) until the record for that executionId is terminal.
   Expect executionStatus 'Successful'. Observe 'Error'.
10. Then confirm the downstream contract: exactly one message on the dead-letter queue whose body is the keyless row and whose message attributes are DomainName, ObjectTypeName and Message = "The UNIQUE key or PROFILE key does not exist in the profile object"; SearchProfiles(KeyName="_account", Values=[<keyless row owner>]) empty; SearchProfiles for the keyed row's owner returning a profile whose ListProfileObjects holds only that row's ticket; and PutProfileObject of the dead-lettered object with a ticket filled in creating the missing profile.
11. Replay check appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable to confirm the fix.
