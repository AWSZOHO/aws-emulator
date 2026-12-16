Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_7492f9eefb"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_7492f9eefb"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_9a3e454676"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[*]
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_9a3e454676"].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::SensitiveInformation.outputType.required[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: e50b3054d189cddb50c7306ce3061c7ec6b69774

# Built-in BedrockGuardrails capability outputType.required lists are alphabetized in ListPolicyEngines page bodies

> _Note: this issue was identified against the code base at commit `e50b3054d189cddb50c7306ce3061c7ec6b69774`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
ONE net-new cause on bedrock-agentcore-control (the only one of the replay's 69 divergence clusters that the replay reports with NO owning issue and NO blocking stub).

Cause 1 of 1: the ListPolicyEngines page projection serializes each provider capability's `outputType.required` field-name list in ascending alphabetical order instead of the provider definition's own declared field order.

AWS: Smithy: ListPolicyEngines is GET /policy-engines, success code 200, output `ListPolicyEnginesResponse` with @required member `policyEngines` -> list `PolicyEngines` (@length 0..100) of `PolicyEngine`. `PolicyEngine.policyInformationProviderConfiguration` -> map `PolicyInformationProviderConfigurations` (@length 0..7), whose value `PolicyInformationProviderConfiguration` carries @required `providerCapabilities` -> map `PolicyInformationProviderCapabilities` (@length 0..20, key `PolicyInformationProviderCapabilityName`, value `PolicyInformationProviderCapability`). `PolicyInformationProviderCapability.outputType` is @required and targets `PolicyInformationProviderParameterType`, whose member `required` targets `PolicyInformationProviderRequiredFields` — a LIST shape (@length 0..35, member `String`) with NO @uniqueItems and no set semantics. Because it is modeled as an ordered list, element order is part of the wire value, and for a given built-in policy-information provider that order is stable. Beyond that the model states nothing about which names appear or in what sequence, so: recorded behavior only for the concrete sequence — the recording shows the built-in `BedrockGuardrails` provider's own category order per capability, e.g. `BedrockGuardrails::ContentFilter` -> VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS, and `BedrockGuardrails::SensitiveInformation` -> a 31-element PII-entity order whose indices 2..4 are CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME. The recorded response is 200 with no error code and no error message, so no message template is at issue here; this is purely a 200 body-value divergence.

Emulator: status 200 and the configuration map is present, but every capability's `outputType.required` comes back sorted ascending by field name. For `BedrockGuardrails::ContentFilter` all five positions mismatch — HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE where VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS is expected. For `BedrockGuardrails::SensitiveInformation` indices 0 and 1 coincide under both orderings and every index from 2 through 30 mismatches — AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER at indices 2..4 where CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME is expected. The same mismatched path set is reported for every engine the page returns (both engines in the fixture's page). The field SET is correct; only the sequence differs, and the emulator's sequence is exactly ascending alphabetical — which is what identifies one ordering defect rather than per-field wrong values. Hypothesis: the required-field names are materialized from an alphabetically-keyed container (a BTreeMap/BTreeSet over the record's `fields`, or an explicit sort of the names) rather than from an ordered sequence carried through from the provider definition.

Why: `required` is a modeled list, so an SDK deserializes it positionally into an ordered list. A client that reads a capability's required result fields by index, renders them in order, or compares/hashes the ordered list against the capability definition it obtained from a real account gets a different answer from the emulator: index 0 of ContentFilter's required fields is HATE where AWS says VIOLENCE. Capability discovery, snapshot assertions and signatures computed over ListPolicyEngines therefore disagree with AWS even though the emulator holds the right field set.

Fix: the ListPolicyEngines handler's response projection for `PolicyInformationProviderCapability.outputType` — the builder that materializes `PolicyInformationProviderParameterType.required` for the built-in provider's capability definitions. Store the required-field names as an ordered sequence in the provider-definition state and serialize them in that order, instead of deriving them from a sorted key set; the single-engine read paths must use the same ordered value so list and get agree.

Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (cluster representative; affected_count=1).

