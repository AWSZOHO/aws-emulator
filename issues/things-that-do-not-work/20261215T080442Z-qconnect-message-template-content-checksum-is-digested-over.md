Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-email-message-template-iso-timestamps
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-email-message-template-iso-timestamps
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: qconnect|CreateMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Key: qconnect|GetMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: 945950c7188f571231d1aca18016b65c3f061a00

# qconnect message template content checksum is digested over an emulator-invented preimage

> _Note: this issue was identified against the code base at commit `945950c7188f571231d1aca18016b65c3f061a00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplate

## Description
Every projection of a Q in Connect message template reports `messageTemplateContentSha256`, and the emulator computes it from a preimage of its own design, so the checksum it reports for a given template is not the checksum AWS reports for the same template. The value is deterministic on both sides (it is a function of caller-supplied content only, with no per-run id, timestamp or account in it), so the recorded value is reproducible in any environment and the difference is a real fidelity gap rather than environmental noise. Two causes, one per operation that projects the member:

Cause 1 of 2: CreateMessageTemplate (fixture qconnect-email-message-template-iso-timestamps, step task#2).
  AWS: Smithy model `MessageTemplateData.messageTemplateContentSha256` is @required, `MessageTemplateContentSha256` with @length min 1 max 64 and pattern `^[a-zA-Z0-9]+$`; its documentation states it is "The checksum value of the message template content that is referenced by the $LATEST qualifier... It's calculated by content, language, defaultAttributes and Attachments of the message template." The model does NOT state the preimage or the digest encoding beyond that, so the requirement here is the recorded behavior: for the email template this fixture creates, AWS answers HTTP 200 with `$.messageTemplate.messageTemplateContentSha256` = `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7`, i.e. a 64-char lowercase hex digest of a canonicalisation of exactly those four parts that AWS fixes and the emulator must reproduce byte-for-byte for the same request.
  Emulator: answers HTTP 200 with the right shape and a well-formed 64-char lowercase hex digest, but the WRONG value: `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39` for the same created template. The digest is taken in `message_template_content_sha256` over a JSON object this emulator assembles itself: the four parts keyed `content`/`language`/`defaultAttributes`/`attachments`, each rendered through the restJson1 codec and re-canonicalised (object members sorted by key, no whitespace), parts the template does not carry omitted, attachments as an array of `{contentDisposition,contentSha256,name}`. That preimage is an emulator choice, not AWS's, so the digest cannot agree with AWS. Hypothesis: the divergence is in the preimage construction (part framing/omission of absent parts, the `language` default this service substitutes when the create names none, and/or the member-ordering and escaping of the canonical rendering), not in the SHA-256 or hex step, since the output is well-formed hex of the right length.
  Why: `messageTemplateContentSha256` is the client's content fingerprint for a template. A client that caches templates by checksum, compares a locally computed digest against the service's to detect drift, or asserts a known-good checksum after creating a template from fixed content sees a permanent, silent mismatch against the emulator and concludes the content differs when it does not; nothing in the response signals the digest came from a different rule.
  Fix: the message-template content-checksum component — the preimage builder in the state layer that every projection reads, so Create, Get and the version/attachment paths keep reporting one value. It must reproduce AWS's canonical form for the four documented parts rather than this emulator's own JSON framing.
  Traces: qconnect-email-message-template-iso-timestamps#task#2 (CreateMessageTemplate).

Cause 2 of 2: GetMessageTemplate (fixture qconnect-email-message-template-iso-timestamps, step task#3).
  AWS: Smithy model `GetMessageTemplate` -> `ExtendedMessageTemplateData`, which carries the same @required `messageTemplateContentSha256` member under the same documented rule, and a read reports the checksum of the content referenced by `$LATEST`. Recorded: HTTP 200 with `$.messageTemplate.messageTemplateContentSha256` = `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7` — the SAME value the create answered, since the template was not modified between the two calls.
  Emulator: answers HTTP 200 with `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39`. It is self-consistent with its own create (the read projects the stored record through the same helper), so the defect is the shared checksum rule and not a read/write disagreement.
  Why: a client that re-reads a template to confirm the checksum it was handed gets a consistent but wrong value, so an optimistic-concurrency or drift check written against AWS never matches a digest computed outside the emulator.
  Fix: same component as Cause 1 — the shared content-checksum preimage the read projection reports; no separate fix belongs in the GetMessageTemplate handler.
  Traces: qconnect-email-message-template-iso-timestamps#task#3 (GetMessageTemplate).

No open issue covers this; the only open qconnect-tagged issue is the CloudFormation `AWS::Wisdom::*` resource-type registration gap, which is unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — fixture qconnect-email-message-template-iso-timestamps step task#2, CreateMessageTemplate, verdict mismatch, expected_status 200 / actual_status 200:
  $.messageTemplate.messageTemplateContentSha256: value_mismatch
    expected '68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7'
    got      '65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39'

Cause 2 — fixture qconnect-email-message-template-iso-timestamps step task#3, GetMessageTemplate, verdict mismatch, expected_status 200 / actual_status 200:
  $.messageTemplate.messageTemplateContentSha256: value_mismatch
    expected '68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7'
    got      '65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39'

Status, error code and every other member of both responses matched; the divergence is confined to this one member. The two calls agree with each other on both sides, so the emulator's create and read share one rule and that rule is the wrong one. The hashes above are this fixture's values and illustrate the defect; the requirement is the rule — the digest of the four documented parts (content, language, defaultAttributes, Attachments) as AWS canonicalises them — not these literals.

Model evidence (smithy_query, services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json):
  - MessageTemplateData.messageTemplateContentSha256: @required, target MessageTemplateContentSha256, @length 1..64, pattern ^[a-zA-Z0-9]+$, doc "calculated by content, language, defaultAttributes and Attachments of the message template".
  - CreateMessageTemplate: POST /knowledgeBases/{knowledgeBaseId}/messageTemplates -> 200, output MessageTemplateData.
  - GetMessageTemplate: GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId} -> 200, output ExtendedMessageTemplateData.

Code the emulator computes it in: services/service-com-amazonaws-qconnect-wisdomservice/src/state/message_template_checksum.rs lines 56-78 (message_template_content_sha256: builds its own JSON object of the four parts and SHA-256s it), lines 83-101 (attachments_json), lines 138-167 (canonical_shape_json), lines 171-221 (json_object / write_canonical). Read via services/service-com-amazonaws-qconnect-wisdomservice/src/ops/create_message_template.rs line 432 (stored.to_message_template_data()).

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() against the built emulator.
2. Fixture qconnect-email-message-template-iso-timestamps:
   a. step task#2 — POST /knowledgeBases/{knowledgeBaseId}/messageTemplates (CreateMessageTemplate) for an EMAIL channel-subtype template with the fixture's content, language and defaultAttributes. Compare $.messageTemplate.messageTemplateContentSha256 against the recording: the emulator returns a different 64-hex digest.
   b. step task#3 — GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId} (GetMessageTemplate) for the template just created, no modification in between. Compare the same JSON pointer: the emulator returns the same wrong digest it returned in task#2.
3. Equivalently, create any message template with fixed content/language/defaultAttributes and compare the reported messageTemplateContentSha256 with the value AWS reports for the identical request; the two never agree.
