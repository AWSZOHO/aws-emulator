Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-engine-version-and-instance-catalog opensearch-domain-version-capacity-and-software-update-management
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: es|DescribeInstanceTypeLimits|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 5cfd9831e7fc52cd0c8ef75ad3e9657b51d252a0

# es instance-type reference data and enum-set refusal text diverge from AWS

> _Note: this issue was identified against the code base at commit `5cfd9831e7fc52cd0c8ef75ad3e9657b51d252a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
Three net-new causes on the `es` endpoint of the OpenSearch Service API, all rooted in the emulator's instance-type reference data. The replay reports them as three separate divergence clusters; all three must be closed.

Cause 1 of 3: ListInstanceTypeDetails serves a different instance-type set than AWS publishes for the engine version (fixture es-engine-version-and-instance-catalog, step task#3).
  AWS: Smithy (com.amazonaws.opensearch): ListInstanceTypeDetails, GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, output member InstanceTypeDetails -> InstanceTypeDetailsList of InstanceTypeDetails {InstanceType (enum OpenSearchPartitionInstanceType), EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole (InstanceRoleList), AvailabilityZones}. The model documents the shape as "Lists all instance types and available features for a given OpenSearch or Elasticsearch version" but states no membership or ordering rule, so the membership, the ordering and each row's InstanceRole list are recorded behavior only: AWS returns, for the requested EngineVersion, the published supported-type list for that version.
  Emulator: answers 200 but the list contents diverge at ~135 positions. The recording's head row is InstanceType 'm7i.2xlarge.search' with InstanceRole [data, master, coordinator]; the emulator serves 'r5.24xlarge.search' there. At index 2 the recording has 'c8g.12xlarge.search' / InstanceRole [data, master, coordinator]; the emulator serves 'r4.2xlarge.search' / [data, master]. Current-generation Intel and Graviton search types (m7i.*, c8g.*, r7i.*, oi2.*, i7i.*, i8g*.*) are absent from the emulator's list, which is populated instead with older r3/r4/c4/c5/m5-era rows.
  Why: a client enumerating the types supported by an engine version is handed types AWS no longer offers and never sees the ones it does, so a capacity-planning or domain-sizing client picks an instance type that the service will later refuse, and current-generation types look unsupported.
  Fix: the operation's state — the seeded instance-type catalog ListInstanceTypeDetails reads, and the per-version filtering applied to it. The response serializer is not at fault; the rows themselves are wrong.
  Traces: es-engine-version-and-instance-catalog#task#3.

Cause 2 of 3: DescribeInstanceTypeLimits' off-enum refusal enumerates the wrong enum value set (fixture es-engine-version-and-instance-catalog, step task#5).
  AWS: Smithy: DescribeInstanceTypeLimits.InstanceType targets the enum OpenSearchPartitionInstanceType and is @required @httpLabel; modeled error ValidationException, httpError 400. For a label outside the enum AWS answers 400 ValidationException with the message template "1 validation error detected: Value '<value>' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [<members>]". Fixed text: "1 validation error detected: Value '", "' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts: <value>, taken from the request's path label, and <members>, which is the complete member list of the modeled enum.
  Emulator: answers 400 with the same template but a different <members> list. The recorded list carries members the emulator's list does not, including m7i.2xlarge.search, c8g.16xlarge.search, oi2.4xlarge.search, or2.16xlarge.search, or2.large.search, i8ge.12xlarge.search, i8ge.18xlarge.search, r8gd.medium.search, r7gd.4xlarge.search and om2.2xlarge.search.
  Why: the refusal is the service's own statement of what values are legal. A client (or an operator) that reads the accepted value set out of the refusal is told a set that does not match what the operation accepts, so a retry chosen from that list is refused again.
  Fix: the operation's validation — render the enum value set from the modeled OpenSearchPartitionInstanceType member set rather than from the emulator's own instance-type table.
  Traces: es-engine-version-and-instance-catalog#task#5.

Cause 3 of 3: the same instance-type catalog defect on the domain-scoped read (fixture opensearch-domain-version-capacity-and-software-update-management, step task#5), reported by the replay as its own cluster under service `es`.
  AWS: as cause 1; the request additionally carries the DomainName httpQuery, which scopes the list to the types usable by that domain but does not change the rows' contents.
  Emulator: answers 200 with the same substituted rows — index 0 'r5.24xlarge.search' for the recorded 'm7i.2xlarge.search', index 2 'r4.2xlarge.search' / InstanceRole [data, master] for the recorded 'c8g.12xlarge.search' / [data, master, coordinator], index 4 'im4gn.2xlarge.search' for the recorded 'c8g.8xlarge.search' — diverging at ~115 positions.
  Why: the domain-scoped capacity view a console or sizing client builds is wrong for exactly the same reason, so fixing only the unscoped path leaves this read diverging.
  Fix: same component as cause 1; this trace must be re-replayed separately because it is a distinct replay key.
  Traces: opensearch-domain-version-capacity-and-software-update-management#task#5.

No open issue owns these: the replay reports owned_by empty for all three. The nearest open issues — 20261213T222712Z-es-package-catalog-reads-and-package-not-found.md and 20261209T121148Z-es-refusals-answer-the-wrong-status-and-error.md — cover the package catalog and refusal status/class respectively, not the instance-type catalog or the enum-set rendering.

## Evidence
Cause 1 (es-engine-version-and-instance-catalog#task#3, ListInstanceTypeDetails, 200 vs 200):
  $.InstanceTypeDetails[0]: expected {'InstanceType': 'm7i.2xlarge.search', 'InstanceRole': ['data','master','coordinator'], 'EncryptionEnabled': True, 'CognitoEnabled': True, 'AppLogsEnabled': True, 'AdvancedSecurityEnabled': True, 'WarmEnabled': True, 'AvailabilityZones': None}, got {'InstanceType': 'r5.24xlarge.search', ...}
  $.InstanceTypeDetails[2]: expected InstanceType 'c8g.12xlarge.search' / InstanceRole ['data','master','coordinator'], got 'r4.2xlarge.search' / ['data','master']
  $.InstanceTypeDetails[3]: expected 'oi2.8xlarge.search' / ['data'], got 'm5.12xlarge.search' / ['data','master','coordinator']
  $.InstanceTypeDetails[4]: expected 'r7i.12xlarge.search', got 'im4gn.2xlarge.search'
  ~135 further indices diverge in the same way.

Cause 2 (es-engine-version-and-instance-catalog#task#5, DescribeInstanceTypeLimits, 400 vs 400):
  $.message value_mismatch. Expected (AWS): "1 validation error detected: Value 't9.nonexistent.search' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [m6g.xlarge.search, im4gn.8xlarge.search, ... m7i.2xlarge.search, r7i.12xlarge.search, i8ge.18xlarge.search, ... or2.16xlarge.search, om2.2xlarge.search, r8gd.medium.search, c8g.16xlarge.search, ...]". The emulator answers the same fixed text with a divergent member list. Status (400) and error class are correct; only the enumerated value set diverges.

Cause 3 (opensearch-domain-version-capacity-and-software-update-management#task#5, ListInstanceTypeDetails, 200 vs 200):
  $.InstanceTypeDetails[0]: expected 'm7i.2xlarge.search', got 'r5.24xlarge.search'
  $.InstanceTypeDetails[2]: expected 'c8g.12xlarge.search' / ['data','master','coordinator'], got 'r4.2xlarge.search' / ['data','master']
  $.InstanceTypeDetails[4]: expected 'c8g.8xlarge.search', got 'im4gn.2xlarge.search'
  ~115 further indices diverge.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture `es-engine-version-and-instance-catalog`, step `task#3` — GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} on the es endpoint; compare $.InstanceTypeDetails element-by-element with the recorded list.
3. Cause 2: replay the same fixture, step `task#5` — GET /2021-01-01/opensearch/instanceTypeLimits/{EngineVersion}/t9.nonexistent.search; compare the 400 body's $.message enum value set with the modeled OpenSearchPartitionInstanceType members.
4. Cause 3: replay fixture `opensearch-domain-version-capacity-and-software-update-management`, step `task#5` — the same list call scoped by domainName.
