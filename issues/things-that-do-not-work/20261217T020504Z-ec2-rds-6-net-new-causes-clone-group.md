Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__rds.aurora-clone-with-serverless-v2-scaling-takes-a-db-serverless-instance ec2__rds.aurora-cluster-endpoints-stay-creating-until-the-primary-instance-exists ec2__rds.empty-aurora-cluster-endpoints-stay-creating-until-a-writer-joins ec2__rds.aurora-instance-storage-type-rejected-instance-takes-cluster-storage ec2__rds.dual-stack-db-instance-on-ipv4-only-subnet-group-rejected ec2__rds.modify-db-instance-iops-on-gp2-storage-rejected
Issue-Key: ec2__rds.aurora-clone-with-serverless-v2-scaling-takes-a-db-serverless-instance|run#23|AssertionError|assert isinstance(group, str) and _UUID.fullmatch(group), (
Issue-Key: ec2__rds.aurora-cluster-endpoints-stay-creating-until-the-primary-instance-exists|run#14|AssertionError|assert re.fullmatch(rf"{re.escape(name)}\.cluster-{suffix}", cluster["Endpoint"]), (
Issue-Key: ec2__rds.empty-aurora-cluster-endpoints-stay-creating-until-a-writer-joins|run#12|AssertionError|assert states == {"WRITER": "creating", "READER": "creating"}, (
Issue-Key: ec2__rds.aurora-instance-storage-type-rejected-instance-takes-cluster-storage|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: ec2__rds.dual-stack-db-instance-on-ipv4-only-subnet-group-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2__rds.modify-db-instance-iops-on-gp2-storage-rejected|run#14|AssertionError|assert got == want, f"refusing Iops on gp2 answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# ec2__rds: 6 net-new causes — clone group id never minted, Aurora cluster endpoints published as a bare IP and reported available with no instances, and three storage/network refusals not made or mis-worded

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Six net-new root causes on the RDS surface exercised together with EC2 networking.

Cause 1 of 6: a copy-on-write clone carries no CloneGroupId.
AWS: recorded behavior only (DBCluster.CloneGroupId is a plain String in the Smithy model; AWS documents cloning at AuroraUserGuide/Aurora.Managing.Clone.html). RestoreDBClusterToPointInTime with RestoreType='copy-on-write' puts the clone and its source into one clone group: both DescribeDBClusters envelopes report the same CloneGroupId, a UUID, and the clone reports CrossAccountClone false. A cluster that was never cloned reports no CloneGroupId.
Emulator: the clone's CloneGroupId is absent (None), so the source is never linked to it either.
Why: CloneGroupId is the only way a client can tell which clusters share copy-on-write storage; without it, cost attribution and 'is this a clone of that' checks are impossible.
Fix: the RestoreDBClusterToPointInTime handler plus DBCluster state — mint a clone-group UUID on a copy-on-write restore and stamp it on both the new cluster and its source.
Traces: ec2__rds.aurora-clone-with-serverless-v2-scaling-takes-a-db-serverless-instance.

