Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.describe-usage-limits-filters-by-feature-and-tag redshift.describe-usage-limits-page-size-out-of-range-rejected redshift.usage-limit-feature-rejects-mismatched-limit-type redshift.usage-limit-non-positive-amount-rejected redshift.usage-limit-second-disable-per-feature-rejected
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.describe-usage-limits-filters-by-feature-and-tag|_await#2|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Key: redshift.describe-usage-limits-page-size-out-of-range-rejected|_await#2|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Key: redshift.usage-limit-feature-rejects-mismatched-limit-type|_await#2|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Key: redshift.usage-limit-non-positive-amount-rejected|_await#2|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Key: redshift.usage-limit-second-disable-per-feature-rejected|_await#2|AssertionError|raise AssertionError(f"{what} did not hold within {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 1c6deddb36120babed22177b8eda9c7d39df669c

# redshift: a freshly created single-node cluster is still 'creating' at the only read a client session permits, so five usage-limit control-plane behaviours reach no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `1c6deddb36120babed22177b8eda9c7d39df669c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: a cluster created by CreateCluster is not observable as settled ('available') inside a client's session, so every check that must own a cluster before exercising the usage-limit surface dies in bring-up and NONE of the usage-limit behaviours behind it is ever exercised.

AWS: CreateCluster returns the cluster with ClusterStatus 'creating' and the cluster then settles to 'available' on its own; a client polls DescribeClusters until the status is settled and only then operates on it. Smithy (redshift 2012-12-01): CreateUsageLimit input {ClusterIdentifier, FeatureType (UsageLimitFeatureType enum), LimitType (UsageLimitLimitType enum), Amount (Long), Period, BreachAction, Tags}, errors ClusterNotFoundFault(404/ClusterNotFound), InvalidClusterStateFault(400/InvalidClusterState), InvalidUsageLimitFault(400/InvalidUsageLimit), UsageLimitAlreadyExistsFault(400/UsageLimitAlreadyExists); DescribeUsageLimits is @paginated(inputToken=Marker, outputToken=Marker, items=UsageLimits, pageSize=MaxRecords). The five blocked checks assert these AWS behaviours, none of which was reached: (a) spectrum accepts only LimitType DATA_SCANNED and concurrency-scaling only TIME, the crossed pair refused 'InvalidParameterValue' with message '<FEATURE> feature supports only following LimitTypes: [<ALLOWED>]' — the sentence is fixed text, <FEATURE> is the requested FeatureType upper-cased and <ALLOWED> the LimitType(s) that feature does support; (b) a non-positive Amount refused on create and on modify with 'InvalidUsageLimit' / 'Usage limit amount can not be a non-positive value.' (fixed text, no interpolation) and the stored Amount unchanged; (c) a second DISABLE limit on one feature refused with 'InvalidParameterValue' / 'Only one DISABLE usage limit allowed per feature' (fixed text); (d) DescribeUsageLimits accepts MaxRecords 20..100, refuses 19 and 101 and returns no Marker for a single page; (e) DescribeUsageLimits filters by FeatureType and by TagKeys/TagValues. Each created limit's UsageLimitId must be a UUID.

Emulator: immediately after CreateCluster returns, DescribeClusters(ClusterIdentifier=<id>) reports ClusterStatus 'creating', and the cluster is never read as 'available' before the client's session ends — all five checks abort inside their own-cluster helper with 'cluster <id> reaching a settled state did not hold within <budget>s; last read \'creating\'' and not one usage-limit call is made. Hypothesis (mechanism, not stated by the model or a recording): the creating -> available transition is owed to the emulator's own clock via PROVISIONING_SPAN, and a cluster addressed by a client that cannot advance that clock is therefore never read as settled; the request/response pair itself is well-formed, the state simply never leaves the transient status within a session.

