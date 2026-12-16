Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_88027d9725"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_88027d9725"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_246b39210b"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_246b39210b"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# ListPolicyEngines reorders provider capability outputType required lists

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
ONE net-new cause on bedrock-agentcore-control.

Cause 1 of 1: ListPolicyEngines emits the `required` member of each provider capability's `outputType` in a re-sorted order instead of the provider's own declared field order.

AWS: Smithy: ListPolicyEngines (GET /policy-engines, code 200) returns output member `policyEngines` -> list `PolicyEngines` of `PolicyEngine`; `PolicyEngine.policyInformationProviderConfiguration` -> map `PolicyInformationProviderConfigurations`, whose value `PolicyInformationProviderConfiguration` carries `providerCapabilities` -> map `PolicyInformationProviderCapabilities` (key `PolicyInformationProviderCapabilityName`, value `PolicyInformationProviderCapability`). `PolicyInformationProviderCapability.outputType` is @required and targets `PolicyInformationProviderParameterType`, whose member `required` targets the LIST shape `PolicyInformationProviderRequiredFields` (@length min 0, max 35), documented as "The names of the fields that are always present, when parameterType is record." It is a modeled `list`, not a `set`: it has no @uniqueItems/set semantics, so its element order is part of the wire value and is stable for a given built-in provider. Recorded behavior for the built-in `BedrockGuardrails` provider shows that order is the provider's own category order for each capability, e.g. for `BedrockGuardrails::ContentFilter` the guardrail content-filter category order (VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS), and for `BedrockGuardrails::SensitiveInformation` the PII-entity order of that provider (whose third through fifth entries are CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME). Status 200 with no error.

Emulator: status 200 and the map is now present, but every capability's `outputType.required` list is emitted in ascending alphabetical order of the field name rather than the provider's declared order. For `BedrockGuardrails::ContentFilter` the emulator returns HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE where VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS is expected - every one of the five positions mismatches. For `BedrockGuardrails::SensitiveInformation` the same re-sort shows up from index 2 onward: AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER where CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME is expected, and the mismatch continues through index 30 of that list. The defect reproduces identically for every engine the listing returns (both engines in the fixture's page). Hypothesis: the projection builds the field-name list from a sorted/alphabetically-keyed container (e.g. a BTreeMap over the record's `fields` map, or an explicit sort of the field names) instead of carrying the provider definition's ordered field list through to the wire.

Why: `required` is a modeled list, so an SDK deserializes it positionally into an ordered list and clients may legitimately read it by index, render it in order, or compare/hash it against the capability definition they got from AWS. Against the emulator, index 0 of ContentFilter's required fields is HATE where AWS says VIOLENCE, so index-based reads pick the wrong field name, and any equality check, snapshot or signature computed over the ordered list of a capability's required result fields diverges from AWS even though the emulator holds the right field set. Capability discovery driven off ListPolicyEngines therefore disagrees with the same capability read from a real account.

Fix: the ListPolicyEngines handler's response projection for `PolicyInformationProviderCapability.outputType` - specifically the builder that materialises `PolicyInformationProviderParameterType.required` for the built-in provider's capability definitions. It must preserve the provider definition's field ordering end-to-end (store the required-field names as an ordered sequence and serialize them in that order) rather than deriving them from a sorted key set; the same ordered value must be used by the single-engine read paths so list and get agree.

Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Related-but-not-covering: the open issue 20261210T230807Z-bedrock-agentcore-control-policy-engine-and-summary-list-projections-lose-modeled.md shares this fixture and step and covers `policyInformationProviderConfiguration` being MISSING from the listing entirely; the map is now emitted, and this cluster is a different divergence key (ordering of `outputType.required` inside the capabilities) which the replay reports with NO owner. The open issue 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md is likewise about the configuration being absent/dropped, not about element order, and carries different replay keys. Neither covers this step's ordering divergence, so a fix validated through either would never re-run it.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score 81.6%, 69 divergence clusters of which this is the only one with no owning issue and no blocking stub).

Fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, operation ListPolicyEngines, verdict mismatch:
  expected status 200, actual status 200 (no error code, no error message involved - this is a 200 body-value divergence)

  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::ContentFilter".outputType.required[0]: value_mismatch (expected 'VIOLENCE', got 'HATE')
  ...required[1]: value_mismatch (expected 'HATE', got 'INSULTS')
  ...required[2]: value_mismatch (expected 'SEXUAL', got 'MISCONDUCT')
  ...required[3]: value_mismatch (expected 'MISCONDUCT', got 'SEXUAL')
  ...required[4]: value_mismatch (expected 'INSULTS', got 'VIOLENCE')

  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::SensitiveInformation".outputType.required[2]: value_mismatch (expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY')
  ...required[3]: value_mismatch (expected 'EMAIL', got 'AWS_SECRET_KEY')
  ...required[4]: value_mismatch (expected 'NAME', got 'CA_HEALTH_NUMBER')
  ...and every remaining index through required[30] of that same list is reported mismatched by the same re-sort (indices 0-1 happen to coincide under both orderings).

  The identical set of mismatched paths is reported for the second engine in the same page (the cluster's divergence key lists both engine entries).

The engine names in the paths (and their 10-character id suffixes) are per-run generated values and are NOT part of the requirement; the requirement is that, for every engine returned, each capability's outputType.required list is serialized in the provider's declared field order rather than alphabetically. The emulator's observed order is exactly ascending alphabetical for both capabilities, which is what identifies this as a single ordering defect rather than per-field wrong values: the field SET matches, only the sequence differs.

Model basis: PolicyInformationProviderCapability.outputType @required -> PolicyInformationProviderParameterType; PolicyInformationProviderParameterType.required -> PolicyInformationProviderRequiredFields, type list, @length(0,35), doc "The names of the fields that are always present, when parameterType is record."; providerCapabilities -> PolicyInformationProviderCapabilities map @length(0,20).

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Create two policy engines with CreatePolicyEngine (the fixture creates two so the listing returns a page with more than one element).
3. Call ListPolicyEngines (GET /policy-engines) with a maxResults inside the modeled range 1-100.
4. For each element of policyEngines, read policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities["BedrockGuardrails::ContentFilter"].outputType.required and compare it element-by-element against the provider's declared order: AWS yields VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS; the emulator yields HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE (ascending alphabetical).
5. Do the same for providerCapabilities["BedrockGuardrails::SensitiveInformation"].outputType.required - the emulator's list is alphabetically sorted (AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER at indices 2-4) where the provider's order puts CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME there, and the divergence continues to the end of the 31-element list.
6. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 from the simparity-wire-aws-v1 corpus to confirm the fix: the step must pass with no $.policyEngines[...].policyInformationProviderConfiguration.*.providerCapabilities.*.outputType.required[*] mismatches.
