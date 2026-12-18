Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: HIGH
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
Issue-Commit: 14520690c50009f59fcd56dc8511d350811eb9ca

# customer-profiles ListCalculatedAttributeDefinitions serves an incomplete catalog of AWS built-in calculated attributes

> _Note: this issue was identified against the code base at commit `14520690c50009f59fcd56dc8511d350811eb9ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
ListCalculatedAttributeDefinitions returns the wrong set of definitions for a domain: only the leading part of the set of built-in calculated attribute definitions AWS provisions with every domain is present, so the listing stops after a handful of built-ins and the caller's own definition, and every further service-provided definition is absent. 1 cause.

Cause 1 of 1: the domain's built-in (`_`-prefixed) calculated attribute definitions are only partially seeded, so the listing is truncated and every item position past the seeded prefix is shifted or missing.
AWS: Smithy ListCalculatedAttributeDefinitions — GET /domains/{DomainName}/calculated-attributes, output Items -> CalculatedAttributeDefinitionsList (member ListCalculatedAttributeDefinitionItem: CalculatedAttributeName @pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$, DisplayName, Description, CreatedAt, LastUpdatedAt, Status -> ReadinessStatus, Tags), MaxResults -> maxSize100 @range 1..100. The existence and content of the built-ins is recorded behavior only: the recording shows a domain's listing containing, besides the caller's own definition, a long set of service-provisioned definitions whose CalculatedAttributeName begins with `_` (recorded ones include _call_count, _campaign_email_delivery_count, _campaign_email_last_open, _campaign_email_open_count, _campaign_sms_delivery_count, _campaign_sms_last_stop and further `_`-prefixed entries, ~50 items in all), each carrying the service's own DisplayName (e.g. 'Call count' for _call_count, 'Email delivery count' for _campaign_email_delivery_count) and Description (e.g. 'Returns the number of distinct calls a customer has made within the configured time range.' for _call_count), Status COMPLETED, Tags {} and a CreatedAt/LastUpdatedAt. The names, DisplayNames, Descriptions and Status are the service's; the timestamps are per-environment and are not a requirement.
Emulator: the listing holds only the first nine built-in definitions plus the definition the fixture created, so the tenth recorded item position (expected CalculatedAttributeName '_call_count', DisplayName 'Call count', with its Description) instead holds the caller's definition ('sim2real-probe-lastname-count-...', DisplayName 'Visits with a last name', no Description), and every recorded item after it is absent entirely.
Why: a client enumerating a domain's calculated attributes to pick, display or compute one sees an incomplete catalog — any flow that reads a built-in such as _campaign_email_open_count finds nothing, counts of a domain's calculated attributes are short, and the pagination contract (MaxResults 1..100, NextToken) is exercised against a far shorter list than AWS returns, so a page boundary AWS reports is never reached.
Fix: the customer-profiles calculated-attribute-definition state — the per-domain seeding performed at CreateDomain must contain the service's full set of built-in definitions (name, DisplayName, Description, Status, Tags) that ListCalculatedAttributeDefinitions (and GetCalculatedAttributeDefinition) read, not a truncated prefix of it. Note that open issue 20261213T131433Z-customer-profiles-listsegmentdefinitions-omits-aws-default-segment-definitions.md reports the same class of gap for segment definitions and 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md covers omitted modeled output members; neither carries this operation's replay key and neither covers this listing.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
Cause 1 — fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, operation ListCalculatedAttributeDefinitions: status 200 == 200, body diverges. $.Items[9].CalculatedAttributeName expected '_call_count', got the caller's own definition name; $.Items[9].DisplayName expected 'Call count', got 'Visits with a last name'; $.Items[9].Description expected 'Returns the number of distinct calls a customer has made within the configured time range.', got none. $.Items[10] expected {CalculatedAttributeName '_campaign_email_delivery_count', DisplayName 'Email delivery count', Description 'Returns the number of times emails were delivered to a customer.', Status 'COMPLETED', Tags {}, CreatedAt/LastUpdatedAt shaped-not-asserted}, got none; likewise $.Items[11] (_campaign_email_last_open / 'Last email open date'), $.Items[12] (_campaign_email_open_count / 'Email open count'), $.Items[13] (_campaign_sms_delivery_count / 'SMS delivered count'), $.Items[14] (_campaign_sms_last_stop / 'Last SMS blocked date') and every further recorded position through $.Items[51] — all expected present, all got none. The emulator therefore serves 10 items where the recording has ~52.
Model basis: Smithy ListCalculatedAttributeDefinitions — GET /domains/{DomainName}/calculated-attributes, code 200, output Items -> CalculatedAttributeDefinitionsList, NextToken -> token @length 1..1024, input MaxResults -> maxSize100 @range 1..100, errors BadRequestException(400)/ResourceNotFoundException(404)/AccessDeniedException(403)/ThrottlingException(429)/InternalServerException(500); item shape ListCalculatedAttributeDefinitionItem carries CalculatedAttributeName, DisplayName, Description, CreatedAt, LastUpdatedAt, UseHistoricalData, Status, Tags. The specific domain name and the epoch CreatedAt/LastUpdatedAt values in the recording are per-run values filling the template, not requirements.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. CreateDomain, CreateCalculatedAttributeDefinition for one caller-owned attribute, then GET /domains/{domain}/calculated-attributes.
3. AWS's Items contain the service's full built-in `_`-prefixed catalog (_call_count, _campaign_email_delivery_count, _campaign_email_last_open, _campaign_email_open_count, _campaign_sms_delivery_count, _campaign_sms_last_stop, ... each with the service's DisplayName/Description, Status COMPLETED, Tags {}) alongside the caller's definition; the emulator returns only the first nine built-ins plus the caller's definition, so item position 9 onward diverges.
4. Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5.
