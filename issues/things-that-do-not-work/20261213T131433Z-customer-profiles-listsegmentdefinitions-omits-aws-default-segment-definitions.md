Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-segment-definition-created-at-as-epoch-seconds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-segment-definition-created-at-as-epoch-seconds customer-profiles-segment-definition-list-membership-and-delete customer-profiles-segment-definition-delete-lifecycle
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*].SegmentDefinitionArn
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*].SegmentDefinitionName
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: eef3ff66614dfcae5a8301dbb202c4b3e9dcee84

# customer-profiles ListSegmentDefinitions omits AWS default segment definitions and keeps deleted ones

> _Note: this issue was identified against the code base at commit `eef3ff66614dfcae5a8301dbb202c4b3e9dcee84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSegmentDefinitions

## Description
ListSegmentDefinitions returns the wrong set of definitions for a domain: it never contains the built-in definitions AWS provisions with a domain, and it still contains a definition that has been deleted. The shared fault is the segment-definition state behind this listing — it is populated only from explicit CreateSegmentDefinition calls and is not pruned on delete. 3 causes.

Cause 1 of 3: the built-in `_default_*` segment definitions are absent from the listing.
AWS: Smithy ListSegmentDefinitions — GET /domains/{DomainName}/segment-definitions, output Items -> SegmentDefinitionsList, paginated (MaxResults -> MaxSize500 @range 1..500). The existence of the built-ins is recorded behavior only: the recording shows a domain's listing containing, besides the caller's own definition, a set of service-provisioned CLASSIC definitions whose SegmentDefinitionName begins with `_default_` (the recorded ones are _default_lifetime_value_high, _default_lifetime_value_low, _default_lifetime_value_medium and _default_repeat_caller), each carrying a DisplayName and a Description written by the service, a SegmentDefinitionArn of the form arn:aws:profile:<region>:<account>:domains/<DomainName>/segment-definitions/<SegmentDefinitionName>, SegmentType CLASSIC, Tags {} and a CreatedAt. Region, account and domain in the ARN and the timestamp are per-environment; the names, DisplayNames, Descriptions and SegmentType are not.
Emulator: the listing contains only the definition the fixture created, so the first recorded item position holds the caller's definition and every further recorded item is absent.
Why: a client enumerating a domain's segments to pick or display one sees none of the standard segments AWS ships, so a flow that reads a `_default_*` definition (or counts segments, or pages over them) behaves differently against the emulator; the paging contract is also exercised on a shorter list than AWS returns.
Fix: the customer-profiles segment-definition state — a domain must be seeded with the service's built-in definitions at CreateDomain time (and GetSegmentDefinition/ListSegmentDefinitions must read them) rather than starting empty.
Traces: customer-profiles-segment-definition-created-at-as-epoch-seconds#task#4.

Cause 2 of 3: the same omission on a second domain and listing path, including after a delete.
AWS: same operation and rule as cause 1; the recording for this fixture shows the four `_default_*` CLASSIC definitions in the listing for a freshly created domain alongside the caller's definition, both before (task#5) and after (task#11) the fixture's own segment work.
Emulator: again only the caller's definition is returned at the first position and the recorded built-ins are missing, confirming the gap is in the domain's seeded state and not in one call site.
Why: as cause 1 — every consumer of the listing sees an incomplete catalog, and it stays incomplete across the domain's lifetime.
Fix: same component (seeded segment-definition state per domain); this cause is listed separately because it is its own cluster and must be re-replayed on its own key.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#5 (cluster also covers task#11).

Cause 3 of 3: a deleted segment definition is still returned by the listing.
AWS: Smithy DeleteSegmentDefinition — DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}, @idempotent, output Message; after it succeeds the definition is gone, and the recording shows the subsequent ListSegmentDefinitions for that domain returning no Items at all.
Emulator: ListSegmentDefinitions still returns the deleted definition (name, DisplayName, Description, ARN, CreatedAt, Tags, SegmentType) as Items[0].
Why: a client that deletes a segment and then re-lists to confirm sees it still present, so cleanup loops never terminate and a re-create of the same name collides with a resource AWS considers gone.
Fix: DeleteSegmentDefinition must remove the definition from the customer-profiles segment-definition state that ListSegmentDefinitions reads. Note that open issue 20261213T080551Z-customer-profiles-deletesegmentdefinition-stub.md covers DeleteSegmentDefinition being an unimplemented scaffold; it does NOT carry this replay key, and whoever implements the operation must also make this listing (and GetSegmentDefinition, see 20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md) stop reporting the deleted definition.
Traces: customer-profiles-segment-definition-delete-lifecycle#task#8.

## Evidence
Cause 1 — fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#4, operation ListSegmentDefinitions: status 200 == 200; $.Items[0].SegmentDefinitionName expected '_default_lifetime_value_high', got the caller's definition name; $.Items[0].DisplayName expected 'High lifetime value', got 'Profiles with last name Roe'; $.Items[0].Description expected 'Customers whose total order value meets or exceeds the high lifetime value threshold.', got none; $.Items[0].SegmentDefinitionArn expected .../segment-definitions/_default_lifetime_value_high, got .../segment-definitions/<caller's name>; $.Items[1]..$.Items[4] expected (_default_lifetime_value_low, _default_lifetime_value_medium, _default_repeat_caller, ... each SegmentType CLASSIC, Tags {}), got none.
Cause 2 — fixture customer-profiles-segment-definition-list-membership-and-delete, step task#5 (cluster also task#11), operation ListSegmentDefinitions: status 200 == 200; $.Items[0] expected the _default_lifetime_value_high entry, got the caller's definition; $.Items[1]..$.Items[3] expected the remaining _default_* entries, got none.
Cause 3 — fixture customer-profiles-segment-definition-delete-lifecycle, step task#8, operation ListSegmentDefinitions: status 200 == 200; $.Items[0] expected absent, got the previously deleted definition (SegmentDefinitionName/DisplayName/Description/SegmentDefinitionArn/CreatedAt/Tags/SegmentType present).
Model basis: Smithy ListSegmentDefinitions output Items -> SegmentDefinitionsList, paginated {items: Items, pageSize: MaxResults -> MaxSize500 @range 1..500}; DeleteSegmentDefinition DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName} @idempotent. Specific domain names, ARN account/region and CreatedAt epoch values quoted above are per-run values filling the templates, not requirements.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateDomain, CreateSegmentDefinition, then GET /domains/{domain}/segment-definitions — AWS's Items also contain the service's `_default_*` CLASSIC definitions with their DisplayName/Description; the emulator returns only the created one. Fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#4.
3. Cause 2: same check on a second domain, before and after the fixture's segment work. Fixture customer-profiles-segment-definition-list-membership-and-delete, step task#5.
4. Cause 3: CreateSegmentDefinition, DELETE /domains/{domain}/segment-definitions/{name}, then GET /domains/{domain}/segment-definitions — AWS returns no Items; the emulator still returns the deleted definition. Fixture customer-profiles-segment-definition-delete-lifecycle, step task#8.
