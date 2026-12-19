Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-db-major-engine-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-db-major-engine-versions rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-serverless-v2-platform-versions rds-option-group-mutation-envelopes rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source rds-db-parameter-group-lifecycle
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
Issue-Key: rds|DescribeServerlessV2PlatformVersions|2xx->2xx|$.DescribeServerlessV2PlatformVersionsResponse.DescribeServerlessV2PlatformVersionsResult.ServerlessV2PlatformVersions.member[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].Description
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].MinimumRequiredMinorEngineVersion
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].AllowedValues
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].ApplyType
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].DefaultValue
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].IsModifiable
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingDescription
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingName
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].RebootType
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 557a797f1d8a506da122dc34bb45cde56ec58584

# rds read-only catalog surfaces serve emulator-authored rows instead of the published catalog

> _Note: this issue was identified against the code base at commit `557a797f1d8a506da122dc34bb45cde56ec58584`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBMajorEngineVersions

## Description
Eight net-new causes on one service (rds). Each is a read-only catalog surface where the emulator derives or authors the rows it serves instead of serving the catalog AWS publishes, so no element a client reads matches the service. Open issues already own this fault for DescribeDBEngineVersions (20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md) and for DescribeReservedDBInstancesOfferings (20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md); the eight causes below are different operations/keys and the replay reports no owner for them.

Cause 1 of 8: DescribeDBMajorEngineVersions serves a differently-populated, differently-ordered major-version catalog.
AWS: Smithy: DescribeDBMajorEngineVersions returns DBMajorEngineVersions, each DBMajorEngineVersion{Engine, MajorEngineVersion, SupportedEngineLifecycles}, where SupportedEngineLifecycles is "a list of the lifecycles supported by this engine". The catalog's membership and order are recorded behavior only: the recording's element 2 is engine aurora-mysql major version 8.4 with an EMPTY SupportedEngineLifecycles, and elements 13/14 are aurora-postgresql 11 and 12, each carrying an open-source-rds-standard-support window followed by an open-source-rds-extended-support window.
Emulator: element 2 is aurora-postgresql 11 (with lifecycle windows), element 13 is custom-sqlserver-web 15.00 with no SupportedEngineLifecycles member at all, and rows the recording carries (aurora-mysql 8.4) are absent from those positions; the replay reports ~38 element positions as not matching.
Why: a client enumerating major engine versions sees engines/versions AWS does not publish, misses ones it does, and reads standard/extended-support end dates attached to the wrong engine, so lifecycle planning is wrong.
Fix: the DescribeDBMajorEngineVersions handler's catalog data — serve AWS's published engine/major-version rows, in AWS's order, each with its own lifecycle windows, instead of generating rows from the engine list.
Traces: rds-catalog-describe-db-major-engine-versions#task#1.

Cause 2 of 8: DescribeOrderableDBInstanceOptions gp2 rows are assembled from derived defaults, not the per-class option catalog.
AWS: Smithy: OrderableDBInstanceOption models the per-class capability members OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsDedicatedLogVolume, SupportsHttpEndpoint, SupportsAdditionalStorageVolumes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, SupportedActivityStreamModes and AvailableProcessorFeatures alongside the storage/monitoring flags; the recording additionally carries SupportsOptimizedReads, SupportsOptimizedWrites and RequiresCustomProcessorFeatures (recorded behavior only). For a gp2 row the recording reports the class's own facts (e.g. OutpostCapable false, SupportsDedicatedLogVolume false, SupportsOptimizedWrites true, SupportedNetworkTypes [IPV4, DUAL], SupportedActivityStreamModes empty, MinStorageSize 5 / MaxStorageSize 65536).
Emulator: for the same (Engine, EngineVersion, DBInstanceClass, LicenseModel, StorageType) key the whole OrderableDBInstanceOption element at index 0 is reported not matching — the object it builds repeats generic storage/monitoring flags derived from the class name rather than the catalog's per-class capability facts. 104 steps across the two orderable-options fixtures cluster on this key.
Why: a client that checks orderability before CreateDBInstance (Outposts support, dedicated log volume, network types, optimized writes) reads capabilities the class does not actually have, so it builds requests the service rejects.
Fix: the DescribeOrderableDBInstanceOptions handler's option catalog — look rows up per engine/version/class/storage-type from AWS's published data instead of synthesising them.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17.