Related-but-not-covering, named per instruction: the open issues 20261212T101018Z-bedrock-agentcore-control-listpolicyengines-reorders-provider-capability-outputtype-required-lists.md, 20261211T204946Z-bedrock-agentcore-control-listpolicyengines-page-projection-sorts-providercapabilities-entity-lists-and.md and 20261211T173629Z-bedrock-agentcore-control-policyengine-providercapabilities-entity-lists-are-sorted-alphabetically-instead.md describe this same ordering fault, and 20261210T230807Z-bedrock-agentcore-control-policy-engine-and-summary-list-projections-lose-modeled.md / 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md / 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md cover the earlier state in which the configuration map was absent entirely (the map is now emitted). None of them OWNS this cluster's replay key: this run's replay reports owned_by=[] for it, because those issues' recorded keys embed the per-run generated engine names (e.g. sim2real_pgsize_a_88027d9725) while this run generated sim2real_pgsize_a_7492f9eefb, so the key never joins. The fault is consequently still live and still unexercised by any owning pointer, which is why it is filed again here with this run's binding; a fixer should close it together with those issues and must not treat a pass of any of them as covering this step.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 100 fixtures replayed, 729 steps (595 passed, 130 mismatched, 0 errored, 4 blocked), score 81.6%, 69 divergence clusters — 68 carry an owning issue, 0 carry a blocking stub, and this is the single unowned one.

Fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, service bedrock-agentcore-control, operation ListPolicyEngines, verdict mismatch, expected status 200, actual status 200 (no error code or message involved).

Divergence key: service=bedrock-agentcore-control|ListPolicyEngines|status=200->200|keys=$.policyEngines[name=...].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities.BedrockGuardrails::ContentFilter.outputType.required[0..4], ...BedrockGuardrails::SensitiveInformation.outputType.required[2..30], for BOTH engines in the page.

Reported detail:
  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::ContentFilter".outputType.required[0]: value_mismatch (expected 'VIOLENCE', got 'HATE')
  ...required[1]: value_mismatch (expected 'HATE', got 'INSULTS')
  ...required[2]: value_mismatch (expected 'SEXUAL', got 'MISCONDUCT')
  ...required[3]: value_mismatch (expected 'MISCONDUCT', got 'SEXUAL')
  ...required[4]: value_mismatch (expected 'INSULTS', got 'VIOLENCE')
  $.policyEngines[name=<engine-a>].policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities."BedrockGuardrails::SensitiveInformation".outputType.required[2]: value_mismatch (expected 'CREDIT_DEBIT_CARD_NUMBER', got 'AWS_ACCESS_KEY')
  ...required[3]: value_mismatch (expected 'EMAIL', got 'AWS_SECRET_KEY')
  ...required[4]: value_mismatch (expected 'NAME', got 'CA_HEALTH_NUMBER')
  ...and every remaining index through required[30] of that list, by the same re-sort (indices 0-1 coincide under both orderings).
  The identical mismatched path set is reported for the second engine of the same page.

Not part of the requirement: the engine names in those paths and their 10-character id suffixes are generated per run (this run: sim2real_pgsize_a_7492f9eefb / sim2real_pgsize_b_9a3e454676), as are hosts, ports and timestamps. The requirement is that, for every engine returned, each capability's outputType.required list is serialized in the provider's declared field order and not alphabetically.

Model basis used: smithy_query operation=ListPolicyEngines and closure=ListPolicyEngines on services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json — PolicyInformationProviderCapability.outputType @required -> PolicyInformationProviderParameterType; PolicyInformationProviderParameterType.required -> PolicyInformationProviderRequiredFields {type: list, length 0..35, member String} with no uniqueItems; providerCapabilities -> PolicyInformationProviderCapabilities {type: map, length 0..20}; http {method: GET, uri: /policy-engines, code: 200}; errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400 (none expected here).

## Steps to Reproduce
1. Boot the emulator built from this checkout (data listener up, /__admin/health 200).
2. Create two policy engines with CreatePolicyEngine, each configured with the built-in BedrockGuardrails policy-information provider (the fixture creates two so the listing returns a multi-element page).
3. Call ListPolicyEngines (GET /policy-engines) with maxResults inside the modeled range 1..100.
4. For each element of policyEngines, read policyInformationProviderConfiguration.BedrockGuardrails.providerCapabilities["BedrockGuardrails::ContentFilter"].outputType.required and compare element by element with the provider's declared order: AWS yields VIOLENCE, HATE, SEXUAL, MISCONDUCT, INSULTS; the emulator yields HATE, INSULTS, MISCONDUCT, SEXUAL, VIOLENCE (ascending alphabetical).
5. Do the same for providerCapabilities["BedrockGuardrails::SensitiveInformation"].outputType.required: the emulator places AWS_ACCESS_KEY, AWS_SECRET_KEY, CA_HEALTH_NUMBER at indices 2..4 where the provider's order has CREDIT_DEBIT_CARD_NUMBER, EMAIL, NAME, and the divergence continues to the end of the 31-element list.
6. Check the single-engine read path (GetPolicyEngine / the same engine fetched directly) returns the identical ordered list, so list and get agree after the fix.
7. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 from the simparity-wire-aws-v1 corpus to confirm: the step must pass with no $.policyEngines[...].policyInformationProviderConfiguration.*.providerCapabilities.*.outputType.required[*] mismatches.
