Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-set-protection-create-batch-refusals-are-atomic
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-set-protection-create-batch-refusals-are-atomic
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Errors.ProtectionError
Issue-Key: route53|CreateResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 record-set-protection batch refusals omit the per-entry Errors list and reword the message

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResourceRecordSetProtections

## Description
Two net-new causes in service route53 on the CreateResourceRecordSetProtections batch-refusal envelope. The statuses and error codes are correct; the Message and the per-entry error list are not. Open issue 20261216T221208Z-route53-10-net-new-causes-record-set-protection.md reports this envelope from the BEHAVIORAL suite, but it carries no wire replay key for either of these fixture steps, so both are net-new here and must be re-replayed against this corpus. Each cause is numbered with its own fixture/step; both must be closed before submitting.

Cause 1 of 2: the ProtectionAlreadyExists (409) refusal carries emulator-authored text and no Errors list.
AWS: Smithy: CreateResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400, ProtectionAlreadyExists 409}. When every entry in the batch already has a protection the call is refused 409 with Message '<n> of the requested RRSet protection changes failed' — the count is the only variable part — and the body carries Errors with one ProtectionError per failed entry: {RecordName, RecordType (from the request), Code 'ProtectionAlreadyExists', Message 'A protection already exists for this record' (fixed text)}.
Emulator: 409 with Message 'A protection already exists for every name and type in the request.' and no Errors/ProtectionError element at all.
Why: the per-entry list is the only way a client learns WHICH entries failed and with which code, so retry-the-failures logic cannot be written; and neither message can be matched.
Fix: the CreateResourceRecordSetProtections batch-refusal serializer and its message templates (shared with DeleteResourceRecordSetProtections).
Traces: route53-record-set-protection-create-batch-refusals-are-atomic#task#4.

Cause 2 of 2: the mixed-batch InvalidResourceRecordSetProtectionBatch (400) refusal, same two defects.
AWS: a batch where some entries would succeed and at least one fails is refused whole with 400 InvalidResourceRecordSetProtectionBatch, Message '<n> of the requested RRSet protection changes failed', and the same top-level Errors list naming each failed entry; none of the batch's entries apply.
Emulator: 400 with Message "<n> of the <m> entries in the request couldn't be processed, so no protections were created." and again no Errors/ProtectionError element.
Why: as cause 1 — a client cannot tell which of its entries failed, so it must re-derive the failures by listing the zone's protections.
Fix: as cause 1.
Traces: route53-record-set-protection-create-batch-refusals-are-atomic#task#5 (cluster also covers that fixture's task#6).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters). Both clusters matched on status and on Error.Code.

Cause 1 — route53-record-set-protection-create-batch-refusals-are-atomic#task#4, CreateResourceRecordSetProtections, 409/409: $.ErrorResponse.Error.Message expected '1 of the requested RRSet protection changes failed', got 'A protection already exists for every name and type in the request.'; $.ErrorResponse.Error.Errors.ProtectionError expected {'RecordName': 'held.<apex>.', 'RecordType': 'TXT', 'Code': 'ProtectionAlreadyExists', 'Message': 'A protection already exists for this record'}, got None.
Cause 2 — route53-record-set-protection-create-batch-refusals-are-atomic#task#5, CreateResourceRecordSetProtections, 400/400: Message expected '1 of the requested RRSet protection changes failed', got "1 of the 2 entries in the request couldn't be processed, so no protections were created."; Error.Errors.ProtectionError expected the same entry, got None (affected_count 2, also task#6).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, Protections @required @length min 1, errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400, ProtectionAlreadyExists 409}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-record-set-protection-create-batch-refusals-are-atomic, step task#4 — protect a (name, TXT) set, then CreateResourceRecordSetProtections for exactly that entry again; expect 409 with Message '1 of the requested RRSet protection changes failed' and an Errors/ProtectionError entry coded ProtectionAlreadyExists with the fixed per-entry message.
4. Cause 2: the same fixture's task#5 — submit a two-entry batch where one entry is already protected; expect 400 InvalidResourceRecordSetProtectionBatch with the same message template and the per-entry Errors list, and no protection created.
