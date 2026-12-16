Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__pipes__sqs.target-queue-policy-denying-one-pipe-role-withholds-only-that-pipes-delivery
Issue-Key: iam__pipes__sqs.target-queue-policy-denying-one-pipe-role-withholds-only-that-pipes-delivery|run#23|AssertionError|assert all(s.startswith(open_role["RoleId"] + ":") for s in open_senders), (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# iam__pipes__sqs: a message a pipe delivers to its target queue carries a SenderId that is not a session of the pipe's role

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe / ReceiveMessage (SenderId attribute)

## Description
Cause 1 of 1: the SenderId of a record a pipe delivers does not identify the pipe's execution role session.

AWS: recorded behaviour only (SenderId is a ReceiveMessage system attribute, its content is not modelled). A message sent by a pipe under its RoleArn arrives with SenderId of the form `<role unique id>:<session name>` — the role's RoleId as returned by iam:GetRole, a colon, and the assumed-role session name — which is exactly what lets a queue policy distinguish one pipe's deliveries from another's.

Emulator: the delivered record's SenderId is a bare 21-character principal-shaped token (`XXXXXXXXXXXXXXXXXXXXX`) with no `<RoleId>:` prefix, so it names no role and no session.

Why: a client cannot attribute a delivered message to the pipe that sent it, and the recorded scenario — a target queue policy that denies one pipe's role while admitting another's — cannot be verified from the message itself; any consumer-side authorization audit keyed on SenderId is broken.

Fix: the SQS send path used by Pipes (the assumed-role request context that produces the message's SenderId) — set SenderId to `<role RoleId>:<session name>` for a call made under an assumed role.

Traces: iam__pipes__sqs.target-queue-policy-denying-one-pipe-role-withholds-only-that-pipes-delivery.

## Evidence
Expected: every delivered record's SenderId starts with `<the pipe role's RoleId>:`.
Actual: AssertionError: the delivered record's SenderId is not a session of the pipe's own role: 1 sender(s), shapes ['XXXXXXXXXXXXXXXXXXXXX'].

## Steps to Reproduce
1. Create two roles and two pipes (each with its own RoleArn) whose target is the same queue, and note each role's RoleId from iam:GetRole.
2. Let a record flow through one pipe, then ReceiveMessage with AttributeNames=['SenderId'].
3. The SenderId carries no '<RoleId>:' prefix.
