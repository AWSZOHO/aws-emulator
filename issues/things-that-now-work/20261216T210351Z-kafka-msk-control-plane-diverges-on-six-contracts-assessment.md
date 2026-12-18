Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.assessment-describe-and-list-agree-with-what-create-set kafka.broker-type-assessment-lifecycle kafka.assessment-standard-target-instance-type-rejected kafka.cluster-create-enhanced-monitoring-outside-enum-refused kafka.cluster-v2-storage-mode-outside-enum-refused kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster kafka.describe-cluster-reports-zookeeper-connect-string-only-once-active kafka.topic-reassignment-refused-on-single-broker-type-cluster
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.assessment-describe-and-list-agree-with-what-create-set|run#17|AssertionError|assert re.fullmatch(rf"{owner}:assessment/{re.escape(shaped.group(1))}/[^/]+", arn), (
Issue-Key: kafka.broker-type-assessment-lifecycle|run#17|AssertionError|assert shape.match(assessment_arn), f"assessment ARN {assessment_arn!r} is not {shape.pattern!r}"
Issue-Key: kafka.assessment-standard-target-instance-type-rejected|_error#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kafka.cluster-create-enhanced-monitoring-outside-enum-refused|run#5|AssertionError|assert got == (403, "AccessDeniedException", denied), (
Issue-Key: kafka.cluster-v2-storage-mode-outside-enum-refused|run#5|AssertionError|assert bad == want, f"storage mode {mode!r} answered {bad!r}, expected {want!r}"
Issue-Key: kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster|run#27|AssertionError|assert transit == {"ClientBroker": "TLS", "InCluster": True}, (
Issue-Key: kafka.describe-cluster-reports-zookeeper-connect-string-only-once-active|run#9|AssertionError|assert early == [], f"DescribeCluster carried ZookeeperConnectString while in states {early!r}"
Issue-Key: kafka.topic-reassignment-refused-on-single-broker-type-cluster|run#7|AssertionError|assert absent == {"start-absent-cluster": no_cluster, "stop-absent-cluster": no_cluster}, (
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: dd731f52fa96cc4c66227a518b90407c87980019

# MSK control plane diverges on six contracts: assessment ARN shape, assessment target-type validation, off-enum create refusals, omitted-encryption default, ZookeeperConnectString during CREATING, and topic-reassignment not-found text (6 causes)

