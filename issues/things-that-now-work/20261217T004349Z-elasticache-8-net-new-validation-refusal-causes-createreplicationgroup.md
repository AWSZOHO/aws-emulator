Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.create-replication-group-memcached-engine-rejected elasticache.valkey-replication-group-without-transit-encryption-choice-rejected elasticache.prepare-migration-dual-stack-target-rejected elasticache.reset-all-parameters-with-parameter-list-rejected elasticache.serverless-cache-delete-while-creating-rejected elasticache.serverless-snapshot-duplicate-name-rejected elasticache.replication-group-listings-page-size-below-twenty-rejected elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.create-replication-group-memcached-engine-rejected|run#10|AssertionError|assert got == (
Issue-Key: elasticache.valkey-replication-group-without-transit-encryption-choice-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: elasticache.prepare-migration-dual-stack-target-rejected|run#22|AssertionError|assert refused == (
Issue-Key: elasticache.reset-all-parameters-with-parameter-list-rejected|run#13|AssertionError|assert refused == (
Issue-Key: elasticache.serverless-cache-delete-while-creating-rejected|run#11|AssertionError|assert got == (
Issue-Key: elasticache.serverless-snapshot-duplicate-name-rejected|run#25|AssertionError|assert refused == want, f"reusing a snapshot name was refused with {refused!r}, expected {want!r}"
Issue-Key: elasticache.replication-group-listings-page-size-below-twenty-rejected|_refusal#3|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected|_refusal#3|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ElastiCache: 8 net-new validation/refusal causes — CreateReplicationGroup accepts a request AWS refuses and mis-codes another, two listings never bound MaxRecords/MaxResults, and four refusals carry the emulator's own prose

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplicationGroup

## Description
THIS ISSUE CARRIES 8 CAUSES (Cause 1 of 8 ... Cause 8 of 8). All eight are elasticache control-plane request-validation defects found by the behavioral replay; none is marked ALREADY FILED or OWNED by the suite report. A fixer must close ALL EIGHT before submitting.

Cause 1 of 8 — CreateReplicationGroup with Engine=memcached is refused with the wrong error code AND the wrong message. Failing check: elasticache.create-replication-group-memcached-engine-rejected.
AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) models CreateReplicationGroup with both InvalidParameterValueException (awsQueryError InvalidParameterValue, 400) and InvalidParameterCombinationException (awsQueryError InvalidParameterCombination, 400). Recorded behavior: AWS answers HTTP 400 with code InvalidParameterCombination and the message 'Specified engine does not support replication.' — the whole sentence is fixed text with no variable part (the rejected engine value is NOT echoed).
Emulator: answers code InvalidParameterValue with the message 'Invalid value memcached for Engine: a replication group must run one of redis | valkey.' — the emulator's own prose, and it also interpolates the request's engine value into a message AWS states without one.
Why: a client that branches on the error code (AWS SDK retry/except blocks keyed on InvalidParameterCombination, or Terraform/CDK error matching) does not recognise the refusal at all, and anything asserting AWS's message text sees a sentence AWS never emits.
Fix: CreateReplicationGroup's input validation in the elasticache crate — the engine gate must raise InvalidParameterCombination with the fixed sentence above.

Cause 2 of 8 — CreateReplicationGroup with no TransitEncryptionEnabled at all is ACCEPTED (200) for a Valkey 8.2 group instead of being refused. Failing check: elasticache.valkey-replication-group-without-transit-encryption-choice-rejected.
AWS: Smithy models TransitEncryptionEnabled as BooleanOptional on CreateReplicationGroupMessage (no @default), with InvalidParameterValueException (InvalidParameterValue, 400) among the operation's errors. Recorded behavior: for the Valkey 8.2 engine line AWS requires the choice to be made explicitly and answers HTTP 400 InvalidParameterValue with the message 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' — fixed text whose only variable part is the member name TransitEncryptionEnabled, taken from the request's missing member.
Emulator: returns 200 and CREATES the group (status 'creating', TransitEncryptionEnabled defaulted to false), so the refusal never happens and a resource exists under the identifier.
Why: a client omitting the field gets a silently unencrypted-in-transit replication group where AWS would have refused the request — the exact security-relevant default AWS deliberately refuses to pick. Negative tests pass against the emulator and then fail in production, and the emulator leaves an extra resource behind that AWS never created.
Fix: CreateReplicationGroup's input validation in the elasticache crate — for engine lines that require the explicit choice, refuse an absent TransitEncryptionEnabled with InvalidParameterValue before any state is written (nothing must be created under the ReplicationGroupId).

