Issue-Source: trace-sweep-divergence
Issue-Trace: dsql-vpc-endpoint-service-name
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dsql-vpc-endpoint-service-name
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql|GetVpcEndpointServiceName|2xx->2xx|$.clusterVpcEndpoint
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: 8d346f3e037a1112cf587079710956b498a9f7ba

# dsql: GetVpcEndpointServiceName reports a clusterVpcEndpoint host the emulator does not serve

## Resolution

FIXED. `clusterVpcEndpoint` now carries the host this emulator is served at — the same reading
the cluster's own data-plane `endpoint` uses (`src/state/cluster_addressing.rs`,
`cluster_vpc_endpoint` delegating to `cluster_endpoint`, over
`service_common::data_plane_addressing::announced_dns_host`) — instead of prepending the
cluster's identifier, the `dsql-` suffix label and its Region to a zone nothing resolves. A
bare hostname member a client resolves and dials can only carry an address this process
answers on: nothing here answers for a sub-name of that host, so the cluster-labelled form
named an address that led nowhere. Which cluster a reply is about travels in the request's
`identifier` and in the endpoint service's name beside the member, both unchanged. Pinned by
`tests/all/cluster_vpc_endpoint_host.rs`, `tests/all/vpc_endpoint_service_name.rs`,
`tests/all/cluster_lifecycle.rs` and the unit table in `src/state/cluster_addressing.rs`.

> _Note: this issue was identified against the code base at commit `8d346f3e037a1112cf587079710956b498a9f7ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpcEndpointServiceName

## Description
Cause 1 of 1: GetVpcEndpointServiceName answers 200, but the `clusterVpcEndpoint` member it reports is a synthesised multi-label DNS name whose zone is the RFC 6761 loopback zone (`...<region>.localhost`) rather than a host this emulator is actually reached on, so the one member whose purpose is to be dialled names an address that resolves nowhere.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="GetVpcEndpointServiceName"): GET /clusters/{identifier}/vpc-endpoint-service-name -> 200, output `serviceName` (ServiceName, required, @length 1..128, pattern ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$) and `clusterVpcEndpoint` (ClusterVpcEndpoint, pattern ^[a-zA-Z0-9.-]+$); smithy_query query="doc" shape="GetVpcEndpointServiceNameOutput" member="clusterVpcEndpoint" documents it as "The VPC connection endpoint for the cluster." The model constrains only the character set, so the requirement is structural rather than a literal string: the value is a HOSTNAME (no scheme, port or path) that the RESPONDING deployment serves and that a client in the VPC can resolve and dial to reach that one cluster's data plane — on real AWS a name of the form <clusterId>.dsql-<endpoint-service-suffix>.<region>.on.aws, in AWS's own published zone. No error code or message is involved: this is a 200 success and the diverging thing is a member value in the success body. The recorded reply's cluster identifier, its four-character endpoint-service suffix and its region are per-run/per-deployment values and are NOT part of the requirement; what is required is that the reported host be one the answering deployment serves.

Emulator: the replay step answers 200 with `clusterVpcEndpoint` = "<clusterId>.dsql-<suffix>.<region>.localhost" (recorded run: 01m9pch95ytwkpwggevtg6k2sf.dsql-r0hc.us-west-2.localhost, against the recording's 01m9pch95ytwkpwggevtg6k2sf.dsql-7cwu.us-west-2.on.aws — the 26-char identifier, the suffix and the region are per-run; the invariant divergence is the trailing zone and the fact that nothing in the name is read from the address the emulator is served at). The replay verdict is `mismatch` on key $.clusterVpcEndpoint with detail `host_not_own`: the announced host is not one of the emulator's own hosts. The emulator itself is reached at its data listener (health reported the :40267 data listener accepting), and arbitrary sub-labels of `.localhost` are not resolvable by common resolvers (glibc and most stub resolvers special-case the single name `localhost`, not `<label>.<label>.<region>.localhost`), so the announced name leads neither to AWS nor back to this process. `serviceName` beside it is accepted; only the host member diverges.

Why: a client that follows the documented flow — get the VPC endpoint service name and connection endpoint for a cluster, then connect to that connection endpoint — is handed a name DNS cannot resolve, so it never reaches the cluster. Clients key their connection configuration by this host and presign Aurora DSQL DbConnect/admin auth tokens against it, so a token minted for the announced name is also scoped to a host the emulator does not answer on; the private-access path to a cluster is therefore unusable even though the call succeeds with a 200.

Fix: the host composition in the dsql service's state addressing component — the per-cluster VPC-endpoint name builder and the zone it appends — must report a host this emulator actually answers on, i.e. the same reading of the served endpoint authority that the cluster's own data-plane `endpoint` uses, instead of prepending cluster/service/region labels to a fallback zone that nothing resolves. The concrete host and port are environment-specific and are not themselves requirements; that the announced value be one of the emulator's own reachable hosts is. Related open issue 20261109T235613Z-dsql-publishes-a-cluster-endpoint-on-a-host.md covers the ADJACENT, distinct defect in the cluster's own `endpoint` member (CreateCluster/GetCluster) and does not mention `clusterVpcEndpoint` or this replay key; the replay report marks this cluster as owned by no open issue.

Traces: fixture dsql-vpc-endpoint-service-name, step task#3 (divergence key service=dsql|GetVpcEndpointServiceName|status=200->200|keys=$.clusterVpcEndpoint). File citations for the fixer: services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs lines 108-187 (`announced_zone`, `vpc_endpoint_host`, which joins the cluster/service/region labels onto the announced zone) and services/service-com-amazonaws-dsql-dsql/src/ops/get_vpc_endpoint_service_name.rs lines 202-213 (the 200 output that reports it).

## Evidence
Replay of fixture `dsql-vpc-endpoint-service-name`, step `task#3` (operation GetVpcEndpointServiceName, verdict mismatch, expected status 200, actual status 200):

  $.clusterVpcEndpoint: host_not_own (expected '01m9pch95ytwkpwggevtg6k2sf.dsql-7cwu.us-west-2.on.aws', got '01m9pch95ytwkpwggevtg6k2sf.dsql-r0hc.us-west-2.localhost')

