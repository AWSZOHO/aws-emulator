Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
Issue-Key: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty|_poll#1|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kafka#Kafka com.amazonaws.s3#AmazonS3
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# kafka__logs__s3: an MSK provisioned cluster with LoggingInfo.BrokerLogs never reaches an observable ACTIVE data plane, so broker-log delivery to CloudWatch Logs and S3 reaches no verdict

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterV2

## Description
Cause 1 of 1: a provisioned MSK cluster created with LoggingInfo.BrokerLogs wired to a CloudWatch log group and an S3 prefix never settles into a state the check can observe, so the contract that broker log lines reach exactly the destinations named in LoggingInfo (and that a log group left OUT of LoggingInfo stays empty) is never evaluated.

AWS: Smithy: kafka CreateClusterV2 (POST /api/v2/clusters, 200) returns clusterArn/state (ClusterState) and DescribeClusterV2 (GET /api/v2/clusters/{ClusterArn}) returns ClusterInfo with the Provisioned.LoggingInfo.BrokerLogs the cluster was created with; AWS drives the cluster from CREATING to ACTIVE and then GetBootstrapBrokers publishes a BootstrapBrokerString whose brokers accept TCP on 9092 and serve the Kafka protocol. The delivery itself is recorded behavior only: with BrokerLogs.CloudWatchLogs enabled, INFO-level broker log events appear in the named log group (in per-broker streams) shortly after ACTIVE, and with BrokerLogs.S3 enabled a non-empty object appears under <prefix>/AWSLogs/<account>/, while a second, unwired log group receives nothing.

Emulator: the check is killed with `Check timed out after 60.0s` — the entire per-check budget is spent in bring-up, before either destination is read. The scenario allows 2700s for DescribeClusterV2 to report ACTIVE, 300s for GetBootstrapBrokers to publish a BootstrapBrokerString and a further window for the endpoint to accept TCP and serve a metadata request; none of those observable conditions is reached inside the harness budget, so neither the CloudWatch-Logs leg, the S3 leg, nor the unwired-group absence leg produces a verdict. The emulator reports no error and no FAILED state: CreateClusterV2 is accepted and the promised state never arrives.

Why: any client that creates an MSK cluster and waits for ACTIVE (every console, CLI `wait`, CDK or Terraform flow) blocks indefinitely instead of getting a cluster or a terminal failure. Because the cluster never becomes observable, the whole broker-log destination contract — which destinations MSK honours and which it must leave empty — is untestable, and a product relying on MSK broker logs reaching CloudWatch Logs or S3 gets nothing with no diagnostic.

Fix: the kafka provisioned-cluster lifecycle (CreateClusterV2/DescribeClusterV2 state progression to ACTIVE and GetBootstrapBrokers endpoint publication) in the kafka service state/handlers, and the broker-log delivery path that must write to the LoggingInfo.BrokerLogs CloudWatchLogs log group and S3 prefix once the cluster is ACTIVE. Several look-alike open issues exist (e.g. 20261215T013411Z-kafka-logs-s3-msk-broker-log-delivery-reaches-2b4923.md, 20261202T023459Z-kafka-logs-s3-msk-broker-log-delivery-still-bd4f88.md) but none carries this check's replay key; de-duplicate against them.

Traces: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty.

## Evidence
Expected: CreateClusterV2 with Provisioned.LoggingInfo.BrokerLogs {CloudWatchLogs: {Enabled: true, LogGroup: <wired group>}, S3: {Enabled: true, Bucket: <bucket>, Prefix: <prefix>}} returns state CREATING, DescribeClusterV2 reaches State ACTIVE and echoes that BrokerLogs struct, GetBootstrapBrokers publishes a BootstrapBrokerString that accepts TCP on 9092 and serves a Kafka metadata request, broker log events then appear in the wired log group and a non-empty object under <prefix>/AWSLogs/<account>/, while the second, unwired log group stays empty for the measured absence window.
Actual: [mismatch] kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty — `Check timed out after 60.0s`. The cluster never reaches an observable ACTIVE/served state inside the budget, so none of the three delivery legs (wired CloudWatch group, S3 prefix, unwired group absence) is ever read and the check's own DELIVERY_UNIMPLEMENTED marker is never reached either.

## Steps to Reproduce
1. logs CreateLogGroup twice (one wired, one deliberately left out of LoggingInfo); s3 CreateBucket.
2. kafka CreateClusterV2 with a Provisioned request: 2 kafka.t3.small brokers across 2 client subnets, KafkaVersion 3.9.x, PLAINTEXT/unauthenticated, Provisioned.LoggingInfo.BrokerLogs CloudWatchLogs -> the wired group and S3 -> <bucket>/<prefix>.
3. Poll DescribeClusterV2 for State ACTIVE, then GetBootstrapBrokers for BootstrapBrokerString, then connect to 9092 from inside the VPC.
4. Observe the cluster never becomes observable/served and the per-check budget is exhausted in bring-up.
5. Re-replay: kafka__logs__s3.msk-broker-logs-reach-cloudwatch-logs-and-s3-while-an-unwired-log-group-stays-empty
