Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-harness-create-ready-and-duplicate-name
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-harness-create-ready-and-duplicate-name bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.memory.managedMemoryConfiguration.arn
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_4e8b6567bc"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_4e8b6567bc"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_05809a37c3"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_05809a37c3"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 26d2c36290176db001d463c43f25690b7511eab7

# Harness representations omit required systemPrompt and mis-derive managed-memory ARN; ListPolicyEngines reorders capability lists

> _Note: this issue was identified against the code base at commit `26d2c36290176db001d463c43f25690b7511eab7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHarness

## Description
Three net-new causes in the bedrock-agentcore-control Harness and PolicyEngine response representations. All three are serialization/derivation defects in the emulator's response bodies: a required Harness member is dropped on every harness path, the managed-memory ARN the harness reports is derived from a name the service never uses, and the name-keyed ListPolicyEngines page projection re-sorts modeled capability value lists. All statuses match; the bodies do not.

Cause 1 of 3 — Harness.systemPrompt is dropped from EVERY Harness representation (CreateHarness, GetHarness, DeleteHarness).
AWS: Smithy model services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol — shape Harness member `systemPrompt` targets `HarnessSystemPrompt` (list of the `HarnessSystemContentBlock` union, member `text` -> SensitiveText @length min 1) and is marked `required: true`. CreateHarness (POST /harnesses, 201), GetHarness (GET /harnesses/{harnessId}, 200) and DeleteHarness (DELETE /harnesses/{harnessId}, 200) all return `harness: Harness`, so AWS always emits `harness.systemPrompt` as a list containing the content blocks supplied on create — one `{"text": <prompt text>}` element per block, in the order given in the request. The recorded responses show exactly that: `$.harness.systemPrompt[0]` present as an object with a `text` member (text itself not asserted because it is @sensitive).
Emulator: `$.harness.systemPrompt[0]` is missing — the member is absent entirely (got None) in the 201 CreateHarness body (fixture ...harness-create-ready-and-duplicate-name task#3), in the 200 GetHarness body (task#4) and in the 200 DeleteHarness body (task#6). Statuses 201/200/200 match; only the member is gone.
Why: a client that round-trips a harness definition (read-modify-write with UpdateHarness, or renders the configured agent prompt) sees no system prompt at all. Because the member is `required`, strongly typed SDKs that validate required output members fail to deserialize the response, and any client that copies the returned harness back into an update silently erases the prompt.
Fix: the Harness response serializer shared by the CreateHarness / GetHarness / DeleteHarness handlers must project the stored systemPrompt content blocks (and the create handler must persist them). This is one serializer defect observed on three operations, not three faults.
Traces: bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#3 (CreateHarness), #task#4 (GetHarness), #task#6 (DeleteHarness).

Cause 2 of 3 — the managed-memory ARN reported on a harness names `harness_<harnessName>` instead of the harness name.
AWS: Smithy model shape HarnessManagedMemoryConfiguration member `arn` targets `MemoryArn`, @pattern ^arn:aws:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:memory\/[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$, documented "The ARN of the managed AgentCore Memory resource. Read-only on Get, ignored on Create/Update input." In the recording the memory resource AWS creates for a managed-memory harness is named after the HARNESS NAME plus the service's 10-character resource suffix: the ARN's resource part is `memory/<harnessName>-<10-char suffix>`. Fixed text of the requirement: the `memory/` resource segment is `<harnessName>` followed by `-` and a 10-character suffix; the account, region and the suffix itself are per-run values and are NOT part of the requirement.
Emulator: GetHarness returns `$.harness.memory.managedMemoryConfiguration.arn` whose resource part is prefixed with the literal string `harness_`, e.g. recorded `...:memory/sim2real_probe_hcr_65054f08-Jjm71o9geq` vs emulator `...:memory/harness_sim2real_probe_hcr_65054f08-txxxt4mmd2`. (The 10-character suffix difference is a per-run value and is not the finding; the `harness_` prefix on the name is.)
Why: the ARN is the client's handle on the managed memory resource — it is used to call the AgentCore memory data plane (CreateEvent/RetrieveMemoryRecords) and GetMemory/DeleteMemory on the control plane. An ARN carrying a name the service does not actually use resolves to nothing, so every follow-on call on the harness's memory 404s. It also violates the member's own @pattern expectation of the harness-derived name, and the extra prefix can push a near-limit harness name past the 100-character resource-name bound.
Fix: the managed-memory creation path behind CreateHarness/GetHarness (the handler's managed-memory provisioning plus the state record it stores) must name the memory resource after the harness name alone, with no `harness_` prefix, and the harness serializer must echo that stored ARN.
Traces: bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#4 (GetHarness).

Cause 3 of 3 — the name-keyed ListPolicyEngines page projection alphabetizes BedrockGuardrails providerCapabilities outputType.required lists.
AWS: recorded behavior only (the lists are modeled as plain string lists with no @uniqueItems/ordering trait, so the declared order of the built-in capability catalog is the requirement the recording states). For a BedrockGuardrails policy information provider, AWS returns `policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::ContentFilter".outputType.required` as VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS and the `BedrockGuardrails::SensitiveInformation` required list in the service's declared order (… CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, PHONE, US_SOCIAL_SECURITY_NUMBER, IP_ADDRESS, URL, PASSWORD, USERNAME …), i.e. the catalog order, not sorted.
Emulator: the ListPolicyEngines 200 body for the name-selected engines serves both lists sorted alphabetically — ContentFilter as HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE and SensitiveInformation as AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER, CA_SOCIAL_INSURANCE_NUMBER, CREDIT_DEBIT_CARD_CVV, … — every index past the first diverges, for each engine in the page (`$.policyEngines[name="…"]…required[0..30]`).
Why: a client that renders or diffs a policy engine's capabilities, or that indexes into the required list positionally, reads a different capability than AWS reports; a configuration diff against a recorded or AWS-sourced engine shows spurious changes on every list element.
Fix: the ListPolicyEngines list projection (the policy-engine capability catalog serializer behind it) must emit the declared capability order and must not sort the outputType.required lists.
Note on existing issues: the replay reports NO open issue carrying this fixture step's replay key. Open issues 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md, 20261211T204946Z-bedrock-agentcore-control-listpolicyengines-page-projection-sorts-providercapabilities-entity-lists-and.md, 20261212T101018Z-bedrock-agentcore-control-listpolicyengines-reorders-provider-capability-outputtype-required-lists.md and 20261212T194910Z-bedrock-agentcore-control-built-in-bedrockguardrails-capability-outputtype-required-lists-are.md describe the same sorting fault on other paths/keys but do not carry this step, so it is filed here and must be re-replayed against this step.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (ListPolicyEngines).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 729 steps, 640 passed, score 87.8%). The four net-new clusters (stub_path empty, owned_by empty):

