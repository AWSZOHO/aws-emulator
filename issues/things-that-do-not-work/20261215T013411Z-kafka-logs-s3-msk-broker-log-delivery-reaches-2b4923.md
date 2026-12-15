Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
Issue-Key: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty|<lambda>#1|Timeout|resp = _poll(lambda: msk.get_bootstrap_brokers(ClusterArn=arn),
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kafka#Kafka com.amazonaws.s3#AmazonS3
Issue-Commit: 23ea22dc4379504ff7d339074c7477f0c6475090

# kafka__logs__s3: MSK broker-log delivery reaches no verdict — the provisioned-cluster bring-up behind LoggingInfo.BrokerLogs never settles, so neither the CloudWatch Logs nor the S3 destination is ever read

> _Note: this issue was identified against the code base at commit `23ea22dc4379504ff7d339074c7477f0c6475090`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: a provisioned MSK cluster created with LoggingInfo.BrokerLogs naming a CloudWatch Logs group and an S3 bucket+prefix (Firehose explicitly disabled) never reaches a state in which any of its graded delivery contracts can be observed. The replay ends on a bare harness timeout with bring-up still pending, so the LoggingInfo echo, the wired-log-group delivery, the S3 object delivery and the unwired-group-stays-empty contract are all unmeasured.

AWS: the configuration surface is modeled. Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): CreateCluster POST /v1/clusters, code 200, requires brokerNodeGroupInfo, clusterName (@length 1..64), kafkaVersion (@length 1..128) and numberOfBrokerNodes (@range 1..15), and accepts optional loggingInfo (LoggingInfo), encryptionInfo, clientAuthentication, configurationInfo and tags; it answers clusterArn/clusterName/state (ClusterState enum), and its modeled errors are BadRequestException 400, ConflictException 409, ForbiddenException 403, UnauthorizedException 401, TooManyRequestsException 429, InternalServerErrorException 500, ServiceUnavailableException 503 — none of which is a stall. DescribeClusterV2 GET /api/v2/clusters/{ClusterArn} answers 200 with clusterInfo (Cluster), which carries Provisioned.LoggingInfo.BrokerLogs back verbatim and a terminal State. GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers answers 200 with bootstrapBrokerString for a PLAINTEXT listener. The DELIVERY behaviour itself is recorded behavior only (MSK broker-log vended logging): the recording shows the cluster advancing CREATING -> ACTIVE, GetBootstrapBrokers publishing a non-empty PLAINTEXT bootstrap string whose hosts accept TCP on 9092 from inside the cluster's own VPC and answer a hand-framed ApiVersions request with error_code 0, and — after a topic is created and records are produced — Apache Kafka broker log lines (a log4j level token together with an org.apache.kafka/kafka. logger name) appearing both via logs FilterLogEvents on the WIRED log group and as non-empty gzip objects under the configured S3 prefix, while a second log group of the same age that LoggingInfo does not name stays empty.
Emulator: the check reaches no verdict at all. The suite's only detail is `Error: Check timed out after 60.0s`. None of the check's own bounded waits had completed (cluster terminal state, bootstrap publication, in-VPC TCP/ApiVersions acceptance, first wired log event), so the emulator never produced a response to compare for any graded call. No status, error code or message is asserted to diverge here, because none was produced: the divergence is that the CreateCluster -> terminal-state -> GetBootstrapBrokers -> serving-PLAINTEXT-broker -> broker-log-delivery sequence never terminates. Hypothesis: the provisioned-cluster lifecycle does not advance to a terminal state and/or GetBootstrapBrokers never publishes a reachable endpoint inside a client-sized budget; the replay cannot say which link stalls.
Why: a client that wires MSK broker logs to CloudWatch Logs and S3 gets neither the LoggingInfo echo it reads back nor a single delivered log line, and cannot distinguish 'not delivered yet' from 'never delivered'. Every MSK observability/audit workflow — and any poll written against a terminal cluster state plus a serving bootstrap endpoint — hangs silently instead of succeeding or failing.
Fix: the kafka provisioned-cluster lifecycle (the CreateCluster handler and the cluster state it must advance to a terminal ACTIVE, plus GetBootstrapBrokers' endpoint readiness and reachability), together with the broker-log delivery behind LoggingInfo.BrokerLogs, which must publish Apache-Kafka-formatted lines into the wired CloudWatch Logs group and non-empty gzip objects under the configured S3 prefix while leaving an unwired group empty.
Traces: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty. This replay does NOT report that check as owned by any open issue. Open issues that describe the same cause but that do not carry its current replay key, named so they can be de-duplicated rather than re-discovered: 20261210T034411Z-kafka-logs-s3-msk-broker-log-delivery-reaches-966779.md, 20261202T023459Z-kafka-logs-s3-msk-broker-log-delivery-still-bd4f88.md, 20261201T135845Z-kafka-logs-s3-msk-broker-log-delivery-reaches.md, 20261120T141649Z-kafka-logs-s3-the-msk-broker-log-delivery-3d9d0a.md, 20261118T131546Z-kafka-logs-s3-the-msk-broker-log-delivery--r2.md. Related bring-up stalls in the same service: 20261125T225220Z-kafka-msk-bring-up-never-completes-inside-a-client.md.

## Evidence
Replay output (simparity-behavioral-aws-v1), section `### kafka__logs__s3` — 0/1 (0%), 1 failed:

  #### [mismatch] kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
  Error: Check timed out after 60.0s

Expected (AWS): after CreateCluster with LoggingInfo.BrokerLogs = {CloudWatchLogs:{Enabled:true,LogGroup:<wired-group>}, S3:{Enabled:true,Bucket:<bucket>,Prefix:<prefix>}, Firehose:{Enabled:false}} —
  1. DescribeClusterV2 answers 200 and echoes Provisioned.LoggingInfo.BrokerLogs with CloudWatchLogs.Enabled == true and CloudWatchLogs.LogGroup == <wired-group>, S3.Enabled == true with S3.Bucket == <bucket> and S3.Prefix == <prefix>, Firehose.Enabled == false, and State == ACTIVE;
  2. GetBootstrapBrokers answers 200 with a non-empty BootstrapBrokerString whose every entry is <host>:<port>;
  3. that endpoint accepts TCP on 9092 from inside the cluster's own VPC and answers a hand-framed ApiVersions request with error_code 0;
  4. logs FilterLogEvents on <wired-group> returns events containing an Apache Kafka broker log line, non-empty gzip objects appear under s3://<bucket>/<prefix>, and <unwired-group> holds no events.

Actual (emulator): none of 1-4 is reached. The run is killed by the harness ceiling with no response recorded for any graded call, so there is no HTTP status, error code or error message to quote — the emulator refused nothing and answered nothing; the sequence simply never terminates. Cluster name, bucket name, log-group names, broker hosts, ports, object keys and the measured first-event latency are per-run values and form no part of the requirement; the requirement is the terminal state, the published reachable endpoint, and delivery to exactly the wired destinations.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; kafka, logs and s3 are all bootstrapped and serving.
2. Stand up the in-VPC executor: a VPC with two subnets in distinct AZs, a self-referencing security group admitting tcp/9092 among its own members, and a Lambda function with VpcConfig on those subnets; confirm the function really executes inside that VPC.
3. logs CreateLogGroup twice (one 'wired' group that LoggingInfo will name, one left out of LoggingInfo); s3 CreateBucket for the log destination.
4. kafka CreateCluster: provisioned, NumberOfBrokerNodes=2 (one per client subnet), InstanceType kafka.t3.small, KafkaVersion 3.9.x, EncryptionInfo.EncryptionInTransit.ClientBroker=PLAINTEXT, ClientAuthentication.Unauthenticated.Enabled=true, and LoggingInfo.BrokerLogs = {CloudWatchLogs:{Enabled:true,LogGroup:<wired>}, S3:{Enabled:true,Bucket:<bucket>,Prefix:<prefix>}, Firehose:{Enabled:false}}.
5. Poll DescribeClusterV2 until State is terminal and assert the BrokerLogs echo; then call GetBootstrapBrokers and poll for a non-empty BootstrapBrokerString.
6. From the in-VPC Lambda, connect to each bootstrap entry on 9092 and send a hand-framed ApiVersions request; then CreateTopics (3 partitions) and produce 20 records.
7. Read logs FilterLogEvents on <wired> for an Apache Kafka broker log line, list s3://<bucket>/<prefix> for a non-empty gzip object and decode it, and confirm <unwired> holds no events.
8. Observe that steps 5-7 are never reached: the run is terminated by the harness budget with bring-up still pending and no response recorded for any graded call.
9. Equivalently: re-replay check kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty.
