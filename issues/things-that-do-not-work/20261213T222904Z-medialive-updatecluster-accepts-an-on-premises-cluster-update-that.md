Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-cluster-lifecycle-on-own-network
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-cluster-lifecycle-on-own-network
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|UpdateCluster|4xx->2xx|$.message
Issue-Key: medialive|UpdateCluster|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateCluster|4xx->2xx|status
Issue-Key: medialive|DescribeCluster|2xx->2xx|$.name
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 7764288967ca9482dac43a92770a4c0af0ea0079

# UpdateCluster accepts an ON_PREMISES cluster update that strips interface network mappings

> _Note: this issue was identified against the code base at commit `7764288967ca9482dac43a92770a4c0af0ea0079`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCluster

## Description
The emulator's MediaLive Anywhere cluster-update path performs no validation of the resulting network settings for an ON_PREMISES cluster. An UpdateCluster call that would leave the cluster with no interface network mapping is accepted instead of refused, and because it is accepted the mutation it carries (the rename) is also committed to state, so the follow-up DescribeCluster reports the cluster under the new name. Two causes, one root: the missing precondition check in UpdateCluster.

Cause 1 of 2: UpdateCluster does not refuse an ON_PREMISES cluster update with no interface network mappings (fixture medialive-cluster-lifecycle-on-own-network, step task#7).
AWS: Smithy: UpdateCluster (PUT /prod/clusters/{ClusterId}) takes NetworkSettings -> ClusterNetworkSettingsUpdateRequest, whose InterfaceMappings member is "An array of interfaceMapping objects for this Cluster. Include this parameter only if you want to change the interface mappings for the Cluster." ClusterType models exactly one value, ON_PREMISES. UpdateCluster models BadRequestException (errorKind client, httpError 400). The recorded response for this step is HTTP 400 with the error shape carried in the x-amzn-errortype header and a body whose `message` member reads "Clusters of type ON_PREMISES must have at least one interface network mapping." In that message every word is fixed text for this error class -- there is no variable part interpolated from the request or from state; only the cluster type token (ON_PREMISES, the single modeled ClusterType value) is taken from the cluster being updated. AWS therefore rejects, with BadRequestException/400, any UpdateCluster whose resulting ClusterNetworkSettings would contain an empty interfaceMappings list for an ON_PREMISES cluster, and it rejects it before applying any other field of the same request.
Emulator: the request is accepted. Replay reports `status: expected 400, got 202`; the response body carries no `message` member ($.message: missing, expected 'Clusters of type ON_PREMISES must have at least one interface network mapping.', got None) and no x-amzn-errortype header ($headers.x-amzn-errortype: missing, got None). So the emulator serves a success for a request AWS refuses, and additionally serves it with status 202 where the operation's modeled success code is 200.
Why: a client that depends on MediaLive refusing a cluster configuration which leaves an Anywhere cluster with no interface mapping gets a success instead. The guard that keeps a cluster routable is silently absent, so the client never learns its configuration was invalid, never surfaces BadRequestException to its own caller, and proceeds against a cluster the real service would never have let it create. Error-handling branches keyed on BadRequestException are dead code against the emulator, and retry/rollback logic built on them is never exercised.
Fix: UpdateCluster's validation, ahead of the handler applying the update -- the resulting ClusterNetworkSettings must be checked for a non-empty interfaceMappings list whenever the target cluster's clusterType is ON_PREMISES, and the check must raise BadRequestException (400) with the message above before any other member of the request is applied. The same handler should also return the operation's modeled success code 200 rather than 202 on the accepted path.
Traces: medialive-cluster-lifecycle-on-own-network#task#7.

Cause 2 of 2: the refused update is nevertheless committed, so DescribeCluster reports the post-update name (fixture medialive-cluster-lifecycle-on-own-network, step task#8).
AWS: Smithy: DescribeCluster (GET /prod/clusters/{ClusterId}) returns Name (jsonName "name"). Because the preceding UpdateCluster is refused with 400, no member of that request is applied, so DescribeCluster still reports the cluster's name as it stood before the refused call. Recorded behavior only for the coupling: the recording shows the name unchanged across the refused update.
Emulator: DescribeCluster answers 200 but `$.name` is the renamed value -- value_mismatch (expected the pre-update name, got that name with the update's rename suffix appended). The rename rode in on the same UpdateCluster the emulator should have rejected, and the emulator applied it.
Why: a refused write is not atomic in the emulator. A client that handles a 400 from UpdateCluster by assuming its cluster is untouched -- the guarantee AWS gives, since a request rejected at validation applies nothing -- reads back a cluster whose name it never successfully set. State diverges from every subsequent read, and any reconciliation loop comparing desired to actual configuration sees a change it did not make.
Fix: the cluster state mutation in UpdateCluster's handler must happen only after validation passes, so a rejected request leaves the stored cluster record (name and networkSettings alike) untouched. Fixing Cause 1's ordering is what makes this read correct.
Traces: medialive-cluster-lifecycle-on-own-network#task#8.

Neither cause is covered by an existing open medialive issue: the open issues cover DescribeThumbnails, multiplex tags/destinations/alerts, ListVersions engine-version seeding, channel tombstones and security groups, ListAlerts, the CloudFormation MediaLive resource types, and input-device/reservation/published-catalog reads (20261209T135946Z-medialive-input-device-reservation-and-published-catalog-reads.md, which owns the catalog divergences in this same replay). None of them touches the Anywhere cluster lifecycle.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture medialive-cluster-lifecycle-on-own-network.

Step task#7 -- UpdateCluster (divergence key service=medialive|UpdateCluster|status=400->202):
  Expected: HTTP 400, BadRequestException signalled in header x-amzn-errortype, body member `message` = "Clusters of type ON_PREMISES must have at least one interface network mapping."
  Actual:   HTTP 202, no x-amzn-errortype header, no `message` member.
  Detail verbatim: "status: expected 400, got 202 / $.message: missing (expected 'Clusters of type ON_PREMISES must have at least one interface network mapping.', got None) / $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)"

Step task#8 -- DescribeCluster (divergence key service=medialive|DescribeCluster|status=200->200|keys=$.name):
  Expected: 200 with `$.name` still the pre-update cluster name (the refused update applied nothing).
  Actual:   200 with `$.name` carrying the rename that the refused UpdateCluster requested (recorded run: expected 'sim2real-probe-mlcl-b794f658', got 'sim2real-probe-mlcl-b794f658-renamed'; the specific generated cluster name is per-run, the divergence is that the suffix was applied at all).

Model citations: UpdateCluster input NetworkSettings -> ClusterNetworkSettingsUpdateRequest.InterfaceMappings (__listOfInterfaceMappingUpdateRequest, jsonName "interfaceMappings"); UpdateCluster errors include BadRequestException (client, httpError 400) with a single `message` member; ClusterType enum values = [ON_PREMISES]; UpdateCluster http {method: PUT, uri: /prod/clusters/{ClusterId}, code: 200}; DescribeCluster output Name (jsonName "name").

## Steps to Reproduce
1. Replay fixture `medialive-cluster-lifecycle-on-own-network` from trace set simparity-wire-aws-v1 against the emulator (replay_wire_corpus).

Or by hand:
2. CreateCluster with clusterType ON_PREMISES and networkSettings containing at least one interfaceMapping; note the returned cluster id and name.
3. Call UpdateCluster (PUT /prod/clusters/{ClusterId}) on that cluster with a new `name` and `networkSettings.interfaceMappings` set to an empty list.
   Expected: HTTP 400, x-amzn-errortype naming BadRequestException, body {"message": "Clusters of type ON_PREMISES must have at least one interface network mapping."}.
   Observed: HTTP 202 with a success body, no error type header and no message member.
4. Call DescribeCluster (GET /prod/clusters/{ClusterId}) on the same cluster.
   Expected: 200 with `name` unchanged from step 2, because the step-3 request was refused and applied nothing.
   Observed: 200 with `name` set to the value step 3 requested.