Cause 1 — CreateHarness, fixture bedrock-agentcore-control-harness-create-ready-and-duplicate-name step task#3, expected 201 / actual 201:
  $.harness.systemPrompt[0]: missing (expected {'text': '<shaped-not-asserted>'}, got None)
Cause 1 — DeleteHarness, same fixture step task#6, expected 200 / actual 200:
  $.harness.systemPrompt[0]: missing (expected {'text': '<shaped-not-asserted>'}, got None)
Causes 1+2 — GetHarness, same fixture step task#4, expected 200 / actual 200:
  $.harness.memory.managedMemoryConfiguration.arn: value_mismatch (expected 'arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2real_probe_hcr_65054f08-Jjm71o9geq', got 'arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/harness_sim2real_probe_hcr_65054f08-txxxt4mmd2')
  $.harness.systemPrompt[0]: missing (expected {'text': '<shaped-not-asserted>'}, got None)
  (The trailing 10-character suffix is a per-run value; the divergence is the 'harness_' prefix on the memory name.)

Cause 3 — ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, expected 200 / actual 200:
  $.policyEngines[name="…"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[0]: value_mismatch (expected 'VIOLENCE', got 'HATE')
  …required[1]: expected 'HATE', got 'INSULTS'; …required[2]: expected 'SEXUAL', got 'MISCONDUCT'; …required[3]: expected 'MISCONDUCT', got 'SEXUAL'; …required[4]: expected 'INSULTS', got 'VIOLENCE'
  BedrockGuardrails::SensitiveInformation.outputType.required[2..30]: expected 'CREDIT_DEBIT_CARD_NUMBER','EMAIL','NAME','PHONE','US_SOCIAL_SECURITY_NUMBER',… got 'AWS_ACCESS_KEY','AWS_SECRET_KEY','CA_HEALTH_NUMBER','CA_SOCIAL_INSURANCE_NUMBER','CREDIT_DEBIT_CARD_CVV',… (alphabetical), for every engine in the page.

Model evidence (smithy_query on services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  Harness.systemPrompt -> HarnessSystemPrompt (list of HarnessSystemContentBlock union{text: SensitiveText @length min 1}), required: true
  CreateHarness output {harness: Harness required}, http 201 POST /harnesses; GetHarness output {harness: Harness required}, http 200 GET /harnesses/{harnessId}; DeleteHarness output {harness: Harness}, http 200 DELETE /harnesses/{harnessId}
  HarnessManagedMemoryConfiguration.arn -> MemoryArn @pattern ^arn:aws:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:memory\/[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$ ("Read-only on Get")

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; replay trace set simparity-wire-aws-v1.
2. Cause 1 and 2: replay fixture bedrock-agentcore-control-harness-create-ready-and-duplicate-name. Step task#3 creates a harness with a systemPrompt and managed memory (CreateHarness, 201) — inspect $.harness.systemPrompt, which is absent. Step task#4 (GetHarness on that harness) returns 200 with systemPrompt still absent and $.harness.memory.managedMemoryConfiguration.arn whose memory name is 'harness_' + the harness name instead of the harness name. Step task#6 (DeleteHarness) returns 200 with systemPrompt absent.
3. Cause 3: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds. Setup creates BedrockGuardrails-backed policy engines; step task#6 lists them and the per-engine policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.*.outputType.required lists come back alphabetized (HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE) instead of in the declared catalog order (VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS).
