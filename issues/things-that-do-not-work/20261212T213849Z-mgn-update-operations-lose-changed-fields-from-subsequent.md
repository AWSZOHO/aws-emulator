Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-lifecycle mgn-wave-archive-unarchive-lifecycle mgn-network-migration-definition-partial-update-preserves-other-fields
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[*].ssmCommandConfig.cloudWatchOutputEnabled
Issue-Key: mgn|UnarchiveWave|2xx->2xx|$.description
Issue-Key: mgn|UnarchiveWave|2xx->2xx|$.name
Issue-Key: mgn|UpdateNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Key: mgn|GetNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Related: 20261209T172621Z-mgn-update-and-delete-mutations-are-not-persisted.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 806cc9e45513c5c144e047fd4f300cdc0675b5cb

# mgn update operations lose changed fields from subsequent reads

> _Note: this issue was identified against the code base at commit `806cc9e45513c5c144e047fd4f300cdc0675b5cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectors

## Description
Mutating mgn operations answer 2xx, but the field they changed (or the field a partial update was supposed to preserve) is stale in or absent from the responses served afterwards. This is ONE bundle of 4 causes; ALL FOUR must be closed before this issue is submitted.

Cause 1 of 4 - UpdateConnector's ssmCommandConfig (and name) is not written through to ListConnectors.
AWS: Smithy: UpdateConnector -> @http POST /UpdateConnector code 200, input `name` (ConnectorName, @length 1-256, @pattern ^[A-Za-z0-9_-]+$) and `ssmCommandConfig` (ConnectorSsmCommandConfig: `s3OutputEnabled` @required, `cloudWatchOutputEnabled` @required, optional outputS3BucketName/cloudWatchLogGroupName), output shape `Connector`. ListConnectors -> @http POST /ListConnectors code 200, output `items` of `ConnectorsList` whose element shape is `Connector`, which carries `name` and `ssmCommandConfig`. Recorded behavior: once UpdateConnector has set a new name and flipped cloudWatchOutputEnabled on, every subsequent ListConnectors element for that connectorID carries the NEW name and the NEW ssmCommandConfig booleans.
Emulator: 200 on both sides, but `$.items[0].ssmCommandConfig.cloudWatchOutputEnabled` is still the create-time false and `$.items[0].name` is still the pre-update name. The emulator does emit the ssmCommandConfig structure - it emits it with un-updated booleans.
Why: a client that reconfigures a connector's SSM command output and re-lists to confirm sees the reconfiguration silently lost; it will believe CloudWatch command output is off (or on) contrary to what it just set, and any read-your-write check on connector settings is wrong.
Fix: the UpdateConnector handler must persist `name` and the whole `ssmCommandConfig` structure into connector state, instead of reflecting them only in its own response; ListConnectors must project the stored values.
Traces: mgn-connector-lifecycle#task#5. Open issue 20261209T172621Z-mgn-update-and-delete-mutations-are-not-persisted.md describes the stale-name half of this same step as its cause 3, but keys on `$.items[*].ssmCommandConfig` being ABSENT; the emulator now emits that structure with un-persisted booleans, so this cluster is not covered by it and the ssmCommandConfig write must be fixed here.

Cause 2 of 4 - UnarchiveWave's own response serves the pre-update name and description.
AWS: Smithy: UpdateWave -> @http POST /UpdateWave code 200 (input `name` WaveName @length 1-256 @pattern ^[^\s\x00]( *[^\s\x00])*$, `description` WaveDescription @length 0-600); UnarchiveWave -> @http POST /UnarchiveWave code 200, output shape `Wave` carrying `name` and `description`. Recorded behavior: after UpdateWave changes a wave's name and description, the UnarchiveWave response for that waveID reflects the CURRENT name and description.
Emulator: 200 on both sides, but `$.name` and `$.description` are the pre-update values.
Why: the lifecycle response a client uses to confirm an unarchive reports a wave identity that no longer exists, so a client keying off the returned name acts on stale metadata.
Fix: the same wave state write as UpdateWave's (the update is not landing in state), verified here through the UnarchiveWave projection; UnarchiveWave must serialize the stored wave.
Traces: mgn-wave-archive-unarchive-lifecycle#task#8. The related open issue above covers ListWaves (task#4) and ArchiveWave (task#5) of this fixture but NOT UnarchiveWave, so this read stays wrong after it is closed.

Cause 3 of 4 - UpdateNetworkMigrationDefinition drops targetDeployment on a partial update.
AWS: Smithy: UpdateNetworkMigrationDefinition -> @http POST /network-migration/UpdateNetworkMigrationDefinition code 200, output shape `NetworkMigrationDefinition`, whose `targetDeployment` member targets the enum TargetDeployment with values SINGLE_ACCOUNT and MULTI_ACCOUNT. `targetDeployment` is OPTIONAL in the input, so an update that omits it must leave the stored value untouched and still serialize it in the response. Recorded behavior: the update response carries the definition's existing targetDeployment.
Emulator: 200, but `$.targetDeployment` is missing from the response body.
Why: a client reading the update response cannot tell whether the definition is single- or multi-account, and a deserializer that treats the member as always-present on an existing definition sees an unset enum - the partial update looks like it erased the deployment mode.
Hypothesis: the partial-update merge rebuilds the definition record from only the members present in the request, or the NetworkMigrationDefinition serializer never emits this member.
Fix: the UpdateNetworkMigrationDefinition handler's merge over stored definition state, plus the NetworkMigrationDefinition serializer.
Traces: mgn-network-migration-definition-partial-update-preserves-other-fields#task#4.

Cause 4 of 4 - GetNetworkMigrationDefinition also omits targetDeployment.
AWS: Smithy: GetNetworkMigrationDefinition -> @http POST /network-migration/GetNetworkMigrationDefinition code 200, same output shape `NetworkMigrationDefinition` with the same `targetDeployment` member (enum TargetDeployment). Recorded behavior: the read-back carries the definition's targetDeployment.
Emulator: 200, but `$.targetDeployment` is missing.
Why: this shows the loss is in the definition's state/serializer and not only in the update response, so fixing the update response alone leaves every read of the definition without its deployment mode.
Fix: same component as cause 3, reached through the read path.
Traces: mgn-network-migration-definition-partial-update-preserves-other-fields#task#5.

Throughout, the requirement is the behavior, not a recording's values: connector/wave names, ids, ARNs and timestamps are per-run, while "an update is visible to every later read" and "an optional member omitted from a partial update keeps its stored value and is still serialized" are the requirements.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 60.9%, 126 mismatched steps). All four clusters are reported with no owning issue and no blocking stub.

Cause 1 - mgn-connector-lifecycle#task#5, ListConnectors, expected 200 / got 200:
  $.items[0].name: value_mismatch (expected the renamed connector name, got the create-time name)
  $.items[0].ssmCommandConfig.cloudWatchOutputEnabled: value_mismatch (expected True, got False)
  divergence_key: service=mgn|ListConnectors|status=200->200|keys=$.items[0].name,$.items[0].ssmCommandConfig.cloudWatchOutputEnabled

Cause 2 - mgn-wave-archive-unarchive-lifecycle#task#8, UnarchiveWave, expected 200 / got 200:
  $.name: value_mismatch (expected the renamed wave name, got the create-time name)
  $.description: value_mismatch (expected 'second planning wave', got 'first planning wave')
  divergence_key: service=mgn|UnarchiveWave|status=200->200|keys=$.description,$.name

Cause 3 - mgn-network-migration-definition-partial-update-preserves-other-fields#task#4, UpdateNetworkMigrationDefinition, expected 200 / got 200:
  $.targetDeployment: missing (expected 'SINGLE_ACCOUNT', got None)

Cause 4 - mgn-network-migration-definition-partial-update-preserves-other-fields#task#5, GetNetworkMigrationDefinition, expected 200 / got 200:
  $.targetDeployment: missing (expected 'SINGLE_ACCOUNT', got None)

The concrete names, ids and the particular enum value above are per-run values from one recording; 'SINGLE_ACCOUNT' is whichever member of TargetDeployment the definition was created with.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-connector-lifecycle, step task#5 - POST /CreateConnector with ssmCommandConfig {s3OutputEnabled:false, cloudWatchOutputEnabled:false}, POST /UpdateConnector with a new name and cloudWatchOutputEnabled:true, then POST /ListConnectors: the listed connector still has the old name and cloudWatchOutputEnabled false.
4. Fixture mgn-wave-archive-unarchive-lifecycle, step task#8 - POST /CreateWave, POST /UpdateWave with a new name and description, POST /ArchiveWave, then POST /UnarchiveWave: the unarchive response carries the pre-update name and description.
5. Fixture mgn-network-migration-definition-partial-update-preserves-other-fields, step task#4 - create a definition with targetDeployment set, then POST /network-migration/UpdateNetworkMigrationDefinition changing only an unrelated member: targetDeployment is absent from the response. Step task#5 - POST /network-migration/GetNetworkMigrationDefinition for the same definition: targetDeployment is absent there too.
6. Re-replay every fixture#step listed in Traces / trace_ids to confirm all four causes are closed.
