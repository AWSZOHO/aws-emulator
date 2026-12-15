Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered
Issue-Key: customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered|run#31|AssertionError|assert letters == [], f"{len(letters)} dead-letter message(s) besides the unmatched object: {letters!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 05df7b7f0952ee1617085728994252028403443a

# customer-profiles__sqs: a PutProfileObject refused for a missing UNIQUE/PROFILE key is ALSO written to the domain's dead-letter queue

> _Note: this issue was identified against the code base at commit `05df7b7f0952ee1617085728994252028403443a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProfileObject

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: PutProfileObject correctly REFUSES an object that lacks the field its object type's UNIQUE key reads, and then additionally publishes that refused object to the domain's DeadLetterQueueUrl, so the same request is both rejected synchronously and dead-lettered. Failing check: customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered.

AWS: Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json) — com.amazonaws.customerprofiles#PutProfileObject, PUT /domains/{DomainName}/profiles/objects, success 200 returning ProfileObjectUniqueKey, errors AccessDeniedException(403), BadRequestException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429); com.amazonaws.customerprofiles#CreateDomain carries the optional DeadLetterQueueUrl (sqsQueueUrl, @length 0..255) that names the domain's dead-letter queue. The model says nothing about which failures are dead-lettered, so that half is recorded behavior only: a PutProfileObject whose payload does not carry the field named by the object type's UNIQUE (or PROFILE) key is refused IN BAND with 400 BadRequestException and the message 'The UNIQUE key or PROFILE key does not exist in the profile object' — fixed text, no variable part — and nothing is written to the domain's dead-letter queue for it. The dead-letter queue carries the ingestion failures the caller is NOT told about: in the same recording, an object of a type with AllowProfileCreation=false that matches no existing profile is accepted (200) and then dead-lettered, which is exactly the barrier the check uses to prove the queue is reachable and that the refused object is absent from it. The dead-letter message body is the ingested object's JSON and its message attributes name the domain, the object type and the reason (DomainName / ObjectTypeName / Message — names and the reason sentence are the fixed parts, their values come from the request and the domain).

Emulator: the 400 BadRequestException for the keyless object is produced correctly (the check's refusal assertion passes), but the dead-letter queue then yields a SECOND message for that same refused request: body {"owner": "<owner from the request>", "summary": "<the request's payload>"} with message attributes {DomainName: <the domain>, ObjectTypeName: <the type, here the UNIQUE-keyed ticket type>, Message: 'The UNIQUE key or PROFILE key does not exist in the profile object'}. Replay detail: AssertionError: 1 dead-letter message(s) besides the unmatched object: [({'owner': 'acct-nokey-…', 'summary': 'screen flickers'}, {'DomainName': 'sim2real-xsvc-cpkey-…', 'Message': 'The UNIQUE key or PROFILE key does not exist in the profile object', 'ObjectTypeName': 'ServiceTicket'})]. The owner/domain/type values above are per-run values from the request; the requirement is that NO dead-letter message at all exists for a request that was refused in band.

Why: a client that monitors the domain's dead-letter queue is the way Customer Profiles surfaces the failures it could not report to the caller. Duplicating an already-refused, never-ingested request onto that queue makes every client-side validation error look like a server-side ingestion failure: dead-letter alarms and replay/redrive tooling fire on objects the service never accepted, an operator cannot distinguish 'my caller got a 400 and must fix the payload' from 'an object silently failed to match a profile', and any test that asserts a refusal is not dead-lettered (the usual way to prove the two paths are distinct) fails. It also inflates the dead-letter queue with payloads the caller already holds.

Fix: the PutProfileObject handler's refusal path in the customer-profiles service — the key-validation step must return the BadRequestException and stop, without entering the dead-letter publication the ingestion path uses; the dead-letter publication belongs only after the object has been accepted (200) and then fails profile matching/ingestion.

Traces: customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered.

No existing open customer-profiles issue covers this: the adjacent ones concern refusal/absent-resource acceptance (20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md), omitted output members (20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md) and the profile-object-type catalog (20261212T095118Z-customer-profiles-profile-object-type-catalog-and-listings.md); none of them mentions the domain dead-letter queue.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1) against this checkout: Total 1899/2071 passed (91.7%); Mismatched 137, Errored 35, Skipped 0. No bootstrap signal — the emulator served (customer-profiles__sqs 8/9).

Failing check:
  [mismatch] customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered
  File "check_customer_profiles__sqs_put_object_missing_unique_key_rejected_and_not_dead_lettered.py", line 163, in run
    assert letters == [], f"{len(letters)} dead-letter message(s) besides the unmatched object: {letters!r}"
  AssertionError: 1 dead-letter message(s) besides the unmatched object: [({'owner': 'acct-nokey-aff311b025d2', 'summary': 'screen flickers'}, {'DomainName': 'sim2real-xsvc-cpkey-b56a0609dc0e', 'Message': 'The UNIQUE key or PROFILE key does not exist in the profile object', 'ObjectTypeName': 'ServiceTicket'})]

Expected (AWS; the shape is the requirement — domain names, owner/account markers, ticket ids and queue urls are per-run values):
  1. CreateQueue a dead-letter queue, grant profile.amazonaws.com sqs:SendMessage on it, and CreateDomain(DeadLetterQueueUrl=<that queue>) — the domain sends exactly one empty test message '{}' to the queue.
  2. PutProfileObjectType of a type whose Keys declare a PROFILE key on 'owner' and a UNIQUE key on 'ticket' (AllowProfileCreation=true), plus a second type with the same keys and AllowProfileCreation=false.
  3. PutProfileObject of an object carrying BOTH keys -> 200, profile created and the object attached.
  4. PutProfileObject of an object carrying 'owner' but NOT 'ticket' -> 400 BadRequestException, Message 'The UNIQUE key or PROFILE key does not exist in the profile object' (verified; the emulator matches here).
  5. PutProfileObject of an object of the AllowProfileCreation=false type that matches no profile -> accepted, then dead-lettered: that object, and ONLY that object, appears on the dead-letter queue.

Actual (emulator): step 5's unmatched object is dead-lettered as expected, AND the object refused in step 4 is dead-lettered as well — one extra message whose body is the refused payload and whose MessageAttributes are DomainName=<domain>, ObjectTypeName=<the UNIQUE-keyed type>, Message='The UNIQUE key or PROFILE key does not exist in the profile object'. The 400 and its message are correct; the defect is the additional dead-letter publication for a request that never entered ingestion.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered failing with '1 dead-letter message(s) besides the unmatched object'.
2. By hand: CreateQueue <dlq>; GetQueueAttributes for its QueueArn; SetQueueAttributes with a Policy allowing Service principal profile.amazonaws.com the action sqs:SendMessage on that arn with Condition StringEquals aws:SourceAccount = <account>.
3. CreateDomain(DomainName=<domain>, DefaultExpirationDays=2, DeadLetterQueueUrl=<dlq url>). ReceiveMessage until the domain's one empty '{}' test message arrives and delete it, so the queue starts empty.
4. PutProfileObjectType(DomainName=<domain>, ObjectTypeName=ServiceTicket, AllowProfileCreation=true, Fields={owner->_profile.AccountNumber, ticket->_profile.Attributes.ticket}, Keys={_account:[{StandardIdentifiers:[PROFILE], FieldNames:[owner]}], ticketKey:[{StandardIdentifiers:[UNIQUE], FieldNames:[ticket]}]}). Repeat with ObjectTypeName=TicketNoteOnly and AllowProfileCreation=false.
5. PutProfileObject(DomainName=<domain>, ObjectTypeName=ServiceTicket, Object={"owner":"<acct-ok>","ticket":"<T-1>","summary":"..."}) -> expect 200 (positive control).
6. PutProfileObject(DomainName=<domain>, ObjectTypeName=ServiceTicket, Object={"owner":"<acct-nokey>","summary":"..."}) with NO 'ticket' member -> expect 400 BadRequestException, Message 'The UNIQUE key or PROFILE key does not exist in the profile object'.
7. Barrier so the queue is known to be reachable: PutProfileObject(DomainName=<domain>, ObjectTypeName=TicketNoteOnly, Object={"owner":"<acct-stray>","ticket":"<T-2>","summary":"..."}) and ReceiveMessage(<dlq>, MessageAttributeNames=[All]) until that object's body appears.
8. Keep draining the dead-letter queue for at least three times the latency measured in step 7.
   Expected: the ONLY message is the step-7 unmatched object.
   Actual: a second message whose body is the step-6 refused payload and whose MessageAttributes are DomainName/ObjectTypeName/Message='The UNIQUE key or PROFILE key does not exist in the profile object'.
9. Re-replay customer-profiles__sqs.put-object-missing-unique-key-rejected-and-not-dead-lettered to confirm the fix.
