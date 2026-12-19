Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown|_produce_and_consume#25|Timeout|received = [msg.value for msg in consumer]
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: ffc10942db11cc31df19cce1e8ac2730f128e62b

# MSK end-to-end cluster/topic SCRAM produce-consume-teardown still reaches no verdict: the bring-up waiters consume the whole client-sized budget before any assertion

> _Note: this issue was identified against the code base at commit `ffc10942db11cc31df19cce1e8ac2730f128e62b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterV2

## Description
ONE root cause on the emulated kafka (MSK) surface, grounded in one failing behavioral check the suite lists under `### kafka` that the report marks neither ALREADY FILED nor OWNED by an open issue. It dies on the harness's bare per-check ceiling (`Error: Check timed out after 60.0s`) with no stack frame, no HTTP status, no AWS error code and not one assertion evaluated. Every lifecycle transition and every advertised endpoint this sequence waits on is owned by the emulator, so the stall is the emulator's and not the runner's; the check also raises an explicit AssertionError naming kafka-python when the driver is absent, and that message did not appear, so this is not a driver-absent skip.

Related issues that do NOT cover this check id: open 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md and 20261206T000000Z-kafka-msk-sasl-scram-produce-consume-reaches-no-verdict-inside-the-runners-ceiling.md own OTHER check ids in this replay (the report marks those OWNED, this one not); open 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md covers the channel/configuration-delete/replicator/topic-reboot families. Resolved 20261213T131546Z-kafka-msk-end-to-end-lifecycles-reach-no-verdict.md claimed exactly this check and the contract is still unobservable; a resolved issue covers nothing, so it is re-filed here.

Note on what is NOT claimed: the 60.0 s figure is this runner's per-check ceiling and the check's own poll intervals and waiter budgets are the check's. No literal duration is a requirement — the requirement is that each CREATING -> ACTIVE transition and each advertised endpoint's readiness be observable to a client polling at an AWS-sized interval, as they are on real MSK.

Cause 1 of 1: the provisioned cluster and topic CREATING -> ACTIVE spans (and the SASL/SCRAM listener behind the advertised bootstrap string) outlast a client-sized budget, so the end-to-end create -> serve -> delete -> NotFoundException contract reaches no verdict.

AWS: the whole sequence is observable to a polling client. Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): CreateClusterV2 (POST /api/v2/clusters) answers State CREATING; DescribeClusterV2 (GET /api/v2/clusters/{ClusterArn}, NotFoundException errorKind client httpError 404) reports ACTIVE; BatchAssociateScramSecret attaches the secret; CreateTopic (POST /v1/clusters/{ClusterArn}/topics, required ClusterArn label plus TopicName/PartitionCount(@range min 1)/ReplicationFactor(@range min 1)) answers Status (TopicState) CREATING then ACTIVE; GetBootstrapBrokers (GET /v1/clusters/{ClusterArn}/bootstrap-brokers) publishes BootstrapBrokerStringSaslScram (jsonName bootstrapBrokerStringSaslScram) on a host the service actually serves. The data-plane leg is recorded behavior plus the Apache Kafka protocol (outside the Smithy model): a SCRAM-SHA-512 / SASL_SSL producer's record is consumed back from the earliest offset byte-exactly. Teardown is modeled: after DeleteTopic, DescribeTopic answers HTTP 404 Error.Code NotFoundException message 'The requested resource doesn’t exist.' (apostrophe U+2019); after DeleteCluster, DescribeClusterV2 answers the same 404/NotFoundException.

Emulator: `Error: Check timed out after 60.0s` — no frame, no status, no error code. The budget is consumed by the waiters that precede the data plane (CreateClusterV2 -> DescribeClusterV2 ACTIVE, BatchAssociateScramSecret, CreateTopic -> ACTIVE, and the SCRAM listener behind the advertised bootstrap string), so neither the produce/consume round trip nor either post-delete NotFoundException assertion is ever evaluated.

Why: the service's primary happy path AND its deleted-resource refusal contract are both unverifiable. A client cannot tell whether the emulator ever serves SASL/SCRAM, nor whether a deleted topic/cluster really stops resolving — an emulator that keeps serving a deleted cluster is indistinguishable from a correct one here, so teardown correctness is validated against nothing and any client whose integration test creates a cluster and uses it hangs instead of failing.

