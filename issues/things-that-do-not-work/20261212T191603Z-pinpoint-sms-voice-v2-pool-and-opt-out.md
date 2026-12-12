Issue-Source: trace-sweep-divergence
Issue-Trace: pinpoint-sms-voice-v2-opt-out-list-and-number-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pinpoint-sms-voice-v2-opt-out-list-and-number-lifecycle pinpoint-sms-voice-v2-opt-out-list-lifecycle pinpoint-sms-voice-v2-phone-pool-lifecycle
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2|DescribeOptedOutNumbers|2xx->2xx|$.OptedOutNumbers[*]
Issue-Key: pinpoint-sms-voice-v2|DescribePools|2xx->2xx|$.Pools[*].DeletionProtectionEnabled
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|$.Message
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|$.Reason
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|$.ResourceId
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|$.ResourceType
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|$.__type
Issue-Key: pinpoint-sms-voice-v2|DeletePool|4xx->2xx|status
Issue-Key: pinpoint-sms-voice-v2|DescribePools|2xx->4xx|$.Pools
Issue-Key: pinpoint-sms-voice-v2|DescribePools|2xx->4xx|status
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.CreatedTimestamp
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.MessageType
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.OptOutListName
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.PoolArn
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.PoolId
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.SelfManagedOptOutsEnabled
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.SharedRoutesEnabled
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.Status
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|$.TwoWayEnabled
Issue-Key: pinpoint-sms-voice-v2|DeletePool|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: 45ad00f1f265978c9783b6aabcbfecf6fe9d64c2

# pinpoint-sms-voice-v2 pool and opt-out-list state transitions are not applied: 5 net-new causes