Cause 3 of 8: the same operation gets OutpostCapable wrong for Outpost-capable classes.
AWS: as Cause 2. The recording's row for an Outpost-capable class reports OutpostCapable true (Smithy: "Indicates whether a DB instance supports RDS on Outposts").
Emulator: the element at index 0 for that class diverges from the recording; the emulator does not distinguish Outpost-capable classes, so the flag it serves is uniform across classes. 18 steps cluster here.
Why: a client filtering orderable classes for RDS on Outposts gets an empty or wrong candidate set.
Fix: same component as Cause 2; OutpostCapable must come from the catalog row, not a constant.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82.

Cause 4 of 8: the same operation's io1 rows omit/diverge on the provisioned-IOPS bounds.
AWS: as Cause 2. Smithy models MinIopsPerDbInstance, MaxIopsPerDbInstance, MinIopsPerGib, MaxIopsPerGib and SupportsDedicatedLogVolume; the recording's io1 row carries the class's bounds (MinIopsPerDbInstance 1000, MaxIopsPerDbInstance 80000, MinIopsPerGib 0.5, MaxIopsPerGib 50.0, MinStorageSize 100, SupportsIops true, SupportsDedicatedLogVolume true).
Emulator: the OrderableDBInstanceOption element at index 2 (the io1 row) is reported not matching the recorded one. 27 steps cluster here.
Why: a client sizing provisioned IOPS validates against bounds that are not the service's, so a CreateDBInstance with a legal Iops/AllocatedStorage ratio is refused by AWS, or an illegal one is attempted.
Fix: same component as Cause 2; the IOPS and storage bounds must be the catalog's per-class values.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91.

Cause 5 of 8: DescribeServerlessV2PlatformVersions ignores the request's Engine, orders the list the wrong way, flags no default and authors its own descriptions.
AWS: Smithy: DescribeServerlessV2PlatformVersions takes Engine, ServerlessV2PlatformVersion, DefaultOnly and Filters, and returns ServerlessV2PlatformVersions whose members are ServerlessV2PlatformVersion, ServerlessV2PlatformVersionDescription, Engine, ServerlessV2FeaturesSupport{MinCapacity, MaxCapacity}, Status and IsDefault. The recording for this request returns rows for the requested engine (aurora-postgresql), newest version first, with exactly one row flagged IsDefault true (version 4), MinCapacity 0.0, and AWS's own wording for the description ("Version 4 offering scaling up to 256 ACUs, and performance improvement up to 30% compared to version 3").
Emulator: returns aurora-mysql rows for the request, oldest first (version 2 at index 0), IsDefault false on every element, MinCapacity 0.5 on version 2, and emulator-authored descriptions of the form "Aurora Serverless v2 platform version <n>".
Why: a client that asks for its engine's platform versions gets another engine's, finds no default platform version to adopt, and reads a capacity floor and description the service does not publish.
Fix: the DescribeServerlessV2PlatformVersions handler — filter by the request's Engine, order as AWS does, mark AWS's default, and serve the published descriptions and capacity support from catalog data.
Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

Cause 6 of 8: DescribeOptionGroupOptions serves a different option-setting list for the mysql audit-plugin option.
AWS: Smithy: OptionGroupOptionSetting{SettingName, SettingDescription, DefaultValue, ApplyType, AllowedValues, IsModifiable, IsRequired}. The recording's option[0] setting 2 is SERVER_AUDIT_EXCL_USERS, ApplyType DYNAMIC, SettingDescription 'Exclude specified users', IsModifiable true; setting 3 is SERVER_AUDIT_FILE_ROTATE_SIZE, AllowedValues '1-1000000000', SettingDescription 'Size limit of a log file before rotating'.
Emulator: setting 2 is SERVER_AUDIT, ApplyType STATIC, IsModifiable false, SettingDescription 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; setting 3 is SERVER_AUDIT_QUERY_LOG_LIMIT with AllowedValues '0-2147483647'. The option's MinimumRequiredMinorEngineVersion and RebootType also diverge, and option[1]'s settings list is shorter than the recording's (positions 6-13 have no counterpart).
Why: a client that reads option settings to build an OptionConfiguration for ModifyOptionGroup uses setting names, apply types and allowed values the engine does not have, so the modify is rejected.
Fix: the option-group-options catalog backing DescribeOptionGroupOptions — serve each option's real setting list (names, descriptions, apply types, allowed values, modifiability) and reboot/minor-version metadata.
Traces: rds-option-group-mutation-envelopes#task#4.

