Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-associate-cross-account-replica-replica-arn-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-associate-cross-account-replica-replica-arn-length-bounds secretsmanager-disassociate-cross-account-replica-without-a-link-refused secretsmanager-replica-secret-refuses-writes-and-deletes secretsmanager-replication-unknown-own-region-and-pending-secret
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|AssociateCrossAccountReplica|4xx->4xx|$.Message
Issue-Key: secretsmanager|DisassociateCrossAccountReplica|4xx->4xx|$.Message
Issue-Key: secretsmanager|DisassociateCrossAccountReplica|4xx->4xx|$.__type
Issue-Key: secretsmanager|RestoreSecret|4xx->2xx|$.Message
Issue-Key: secretsmanager|RestoreSecret|4xx->2xx|$.__type
Issue-Key: secretsmanager|RestoreSecret|4xx->2xx|status
Issue-Key: secretsmanager|StopReplicationToReplica|4xx->4xx|$.Message
Issue-Key: secretsmanager|StopReplicationToReplica|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager cross-account and replica-secret guards return the wrong error class and message

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateCrossAccountReplica

## Description
Four net-new root causes in secretsmanager's cross-account-replica and replica-secret guards. Cause 2 is the wire-side counterpart of Cause 5 of the open behavioral issue 20261217T021037Z-secretsmanager-5-causes-duplicate-ids-accepted-by-batchgetsecretvalue.md, which carries no replay key for this fixture step; the divergence was not marked OWNED, so it is filed here with its own binding.

Cause 1 of 4: AssociateCrossAccountReplica blames the Region/partition when the replica ARN itself is invalid.
AWS: Smithy AssociateCrossAccountReplica takes a required CrossAccountReplicaARN (SecretARNType, @length 20..2048) and declares InvalidParameterException (service-common, 400), InvalidRequestException, LimitExceededException and ResourceNotFoundException. A CrossAccountReplicaARN that is within the length bounds but is not a well-formed secret ARN is refused HTTP 400 with the message "Invalid replica secret ARN" — entirely fixed text, with the offending ARN not interpolated.
Emulator: the same request is refused HTTP 400 with "The primary and replica secrets must be in the same Amazon Web Services Region and partition."
Why: the caller is told to move the secret between Regions when the real defect is a malformed ARN, so the suggested remediation cannot work, and message-matching clients mis-route the error.
Fix: the CrossAccountReplicaARN validation in the AssociateCrossAccountReplica handler — parse and reject the ARN shape before comparing Region/partition.
Traces: secretsmanager-associate-cross-account-replica-replica-arn-length-bounds#task#4 (cluster also covers task#5).

Cause 2 of 4: DisassociateCrossAccountReplica mis-classifies a secret that is not a cross-account primary.
AWS: DisassociateCrossAccountReplica declares InvalidRequestException and ResourceNotFoundException (both 400). Called with an existing secret that is not a cross-account primary, it is refused with __type InvalidRequestException and the fixed message "Current secret is not a cross-account primary secret."; ResourceNotFoundException is reserved for an id that does not resolve.
Emulator: it answers __type ResourceNotFoundException with "Secrets Manager can't find the specified cross-account replica.", blaming the replica argument for the primary's state.
Why: a client cannot distinguish "this secret has no cross-account link" from "this secret does not exist", so retry and branching logic keyed on ResourceNotFoundException takes the wrong path.
Fix: the precondition order in the DisassociateCrossAccountReplica handler — check the named secret's cross-account-primary state before resolving the replica ARN.
Traces: secretsmanager-disassociate-cross-account-replica-without-a-link-refused#task#4.

Cause 3 of 4: RestoreSecret is accepted on a replica secret.
AWS: a replica secret accepts no write or lifecycle call in its own Region; RestoreSecret against one is refused with HTTP 400, __type InvalidParameterException and the fixed message "Operation not permitted on a replica secret. Call must be made in primary secret's region."
Emulator: the call answers HTTP 200 with no error members.
Why: a client can mutate a replica directly and believe it succeeded, so the replica diverges from its primary with no signal, and code that must be routed to the primary Region is never corrected.
Fix: the replica-secret guard shared by the lifecycle handlers, applied in RestoreSecret before any state change.
Traces: secretsmanager-replica-secret-refuses-writes-and-deletes#task#7.

Cause 4 of 4: StopReplicationToReplica reports the deletion state instead of the primary/standalone refusal.
AWS: StopReplicationToReplica called against a primary or standalone secret is refused HTTP 400 with __type InvalidParameterException and the fixed message "Operation not permitted on a primary/standalone secret." — that check precedes any scheduled-for-deletion check.
Emulator: it answers __type InvalidRequestException with "You can't perform this operation on the secret because it was marked for deletion."
Why: the caller is told to restore the secret when the operation is simply not applicable to a non-replica, so the obvious remediation still fails and the error class is wrong.
Fix: the precondition order in the StopReplicationToReplica handler — classify the secret as replica/primary before the deletion-state check.
Traces: secretsmanager-replication-unknown-own-region-and-pending-secret#task#9.

## Evidence
Cause 1 (secretsmanager-associate-cross-account-replica-replica-arn-length-bounds#task#4): $.Message expected "Invalid replica secret ARN", got "The primary and replica secrets must be in the same Amazon Web Services Region and partition." (status 400 both sides).
Cause 2 (secretsmanager-disassociate-cross-account-replica-without-a-link-refused#task#4): $.__type expected "InvalidRequestException", got "ResourceNotFoundException"; $.Message expected "Current secret is not a cross-account primary secret.", got "Secrets Manager can't find the specified cross-account replica."
Cause 3 (secretsmanager-replica-secret-refuses-writes-and-deletes#task#7): expected HTTP 400 with {"__type": "InvalidParameterException", "Message": "Operation not permitted on a replica secret. Call must be made in primary secret's region."}; got HTTP 200 with neither member.
Cause 4 (secretsmanager-replication-unknown-own-region-and-pending-secret#task#9): $.__type expected "InvalidParameterException", got "InvalidRequestException"; $.Message expected "Operation not permitted on a primary/standalone secret.", got "You can't perform this operation on the secret because it was marked for deletion."

## Steps to Reproduce
Cause 1: CreateSecret, then AssociateCrossAccountReplica(SecretId, CrossAccountReplicaARN=<a >=20-character string that is not a valid secret ARN>).
Cause 2: CreateSecret two standalone secrets, then DisassociateCrossAccountReplica(SecretId=<first>, CrossAccountReplicaARN=<second>).
Cause 3: create a replicated secret, then RestoreSecret against the replica secret in the replica Region — answers 200 instead of being refused.
Cause 4: CreateSecret a standalone secret, schedule its deletion, then StopReplicationToReplica(SecretId) — the deletion message is returned instead of the primary/standalone refusal.
