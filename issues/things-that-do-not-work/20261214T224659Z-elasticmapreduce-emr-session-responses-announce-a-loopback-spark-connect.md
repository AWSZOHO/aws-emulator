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
Issue-Commit: 9aac59499822769bbf5b0be63215eeb0ce75d283

# EMR session responses announce a loopback Spark Connect ServerUrl the emulator does not serve

> _Note: this issue was identified against the code base at commit `9aac59499822769bbf5b0be63215eeb0ce75d283`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
Both causes are the same defect seen through the two read paths that project a Spark Connect session: the session's ServerUrl is composed from the emulator's own loopback host and an ephemeral local port instead of an addressable Spark Connect endpoint, so every session projection advertises a connection target that nothing can reach.

Cause 1 of 2: GetSession returns Session.ServerUrl pointing at loopback.
AWS: Smithy: GetSession (input ClusterId, SessionId; output Session required) on com.amazonaws.emr#ElasticMapReduce; Session.ServerUrl -> XmlString, @length 0..10280, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$, documented as "The Spark Connect server URL for the session. Use this URL with the Credentials returned by GetSessionEndpoint to connect directly to the session over VPC peering." The model places no pattern on the URL's host, so the wire form is recorded behavior only: AWS emits a URL whose authority is a routable endpoint for the session in the customer's VPC - a resolvable host, not the caller's own loopback interface. The fixture asserts the field as <shaped-not-asserted>, i.e. the particular host, port and session-specific labels are per-run values and are NOT the requirement; the field being a URL whose authority is an address the responder can actually be reached through IS the requirement.
Emulator: replay reports, at HTTP 200 (expected 200), `$.Session.ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:35313')` - the emulator fills ServerUrl with the IPv4 loopback literal and a port that is not the port the data listener is reached on, under an https scheme it does not terminate.
Why: ServerUrl is a connection target, not a label. A client that takes it and opens a Spark Connect channel - the Spark Connect client, a notebook kernel, a job submitter, or any test that parses the URL and dials its authority - connects to its own loopback instead of the emulated session and fails (connection refused, or a TLS failure on an endpoint that serves no TLS). Against AWS the same code path reaches the session. Code that only inspects the URL also breaks: host-based checks and any derivation of the session endpoint from the URL see a loopback literal rather than an endpoint name.
Fix: the GetSession handler's session projection in the EMR service crate (services/service-com-amazonaws-emr-elasticmapreduce/src/ops/, with the session records in src/state.rs), wherever ServerUrl is composed. It must emit either an AWS-shaped session endpoint URL or the address and port the emulator is actually reached on - never the loopback literal plus an unrelated port.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#22 (and #task#26, same cluster).

Cause 2 of 2: ListSessions returns the same loopback ServerUrl in each Sessions[] entry.
AWS: Smithy: ListSessions (input ClusterId required, SessionStates, NextToken, MaxResults @range 1..100; output Sessions -> SessionList, NextToken; @paginated items=Sessions); the list member is the same Session shape, so Sessions[*].ServerUrl carries the identical ServerUrl contract quoted above - recorded behavior only for the host form, and the summary must agree with what GetSession reports for the same session id.
Emulator: replay reports, at HTTP 200 (expected 200), `$.Sessions[0].ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:35313')` - the list projection reuses the same loopback composition, so the defect is not confined to the single-session read path.
Why: a client that enumerates a cluster's sessions and then connects to one - the usual discover-then-attach flow - never gets a usable endpoint from the listing either, so there is no read path on which it can obtain a connectable Spark Connect URL.
Fix: the same composition used by the ListSessions handler's session-summary projection in services/service-com-amazonaws-emr-elasticmapreduce/src/ops/; fix it in one shared place so GetSession and ListSessions cannot drift apart, and check SessionMonitoringConfiguration/endpoint fields built the same way.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#23 (and #task#27, same cluster).

No open issue owns these replay keys. The open issue "EMR ListInstances reports a PublicDnsName the emulator does not own and AWS would never emit" (20261213T043431Z-elasticmapreduce-emr-listinstances-reports-a-publicdnsname-the-emulator-does.md) and the DescribeCluster MasterPublicDnsName observation inside 20261209T115042Z-elasticmapreduce-emr-describecluster-omits-statechangereason-and-misreports-applications-visibility.md are the same family of fault on other fields, but they own only the ListInstances and DescribeCluster keys and do not cover Session.ServerUrl.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 759 steps, 37 mismatched).

Cause 1 - fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#22, GetSession, expected HTTP 200 / actual HTTP 200, verdict mismatch:
  $.Session.ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:35313')
  cluster-scoped repeat in the same fixture: task#26 (affected_count 2).

Cause 2 - fixture emr-cluster-ui-link-and-spark-connect-sessions, step task#23, ListSessions, expected HTTP 200 / actual HTTP 200, verdict mismatch:
  $.Sessions[0].ServerUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:35313')
  cluster-scoped repeat in the same fixture: task#27 (affected_count 2).

Expected (AWS): a Spark Connect server URL whose authority is an endpoint reachable for that session; the host, port and session labels are per-run values, the fact that the authority is reachable is not.
Actual (emulator): 'https://127.0.0.1:35313' - the IPv4 loopback literal with an ephemeral port that is not the emulator's data listener (the health check reports the data listener on :40099) and an https scheme the emulator does not terminate. The URL is identical in both the GetSession and the ListSessions projection, so a single shared composition produces it.

Model evidence: smithy_query query=shape shape=Session on services/service-com-amazonaws-emr-elasticmapreduce/smithy-model/com-amazonaws-emr-elasticmapreduce.json gives ServerUrl -> XmlString @length 0..10280 with only the XmlString character-range pattern and the doc "The Spark Connect server URL for the session. Use this URL with the Credentials returned by GetSessionEndpoint to connect directly to the session over VPC peering" - no host pattern, so the URL's authority form is recorded behavior.

Everything else in both responses matches: status 200 and all other Session members agree; only ServerUrl diverges.

## Steps to Reproduce
1. Boot the emulator built from this checkout (data listener on the port reported by /__admin/health).
2. Replay fixture emr-cluster-ui-link-and-spark-connect-sessions from trace set simparity-wire-aws-v1, which creates a cluster and a Spark Connect session on it.
3. At step task#22 call GetSession for that cluster/session and read Session.ServerUrl; at step task#23 call ListSessions for the cluster and read Sessions[0].ServerUrl (repeats at task#26 / task#27).
4. Observe both fields are 'https://127.0.0.1:<ephemeral-port>' - a loopback authority on a port that is not the emulator's data listener.
5. Attempt to open a Spark Connect channel to the returned authority and observe it does not reach the emulated session, which is what the replay flags as a mismatch against the shaped, reachable URL the recording expects.
