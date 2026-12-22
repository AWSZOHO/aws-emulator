Issue-Source: trace-sweep-divergence
Issue-Trace: kdav2-enhanced-snapshot-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kdav2-enhanced-snapshot-refusals kinesisanalyticsv2-enhanced-snapshot-envelopes kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals kinesisanalyticsv2-enhanced-snapshot-name-rules kinesisanalyticsv2-list-snapshots-one-filter-per-request
Issue-Shape-Id: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Key: kinesisanalyticsv2|DescribeSnapshot|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|DeleteSnapshot|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|CreateSnapshot|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|DescribeSnapshotOperation|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|ListSnapshotOperations|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|ImportSnapshot|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|ListSnapshots|4xx->4xx|$.Message
Issue-Key: kinesisanalyticsv2|CreateSnapshot|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# Snapshot and application error messages diverge from AWS wording

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSnapshot

## Description
Eight distinct Kinesis Analytics V2 enhanced-snapshot refusals return the correct HTTP status and the correct error code but an error MESSAGE whose fixed text is not the text AWS uses for that error class. The emulator appears to synthesise one house style of not-found / one-filter / reserved-name message instead of reproducing the per-operation AWS templates, so every one of these messages differs from AWS in its fixed words even when the variable parts (snapshot name, application name, account id, filter member names) are filled in correctly. Each cause below is a separate message template that must be corrected; all eight must be closed before this issue is submitted.

Cause 1 of 8 - DescribeSnapshot, snapshot not found.
AWS: Smithy: DescribeSnapshot errors include ResourceNotFoundException (client, httpError 400, defaulted); input SnapshotName @length 1..100, @pattern ^[a-zA-Z0-9_.-]+$. Recorded behavior: HTTP 400, __type ResourceNotFoundException, Message "Snapshot '<SnapshotName>' does not exist for account '<accountId>'". Fixed text: "Snapshot '", "' does not exist for account '", "'" - note the preposition "for" and NO trailing period. Variable parts: the SnapshotName taken from the request and the caller's account id.
Emulator: HTTP 400 and __type ResourceNotFoundException are correct, but Message reads "Snapshot '<name>' does not exist under account '<acct>'." - "under" instead of "for", plus a trailing period AWS does not emit.
Why: a client that matches on the not-found message text (or asserts on it in a test) does not recognise the emulator's refusal as the same condition AWS reports.
Fix: the DescribeSnapshot handler's not-found error construction (the shared snapshot-lookup error message helper), not the status or the error code.
Traces: kdav2-enhanced-snapshot-refusals#task#5 (representative), plus kinesisanalyticsv2-enhanced-snapshot-envelopes#task#7, kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#7, kinesisanalyticsv2-enhanced-snapshot-name-rules#task#6.

Cause 2 of 8 - DeleteSnapshot, snapshot not found.
AWS: Smithy: DeleteSnapshot errors include ResourceNotFoundException (client, 400, defaulted); inputs SnapshotName (required) and SnapshotCreationTimestamp (required). Recorded behavior: HTTP 400, ResourceNotFoundException, Message "Snapshot '<SnapshotName>' does not exist for account '<accountId>'" - same template as Cause 1, same fixed text, same two variables.
Emulator: status and code correct; Message is "Snapshot '<name>' does not exist under account '<acct>'." ("under" for "for", extra trailing period).
Why: delete-if-exists flows that key off the message text mis-classify the refusal.
Fix: the DeleteSnapshot handler's not-found error construction.
Traces: kdav2-enhanced-snapshot-refusals#task#6.

Cause 3 of 8 - CreateSnapshot, source application not found.
AWS: Smithy: CreateSnapshot takes required ApplicationName (@length 1..128, @pattern ^[a-zA-Z0-9_.-]+$) and is bound to ResourceNotFoundException (client, 400, defaulted). Recorded behavior: HTTP 400, Message "Application <ApplicationName> does not exist under accountId <accountId>". Fixed text: "Application ", " does not exist under accountId " - the application name is NOT quoted, the word is "accountId" (not "account"), the account id is NOT quoted, and there is no trailing period. Variables: the ApplicationName from the request and the caller's account id.
Emulator: HTTP 400 is correct, but Message is "Application '<name>' does not exist under account '<accountId>'." - it quotes both values, says "account" instead of "accountId", and appends a period.
Why: the application-not-found message for KDA is a different template from the snapshot-not-found one; collapsing both into one quoted form means no client can distinguish or match either.
Fix: the CreateSnapshot handler's application-lookup error construction, which must not reuse the snapshot not-found template.
Traces: kdav2-enhanced-snapshot-refusals#task#7, plus kinesisanalyticsv2-enhanced-snapshot-name-rules#task#2.