Cause 7 of 8: DescribeDBParameters serves a parameter catalog whose element order/content diverges from the engine's.
AWS: Smithy: DescribeDBParameters returns Parameters, each Parameter{ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ApplyMethod}; AllowedValues is "the valid range of values for the parameter" and comes from the engine. The recording's element 2 for this group/source read is the collation parameter whose AllowedValues enumerate the engine's collation names (big5_chinese_ci,big5_bin,...,utf8mb4_0900_ai_ci,...).
Emulator: the Parameter element at index 2 does not match the recorded one, so the parameter set the emulator serves for this group differs in membership/order and in the per-parameter metadata.
Why: a client that validates a ModifyDBParameterGroup value against AllowedValues, or that renders the group's parameters to a user, works from values the engine never published.
Fix: the DB-parameter catalog backing DescribeDBParameters — serve the engine's parameter rows and their real AllowedValues/Description in AWS's order.
Traces: rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source#task#7.

Cause 8 of 8: DescribeEngineDefaultParameters paraphrases a parameter's Description and adds a MinimumEngineVersion AWS does not send.
AWS: Smithy: Parameter.Description "provides a description of the parameter" and Parameter.MinimumEngineVersion is "the earliest engine version to which the parameter can apply". For binlog_expire_logs_seconds the recording carries the engine's own documentation text ("If non-zero, binary logs will be purged after expire_logs_days days; If this option alone is set on the command line or in a configuration file, it overrides the default value for binlog-expire-logs-seconds. If both options are set to nonzero values, binlog-expire-logs-seconds takes priority. Possible purges happen at startup and at binary log rotation.") and NO MinimumEngineVersion member.
Emulator: serves a one-line paraphrase of its own authorship ("The number of seconds after which the server purges a binary log file.") and adds MinimumEngineVersion '8.0.1'.
Why: a client surfacing parameter documentation shows text AWS does not publish, and a client gating on MinimumEngineVersion sees a constraint the service does not report for that parameter.
Fix: the engine-default parameter catalog backing DescribeEngineDefaultParameters — carry each parameter's documented Description and emit only the members AWS returns for it.
Traces: rds-db-parameter-group-lifecycle#task#4.

