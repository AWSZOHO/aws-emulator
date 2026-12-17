Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__efs.deploy-cfn-efs-encrypted-change-replaces-the-file-system cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected
Issue-Key: cloudformation__efs.deploy-cfn-efs-encrypted-change-replaces-the-file-system|run#23|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected|run#21|AssertionError|assert len(reasons) == 1 and refused.fullmatch(reasons[0]), (
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# cloudformation__efs: 2 net-new causes — a create-only Encrypted change fails the stack update instead of replacing the file system, and the EFS maxIO/elastic refusal is re-worded

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteChangeSet

## Description
Two net-new root causes in the CloudFormation/EFS deploy surface. (Related but NOT covering these: open issue 20261123T000847Z-cloudformation-efs-a-filesystempolicy-statement-that-omits-resource.md, which is about FileSystemPolicy normalization.)

Cause 1 of 2: executing a change set that flips the create-only Encrypted property of AWS::EFS::FileSystem fails the resource instead of replacing it.
AWS: Encrypted is create-only on AWS::EFS::FileSystem (AWS::EFS::FileSystem template reference), so the change set marks the resource Modify with Replacement 'True' and a Details entry (Name 'Encrypted', RequiresRecreation 'Always') — the emulator gets both of those right — and ExecuteChangeSet then creates a NEW encrypted file system, repoints the stack's Ref/Outputs at it, reaches UPDATE_COMPLETE, and deletes the old file system in the cleanup phase (recorded behavior: the check asserts UPDATE_COMPLETE, a new fs id, Encrypted true with a KMS key ARN in the caller's account and Region, and the old id answering FileSystemNotFound afterwards).
Emulator: the stack ends UPDATE_ROLLBACK_COMPLETE with the file system's own event rows [('Store','CREATE_COMPLETE'),('Store','UPDATE_FAILED')] — the replacement is never performed. Hypothesis: the EFS resource provider attempts an in-place update of a property EFS cannot change and surfaces the refusal as UPDATE_FAILED rather than taking the replacement path the change set already computed.
Why: any stack that enables encryption on an existing file system — the standard remediation — rolls back instead of deploying, and a client that read the change set's Replacement 'True' is told one thing and given another.
Fix: the AWS::EFS::FileSystem resource provider's update path in CloudFormation (the replacement/cleanup phase of stack update), which must honour the create-only property set it already reports in Details.RequiresRecreation.
Traces: cloudformation__efs.deploy-cfn-efs-encrypted-change-replaces-the-file-system.

Cause 2 of 2: the EFS refusal of PerformanceMode maxIO with ThroughputMode elastic carries the emulator's own wording.
AWS: refusing an elastic-throughput file system in MaxIO performance mode is EFS's own 400 BadRequest validation answer (Smithy: CreateFileSystem errors include BadRequest @httpError 400), and its fixed text is "Elastic throughput is not available for file systems using MaxIO performance mode." CloudFormation surfaces it verbatim in the resource's UPDATE_FAILED ResourceStatusReason as: Resource handler returned message: "<EFS message> (Service: Efs, Status Code: 400, Request ID: <uuid>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest) — only the two uuids and the optional SDK Attempt Count are per-run values; the sentence, the Service/Status Code fields and HandlerErrorCode InvalidRequest are fixed.
Emulator: the envelope and the rollback are right (UPDATE_ROLLBACK_COMPLETE with one Share UPDATE_FAILED row), but the EFS sentence reads "PerformanceMode maxIO is not supported with ThroughputMode elastic" — different wording, and it names the two mode values instead of stating AWS's rule.
Why: operators and tooling match on the EFS sentence to tell this refusal apart from other InvalidRequest failures; a reworded sentence breaks that matching and misreports which constraint was violated.
Fix: the EFS CreateFileSystem validation that pairs PerformanceMode with ThroughputMode — the BadRequest message it emits (the CloudFormation handler then passes it through unchanged).
Traces: cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected.

## Evidence
Cause 1 — Expected: ExecuteChangeSet on the Encrypted flip ends 'UPDATE_COMPLETE' with a replaced (new) file system id. Actual: AssertionError: update ended 'UPDATE_ROLLBACK_COMPLETE': [('Store', 'CREATE_COMPLETE'), ('Store', 'UPDATE_FAILED')].
Cause 2 — Expected ResourceStatusReason: Resource handler returned message: "Elastic throughput is not available for file systems using MaxIO performance mode. (Service: Efs, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest). Actual: Resource handler returned message: "PerformanceMode maxIO is not supported with ThroughputMode elastic (Service: Efs, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest).

## Steps to Reproduce
Cause 1: CreateStack with a single AWS::EFS::FileSystem resource with Encrypted false; wait CREATE_COMPLETE; CreateChangeSet (ChangeSetType UPDATE) with Encrypted true; confirm the change lists Replacement 'True' / ('Encrypted','Always'); ExecuteChangeSet and poll DescribeStacks — it ends UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE.
Cause 2: CreateStack with an AWS::EFS::FileSystem of PerformanceMode generalPurpose + ThroughputMode elastic; wait CREATE_COMPLETE; UpdateStack with PerformanceMode maxIO; read DescribeStackEvents for the resource's UPDATE_FAILED ResourceStatusReason — the embedded EFS sentence is the emulator's wording.