Cause 4 of 8 - DescribeSnapshotOperation, snapshot not found.
AWS: Smithy: DescribeSnapshotOperation takes required SnapshotName and SnapshotOperationId and is bound to ResourceNotFoundException (client, 400, defaulted). Recorded behavior: HTTP 400, Message "Snapshot '<SnapshotName>' does not exist." Fixed text: "Snapshot '", "' does not exist." - this template carries a trailing period and NO account clause at all. Variable part: the SnapshotName from the request.
Emulator: HTTP 400 correct; Message is "Snapshot '<name>' does not exist under account '<acct>'." - it appends an account clause this operation's message does not have.
Why: the snapshot-operation surface reports a shorter message than the snapshot surface; clients asserting the documented text see an unexpected account fragment.
Fix: the DescribeSnapshotOperation handler's not-found error construction.
Traces: kinesisanalyticsv2-enhanced-snapshot-envelopes#task#2.

Cause 5 of 8 - ListSnapshotOperations, more than one filter supplied.
AWS: Smithy: ListSnapshotOperations accepts the optional filters SnapshotOperation and SnapshotOperationStatus and is bound to InvalidArgumentException (client, 400, defaulted). Recorded behavior: HTTP 400, Message "Only one filter (SnapshotOperation or SnapshotOperationStatus) may be specified at a time" - entirely fixed text, no request values interpolated, no trailing period.
Emulator: HTTP 400 correct; Message is "You can specify only one of the following filters in a request: SnapshotOperation, SnapshotOperationStatus." - a different sentence entirely.
Why: callers that detect the mutually-exclusive-filter condition by message do not match.
Fix: the ListSnapshotOperations handler's filter-exclusivity validation message.
Traces: kinesisanalyticsv2-enhanced-snapshot-envelopes#task#3.

Cause 6 of 8 - ListSnapshots, more than one filter supplied.
AWS: Smithy: ListSnapshots accepts the optional filters SourceApplicationName, SnapshotInitiator, SnapshotInitiatorOperation and SnapshotStatus, and is bound to InvalidArgumentException (client, 400, defaulted). Recorded behavior: HTTP 400, Message "ListSnapshots accepts one filter per request, but this request specified <filterA> and <filterB>. Specify only one of SourceApplicationName, SnapshotStatus, SnapshotInitiator, or SnapshotInitiatorOperation." Fixed text: "ListSnapshots accepts one filter per request, but this request specified ", ". Specify only one of SourceApplicationName, SnapshotStatus, SnapshotInitiator, or SnapshotInitiatorOperation." - the trailing enumeration is in that fixed order. Variable part: the member names of the filters ACTUALLY present on the request, named back to the caller.
Emulator: HTTP 400 correct; Message is "You can specify only one of the following filters in a request: SourceApplicationName, SnapshotInitiator, SnapshotInitiatorOperation, SnapshotStatus." - it neither names the offending filters from the request nor uses AWS's sentence or member ordering.
Why: the AWS message tells the caller WHICH two filters collided, which is the actionable part; the emulator's generic sentence drops it, so a caller cannot tell which of four filters to remove.
Fix: the ListSnapshots handler's filter-exclusivity validation - it must echo the request's offending filter member names.
Traces: kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#1, plus kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#2 and kinesisanalyticsv2-list-snapshots-one-filter-per-request#task#2, #task#3, #task#4.

Cause 7 of 8 - ImportSnapshot, reserved SYSTEMSNAPSHOT name prefix.
AWS: Smithy: ImportSnapshot takes required SnapshotName (@length 1..100, @pattern ^[a-zA-Z0-9_.-]+$) and is bound to InvalidArgumentException (client, 400, defaulted); the reserved-prefix rule itself is recorded behavior only. Recorded behavior: HTTP 400, Message "SYSTEMSNAPSHOT prefix is not allowed to be used as snapshot name for ImportSnapshot operation. please retry with a different name." - wholly fixed text (including the lower-case "please"), with the operation name ImportSnapshot as the only operation-specific token; the rejected name is NOT echoed.
Emulator: HTTP 400 correct; Message is "The snapshot name '<name>' is not valid. Names that begin with SYSTEMSNAPSHOT are reserved." - a rewritten sentence that also interpolates the name AWS leaves out.
Why: a client validating the reserved-prefix refusal sees neither AWS's text nor its shape.
Fix: the ImportSnapshot handler's snapshot-name validation message.
Traces: kinesisanalyticsv2-enhanced-snapshot-envelopes#task#6.

Cause 8 of 8 - CreateSnapshot, empty Tags list, framework validation message.
AWS: Smithy: CreateSnapshot input member Tags targets Tags with @length min 1, max 200, so an empty list is a constraint violation reported by the standard AWS validation envelope. Recorded behavior: HTTP 400 with the lower-case $.message key and Message "1 validation error detected: Value '[]' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: "<n> validation error(s) detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to ", "<min>". Variable parts: the error count, the rendered offending VALUE ('[]' here), the lower-camel member path ('tags') and the constraint's minimum from the model.
Emulator: HTTP 400 and the $.message envelope are correct, but the message omits the rendered value clause entirely: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1" - "Value at" instead of "Value '<rendered value>' at".
Why: AWS's constraint-violation message always renders the rejected value; SDK/tooling that parses this envelope to extract the offending value finds nothing where a value is expected.
Fix: the shared constraint-validation message formatter (the @length renderer for list members), which must include the rendered value between "Value" and "at".
Traces: kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#5.

