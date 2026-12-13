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
Issue-Commit: cbb0afbef1293081d7e93d7919d48d03f8517c28

# qconnect message-template content checksum is digested over a non-AWS canonical form, so messageTemplateContentSha256 is wrong on create and on read

> _Note: this issue was identified against the code base at commit `cbb0afbef1293081d7e93d7919d48d03f8517c28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplate

## Description
The emulator computes `messageTemplateContentSha256` with its OWN digest recipe (a SHA-256 over a locally invented canonical-JSON envelope) instead of the checksum AWS reports for the same message-template content. The single wrong value is then reported by every projection of the template, so both the create response and the subsequent read diverge. 2 causes, both in service `qconnect`, both the same defect surfacing on the two operations that project a stored template.

Cause 1 of 2 — CreateMessageTemplate returns a non-AWS content checksum (fixture `qconnect-email-message-template-iso-timestamps`, step `task#2`).
AWS: Smithy `MessageTemplateData.messageTemplateContentSha256` (same member on `ExtendedMessageTemplateData`), constrained by `MessageTemplateContentSha256` (length 1..64, pattern `^[a-zA-Z0-9]+$`), documented as "The checksum value of the message template content that is referenced by the $LATEST qualifier... It's calculated by content, language, defaultAttributes and Attachments of the message template." The model documents WHICH parts are digested but not the canonicalisation, so the exact byte form is recorded behavior only: for the recorded EMAIL template the recording shows AWS answering HTTP 200 with `messageTemplate.messageTemplateContentSha256` = `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7`. The requirement is the FUNCTION: for a given (content, language, defaultAttributes, attachments) the emulator must produce the same 64-hex-digit digest AWS produces; the literal digest above is just the value that function takes on this fixture's content, not a constant to hard-code.
Emulator: HTTP 200 with the right shape, but `$.messageTemplate.messageTemplateContentSha256` = `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39` for the same content, language and (empty) attachment set. The value comes from `message_template_content_sha256`, which digests a hand-built JSON object keyed `attachments`/`content`/`defaultAttributes`/`language`, with absent parts omitted, each modelled shape rendered through the restJson1 codec and then re-emitted with object members sorted. Hypothesis: AWS canonicalises these parts differently (e.g. digests the content members themselves rather than an envelope object, includes the parts it does not hold as explicit empties, or orders/joins them another way), so the recipe — not the hashing — is what differs.
Why: the checksum is a client's change-detection and optimistic-concurrency handle for a template. Code that stores the checksum AWS returned and re-compares it, or that computes the expected checksum of the content it just uploaded, sees a permanent mismatch against the emulator and concludes the template changed (or was corrupted) when it did not; test suites that assert on a known-content checksum fail against the emulator and pass against AWS.
Fix: the checksum derivation in the message-template state module (the canonical rendering the digest is taken over), not the handler or the serializer — the handler already projects the stored record faithfully, and the stored value is simply the wrong digest.
Traces: `qconnect-email-message-template-iso-timestamps#task#2`.

Cause 2 of 2 — GetMessageTemplate reports the same non-AWS content checksum (fixture `qconnect-email-message-template-iso-timestamps`, step `task#3`).
AWS: Smithy `GetMessageTemplate` -> `ExtendedMessageTemplateData.messageTemplateContentSha256`, same member documentation and constraints as above; a read of an unmodified template reports the SAME checksum the create reported, and the recording shows AWS answering HTTP 200 with `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7` — identical to the create's.
Emulator: HTTP 200 with `$.messageTemplate.messageTemplateContentSha256` = `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39`, i.e. self-consistent with its own create response but still not AWS's value. The emulator's create/read consistency is correct; only the digest recipe is wrong, so fixing the recipe fixes both steps.
Why: same as cause 1 — a client that reads the template back to verify the content it wrote gets a checksum that matches no AWS-computed checksum for that content.
Fix: same single derivation site in the message-template checksum state module; both projections (`to_message_template_data` and the extended projection a read serves) read it from there.
Traces: `qconnect-email-message-template-iso-timestamps#task#3`.

## Evidence
Replay of trace set `simparity-wire-aws-v1`, fixture `qconnect-email-message-template-iso-timestamps`:

Step `task#2` (CreateMessageTemplate, POST /knowledgeBases/{knowledgeBaseId}/messageTemplates): expected status 200, actual status 200; body diff `$.messageTemplate.messageTemplateContentSha256`: value_mismatch — expected `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7`, got `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39`.

Step `task#3` (GetMessageTemplate, GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}): expected status 200, actual status 200; body diff `$.messageTemplate.messageTemplateContentSha256`: value_mismatch — expected `68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7`, got `65d0c60e9d18cc384b62531a37c81a4df64186409bb9acc23bf339bf2daf5f39`.

No other member of either response diverged: status, headers and every other projected field matched, and the emulator returns the same (wrong) digest on both calls, which rules out instability and points at the digest recipe.

Model evidence: smithy_query(query="doc", shape="MessageTemplateData", member="messageTemplateContentSha256") — "The checksum value of the message template content that is referenced by the $LATEST qualifier... It's calculated by content, language, defaultAttributes and Attachments of the message template."

Emulator code evidence: services/service-com-amazonaws-qconnect-wisdomservice/src/state/message_template_checksum.rs:56-78 (`message_template_content_sha256` digests a locally constructed `{"attachments":...,"content":...,"defaultAttributes":...,"language":...}` envelope, absent parts omitted) and :138-167 (`canonical_shape_json`), consumed by services/service-com-amazonaws-qconnect-wisdomservice/src/ops/create_message_template.rs:432 via `to_message_template_data()`.

Related but NOT covering this: the one open issue on qconnect, "cloudformation__qconnect: CloudFormation does not register any AWS::Wisdom::* resource type" (20261109T223435Z-cloudformation-qconnect-cloudformation-does-not-register-any-aws.md), is about CloudFormation resource-type registration and carries no replay key for these steps.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set `simparity-wire-aws-v1`, fixture `qconnect-email-message-template-iso-timestamps`.
2. Step `task#1` creates the knowledge base; step `task#2` calls CreateMessageTemplate with the fixture's EMAIL `content`, `language` and `defaultAttributes` (no attachments) and compares the response body against the recording — `$.messageTemplate.messageTemplateContentSha256` diverges while every other member matches.
3. Step `task#3` calls GetMessageTemplate for the template just created and compares again — the same member diverges with the same actual value, showing the emulator is internally consistent but computes a different digest than AWS.
4. Equivalently, by hand: POST /knowledgeBases/<kbId>/messageTemplates with any EMAIL content plus a `language`, then GET the template back; the `messageTemplateContentSha256` both calls report is the SHA-256 of the emulator's own canonical envelope, which does not equal the checksum AWS reports for that same content/language/defaultAttributes/attachments.