Why: a client that provisions a Redshift cluster and polls DescribeClusters before configuring it — which is the only documented way to use CreateCluster — blocks forever against this emulator, and every control-plane surface that requires an available cluster (usage limits here, and by the same route anything else gated on ClusterStatus) is unreachable. Code written against AWS that waits for 'available' never proceeds, and the five refusals above can never be regression-tested.

Fix: the cluster provisioning settlement in the redshift service state — the creating -> available transition and the clock it is measured against — so a cluster created by CreateCluster becomes readable as 'available' within an ordinary client's polling session, after which the CreateUsageLimit/ModifyUsageLimit/DescribeUsageLimits validation above can be exercised.

Traces: the five failing checks below; the transition span is declared in services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs:241 (PROVISIONING_SPAN) and documented at state.rs:43-47.

No open issue covers these five checks: the nearest, 20261217T043109Z-logs-redshift-enablelogging-is-accepted-against-a-cluster.md, is about EnableLogging NOT being refused while a cluster provisions, not about a cluster failing to leave provisioning.

## Evidence
Expected (AWS): CreateCluster -> ClusterStatus 'creating', then DescribeClusters reports 'available' and the usage-limit assertions run: crossed feature/LimitType refused 'InvalidParameterValue: SPECTRUM feature supports only following LimitTypes: [DATA_SCANNED]' and 'InvalidParameterValue: CONCURRENCY_SCALING feature supports only following LimitTypes: [TIME]' with no limit stored; Amount 0 and -1 refused 'InvalidUsageLimit: Usage limit amount can not be a non-positive value.' on both create and modify with the stored Amount unchanged; a second DISABLE limit per feature refused 'InvalidParameterValue: Only one DISABLE usage limit allowed per feature'; DescribeUsageLimits MaxRecords 19 and 101 refused, 20 and 100 returning the cluster's limits once each with no Marker; FeatureType and tag filters selecting the matching limits.

Actual (emulator), identical in all five checks:
  AssertionError: cluster <cluster-id> reaching a settled state did not hold within <budget>s; last read 'creating'
  raised from the checks' _own_cluster -> _await helper, where the only DescribeClusters read taken after CreateCluster returned 'creating'. Observed cluster ids this run (per-run values, not part of the requirement): sim2real-rs-ulflt-*, sim2real-rs-ulpage-*, sim2real-rs-ulmix-*, sim2real-rs-ulamt-*, sim2real-rs-uldis-*. No CreateUsageLimit, ModifyUsageLimit or DescribeUsageLimits call was ever issued, so the emulator's answers to them are unknown for this run.

## Steps to Reproduce
1. CreateCluster(ClusterIdentifier=<id>, NodeType='ra3.large', ClusterType='single-node', DBName='dev', MasterUsername='awsuser', MasterUserPassword=<valid>, PubliclyAccessible=false, Encrypted=true, AutomatedSnapshotRetentionPeriod=1, Tags=[{Key:'sim2real',Value:<check>}]).
2. Poll DescribeClusters(ClusterIdentifier=<id>) and read Clusters[0].ClusterStatus: it is 'creating' and is never read as 'available' for the life of the client session.
3. Because step 2 never settles, the follow-on calls are never reached: CreateUsageLimit(ClusterIdentifier=<id>, FeatureType='spectrum', LimitType='time', Amount=11, Period='monthly', BreachAction='log') (expect InvalidParameterValue 'SPECTRUM feature supports only following LimitTypes: [DATA_SCANNED]'), CreateUsageLimit(... FeatureType='concurrency-scaling', LimitType='time', Amount=0 ...) (expect InvalidUsageLimit 'Usage limit amount can not be a non-positive value.'), a second BreachAction='disable' limit on one feature (expect InvalidParameterValue 'Only one DISABLE usage limit allowed per feature'), and DescribeUsageLimits(ClusterIdentifier=<id>, MaxRecords=19|101) (expect refusal) / MaxRecords=20|100 (expect all limits, no Marker).