Note: the open issue "Kinesis Analytics V2 is entirely unreachable: router refuses every request with AmbiguousService" does NOT cover these - the replay shows the service answering these operations with real status codes and error codes, only the message text diverges.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 8 divergence clusters (16 affected steps), all status/code-correct and message-wrong:

1) DescribeSnapshot, kdav2-enhanced-snapshot-refusals#task#5, 400 vs 400:
   expected $.Message = "Snapshot 'sim2real-probe-esnap-f4241872' does not exist for account '000000000000'"
   actual   $.Message = "Snapshot 'sim2real-probe-esnap-f4241872' does not exist under account '000000000000'."
2) DeleteSnapshot, kdav2-enhanced-snapshot-refusals#task#6, 400 vs 400: same expected/actual pair as (1).
3) CreateSnapshot, kdav2-enhanced-snapshot-refusals#task#7, 400 vs 400:
   expected $.Message = "Application sim2real-probe-esnap-none-131bb1c1 does not exist under accountId 000000000000"
   actual   $.Message = "Application 'sim2real-probe-esnap-none-131bb1c1' does not exist under account '000000000000'."
4) DescribeSnapshotOperation, kinesisanalyticsv2-enhanced-snapshot-envelopes#task#2, 400 vs 400:
   expected $.Message = "Snapshot 'sim2real-probe-kdasnap-b81e0c90' does not exist."
   actual   $.Message = "Snapshot 'sim2real-probe-kdasnap-b81e0c90' does not exist under account '000000000000'."
5) ListSnapshotOperations, kinesisanalyticsv2-enhanced-snapshot-envelopes#task#3, 400 vs 400:
   expected $.Message = "Only one filter (SnapshotOperation or SnapshotOperationStatus) may be specified at a time"
   actual   $.Message = "You can specify only one of the following filters in a request: SnapshotOperation, SnapshotOperationStatus."
6) ListSnapshots, kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#1, 400 vs 400:
   expected $.Message = "ListSnapshots accepts one filter per request, but this request specified SourceApplicationName and SnapshotStatus. Specify only one of SourceApplicationName, SnapshotStatus, SnapshotInitiator, or SnapshotInitiatorOperation."
   actual   $.Message = "You can specify only one of the following filters in a request: SourceApplicationName, SnapshotInitiator, SnapshotInitiatorOperation, SnapshotStatus."
7) ImportSnapshot, kinesisanalyticsv2-enhanced-snapshot-envelopes#task#6, 400 vs 400:
   expected $.Message = "SYSTEMSNAPSHOT prefix is not allowed to be used as snapshot name for ImportSnapshot operation. please retry with a different name."
   actual   $.Message = "The snapshot name 'SYSTEMSNAPSHOT-sim2real-probe-0df34c13' is not valid. Names that begin with SYSTEMSNAPSHOT are reserved."
8) CreateSnapshot, kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#5, 400 vs 400:
   expected $.message = "1 validation error detected: Value '[]' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual   $.message = "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1"

The quoted names, account ids and generated snapshot/application names above are this recording's values filling the templates; the requirement is the fixed text plus the stated variable slots.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: DescribeSnapshot with a SnapshotName that does not exist (kdav2-enhanced-snapshot-refusals#task#5) - compare $.Message.
3. Cause 2: DeleteSnapshot with a non-existent SnapshotName plus any SnapshotCreationTimestamp (kdav2-enhanced-snapshot-refusals#task#6).
4. Cause 3: CreateSnapshot naming an ApplicationName that does not exist (kdav2-enhanced-snapshot-refusals#task#7).
5. Cause 4: DescribeSnapshotOperation with a non-existent SnapshotName and any SnapshotOperationId (kinesisanalyticsv2-enhanced-snapshot-envelopes#task#2).
6. Cause 5: ListSnapshotOperations with BOTH SnapshotOperation and SnapshotOperationStatus set (kinesisanalyticsv2-enhanced-snapshot-envelopes#task#3).
7. Cause 6: ListSnapshots with two filters set, e.g. SourceApplicationName and SnapshotStatus (kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#1).
8. Cause 7: ImportSnapshot with a SnapshotName beginning with SYSTEMSNAPSHOT (kinesisanalyticsv2-enhanced-snapshot-envelopes#task#6).
9. Cause 8: CreateSnapshot with Tags set to an empty list (kinesisanalyticsv2-enhanced-snapshot-list-and-tag-refusals#task#5).
Each returns the expected status and error code but a message whose fixed text differs from AWS's.
