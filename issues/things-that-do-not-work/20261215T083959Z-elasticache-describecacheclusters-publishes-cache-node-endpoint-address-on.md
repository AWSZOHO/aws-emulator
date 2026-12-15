Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-replication-group-explicit-port-read-back-tags-and-not-found
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-replication-group-explicit-port-read-back-tags-and-not-found
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: b230cfcb6bd1d368fcbb1191647ef6b89151dee5

# ElastiCache DescribeCacheClusters publishes cache node Endpoint.Address on an unserved cache.localhost host

> _Note: this issue was identified against the code base at commit `b230cfcb6bd1d368fcbb1191647ef6b89151dee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheClusters

## Description
ONE net-new root cause, grounded in the single wire divergence cluster of this replay that the report binds to no open issue and no stub (owned_by [], stub_path ""). THIS ISSUE CARRIES 1 CAUSE (Cause 1 of 1).

Cause 1 of 1 — the per-node Endpoint.Address that a cache-cluster read publishes (DescribeCacheClusters with ShowCacheNodeInfo, for a cluster that is a member of a replication group) names a host the emulator does not serve, so the replay's host-ownership check fails with verdict `host_not_own` on the 200 DescribeCacheClusters body. Fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#6.

AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): shape `Endpoint` doc 'Represents the information required for client programs to connect to a cache node. This value is read-only.', with `Endpoint$Address` 'The DNS hostname of the cache node.' and `Endpoint$Port` 'The port number that the cache engine is listening on.'; `CacheNode$Endpoint` 'The hostname for connecting to this cache node.', on shape `CacheNode` 'Represents an individual cache node within a cluster. Each cache node runs its own instance of the cluster's protocol-compliant caching software - either Memcached, Valkey or Redis OSS.' By the model's own words this Address is the hostname a client program uses to connect to that node, so whatever host the API publishes must be a host at which a connection to that node is actually accepted. Recorded behavior for the name shape AWS uses for a node of a cluster-mode-disabled Valkey/Redis OSS replication group: `<cache-cluster-id>.<generated-label>.<shard-number>.<region-short>.cache.amazonaws.com`, where the cluster id (itself `<replication-group-id>-<nnn>`), the generated label, the shard number and the region short code are per-environment values filled into that template and are NOT themselves requirements. The requirement, stated independently of environment, is that the published host be one the emulator itself answers on (its own served host, or a loopback address for a loopback-served endpoint) and be shaped like AWS's `*.cache.amazonaws.com` node endpoint names, so that a client taking Address:Port verbatim reaches THIS node's engine. No modelled error is involved: status is 200 on both sides and only the published host diverges, so no error code or error message is at issue here.

Emulator: the read is answered 200 but the node endpoint is published under a private, unserved zone of the general form `<cache-cluster-id>-<shard>.<replication-group-id>.<region>.cache.localhost` — the replay reports it as `host_not_own`, i.e. the emulator announced an address other than the one it is reached on. In the recorded step the published value was `sim2real-probe-ec-rg-827d0eb2-001-0001.sim2real-probe-ec-rg-827d0eb2.us-west-2.cache.localhost` where AWS gave `sim2real-probe-ec-rg-827d0eb2-001.ga7wjm.0001.usw2.cache.amazonaws.com`; the ids, the label `ga7wjm` and the region strings there are per-run values filling the template, not the requirement. These `.cache.localhost` names exist only as in-process authorities and are not resolvable or dialable by an ordinary client of the emulator.

Why: a client that creates a replication group, calls DescribeCacheClusters(ShowCacheNodeInfo=true) and connects to CacheNodes[*].Endpoint.Address:Port cannot connect at all — the one value the API exists to hand out points at nothing reachable. Connection-string builders, per-node health checks, provisioning tools and anything that validates the endpoint's DNS suffix or label layout against AWS's (`*.cache.amazonaws.com`, the `<id>-<nnn>.<label>.<shard>.<region-short>` convention) are all given a name of the wrong shape on a host nothing serves.

Fix: the cache-cluster node projection and the addressing it draws on in the elasticache crate — the serializer/state that fills CacheNode.Endpoint for DescribeCacheClusters (and the create/modify read-backs that share it). It must publish a host this emulator actually serves for that node, built to AWS's node endpoint name shape, so dialling the published Address:Port reaches that node's RESP plane.

NOT already filed. Named for context because they look adjacent but carry neither this operation nor this fixture step: open issue 20261211T114129Z-elasticache-describereplicationgroups-publishes-node-endpoints-on-an-unserved.md covers the same unserved `.cache.localhost` family on DescribeReplicationGroups (PrimaryEndpoint / ReaderEndpoint / NodeGroupMember.ReadEndpoint, step task#5 of this same fixture) and open issue 20261214T184003Z-elasticache-memcached-configurationendpoint-is-published-on-an-unserved.md covers the memcached ConfigurationEndpoint; the replay marks those clusters owned and marks THIS DescribeCacheClusters CacheNode.Endpoint cluster owned by nothing, so neither covers it.

Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6 (DescribeCacheClusters, verdict mismatch, expected 200 / actual 200, one `host_not_own` key).

## Evidence
Replay of wire trace set simparity-wire-aws-v1 against this checkout: 51 fixtures replayed, 459 steps, 416 passed, 43 mismatched, 0 errored, 0 blocked, score 90.6%, bootstrap_signal false, 26 divergence clusters. 25 of the 26 clusters are marked owned_by an open issue and were skipped; the cluster below (index 22) is the only one with owned_by [] and stub_path "".

[mismatch] service=elasticache, operation=DescribeCacheClusters, fixture_id=elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step_key=task#6, expected_status=200, actual_status=200, affected_count=1. Divergence detail verbatim:
  $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address: host_not_own (expected 'sim2real-probe-ec-rg-827d0eb2-001.ga7wjm.0001.usw2.cache.amazonaws.com', got 'sim2real-probe-ec-rg-827d0eb2-001-0001.sim2real-probe-ec-rg-827d0eb2.us-west-2.cache.localhost')
divergence_key: service=elasticache|DescribeCacheClusters|status=200->200|keys=$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address

Expected vs actual, stated as the requirement rather than as one run's values: AWS publishes a node endpoint host of the form `<cache-cluster-id>.<generated-label>.<shard-number>.<region-short>.cache.amazonaws.com` and serves it; the emulator publishes `<cache-cluster-id>-<shard>.<replication-group-id>.<region>.cache.localhost` and serves nothing at it. The cluster id `sim2real-probe-ec-rg-827d0eb2-001`, the label `ga7wjm`, the shard `0001` and the region/region-short strings are per-run values filling AWS's template and are not part of the requirement. The verdict class `host_not_own` is the comparator stating exactly that the emulator announced an address other than the one it is reached on. No HTTP status, error code or error message diverges in this step (200 expected, 200 actual).

Model evidence (smithy_query, model_path services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): Endpoint{Address: 'The DNS hostname of the cache node.', Port: 'The port number that the cache engine is listening on.'} with shape doc 'Represents the information required for client programs to connect to a cache node. This value is read-only.'; CacheNode$Endpoint 'The hostname for connecting to this cache node.'

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay wire trace set simparity-wire-aws-v1 (51 fixtures, 90.6% at the time of filing).
1. Replay fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found and stop at step task#6, or reproduce by hand:
2. CreateCacheSubnetGroup over private subnets, then CreateReplicationGroup(ReplicationGroupId=<id>, ReplicationGroupDescription=<text>, Engine='redis', CacheNodeType='cache.t3.micro', NumCacheClusters=2, Port=<explicit port>, CacheSubnetGroupName=<sng>) and poll until Status='available'.
3. Call DescribeCacheClusters(CacheClusterId=<id>-001, ShowCacheNodeInfo=true) and read CacheClusters[0].CacheNodes[*].Endpoint.Address.
4. OBSERVE: the Address is a name under the emulator's private `.cache.localhost` zone (`<id>-001-0001.<id>.<region>.cache.localhost`) — a host the emulator does not serve to an ordinary client, which the replay reports as `host_not_own` for that JSON path. EXPECT: an Address the emulator actually answers on, shaped like AWS's node endpoint names, `<cache-cluster-id>.<label>.<shard>.<region-short>.cache.amazonaws.com`, so that dialling Address:Port verbatim reaches this node's engine.
5. Dial the published CacheNodes[0].Endpoint.Address:Port as an ordinary client: it must connect to this node's RESP plane; today the host resolves/serves nothing outside the emulator process.
6. Re-replay elasticache-replication-group-explicit-port-read-back-tags-and-not-found: step task#6 must pass with no `host_not_own` key.
