Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-policy-arn-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-policy-arn-length-bounds
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: b4f8cec595ad59c16e5d1b279f7ee175d2c3c528

# sts AssumeRole PolicyArns length refusal carries an emulator-authored message instead of AWS's constraint-violation text

> _Note: this issue was identified against the code base at commit `b4f8cec595ad59c16e5d1b279f7ee175d2c3c528`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: an AssumeRole request whose PolicyArns carries a managed-policy ARN longer than the modelled maximum is correctly refused with HTTP 400 and the correct error Code, but the refusal's Error.Message is not the message AWS words for that constraint violation. Fixture sts-assume-role-policy-arn-length-bounds, step task#6; the ONLY diverging key in the whole response is $.ErrorResponse.Error.Message (status 400 -> 400 and $.ErrorResponse.Error.Code both match), so this is purely a message-text defect in the input-validation layer.

AWS: Smithy sts#AssumeRole input member PolicyArns targets com.amazonaws.sts#policyDescriptorListType, a list of com.amazonaws.sts#PolicyDescriptorType; that structure's `arn` member targets com.amazonaws.sts#arnType with @length min 20 / max 2048 and @pattern ^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$ (smithy_query shape PolicyDescriptorType / arnType). The recorded AWS response for an over-long entry is HTTP 400 with the request-validation error class, and its Message renders the REJECTED LIST MEMBER as the structure's Java-style toString form — the recording's Message text contains, verbatim, `PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxxxxxx...` (the x-run continuing to the submitted ARN's full length). The requirement that the recording establishes is therefore: the refusal message must quote the offending list ENTRY rendered as `PolicyDescriptorType(arn=<the arn submitted in the request>)`, and state the violated modelled bound for PolicyArns' member arn (length 20..2048) — not a sentence of the emulator's own composition.
  Fixed text vs variable parts of that message: fixed text is the structure-rendering wrapper `PolicyDescriptorType(arn=` ... `)` and the surrounding constraint-violation sentence, including the member path `policyArns` and the clause naming the length bound. Variable parts are (a) the ARN string, taken verbatim from the request's PolicyArns entry, and (b) the bound values 20 and 2048, taken from the Smithy @length trait. The particular ARN in this recording (`arn:aws:iam::000000000000:policy/sim2real/` followed by filler characters) and the account id 000000000000 are the fixture's request values filling that template; they are NOT part of the requirement.
  Hypothesis: the full AWS sentence for this class is the standard request-validation form `1 validation error detected: Value '[PolicyDescriptorType(arn=<arn>)]' at 'policyArns' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 20]`. The replay detail for this step is clipped mid-value, so only the `PolicyDescriptorType(arn=...)` rendering above is directly attested by the recording; the enclosing sentence is labelled a hypothesis and should be confirmed against the fixture's recorded response when fixing.

Emulator: answers HTTP 400 with the matching Error.Code, but $.ErrorResponse.Error.Message is a different string — it does not reproduce the recorded message, i.e. it does not render the rejected PolicyArns entry in the `PolicyDescriptorType(arn=<arn>)` form nor state the modelled 20..2048 bound in AWS's wording. The emulator therefore gets the refusal DECISION right and the refusal TEXT wrong.

Why: the message is the only machine- and human-readable account of WHICH member of a request was rejected and WHY. STS AssumeRole callers commonly pass several PolicyArns entries, and clients, CLI wrappers, CI assertions and support tooling parse this sentence to identify the failing member path (`policyArns`) and the offending entry. A client developed against the emulator sees a message that names neither, so its error handling, log scraping and regression assertions all break when run against real AWS, and a developer gets no indication that it is the policy ARN's length — rather than the role ARN, the session policy or the tags — that was rejected.

Fix: the sts AssumeRole input-validation path and the ValidationError message builder it uses — the component that turns a violated @length constraint on a list-of-structure member into the wire Error.Message. It must render the offending list entry using the member structure's rendering (`PolicyDescriptorType(arn=...)`), name the member path `policyArns`, and take the bound values from the model rather than emitting a hand-written sentence. The Error.Code and HTTP status already produced by that path are correct and must not change.

Traces: sts-assume-role-policy-arn-length-bounds#task#6.

Relation to open issues: no open issue covers this. The other sts clusters in this replay are already owned — 20261029T191504Z-sts-vended-credentials-and-policy-size-members-diverge.md (EMULATOR-prefixed AccessKeyId / PackedPolicySize), 20261209T105135Z-sts-assumerole-discards-minimumsessiontokensize-on-the-wire-so.md (token sizing) and 20261127T102610Z-sts-a-correctly-signed-query-request-that-carries.md (Origin header on signed query requests) — and none of them concerns PolicyArns input validation or its message text. 20261209T180849Z-sts-assumerolewithsaml-does-not-validate-principalarn-syntax-an.md is a different operation and a different member, and it reports a missing refusal rather than a wrongly worded one.

## Evidence
Replay of simparity-wire-aws-v1, fixture sts-assume-role-policy-arn-length-bounds, step task#6, operation AssumeRole, expected status 400 / actual status 400, verdict mismatch, affected_count 1, owned_by [] (net-new), stub_path empty.

Sole diverging key reported by the replay:
  $.ErrorResponse.Error.Message: value_mismatch
    expected (recorded AWS response, as returned by the replay — clipped mid-value by the report):
      'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx...'
      (the filler x-run continues for the remainder of the over-long ARN submitted by the step)
    actual: a different string authored by the emulator, which does not contain the
      'PolicyDescriptorType(arn=<arn>)' rendering of the rejected PolicyArns entry.

Not diverging in the same response (so already correct): HTTP status 400, and $.ErrorResponse.Error.Code — the replay reports no mismatch on either.

Model basis (smithy_query, services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json):
  com.amazonaws.sts#PolicyDescriptorType.arn -> com.amazonaws.sts#arnType, @length {min: 20, max: 2048},
  @pattern ^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$
  com.amazonaws.sts#policyDescriptorListType -> list of PolicyDescriptorType (the target of AssumeRole's PolicyArns)

The account id 000000000000, the policy path prefix 'sim2real/' and the filler characters are this fixture's request values occupying the message template; the requirement is the template (structure rendering + member path + the model's 20..2048 bound), not these values.

## Steps to Reproduce
1. Replay simparity-wire-aws-v1 fixture sts-assume-role-policy-arn-length-bounds and inspect step task#6.
2. Or by hand: sigv4-sign a POST to the emulator's sts endpoint with a Query-protocol body of Action=AssumeRole&Version=2011-06-15, a valid RoleArn and RoleSessionName, plus PolicyArns.member.1.arn set to a syntactically valid managed-policy ARN whose total length exceeds 2048 characters (e.g. arn:aws:iam::<account>:policy/<path>/ padded with filler to >2048 bytes).
3. Expect HTTP 400 whose ErrorResponse.Error.Message quotes the rejected entry rendered as PolicyDescriptorType(arn=<the ARN you submitted>), names the member path policyArns, and states the violated length bound (<= 2048, >= 20) in AWS's wording.
4. Observe HTTP 400 with the correct Error.Code but an emulator-authored Message that contains neither the PolicyDescriptorType(arn=...) rendering of the entry nor AWS's constraint clause.
5. Repeat with a PolicyArns entry SHORTER than 20 characters to confirm the lower bound takes the same message template with the same two bound values.
