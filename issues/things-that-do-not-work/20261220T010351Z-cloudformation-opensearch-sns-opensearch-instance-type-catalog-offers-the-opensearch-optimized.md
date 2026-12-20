Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back
Issue-Key: cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back|_expect_client_error#13|AssertionError|raise AssertionError(f"expected this call to fail, but it succeeded and returned {ok!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: d44720c5af9d9a4ee9f206949266519725e3c676

# opensearch instance-type catalog offers the OpenSearch-optimized families (or1/om2/or2/oi2) on every OpenSearch release, so DescribeInstanceTypeLimits publishes limits for or1.medium.search on OpenSearch_2.3 instead of refusing with InvalidTypeException

> _Note: this issue was identified against the code base at commit `d44720c5af9d9a4ee9f206949266519725e3c676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeLimits

## Description
Cause 1 of 1: the emulator's published instance-type catalog scopes the OpenSearch-optimized instance families to the whole OpenSearch line, so a pairing of one of those families with an OpenSearch release that predates the family is accepted instead of being refused as an unsupported instance type. Failing check: cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back.

AWS: DescribeInstanceTypeLimits takes EngineVersion and InstanceType as required httpLabel members (Smithy: DescribeInstanceTypeLimits, GET /2021-01-01/opensearch/instanceTypeLimits/{EngineVersion}/{InstanceType}) and models InvalidTypeException (errorKind client, httpError 409) — "An exception for trying to create or access a sub-resource that's either invalid or not supported". AWS offers the OR1 family only from OpenSearch 2.11 onward, so the pairing <or1 size> + an earlier OpenSearch 2.x release names a cluster the service cannot provision and the read is refused rather than answered: error code InvalidTypeException with the message `Invalid instance type: <InstanceType>` — the fixed text is `Invalid instance type: ` and the variable part is the InstanceType value echoed exactly as the request carried it (here `or1.medium.search`); the engine release is what the pairing is refused for and is not part of the sentence. The same refusal is what CreateDomain answers for that ClusterConfig, which is in turn what CloudFormation surfaces as the Domain's CREATE_FAILED ResourceStatusReason (`Invalid request provided: Invalid instance type: <InstanceType> (Service: OpenSearch, Status Code: <the status the service returned>, ... HandlerErrorCode: InvalidRequest)`).

Emulator: DescribeInstanceTypeLimits(InstanceType=or1.medium.search, EngineVersion=OpenSearch_2.3) answers HTTP 200 with a populated LimitsByRole map (a `data` role carrying StorageTypes gp2/gp3/io1, InstanceCountLimits 1..80 and AdditionalLimits), i.e. the emulator publishes limits for a combination AWS does not offer. The handler itself does ask for the release-scoped refusal (services/service-com-amazonaws-opensearch-amazonopensearchservice/src/ops/describe_instance_type_limits.rs calls crate::state::unoffered_instance_type_refusal(version, Some(instance_type))); the catalog it consults answers "offered": in src/state/instance_types.rs the `or1` family (and likewise `om2`, `or2`, `oi2`) carries `releases: OfferedReleases::SinceOpenSearch(OPENSEARCH_OPTIMIZED_SINCE)` with OPENSEARCH_OPTIMIZED_SINCE = (1, 0), so every OpenSearch release offers it and offers_instance_type() is true for OpenSearch_2.3. Because the same predicate is what CreateDomain and the CloudFormation AWS::OpenSearchService::Domain path consult, the stack under test would also be accepted rather than rolled back; the check stopped at the first divergence, so only the DescribeInstanceTypeLimits response was observed.

Why: a client that uses DescribeInstanceTypeLimits to decide whether a type can run on an engine gets a "yes" where AWS says no, then its CreateDomain (directly or through a stack) succeeds against the emulator and fails in AWS with InvalidTypeException. Validation and rollback logic written against the real service — the CREATE_FAILED reason, the HandlerErrorCode InvalidRequest classification and the stack rollback that frees the DependsOn topic — can never be exercised, so a template that AWS rejects is reported deployable.

Fix: the published instance-type catalog in the opensearch service state — the release scope each OpenSearch-optimized family is entered with — so that a family is offered only from the release AWS introduced it in, and every reader of it (the limits read, CreateDomain/UpdateDomainConfig cluster validation and the listing) refuses the earlier-release pairing with the service's one InvalidTypeException wording.

Traces: cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back (template deployments/domain-instance-type-newer-than-engine.json: EngineVersion OpenSearch_2.3, ClusterConfig.InstanceType or1.medium.search); handler services/service-com-amazonaws-opensearch-amazonopensearchservice/src/ops/describe_instance_type_limits.rs:213-220; catalog services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs:144 and 928-942. No open issue covers this pairing; the nearest one, 20261216T230215Z-opensearch-published-engine-version-catalog-is-stale-getcompatibleversions.md, is about which VERSIONS are published, not which instance types a published version offers.

## Evidence
Check cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back, line 56 of the check:

Expected (AWS): DescribeInstanceTypeLimits(InstanceType='or1.medium.search', EngineVersion='OpenSearch_2.3') is refused — error code 'InvalidTypeException', message 'Invalid instance type: or1.medium.search' (modeled httpError 409). The positive control in the same check passes: the same type on the newest OpenSearch 2.x release returns LimitsByRole['data'], so the fault is engine-scoped, not an unknown type.

Actual (emulator): HTTP 200 with {'LimitsByRole': {'data': {'StorageTypes': [{'StorageTypeName': 'ebs', 'StorageSubTypeName': 'gp2', ...}, {'...gp3'...}, {'...io1'...}], 'InstanceLimits': {'InstanceCountLimits': {'MinimumInstanceCount': 1, 'MaximumInstanceCount': 80}}, 'AdditionalLimits': [{'LimitName': 'MaximumNumberOfDataNodesWithoutMasterNode', ...}]}}}. The harness reports: AssertionError: expected this call to fail, but it succeeded and returned {...}.

Source of the accept: src/state/instance_types.rs enters family "or1" with releases: OfferedReleases::SinceOpenSearch(OPENSEARCH_OPTIMIZED_SINCE) and OPENSEARCH_OPTIMIZED_SINCE = (1, 0), so OfferedReleases::offer() is true for every OpenSearch_X.Y, OpenSearch_2.3 included.

## Steps to Reproduce
1. Boot the emulator and point an opensearch client at it.
2. Call DescribeInstanceTypeLimits(InstanceType='or1.medium.search', EngineVersion='OpenSearch_2.3'). Observed: HTTP 200 with LimitsByRole['data'] populated. Expected: InvalidTypeException, message 'Invalid instance type: or1.medium.search'.
3. Control, which already behaves: call the same operation with EngineVersion set to the newest OpenSearch_2.x release ListVersions advertises — limits are published, so the type itself is known to the catalog.
4. Downstream of the same catalog (not reached by the check, which stops at step 2): CreateDomain(EngineVersion='OpenSearch_2.3', ClusterConfig={'InstanceType': 'or1.medium.search', 'InstanceCount': 1}, EBSOptions={'EBSEnabled': True, 'VolumeType': 'gp3', 'VolumeSize': 20}) must be refused with the same InvalidTypeException, and a CloudFormation stack deploying AWS::SNS::Topic then (DependsOn) that AWS::OpenSearchService::Domain must end ROLLBACK_COMPLETE with the Domain's CREATE_FAILED ResourceStatusReason carrying 'Invalid request provided: Invalid instance type: or1.medium.search ... HandlerErrorCode: InvalidRequest' and the topic deleted.
5. Re-replay cloudformation__opensearch__sns.deploy-opensearch-2-instance-type-newer-than-engine-rejected-and-topic-rolled-back to confirm.