## Evidence
rds-catalog-describe-db-major-engine-versions#task#1 DescribeDBMajorEngineVersions 200->200: DBMajorEngineVersion[2] expected {Engine aurora-mysql, MajorEngineVersion 8.4, SupportedEngineLifecycles ''}, got {Engine aurora-postgresql, MajorEngineVersion 11, SupportedEngineLifecycles [standard 2019-06-04..2024-02-29, extended 2024-03-01..2027-02-28]}; DBMajorEngineVersion[13] expected aurora-postgresql 11 with its lifecycle windows, got custom-sqlserver-web 15.00 with no SupportedEngineLifecycles; ~38 element positions diverge.
rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (104 steps in cluster) DescribeOrderableDBInstanceOptions 200->200: OrderableDBInstanceOption[0] for the gp2 row does not match the recorded element, which carries OutpostCapable false, SupportsOptimizedWrites true, SupportsDedicatedLogVolume false, SupportsKerberosAuthentication true, SupportsStorageAutoscaling true, SupportedNetworkTypes [IPV4, DUAL], SupportedActivityStreamModes '', RequiresCustomProcessorFeatures false.
#task#82 (18 steps): same op, the Outpost-capable class's recorded row has OutpostCapable true; the emulator's element[0] diverges.
#task#91 (27 steps): same op, the io1 row (element[2]) recorded with MinIopsPerDbInstance 1000, MaxIopsPerDbInstance 80000, MinIopsPerGib 0.5, MaxIopsPerGib 50.0, MinStorageSize 100, SupportsDedicatedLogVolume true; the emulator's element diverges.
rds-catalog-describe-serverless-v2-platform-versions#task#1 DescribeServerlessV2PlatformVersions 200->200: member[0] expected {Engine aurora-postgresql, ServerlessV2PlatformVersion 4, IsDefault true, MinCapacity 0.0, description 'Version 4 offering scaling up to 256 ACUs, and performance improvement up to 30% compared to version 3'}, got {Engine aurora-mysql, ServerlessV2PlatformVersion 2, IsDefault false, MinCapacity 0.5, description 'Aurora Serverless v2 platform version 2'}; all 8 members diverge.
rds-option-group-mutation-envelopes#task#4 DescribeOptionGroupOptions 200->200: OptionGroupOptionSetting[2].SettingName expected 'SERVER_AUDIT_EXCL_USERS' got 'SERVER_AUDIT'; [2].ApplyType expected 'DYNAMIC' got 'STATIC'; [2].IsModifiable expected 'true' got 'false'; [2].SettingDescription expected 'Exclude specified users' got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; [3].SettingName expected 'SERVER_AUDIT_FILE_ROTATE_SIZE' got 'SERVER_AUDIT_QUERY_LOG_LIMIT'; [3].AllowedValues expected '1-1000000000' got '0-2147483647'; option[1] settings 6-13 have no counterpart.
rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source#task#7 DescribeDBParameters 200->200: Parameters.Parameter[2] does not match the recorded collation parameter (AllowedValues enumerating big5_chinese_ci..utf8mb4_0900_ai_ci..).
rds-db-parameter-group-lifecycle#task#4 DescribeEngineDefaultParameters 200->200: Parameter[16] binlog_expire_logs_seconds expected Description 'If non-zero, binary logs will be purged after expire_logs_days days; ... Possible purges happen at startup and at binary log rotation.' and no MinimumEngineVersion; got Description 'The number of seconds after which the server purges a binary log file.' plus MinimumEngineVersion '8.0.1'.

## Steps to Reproduce
Replay the wire corpus against the emulator and compare these catalog reads element by element with the recorded responses: rds-catalog-describe-db-major-engine-versions#task#1 (DescribeDBMajorEngineVersions); rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17, #task#82, #task#91 and rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge (DescribeOrderableDBInstanceOptions); rds-catalog-describe-serverless-v2-platform-versions#task#1; rds-option-group-mutation-envelopes#task#4 (DescribeOptionGroupOptions); rds-db-parameter-group-immediate-parameters-modified-reset-by-name-and-all-read-back-by-source#task#7 (DescribeDBParameters); rds-db-parameter-group-lifecycle#task#4 (DescribeEngineDefaultParameters).

## Resolution

Not every cause of this bundle is served. What this report was filed for and what remains open:

* Cause 8 (DescribeEngineDefaultParameters) — FIXED. `binlog_expire_logs_seconds` now carries the
  text its published entry carries and reports no `MinimumEngineVersion`; the bound that keeps it
  out of the 5.7-line families moved to the published-catalog table, which is not reported on the
  wire. The fixture `rds-db-parameter-group-lifecycle` passes.
* Cause 5 (DescribeServerlessV2PlatformVersions) — the ORDER is fixed: each engine's platform
  versions are served newest release first. Its `Engine` narrowing, its `IsDefault` and its
  `MinCapacity` were already correct. Its per-version description is still the emulator's own:
  only one version's published wording is recoverable from this report, and carrying that one
  sentence alone would be a value right for one row and silent about the rule.
* Causes 1, 2, 3, 4, 6 and 7 — STILL OPEN. Each is the membership, the order or the literal text
  of a catalog AWS publishes and the model does not state. For
  `DescribeOrderableDBInstanceOptions` (2, 3, 4) the recorded element additionally carries
  `SupportsOptimizedReads`, `SupportsOptimizedWrites` and `RequiresCustomProcessorFeatures`, which
  this service's own model does not declare at all, so that element cannot be reproduced on the
  wire as recorded; the per-class capability facts those causes name are already read per class.
  For `DescribeDBMajorEngineVersions` (1) and `DescribeOptionGroupOptions` (6) the divergence is
  which rows are published and in what order, which this report states is recorded behaviour only.
  For `DescribeDBParameters` (7) the entry needs the engine's whole collation enumeration as AWS
  publishes it.
