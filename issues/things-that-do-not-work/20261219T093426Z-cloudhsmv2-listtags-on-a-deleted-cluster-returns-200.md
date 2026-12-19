Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle
Issue-Shape-Id: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Key: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle|_error#34|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Commit: 3e810eaf742efa623d720ec9437c18f415caef2c

# cloudhsmv2: ListTags on a deleted cluster returns 200 with the cluster's old tags instead of CloudHsmResourceNotFoundException

> _Note: this issue was identified against the code base at commit `3e810eaf742efa623d720ec9437c18f415caef2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTags

## Description
Cause 1 of 1: a cluster's tag set outlives the cluster. After DeleteCluster drives a cluster to DELETED (or out of DescribeClusters entirely), ListTags on that same ClusterId is still answered successfully with the tags the cluster carried while it existed, so a deleted resource remains readable through the tagging API.

AWS: ListTags takes a ResourceId constrained to `^(?:cluster|backup)-[2-7a-zA-Z]{11,16}$` and models CloudHsmResourceNotFoundException (client error, HTTP 400) among its errors (Smithy: ListTags.ResourceId @pattern; error CloudHsmResourceNotFoundException httpError 400). A cluster id that no longer names a live cluster is a resource that was not found, so the call is refused with code `CloudHsmResourceNotFoundException` and the service's not-found message template `The resource '<resourceId>' was not found.` — the fixed text is `The resource '` ... `' was not found.` and the only variable part is the ResourceId echoed from the request (here the deleted cluster's id, e.g. the `cluster-<11-16 chars>` value the request supplied). Note that DescribeClusters, by contrast, is modelled WITHOUT CloudHsmResourceNotFoundException and correctly answers an empty `Clusters` list for an absent clusterId filter — the refusal belongs to the resource-keyed tagging operations, not to the filtered describe.

Emulator: the call succeeds. Replay observed HTTP 200 with `{'TagList': [{'Key': 'sim2real', 'Value': 'cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle'}]}` for a ClusterId whose cluster had already been deleted and had already stopped being returned (or was returned as DELETED) by DescribeClusters. No error of any kind was raised.

Why: a client cannot use ListTags to tell a live cluster from a deleted one. Tag-reconciliation and cleanup-verification loops — which treat a successful ListTags as proof the resource still exists, and the not-found refusal as proof the delete completed — never observe the delete, so they either loop forever or report orphaned tags on resources that are gone. Cost/ownership tooling that enumerates tagged resources also keeps attributing tags to a destroyed cluster.

Fix: belongs in the cloudhsmv2 state module and the ListTags handler. DeleteCluster's state transition must drop (or tombstone) the cluster's tag entries along with the cluster, and the ListTags handler must resolve its ResourceId against live clusters/backups and return CloudHsmResourceNotFoundException with the `The resource '<resourceId>' was not found.` message when it resolves to nothing. The same resolution gate applies to the other resource-keyed tagging operations (TagResource, UntagResource), which model the same error.

Traces: cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle — the whole create/tag/modify/delete lifecycle passes up to the final assertion; only the post-delete ListTags refusal diverges.

## Evidence
Check cloudhsmv2.cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle, line 100:
  gone_code, gone_message = _error(lambda: chv2.list_tags(ResourceId=cluster_id))

Expected (AWS): the call is refused.
  HTTP 400, Error.Code = "CloudHsmResourceNotFoundException"
  Error.Message = "The resource '<cluster_id>' was not found."
  (fixed text: "The resource '" + "' was not found."; variable: the ResourceId from the request)

Actual (emulator):
  AssertionError: expected the call to be refused, but it succeeded: {'TagList': [{'Key': 'sim2real', 'Value': 'cluster-duplicate-subnet-collapses-to-one-az-then-lifecycle'}], 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ...}}}

The returned TagList is exactly the TagList supplied to CreateCluster, i.e. the tag store was never invalidated by DeleteCluster. (The specific tag value and cluster id above are this run's values, not a requirement; the requirement is the refusal, its code and its message template.)

## Steps to Reproduce
1. CreateCluster(HsmType="hsm2m.medium", Mode="FIPS", SubnetIds=[<subnet>, <subnet>], TagList=[{Key: "sim2real", Value: "<anything>"}]) and note the returned ClusterId.
2. Poll DescribeClusters(Filters={"clusterIds": [ClusterId]}) until State == "UNINITIALIZED".
3. DeleteCluster(ClusterId=<ClusterId>) — it reports DELETE_IN_PROGRESS.
4. Poll DescribeClusters(Filters={"clusterIds": [ClusterId]}) until the cluster is absent or State == "DELETED".
5. Call ListTags(ResourceId=<ClusterId>).
   Expected: ClientError with Code "CloudHsmResourceNotFoundException" and Message "The resource '<ClusterId>' was not found." (HTTP 400).
   Actual: HTTP 200 carrying the cluster's pre-delete TagList.
