Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-tag-key-length-and-deleted-domain
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-tag-key-length-and-deleted-domain
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 955cdcb1aa125c61a28bc5ca727b9be7e4ea0274

# connecthealth CreateDomain reports onboardingGeneration LEGACY instead of the recorded A2A_STREAMING

> _Note: this issue was identified against the code base at commit `955cdcb1aa125c61a28bc5ca727b9be7e4ea0274`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Cause 1 of 1: the recorded-only `onboardingGeneration` discriminator on a created domain is stamped with the wrong generation.

AWS: recorded behavior only — the Smithy model declares no `onboardingGeneration` member anywhere (smithy_query query="shape" shape="CreateDomainOutput" lists only domainId, arn, name, kmsKeyArn, encryptionContext, status, webAppUrl, webAppConfiguration, createdAt; shape "OnboardingGeneration" is not found), while the recorded CreateDomain response carries it as a top-level member beside the modelled payload. The recording shows a plainly created domain (CreateDomain POST /domain, HTTP 201, per smithy_query query="operation" operation="CreateDomain" http {method:POST, uri:/domain, code:201}) answering with `onboardingGeneration` = `A2A_STREAMING` — i.e. the endpoint onboards a newly created domain through its current provisioning generation, and that is the value the create's 201 and every later read of the same domain report. The member is a closed discriminator string; the fixed part is the member name `onboardingGeneration` and the generation token itself, and nothing in it is derived from the request (no input member of CreateDomain selects a generation).

Emulator: the create succeeds with the correct status (expected 201, actual 201) and the correct modelled payload, but `$.onboardingGeneration` is serialized as `LEGACY` instead of `A2A_STREAMING`. The generation is a one-variant closed enum in the service state — `pub enum OnboardingGeneration { Legacy }` with `as_wire()` returning `"LEGACY"` and `pub const ONBOARDED: Self = Self::Legacy` — which `CreateDomain`'s handler stamps on the stored `Domain` record and the response projection reads back, so every domain this emulator mints reports `LEGACY` and no request can produce any other value.

Why: a client branches on this discriminator to decide which provisioning/onboarding path a domain uses. Against the emulator every freshly created domain looks like a legacy-generation domain, so a client takes the legacy branch (legacy onboarding/streaming setup) for a domain AWS reports as the current `A2A_STREAMING` generation, and any assertion or conditional on the generation of a domain it just created is inverted. Because the same stored value is projected by the domain reads too, the wrong generation is observed consistently for the life of the record rather than only on the create response.

Fix: the service state that defines the onboarding-generation discriminator and the value a created domain is stamped with — the `OnboardingGeneration` enum and its `ONBOARDED` constant that `CreateDomain`'s handler writes onto the `Domain` record and that the create's response projection (the recorded accountId/onboardingGeneration member pair) renders. The enum must carry the generation the recorded endpoint reports for a created domain, and the create must stamp that one, so the create answer and every later read of the same domain agree on it.

Traces: fixture connecthealth-domain-tag-key-length-and-deleted-domain step setup#1 (CreateDomain, verdict mismatch, detail "$.onboardingGeneration: value_mismatch (expected 'A2A_STREAMING', got 'LEGACY')"). Code: services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines 341-372 (OnboardingGeneration, ONBOARDED, as_wire) and services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs lines 148-160 and 463 (ONBOARDING_GENERATION_MEMBER and the stamp at creation). No open connecthealth issue covers this member: the open issues cover StartPatientInsightsJob clientToken/patientId, the scribe streaming endpoint's TLS/h2 negotiation, and DeleteDomain's error for a never-allocated domainId.

## Evidence
Replay of fixture connecthealth-domain-tag-key-length-and-deleted-domain, step setup#1, operation CreateDomain (service connecthealth), verdict mismatch.

Expected (recorded AWS): HTTP 201 with body member $.onboardingGeneration = "A2A_STREAMING".
Actual (emulator): HTTP 201 with body member $.onboardingGeneration = "LEGACY".

Status matches (201 -> 201); the divergence is confined to the value of the recorded-only top-level member $.onboardingGeneration. divergence_key: service=connecthealth|CreateDomain|status=201->201|keys=$.onboardingGeneration. affected_count 1.

Source of the wrong value: services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs declares `pub enum OnboardingGeneration { Legacy }`, `pub const ONBOARDED: Self = Self::Legacy`, and `as_wire()` -> "LEGACY"; services/.../src/ops/create_domain.rs sets `onboarding_generation: crate::state::OnboardingGeneration::ONBOARDED` on the stored Domain, which the response projection renders.

Smithy evidence that the member is recorded-only: query="shape" shape="CreateDomainOutput" lists nine members and no onboardingGeneration; shape "OnboardingGeneration" is not found in com.amazonaws.connecthealth.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture `connecthealth-domain-tag-key-length-and-deleted-domain`, step `setup#1`: a CreateDomain call (POST /domain) for a plainly created domain.
3. Read the 201 response body's top-level `onboardingGeneration` member.
4. Observe it is "LEGACY"; the recorded AWS response for the same step carries "A2A_STREAMING".
5. (Same value is observable on a subsequent GetDomain of the created domainId, since both project the stored record.)
