Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-list-instance-type-details
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-list-instance-type-details opensearch-catalog-describe-reserved-instance-offerings
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef

# opensearch ListInstanceTypeDetails and DescribeReservedInstanceOfferings serve synthesized catalog rows instead of AWS's published ones

> _Note: this issue was identified against the code base at commit `f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
Both read-only catalogs the opensearch surface publishes — the per-engine-version instance-type catalog and the reserved-instance offering catalog — are generated rather than reproducing the rows AWS serves, so the membership, the per-row attributes and the ordering all diverge. 5 causes.

Cause 1 of 5: ListInstanceTypeDetails for an engine version lists the wrong instance types and the wrong roles.
  AWS: Smithy: ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, code 200, output InstanceTypeDetails (list of InstanceTypeDetails: InstanceType, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones), paginated by MaxResults/NextToken. Recorded behavior only for the catalog contents: for a given EngineVersion AWS returns a fixed set of '<family>.<size>.search' types in a fixed order, each with the InstanceRole list that type actually supports (e.g. ['data'], ['data','master'], ['data','master','coordinator'], ['ultrawarm']).
  Emulator: at the same list positions it serves different instance types entirely, and for types it does serve it reports a different InstanceRole set (a type AWS lists as ['data','master','coordinator'] comes back ['data','master'], and vice versa). The replay flags ~60 of the first ~90 rows of the page.
  Why: a client that enumerates supported instance types for a version to validate or to populate a chooser offers types the service does not support for that version, omits types it does, and mis-reports which node roles a type can fill — so a subsequent CreateDomain/UpdateDomainConfig built from that list is refused.
  Fix: the opensearch instance-type catalog data behind the ListInstanceTypeDetails handler (the per-engine-version table and its role attribution), not the serializer.
  Traces: opensearch-catalog-list-instance-type-details#task#1 (5 affected steps).

Cause 2 of 5: the same divergence on the DomainName-scoped read.
  AWS: same operation with domainName/retrieveAZs set returns the domain-scoped catalog in AWS's order.
  Emulator: a different, again-generated row set (indices 0..85 flagged).
  Why: as cause 1, for the domain-scoped form clients use when sizing an existing domain.
  Fix: same catalog table.
  Traces: opensearch-catalog-list-instance-type-details#task#6.

Cause 3 of 5: the same divergence when AdvancedSecurityEnabled is false for the version/domain.
  AWS: rows carry AdvancedSecurityEnabled false but the same type membership and roles.
  Emulator: rows again name different types and roles (indices 0..89 flagged over 6 steps).
  Why: as cause 1.
  Fix: same catalog table.
  Traces: opensearch-catalog-list-instance-type-details#task#7.

Cause 4 of 5: the same divergence on the remaining paged reads of that catalog.
  AWS: subsequent pages continue AWS's catalog order.
  Emulator: generated rows again (indices 0..87 flagged over 3 steps).
  Why: as cause 1, and because the ordering differs a client that pages positionally never sees the same catalog AWS pages.
  Fix: same catalog table.
  Traces: opensearch-catalog-list-instance-type-details#task#13.

Cause 5 of 5: DescribeReservedInstanceOfferings publishes minted offerings instead of AWS's offering catalog.
  AWS: Smithy: DescribeReservedInstanceOfferings GET /2021-01-01/opensearch/reservedInstanceOfferings, code 200, output ReservedInstanceOfferings (ReservedInstanceOfferingId @pattern a 36-char UUID, InstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption, RecurringCharges), paginated. Recorded behavior only for the contents: AWS returns a fixed catalog of offerings, each offering id a real UUID bound to one (InstanceType, Duration, PaymentOption) combination with that combination's prices, in a fixed order.
  Emulator: every row at every index differs — the offering ids are minted (version-5-shaped UUIDs rather than the catalog's), and the InstanceType, Duration, PaymentOption, FixedPrice/UsagePrice and RecurringCharges attached to a given position are a generated combination. The whole page (index 0 through 1487+) is flagged.
  Why: a client that lists offerings to pick one and then calls PurchaseReservedInstanceOffering with that id is choosing from a price list the service never published, and the id it carries forward is not an offering AWS knows.
  Fix: the opensearch reserved-instance offering catalog data behind the DescribeReservedInstanceOfferings handler.
  Traces: opensearch-catalog-describe-reserved-instance-offerings#task#1.

Related open issue that does NOT cover these clusters: 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md (the or1/om2/or2/oi2 families being offered on every release, via DescribeInstanceTypeLimits).

## Evidence
Replay of trace set simparity-wire-aws-v1:
- opensearch-catalog-list-instance-type-details#task#1 — ListInstanceTypeDetails 200/200; '$.InstanceTypeDetails[1]: missing (expected InstanceType m7i.2xlarge.search, InstanceRole [data,master,coordinator]; got ultrawarm1.xlarge.search, InstanceRole [ultrawarm])', '[6]: expected r7i.12xlarge.search, got r5.12xlarge.search', '[9]: expected c7i.16xlarge.search InstanceRole [data,master], got c5.4xlarge.search InstanceRole [data,master,coordinator]', '[13]: expected i7i.4xlarge.search, got m5.24xlarge.search' — 60 indices in the cluster key. affected_count 5.
- opensearch-catalog-list-instance-type-details#task#6 — same operation, 54 indices flagged (expected m7i.2xlarge.search/r7i.12xlarge.search/c7i.16xlarge.search/i7i.4xlarge.search, got r4.2xlarge.search/r4.large.search/c4.xlarge.search/r3.xlarge.search).
- opensearch-catalog-list-instance-type-details#task#7 — 47 indices flagged, affected_count 6, same substitutions with AdvancedSecurityEnabled false.
- opensearch-catalog-list-instance-type-details#task#13 — 51 indices flagged, affected_count 3.
- opensearch-catalog-describe-reserved-instance-offerings#task#1 — DescribeReservedInstanceOfferings 200/200; '$.ReservedInstanceOfferings[0]: missing (expected ReservedInstanceOfferingId 00787c52-292d-465f-81d8-beb2fca1e90b, InstanceType c7i.xlarge.search, Duration 94608000, FixedPrice 3602.673, PaymentOption ALL_UPFRONT; got 0002502b-2194-514b-8318-652bc23750c4, oi2.16xlarge.search, FixedPrice 0.0, UsagePrice 2.6624, PaymentOption NO_UPFRONT)'; every index to [1487] flagged.
(The individual type names, ids and prices above are the recording's values; the requirement is catalog membership, per-row attributes and order, not any one literal.)

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. GET /2021-01-01/opensearch/instanceTypeDetails/<EngineVersion> as fixture opensearch-catalog-list-instance-type-details replays it (steps task#1, task#6, task#7, task#13 — plain, domain-scoped, security-disabled and later-page forms) and diff InstanceTypeDetails row-by-row against the recorded page: both the InstanceType at each index and the InstanceRole list diverge.
3. GET /2021-01-01/opensearch/reservedInstanceOfferings as fixture opensearch-catalog-describe-reserved-instance-offerings step task#1 replays it and diff ReservedInstanceOfferings: offering ids, instance types, durations, payment options and prices all differ from the recorded catalog.