Cause 3 of 8 — PrepareMigration on a dual-stack serverless cache is refused with the emulator's own sentence. Failing check: elasticache.prepare-migration-dual-stack-target-rejected.
AWS: Smithy models PrepareMigration with InvalidParameterValueException (InvalidParameterValue, 400). Recorded behavior: HTTP 400, code InvalidParameterValue, message 'Migration is not supported for serverless caches with Dual Stack network type.' — entirely fixed text.
Emulator: same code and status, but the message is 'Migration is not supported for dual_stack serverless cache.' — the emulator's own wording, carrying the raw enum token dual_stack instead of AWS's 'Dual Stack network type' phrasing.
Why: a client or test that asserts on, logs or surfaces AWS's message text is handed a sentence AWS never emits for this error class.
Fix: PrepareMigration's validation/error text in the elasticache crate.

Cause 4 of 8 — ResetCacheParameterGroup(ResetAllParameters=true, ParameterNameValues=[...]) is refused with the emulator's own sentence. Failing check: elasticache.reset-all-parameters-with-parameter-list-rejected.
AWS: Smithy models ResetCacheParameterGroup with InvalidParameterCombinationException (InvalidParameterCombination, 400); its input carries both ResetAllParameters and ParameterNameValues. Recorded behavior: HTTP 400, code InvalidParameterCombination, message 'May not specify both ResetAllParameters and a list of parameters to reset.' — entirely fixed text.
Emulator: right code and status, but the message is 'ParameterNameValues must not be supplied when ResetAllParameters is true.'
Why: message-asserting clients and operator-facing error surfaces see wording AWS never produces for this combination.
Fix: ResetCacheParameterGroup's parameter-combination gate / error text in the elasticache crate.

Cause 5 of 8 — DeleteServerlessCache on a cache still 'creating' is refused with the emulator's own sentence, with the cache name interpolated. Failing check: elasticache.serverless-cache-delete-while-creating-rejected.
AWS: Smithy models DeleteServerlessCache with InvalidServerlessCacheStateFault (awsQueryError InvalidServerlessCacheStateFault, 400). Recorded behavior: HTTP 400, code InvalidServerlessCacheStateFault, message 'Serverless cache is not in an available state to perform the requested action.' — entirely fixed text; AWS does NOT name the cache or its current status in this message.
Emulator: right code and status, but the message is 'Serverless cache <name> is in creating state, not available.' (observed with the per-run name sim2real-sldc-...; the name and the status word are the emulator's own interpolation, not part of AWS's template).
Why: a client matching AWS's state-fault text, or displaying it, sees a different sentence; message-based assertions in negative tests diverge.
Fix: the DeleteServerlessCache handler's state gate / error text in the elasticache crate.

