Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-answers-every-query-whatever-the-token pi.list-available-resource-metrics-answers-one-page-whatever-the-token pi.list-available-resource-dimensions-metric-other-than-db-load-rejected
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-answers-every-query-whatever-the-token|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-metrics-answers-one-page-whatever-the-token|_source_instance#2|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-dimensions-metric-other-than-db-load-rejected|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: b06cbcddff6206750eb2f9d0067bbbc3f4d966a5

# pi: a PI-enabled RDS DB instance is never observed reaching 'available' by the polling client — all three remaining pi data-plane/pagination checks die in their source-instance bring-up with DBInstanceStatus still 'creating'

> _Note: this issue was identified against the code base at commit `b06cbcddff6206750eb2f9d0067bbbc3f4d966a5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: every pi check that has to stand up its OWN Performance-Insights-enabled MySQL DB instance before it can call Performance Insights never observes that instance leaving DBInstanceStatus 'creating', so none of the pi behaviour under test is ever exercised. All three surviving failures below die in the same `_source_instance` helper, at `AssertionError: the source instance was still 'creating' at its deadline`, before a single GetResourceMetrics / ListAvailableResourceMetrics / ListAvailableResourceDimensions call is made.

AWS: recorded behavior only. Smithy (rds model, DBInstance$DBInstanceStatus): "The current state of this database" — the model documents neither the value set's timing nor any duration, and CreateDBInstance / DescribeDBInstances document none either. What the recordings establish is the ORDER and the observability of the two states: CreateDBInstance answers 200 with the instance in 'creating', and a client that polls DescribeDBInstances(DBInstanceIdentifier=<id>) observes 'available', after which Endpoint{Address,Port}, PerformanceInsightsEnabled=true and the instance's DbiResourceId are usable against pi. The requirement is that a POLLING client makes progress — not an elapsed wall-clock time, which AWS never states.

Emulator: the creating -> available transition is owed to the host's wall clock rather than to the caller's next read. `services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_instance.rs` stores the new record with `status: crate::state::DB_INSTANCE_STATUS_CREATING` and `(pending_status, ready_at) = crate::state::provisioning_to(DB_INSTANCE_STATUS_AVAILABLE, None)`; `services/service-com-amazonaws-rds-amazonrdsv19/src/state.rs` makes that due at `Instant::now() + STATUS_TRANSITION_DELAY` (`PendingStatus::in_a_moment`, `provisioning_to`), materialised only when a later request settles the record. A client whose poll budget has no wall-clock time left therefore reads 'creating' on its only read and gives up, and the three checks below report exactly that at their deadline. The instance is NOT permanently stuck: in the same replay, `pi.describe-dimension-keys-sorted-by-load-descending` — which waits on the botocore `db_instance_available` waiter (Delay=2, MaxAttempts=900) instead of a budget-derived deadline — got all the way past the wait to its MySQL connect, so the status does land once enough host time passes. The divergence is that observing 'available' depends on how much wall-clock time the client has to burn rather than on how many times it reads.

Why: a client that creates a DB instance and polls it back — the wait-then-use shape every one of these checks uses, and the shape every RDS SDK waiter implements — concludes the instance is still being provisioned and abandons the run. Everything behind that instance is then unreachable: GetResourceMetrics answering every queried metric in one page with no NextToken and ignoring a NextToken it never issued, ListAvailableResourceMetrics answering one page whatever the token, and ListAvailableResourceDimensions refusing a Metric other than db.load. No HTTP status or error code diverges — every call is answered 200; the divergence is the state the read reports.

Fix: the DB-instance lifecycle in the RDS service's state — `src/state.rs` (`provisioning_to`, `PendingStatus::in_a_moment` / `in_a_moment_after`, `STATUS_TRANSITION_DELAY`) and the create handler that writes it (`src/ops/create_db_instance.rs`) — so the owed creating -> available transition falls due in terms of the caller's reads (the create's own response reports 'creating'; the transition is due by the time the next DescribeDBInstances of that instance is served) rather than after a fixed host-clock span. Note this is the RDS crate even though the failing checks are reported under the pi service heading, and it is the same clock-owed-transition shape already reported for another service in the open issue 20261214T063037Z-redshift-a-new-cluster-s-creating-available-transition.md, which does not cover these RDS/pi checks.

Traces: pi.get-resource-metrics-answers-every-query-whatever-the-token, pi.list-available-resource-metrics-answers-one-page-whatever-the-token, pi.list-available-resource-dimensions-metric-other-than-db-load-rejected.

## Evidence
Expected (AWS): CreateDBInstance(DBInstanceIdentifier=<name>, Engine='mysql', DBInstanceClass='db.t3.medium', AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, MultiAZ=False, PubliclyAccessible=False, EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName=<sng>, VpcSecurityGroupIds=[<sg>]) answers 200 with DBInstanceStatus 'creating'; a client polling DescribeDBInstances observes DBInstanceStatus 'available' with PerformanceInsightsEnabled true, and then exercises pi against the instance's DbiResourceId.

Actual (emulator), identically in all three checks (fixed text; the quoted state is the value read from the emulator):
  AssertionError: the source instance was still 'creating' at its deadline
raised at `_source_instance` in each check after its DescribeDBInstances poll loop, so GetResourceMetrics / ListAvailableResourceMetrics / ListAvailableResourceDimensions are never called.

Counter-evidence that the state is not stuck but only unobservable to a budgeted poller: in the SAME replay, pi.describe-dimension-keys-sorted-by-load-descending — which waits with the botocore 'db_instance_available' waiter (Delay=2, MaxAttempts=900) rather than a budget-derived deadline — passed the wait and reached its MySQL connect on the published Endpoint.

Source of the behaviour: services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_instance.rs — 'status: crate::state::DB_INSTANCE_STATUS_CREATING.to_string(), pending_status: Some(provisioning), ready_at' with the comment 'A newly created DB instance is not yet usable: RDS answers `creating`, and the instance reaches `available` on its own. The due instant is stored on the record, so nothing sleeps on this thread.'; services/service-com-amazonaws-rds-amazonrdsv19/src/state.rs — 'pub fn provisioning_to(status: &str, source_ready_at: Option<Instant>)' returning 'PendingStatus::in_a_moment(status)' whose 'due_at: Instant::now() + STATUS_TRANSITION_DELAY'.

## Steps to Reproduce
1. CreateSecurityGroup + CreateDBSubnetGroup in the replay network.
2. CreateDBInstance(DBInstanceIdentifier=<new name>, DBInstanceClass='db.t3.medium', Engine='mysql', MasterUsername='piadmin', MasterUserPassword=<valid>, AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, MultiAZ=False, PubliclyAccessible=False, EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName=<sng>, VpcSecurityGroupIds=[<sg>]). It answers 200 with DBInstanceStatus 'creating'.
3. Immediately call DescribeDBInstances(DBInstanceIdentifier=<name>) once and read DBInstances[0].DBInstanceStatus: 'creating'.
4. Call it again without sleeping: still 'creating' until STATUS_TRANSITION_DELAY of host wall-clock time has elapsed since step 2, whatever the caller does in between.
5. Expected: the instance is reported 'available' by the time the client's next DescribeDBInstances of it is served, so the client can read DbiResourceId/Endpoint and go on to pi.GetResourceMetrics, pi.ListAvailableResourceMetrics and pi.ListAvailableResourceDimensions. Actual: a client polling under a deadline derived from its remaining budget never observes 'available', and the three pi behaviours in trace_ids execute no pi call at all.
