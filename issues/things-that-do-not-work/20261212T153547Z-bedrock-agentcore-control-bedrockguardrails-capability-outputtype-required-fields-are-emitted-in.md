Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_fad5fcecce"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_fad5fcecce"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_82c89ab3f7"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_82c89ab3f7"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 0cf447ed4b3382ab9319e42c1b35692a590d750e

# BedrockGuardrails capability outputType.required fields are emitted in alphabetical sequence, not provider order

> _Note: this issue was identified against the code base at commit `0cf447ed4b3382ab9319e42c1b35692a590d750e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
ONE net-new cause on bedrock-agentcore-control (the only divergence cluster in this replay that the report leaves unowned and unblocked).

Cause 1 of 1: ListPolicyEngines serializes each provider capability's `outputType.required` list in ascending alphabetical order of the field name instead of the provider's own declared field order.

AWS: Smithy (com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl): ListPolicyEngines returns `policyEngines`, a list of `PolicyEngine`; `PolicyEngine.policyInformationProviderConfiguration` is a map of `PolicyInformationProviderConfiguration`, which carries `providerCapabilities`, a map of `PolicyInformationProviderCapability`. `PolicyInformationProviderCapability.outputType` is @required and targets the structure `PolicyInformationProviderParameterType`, whose member `required` targets `PolicyInformationProviderRequiredFields` - shape type `list` of `String`, @length(min 0, max 35), documented "The names of the fields that are always present, when parameterType is record." It is a LIST, not a set: it carries no @uniqueItems and no set semantics, so element order is part of the modeled wire value, and for a built-in provider it is a fixed property of that provider's capability definition. The sibling member `argumentTypes` is documented "The types of the arguments that the check takes, IN ORDER", confirming that ordering in this closure is meaningful rather than incidental. The model does not enumerate the field names themselves, so for the concrete order this is recorded behavior only: for the built-in `BedrockGuardrails` provider the recording shows `BedrockGuardrails::ContentFilter`.outputType.required as VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS (the guardrail content-filter category order), and `BedrockGuardrails::SensitiveInformation`.outputType.required as a 31-element PII-entity list whose indices 2-4 are CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME. Status 200, no error code and no error message are involved: this is a 200 body-value divergence.

Emulator: status 200, the map is present and the field SET is correct, but every capability's `outputType.required` is emitted in ascending alphabetical order. For `BedrockGuardrails::ContentFilter` the emulator answers HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE - all five positions mismatch. For `BedrockGuardrails::SensitiveInformation` the re-sort shows from index 2 onward (AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER where CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME are expected) and continues through index 30; indices 0-1 coincide under both orderings. The same mismatch set is reported for every engine the page returns (both engines in the fixture's page). Hypothesis: the projection derives the required-field names from a sorted/alphabetically-keyed container (e.g. a BTreeMap over the capability's `fields` map, or an explicit sort of the key set) instead of carrying the provider definition's ordered field sequence to the wire.

Why: `required` is a modeled list, so every generated SDK deserializes it positionally into an ordered list. A client reading index 0 of ContentFilter's required fields gets HATE where AWS gives VIOLENCE, and any equality check, snapshot, signature or hash computed over a capability's ordered required-field list disagrees with the same capability read from a real account - even though the emulator holds the right set of names. Capability discovery driven off ListPolicyEngines therefore cannot be compared against AWS.

Fix: the ListPolicyEngines handler's response projection for `PolicyInformationProviderCapability.outputType` - the builder that materialises `PolicyInformationProviderParameterType.required` from the built-in provider's capability definitions. The required-field names must be held as an ordered sequence and serialized in that order rather than derived from a sorted key set, and the same ordered value must be used by the single-engine read paths so list and get agree.

Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (ListPolicyEngines, verdict mismatch, expected 200 / actual 200).

Related-but-not-covering, named per instruction because the replay reports this cluster with NO owner (owned_by is empty) while these open issues exist:
- 20261212T101018Z-bedrock-agentcore-control-listpolicyengines-reorders-provider-capability-outputtype-required-lists.md describes this same ordering fault and cites the same fixture/step, but the replay does not resolve it as this cluster's owner: its recorded Issue-Key lines are pinned to per-run generated engine names (sim2real_pgsize_a_88027d9725 / sim2real_pgsize_b_246b39210b), whereas this run's page carries sim2real_pgsize_a_fad5fcecce / sim2real_pgsize_b_82c89ab3f7. Those generated names are per-run values and are not part of the requirement, so if a fixer treats that issue as the owner the key will keep failing to match; the stable key is fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6 recorded here. Fixing either closes both.
- 20261210T230807Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md, 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md and 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md all concern `policyInformationProviderConfiguration` being MISSING or dropped from the projection. The map is now emitted, so none of them covers element ORDER inside the capabilities, and a fix validated through any of them would never re-run this step.
- 20261211T204946Z-bedrock-agentcore-control-listpolicyengines-page-projection-sorts-providercapabilities-entity-lists-and.md and 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md are about providerCapabilities ENTITY lists / a foreign provider url and carry different replay keys.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 100 fixtures replayed, 729 steps (595 passed, 130 mismatched, 4 blocked), score 81.6%, 69 divergence clusters. 68 of those clusters carry an owning open issue; this is the only cluster with owned_by empty and stub_path empty.

Fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, service bedrock-agentcore-control, operation ListPolicyEngines, verdict mismatch, expected_status 200, actual_status 200 (no HTTP status, error code or error message diverges - the divergence is entirely in the 200 body):

  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::ContentFilter".outputType.required[0]: value_mismatch (expected 'VIOLENCE', got 'HATE')
  ...required[1]: value_mismatch (expected 'HATE', got 'INSULTS')
  ...required[2]: value_mismatch (expected 'SEXUAL', got 'MISCONDUCT')
  ...required[3]: value_mismatch (expected 'MISCONDUCT', got 'SEXUAL')
  ...required[4]: value_mismatch (expected 'INSULTS', got 'VIOLENCE')

  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::SensitiveInformation".outputType.required[2]: value_mismatch (expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY')
  ...required[3]: value_mismatch (expected 'EMAIL', got 'AWS_SECRET_KEY')
  ...required[4]: value_mismatch (expected 'NAME', got 'CA_HEALTH_NUMBER')
  ...and every remaining index through required[30] of that list is reported mismatched by the same re-sort.

The cluster's divergence key reports the identical set of mismatched paths for the second engine in the same page.

The engine names in those paths (this run: sim2real_pgsize_a_fad5fcecce, sim2real_pgsize_b_82c89ab3f7) and their 10-character id suffixes are per-run generated values and are NOT part of the requirement. The requirement is that, for every engine returned, each capability's outputType.required list is serialized in the provider's declared field order. The emulator's observed order is exactly ascending alphabetical for both capabilities while the field set matches, which identifies one ordering defect rather than per-field wrong values.

Model basis (smithy_query on services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json): PolicyInformationProviderCapability.outputType @required -> PolicyInformationProviderParameterType; PolicyInformationProviderParameterType.required -> PolicyInformationProviderRequiredFields, type list, member String, @length(0,35), doc "The names of the fields that are always present, when parameterType is record."; sibling PolicyInformationProviderCapability.argumentTypes doc "The types of the arguments that the check takes, in order."

## Steps to Reproduce
1. Boot the emulator built from this checkout (data listener reachable, /__admin/health 200).
2. Create two policy engines with CreatePolicyEngine so the listing returns a page with more than one element.
3. Call ListPolicyEngines (GET /policy-engines) with a maxResults inside the modeled range.
4. For each element of policyEngines, read policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities["BedrockGuardrails::ContentFilter"].outputType.required and compare element by element with the provider's declared order: AWS yields VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS; the emulator yields HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE (ascending alphabetical).
5. Do the same for providerCapabilities["BedrockGuardrails::SensitiveInformation"].outputType.required: the emulator's list is alphabetically sorted (AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER at indices 2-4) where the provider's order puts CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, and the divergence continues to the end of the 31-element list.
6. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 from simparity-wire-aws-v1 to confirm the fix: the step must pass with no $.policyEngines[...].policyInformationProviderConfiguration.*.providerCapabilities.*.outputType.required[*] mismatch, for every engine in the page and independently of the per-run engine names.
