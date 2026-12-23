Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created
Issue-Key: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created|_code_and_message#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: b8bb5f1cf1af18eeb2603e9a8905a20384acf419

# logs__redshift: EnableLogging is accepted against a cluster that is still provisioning instead of being refused with InvalidClusterState (1 cause)

> _Note: this issue was identified against the code base at commit `b8bb5f1cf1af18eeb2603e9a8905a20384acf419`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableLogging

## Description
Cause 1 of 1: EnableLogging against a cluster that has not finished provisioning is accepted and turns logging on, instead of being refused.

AWS: audit logging can only be enabled on a cluster that has finished provisioning. While the cluster is still coming up, EnableLogging is refused. Smithy: EnableLogging declares InvalidClusterStateFault (awsQueryError code 'InvalidClusterState', HTTP 400) among its errors, alongside ClusterNotFoundFault and the S3-specific faults. Recorded behavior: the InvalidClusterState message for this class is the fixed text "Logging cannot be enabled at this time. Please try again later." — the whole message is fixed, with no values drawn from the request or state. A refused EnableLogging must also leave DescribeLoggingStatus reporting LoggingEnabled false.

Emulator: EnableLogging(ClusterIdentifier=<freshly created cluster>, LogDestinationType='cloudwatch', LogExports=['connectionlog']) issued right after CreateCluster returns HTTP 200 with {'LoggingEnabled': True, 'LogDestinationType': 'cloudwatch', 'LogExports': ['connectionlog']}. No error is raised at all, so the InvalidClusterState branch is unreachable.

Why: a client that enables audit logging as part of its provisioning sequence is told the configuration took effect on a warehouse that is not up. It never receives AWS's retry signal, so it skips the retry loop AWS requires, and against real AWS the same sequence fails where it succeeded here. It also cannot test that a refused EnableLogging leaves logging off.

Fix: the EnableLogging handler's validation in the redshift crate must gate on the cluster's status and refuse with InvalidClusterState (HTTP 400) and AWS's fixed message while the cluster has not reached 'available'. Note this guard is only observable once CreateCluster admits a cluster in a transient 'creating' status — the emulator currently reports 'available' on the first read after create, which is filed separately as Cause 1 of the 'redshift' cluster-state-machine issue from this same sweep; that cause is under the 'redshift' service heading, this one under 'logs__redshift', so both must be closed.

Traces: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created.

## Evidence
logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created:
AssertionError: expected the call to be refused, but it succeeded: {'LoggingEnabled': True, 'LogDestinationType': 'cloudwatch', 'LogExports': ['connectionlog'], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Expected (AWS): HTTP 400, Error.Code 'InvalidClusterState', Error.Message "Logging cannot be enabled at this time. Please try again later." (entirely fixed text), followed by DescribeLoggingStatus(ClusterIdentifier=<id>) reporting LoggingEnabled false.
Actual (emulator): HTTP 200, LoggingEnabled true, LogDestinationType 'cloudwatch', LogExports ['connectionlog'] — logging is switched on against a cluster that has not finished provisioning, and no refusal is ever produced.

The check's later positive leg (after waiting for 'available', the identical EnableLogging succeeds and the CloudWatch Logs group /aws/redshift/cluster/<cluster-id>/connectionlog appears) was never reached, so it is the missing refusal — not the happy path — that this issue reports.

## Steps to Reproduce
1. redshift.CreateClusterSubnetGroup over the VPC's subnets.
2. redshift.CreateCluster(ClusterIdentifier=<id>, ClusterType='single-node', NodeType=<an orderable single-node type>, MasterUsername=..., MasterUserPassword=..., DBName=..., PubliclyAccessible=False, ClusterSubnetGroupName=<group>).
3. Without waiting, call redshift.EnableLogging(ClusterIdentifier=<id>, LogDestinationType='cloudwatch', LogExports=['connectionlog']).
4. Observe HTTP 200 with LoggingEnabled true, rather than HTTP 400 InvalidClusterState with "Logging cannot be enabled at this time. Please try again later."
5. redshift.DescribeLoggingStatus(ClusterIdentifier=<id>) confirms logging was switched on while the cluster was still provisioning.