Cause 2 of 6: an Aurora cluster's writer endpoint is published as a bare IP literal.
AWS: recorded behavior only. DBCluster.Endpoint is a DNS name whose leading label is the DBClusterIdentifier, followed by a 'cluster-<id>' label and the regional rds domain — i.e. '<DBClusterIdentifier>.cluster-<hash>.<region>.rds.amazonaws.com'. ReaderEndpoint has the same shape with 'cluster-ro-'.
Emulator: Endpoint is '127.0.0.1' and ReaderEndpoint is '127.0.0.1:<port>' — a loopback address, with a port glued into the host field for the reader.
Why: a client that resolves the published endpoint, pins a certificate to it, or merely parses it as a hostname gets a value that is neither a name nor routable, and the reader value is not even a bare host. (Open issues 20261208T084530Z-cloudformation-ec2-rds-an-aurora-db-cluster-s and 20261212T055550Z-rds-secretsmanager-rds-an-aurora-cluster-s-readerendpoint-is-published--r2 describe the same publication defect from other checks; neither owns this check's replay key.)
Fix: the DBCluster endpoint serializer/state that builds Endpoint and ReaderEndpoint.
Traces: ec2__rds.aurora-cluster-endpoints-stay-creating-until-the-primary-instance-exists.

Cause 3 of 6: Aurora cluster endpoints are 'available' while the cluster has no instance.
AWS: recorded behavior only (documented at repost.aws/knowledge-center/aurora-endpoints-creating-status). DescribeDBClusterEndpoints for an available cluster with no DB instance reports the WRITER and READER endpoints with Status 'creating'; both move to 'available' only once a writer instance joins.
Emulator: both endpoints read Status 'available' immediately.
Why: 'creating' is the signal a client waits on before trying to connect. Reporting 'available' makes every such wait return at once and the connection attempt fail.
Fix: the DescribeDBClusterEndpoints projection / cluster-endpoint state — derive endpoint status from the cluster's membership rather than from the cluster's own status.
Traces: ec2__rds.empty-aurora-cluster-endpoints-stay-creating-until-a-writer-joins.

Cause 4 of 6: CreateDBInstance accepts a StorageType for an instance inside an Aurora cluster.
AWS: recorded behavior only (StorageType is a plain String on CreateDBInstance in the model; the rule is documented at APIReference/API_CreateDBInstance.html). Creating an Aurora cluster member with StorageType set is refused with ('InvalidParameterCombination', "You can't specify the storage type for a DB instance in an Aurora DB cluster.") — the whole message is fixed text — and no instance and no network interface are created. The same request without StorageType succeeds and the instance reports the cluster's storage type.
Emulator: the create succeeds and returns DBInstanceStatus 'creating'.
Why: the instance-level storage type is silently taken as real although Aurora storage is cluster-level, so a client believes it configured per-instance storage that does not exist.
Fix: the CreateDBInstance handler's validation — refuse StorageType when DBClusterIdentifier names an Aurora cluster, before any state change.
Traces: ec2__rds.aurora-instance-storage-type-rejected-instance-takes-cluster-storage.

Cause 5 of 6: CreateDBInstance accepts NetworkType 'DUAL' on an IPv4-only DB subnet group.
AWS: Smithy binds NetworkTypeNotSupported (awsQueryError code NetworkTypeNotSupported, HTTP 400) to CreateDBInstance exactly for this. The refusal reads "The specified network type DUAL isn't supported by the <db-subnet-group-name> DB subnet group. Use one of the [IPV4] network types with the DB subnet group." — fixed text around two variable parts taken from the request and state: the rejected NetworkType, the DB subnet group name, and the group's own SupportedNetworkTypes list. Nothing is created: DescribeDBInstances then answers ('DBInstanceNotFound', 'DBInstance <id> not found.').
Emulator: the create succeeds and returns DBInstanceStatus 'creating'.
Why: a client gets a database it believes is dual-stack reachable on subnets that carry no IPv6 block at all, and the modeled NetworkTypeNotSupported error is unreachable.
Fix: the CreateDBInstance handler's network-type validation — compare the requested NetworkType against the resolved DB subnet group's SupportedNetworkTypes and raise NetworkTypeNotSupported.
Traces: ec2__rds.dual-stack-db-instance-on-ipv4-only-subnet-group-rejected.

Cause 6 of 6: ModifyDBInstance refuses Iops on gp2 storage with the wrong message.
AWS: recorded behavior only. ModifyDBInstance(Iops=<n>) on a gp2 instance is refused with ('InvalidParameterCombination', 'Invalid storage size for engine name <engine> and storage type io1: <allocated-gib>') — AWS resolves the Iops request to a move to io1 and refuses on io1's storage-size floor first. Fixed text 'Invalid storage size for engine name ', ' and storage type io1: ', with <engine> and <allocated-gib> taken from the instance's own state.
Emulator: it answers ('InvalidParameterCombination', "Iops can't be specified for storage type gp2, whose IOPS follow the volume size") — an emulator-authored sentence that names a rule AWS does not apply here.
Why: the code matches but the message does not, so a client that matches on the message (or a human reading it) is told the wrong reason and does not learn the real remedy — raising AllocatedStorage to io1's minimum, which is exactly what AWS's message points at and what the check's positive control then does successfully.
Fix: the ModifyDBInstance storage validation — order the Iops/StorageType resolution so the io1 storage-size floor is evaluated first and word the message as AWS does.
Traces: ec2__rds.modify-db-instance-iops-on-gp2-storage-rejected.

## Evidence
ec2__rds.aurora-clone-with-serverless-v2-scaling-takes-a-db-serverless-instance — AssertionError: the clone's clone group id is None, not a UUID.

ec2__rds.aurora-cluster-endpoints-stay-creating-until-the-primary-instance-exists — AssertionError: the cluster's writer endpoint '127.0.0.1' is not <name>.cluster-<id>.<region> form.

ec2__rds.empty-aurora-cluster-endpoints-stay-creating-until-a-writer-joins — AssertionError: endpoints of a cluster with no instance read {'WRITER': 'available', 'READER': 'available'}, expected both 'creating'.

ec2__rds.aurora-instance-storage-type-rejected-instance-takes-cluster-storage — AssertionError: expected a refusal, the call succeeded: 'creating'; expected ('InvalidParameterCombination', "You can't specify the storage type for a DB instance in an Aurora DB cluster.").

ec2__rds.dual-stack-db-instance-on-ipv4-only-subnet-group-rejected — AssertionError: expected a refusal, but the call succeeded: 'creating'; expected ('NetworkTypeNotSupported', "The specified network type DUAL isn't supported by the <group> DB subnet group. Use one of the [IPV4] network types with the DB subnet group."). Model: CreateDBInstance lists NetworkTypeNotSupported {httpError: 400, awsQueryError: {code: NetworkTypeNotSupported}}.

ec2__rds.modify-db-instance-iops-on-gp2-storage-rejected — AssertionError: refusing Iops on gp2 answered ('InvalidParameterCombination', "Iops can't be specified for storage type gp2, whose IOPS follow the volume size"), expected ('InvalidParameterCombination', 'Invalid storage size for engine name postgres and storage type io1: 20').

## Steps to Reproduce
Clone group: create an aurora-postgresql cluster with one db.t4g.medium instance, then RestoreDBClusterToPointInTime(RestoreType='copy-on-write', UseLatestRestorableTime=True, SourceDBClusterIdentifier=<source>) and read DescribeDBClusters for the clone — CloneGroupId is absent.
Endpoints: create an Aurora cluster over an own-VPC DB subnet group; read DescribeDBClusters (Endpoint is '127.0.0.1') and DescribeDBClusterEndpoints before adding any instance (WRITER/READER are 'available', not 'creating').
Aurora StorageType: create an aurora-postgresql cluster with StorageType='aurora-iopt1', then CreateDBInstance(DBClusterIdentifier=<cluster>, StorageType='aurora-iopt1') — accepted.
Dual stack: create a VPC with IPv4-only subnets, a DB subnet group over them (SupportedNetworkTypes ['IPV4']), then CreateDBInstance(Engine='postgres', NetworkType='DUAL', DBSubnetGroupName=<group>) — accepted.
Iops on gp2: create a postgres db.t4g.micro with AllocatedStorage=20, StorageType='gp2'; once available call ModifyDBInstance(Iops=3000, ApplyImmediately=True) and compare the refusal message.
