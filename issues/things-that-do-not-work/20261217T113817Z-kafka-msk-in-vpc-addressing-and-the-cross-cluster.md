Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected kafka.e2e-replicator-cross-cluster-topic-sync-teardown
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected|run#15|AssertionError|assert prefixes == ["b-1", "b-2"], f"broker host prefixes are {prefixes!r}"
Issue-Key: kafka.e2e-replicator-cross-cluster-topic-sync-teardown|_poll_until#31|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 571a03520c3b2e3eabc02f520ff2af8f9aa2d1be

# MSK in-VPC addressing and the cross-cluster replicator lifecycle diverge: GetBootstrapBrokers publishes IP-literal hosts instead of per-broker b-N cluster DNS names, and the Replicator end-to-end sequence reaches no verdict (2 causes)

> _Note: this issue was identified against the code base at commit `571a03520c3b2e3eabc02f520ff2af8f9aa2d1be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBootstrapBrokers

## Description
TWO net-new root causes in the kafka service, bundled. Neither failing check is marked ALREADY FILED or OWNED by an open issue in the replay report.

=== Cause 1 of 2: GetBootstrapBrokers returns host:port entries whose host is an IP literal, so a provisioned cluster has no per-broker b-N names and no shared cluster DNS name ===
Failing check: kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models GetBootstrapBrokers as GET /v1/clusters/{ClusterArn}/bootstrap-brokers returning bootstrapBrokerStringSaslIam (and the Tls/SaslScram/public/VPC-connectivity/IPv6 variants) as __string. The CONTENT is recorded behavior only, and AWS documents it (https://docs.aws.amazon.com/msk/latest/developerguide/get-bootstrap-cli.html): for an N-broker provisioned cluster the string is a comma-separated list of N entries, each 'host:port', where host is a DNS NAME of the form b-<index>.<cluster-dns-name> — the first label is literally 'b-' + the 1-based broker index, and every entry shares the SAME remaining cluster DNS suffix, which itself resolves inside the VPC to all N broker addresses while each b-<index> name resolves to exactly one of them and an index the cluster does not have is NXDOMAIN. The STRUCTURE (N entries, distinct b-<index> first labels for indices 1..N, one common suffix, the port) is the requirement; the concrete suffix, the addresses and the port are per-environment values and are not.
Emulator: for a 2-broker provisioned cluster (kafka.t3.small, NumberOfBrokerNodes=2, SASL/IAM, TLS) the SASL/IAM bootstrap string does list two entries, but their hosts are IP literals: splitting each host on '.' yields first labels ['127', '127'] where AWS yields ['b-1', 'b-2']. There is therefore no per-broker name, no common cluster DNS name shared by the entries, and nothing for the in-VPC resolver to answer per broker or to refuse for an unlisted index.
Why: a client that addresses one broker (per-broker connections, partition-leader pinning, a sidecar that resolves b-1.<cluster> to pin an AZ, MSK tooling that parses the index out of the first label, and anything that resolves the cluster DNS name to enumerate brokers) cannot do any of it; a 2-broker cluster is indistinguishable from a 1-broker one at the addressing layer, and the NXDOMAIN contract for a non-existent broker index cannot be exercised at all.
Related open issues named for the fixer but NOT covering this check: 20261126T200529Z-kafka-getbootstrapbrokers-advertises-one-distinct-broker-host-for-a.md (one distinct host / two identical entries) and 20261207T035340Z-kafka-msk-getbootstrapbrokers-publishes-unreachable-per-broker-hosts-for.md (CloudFormation-deployed cluster). This check is listed with neither owner, and the divergence here is the SHAPE of the host (an IP literal, no b-N label at all), not the count or reachability.
Fix: the GetBootstrapBrokers handler / the cluster's broker-endpoint projection in the kafka crate — mint per-broker DNS names b-<index>.<cluster-dns-name> for indices 1..NumberOfBrokerNodes over one cluster DNS name, and serve those names (not raw addresses) in every bootstrap string variant, with the in-VPC resolver answering the cluster name with all broker addresses, each b-<index> with its own, and NXDOMAIN for an index the cluster does not have.
Traces: kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected (assert prefixes == ['b-1','b-2'], got ['127','127']).

=== Cause 2 of 2: the cross-cluster Replicator end-to-end sequence never settles, so the contract reaches no verdict ===
Failing check: kafka.e2e-replicator-cross-cluster-topic-sync-teardown.
AWS: recorded behavior only. The sequence is: create the replicator service-execution role, create a source and a target provisioned cluster (3 client subnets x 1 broker, the Replicator minimum), wait both ACTIVE, CreateReplicator, wait ReplicatorState RUNNING, CreateTopic on the source, observe the topic appear in the target cluster's ListTopics, then DeleteTopic and DeleteReplicator each ending in independently observed absence (NotFoundException). On AWS each of those states is reached; in an emulator every one of them is expected to settle in seconds, which is what the per-check budget is sized for.
Emulator: the check is killed by its budget — 'Check timed out after 60.0s' — before any assertion is reached, so the replication contract (a source topic created after the replicator is RUNNING appearing on the target, and the two deletes ending in observed absence) gets NO verdict. Hypothesis: one of the awaited transitions (cluster CREATING->ACTIVE for the two clusters, or ReplicatorState ->RUNNING) does not settle promptly, which is the same family as fixed issue 20261213T131546Z-kafka-msk-end-to-end-lifecycles-reach-no-verdict.md (it named this cross-cluster Replicator sequence) and open issue 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md; neither owns this check's replay key.
Why: a client cannot validate any replicator-backed topology against this emulator — the whole CreateReplicator -> RUNNING -> replicate -> teardown path is unobservable, and a regression anywhere in it cannot be detected.
Fix: the asynchronous state machines behind provisioned CreateCluster/CreateClusterV2 and CreateReplicator in the kafka crate — make the awaited transitions settle in emulator time so the sequence completes, and make the post-RUNNING source->target topic propagation observable through the target cluster's ListTopics.
Traces: kafka.e2e-replicator-cross-cluster-topic-sync-teardown.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 225/277 passed (81.2%), 49 mismatched, 3 errored, 0 skipped, 0 unloadable; bootstrap_signal false (kafka itself answered 221/262 of its checks, so the service is serving).

Cause 1 — [mismatch] kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected
  check_kafka_kafka_cluster_dns_name_answers_every_broker_in_vpc_and_unlisted_broker_index_rejected.py, line 273, in run
    assert prefixes == ["b-1", "b-2"], f"broker host prefixes are {prefixes!r}"
  AssertionError: broker host prefixes are ['127', '127']
  Context from the check: cluster created with Provisioned{InstanceType kafka.t3.small, NumberOfBrokerNodes 2, ClientSubnets <2 subnets>, KafkaVersion 3.9.x, Sasl/Iam enabled, EncryptionInTransit ClientBroker TLS, PublicAccess DISABLED}; after State ACTIVE it polls GetBootstrapBrokers for BootstrapBrokerStringSaslIam, splits on ',', strips ':<port>', and asserts (a) two entries, (b) first labels ['b-1','b-2'], (c) both entries share one cluster DNS suffix, then resolves that suffix (2 A records inside the subnets), each broker name (1 A record each, matching the cluster name's set) and b-3.<cluster> (NXDOMAIN, rcode 3). Assertion (a) passed; (b) failed, so (c) and the whole resolver contract were never reached.
  Requirement vs per-run values: REQUIRED are N host:port entries for an N-broker cluster, hosts that are DNS names whose first label is 'b-<index>' for each index 1..N, one shared cluster DNS suffix across the entries, resolution of the suffix to all broker addresses and of each b-<index> to one of them, and NXDOMAIN for an unlisted index. NOT requirements: the concrete suffix/domain, the broker IP addresses, the port number, the cluster name/uuid, the subnets or the region of the run.
  Model evidence: GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers, success 200, output bootstrapBrokerStringSaslIam etc. as __string.

Cause 2 — [mismatch] kafka.e2e-replicator-cross-cluster-topic-sync-teardown
  Error: Check timed out after 60.0s — killed before any assertion in the body ran, so no verdict on replication or teardown.
  Context from the check: creates the service-execution role, discovers 3 subnets + SG, creates source and target provisioned clusters (3x1 broker, the documented Replicator minimum), waits each ACTIVE, CreateReplicator (with retry), waits ReplicatorState RUNNING (FAILED is terminal), CreateTopic on the source, polls the target cluster's ListTopics for the topic, then DeleteTopic and DeleteReplicator each verified by an independent read returning NotFoundException.
  Requirement vs per-run values: REQUIRED is that these transitions settle so the sequence can be observed at all; the wall-clock number, the cluster/replicator names and ARNs, the subnets and the region are per-run values and are not requirements.

## Steps to Reproduce
Cause 1:
1. Build and boot the emulator from this checkout with kafka, ec2, sts (and lambda/iam for the in-VPC resolver relay) mounted.
2. CreateClusterV2 a provisioned cluster with NumberOfBrokerNodes=2 over 2 client subnets (kafka.t3.small, KafkaVersion 3.9.x, Sasl/Iam enabled, EncryptionInTransit ClientBroker TLS, PublicAccess DISABLED) and wait for State ACTIVE.
3. Call GetBootstrapBrokers and read BootstrapBrokerStringSaslIam. Split on ',', strip ':<port>' from each entry and assert the two hosts' first labels are exactly ['b-1','b-2'] and that both hosts share the same remaining cluster DNS suffix.
4. From inside the cluster's VPC, resolve the shared suffix (expect 2 A records, both inside the client subnets' CIDRs), resolve each b-<index> host (expect exactly 1 A record each, together equal to the cluster name's set), and resolve b-3.<suffix> (expect NXDOMAIN, rcode 3, no addresses).
5. Re-replay kafka.kafka-cluster-dns-name-answers-every-broker-in-vpc-and-unlisted-broker-index-rejected.

Cause 2:
1. With kafka, iam, ec2 and sts mounted, create a replicator service-execution role, then create a source and a target provisioned cluster with 3 client subnets x 1 broker each and wait for both to reach ACTIVE.
2. CreateReplicator between them and poll DescribeReplicator until ReplicatorState is RUNNING (treat FAILED as terminal).
3. CreateTopic on the source cluster and poll the TARGET cluster's ListTopics until the topic appears.
4. DeleteTopic and DeleteReplicator, and confirm each by an independent read that answers NotFoundException.
5. Confirm the whole sequence completes well inside the suite's 60 s per-check budget, then re-replay kafka.e2e-replicator-cross-cluster-topic-sync-teardown.
