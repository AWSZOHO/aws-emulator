Issue-Source: trace-sweep-divergence
Issue-Trace: iot-topic-rule-destination-http-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-topic-rule-destination-http-lifecycle iot-vpce-traj-policy-document-refusals
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason
Issue-Key: iot|CreatePolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: b180c1f9cd69cc2e35927a398a53e564717592a4

# iot response text the emulator authors itself diverges from AWS: GetTopicRuleDestination statusReason re-worded on challenge dispatch, and a not-null validation message that injects "Value null" (2 causes)

> _Note: this issue was identified against the code base at commit `b180c1f9cd69cc2e35927a398a53e564717592a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTopicRuleDestination

## Description
TWO distinct root causes in the iot service, both found by replaying the wire corpus (trace set simparity-wire-aws-v1) against the emulator built from this checkout. In both the HTTP status is already correct and what diverges is TEXT the emulator authors itself: a response member's sentence in one, a validation message's template in the other. A message and a status-reason sentence are requirements, not cosmetics — clients branch and regex on their fixed text. BOTH causes must be closed before this issue is submitted.

Service identity used throughout (Smithy, services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): AWSIotService, protocol restJson1.

=== Cause 1 of 2: GetTopicRuleDestination reports an emulator-authored statusReason for an unconfirmed HTTP destination, because the challenge dispatch re-words the record ===
AWS: Smithy GetTopicRuleDestination (GET /destinations/{arn+}, success 200) returns TopicRuleDestination, whose statusReason is a plain String documented "Additional details or reason why the topic rule destination is in the current status"; the model puts no constraint on its value, so this is recorded behavior only. The recording shows that for a destination still in IN_PROGRESS (created, not yet confirmed) the GET carries a statusReason the corpus asserts by SHAPE rather than by value (the replay prints expected '<shaped-not-asserted>'), i.e. the recorded service reports ONE sentence for the whole unconfirmed phase and does not change it as a side effect of its own internal challenge dispatch — the status is what changes when the destination changes, and the reason explains that status. The sentence AWS words for the unconfirmed phase is the one this crate's own state module documents as AWS's ("Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet."), which the preceding create step of this same fixture reports and which PASSES.
Emulator: the GET answers 200 with $.topicRuleDestination.statusReason = "Awaiting confirmation. The confirmation message has been sent to the destination endpoint." and the replay reports value_mismatch on that key (expected '<shaped-not-asserted>'). This is a SECOND, emulator-invented phase sentence: the create records CONFIRMATION_NOT_SENT_REASON, and the asynchronous challenge dispatch then overwrites the record with CONFIRMATION_SENT_REASON, so the very next read of a destination nothing a caller did has touched reports different text. The whole sentence is fixed emulator text; there is no per-run value in it, so this is not an environment difference.
Why: statusReason is the only channel that explains a non-terminal IN_PROGRESS destination. A client (or an operator surface) that matches the unconfirmed-phase sentence sees a non-match and cannot tell "waiting for the endpoint to hand back the token" from "something else happened"; worse, a client that diffs two reads of the same destination sees statusReason change with no caller action and no status change, so it concludes the destination moved and re-drives the confirmation flow. Modelling an internal dispatch step as a client-visible phase invents an API state AWS does not expose.
Fix: the topic-rule-destination state machine in this crate — services/service-com-amazonaws-iot-awsiotservice/src/state/topic_rule_destinations.rs (CONFIRMATION_SENT_REASON at line 216 and RegisteredTopicRuleDestination::record_challenge_dispatched at lines 353-358, which is the only writer of it; the record is projected unchanged by view() at line 398 and summary() at line 421, so the serializer is not at fault). The dispatch must leave statusReason alone and keep the single unconfirmed-phase sentence for the whole IN_PROGRESS phase, so GetTopicRuleDestination and ListTopicRuleDestinations report the same reason the create did. Related open issue 20261029T175031Z-iot-cfn-deployed-aws-iot-topicrule-is-not.md (Cause 3) covers the DestinationConfirmation callback never reaching the confirmationUrl at all; it is behavioral, carries no wire replay key, and the replay reports this cluster as unowned — it does not cover this statusReason divergence.
Traces: iot-topic-rule-destination-http-lifecycle#task#2 (the cluster's only member).

=== Cause 2 of 2: CreatePolicy's missing-required-member refusal renders "Value null at 'policyDocument'" where AWS quotes no value at all ===
AWS: Smithy CreatePolicy (POST /policies/{policyName}) declares policyDocument as @required (PolicyDocument, @length 0..404600, pattern ^[\s\S]*$); a request that omits it is refused HTTP 400. Recorded message: the fixed sentence "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must not be null" — for a NOT-NULL violation AWS quotes NO value (there is none to quote), so the only variable part of the template is the member path, which comes from the model/request, not from a run. The error is the service's standard 400 validation refusal.
Emulator: answers 400 with "1 validation error detected: Value null at 'policyDocument' failed to satisfy constraint: Member must not be null" — it splices the literal token "null" into the slot where AWS's template has nothing, producing "Value null at" instead of "Value at". The "null" is fixed emulator text, not a request value.
Why: the sentence is the refusal's contract. A client that asserts or regex-matches AWS's not-null sentence (or parses the "Value '<v>' at" clause to recover the offending value) sees a non-match, and a correctly classified 400 is handled as an unknown failure. It also makes the emulator's own validation reporter internally inconsistent: for @length and @range violations it DROPS the value AWS quotes, while for a null member it ADDS a value AWS omits.
Fix: the shared constraint-report formatter this crate's input validation uses (the required/not-null arm of the validation-message builder reached before the handler runs — services/service-com-amazonaws-iot-awsiotservice/src/ops/create_policy.rs does not author this message; its handler only raises MalformedPolicyException and InvalidRequestException). The not-null arm must emit "Value at '<member>' failed to satisfy constraint: Member must not be null" with no value token. Open issue 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md covers the opposite defect in the SAME formatter (Causes 2 and 3: the value clause dropped for @length violations) and does not own this replay key — the replay reports this cluster as unowned — so this arm is filed here with its own fixture/step binding; a fixer touching that formatter should close both.
Traces: iot-vpce-traj-policy-document-refusals#task#7 (the cluster's only member).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health 200), 196 fixtures replayed, 1299 steps, 1213 passed, 86 mismatched, score 93.4%. 14 divergence clusters; 12 carry owned_by and are already filed, these 2 carry an empty owned_by and no stub_path, so both are net-new.

Cause 1 — cluster service=iot|GetTopicRuleDestination|status=200->200|keys=$.topicRuleDestination.statusReason; fixture_id iot-topic-rule-destination-http-lifecycle, step_key task#2, verdict mismatch, expected_status 200, actual_status 200, affected_count 1:
  detail: "$.topicRuleDestination.statusReason: value_mismatch (expected '<shaped-not-asserted>', got 'Awaiting confirmation. The confirmation message has been sent to the destination endpoint.')"
  The whole emitted sentence is fixed emulator text (src/state/topic_rule_destinations.rs:216-218, CONFIRMATION_SENT_REASON), written only by record_challenge_dispatched (lines 353-358). The create step of the same fixture, which reports the other sentence (CONFIRMATION_NOT_SENT_REASON, lines 192-194, which the crate documents as AWS's wording for this phase), PASSES — so the divergence is specifically the dispatch-time re-wording, not the phase's sentence.
  Model evidence: shape TopicRuleDestination member statusReason -> String, doc "Additional details or reason why the topic rule destination is in the current status"; no length, pattern or enum constraint. GetTopicRuleDestination: GET /destinations/{arn+}, success 200, output GetTopicRuleDestinationResponse{topicRuleDestination: TopicRuleDestination}.

Cause 2 — cluster service=iot|CreatePolicy|status=400->400|keys=$.message; fixture_id iot-vpce-traj-policy-document-refusals, step_key task#7, verdict mismatch, expected_status 400, actual_status 400, affected_count 1:
  expected: "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must not be null"
  got:      "1 validation error detected: Value null at 'policyDocument' failed to satisfy constraint: Member must not be null"
  The only difference is the literal token "null" the emulator inserts after "Value"; both the member path and the constraint clause are otherwise identical fixed text.
  Model evidence: CreatePolicy input policyDocument {target PolicyDocument, required true, length 0..404600, pattern ^[\s\S]*$}, policyName {httpLabel, required, length 1..128}; modelled client errors InvalidRequestException 400, MalformedPolicyException 400, ResourceAlreadyExistsException 409, ThrottlingException 400, UnauthorizedException 401.

Per-service bootstrap gate: both causes carry service token "iot"; get_bootstrap_status reports no pending services and lists this service's bootstrap as complete (service-com-amazonaws-iot-awsiotservice), and the emulator demonstrably answers 1213 iot steps correctly, so neither cause is deferred.

## Steps to Reproduce
Both against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm.

Cause 1 (iot-topic-rule-destination-http-lifecycle#task#2):
1. iot:CreateTopicRuleDestination(destinationConfiguration={"httpUrlConfiguration":{"confirmationUrl":<a URL this emulator serves>}}) -> 200; note the returned topicRuleDestination.status == "IN_PROGRESS" and its statusReason (the "...has not been sent to the destination endpoint yet." sentence) — this step passes.
2. iot:GetTopicRuleDestination(arn=<the returned arn>) -> 200, still IN_PROGRESS, but statusReason is now "Awaiting confirmation. The confirmation message has been sent to the destination endpoint." — the record was re-worded by the emulator's own challenge dispatch with no caller action.
3. Repeat step 2 (and iot:ListTopicRuleDestinations) -> the reason reported by the read differs from the one the create reported for the same, unchanged destination.

Cause 2 (iot-vpce-traj-policy-document-refusals#task#7):
1. POST /policies/<policyName> with a JSON body that OMITS policyDocument (e.g. {} or only tags) -> 400.
2. Read $.message: it is "1 validation error detected: Value null at 'policyDocument' failed to satisfy constraint: Member must not be null"; AWS's sentence has no value token — "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must not be null".
3. For contrast, send an over-long jobTemplateId to iot:DeleteJobTemplate -> the same formatter DROPS the value AWS quotes, showing both arms of the formatter are wrong in opposite directions.
