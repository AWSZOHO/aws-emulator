Issue-Source: trace-sweep-divergence
Issue-Trace: emr-cluster-ui-link-and-spark-connect-sessions
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-cluster-ui-link-and-spark-connect-sessions
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|GetSession|2xx->2xx|$.Session.ServerUrl
Issue-Key: elasticmapreduce|ListSessions|2xx->2xx|$.Sessions[*].ServerUrl
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 5d39d6d6e2574ad54206a82a1e6842f6f6205280

# elasticmapreduce: Spark Connect session ServerUrl is the emulator's loopback bind address, not a reachable session endpoint

> _Note: this issue was identified against the code base at commit `5d39d6d6e2574ad54206a82a1e6842f6f6205280`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
The EMR session read path publishes `Session.ServerUrl` by interpolating the emulator process's own loopback bind address and ephemeral data-listener port into the URL. Both EMR operations that expose a session carry the same defect, so they are bundled here as two causes of one root cause (the shared ServerUrl materializer behind the session read path).

Cause 1 of 2 - GetSession returns a loopback Spark Connect ServerUrl (fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#22; the cluster also covers task#26).
AWS: Smithy: GetSession input {ClusterId, SessionId} (both required, @length 0..256), output Session (required); Session.ServerUrl is documented as "The Spark Connect server URL for the session. Use this URL with the Credentials returned by GetSessionEndpoint to connect directly to the session over VPC peering." The model states no pattern for the member, so the recorded behavior is the requirement: the recording asserts ServerUrl only by SHAPE (<shaped-not-asserted>) - an endpoint host that a Spark Connect client outside the serving process can actually dial, i.e. the address the service is reached on. AWS never publishes the server's own loopback interface here.
Emulator: answers 200 but serves `$.Session.ServerUrl` = `https://127.0.0.1:37935/clusters/j-0000000000001/sessions/is-0000000000001` - scheme+path are plausible, but the authority is the loopback literal plus the emulator's own ephemeral listener port, which is not the address the caller reached the service on. (127.0.0.1, the port and the generated j-/is- ids are this run's values, not the requirement; the requirement is that the authority be the address the service is reached on.)
Why: a client that takes ServerUrl at face value and opens a Spark Connect channel to it connects back to its own loopback interface (or to nothing, from another host or container) instead of the session. The documented GetSessionEndpoint+Credentials workflow therefore cannot be exercised at all against the emulator, and the failure surfaces as a connection refusal far from the API call that produced the bad URL.
Fix: the GetSession handler's response serializer / the session state that materializes Session.ServerUrl - it must build the authority from the address the request was served on (the externally announced endpoint), not from the local bind socket.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#22, emr-cluster-ui-link-and-spark-connect-sessions#task#26.

Cause 2 of 2 - ListSessions repeats the same loopback ServerUrl for every listed session (fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#23; the cluster also covers task#27).
AWS: Smithy: ListSessions input {ClusterId required @length 0..256, SessionStates, NextToken, MaxResults @range 1..100}, output {Sessions: SessionList, NextToken}; each Sessions[] element is the same Session shape, so Sessions[i].ServerUrl carries the same documented meaning as GetSession's. Recorded behavior only for the value itself: the recording asserts Sessions[0].ServerUrl by shape (<shaped-not-asserted>), a dialable endpoint host.
Emulator: answers 200 but serves `$.Sessions[0].ServerUrl` = `https://127.0.0.1:37935/clusters/j-0000000000001/sessions/is-0000000000001`, identical to the GetSession answer - the list projection reuses the same loopback-derived authority.
Why: a client that enumerates a cluster's sessions and fans out connections gets the loopback literal for every one of them, so no listed session is reachable; the list read is as unusable as the single read for anything beyond displaying the id.
Fix: same component as Cause 1 - the ListSessions projection must take ServerUrl from the shared, externally-announced endpoint builder rather than re-rendering the local bind address per element.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#23, emr-cluster-ui-link-and-spark-connect-sessions#task#27.

Related but NOT covering these: the open issue 20261213T043431Z-elasticmapreduce-emr-listinstances-reports-a-publicdnsname-the-emulator-does.md owns the same family of defect on ListInstances' Instances[].PublicDnsName, and 20261209T115042Z-elasticmapreduce-emr-describecluster-omits-statechangereason-and-misreports-applications-visibility.md touches DescribeCluster's MasterPublicDnsName; neither carries the replay key for the session surface, so the two causes above are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (53 fixtures, 759 steps, 37 mismatched) reported two unowned divergence clusters, both service=elasticmapreduce, verdict=mismatch, expected_status=200 / actual_status=200:

1) operation GetSession, fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#22 (affected: task#22, task#26):
   $.Session.ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:37935/clusters/j-0000000000001/sessions/is-0000000000001')
   Expected: a Spark Connect server URL whose authority is the endpoint the service is reached on.
   Actual:   the emulator's own loopback interface and ephemeral data-listener port.

2) operation ListSessions, fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#23 (affected: task#23, task#27):
   $.Sessions[0].ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:37935/clusters/j-0000000000001/sessions/is-0000000000001')
   Expected: same shape as above, per listed session.
   Actual:   the identical loopback-derived URL.

Model evidence: Smithy Session.ServerUrl doc - "The Spark Connect server URL for the session. Use this URL with the Credentials returned by GetSessionEndpoint to connect directly to the session over VPC peering." No pattern/length constraint is modelled on the member, so the recording's shape assertion is the requirement. Status (200) and body shape are otherwise correct in both clusters; only the URL authority diverges.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `emr-cluster-ui-link-and-spark-connect-sessions` from trace set simparity-wire-aws-v1.
3. Run the fixture to step `task#22` (GetSession for the Spark Connect session created earlier in the fixture on cluster j-* ) and read `$.Session.ServerUrl` in the 200 response. Observed: the authority is `127.0.0.1:<the emulator's own data-listener port>`; expected: the host/port the client reached the service on. Step `task#26` repeats it.
4. Run to step `task#23` (ListSessions on the same cluster) and read `$.Sessions[0].ServerUrl`: the same loopback URL is served for the listed session. Step `task#27` repeats it.
5. Confirm the gap end-to-end by dialing the returned ServerUrl from a different host or container than the emulator: the connection goes to the caller's own loopback rather than the session.
