Issue-Source: trace-sweep-divergence
Issue-Trace: hosted-zone-limit-type-outside-enum-refused
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: hosted-zone-limit-type-outside-enum-refused record-change-list-submitted-time-pattern-bounds route53-create-health-check-alarm-and-calculated-child-references-rejected route53-create-health-check-caller-reference-length-edge route53-create-health-check-fields-foreign-to-type-rejected route53-create-health-check-string-match-empty-search-string-accepted route53-hosted-zone-tier-change-refusals-and-dry-run route53-record-protection-list-malformed-start-and-page-token-refused route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZoneLimit|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListResourceRecordSetChanges|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateHealthCheck|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|UpdateHostedZoneTier|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ChangeResourceRecordSets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 refusal messages are emulator-authored and diverge from AWS wording on six operations

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZoneLimit

## Description
Six net-new causes in service route53: the refusal is raised with the right status and the right error code, but the Message is emulator-authored rather than AWS's sentence for that error class. A message is part of the refusal contract, so each is a defect on its own. Each cause is numbered with its own fixture/step; all six must be closed before submitting.

Cause 1 of 6: GetHostedZoneLimit's HostedZoneNotPrivate message.
AWS: Smithy: GetHostedZoneLimit GET /2013-04-01/hostedzonelimit/{HostedZoneId}/{Type}, errors {HostedZoneNotPrivate 400, InvalidInput 400, NoSuchHostedZone 404}. Asking for a private-zone-only limit on a public zone is refused 400 with Message '<hosted zone id> is not a private hosted zone' — the fixed text is ' is not a private hosted zone' and the only variable part is the zone id from the request path.
Emulator: same status/code, Message 'The specified hosted zone is a public hosted zone, not a private hosted zone: <zone id>' — different fixed text with the id moved to the end.
Why: clients and test suites match this sentence to distinguish 'wrong zone kind' from the other 400s; a different sentence is a different contract.
Fix: the GetHostedZoneLimit handler's HostedZoneNotPrivate refusal construction.
Traces: hosted-zone-limit-type-outside-enum-refused#task#5.

Cause 2 of 6: the SubmittedAfter/SubmittedBefore pattern quoted in the refusal is not the modelled pattern — the anchors are stripped.
AWS: Smithy: ListResourceRecordSetChanges SubmittedAfter/SubmittedBefore -> ChangeHistoryTimeBound @length 0..35 @pattern ^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,9})?(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$. The recorded 400 InvalidInput message quotes that pattern verbatim, anchors included: "1 validation error detected: Value '<value>' at 'submittedAfter' failed to satisfy constraint: Member must satisfy regular expression pattern: ^...$".
Emulator: the same sentence but with the leading ^ and trailing $ removed from the quoted pattern.
Why: the quoted pattern is what a caller copies to pre-validate its own input; an unanchored copy matches substrings and accepts values the service refuses, so client-side validation silently diverges from the service.
Fix: the validation-message renderer's pattern interpolation — it must quote the model's @pattern string as-is.
Traces: record-change-list-submitted-time-pattern-bounds#task#2 (cluster also covers that fixture's task#4).

Cause 3 of 6: CreateHealthCheck's missing-alarm-identifier refusal.
AWS: Smithy: CreateHealthCheck POST /2013-04-01/healthcheck code 201, errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400}. A CLOUDWATCH_METRIC health check submitted without HealthCheckConfig.AlarmIdentifier is refused 400 InvalidInput with the fixed sentence 'Alarm identifier must not be null.' — no request values are interpolated.
Emulator: 400 InvalidInput 'Invalid request: a CLOUDWATCH_METRIC health check must specify HealthCheckConfig.AlarmIdentifier'.
Why: a message-matching client sees an unknown refusal, and the emulator's 'Invalid request: ...' prefix is not a Route 53 refusal form.
Fix: the CreateHealthCheck handler's type-specific validation refusal construction.
Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#3 (cluster also covers route53-create-health-check-caller-reference-length-edge#task#1, route53-create-health-check-fields-foreign-to-type-rejected#task#11, route53-create-health-check-string-match-empty-search-string-accepted#task#4).

Cause 4 of 6: the HostedZoneTier enum refusal lists the members in the wrong order.
AWS: Smithy: UpdateHostedZoneTier POST /2013-04-01/hostedzone/{HostedZoneId}/tier, HostedZoneTier @required enum, errors {InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}. An off-enum tier is refused 400 InvalidInput "1 validation error detected: Value '<value>' at 'hostedZoneTier' failed to satisfy constraint: Member must satisfy enum value set: [ADVANCED, STANDARD]" — the set is rendered in that fixed order.
Emulator: the same sentence with '[STANDARD, ADVANCED]'.
Why: the enumerated set is fixed text in the refusal; a client comparing the message (or a golden-file test) fails on the ordering, and there is no request value here to justify a different order.
Fix: the enum-validation message renderer's ordering of the enum's members for HostedZoneTier.
Traces: route53-hosted-zone-tier-change-refusals-and-dry-run#task#3.

