Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-name-and-settings-refusals
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-name-and-settings-refusals mgn-network-migration-code-generation-on-mapped-execution
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateConnector|2xx->4xx|$.arn
Issue-Key: mgn|CreateConnector|2xx->4xx|$.connectorID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.name
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmCommandConfig
Issue-Key: mgn|CreateConnector|2xx->4xx|$.ssmInstanceID
Issue-Key: mgn|CreateConnector|2xx->4xx|$.tags
Issue-Key: mgn|CreateConnector|2xx->4xx|status
Issue-Key: mgn|ListNetworkMigrationCodeGenerationSegments|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: df46d452ba167b8649437226c8890b048b6d5d0f

# mgn CreateConnector refuses a valid create with 409 and code-generation segment listing reports a phantom segment

> _Note: this issue was identified against the code base at commit `df46d452ba167b8649437226c8890b048b6d5d0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Two mgn operations answer about resources the account's state does not actually support them answering about: a connector create that AWS accepts is refused as a conflict, and a code-generation segment listing that AWS answers with an empty page is answered with a synthesized segment. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2 - CreateConnector answers 409 ConflictException for a well-formed create that AWS creates.
AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): CreateConnector -> @http POST /CreateConnector, success code 201, output shape Connector; input members name (ConnectorName, @length 1..256, @pattern ^[A-Za-z0-9_-]+$, required) and ssmInstanceID (SsmInstanceID, @length 19..20, @pattern (^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$), required), optional tags and ssmCommandConfig. The operation models exactly TWO errors - UninitializedAccountException (HTTP 400) and ValidationException (HTTP 400). It models NO ConflictException and no 409, and the model states no uniqueness constraint on name or ssmInstanceID. The recorded response for this request is 201 Created carrying the whole connector record (connectorID matching ^connector-[0-9a-zA-Z]{17}$, arn, the requested name and ssmInstanceID, the request's tags, and ssmCommandConfig with both output flags defaulted off when the request named none). So the requirement for a well-formed create of a name the account does not currently hold is a 201 with that record, not any error.
Emulator: 409 with ConflictException instead of 201; the whole success body is absent ($.connectorID, $.name, $.ssmInstanceID, $.arn, $.tags and $.ssmCommandConfig all missing). CreateConnector's handler widens ConflictException in through extra_errors and refuses ahead of minting the connector whenever its store already holds a connector on the request's SSM instance (code/message from state::connector_ssm_instance_in_use) or under the request's name (state::connector_name_in_use). Hypothesis: the account-wide uniqueness pre-checks treat a key as taken that AWS does not - either ssmInstanceID is not account-unique in AWS, or a connector that an earlier step in the same fixture refused/removed still occupies its name or instance in the store - so the handler refuses creates AWS accepts. Note the related open issue 20261209T172621Z-mgn-update-and-delete-mutations-are-not-persisted.md (mutations not persisted) and that DeleteConnector is still a 501 scaffold stub; neither covers this cluster, which the replay reports with no owning issue and no blocking stub.
Why: a client cannot create a connector at all once the emulator believes its name or SSM instance is in use: the SDK raises a conflict for a request real MGN answers 201 to, so every workflow that registers a connector (and everything downstream that needs its connectorID) stops, and a caller that retries sees the same unmodeled 409 - an error its generated client does not even list for this operation.
Fix: the conflict pre-checks in CreateConnector's handler and the connector keys the service's state treats as account-unique - which members are unique, and whether a connector that was never stored or was removed still occupies its name and ssmInstanceID.
Traces: mgn-connector-name-and-settings-refusals#task#9.

Cause 2 of 2 - ListNetworkMigrationCodeGenerationSegments serves a synthesized segment where AWS serves an empty page.
AWS: recorded behavior only for the emptiness of the page. Smithy: ListNetworkMigrationCodeGenerationSegments -> @http POST /network-migration/ListNetworkMigrationCodeGenerationSegments, success code 200, required networkMigrationExecutionID and networkMigrationDefinitionID, optional filters (segmentIDs only), maxResults 1..1000 and nextToken; output items (NetworkMigrationCodeGenerationSegmentsList, @length 0..100) + nextToken; errors AccessDeniedException 403, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. An empty items list is explicitly within the modeled bound. The recording answers this request 200 with NO items: the execution/definition pair it names has no code-generation segments to report, so the page is empty.
Emulator: 200, but $.items[0] is an extra item the recording does not have - a full NetworkMigrationCodeGenerationSegment (jobID, networkMigrationExecutionID, networkMigrationDefinitionID, segmentID, segmentType NETWORK, logicalID of the definition's target network, and an artifacts entry of artifactType CDK_TYPESCRIPT / artifactSubType STACK) that the code-generation run never recorded. Hypothesis: the projection derives a segment (and its artifact) from the definition's mapped target network rather than from segments the code-generation run actually produced and recorded, so it reports one as soon as a definition/execution exists. This is the same fixture as the open issue 20261212T213849Z-mgn-network-migration-job-progress-is-fabricated-or.md, which owns the job `progress` divergences at task#11/task#13 only; it does not cover the segment listing, which the replay reports with no owning issue and no blocking stub.
Why: a client enumerating generated code reads a segment and an artifact that do not exist, so it will try to fetch or render an artifact the service never generated, and anything that gates on 'the run produced no segments' (retry, fail the generation, report nothing to download) takes the wrong branch.
Fix: the state projection ListNetworkMigrationCodeGenerationSegments reads (network_migration_code_generation_segments_of) must report only segments a completed code-generation run recorded for the named execution and definition, and return an empty items list otherwise; the handler's filter/pagination path is not where the extra item comes from.
Traces: mgn-network-migration-code-generation-on-mapped-execution#task#15.

Throughout, the ids, names, ARNs and timestamps quoted from the recording (connector names, mi-/connector-/nmd- ids, execution and segment UUIDs, createdAt) are per-run values that fill the shape, not requirements; the statuses (201 vs 409), the absence of any ConflictException from CreateConnector's modeled error set, and the emptiness of the segment page are the requirements.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true, bootstrap_signal: false, 343 steps, 233 passed, score 67.9%). Both clusters are reported with owned_by empty and stub_path empty.

Cause 1 - fixture mgn-connector-name-and-settings-refusals, step task#9, CreateConnector, expected 201 / got 409:
  status: expected 201, got 409
  $.connectorID: missing (expected a ^connector-[0-9a-zA-Z]{17}$ id, got None)
  $.name: missing (expected the requested connector name, got None)
  $.ssmInstanceID: missing (expected the requested mi- instance id, got None)
  $.arn: missing (expected the connector ARN, got None)
  $.tags: missing (expected the request's tag map, got None)
  $.ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  divergence_key: service=mgn|CreateConnector|status=201->409|keys=$.arn,$.connectorID,$.name,$.ssmCommandConfig,$.ssmInstanceID,$.tags,status
  Model cross-check: CreateConnector errors = UninitializedAccountException (400), ValidationException (400); ConflictException is NOT among them, and the handler admits it only via extra_errors = ["ConflictException", "InternalServerException"].

Cause 2 - fixture mgn-network-migration-code-generation-on-mapped-execution, step task#15, ListNetworkMigrationCodeGenerationSegments, expected 200 / got 200:
  $.items[0]: extra (expected None, got a segment with segmentType NETWORK, logicalID 'TargetNetwork' and one CDK_TYPESCRIPT/STACK artifact)
  divergence_key: service=mgn|ListNetworkMigrationCodeGenerationSegments|status=200->200|keys=$.items[0]

## Steps to Reproduce
1. git clone the repository and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1 - fixture mgn-connector-name-and-settings-refusals, step task#9: walk the fixture's connector name/settings refusal probes, then POST /CreateConnector with a well-formed name (matching ^[A-Za-z0-9_-]+$) and a well-formed mi- ssmInstanceID that no live connector holds. AWS answers 201 with the connector record; the emulator answers 409 ConflictException with no body.
4. Cause 2 - fixture mgn-network-migration-code-generation-on-mapped-execution, step task#15: create the network-migration definition, start the mapping job and the code generation on the mapped execution, then POST /network-migration/ListNetworkMigrationCodeGenerationSegments for that (definition, execution) pair. AWS answers 200 with an empty items list; the emulator answers 200 with one synthesized NETWORK segment carrying a CDK_TYPESCRIPT STACK artifact.
5. Re-replay both fixture#step pairs listed in Traces / trace_ids to confirm both causes are closed.
