Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Related: 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: c62466f31b8038bf34eb3554f35ab000a8992989

# customer-profiles ListCalculatedAttributeDefinitions returns an incomplete standard attribute catalog with wrong DisplayName and no Description

> _Note: this issue was identified against the code base at commit `c62466f31b8038bf34eb3554f35ab000a8992989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
ListCalculatedAttributeDefinitions answers 200 but its Items list does not match the standard (service-provided) calculated-attribute catalog AWS returns for a domain: most of the catalog is absent, and the entries that are present carry the internal attribute name in DisplayName and no Description at all. 1 cause.

Cause 1 of 1: the seeded catalog of standard calculated attribute definitions is incomplete and its items' display metadata is not populated.
AWS: Smithy: ListCalculatedAttributeDefinitions GET /domains/{DomainName}/calculated-attributes, output Items -> CalculatedAttributeDefinitionsList of ListCalculatedAttributeDefinitionItem {CalculatedAttributeName (typeName, @length 1-255, @pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$), DisplayName (displayName, @length 1-255, @pattern ^[a-zA-Z_][a-zA-Z_0-9-\s]*$), Description (sensitiveText, @length 1-1000), CreatedAt, LastUpdatedAt, Status (ReadinessStatus), Tags (TagMap)}; errors BadRequestException 400, ResourceNotFoundException 404, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500. The composition of the standard catalog is recorded behavior only: the recording shows that AWS seeds every domain with the full set of underscore-prefixed service-defined calculated attributes (52 items in the recorded listing, e.g. _asset_last_occurrence, _assets_count, _assets_name_first_occurrence, _assets_name_last_occurrence, _assets_price_average, _assets_price_sum, _average_call_duration, _average_hold_time, ...), each returned with Status COMPLETED, Tags {}, timestamps, a human-readable DisplayName distinct from the attribute name (CalculatedAttributeName _asset_last_occurrence -> DisplayName "Last asset purchased date"; _assets_count -> "Count of assets"; _assets_name_first_occurrence -> "First asset name"; _assets_name_last_occurrence -> "Last asset name"; _assets_price_average -> "Average asset price"; _assets_price_sum -> "Total asset price"; _average_call_duration -> "Customer's average call duration"; _average_hold_time -> "Customer's average hold time"), and a sentence-form Description of what the attribute computes (e.g. "Returns the count of assets for a customer.", "Returns customer's average call duration for voice calls."). Customer-created definitions appear in the same listing alongside the standard ones.
Emulator: 200, but the listing holds only a handful of standard entries followed by the customer-created definition: at the index where AWS returns the standard attribute _assets_price_sum the emulator returns the customer-created definition instead, and every index beyond it (the remainder of the standard catalog, including _average_call_duration and _average_hold_time) is absent. For the standard entries it does return, Description is missing entirely and DisplayName is set to the attribute's own internal name rather than its human-readable label (DisplayName '_asset_last_occurrence' instead of 'Last asset purchased date', '_assets_count' instead of 'Count of assets', '_assets_name_first_occurrence' instead of 'First asset name', '_assets_name_last_occurrence' instead of 'Last asset name', '_assets_price_average' instead of 'Average asset price').
Why: a client that lists the domain's calculated attributes to discover which service-defined metrics it may read (or to render a picker of them) sees only a fraction of the catalog and concludes the rest do not exist on the domain, so a later GetCalculatedAttributeForProfile against a standard attribute it never saw listed is unreachable through discovery. Where entries do exist, the UI-facing fields are wrong: DisplayName repeats the machine name and Description is null, so any listing rendered from the response is unlabelled and undocumented. Note that a separate open issue, 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md, covers only the missing Tags member on a customer-created item of this same listing; it does not cover the catalog's contents, its DisplayName values or its Description member.
Fix: the domain state that seeds the standard calculated-attribute catalog at CreateDomain (it must carry the complete set of service-defined definitions, each with its own display name and description), plus the ListCalculatedAttributeDefinitions handler's item projection, which must emit DisplayName and Description from that seeded metadata instead of falling back to the attribute name and omitting the description.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
Cluster service=customer-profiles|ListCalculatedAttributeDefinitions|status=200->200, verdict mismatch, fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds step task#5; status matched (expected 200, got 200), the body diverged on 58 JSON paths.

Missing descriptions (expected a sentence, got None): $.Items[1].Description "Returns purchase date of the customer's last asset.", $.Items[2].Description 'Returns the count of assets for a customer.', $.Items[3].Description "Returns name of the customer's first asset", $.Items[4].Description "Returns name of the customer's last asset.", $.Items[5].Description "Returns customer's average asset price.", $.Items[6].Description "Returns customer's total asset price.".

DisplayName value_mismatch (expected human-readable label, got the internal attribute name): $.Items[1].DisplayName expected 'Last asset purchased date', got '_asset_last_occurrence'; $.Items[2].DisplayName expected 'Count of assets', got '_assets_count'; $.Items[3].DisplayName expected 'First asset name', got '_assets_name_first_occurrence'; $.Items[4].DisplayName expected 'Last asset name', got '_assets_name_last_occurrence'; $.Items[5].DisplayName expected 'Average asset price', got '_assets_price_average'.

Catalog truncated / mis-ordered: $.Items[6].CalculatedAttributeName expected '_assets_price_sum', got the customer-created definition (DisplayName expected 'Total asset price', got the customer definition's display name). $.Items[7] through $.Items[51] are missing entirely (expected None, got nothing) - e.g. $.Items[7] expected {CalculatedAttributeName '_average_call_duration', DisplayName "Customer's average call duration", Description "Returns customer's average call duration for voice calls.", Status 'COMPLETED', Tags {}, CreatedAt/LastUpdatedAt shaped-not-asserted} and $.Items[8] expected {CalculatedAttributeName '_average_hold_time', DisplayName "Customer's average hold time", Description "Returns customer's average hold time for voice calls.", Status 'COMPLETED', Tags {}}.

The literal names, labels and descriptions above are the catalog's fixed text; the customer-created definition's name and the timestamps are per-run values and are not requirements. Model basis: ListCalculatedAttributeDefinitionItem.DisplayName (@length 1-255, @pattern ^[a-zA-Z_][a-zA-Z_0-9-\s]*$) and .Description (sensitiveText, @length 1-1000) are both modeled members of the listing item; the catalog's membership is recorded behavior only. This cluster is NOT owned by any open issue (owned_by empty) and is not blocked by an unimplemented-operation stub.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. CreateDomain, then create one calculated attribute definition on it (PUT /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}).
3. GET /domains/{DomainName}/calculated-attributes (ListCalculatedAttributeDefinitions).
4. Observe: the response lists only a few of the service-defined underscore-prefixed standard calculated attributes before the customer-created one, and none of the remaining standard catalog (_assets_price_sum, _average_call_duration, _average_hold_time and the rest, 45 items in the recording) appears.
5. Observe on the standard entries that are listed: Description is absent and DisplayName equals the CalculatedAttributeName (e.g. '_assets_count') instead of the human-readable label ('Count of assets').
6. Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5.
