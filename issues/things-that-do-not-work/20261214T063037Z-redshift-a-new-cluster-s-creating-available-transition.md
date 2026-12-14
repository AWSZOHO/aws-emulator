Issue-Severity: HIGH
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
Issue-Commit: 5f44ffe328c158c2fae64b223ea9a4f5a5316a7c

# redshift: a new cluster's creating -> available transition is pinned to a 500 ms wall-clock span, so a client's first DescribeClusters after CreateCluster always reads 'creating' and five usage-limit behaviours reach no verdict

> _Note: this issue was identified against the code base at commit `5f44ffe328c158c2fae64b223ea9a4f5a5316a7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: a provisioned cluster is never OBSERVED reaching ClusterStatus 'available' by a client that reads it after CreateCluster, because the transition is owed to the emulator's wall clock (a fixed 500 ms span) instead of being due by the time the next read of the cluster is served. Every behaviour that needs its own available cluster before it can exercise anything is therefore unreachable: all five usage-limit checks below die in their cluster-bring-up helper, before a single CreateUsageLimit / DescribeUsageLimits assertion is made.

AWS: recorded behavior only. Smithy: Cluster$ClusterStatus documents the value set ('available', 'creating', 'modifying', ... ) but no duration at all for any transition, and CreateCluster/DescribeClusters document none either. What the recordings show is the contract a client codes against: CreateCluster answers with the cluster in 'creating', and a client that polls DescribeClusters sees it reach 'available', after which the cluster's own surface (usage limits, endpoint, resize, ...) is usable. The observable requirement is the ORDER of the two states and that a polling client makes progress — not an elapsed time, which AWS never states.

Emulator: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs pins the transition to a fixed wall-clock span (PROVISIONING_SPAN, 500 ms), stored per cluster as StoredCluster::available_at = started + PROVISIONING_SPAN by CreateCluster and materialised only when some later request calls store.settle(clock::now(..)) (DescribeClusters does so). A client's first DescribeClusters lands a few milliseconds after the create returns, i.e. inside that span, so the cluster is reported 'creating' — correct for one read, but whether the client EVER observes 'available' depends on how much wall-clock time its poll loop is given rather than on how many times it reads. In this replay all five checks below issue their read, get 'creating', and have no time left to read again; the suite reports 'cluster <id> reaching a settled state did not hold within -60s; last read 'creating''. Four of the five never get as far as creating a usage limit; the fifth (describe-usage-limits-filters-by-feature-and-tag) never gets to filter one.

Why: a client that creates a cluster and then reads it back once — the common wait-then-use shape, and the shape every one of these five behaviours uses — concludes the cluster is still being provisioned and gives up, so none of the cluster-scoped surface behind it (CreateUsageLimit's FeatureType/LimitType pairing and non-positive-Amount refusals, the one-limit-per-feature rule, DescribeUsageLimits' feature/tag filtering and its 20..100 MaxRecords window) can be reached at all. The transient state is a race against the host's clock instead of a state the caller's own call sequence moves through, so the same client code passes or fails depending only on how fast it polls.

Fix: the cluster lifecycle in the service's state (state.rs: PROVISIONING_SPAN / StoredCluster::available_at and the settle() that materialises it), and the same clock-owed-transition rule the sibling records use (snapshots, endpoint access, integrations, namespace registrations). Make the owed creating -> available transition fall due in terms of the caller's reads — the create's own response reports 'creating', and the transition is due by the time the next DescribeClusters of that cluster is served — rather than after a wall-clock span, so the transient state stays observable exactly once while any polling client still makes progress.

Traces: redshift.describe-usage-limits-filters-by-feature-and-tag, redshift.describe-usage-limits-page-size-out-of-range-rejected, redshift.usage-limit-feature-rejects-mismatched-limit-type, redshift.usage-limit-non-positive-amount-rejected, redshift.usage-limit-second-disable-per-feature-rejected — all five fail identically in their _own_cluster/_await helper. Code cited: src/state.rs (PROVISIONING_SPAN, StoredCluster::available_at), src/ops/create_cluster.rs (available_at: started + st::PROVISIONING_SPAN, cluster_status: STATUS_CREATING), src/ops/describe_clusters.rs (store.settle(clock::now)).

## Evidence
Expected: after CreateCluster(ClusterIdentifier=<id>, NodeType=ra3.large, ClusterType=single-node, Encrypted=true), a client polling DescribeClusters(ClusterIdentifier=<id>) observes ClusterStatus 'creating' and then 'available', and can then create and describe usage limits on it.

Actual (all five checks): the first DescribeClusters after the create reports ClusterStatus 'creating', and the cluster is never observed 'available'. Suite output, one per check (identifier is the per-run value, the rest is the fixed text):
  AssertionError: cluster sim2real-rs-ulflt-0a26e079d396 reaching a settled state did not hold within -60s; last read 'creating'
  AssertionError: cluster sim2real-rs-ulpage-76928c340a30 reaching a settled state did not hold within -60s; last read 'creating'
  AssertionError: cluster sim2real-rs-ulmix-6cb8b5145381 reaching a settled state did not hold within -60s; last read 'creating'
  AssertionError: cluster sim2real-rs-ulamt-2b54520bd488 reaching a settled state did not hold within -60s; last read 'creating'
  AssertionError: cluster sim2real-rs-uldis-4cddec8244d9 reaching a settled state did not hold within -60s; last read 'creating'
No HTTP status or error code diverges: every call is answered 200. The divergence is the state the read reports.

Source of the behaviour: src/state.rs — 'pub const PROVISIONING_SPAN: Duration = Duration::from_millis(500);' with the doc 'a cluster or a snapshot reported `creating` becomes `available` this long after the CreateCluster ... call that minted it. ... The due instant is stored and nothing ever sleeps for it.' src/ops/create_cluster.rs writes 'available_at: started + st::PROVISIONING_SPAN' and 'cluster_status: Some(st::STATUS_CREATING.to_string())'; src/ops/describe_clusters.rs materialises it with 'store.settle(::service_common::clock::now(&*self.engine))'. That the transition does land eventually is visible in the sibling checks that wait long enough (e.g. the resize and CFN cluster checks read an available cluster with a published endpoint), which is why this is a timing-of-observation defect rather than a stuck state.

## Steps to Reproduce
1. CreateCluster(ClusterIdentifier=<new id>, NodeType=ra3.large, ClusterType=single-node, DBName=dev, MasterUsername=awsuser, MasterUserPassword=<valid>, Encrypted=true, PubliclyAccessible=false, AutomatedSnapshotRetentionPeriod=1, Tags=[{Key: sim2real, Value: <check>}]). It answers 200 with Cluster.ClusterStatus 'creating'.
2. Immediately call DescribeClusters(ClusterIdentifier=<new id>) once and read Clusters[0].ClusterStatus: it is 'creating'.
3. Without sleeping, call DescribeClusters again: it is still 'creating' until 500 ms of host wall-clock time have passed since step 1, whatever the caller does in between.
4. Expected: the cluster is reported 'available' by the time the client's next read of it is served, so the client can go on to CreateUsageLimit / DescribeUsageLimits against it. Actual: a client whose poll loop has no wall-clock time to spend never observes 'available', and the five usage-limit behaviours listed in trace_ids never execute a single usage-limit call.