Expected (AWS): 200 with `clusterVpcEndpoint` a bare hostname that the responding deployment serves and a client can resolve and dial for that cluster (AWS publishes <clusterId>.dsql-<suffix>.<region>.on.aws). The identifier, the suffix and the region in the recorded value are per-run values; the requirement is the host being one the answering deployment serves.
Actual (emulator): 200 with `clusterVpcEndpoint` composed as <clusterId>.dsql-<suffix>.<region>.localhost — a name under the loopback zone with extra labels in front of it, which is not one of the emulator's own hosts and is not resolvable; the replay checker classifies it `host_not_own`.
Status / error code / message: none diverge — the status is 200 on both sides and no error is returned; the defect is the value of a success-body member. `serviceName` in the same reply is accepted.

Emulator-side source of the value: services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs `vpc_endpoint_host()` joins dns_label(identifier), "dsql-<suffix>", dns_label(region) and `announced_zone(served_base)`, where `announced_zone` falls back to the loopback zone whenever the served authority is an address literal — so no label of the result is the host the emulator is reached at.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator's endpoint (the data listener reported by /__admin/health).
2. Call CreateCluster (POST /cluster) and poll GetCluster until the cluster is ACTIVE; note its 26-character identifier.
3. Call GetVpcEndpointServiceName (GET /clusters/{identifier}/vpc-endpoint-service-name).
4. Read `clusterVpcEndpoint` from the 200 body: it is "<identifier>.dsql-<suffix>.<region>.localhost".
5. Compare that host with the host the emulator is actually reached on (the served endpoint authority): they differ, and the announced name has extra labels in front of the loopback zone.
6. Resolve the announced name (e.g. getaddrinfo / `getent hosts <value>`) and then try to open a PostgreSQL connection to it: resolution fails, so the VPC connection endpoint the call published reaches no cluster.
7. Replay fixture dsql-vpc-endpoint-service-name step task#3 to confirm: the step is a mismatch on $.clusterVpcEndpoint with detail host_not_own.
