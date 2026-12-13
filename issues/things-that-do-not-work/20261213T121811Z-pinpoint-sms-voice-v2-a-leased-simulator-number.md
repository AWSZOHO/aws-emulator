Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pinpoint-sms-voice-v2.describe-keywords-pages-concatenate-to-unpaged-list
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2.describe-keywords-pages-concatenate-to-unpaged-list|_poll#7|AssertionError|raise AssertionError(f"{what} did not settle in {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Trace-Services: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Commit: 4b01958e919a3a02363b7ab01d571cda5d82d8a9

# pinpoint-sms-voice-v2: a leased SIMULATOR number (and a pool built on it) is held in PENDING/CREATING for an emulator-invented 3 s span, so the first read after the create never sees ACTIVE

> _Note: this issue was identified against the code base at commit `4b01958e919a3a02363b7ab01d571cda5d82d8a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePhoneNumbers

## Description
This issue carries ONE cause.

=== Cause 1 of 1: the status a read-after-create reports for a SIMULATOR number (and for a pool created around it) is still the provisioning status ===

AWS: Smithy pinpointsmsvoicev2 — RequestPhoneNumberResult$Status and PhoneNumberInformation$Status (read by DescribePhoneNumbers) both target NumberStatus, values PENDING | ACTIVE | ASSOCIATING | DISASSOCIATING | DELETED; PoolInformation$Status targets PoolStatus, values CREATING | ACTIVE | DELETING. The model says nothing about how long a transition takes, so for the timing this is recorded behavior only: the behavioral check requests a number with IsoCountryCode=US, MessageType=TRANSACTIONAL, NumberCapabilities=[SMS], NumberType=SIMULATOR, then polls DescribePhoneNumbers(PhoneNumberIds=[<id>]) for Status=='ACTIVE' with a budget of min(300, ctx.time_left()-120) seconds. In this harness that budget is non-positive, so the poll performs exactly ONE DescribePhoneNumbers immediately after RequestPhoneNumber and AWS satisfies it on that single read — i.e. against AWS a SIMULATOR lease reads ACTIVE on the first read following the request (a simulator number needs no carrier provisioning). The same check then polls DescribePools for Status=='ACTIVE' with the same single-read budget, so against AWS a pool created around that number also reads ACTIVE on its first read.

Emulator: the first DescribePhoneNumbers after RequestPhoneNumber answers 200 with Status 'PENDING'. The record is minted PENDING and only materialises ACTIVE once NUMBER_PROVISIONING_SPAN (3 s, src/state/phone_numbers.rs) has elapsed, so a single-read poll never observes ACTIVE and the check fails with: AssertionError: simulator number activation did not settle in -60s; last read 'PENDING'. The pool resource behaves the same way: CreatePool answers CREATING and the record only reads ACTIVE POOL_CREATION_SPAN (3 s, src/state/pools.rs) later, so a fix that only touches the number leaves this check failing at its next poll (pool activation) for the identical reason — both are the one defect: an emulator-chosen provisioning span is interposed where AWS's first read-after-create already reports the terminal status for these resource kinds.

Why: a client that leases a simulator number and reads it back in the same breath — the normal shape of "request, wait until usable, then use" — sees it as not yet usable; code that reads once, or whose remaining wait budget is shorter than the emulator's invented span, concludes provisioning failed and aborts. Here the delay also blocks the whole downstream flow the check exists to verify (CreatePool around the number, PutKeyword, then DescribeKeywords paging), so the emulator's DescribeKeywords pagination behavior is never exercised at all.

Hypothesis (neither the model nor the recording states the mechanism): AWS provisions a SIMULATOR number, and a pool created around one, fast enough that the describe immediately following the create already reports ACTIVE; only the RequestPhoneNumber/CreatePool response itself carries the non-terminal status (that part is recorded and correct here — see the resolved issue 20261210T172413Z-pinpoint-sms-voice-v2-phone-number-lifecycle-is.md, Cause 1, whose wire recording shows RequestPhoneNumber$Status 'PENDING'). This issue is NOT a reopen of that one: the request response status is right, the status a subsequent read reports is wrong.

Fix: the phone-number and pool lifecycle in this service's state — the provisioning span and the settle path that materialises it (NUMBER_PROVISIONING_SPAN / settle_phone_number_provisioning in the crate's src/state/phone_numbers.rs, and POOL_CREATION_SPAN / settle_pool_creations in src/state/pools.rs) — so that a SIMULATOR lease, and a pool created around one, report their terminal status on the FIRST read after the create instead of after an emulator-chosen delay, while the create responses keep the recorded PENDING/CREATING status.

Traces: pinpoint-sms-voice-v2.describe-keywords-pages-concatenate-to-unpaged-list.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), 23/34 passed; service pinpoint-sms-voice-v2 19/26.

[mismatch] pinpoint-sms-voice-v2.describe-keywords-pages-concatenate-to-unpaged-list:
  File "check_pinpoint_sms_voice_v2_describe_keywords_pages_concatenate_to_unpaged_list.py", line 110, in run
    _poll(lambda: _phone_status(sms, phone_id), lambda s: s == "ACTIVE", ...)
  AssertionError: simulator number activation did not settle in -60s; last read 'PENDING'

Expected: DescribePhoneNumbers(PhoneNumberIds=[<phoneNumberId>]) issued immediately after RequestPhoneNumber(NumberType='SIMULATOR', IsoCountryCode='US', MessageType='TRANSACTIONAL', NumberCapabilities=['SMS'], DeletionProtectionEnabled=False) -> 200 with PhoneNumbers[0].Status == 'ACTIVE'.
Actual: 200 with PhoneNumbers[0].Status == 'PENDING'; ACTIVE is only reported 3 s after the request.

Supporting source state in this checkout:
- services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/state/phone_numbers.rs:41 — `pub const NUMBER_PROVISIONING_SPAN: Duration = Duration::from_secs(3);`, with lease_phone_number minting `status: NUMBER_PENDING` (line 244) and settle_phone_number_provisioning (line 276) flipping to ACTIVE only once `created_timestamp + NUMBER_PROVISIONING_SPAN` is due.
- services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/state/pools.rs:43 — `pub const POOL_CREATION_SPAN: Duration = Duration::from_secs(3);` with POOL_CREATING until `active_at`, the same shape on the pool the check polls next.
- services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/src/ops/request_phone_number.rs:270-273 — the handler settles due transitions then answers the stored (PENDING) record.

Model evidence (services/service-com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2/smithy-model/com-amazonaws-pinpointsmsvoicev2-pinpointsmsvoicev2.json): NumberStatus = [PENDING, ACTIVE, ASSOCIATING, DISASSOCIATING, DELETED]; RequestPhoneNumber accepts RequestableNumberType = [LONG_CODE, TOLL_FREE, TEN_DLC, SIMULATOR]; DescribePhoneNumbers returns PhoneNumberInformationList and models ResourceNotFoundException/ValidationException only — nothing in the model licenses a provisioning delay before a read reports ACTIVE.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and watch check pinpoint-sms-voice-v2.describe-keywords-pages-concatenate-to-unpaged-list.
3. Or by hand against the emulator: RequestPhoneNumber(IsoCountryCode='US', MessageType='TRANSACTIONAL', NumberCapabilities=['SMS'], NumberType='SIMULATOR', DeletionProtectionEnabled=False) and note the returned PhoneNumberId.
4. Immediately (with no sleep) call DescribePhoneNumbers(PhoneNumberIds=[<PhoneNumberId>]) once: the emulator reports PhoneNumbers[0].Status 'PENDING' where AWS reports 'ACTIVE'. Repeat after 3 s and it reports 'ACTIVE', confirming the emulator-interposed span.
5. Same for the pool: CreatePool(OriginationIdentity=<PhoneNumberId>, IsoCountryCode='US', MessageType='TRANSACTIONAL') then one immediate DescribePools(PoolIds=[<PoolId>]) -> Status 'CREATING' instead of 'ACTIVE'.
6. Both single-read polls must report ACTIVE before the check can proceed to the DescribeKeywords paging assertions it exists to verify.
