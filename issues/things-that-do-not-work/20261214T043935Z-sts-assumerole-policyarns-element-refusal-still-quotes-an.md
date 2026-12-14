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
Issue-Commit: 1ac652767d9de8393cc4e8cc2d0006253fbdce86

# sts AssumeRole PolicyArns element refusal still quotes an elided value at an element path instead of AWS's member-level clause

> _Note: this issue was identified against the code base at commit `1ac652767d9de8393cc4e8cc2d0006253fbdce86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: AssumeRole refuses a PolicyArns element whose `arn` breaks the modelled @length bound with the right HTTP status and the right error code, but with a <Message> whose text is not the sentence AWS states for that refusal class. REOPENS the same replay key as the now-RESOLVED issue 20261211T091636Z-sts-assumerole-list-member-validation-refusals-word-the.md (Issue-Key sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message): that fix closed the TransitiveTagKeys[] steps that issue also listed (they now replay clean), but the PolicyArns[].arn step still diverges, so a resolved issue no longer covers it.

AWS: Smithy (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json): AssumeRole.PolicyArns -> policyDescriptorListType of PolicyDescriptorType, whose member `arn` targets arnType with @length min 20 / max 2048 and @pattern ^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$ (smithy_query operation=AssumeRole; shape arnType). A request breaking that member constraint is refused at the request boundary as a validation error: HTTP 400 with an awsQuery <ErrorResponse> whose <Code> is the service's validation code — the recorded and the emulated status (400) and <Code> AGREE here, only <Message> diverges. Recorded behavior only for the message text: the recorded response quotes the refused input as the LIST ELEMENT rendering of the structure the caller sent, `PolicyDescriptorType(arn=<the arn sent>)`, echoed IN FULL, and states the clause at the list member the caller named. In that sentence the FIXED text is AWS's validation template — "<N> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]" — and the VARIABLE parts are: the echoed value, taken verbatim and UNELIDED from the request and rendered element-wise for a structure element, the member name taken from the model (`policyArns`), and the bound/pattern taken from the model (2048 / 20 and arnType's pattern for PolicyDescriptorType$arn). The recorded run's account id '000000000000' and its 'sim2real/xxxxx…' padding are one run filling that template, never part of the requirement.

Emulator: answers 400 with a matching <Code> and a DIFFERENT <Message>. The replay detail (which caps its own quote) shows the expected message quoting 'PolicyDescriptorType(arn=arn:aws:iam::<account>:policy/<path>/<arn padded past 2048 characters>…' where the served message does not. Two properties of the current wording path explain why this class cannot reproduce AWS's sentence: (a) the service's list-element grouping seam explicitly STOPS short of this case — services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/service/list_element_clauses.rs, section "Where the grouping stops", states that a constraint broken by a member INSIDE a structure element ("a managed session policy's `arn`") is left at the path the generic walk reports it at (the element position, the `member` step and the member name) with the single broken requirement, instead of being grouped at the list member with the nested "Member must satisfy constraint: [ … ]" set; and (b) the shared constraint walk still elides the quoted value — vendor/smithy-schema-server/src/constraints.rs lines 401-427 cap it at MAX_ECHOED_VALUE = 256 bytes and append "… [<len> bytes]" — so a value that is over-long precisely BECAUSE it breaches the 2048-character bound can never be echoed in full. Hypothesis (the replay detail truncated the actual half of the comparison, so only "Message differs" is established by replay itself): the served message is that element-pathed, 256-byte-capped form.

Why: a client or test that keys on AWS's validation sentence — matching the member path it names, or reading back the value that was refused so it can report or re-send it — mis-handles this refusal. It sees a member path AWS does not emit for this class ('policyArns.1.member.arn' rather than 'policyArns'), one requirement clause where AWS lists the element shape's whole declared constraint set, and a value truncated to 256 bytes plus a byte-count marker that appears in no AWS message. Error-message assertions and any user-facing "what exactly was rejected" surfacing break, while the status/code path looks correct.

Fix: the AssumeRole request-boundary validation refusal WORDING for a constrained member inside a list-of-structures element — this service's refusal seam (`override_refusal` in services/.../src/service.rs and the grouping module services/.../src/service/list_element_clauses.rs, whose "Where the grouping stops" rule currently excludes this case), together with the shared echo cap it inherits (vendor/smithy-schema-server/src/constraints.rs: `echoed` / MAX_ECHOED_VALUE). The member-level path, the nested member-constraint clause and the unelided element-wise echo have to be restored together; note the echo is already capped by the time the seam sees the violation.

Traces: sts-assume-role-policy-arn-length-bounds#task#6 (PolicyArns[].arn over @length max 2048).

## Evidence
Replay of simparity-wire-aws-v1 (59 fixtures, 218 steps, 190 passed, 28 mismatched, score 87.2%).

Divergence cluster: divergence_key "service=sts|AssumeRole|status=400->400|keys=$.ErrorResponse.Error.Message", fixture_id sts-assume-role-policy-arn-length-bounds, step_key task#6, affected_count 1, stub_path "", owned_by [] — no OPEN issue carries this replay key (the issue that did, 20261211T091636Z-sts-assumerole-list-member-validation-refusals-word-the.md, is in the resolved folder).

Expected (recorded AWS, 400): $.ErrorResponse.Error.Message quoting 'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxxxxxx…' — the refused policyArns element rendered structure-wise and echoed unelided (the recording's account id and x-padding are per-run values, not requirements). Status and Error.Code match the emulator's.
Actual (emulator, 400): same status, same Error.Code, different Error.Message.

Code evidence for why the class cannot match:
- services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/service/list_element_clauses.rs lines 35-43 ("Where the grouping stops"): a constraint broken by a member inside a structure element — naming "a managed session policy's `arn`" — keeps the walk's element path, the one requirement and the value as submitted, i.e. it is deliberately NOT grouped at the list member with the nested "Member must satisfy constraint: [ … ]" set AWS states.
- vendor/smithy-schema-server/src/constraints.rs lines 401-427: MAX_ECHOED_VALUE = 256 and `echoed()` renders any longer value as "<prefix>… [<len> bytes]", so an arn over the 2048-character bound is never echoed in full.

Model evidence (smithy_query): AssumeRole.PolicyArns -> policyDescriptorListType; PolicyDescriptorType$arn -> arnType @length{min 20, max 2048} + @pattern.

## Steps to Reproduce
1. git_clone, then boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Fixture sts-assume-role-policy-arn-length-bounds, step task#6: AssumeRole with a valid RoleArn/RoleSessionName and one PolicyArns entry whose `arn` exceeds PolicyDescriptorType$arn's @length max of 2048 characters.
3. The emulator answers HTTP 400 with the correct Error.Code, but $.ErrorResponse.Error.Message differs from the recorded one, which quotes the whole refused element as `PolicyDescriptorType(arn=<the arn sent>)` at 'policyArns' with the element shape's nested constraint set.
4. Compare the served <Message> with the recorded one byte-for-byte: check the member path ('policyArns' vs 'policyArns.1.member.arn'), the nested "Member must satisfy constraint: [ … ]" clause, and whether the quoted value is complete or capped at 256 bytes with a "… [<len> bytes]" marker.
