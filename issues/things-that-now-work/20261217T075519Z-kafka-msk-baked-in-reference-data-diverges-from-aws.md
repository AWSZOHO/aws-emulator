Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-catalog-get-compatible-kafka-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-catalog-get-compatible-kafka-versions kafka-catalog-list-kafka-versions kafka-provisioned-topic-admin-lifecycle
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|GetCompatibleKafkaVersions|2xx->2xx|$.compatibleKafkaVersions[*]
Issue-Key: kafka|ListKafkaVersions|2xx->2xx|$.kafkaVersions[*]
Issue-Key: kafka|DescribeTopic|2xx->2xx|$.configs
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7

# MSK baked-in reference data diverges from AWS: the Kafka version catalogs and the default topic configs (3 causes)

> _Note: this issue was identified against the code base at commit `eae8cc0f40ac2fdc2ef53ffbe4538195f82542d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListKafkaVersions

## Description
THREE net-new root causes from the wire replay of simparity-wire-aws-v1, all in the kafka (MSK) service. None carries a stub_path or an owned_by. The shared fault: the static reference data the emulator serves — the Apache Kafka version catalog, the upgrade-compatibility matrix and the default topic configuration set — does not match what MSK returns, in membership, ordering and per-entry values. No open kafka issue covers it; 20261117T225957Z-kafka-msk-response-payloads-omit-modeled-fields-tagging-204s.md concerns omitted modeled members, not the content of these catalogs. A fixer must close all three causes before submitting.

=== Cause 1 of 3: GetCompatibleKafkaVersions returns the wrong upgrade matrix — entries missing, extra, mis-ordered and with wrong targetVersions ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models GetCompatibleKafkaVersions as GET /v1/compatible-kafka-versions returning CompatibleKafkaVersions, a list of CompatibleKafkaVersion {sourceVersion, targetVersions}. Recorded behavior only: the response is a fixed catalog in which each sourceVersion appears once, in a stable order, paired with exactly the set of versions MSK will upgrade it to — e.g. the KRaft source '3.9.x.kraft' carries three targets including '4.2.x.kraft', the ZooKeeper sources '2.4.1.1', '3.3.2', '3.5.1', '3.6.0', '3.1.1', '3.2.0', '3.3.1', '3.4.0' each carry exactly the two targets '3.8.x' and '3.9.x', and sources such as '3.7.x.kraft' carry five targets.
Emulator: the list diverges at 35 of 38 positions — it shifts the catalog by one from index 3 onward, emits sourceVersions the recording does not have at that position (e.g. '3.8.link', '4.2.x.kraft') some with an EMPTY targetVersions list, and widens the target sets of the ZooKeeper sources (e.g. '2.4.1.1' -> ['3.6.0','3.7.x','3.8.x','3.9.x'] instead of ['3.8.x','3.9.x']).
Why: this response IS the upgrade contract — a client picks its UpdateClusterKafkaVersion target from it. Against the emulator it offers upgrade paths MSK rejects, omits ones MSK allows, and sees sources with no targets at all, so upgrade-planning logic validated here is wrong in production.
Fix: the compatibility catalog data behind the GetCompatibleKafkaVersions handler in the kafka crate (and the ordering with which it is serialized).
Traces: kafka-catalog-get-compatible-kafka-versions#task#1.

=== Cause 2 of 3: ListKafkaVersions reports the wrong lifecycle status for several versions and carries an entry the catalog does not have ===
AWS: Smithy models ListKafkaVersions as GET /v1/kafka-versions returning KafkaVersions, a list of KafkaVersion {version, status} where status is the KafkaVersionStatus enum ACTIVE|DEPRECATED. Recorded behavior only: the catalog pairs each version string with its current lifecycle status — '3.6.0', '3.7.x' and '3.7.x.kraft' are DEPRECATED, while '3.9.x' and '3.9.x.kraft' are ACTIVE — and contains no version beyond that recorded set.
Emulator: it inverts those statuses ('3.6.0', '3.7.x', '3.7.x.kraft' served as ACTIVE; '3.9.x' served as DEPRECATED), emits a version string the recorded catalog does not contain ('3.8.link'), and appends a trailing extra entry ('4.2.x.kraft', DEPRECATED) where the recording has none.
Why: status is what clients and guardrails use to refuse creating a cluster on a deprecated version and to schedule upgrades off one. An emulator that calls a deprecated version ACTIVE lets such a check pass on a version MSK would flag, and calling an active version DEPRECATED triggers spurious upgrade work; '3.8.link' is not a version string any client can use.
Fix: the version-catalog data behind the ListKafkaVersions handler in the kafka crate — the version set, each entry's status, and the serialized order.
Traces: kafka-catalog-list-kafka-versions#task#1.

=== Cause 3 of 3: DescribeTopic serves a default topic `configs` blob that differs from the topic defaults MSK reports ===
AWS: Smithy models DescribeTopic as GET /v1/clusters/{ClusterArn}/topics/{TopicName} with Configs (jsonName `configs`) a string. Recorded behavior only: for a topic created without explicit overrides, `configs` is a base64-encoded JSON object holding the complete default Kafka topic configuration — every key MSK reports, each with its default value (cleanup.policy=delete, compression.type=producer, flush.messages and flush.ms=9223372036854775807, max.message.bytes=1048588, message.format.version=3.0-IV1, min.insync.replicas=1, remote.storage.enable=false, retention.bytes=-1, segment.bytes=1073741824, unclean.leader.election.enable=true, and so on) — and the same blob is returned on every later read of that unchanged topic.
Emulator: the blob it serves for the same topic decodes to a different default set, so the comparison fails on both the first read after create and the later read of the unchanged topic.
Why: `configs` is how a client reads a topic's effective settings; tooling that diffs a topic against the defaults, or asserts a specific key's default before overriding it, reads values MSK never reports and reaches the wrong conclusion about what a topic is configured to do.
Fix: the default topic-configuration map used by the DescribeTopic serializer / topic state in the kafka crate — it must materialize the full recorded default key set with the recorded default values.
Traces: kafka-provisioned-topic-admin-lifecycle#task#8 (also #task#12).

Requirement vs per-run values: required are the catalog membership, per-entry status/targetVersions and the default config key/value set. NOT requirements: the cluster name, ARN, uuid, broker hosts, timestamps or request ids of any single recorded run.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 308/342 steps passed, 34 mismatched, score 90.1%.

Cause 1 — kafka-catalog-get-compatible-kafka-versions#task#1 (GetCompatibleKafkaVersions), status 200 -> 200, 35 diverging list positions, e.g.:
  $.compatibleKafkaVersions[1]: expected {'sourceVersion': '3.9.x.kraft', 'targetVersions': ['4.1.x.kraft','4.2.x.kraft','4.0.x.kraft']}, got {'sourceVersion': '3.9.x.kraft', 'targetVersions': ['4.1.x.kraft','4.0.x.kraft']}
  $.compatibleKafkaVersions[3]: expected {'sourceVersion': '3.7.x.kraft', 'targetVersions': ['4.1.x.kraft','3.8.x.kraft','3.9.x.kraft','4.2.x.kraft','4.0.x.kraft']}, got {'sourceVersion': '3.8.link', 'targetVersions': []}
  $.compatibleKafkaVersions[4]: expected {'sourceVersion': '2.4.1.1', 'targetVersions': ['3.8.x','3.9.x']}, got {'sourceVersion': '3.7.x.kraft', 'targetVersions': [...]}
  $.compatibleKafkaVersions[5..9]: each expected source ('3.3.2','3.5.1','3.6.0','3.1.1','3.2.0') with targetVersions ['3.8.x','3.9.x'], got the previous source shifted by one and target sets widened to ['3.6.0','3.7.x','3.8.x','3.9.x']
  $.compatibleKafkaVersions[11]: expected {'sourceVersion': '3.3.1', ...}, got {'sourceVersion': '4.2.x.kraft', 'targetVersions': []}
Cause 2 — kafka-catalog-list-kafka-versions#task#1 (ListKafkaVersions), status 200 -> 200:
  $.kafkaVersions[23]: expected {'version': '3.6.0', 'status': 'DEPRECATED'}, got {'version': '3.6.0', 'status': 'ACTIVE'}
  $.kafkaVersions[25]: expected {'version': '3.7.x', 'status': 'DEPRECATED'}, got ACTIVE
  $.kafkaVersions[26]: expected {'version': '3.7.x.kraft', 'status': 'DEPRECATED'}, got ACTIVE
  $.kafkaVersions[29]: expected {'version': '3.9.x', 'status': 'ACTIVE'}, got {'version': '3.8.link', 'status': 'DEPRECATED'}
  $.kafkaVersions[30]: expected {'version': '3.9.x.kraft', 'status': 'ACTIVE'}, got {'version': '3.9.x', 'status': 'DEPRECATED'}
  $.kafkaVersions[35]: extra (expected nothing, got {'version': '4.2.x.kraft', 'status': 'DEPRECATED'})
Cause 3 — kafka-provisioned-topic-admin-lifecycle#task#8 (DescribeTopic, affected also #task#12), status 200 -> 200:
  $.configs: value_mismatch — the expected base64 blob decodes to the full default topic config object ({"cleanup.policy":"delete","compression.gzip.level":"-1","compression.lz4.level":"9","compression.type":"producer","compression.zstd.level":"3","delete.retention.ms":"86400000","file.delete.delay.ms":"60000","flush.messages":"9223372036854775807","flush.ms":"9223372036854775807",...,"unclean.leader.election.enable":"true"}); the served blob diverges from it and the same divergence repeats on the later read of the unchanged topic.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with the kafka service mounted, then replay simparity-wire-aws-v1.
2. Cause 1: GET /v1/compatible-kafka-versions with no clusterArn. Assert the compatibleKafkaVersions list matches the recorded catalog element-for-element: each sourceVersion appears once, in the recorded order, with its recorded targetVersions set; assert no entry has an empty targetVersions list and that no sourceVersion outside the recorded set (e.g. '3.8.link') appears.
3. Cause 2: GET /v1/kafka-versions. Assert the kafkaVersions list matches the recorded catalog, in particular status DEPRECATED for '3.6.0', '3.7.x' and '3.7.x.kraft' and ACTIVE for '3.9.x' and '3.9.x.kraft', with no '3.8.link' entry and no trailing entry past the recorded last one.
4. Cause 3: create a provisioned cluster, CreateTopic with no config overrides, then GET /v1/clusters/{clusterArn}/topics/{topicName}. Base64-decode `configs` and assert it equals the recorded default topic configuration object key-for-key and value-for-value; repeat the read later in the lifecycle and assert it is unchanged.
5. Re-replay: kafka-catalog-get-compatible-kafka-versions#task#1, kafka-catalog-list-kafka-versions#task#1, kafka-provisioned-topic-admin-lifecycle#task#8 and #task#12.

## Resolution

Causes 1 and 2 are FIXED and replay clean: the version catalog now publishes each version
exactly once under the lifecycle status the service honours (3.6.0, 3.6.0.1, 3.7.x and
3.7.x.kraft deprecated; 3.8.x through 4.2.x.kraft offered) with no spelling the service does
not publish, and the upgrade table publishes one row per source whose targets are the
versions still offered above it on its own build line plus the one KRaft crossing — the
derivation every other answer about an upgrade already used.
`kafka|ListKafkaVersions|2xx->2xx|$.kafkaVersions[*]` and
`kafka|GetCompatibleKafkaVersions|2xx->2xx|$.compatibleKafkaVersions[*]` replay clean.

Cause 3 is NOT fixed. `kafka|DescribeTopic|2xx->2xx|$.configs` stays OPEN. The operation
answers the topic's effective configuration from state — every key Apache Kafka defines at
the topic level at its published default, Amazon MSK's documented broker default where it
differs, the topic's own entries on top, compact and key-sorted — which is what this report
describes as the requirement and what its quoted decoding of the recorded blob matches at
its first nine keys and its last. Nine reconstructions of the recorded blob were built and
replayed (the full set as served; without the two Kafka 3.9 tiered-disablement keys; without
the two throttled-replica keys; without all four; with min.insync.replicas=2; without the two
keys Kafka 4.0 removed; with the cluster's broker properties merged in; the same set as
`name=value` lines; only the entries the topic sets; the defaults without those entries; and
the member omitted) and every one still diverged, so the residual difference is in content
neither Apache Kafka's published topic-level configuration nor MSK's documented default
configuration names, and the replay harness withholds the recorded value from a fixer. The
path was left unchanged rather than fitted to one recording.