> _Note: this issue was identified against the code base at commit `dd731f52fa96cc4c66227a518b90407c87980019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssessment

## Description
SIX net-new root causes from the behavioral replay, all in the kafka service. None of the eight failing checks below is marked ALREADY FILED (no scaffold stub) or OWNED by an open issue. Open kafka issues that look adjacent but do NOT cover any of these: 20261213T194033Z-kafka-msk-resource-not-found-refusals-diverge-on-the.md (UpdateConnectivity/DescribeReplicator not-found, not topic-reassignment), 20261117T225957Z-kafka-msk-response-payloads-omit-modeled-fields-tagging-204s.md (omitted fields, not these), 20261214T101811Z-kafka-msk-deletereplicator-not-found-message-carries-an-invalid.md. A fixer must close all six causes before submitting.

=== Cause 1 of 6: CreateAssessment builds the AssessmentArn with an extra cluster-name segment ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models CreateAssessment as POST /v1/clusters/{ClusterArn}/assessments returning AssessmentArn (__stringMax2048). Recorded behavior only: the assessment ARN is 'arn:<partition>:kafka:<region>:<account>:assessment/<cluster-uuid>/<assessment-id>' — exactly TWO path segments after 'assessment/': the cluster's uuid part (the segment that follows the cluster name in the cluster ARN) and the assessment's own id. The cluster NAME does not appear.
Emulator: it returns 'arn:aws:kafka:<region>:<account>:assessment/<cluster-name>/<cluster-uuid>/<assessment-id>' — three segments, mirroring the whole cluster ARN tail including the cluster name.
Why: the ARN is the assessment's identity. A client that parses it to recover the assessment id or the owning cluster (or matches it against an IAM resource pattern such as .../assessment/<uuid>/*) reads the wrong component, and policies written against real MSK ARNs do not match.
Fix: the AssessmentArn construction in the CreateAssessment handler/state of the kafka crate (and whatever DescribeAssessment/ListAssessments echo).
Traces: kafka.assessment-describe-and-list-agree-with-what-create-set, kafka.broker-type-assessment-lifecycle.

=== Cause 2 of 6: CreateAssessment accepts a Standard TargetInstanceType for an UPDATE_BROKER_TYPE assessment ===
AWS: CreateAssessment models BadRequestException (400) among its errors and AssessmentParameters.TargetInstanceType as an optional string (documented 'for example, express.m7g.large'). Recorded behavior: an UPDATE_BROKER_TYPE assessment whose TargetInstanceType is a Standard broker type (e.g. kafka.m7g.large) is refused with BadRequestException and the message, all fixed text, 'The targetInstanceType value is not valid.', and NO assessment is created (ListAssessments for the cluster stays empty). The same request naming an Express type (express.m7g.large) is accepted and listed.
Emulator: the Standard target is accepted — HTTP 200 with an AssessmentArn, AssessmentType UPDATE_BROKER_TYPE and Status IN_PROGRESS — so the refusal never happens and the request leaves an assessment behind.
Why: a client validating its migration tooling never learns that only Express targets are assessable; it proceeds to poll an assessment that real MSK would never have created, and its negative-path handling for the invalid-target class is untested and unreachable.
Fix: the CreateAssessment handler's validation of AssessmentParameters.TargetInstanceType in the kafka crate — refuse a non-Express target for UPDATE_BROKER_TYPE with the modeled BadRequestException and that message, before any state is written.
Traces: kafka.assessment-standard-target-instance-type-rejected.

=== Cause 3 of 6: an enum value outside the modeled enum in a cluster create is answered 400 BadRequestException 'Invalid request body' instead of the recorded 403 access-denied refusal ===
AWS: Smithy models EnhancedMonitoring as an enum of DEFAULT|PER_BROKER|PER_TOPIC_PER_BROKER|PER_TOPIC_PER_PARTITION (CreateCluster, POST /v1/clusters) and ProvisionedRequest.StorageMode as LOCAL|TIERED (CreateClusterV2, POST /api/v2/clusters). Recorded behavior only: a value outside those sets — and a legal value in the wrong case, e.g. 'per_broker' or 'tiered' — is refused with HTTP 403, error code AccessDeniedException and the message 'User: <caller-principal-arn> is not authorized to perform: kafka:<OperationName> on resource: *'; fixed text is 'User: ', ' is not authorized to perform: ', ' on resource: *', with the caller ARN taken from the request's credentials and the action name being the operation called (kafka:CreateCluster, kafka:CreateClusterV2). This refusal comes BEFORE every other check: the same request with a legal value (PER_TOPIC_PER_PARTITION / TIERED) gets past it and is refused only for its subnets, with HTTP 400, BadRequestException and 'One or more of the specified client subnets don’t exist.' (apostrophe U+2019).
Emulator: both off-enum requests are answered (400, 'BadRequestException', 'Invalid request body') — the wrong status, the wrong error class, and a message that is the emulator's own generic prose rather than any MSK text.
Why: the status and error class drive client branching — 403/access-denied stops a deployment and pages an operator, 400 is retried or surfaced as a user input error — and 'Invalid request body' names neither the member nor the operation, so an operator reading the emulator's answer cannot tell what real MSK would say. A client exercising its enum-validation path therefore validates against prose no MSK response produces.
Fix: the request-deserialization/refusal path for CreateCluster and CreateClusterV2 in the kafka crate — an unmodeled enum token must produce the recorded 403 access-denied refusal for the called action ahead of subnet and other validation, not a generic body-parse 400.
Traces: kafka.cluster-create-enhanced-monitoring-outside-enum-refused, kafka.cluster-v2-storage-mode-outside-enum-refused.

=== Cause 4 of 6: a CreateCluster that omits EncryptionInfo entirely defaults client-broker encryption to TLS_PLAINTEXT instead of TLS ===
AWS: Smithy models CreateCluster.EncryptionInfo as optional and ClientBroker as TLS|TLS_PLAINTEXT|PLAINTEXT (the member's own doc gives TLS_PLAINTEXT as the default WHEN encryptionInTransit is supplied without clientBroker). Recorded behavior: when the create request carries no EncryptionInfo at all, the resulting ACTIVE cluster reads EncryptionInfo.EncryptionInTransit == {'ClientBroker': 'TLS', 'InCluster': true} from both DescribeCluster and DescribeClusterV2, and GetBootstrapBrokers accordingly serves only BootstrapBrokerStringTls (on port 9094) with no plaintext BootstrapBrokerString.
Emulator: DescribeCluster reports {'ClientBroker': 'TLS_PLAINTEXT', 'InCluster': True} for that same request — it applies the member-level default to an absent EncryptionInfo.
Why: a client that omits EncryptionInfo gets a cluster that, in the emulator, also accepts plaintext client connections and publishes a plaintext bootstrap string. Security posture checks and conformance scans validated here pass on a configuration real MSK would never produce, and client code selecting a bootstrap string by the reported ClientBroker takes the plaintext branch.
Fix: the CreateCluster/CreateClusterV2 default-materialization in the kafka crate's cluster state — an omitted EncryptionInfo must materialize ClientBroker TLS with InCluster true, distinct from the TLS_PLAINTEXT default that applies when encryptionInTransit is supplied without clientBroker.
Traces: kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster.

=== Cause 5 of 6: DescribeCluster carries ZookeeperConnectString while the cluster is still CREATING ===
AWS: Smithy models ClusterInfo.ZookeeperConnectString as an optional member. Recorded behavior only: the member is absent from every DescribeCluster read of a ZooKeeper-mode cluster that has not reached ACTIVE, and appears only once the cluster is ACTIVE (then as a stable comma-separated list of distinct host:port endpoints sharing one port).
Emulator: DescribeCluster returns ZookeeperConnectString on reads taken while State is 'CREATING' (observed on two consecutive CREATING reads of the same cluster).
Why: ZookeeperConnectString's presence is the signal clients use to know the metadata endpoints exist. A client that keys off it — connecting or starting admin tooling as soon as the member appears — is handed endpoints for brokers that are not yet provisioned, and bring-up code that waits on the member instead of on State skips its wait entirely.
Fix: the DescribeCluster/DescribeClusterV2 serializer (or the state that populates it) in the kafka crate — populate ZookeeperConnectString only for a cluster in ACTIVE, and omit the member otherwise.
Traces: kafka.describe-cluster-reports-zookeeper-connect-string-only-once-active.

=== Cause 6 of 6: Start/StopTopicReassignment on a cluster that does not exist answer the generic not-found sentence instead of naming the cluster ===
AWS: Smithy models StartTopicReassignment (POST /v1/clusters/{ClusterArn}/topic-reassignments) and StopTopicReassignment (POST /v1/clusters/{ClusterArn}/topic-reassignments/{TopicReassignmentOperationArn}/stop) with NotFoundException (404) among their errors. Recorded behavior only: for a well-formed own-account cluster ARN the service holds no cluster for, both answer NotFoundException with the message 'The cluster <cluster-arn> doesn't exist.' — fixed text 'The cluster ' and " doesn't exist." around the ClusterArn copied from the request. (Contrast the unknown-operation case on an EXISTING cluster, where StopTopicReassignment answers the bare generic 'The requested resource doesn’t exist.')
Emulator: both calls answer NotFoundException with 'The requested resource doesn’t exist.' — the right code, but the generic sentence, with the cluster ARN never interpolated, so the absent-cluster case is indistinguishable from the absent-operation case.
Why: the message is part of the refusal contract. A client or runbook that distinguishes 'the cluster is gone' from 'that reassignment id is unknown' by message text — the only thing separating them, since both are NotFoundException — cannot tell them apart, and log-based alerting matching the recorded MSK text never fires.
Fix: the not-found construction in the topic-reassignment handlers of the kafka crate — when ClusterArn resolves to no cluster, emit the cluster-naming message and keep the generic sentence for an unresolvable reassignment operation ARN.
Traces: kafka.topic-reassignment-refused-on-single-broker-type-cluster.

## Evidence
Behavioral replay simparity-behavioral-aws-v1 against the emulator built from this checkout: 220/277 passed, 54 mismatched, 3 errored; kafka 216/262.

Cause 1:
[mismatch] kafka.assessment-describe-and-list-agree-with-what-create-set
  AssertionError: CreateAssessment returned AssessmentArn 'arn:aws:kafka:<region>:<account>:assessment/<cluster-name>/<cluster-uuid>-1/<assessment-id>' for cluster 'arn:aws:kafka:<region>:<account>:cluster/<cluster-name>/<cluster-uuid>-1' (expected ...:assessment/<cluster-uuid>-1/<one segment>)
[mismatch] kafka.broker-type-assessment-lifecycle
  AssertionError: assessment ARN 'arn:aws:kafka:<region>:<account>:assessment/<cluster-name>/<cluster-uuid>-1/<assessment-id>' is not '^arn:aws:kafka:<region>:<account>:assessment/[^/]+/[^/]+$'

Cause 2:
[mismatch] kafka.assessment-standard-target-instance-type-rejected
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'AssessmentArn': ..., 'AssessmentType': 'UPDATE_BROKER_TYPE', 'Status': 'IN_PROGRESS'} — expected BadRequestException / 'The targetInstanceType value is not valid.' for TargetInstanceType 'kafka.m7g.large'.

Cause 3:
[mismatch] kafka.cluster-create-enhanced-monitoring-outside-enum-refused
  AssertionError: monitoring level 'PER_CLUSTER' answered (400, 'BadRequestException', 'Invalid request body'), expected (403, 'AccessDeniedException', 'User: <caller-arn> is not authorized to perform: kafka:CreateCluster on resource: *')
[mismatch] kafka.cluster-v2-storage-mode-outside-enum-refused
  AssertionError: storage mode 'ARCHIVE' answered (400, 'BadRequestException', 'Invalid request body'), expected (403, 'AccessDeniedException', 'User: <caller-arn> is not authorized to perform: kafka:CreateClusterV2 on resource: *')
  Both checks also assert the lower-case legal value ('per_broker', 'tiered') is refused the same way, and that the legal value (PER_TOPIC_PER_PARTITION / TIERED) reaches the subnet check: (400, 'BadRequestException', 'One or more of the specified client subnets don’t exist.').

Cause 4:
[mismatch] kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster
  AssertionError: DescribeCluster EncryptionInTransit was {'ClientBroker': 'TLS_PLAINTEXT', 'InCluster': True}, expected TLS and InCluster true (CreateCluster sent no EncryptionInfo at all). The check goes on to require DescribeClusterV2 to agree and GetBootstrapBrokers to serve only BootstrapBrokerStringTls on port 9094.

Cause 5:
[mismatch] kafka.describe-cluster-reports-zookeeper-connect-string-only-once-active
  AssertionError: DescribeCluster carried ZookeeperConnectString while in states ['CREATING', 'CREATING']

Cause 6:
[mismatch] kafka.topic-reassignment-refused-on-single-broker-type-cluster
  AssertionError: refusals for a cluster that does not exist differ from what is expected: {'start-absent-cluster': ('NotFoundException', 'The requested resource doesn’t exist.'), 'stop-absent-cluster': ('NotFoundException', 'The requested resource doesn’t exist.')} — expected ('NotFoundException', "The cluster <cluster-arn> doesn't exist.") for both.

Requirement vs per-run values throughout: required are the ARN shapes, statuses, error codes and the fixed text of each message (with names/ARNs/principals interpolated from the request and state). NOT requirements: the generated cluster/assessment names, uuids, account id, region, host names, ports of generated endpoints, timestamps or request ids of any single run.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka (plus ec2 and sts for networks/identity) mounted.
2. Cause 1: CreateClusterV2 a provisioned two-broker cluster, wait for ACTIVE, then CreateAssessment(AssessmentType='UPDATE_BROKER_TYPE', AssessmentParameters={'TargetInstanceType':'express.m7g.large'}). Assert the AssessmentArn matches ^arn:<partition>:kafka:<region>:<account>:assessment/[^/]+/[^/]+$ and that its first segment is the cluster ARN's uuid segment, not the cluster name.
3. Cause 2: on an ACTIVE standard (kafka.m7g.large) cluster call CreateAssessment with AssessmentParameters={'TargetInstanceType':'kafka.m7g.large'}. Assert BadRequestException with Message 'The targetInstanceType value is not valid.' and that ListAssessments on the cluster stays empty; then assert the same call with 'express.m7g.large' is accepted and listed.
4. Cause 3: call CreateCluster with EnhancedMonitoring='PER_CLUSTER' (then 'per_broker') and nonexistent ClientSubnets; assert HTTP 403, AccessDeniedException, 'User: <caller-arn> is not authorized to perform: kafka:CreateCluster on resource: *'. Call again with 'PER_TOPIC_PER_PARTITION' and assert HTTP 400 / BadRequestException / 'One or more of the specified client subnets don’t exist.'. Repeat with CreateClusterV2 Provisioned.StorageMode='ARCHIVE' / 'tiered' / 'TIERED' and kafka:CreateClusterV2.
5. Cause 4: CreateCluster with NO EncryptionInfo member, wait for ACTIVE, and assert DescribeCluster and DescribeClusterV2 both report EncryptionInTransit {'ClientBroker':'TLS','InCluster':true} and that GetBootstrapBrokers has no BootstrapBrokerString, only BootstrapBrokerStringTls on port 9094.
6. Cause 5: CreateCluster a ZooKeeper-mode cluster and poll DescribeCluster from the moment of create; assert no read whose State != 'ACTIVE' contains ZookeeperConnectString, and that the ACTIVE read does.
7. Cause 6: build a well-formed own-account cluster ARN no cluster exists for and call StartTopicReassignment and StopTopicReassignment on it; assert NotFoundException with Message "The cluster <that ARN> doesn't exist." for both, while an unknown TopicReassignmentOperationArn on an EXISTING cluster keeps answering 'The requested resource doesn’t exist.'
8. Re-replay: kafka.assessment-describe-and-list-agree-with-what-create-set, kafka.broker-type-assessment-lifecycle, kafka.assessment-standard-target-instance-type-rejected, kafka.cluster-create-enhanced-monitoring-outside-enum-refused, kafka.cluster-v2-storage-mode-outside-enum-refused, kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster, kafka.describe-cluster-reports-zookeeper-connect-string-only-once-active, kafka.topic-reassignment-refused-on-single-broker-type-cluster.
