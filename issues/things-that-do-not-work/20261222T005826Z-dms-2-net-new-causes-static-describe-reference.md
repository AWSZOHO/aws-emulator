Issue-Source: trace-sweep-divergence
Issue-Trace: dms-catalog-describe-endpoint-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-catalog-describe-endpoint-types dms-catalog-describe-orderable-replication-instances
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEndpointTypes|2xx->2xx|$.SupportedEndpointTypes[*]
Issue-Key: dms|DescribeOrderableReplicationInstances|2xx->2xx|$.OrderableReplicationInstances[*]
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: e84de4d0232870c597d209c754debe3a70cb9415

# dms: 2 net-new causes — static Describe* reference catalogs diverge from AWS

> _Note: this issue was identified against the code base at commit `e84de4d0232870c597d209c754debe3a70cb9415`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpointTypes

## Description
The emulator serves both of DMS's purely-static reference catalogs (the endpoint-type catalog and the orderable-replication-instance catalog) from hand-written tables in `crate::state`, and in both cases the table's CONTENT differs from what DMS publishes: entries are missing, per-entry member values are wrong, and because each report is ordered by a key derived from that content (display name for one, class name for the other), the missing/renamed entries also shift every following element's position in the list. Both answer HTTP 200 with a well-formed body, so the defect is in the catalog data and its projection, not in the protocol layer.

THIS ISSUE BUNDLES 2 CAUSES. Both must be fixed before closing.

Cause 1 of 4 — numbering note: this bundle has exactly 2 causes; they are numbered "Cause 1 of 2" and "Cause 2 of 2" below.

