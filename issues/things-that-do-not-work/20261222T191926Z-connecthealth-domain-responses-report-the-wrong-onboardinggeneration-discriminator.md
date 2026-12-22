Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-lifecycle
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-lifecycle
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Key: connecthealth|GetDomain|2xx->2xx|$.onboardingGeneration
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: cb0878b2296cd32b2796340020ec88af9a354fe0

# connecthealth Domain responses report the wrong onboardingGeneration discriminator

> _Note: this issue was identified against the code base at commit `cb0878b2296cd32b2796340020ec88af9a354fe0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
The recorded-only top-level member `onboardingGeneration`, which every ConnectHealth Domain response carries and which a client branches on to pick a domain's provisioning path, is stamped with the wrong value by the emulator. The value is fixed once at domain creation and projected back by every read, so a single wrong constant makes the create answer and every later read of that domain wrong in the same way. 2 causes, one per operation that projects the member.

Cause 1 of 2 - CreateDomain (fixture connecthealth-domain-lifecycle, step setup#1).
AWS: recorded behavior only - the Smithy model declares `onboardingGeneration` on no shape (smithy_query query="operation", operation="CreateDomain" lists CreateDomainOutput as domainId/arn/name/kmsKeyArn/encryptionContext/status/webAppUrl/webAppConfiguration/createdAt, and smithy_query query="shape", shape="DomainStatus" shows the only modelled enum on the shape is the status). The recorded CreateDomain response is HTTP 201 and carries the top-level member `onboardingGeneration` with the value `LEGACY` for a domain the endpoint has just created. The member name is fixed text; its value is the endpoint's own provisioning-generation discriminator for the domain, not anything taken from the request (no CreateDomain input member selects a generation).
Emulator: answers HTTP 201 (status matches) but writes `"onboardingGeneration": "A2A_STREAMING"`. Replay detail: `$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')`.
Why: a client that reads the discriminator to decide which provisioning/onboarding path a freshly created domain uses takes the A2A streaming path for a domain the endpoint onboards through the legacy path, so every follow-on call it makes for that domain is aimed at the wrong provisioning surface. Because the member is not modelled, no SDK validation catches the wrong value - it reaches application code verbatim.
Fix: the domain record's state, not the handler - the generation is a single named constant in the connecthealth service state (`crate::state::OnboardingGeneration`, whose only variant is `A2aStreaming` and whose `ONBOARDED` constant and `as_wire()` yield "A2A_STREAMING"); CreateDomain's handler only stamps `OnboardingGeneration::ONBOARDED` onto the new record. Correcting the value the emulator onboards new domains through, in that one enum/constant, fixes both causes at once; no handler change is needed.
Traces: connecthealth-domain-lifecycle#setup#1. Code sites for the fixer: services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines 337-378 (the enum, `ONBOARDED`, `as_wire`), and services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs lines 148-160 and 463 (the member schema and the stamp).

Cause 2 of 2 - GetDomain (fixture connecthealth-domain-lifecycle, step task#2).
AWS: recorded behavior only - GetDomainOutput likewise declares no `onboardingGeneration` member (smithy_query query="operation", operation="GetDomain"), and the recorded GetDomain response is HTTP 200 carrying the same top-level `onboardingGeneration` value the create reported for that domain, i.e. `LEGACY`. The requirement is that a read of a domain reports the generation that domain was onboarded through - the member name is fixed text, the value comes from the stored domain record.
Emulator: answers HTTP 200 (status matches) with `"onboardingGeneration": "A2A_STREAMING"`. Replay detail: `$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')`.
Why: the read-back path is where most clients learn a domain's generation (a describe/refresh after create, or on a domain created by another caller), so the wrong discriminator is served on every subsequent inspection of the domain, not just at create time.
Fix: same component as Cause 1 - the shared projection of the recorded identity members out of the stored domain record in the service state (`Domain::recorded_identity_members`), which GetDomain reads the value from. The projection itself is correct; the value it reads is the defect.
Traces: connecthealth-domain-lifecycle#task#2.

Note: no currently open connecthealth issue covers this member - the open issues on this service concern StartPatientInsightsJob clientToken/patientId handling, the scribe streaming endpoint's TLS/h2 negotiation, and DeleteDomain's error selection for a never-allocated domainId.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 142 steps, 139 passed, 3 mismatched).

Cause 1 - fixture connecthealth-domain-lifecycle, step setup#1, operation CreateDomain, verdict mismatch, expected_status 201 / actual_status 201:
  $.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')
  divergence_key: service=connecthealth|CreateDomain|status=201->201|keys=$.onboardingGeneration

Cause 2 - fixture connecthealth-domain-lifecycle, step task#2, operation GetDomain, verdict mismatch, expected_status 200 / actual_status 200:
  $.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')
  divergence_key: service=connecthealth|GetDomain|status=200->200|keys=$.onboardingGeneration

Expected (both): the recorded Domain response body carries top-level "onboardingGeneration": "LEGACY".
Actual (both): the emulator's body carries top-level "onboardingGeneration": "A2A_STREAMING".
Status codes and all other members of both responses match; the divergence is confined to this one member's value, and it is identical in the create answer and the read-back, confirming a single stored constant as the source.

Source of the constant: services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs declares `pub enum OnboardingGeneration { A2aStreaming }` with `pub const ONBOARDED: Self = Self::A2aStreaming;` and `as_wire() -> "A2A_STREAMING"`; create_domain.rs sets `onboarding_generation: crate::state::OnboardingGeneration::ONBOARDED` on the new record, and GetDomain projects the same stored field.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus against trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture connecthealth-domain-lifecycle step setup#1 - POST /domain (CreateDomain) with a domain name. The response is 201; read the top-level `onboardingGeneration` member of the JSON body. Expected `LEGACY`, observed `A2A_STREAMING`.
3. Cause 2: replay the same fixture's step task#2 - GET /domain/{domainId} (GetDomain) for the domain created in step 2. The response is 200; read the same top-level member. Expected `LEGACY`, observed `A2A_STREAMING`.
4. After fixing, re-replay BOTH connecthealth-domain-lifecycle#setup#1 and connecthealth-domain-lifecycle#task#2 - a fix that only corrects the create answer without the read-back projection (or vice versa) leaves the other step diverging.