> _Note: this issue was identified against the code base at commit `45ad00f1f265978c9783b6aabcbfecf6fe9d64c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOptedOutNumbers

## Description
Five net-new wire divergences in pinpoint-sms-voice-v2 share one fault: a mutation of an opt-out list or of a pool is never reflected in the stored resource, so every later read of that resource — and every guard that reads it — answers from state the mutation should have changed. The pool causes compound: because the pool's deletion-protection flag never becomes true, the DeletePool conflict gate never fires, the pool is destroyed when AWS would have refused the delete, and the two remaining steps of the lifecycle then fail against a pool that no longer exists.

This bundle carries FIVE causes; all five must be closed. The related open issue 20261210T172413Z-pinpoint-sms-voice-v2-phone-number-lifecycle-is.md covers the PHONE-NUMBER lifecycle clusters (RequestPhoneNumber/ReleasePhoneNumber/DescribePhoneNumbers) and does NOT cover any cause below.

=== Cause 1 of 5: DescribeOptedOutNumbers keeps reporting a number whose opt-out was removed ===
AWS: Smithy pinpointsmsvoicev2 — DescribeOptedOutNumbers returns OptOutListName/OptOutListArn plus OptedOutNumbers (list of OptedOutNumberInformation{OptedOutNumber, OptedOutTimestamp, EndUserOptedOut}). An opt-out entry exists only while the list holds it: PutOptedOutNumber adds one and DeleteOptedOutNumber removes it (DeleteOptedOutNumber output echoes OptOutListName/OptedOutNumber/OptedOutTimestamp/EndUserOptedOut for the entry it removed). After the entry is removed, a describe of that list reports the number no more; a list with no entries reports OptedOutNumbers as an empty list.
Emulator: after the opt-out entry for the list is removed, DescribeOptedOutNumbers still answers 200 with one element — OptedOutNumbers[0] = {OptedOutNumber: <the number>, OptedOutTimestamp: <epoch>, EndUserOptedOut: false} — where the recording has an empty list ($.OptedOutNumbers[0]: extra, expected None).
Hypothesis: the removal never reaches the store because DeleteOptedOutNumber is still a scaffold stub (services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/delete_opted_out_number.rs carries the 'SCAFFOLDED, NOT IMPLEMENTED' marker and answers 501), so the describe read is correct about a store that was never updated. The divergence filed here is the describe step, which is what a client sees.
Why: a client that opts a recipient back in (DeleteOptedOutNumber) and then re-reads the opt-out list still sees the recipient opted out, so it keeps suppressing messages to a number AWS would now deliver to; an opt-out list is never observably emptied.
Fix: the opt-out-list state for this service (the removal path backing DeleteOptedOutNumber) plus DescribeOptedOutNumbers reading from it — src/ops/delete_opted_out_number.rs and the opt-out-list records in src/state.rs; DescribeOptedOutNumbers itself must report the empty list once the entry is gone.
Traces: pinpoint-sms-voice-v2-opt-out-list-and-number-lifecycle#task#7, pinpoint-sms-voice-v2-opt-out-list-lifecycle#task#8.

=== Cause 2 of 5: a pool's DeletionProtectionEnabled is never true on a later read ===
AWS: Smithy pinpointsmsvoicev2 — PoolInformation$DeletionProtectionEnabled (PrimitiveBoolean, default false, required) is reported by DescribePools; it is set by CreatePool$DeletionProtectionEnabled and changed by UpdatePool$DeletionProtectionEnabled, whose doc reads 'By default this is set to false. When set to true the pool can't be deleted. You can change this value using the UpdatePool action.' Once enabled, every DescribePools of that pool reports DeletionProtectionEnabled true until it is disabled again.
Emulator: DescribePools answers 200 but reports $.Pools[0].DeletionProtectionEnabled = false for a pool whose deletion protection is enabled in the recording (expected true).
Hypothesis: the enable never lands in the PoolRecord, because UpdatePool is still a scaffold stub (src/ops/update_pool.rs returns Scaffolded::not_implemented) and nothing else mutates the flag; DescribePools faithfully serializes record.deletion_protection_enabled (src/ops/describe_pools.rs::pool_information).
Why: a client cannot observe or rely on deletion protection: it reads a protected pool as unprotected, and every guard keyed off that flag (see Cause 3) silently stops applying.
Fix: the pool's state and the mutation path that writes DeletionProtectionEnabled (src/ops/update_pool.rs and the PoolRecord in src/state.rs); DescribePools must keep reading the flag from the record.
Traces: pinpoint-sms-voice-v2-phone-pool-lifecycle#task#7.

=== Cause 3 of 5: DeletePool deletes a deletion-protected pool with 200 instead of refusing with ConflictException ===
AWS: Smithy pinpointsmsvoicev2 — DeletePool documents 'If the pool status isn't active or if deletion protection is enabled, an error is returned', and models ConflictException (client error, HTTP 400) with members Message, Reason (ConflictExceptionReason, which includes DELETION_PROTECTION_ENABLED), ResourceType and ResourceId. The recorded refusal is HTTP 400 with __type 'com.amazonaws.smsvoice.exceptions#ConflictException', Reason 'DELETION_PROTECTION_ENABLED', ResourceType 'pool', ResourceId the pool's PoolId, and Message of the form: fixed text 'Conflict Occurred - Reason="' + the reason + '" ResourceType="' + the resource type + '" ResourceId="' + the resource id + '"' — i.e. the fixed text is 'Conflict Occurred - Reason="…" ResourceType="…" ResourceId="…"' and the three quoted values are the reason constant (DELETION_PROTECTION_ENABLED), the literal resource type 'pool', and the PoolId from the request/state (the recording's pool-6609… id is one run's value, not part of the template). Nothing is deleted.
Emulator: the request succeeds — HTTP 200 with a DeletePool body, no __type/Message/Reason/ResourceId/ResourceType — and the pool is actually removed.
Why: a client's deletion protection is not enforced: a pool it marked undeletable is destroyed, its origination identities are disassociated, and no error tells the client the delete should have been refused. This is unrecoverable state loss, not just a wrong status.
Fix: DeletePool's validation/guard before the state write (src/ops/delete_pool.rs), reading the pool record's deletion-protection flag (which Cause 2 must make truthful) and returning the modeled ConflictException with Reason/ResourceType/ResourceId and the message template above.
Traces: pinpoint-sms-voice-v2-phone-pool-lifecycle#task#8.

=== Cause 4 of 5: DescribePools answers 400 ResourceNotFoundException for a pool that must still exist ===
AWS: Smithy pinpointsmsvoicev2 — DescribePools returns 200 with Pools[] for pools the account holds; ResourceNotFoundException (HTTP 400) is for a PoolId that names no pool. A pool whose delete was refused is still held, so the describe that follows the refused delete returns 200 with that pool: Status 'ACTIVE' (PoolStatus is CREATING|ACTIVE|DELETING), DeletionProtectionEnabled true, MessageType 'TRANSACTIONAL', OptOutListName 'Default', PoolArn/PoolId of the pool, SelfManagedOptOutsEnabled/SharedRoutesEnabled/TwoWayEnabled false and CreatedTimestamp.
Emulator: HTTP 400 with no Pools member — the pool is gone, because the delete that AWS refused (Cause 3) succeeded here.
Why: every read-after-write a client makes against a protected pool fails with a not-found, so the client concludes the pool was deleted (or was never created) and cannot continue the lifecycle.
Fix: follows from Cause 3 — DeletePool must not write when protection is on, so the pool stays in the store; DescribePools' own select/not-found path (src/ops/describe_pools.rs) is then correct.
Traces: pinpoint-sms-voice-v2-phone-pool-lifecycle#task#9.

=== Cause 5 of 5: DeletePool answers 400 instead of 200/DELETING for the delete that is actually allowed ===
AWS: Smithy pinpointsmsvoicev2 — a DeletePool on an existing pool whose deletion protection is off returns HTTP 200 with the record as it read while it still existed: PoolArn, PoolId, Status, MessageType, OptOutListName, SelfManagedOptOutsEnabled, SharedRoutesEnabled, TwoWayEnabled and CreatedTimestamp. The recording's Status for this response is 'DELETING' (PoolStatus enum), i.e. the deleted pool is reported in its terminal transition rather than as ACTIVE.
Emulator: HTTP 400 with none of those members — the pool had already been destroyed by the earlier, wrongly-permitted delete, so the only delete AWS actually serves fails.
Why: the client cannot complete teardown: the authorized delete errors out, and it never sees the DELETING status that tells it the pool is being torn down.
Fix: DeletePool's handler and the pool state it reads/writes (src/ops/delete_pool.rs plus PoolRecord in src/state.rs) — once the protected delete is refused (Cause 3) this delete must succeed and report Status 'DELETING' for the removed pool.
Traces: pinpoint-sms-voice-v2-phone-pool-lifecycle#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 137/176 steps passed, 39 mismatched):

Cause 1 — DescribeOptedOutNumbers, fixture pinpoint-sms-voice-v2-opt-out-list-and-number-lifecycle step task#7 (also pinpoint-sms-voice-v2-opt-out-list-lifecycle#task#8): expected 200, got 200; '$.OptedOutNumbers[0]: extra (expected None, got {"OptedOutNumber": "+15555550100", "OptedOutTimestamp": 1797102746, "EndUserOptedOut": False})'.

Cause 2 — DescribePools, fixture pinpoint-sms-voice-v2-phone-pool-lifecycle step task#7: expected 200, got 200; '$.Pools[0].DeletionProtectionEnabled: value_mismatch (expected True, got False)'.

Cause 3 — DeletePool, fixture pinpoint-sms-voice-v2-phone-pool-lifecycle step task#8: 'status: expected 400, got 200'; missing '$.__type' = 'com.amazonaws.smsvoice.exceptions#ConflictException', missing '$.Message' = 'Conflict Occurred - Reason="DELETION_PROTECTION_ENABLED" ResourceType="pool" ResourceId="pool-6609b2b69ab96ba43d96e5df778de453"', missing '$.Reason' = 'DELETION_PROTECTION_ENABLED', missing '$.ResourceType' = 'pool', missing '$.ResourceId' = the PoolId. The emulator returned a success body instead.

Cause 4 — DescribePools, fixture pinpoint-sms-voice-v2-phone-pool-lifecycle step task#9: 'status: expected 200, got 400'; '$.Pools: missing (expected [{CreatedTimestamp: <shaped-not-asserted>, DeletionProtectionEnabled: True, MessageType: TRANSACTIONAL, OptOutListName: Default, PoolArn: arn:aws:sms-voice:us-west-2:<acct>:pool/<poolId>, PoolId: <poolId>, SelfManagedOptOutsEnabled: False, SharedRoutesEnabled: False, Status: ACTIVE, TwoWayEnabled: False}], got None)'.

Cause 5 — DeletePool, fixture pinpoint-sms-voice-v2-phone-pool-lifecycle step task#11: 'status: expected 200, got 400'; all of $.PoolId, $.PoolArn, $.Status (expected 'DELETING'), $.MessageType ('TRANSACTIONAL'), $.OptOutListName ('Default'), $.SelfManagedOptOutsEnabled (False), $.SharedRoutesEnabled (False), $.TwoWayEnabled (False) and $.CreatedTimestamp reported missing.

Supporting source state in this checkout: src/ops/delete_opted_out_number.rs and src/ops/update_pool.rs both still carry the 'SCAFFOLDED, NOT IMPLEMENTED' marker and return Scaffolded::not_implemented, while src/ops/delete_pool.rs documents the deletion-protection conflict gate and src/ops/describe_pools.rs serializes deletion_protection_enabled straight from PoolRecord.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture pinpoint-sms-voice-v2-opt-out-list-and-number-lifecycle (step task#7) — create an opt-out list, PutOptedOutNumber a number, remove the opt-out entry for it, then call DescribeOptedOutNumbers for that list: the emulator still lists the number, AWS reports an empty OptedOutNumbers.
3. Causes 2-5: replay fixture pinpoint-sms-voice-v2-phone-pool-lifecycle — create a pool around a leased phone number and enable deletion protection on it, then:
   a. DescribePools(PoolIds=[<poolId>]) (task#7) -> emulator reports DeletionProtectionEnabled false instead of true.
   b. DeletePool(PoolId=<poolId>) (task#8) -> emulator returns 200 and deletes the pool instead of 400 ConflictException Reason=DELETION_PROTECTION_ENABLED, ResourceType=pool, ResourceId=<poolId>.
   c. DescribePools(PoolIds=[<poolId>]) (task#9) -> emulator returns 400 instead of 200 with the pool still ACTIVE and protected.
   d. Disable deletion protection, then DeletePool(PoolId=<poolId>) (task#11) -> emulator returns 400 instead of 200 with Status 'DELETING' and the deleted pool's members.
