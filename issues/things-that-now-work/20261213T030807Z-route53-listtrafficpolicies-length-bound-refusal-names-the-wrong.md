Issue-Source: trace-sweep-divergence
Issue-Trace: traffic-policies-id-marker-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: traffic-policies-id-marker-length-bound
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListTrafficPolicies|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e142064caa4fc08d51bc43ecac95e969270f8086

# route53 ListTrafficPolicies length-bound refusal names the wrong input member in its validation message

> _Note: this issue was identified against the code base at commit `e142064caa4fc08d51bc43ecac95e969270f8086`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTrafficPolicies

## Description
1 net-new cause, in service route53.

Related but not covering: open issue 20261209T094905Z-route53-rejected-requests-carry-the-wrong-error-class.md reports other route53 refusals whose class or message text is wrong, but the replay reports this cluster with an EMPTY owner — it is a different fault (the right error class and the right constraint sentence, but the wrong member name inside it), so a fixer closing that issue must still re-replay the step named here.

Cause 1 of 1: the over-length trafficPolicyIdMarker refusal attributes the violation to a member named 'resourceId', which is not a member of this operation's input.
AWS: Smithy: ListTrafficPolicies is GET /2013-04-01/trafficpolicies (success 200) with the single modeled error InvalidInput (client, HTTP 400, doc "The input is not valid."). Its input is {TrafficPolicyIdMarker -> TrafficPolicyId @httpQuery "trafficpolicyid" @length min 1 max 36, MaxItems @httpQuery "maxitems"}. There is no 'resourceId' member anywhere in ListTrafficPoliciesRequest. When a constrained member is violated, Route 53 answers 400 InvalidInput with the standard constraint-validation sentence; the recording shows ErrorResponse.Error.Message = "1 validation error detected: Value '<value>' at 'trafficPolicyIdMarker' failed to satisfy constraint: Member must have length less than or equal to 36". The FIXED text of that message is "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to "; its VARIABLE parts are the rejected value taken from the request's trafficpolicyid query parameter, the member path — the lowerCamelCase name of the violated input member, i.e. 'trafficPolicyIdMarker' for this operation — and the limit taken from that member's @length max, 36. (The recorded run happens to use the value '2b74d654-7036-8939-f919-2c4510858a6b0'; that value is not part of the requirement.)
Emulator: answers the right status (400) and the right constraint clause, but names the wrong member: "1 validation error detected: Value '2b74d654-7036-8939-f919-2c4510858a6b0' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 36". It appears to report the name of the shared/underlying id slot it validated rather than the operation input member the caller actually supplied.
Why: the member path is the only machine-usable part of this message — SDK and CLI users, and the retry/repair logic built on top of them, parse "at '<member>'" to decide which request field to correct and which input to surface in a form or log. Pointed at 'resourceId', a client looks for a field it never sent, cannot map the error back to its TrafficPolicyIdMarker/--traffic-policy-id-marker argument, and either reports an unactionable error or "fixes" an unrelated field; assertions in tests that pin the member path fail against the emulator while passing against AWS.
Fix: the ListTrafficPolicies handler's input validation (and the shared length-constraint validator it calls) — the member path in the emitted message must be the violated operation input member's own name, threaded in from the binding being validated, not the name of the reused target shape or state key.
Traces: traffic-policies-id-marker-length-bound#task#3.

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 80 fixtures replayed, 566 steps, 528 passed, 38 mismatched, score 93.3%, 28 divergence clusters. This cluster is verdict=mismatch on service route53 with owned_by=[] and no stub_path.

Cause 1 — traffic-policies-id-marker-length-bound#task#3, ListTrafficPolicies, expected_status 400, actual_status 400 (status and error class agree; only the message diverges):
   "$.ErrorResponse.Error.Message: value_mismatch (expected \"1 validation error detected: Value '2b74d654-7036-8939-f919-2c4510858a6b0' at 'trafficPolicyIdMarker' failed to satisfy constraint: Member must have length less than or equal to 36\", got \"1 validation error detected: Value '2b74d654-7036-8939-f919-2c4510858a6b0' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 36\")"

Diverging message, exactly: AWS serves "... at 'trafficPolicyIdMarker' ...", the emulator serves "... at 'resourceId' ...". Everything else in the sentence matches, including the limit 36. Fixed text vs values: "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have length less than or equal to " are fixed; the quoted value comes from the request's trafficpolicyid query parameter, the member path is the violated input member's name, and 36 is that member's modeled @length max.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json):
- ListTrafficPolicies: GET /2013-04-01/trafficpolicies, code 200; input {TrafficPolicyIdMarker -> TrafficPolicyId @httpQuery "trafficpolicyid" @length 1..36, MaxItems -> Integer @httpQuery "maxitems"}; output {TrafficPolicySummaries @required, IsTruncated @required default false, TrafficPolicyIdMarker @required @length 1..36, MaxItems @required}; errors [InvalidInput (client, httpError 400)]. ListTrafficPoliciesRequest has no member named resourceId.
- com.amazonaws.route53#InvalidInput: client error, httpError 400, doc "The input is not valid."

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay wire trace set simparity-wire-aws-v1 against it (replay_wire_corpus).
3. Fixture traffic-policies-id-marker-length-bound, step task#3 — call ListTrafficPolicies with a trafficpolicyid query value one character longer than the modeled maximum of 36.
4. Expect HTTP 400 with ErrorResponse.Error.Code InvalidInput and Message "1 validation error detected: Value '<the 37-character value>' at 'trafficPolicyIdMarker' failed to satisfy constraint: Member must have length less than or equal to 36".
5. The emulator answers 400 with the same sentence but the member path 'resourceId'; diff the Message against the fixture's recorded body.
