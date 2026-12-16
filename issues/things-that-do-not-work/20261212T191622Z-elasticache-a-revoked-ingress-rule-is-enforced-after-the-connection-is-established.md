Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane|run#43|AssertionError|assert dropped.get("stage") == "connect", (
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f

# A connection to a cache endpoint that no ingress rule admits is reset after it is established instead of failing while connecting, and the layer it is refused at cannot be changed from a service crate

> _Split out of `issues/things-that-now-work/20261212T191622Z-elasticache-4-net-new-causes-node-readendpoint-address.md` (its cause 2 of 4), whose cause 1 (the node and role endpoints a placed replication group publishes) and cause 3 (StopMigration's refusal wording) are fixed. This report carries the replay key that does NOT pass, re-filed here so it is not recorded as working. A later fixer starts from here rather than from scratch._

## Operation
CreateCacheCluster (the cache's own data plane; the rule is withdrawn by `ec2:RevokeSecurityGroupIngress`)

## Description
ONE cause, and it is BLOCKED on the read-only `vendor/` tree rather than unimplemented.

AWS: recorded behavior only — no Smithy shape governs packet filtering. A security group is a
filter on the interface a cache node holds in the VPC, "all rules are permissive", and traffic no
inbound rule names is DROPPED at the network layer. So once the only rule admitting tcp/6379 from
the client is revoked (`Return=true`, no `UnknownIpPermissions`, and `DescribeSecurityGroups` no
longer reporting the permission), a connection attempt from that source never completes: the client
fails in `connect()` and NOT ONE BYTE is exchanged. The recorded follow-on legs are that nothing the
blocked attempt tried to write exists (`GET` answers the null bulk `$-1`, `EXISTS` answers 0) and
that re-authorizing the rule restores both connectivity and the pre-revoke keyspace.

Emulator: the attempt does fail, but at the wrong layer — the handshake completes on the cache
endpoint and the peer then resets the established connection with zero replies, the signature of an
application-level kill rather than of a withdrawn ingress rule. Replay detail: `AssertionError:
[runner-outside-vpc] the blocked attempt failed at stage 'io', expected 'connect'. … {'ok': False,
'stage': 'io', 'errno': 104, 'error': 'ConnectionResetError: [Errno 104] Connection reset by peer',
'replies': [], 'stopped_at': 0}`. Everything before this leg passes. The errno and the source
address are per-environment values; the requirement is the LAYER at which the refusal happens.

Why it is BLOCKED, and on what. The elasticache crate already takes this decision as early as a
handler can on the one connection path whose ESTABLISHMENT it owns — the in-process connection a
client inside the cache's VPC opens to the published endpoint — and refuses it there with nothing
served:

* `services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state/cache_data_plane/admitted_plane.rs`
  answers `dial` with `ConnectionRefused` before a stream exists, for a client the groups do not
  admit; `src/state/cache_data_plane/node_admission.rs` is the reading of WHAT is admitted, and
  `tests/all/cache_endpoint_security_group_gate.rs` pins both.

The failing probe arrives on the CORE's own socket instead, where the TCP handshake (and the TLS
termination) are complete before any handler of this service runs:

* `vendor/server/src/listeners.rs:136-138` — `NativeHandler::serve` is handed an already-accepted,
  already-TLS-terminated `ListenerConn`, "one call per accepted, TLS-terminated connection";
* `vendor/server/src/listeners.rs:204-235` — `Listeners::tcp` / `tcp_plaintext` take a handler and
  nothing else: there is no hook a service can give the core to consult BEFORE a connection is
  established, so the earliest refusal available to a handler is to drop an established connection,
  which is exactly the 'io' stage the check reads.

The required core change: a listener-level admission callback the core consults before the
connection is established — e.g. `Listeners::tcp_plaintext` (and `tcp`) taking a predicate over the
peer address, so the core refuses or drops the SYN for a source the predicate rejects. After it,
this service needs no new reading at all: `node_admission::CacheNetwork::admits` is already the
predicate, and the cache's socket would pass it to the core the way `admitted_plane` puts it in
front of the in-process plane today.

Nothing short of that closes it, and answering the attempt with a different application-level
refusal (closing earlier, answering a RESP error, timing out) would only re-word the same
established-then-cut signature, which is what makes a client diagnose an engine crash or a failover
instead of a withdrawn rule.

## Evidence
[mismatch] elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane:
  File "run.py", line 461, in <lambda> -> check file line 1647, in run
    assert dropped.get("stage") == "connect", (
  AssertionError: [runner-outside-vpc] the blocked attempt failed at stage 'io', expected 'connect'.
  A withdrawn security-group rule drops the packet, so the TCP connection must be what fails:
  'resolve' would mean the endpoint's DNS name stopped resolving and 'io' would mean the connection
  was established and then broke — different findings, neither of them this one.

Expected: the connection attempt fails at the connect stage with no bytes exchanged.
Observed: the handshake completes and the peer resets the established connection (errno 104, zero
replies, `stopped_at` 0).

## Steps to Reproduce
1. Create a VPC, a client security group and a cache security group whose ONLY ingress rule admits
   tcp/6379 from the client group; `CreateCacheCluster(Engine='redis', NumCacheNodes=1)` in that
   VPC; confirm RESP PING/SET/GET to `CacheNodes[0].Endpoint` succeed from the client group.
2. `RevokeSecurityGroupIngress` for that single permission (`Return=true`, no
   `UnknownIpPermissions`) and confirm `DescribeSecurityGroups` no longer reports it.
3. Retry a RESP PING to the same endpoint from the same source. EXPECT the attempt to fail while
   CONNECTING, with no byte exchanged. OBSERVE the handshake completing and the peer resetting the
   established connection.
4. Then the follow-on legs must hold: nothing the blocked attempt wrote exists (`GET` -> `$-1`,
   `EXISTS` -> 0), and re-authorizing the rule restores both connectivity and the pre-revoke
   keyspace. Re-replay the check id.