Cause 5 of 6: the StartRecordType-without-StartRecordName refusal.
AWS: Smithy: ListResourceRecordSetProtections GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection with StartRecordName (query 'name') and StartRecordType (query 'type'), errors {InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. Supplying type without name is refused 400 InvalidInput with the fixed sentence 'StartRecordType requires StartRecordName.'
Emulator: 400 InvalidInput 'Invalid request: StartRecordType can only be specified with StartRecordName'.
Why: same contract break — the sentence clients match on is absent and the emulator's 'Invalid request:' form is not Route 53's.
Fix: the ListResourceRecordSetProtections query-parameter validation refusal construction (the same rule exists on ListResourceRecordSets and must read identically).
Traces: route53-record-protection-list-malformed-start-and-page-token-refused#task#3 (cluster also covers that fixture's task#4 and task#5).

Cause 6 of 6: the protected-record-set InvalidChangeBatch message drops the protection comment and the remediation clause.
AWS: with a protection on a name and type, a ChangeResourceRecordSets change to that set is refused 400 InvalidChangeBatch with '[RRSet with DNS name <name>, type <type> is protected and cannot be changed. Protection comment: "<comment>". Call DeleteResourceRecordSetProtections for this record set before changing it.]' — fixed text apart from <name>, <type> (from the request) and <comment> (from the stored protection).
Emulator: '[RRSet with DNS name <name> and type <type> is protected (<comment>)]' — 'and type' instead of ', type', no 'cannot be changed' clause, the comment reduced to a parenthetical and no remediation sentence naming DeleteResourceRecordSetProtections.
Why: the remediation clause names the call that lifts the protection and the comment explains why the set is pinned; an operator reading the emulator's refusal learns neither. Open issue 20261216T221208Z-route53-10-net-new-causes-record-set-protection.md reports this wording from the behavioral suite but carries no wire replay key for this step, so this fixture step is net-new and unowned.
Fix: the ChangeResourceRecordSets protection gate's refusal construction.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#5.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters). In every cause below the HTTP status and the Error.Code matched; only Error.Message diverged.

Cause 1 — hosted-zone-limit-type-outside-enum-refused#task#5, GetHostedZoneLimit, 400/400: expected 'ZS3X7F9VCSRIRX4 is not a private hosted zone', got 'The specified hosted zone is a public hosted zone, not a private hosted zone: ZS3X7F9VCSRIRX4'.
Cause 2 — record-change-list-submitted-time-pattern-bounds#task#2, ListResourceRecordSetChanges, 400/400: expected "... Member must satisfy regular expression pattern: ^[0-9]{4}-(0[1-9]|1[0-2])-...(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$", got the same sentence without the ^ and $ anchors (affected_count 2).
Cause 3 — route53-create-health-check-alarm-and-calculated-child-references-rejected#task#3, CreateHealthCheck, 400/400: expected 'Alarm identifier must not be null.', got 'Invalid request: a CLOUDWATCH_METRIC health check must specify HealthCheckConfig.AlarmIdentifier' (affected_count 4).
Cause 4 — route53-hosted-zone-tier-change-refusals-and-dry-run#task#3, UpdateHostedZoneTier, 400/400: expected "... enum value set: [ADVANCED, STANDARD]", got "... enum value set: [STANDARD, ADVANCED]".
Cause 5 — route53-record-protection-list-malformed-start-and-page-token-refused#task#3, ListResourceRecordSetProtections, 400/400: expected 'StartRecordType requires StartRecordName.', got 'Invalid request: StartRecordType can only be specified with StartRecordName' (affected_count 3).
Cause 6 — route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#5, ChangeResourceRecordSets, 400/400: expected '[RRSet with DNS name www.<apex>., type A is protected and cannot be changed. Protection comment: "Serves the storefront; ask the DNS owners before editing.". Call DeleteResourceRecordSetProtections for this record set before changing it.]', got '[RRSet with DNS name www.<apex>. and type A is protected (Serves the storefront; ask the DNS owners before editing.)]'.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): GetHostedZoneLimit errors {HostedZoneNotPrivate 400, InvalidInput 400, NoSuchHostedZone 404}; ListResourceRecordSetChanges SubmittedAfter/SubmittedBefore @pattern anchored with ^...$; CreateHealthCheck errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400}; UpdateHostedZoneTier HostedZoneTier @required enum; ListResourceRecordSetProtections StartRecordName (httpQuery name) / StartRecordType (httpQuery type).

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture hosted-zone-limit-type-outside-enum-refused, step task#5 — GetHostedZoneLimit for a private-only limit type on a PUBLIC zone; compare the message with '<zone id> is not a private hosted zone'.
4. Cause 2: fixture record-change-list-submitted-time-pattern-bounds, step task#2 — ListResourceRecordSetChanges?submittedafter=2099-01-01T00:00:00; the quoted pattern must be the model's anchored pattern.
5. Cause 3: fixture route53-create-health-check-alarm-and-calculated-child-references-rejected, step task#3 — CreateHealthCheck Type=CLOUDWATCH_METRIC with no AlarmIdentifier; expect 'Alarm identifier must not be null.'.
6. Cause 4: fixture route53-hosted-zone-tier-change-refusals-and-dry-run, step task#3 — UpdateHostedZoneTier HostedZoneTier=PREMIUM; expect the enum set rendered '[ADVANCED, STANDARD]'.
7. Cause 5: fixture route53-record-protection-list-malformed-start-and-page-token-refused, step task#3 — ListResourceRecordSetProtections?type=A with no name; expect 'StartRecordType requires StartRecordName.'.
8. Cause 6: fixture route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion, step task#5 — protect a name/type with a Comment, then change that set; compare the InvalidChangeBatch message with AWS's protected-set sentence.