Cause 6 of 8 — CreateServerlessCacheSnapshot with an already-used snapshot name is refused with the emulator's own sentence. Failing check: elasticache.serverless-snapshot-duplicate-name-rejected.
AWS: Smithy models CreateServerlessCacheSnapshot with ServerlessCacheSnapshotAlreadyExistsFault (awsQueryError ServerlessCacheSnapshotAlreadyExistsFault, 400). Recorded behavior: HTTP 400, code ServerlessCacheSnapshotAlreadyExistsFault, message 'A serverless cache snapshot with the specified name already exists. Please choose a different name.' — entirely fixed text; the colliding name is NOT echoed.
Emulator: right code and status, message 'Serverless cache snapshot <name> already exists.' (observed with the per-run name sim2real-behav-scs-...; the interpolated name is not part of AWS's template).
Why: clients that detect a name collision from AWS's message text, or surface it to a user, get wording AWS never emits.
Fix: CreateServerlessCacheSnapshot's duplicate-name refusal text in the elasticache crate.

Cause 7 of 8 — DescribeGlobalReplicationGroups does not bound MaxRecords: 19 and 101 are accepted with 200 instead of being refused. Failing check: elasticache.replication-group-listings-page-size-below-twenty-rejected (the sibling DescribeReplicationGroups bound is already enforced; the failure is on the global-datastore listing, which answered 200 with an empty GlobalReplicationGroups list).
AWS: Smithy models DescribeGlobalReplicationGroups with MaxRecords: IntegerOptional and with InvalidParameterValueException (InvalidParameterValue, 400). Recorded behavior: AWS refuses a MaxRecords outside the 20..100 range with HTTP 400, code InvalidParameterValue and the message 'Invalid value for max records. Must be between 20 and 100' — fixed text whose numeric bounds are the documented 20 and 100 (the rejected value itself is not echoed); MaxRecords 20 and 100 are accepted and answer with the list.
Emulator: returns HTTP 200 with {'GlobalReplicationGroups': []} for MaxRecords=19 (and for 101), i.e. no page-size validation at all on this listing.
Why: a client that passes an out-of-range page size gets a silent success from the emulator and a 400 from AWS, so pagination bugs and bad page-size config are invisible until production; negative tests on the bound cannot pass.
Fix: DescribeGlobalReplicationGroups' input validation in the elasticache crate — reject MaxRecords < 20 or > 100 with InvalidParameterValue and the message above, before listing.

Cause 8 of 8 — DescribeServerlessCaches does not bound MaxResults: 19 and 101 are accepted with 200 instead of being refused. Failing check: elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected.
AWS: Smithy models DescribeServerlessCaches with MaxResults: IntegerOptional (paginated: pageSize MaxResults) and InvalidParameterValueException (InvalidParameterValue, 400). Recorded behavior: AWS refuses a MaxResults outside 20..100 with HTTP 400, code InvalidParameterValue, message 'Invalid value for max records. Must be between 20 and 100'; MaxResults 20 and 100 are accepted.
Emulator: returns HTTP 200 with {'ServerlessCaches': []} for MaxResults=19 (and for 101).
Why: same as Cause 7 — an out-of-range page size silently succeeds against the emulator and 400s against AWS.
Fix: DescribeServerlessCaches' input validation in the elasticache crate — bound MaxResults to 20..100 with that InvalidParameterValue refusal before listing.

Context, NOT coverage: the open issue 20261216T022932Z-elasticache-describecacheparameters-omits-cachenodetypespecificparameters-and-serves-engine-defaults.md and the resolved issues 20261209T195053Z-elasticache-7-net-new-causes-name-engine-validation.md and 20261210T002839Z-elasticache-error-messages-diverge-from-aws-wording-on.md are the same families (validation gates, AWS message wording) but carry none of these eight operations' refusals; the replay reports all eight with no owner.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against this checkout: 200/232 passed (86.2%), 27 mismatched, 5 errored, bootstrap_signal false, elasticache 179/199 (90%). The eight causes above are the validation/refusal failures under '### elasticache' that the report marks neither ALREADY FILED nor OWNED.

Cause 1 — elasticache.create-replication-group-memcached-engine-rejected, verdict mismatch:
  AssertionError: memcached replication group refusal was ('InvalidParameterValue', 'Invalid value memcached for Engine: a replication group must run one of redis | valkey.')
  expected ('InvalidParameterCombination', 'Specified engine does not support replication.')

Cause 2 — elasticache.valkey-replication-group-without-transit-encryption-choice-rejected, verdict mismatch:
  AssertionError: expected a refusal, the call succeeded: {'ReplicationGroup': {'ReplicationGroupId': 'sim2real-vktls-45a653f622c9', ... 'Status': 'creating', ... 'TransitEncryptionEnabled': False, 'Engine': 'valkey', ...}}
  expected code 'InvalidParameterValue' and message 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' The request was CreateReplicationGroup(Engine='valkey', EngineVersion='8.2', CacheNodeType='cache.t3.micro', NumCacheClusters=1, CacheSubnetGroupName=<sng>, SecurityGroupIds=[<sg>]) with TransitEncryptionEnabled absent. The group id and node type are per-run values, not the requirement.

Cause 3 — elasticache.prepare-migration-dual-stack-target-rejected, verdict mismatch:
  AssertionError: PrepareMigration on a dual-stack target answered ('InvalidParameterValue', 'Migration is not supported for dual_stack serverless cache.')
  expected ('InvalidParameterValue', 'Migration is not supported for serverless caches with Dual Stack network type.')

Cause 4 — elasticache.reset-all-parameters-with-parameter-list-rejected, verdict mismatch:
  AssertionError: the combined reset was answered ('InvalidParameterCombination', 'ParameterNameValues must not be supplied when ResetAllParameters is true.')
  expected ('InvalidParameterCombination', 'May not specify both ResetAllParameters and a list of parameters to reset.')

Cause 5 — elasticache.serverless-cache-delete-while-creating-rejected, verdict mismatch:
  AssertionError: DeleteServerlessCache on a creating cache answered ('InvalidServerlessCacheStateFault', 'Serverless cache sim2real-sldc-456c841aa8b4 is in creating state, not available.', 400)
  expected ('InvalidServerlessCacheStateFault', 'Serverless cache is not in an available state to perform the requested action.', 400). 'sim2real-sldc-456c841aa8b4' is a per-run name; AWS's template contains no name.

Cause 6 — elasticache.serverless-snapshot-duplicate-name-rejected, verdict mismatch:
  AssertionError: reusing a snapshot name was refused with ('ServerlessCacheSnapshotAlreadyExistsFault', 'Serverless cache snapshot sim2real-behav-scs-22d6383c6782 already exists.', 400), expected ('ServerlessCacheSnapshotAlreadyExistsFault', 'A serverless cache snapshot with the specified name already exists. Please choose a different name.', 400)

Cause 7 — elasticache.replication-group-listings-page-size-below-twenty-rejected, verdict mismatch:
  AssertionError: expected a refusal, the call returned {'GlobalReplicationGroups': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} for describe_global_replication_groups(MaxRecords=19); expected ('InvalidParameterValue', 'Invalid value for max records. Must be between 20 and 100', 400). The same loop also covers MaxRecords=101.

Cause 8 — elasticache.serverless-cache-listing-unissued-token-and-small-page-rejected, verdict mismatch:
  AssertionError: expected a refusal, the call returned {'ServerlessCaches': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} for describe_serverless_caches(MaxResults=19); expected ('InvalidParameterValue', 'Invalid value for max records. Must be between 20 and 100', 400). The same loop also covers MaxResults=101.

Model evidence (smithy_query, model_path services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): CreateReplicationGroup errors include InvalidParameterCombinationException (InvalidParameterCombination/400) and InvalidParameterValueException (InvalidParameterValue/400); TransitEncryptionEnabled is BooleanOptional with no default. ResetCacheParameterGroup errors include InvalidParameterCombinationException. PrepareMigration and DeleteServerlessCache errors include InvalidParameterValueException and InvalidServerlessCacheStateFault (400). CreateServerlessCacheSnapshot errors include ServerlessCacheSnapshotAlreadyExistsFault (400). DescribeGlobalReplicationGroups (pageSize MaxRecords) and DescribeServerlessCaches (pageSize MaxResults) both declare InvalidParameterValueException.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator, then replay behavioral suite simparity-behavioral-aws-v1 (the eight check ids in trace_ids).
1. Cause 1: CreateCacheSubnetGroup over two subnets, then CreateReplicationGroup(ReplicationGroupId=<id>, Engine='memcached', CacheNodeType='cache.t4g.micro', NumCacheClusters=1, TransitEncryptionEnabled=true, CacheSubnetGroupName=<sng>). OBSERVE 400 InvalidParameterValue 'Invalid value memcached for Engine: ...'. EXPECT 400 InvalidParameterCombination 'Specified engine does not support replication.'
2. Cause 2: CreateReplicationGroup(ReplicationGroupId=<id>, Engine='valkey', EngineVersion='8.2', CacheNodeType='cache.t3.micro', NumCacheClusters=1, CacheSubnetGroupName=<sng>, SecurityGroupIds=[<sg>]) with TransitEncryptionEnabled OMITTED. OBSERVE 200 and a group created with TransitEncryptionEnabled=false. EXPECT 400 InvalidParameterValue 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.' and DescribeReplicationGroups(<id>) answering ReplicationGroupNotFoundFault 'ReplicationGroup <id> not found.' afterwards.
3. Cause 3: CreateServerlessCache with a dual-stack network type, wait for 'available', then PrepareMigration(ServerlessCacheName=<name>, CustomerNodeEndpointList=[{Address: <ip>, Port: <port>}]). OBSERVE message 'Migration is not supported for dual_stack serverless cache.' EXPECT 'Migration is not supported for serverless caches with Dual Stack network type.'
4. Cause 4: CreateCacheParameterGroup, then ResetCacheParameterGroup(CacheParameterGroupName=<n>, ResetAllParameters=true, ParameterNameValues=[{ParameterName: <p>}]). OBSERVE 'ParameterNameValues must not be supplied when ResetAllParameters is true.' EXPECT 'May not specify both ResetAllParameters and a list of parameters to reset.'
5. Cause 5: CreateServerlessCache and, while Status=='creating', call DeleteServerlessCache(ServerlessCacheName=<name>). OBSERVE 400 InvalidServerlessCacheStateFault 'Serverless cache <name> is in creating state, not available.' EXPECT 400 InvalidServerlessCacheStateFault 'Serverless cache is not in an available state to perform the requested action.'
6. Cause 6: create a serverless cache snapshot, then CreateServerlessCacheSnapshot again with the same ServerlessCacheSnapshotName. OBSERVE 'Serverless cache snapshot <name> already exists.' EXPECT 'A serverless cache snapshot with the specified name already exists. Please choose a different name.'
7. Cause 7: DescribeGlobalReplicationGroups(MaxRecords=19) and (MaxRecords=101). OBSERVE 200 with an empty list. EXPECT 400 InvalidParameterValue 'Invalid value for max records. Must be between 20 and 100'. MaxRecords=20 and 100 must still answer 200 with the list.
8. Cause 8: DescribeServerlessCaches(MaxResults=19) and (MaxResults=101). OBSERVE 200 with an empty list. EXPECT the same 400 InvalidParameterValue refusal; MaxResults=20 and 100 must still list.
9. Re-replay all eight checks in trace_ids: every one must pass. Closing fewer than eight leaves the rest live.