Cause 1 of 2: DescribeEndpointTypes publishes a SupportedEndpointTypes catalog whose engines, display names, CDC flags and minimum engine versions diverge from AWS (fixture dms-catalog-describe-endpoint-types, step task#1).
AWS: Smithy: DescribeEndpointTypes -> DescribeEndpointTypesResponse$SupportedEndpointTypes (SupportedEndpointTypeList of SupportedEndpointType{EngineName, EngineDisplayName, EndpointType, SupportsCDC, ReplicationInstanceEngineMinimumVersion}); the operation models no errors, so the only contract is the catalog's content. The model does not enumerate the catalog rows, so the row set is recorded behavior only: the recorded 200 response lists, among others, an `opensearch` target whose EngineDisplayName is "Amazon OpenSearch Service (successor to Amazon Elasticsearch Service)" and which carries NO ReplicationInstanceEngineMinimumVersion at all; a `timestream` target (EngineDisplayName "Amazon Timestream", ReplicationInstanceEngineMinimumVersion "3.5.1", SupportsCDC true); a `dms-transfer` SOURCE with EngineDisplayName "AWS DMS Transfer" and SupportsCDC true; a `babelfish` target with ReplicationInstanceEngineMinimumVersion "3.4.7" and SupportsCDC false; a `db2` TARGET (EngineDisplayName "IBM Db2 LUW", SupportsCDC true, no minimum version); and a `kafka` target with EngineDisplayName "Kafka" and ReplicationInstanceEngineMinimumVersion "3.3.1". The list is ordered by EngineDisplayName, so these display names also determine each row's index.
Emulator: at the same indices it serves different rows — index 12 is `opensearch` target with EngineDisplayName "Amazon OpenSearch Service" and ReplicationInstanceEngineMinimumVersion "3.4.6" (the member is present where AWS omits it); there is no `timestream` row and no `db2` target row at all; `dms-transfer` source is published as EngineDisplayName "DMS Transfer" with SupportsCDC false; `babelfish` target carries "3.4.6"; `kafka` target carries EngineDisplayName "Apache Kafka" and "3.3.0". Because the report is sorted by display name, the renamed rows ("Apache Kafka" vs "Kafka", "DMS Transfer" vs "AWS DMS Transfer") plus the two absent rows displace everything after them: the replay reports 13 diverging positions ($.SupportedEndpointTypes[12], [17], [18], [19], [23], [24], [26], [28], [36], [37], [38], [39], [40]).
Why: a client that reads this catalog to decide which engines/directions it may create an endpoint for is told that `db2` and `timestream` targets do not exist (a legitimate CreateEndpoint is skipped or pre-rejected by the client), that DMS Transfer cannot capture changes, and that OpenSearch/Kafka/Babelfish need a different minimum replication-instance engine version than they do — i.e. it provisions the wrong instance version. Anything that indexes into the list positionally, or diffs it against a recorded catalog, mismatches from index 12 onward.
Fix: the catalog data and its display-name table behind the DescribeEndpointTypes handler — the ENDPOINT_ENGINES table (add the missing `db2` target and `timestream` target rows; correct the SupportsCDC flag for the `dms-transfer` source; correct the minimum-engine-version values for `babelfish`, `kafka`, and drop it for `opensearch`) and the engine display-name table the sort key and EngineDisplayName are both read from ("AWS DMS Transfer", "Kafka", "Amazon OpenSearch Service (successor to Amazon Elasticsearch Service)"). The handler's filtering/paging logic itself is not at fault.
Traces: dms-catalog-describe-endpoint-types#task#1. Source: services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/state/endpoint_types.rs lines 89-137 (ENDPOINT_ENGINES) and lines 212-231 (endpoint_type_catalog, the display-name sort); services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/state.rs lines 320-350 (the engine display-name table); handler at src/ops/describe_endpoint_types.rs lines 134-175.

Cause 2 of 2: DescribeOrderableReplicationInstances omits a whole current-generation instance-class family, so the offered catalog diverges from index 34 onward (fixture dms-catalog-describe-orderable-replication-instances, step task#1).
AWS: Smithy: DescribeOrderableReplicationInstances -> DescribeOrderableReplicationInstancesResponse$OrderableReplicationInstances (list of OrderableReplicationInstance{EngineVersion, ReplicationInstanceClass (@length max 30), StorageType, MinAllocatedStorage, MaxAllocatedStorage, DefaultAllocatedStorage, IncludedAllocatedStorage, AvailabilityZones, ReleaseStatus}); no modeled errors. The class set is recorded behavior only: the recorded 200 response offers the current-generation `dms.c7i.*` classes (e.g. ReplicationInstanceClass "dms.c7i.12xlarge" and "dms.c7i.16xlarge", each on StorageType gp2 and gp3, EngineVersion 3.6.1, storage 5/6144/100/100), published in instance-class name order after the c6i classes and before the r5 classes.
Emulator: it offers no `dms.c7i.*` class at all — its current-generation family set stops at t3/c5/c6i/r5/r6i — so at the positions where AWS publishes the c7i offers the emulator publishes the next family instead (index 34 is "dms.r5.12xlarge"/gp2 where AWS has "dms.c7i.12xlarge"/gp2, index 35 r5.12xlarge/gp3 vs c7i.12xlarge/gp3, index 36 r5.16xlarge/gp2 vs c7i.16xlarge/gp2, and so on). Every later element is shifted by the absent block, which is why the replay reports ~92 diverging positions covering $.OrderableReplicationInstances[34]-[51], [68]-[75], [86]-[109], [144]-[161] and [196]-[219] (both offered engine versions are affected, since the class list is expanded per version).
Why: a client that picks a replication-instance class from this catalog can never choose a c7i instance, and a client that validates a user's requested class against the orderable catalog rejects a class DMS actually offers. Positional or whole-list comparison against the real catalog mismatches from index 34 on.
Fix: the orderable-instance catalog's reference data — the current-generation family list the orderable catalog filters the full class catalog by (add the c7i family and its sizes, keeping the per-class storage figures and the engine-version x class x storage-type expansion order unchanged). The paging/expansion code is correct; only the class data is short.
Traces: dms-catalog-describe-orderable-replication-instances#task#1. Source: services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/state.rs line 509 (CURRENT_CLASS_FAMILIES = t3, c5, c6i, r5, r6i) and the class catalog it filters; services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/state/orderable_instances.rs lines 148-189 (orderable_replication_instance_classes / orderable_replication_instances).

Related open issues: none of the existing open dms issues covers either cause — the replay marked neither divergence as owned. The nearest neighbour, "dms: 2 net-new causes — DescribeSchemas/DescribeRefreshSchemasStatus answer 501 NotImplemented, and the in-use DeleteCertificate refusal uses invented..." (20261217T105628Z-dms-2-net-new-causes-describeschemas-describerefreshschemasstatus-answer.md), is about unimplemented schema operations and a certificate refusal message, not about the static Describe* catalogs.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (52 fixtures, 445 steps): 2 net-new divergences, both dms, both verdict=mismatch with expected_status 200 and actual_status 200 (no stub_path, no owned_by).

Cause 1 — fixture dms-catalog-describe-endpoint-types, step task#1, operation DescribeEndpointTypes, 13 diverging positions:
  $.SupportedEndpointTypes[12]: expected {'EndpointType': 'target', 'EngineDisplayName': 'Amazon OpenSearch Service (successor to Amazon Elasticsearch Service)', 'EngineName': 'opensearch', 'SupportsCDC': True}
                               got      {'EngineName': 'opensearch', 'SupportsCDC': True, 'EndpointType': 'target', 'ReplicationInstanceEngineMinimumVersion': '3.4.6', 'EngineDisplayName': 'Amazon OpenSearch Service'}
  $.SupportedEndpointTypes[17]: expected {'EndpointType': 'target', 'EngineDisplayName': 'Amazon Timestream', 'EngineName': 'timestream', 'ReplicationInstanceEngineMinimumVersion': '3.5.1', 'SupportsCDC': True}
                               got      {'EngineName': 'kafka', 'SupportsCDC': True, 'EndpointType': 'target', 'ReplicationInstanceEngineMinimumVersion': '3.3.0', 'EngineDisplayName': 'Apache Kafka'}
  $.SupportedEndpointTypes[18]: expected {'EndpointType': 'source', 'EngineDisplayName': 'AWS DMS Transfer', 'EngineName': 'dms-transfer', 'SupportsCDC': True}
                               got      {'EngineName': 'babelfish', 'SupportsCDC': True, 'EndpointType': 'target', 'ReplicationInstanceEngineMinimumVersion': '3.4.6', 'EngineDisplayName': 'Babelfish'}
  $.SupportedEndpointTypes[19]: expected {'EndpointType': 'target', 'EngineDisplayName': 'Babelfish', 'EngineName': 'babelfish', 'ReplicationInstanceEngineMinimumVersion': '3.4.7', 'SupportsCDC': False}
                               got      {'EngineName': 'dms-transfer', 'SupportsCDC': False, 'EndpointType': 'source', 'EngineDisplayName': 'DMS Transfer'}
  $.SupportedEndpointTypes[23]: expected {'EndpointType': 'target', 'EngineDisplayName': 'IBM Db2 LUW', 'EngineName': 'db2', 'SupportsCDC': True}
                               got      {'EngineName': 'mariadb', 'SupportsCDC': True, 'EndpointType': 'source', 'EngineDisplayName': 'MariaDB'}
  $.SupportedEndpointTypes[24]: expected {'EndpointType': 'target', 'EngineDisplayName': 'Kafka', 'EngineName': 'kafka', 'ReplicationInstanceEngineMinimumVersion': '3.3.1', 'SupportsCDC': True}
                               got      a mariadb target row
  further diverging positions: [26], [28], [36], [37], [38], [39], [40].
  Emulator table confirming it: ENDPOINT_ENGINES has no db2 TARGET row and no timestream row; dms-transfer source is FULL_LOAD_ONLY (SupportsCDC false); babelfish target Some("3.4.6"); kafka target Some("3.3.0"); opensearch target Some("3.4.6"); display names "Apache Kafka", "DMS Transfer", "Amazon OpenSearch Service".

Cause 2 — fixture dms-catalog-describe-orderable-replication-instances, step task#1, operation DescribeOrderableReplicationInstances, ~92 diverging positions:
  $.OrderableReplicationInstances[34]: expected ReplicationInstanceClass 'dms.c7i.12xlarge' (EngineVersion 3.6.1, StorageType gp2, 5/6144/100/100, AZs us-west-2a..d)
                                      got      ReplicationInstanceClass 'dms.r5.12xlarge' (same version/storage/AZs)
  $.OrderableReplicationInstances[35]: expected 'dms.c7i.12xlarge'/gp3, got 'dms.r5.12xlarge'/gp3
  $.OrderableReplicationInstances[36]: expected 'dms.c7i.16xlarge'/gp2, got 'dms.r5.16xlarge'/gp2
  diverging ranges: [34]-[51], [68]-[75], [86]-[109], [144]-[161], [196]-[219].
  Emulator table confirming it: CURRENT_CLASS_FAMILIES = ["t3", "c5", "c6i", "r5", "r6i"] — no c7i family, so no dms.c7i.* offer is ever expanded into the catalog.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from it (the data listener answers /__admin/health 200).
2. Replay the simparity-wire-aws-v1 wire fixture corpus against it.
3. Cause 1: replay fixture dms-catalog-describe-endpoint-types, step task#1 — POST a DescribeEndpointTypes request (no Filters, no MaxRecords) to the dms endpoint and compare the 200 body's SupportedEndpointTypes list element-by-element with the recorded response. Positions 12, 17, 18, 19, 23, 24, 26, 28, 36-40 differ: no `timestream` target row and no `db2` target row are served at all, `dms-transfer` source reports SupportsCDC false, and the EngineDisplayName/ReplicationInstanceEngineMinimumVersion values for opensearch, kafka and babelfish differ, which also re-orders the display-name-sorted list.
4. Cause 2: replay fixture dms-catalog-describe-orderable-replication-instances, step task#1 — POST a DescribeOrderableReplicationInstances request and compare the 200 body's OrderableReplicationInstances list element-by-element. From index 34 the emulator serves dms.r5.* where the recording serves dms.c7i.*; no element anywhere in the response has ReplicationInstanceClass starting with "dms.c7i.", and the shift produces mismatches across [34]-[51], [68]-[75], [86]-[109], [144]-[161] and [196]-[219].
5. Both steps should pass (every element equal, in order) once the two catalogs carry DMS's rows.
