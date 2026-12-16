Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.deploy-patch-baseline-without-approved-patches-or-approval-rules-rejected-and-rolled-back cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version
Issue-Key: cloudformation__ssm.deploy-patch-baseline-without-approved-patches-or-approval-rules-rejected-and-rolled-back|run#22|AssertionError|assert _REASON.fullmatch(reason or ""), f"CREATE_FAILED reason {reason!r}"
Issue-Key: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version|until#14|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__ssm: 2 net-new divergences — PatchBaseline CREATE_FAILED reason wraps the SSM message in an extra 'Error occurred during operation' prefix; tag-only Parameter update never settles

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 2: the AWS::SSM::PatchBaseline handler prefixes the service message with "Error occurred during operation '<Op>': ".
AWS: recorded behavior only. A PatchBaseline with neither ApprovedPatches nor ApprovalRules makes the resource CREATE_FAILED with ResourceStatusReason of exactly the form: Resource handler returned message: "<service message>[ (Service: Ssm, Status Code: 400, Request ID: <uuid>)][ (SDK Attempt Count: <n>)]" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest) — where <service message> is the SSM refusal "Patch Baseline attribute: Approved Patches and Approval Rule, at least one must be non empty." and nothing else precedes it. The stack then reaches ROLLBACK_COMPLETE and no baseline of that name is listed.
Emulator: the same reason but with "Error occurred during operation 'CreatePatchBaseline': " inserted before the service message, so the quoted handler message reads: Resource handler returned message: "Error occurred during operation 'CreatePatchBaseline': Patch Baseline attribute: ...".
Why: a caller that parses or asserts on the handler reason (change-set gating, deploy-failure classification) does not match, and the reason names an internal handler operation AWS never exposes.
Fix: the AWS::SSM::PatchBaseline resource handler's error mapping — pass the service message through without an "Error occurred during operation '<Op>'" prefix.
Traces: cloudformation__ssm.deploy-patch-baseline-without-approved-patches-or-approval-rules-rejected-and-rolled-back.

Cause 2 of 2: a tag-only update of an AWS::SSM::Parameter never completes.
AWS: recorded behavior only. Updating only the Tags of an AWS::SSM::Parameter settles as UPDATE_COMPLETE and leaves the parameter's Version unchanged.
Emulator: the check exhausts its whole 60 s budget without the update settling, so the stack never reaches a terminal status and the version invariant cannot be read.
Why: a stack whose only change is a tag edit hangs, blocking every later change set on that stack. Related open issue 20261127T125407Z-cloudformation-ssm-a-tag-dropped-from-an-aws.md covers a tag DROPPED from the template; it does not carry this check's replay key and does not describe the stall.
Fix: the AWS::SSM::Parameter resource handler's update path (tag-only diff) in CloudFormation.
Traces: cloudformation__ssm.deploy-ssm-parameter-tag-only-updates-keep-the-version.

## Evidence
Cause 1 — AssertionError: CREATE_FAILED reason 'Resource handler returned message: "Error occurred during operation \'CreatePatchBaseline\': Patch Baseline attribute: Approved Patches and Approval Rule, at least one must be non empty. (Service: Ssm, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'. Expected the same envelope WITHOUT the "Error occurred during operation 'CreatePatchBaseline': " prefix.
Cause 2 — Error: Check timed out after 60.0s (stack update whose only change is the parameter's Tags).

## Steps to Reproduce
1. CreateStack with a single AWS::SSM::PatchBaseline (OperatingSystem AMAZON_LINUX_2023) carrying neither ApprovedPatches nor ApprovalRules; read the Baseline resource's CREATE_FAILED ResourceStatusReason from DescribeStackEvents.
2. CreateStack with an AWS::SSM::Parameter, then UpdateStack changing only its Tags and wait for a terminal stack status; read the parameter's Version.
Re-run both checks in trace_ids.
