Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-list-connection-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-list-connection-types glue-publish-data-quality-result-v2-input-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListConnectionTypes|2xx->2xx|$.ConnectionTypes[*]
Issue-Key: glue|PublishDataQualityResultV2|2xx->2xx|$.ResultId
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 872cd17293c364061359cf984ce49558c08aa7ff

# Glue ListConnectionTypes catalogue capabilities and PublishDataQualityResultV2 ResultId are emulator-minted

> _Note: this issue was identified against the code base at commit `872cd17293c364061359cf984ce49558c08aa7ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectionTypes

## Description
Two net-new causes, one shared fault: these Glue read/write responses answer 200 but the VALUES in the body are minted by the emulator rather than the ones AWS serves — a per-connection-type capability/URL catalogue, and the identifier a published data-quality result is addressed by. Both are service glue; the replay reports owned_by: [] and stub_path: "" for each, so no open issue carries either replay key.

Cause 1 of 2: ListConnectionTypes serves one generic capability record and a relative DocumentationUrl for every catalogue entry past the first seven.
AWS: Smithy: ListConnectionTypes output declares ConnectionTypes (ConnectionTypeList) and NextToken (@length 1..2048, pattern ^[-a-zA-Z0-9+=/:_]*$); errors AccessDeniedException / InternalServiceException; paginated by NextToken/MaxResults (@range 1..100). The CONTENT of each ConnectionTypeBrief is recorded behavior only: the recording shows AWS's published catalogue, in which each entry's Capabilities are that connection type's own — the federated-catalog connectors (the Cloudera Hive and Cloudera Impala rows, and the rows after them) carry SupportedComputeEnvironments ['ATHENA'], SupportedDataOperations ['READ'] and SupportsCatalogFederation true — and each entry's DocumentationUrl is an absolute https URL and its LogoUrl an absolute URL on AWS's asset host.
Emulator: 200, but every ConnectionTypes entry from index 7 through index 90 (84 of the rows) is a value_mismatch. The entries are present and their ConnectionType/DisplayName/Vendor/Description/Categories match, so the divergence is confined to the per-entry metadata: the emulator stamps the SAME capability record on every row — SupportedComputeEnvironments ['SPARK'], SupportedDataOperations ['READ', 'WRITE'], SupportsCatalogFederation false — where the recording gives each row its own, and it emits DocumentationUrl as a bare relative path ('/glue/latest/dg/connection-properties.html#connection-properties-<type>') instead of an absolute https URL. (The LogoUrl additionally points at the emulator's own data listener rather than AWS's asset host; the host:port there is per-environment and is NOT the requirement — the requirement is that the URL is absolute and addresses the published asset.)
Why: a client or console that drives connector selection off this catalogue reads the wrong contract for every type past the seventh — it believes a federated-catalog connector is a Spark read/write connector that cannot federate, so it offers the wrong compute environment and the wrong data operations, and the relative DocumentationUrl cannot be dereferenced at all. Note: the two resolved issues 20261130T033634Z-glue-3-net-new-causes-read-responses-carry.md and 20261211T030119Z-glue-listconnectiontypes-catalogue-entries-and-the-getsystemlogsforsession-session.md covered earlier ListConnectionTypes catalogue divergences, but they are RESOLVED and do not cover this failure; the open issue 20261212T071342Z-glue-describeconnectiontype-getplan-and-updateintegrationtableproperties-serve-stand-in.md names the same stand-in catalogue for DescribeConnectionType but carries neither this operation nor this replay key.
Fix: the connection-type catalogue the ListConnectionTypes handler reads and the handler's assembly of each brief's Capabilities, DocumentationUrl and LogoUrl (not the serializer: the members are present, their values are wrong).
Traces: glue-catalog-list-connection-types#task#1.

Cause 2 of 2: PublishDataQualityResultV2 returns a ResultId that is not the form AWS issues.
AWS: Smithy: PublishDataQualityResultV2 output ResultId is required, target HashString, @length 1..255, with no pattern that constrains the issued form; errors IdempotentParameterMismatchException / InvalidInputException / OperationTimeoutException / ResourceNumberLimitExceededException / InternalServiceException. The issued form is recorded behavior only: the fixture asserts the SHAPE of the result identifier, not a literal, and the recorded shape is the statement of what AWS issues.
Emulator: 200, but $.ResultId is a value_mismatch against that shape assertion — the handler mints 'dqresult-' followed by a 32-character lowercase hex digest. The specific digest in any one run is a per-run value and is not itself a requirement; the issued FORM is.
Why: a client that stores, routes on or validates the result identifier — or that feeds it back to a data-quality read — carries a value AWS would never issue, so any consumer that validates the identifier rejects it. The open issue 20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md records the same minting fault for StartDataQualityRulesetEvaluationRun's RunId ('dqrun-' + 32 hex) but carries neither this operation nor this replay key, so this cause is filed here and named against it.
Fix: the data-quality result-identifier allocator used by the PublishDataQualityResultV2 handler (the same id-minting component that issue names for the run-id allocator).
Traces: glue-publish-data-quality-result-v2-input-rejections#task#5.

## Evidence
Cause 1 (glue-catalog-list-connection-types#task#1, ListConnectionTypes, 200 -> 200): divergence_key service=glue|ListConnectionTypes|status=200->200 with keys $.ConnectionTypes[7] .. $.ConnectionTypes[90]. For $.ConnectionTypes[7] the recording expects {'ConnectionType': 'CLOUDERAHIVE', 'DisplayName': 'Cloudera Hive', 'Vendor': 'AWS', 'Description': 'Connection Type for Cloudera Hive', 'Categories': ['DATABASE'], 'Capabilities': {'SupportedAuthenticationTypes': ['BASIC'], 'SupportedComputeEnvironments': ['ATHENA'], 'SupportedDataOperations': ['READ'], 'SupportsCatalogFederation': True, 'SupportsCustomHttpProxy': False, 'SupportsServiceManagedAuthorization': False}, 'DocumentationUrl': '<absolute https URL>', 'LogoUrl': '<absolute URL on AWS's asset host>'}; got the same identity fields but Capabilities {'SupportedAuthenticationTypes': ['BASIC'], 'SupportedDataOperations': ['READ', 'WRITE'], 'SupportedComputeEnvironments': ['SPARK'], 'SupportsCatalogFederation': False, ...}, DocumentationUrl '/glue/latest/dg/connection-properties.html#connection-properties-clouderahive' (relative) and a LogoUrl on the emulator's own listener. $.ConnectionTypes[8] ('CLOUDERAIMPALA') diverges identically, as do the remaining 82 indices through [90]: the same generic SPARK / READ+WRITE / SupportsCatalogFederation=false record is stamped on each.

Cause 2 (glue-publish-data-quality-result-v2-input-rejections#task#5, PublishDataQualityResultV2, 200 -> 200): divergence_key service=glue|PublishDataQualityResultV2|status=200->200|keys=$.ResultId. detail: "$.ResultId: value_mismatch (expected '<shaped-not-asserted>', got 'dqresult-560771a31537133c91077453559657ae')" — the step asserts the issued form of the identifier; the emulator's 'dqresult-' + 32 lowercase hex fails it.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect: (1) glue-catalog-list-connection-types#task#1 — call ListConnectionTypes and compare every ConnectionTypes entry from index 7 onward against the recording, checking each row's Capabilities (SupportedComputeEnvironments, SupportedDataOperations, SupportsCatalogFederation) and that DocumentationUrl/LogoUrl are absolute URLs; (2) glue-publish-data-quality-result-v2-input-rejections#task#5 — call PublishDataQualityResultV2 with a valid request and compare the issued form of $.ResultId against the recorded shape. Both steps must be re-replayed and must pass before this issue is closed.