Fix: the cluster/topic lifecycle timing in the kafka crate's state layer (services/service-com-amazonaws-kafka-kafka) — the CREATING -> ACTIVE spans for the provisioned cluster and for the topic, and whatever gates bootstrap-string publication, must be consumable by a first or second AWS-sized poll instead of outlasting a client's whole budget — plus the SASL/SCRAM listener behind every address GetBootstrapBrokers advertises, which must accept TCP, complete the SCRAM-SHA-512 handshake and serve Produce/Fetch.

Traces: kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 230/277 passed (83.0%), 44 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator serves — the `### kafka` heading answered 226/262 of its checks, so the stall is not a dead emulator).

[mismatch] kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown
  Error: Check timed out after 60.0s  — the complete detail: no stack frame, no HTTP status, no AWS Error.Code, no Kafka protocol error, no assertion evaluated.
  Sequence driven by the check: CreateConfiguration (ACL-enforced server properties) + a SCRAM secret -> CreateClusterV2 provisioned (kafka.m5.large, 2 private ClientSubnets, PublicAccess DISABLED, NumberOfBrokerNodes 2, ClientAuthentication.Sasl.Scram + Sasl.Iam, EncryptionInTransit.ClientBroker=TLS, that ConfigurationInfo) -> poll DescribeClusterV2 for State ACTIVE -> BatchAssociateScramSecret -> grant the SCRAM user its Kafka ACLs -> CreateTopic(PartitionCount=1, ReplicationFactor=2) -> poll to Status ACTIVE -> GetBootstrapBrokers.BootstrapBrokerStringSaslScram -> SCRAM-SHA-512 / SASL_SSL produce and consume one record -> DeleteTopic -> DeleteCluster.
  Expected (never reached): the produced record is consumed back from the earliest offset byte-exactly; after DeleteTopic, DescribeTopic answers 404 NotFoundException 'The requested resource doesn’t exist.'; after DeleteCluster, DescribeClusterV2 answers the same 404 NotFoundException.
  Actual: the run is killed on the bare per-check ceiling inside the bring-up waiters.
  Not a runner defect: the check imports kafka-python and raises a named AssertionError when it is missing; that message is absent, so the driver was present. No TLS/DNS failure of the runner and no account-specific value is involved — every value it waits on is served by the emulator.

Per-run values that are NOT requirements: the generated cluster/topic/configuration/secret names and their `sim2real-*` prefixes, every ARN, the advertised bootstrap host:port literals, VPC/subnet/security-group ids, the account id, timestamps, request ids, and the 60.0 s harness ceiling itself. The requirements are the lifecycle states (cluster CREATING -> ACTIVE, topic CREATING -> ACTIVE, 404 NotFoundException after each delete) and the publication of a bootstrap string on a host the emulator actually serves.

Model evidence (smithy_query on services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): DescribeClusterV2 GET /api/v2/clusters/{ClusterArn}, output ClusterInfo -> Cluster, errors include NotFoundException (client, 404); CreateTopic POST /v1/clusters/{ClusterArn}/topics, output Status -> TopicState, errors include TopicExistsException(409) and UnknownTopicOrPartitionException(404). The SASL/SCRAM handshake and the produce/fetch legs are Apache Kafka protocol, outside the Smithy model.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka, ec2, iam, kms, sts and secretsmanager mounted.
2. CreateConfiguration with ACL-enforced server properties and create a SCRAM secret in Secrets Manager.
3. CreateClusterV2 provisioned: kafka.m5.large, 2 private client subnets, PublicAccess DISABLED, 2 broker nodes, ClientAuthentication.Sasl.Scram + Sasl.Iam, EncryptionInTransit.ClientBroker=TLS, with that ConfigurationInfo.
4. Poll DescribeClusterV2 at an AWS-sized interval and assert State reaches ACTIVE within the first poll or two, well inside a client-sized budget.
5. BatchAssociateScramSecret, grant the SCRAM user its Kafka ACLs, CreateTopic(PartitionCount=1, ReplicationFactor=2) and poll to Status ACTIVE.
6. Read GetBootstrapBrokers.BootstrapBrokerStringSaslScram and, from inside the VPC, complete SCRAM-SHA-512 over SASL_SSL on the first advertised host:port; produce one record and consume it back from the earliest offset byte-exactly.
7. DeleteTopic and assert DescribeTopic answers HTTP 404 NotFoundException 'The requested resource doesn’t exist.'; DeleteCluster and assert DescribeClusterV2 answers the same 404 NotFoundException.
8. Re-replay kafka.e2e-cluster-topic-lifecycle-produce-consume-teardown and confirm it reaches a verdict and passes.
