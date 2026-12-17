Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-iam-roles-and-snapshots
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-iam-roles-and-snapshots redshift-cluster-settings-credentials-and-power-cycle
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|ModifyClusterIamRoles|2xx->2xx|$.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port
Issue-Key: redshift|ModifyCluster|2xx->2xx|$.ModifyClusterResponse.ModifyClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|PauseCluster|2xx->2xx|$.PauseClusterResponse.PauseClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|ResumeCluster|2xx->2xx|$.ResumeClusterResponse.ResumeClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|RebootCluster|2xx->2xx|$.RebootClusterResponse.RebootClusterResult.Cluster.Endpoint.Port
Issue-Key: redshift|DeleteCluster|2xx->2xx|$.DeleteClusterResponse.DeleteClusterResult.Cluster.Endpoint.Port
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: c913701858a6afeaf78c9c8a106c2581b09d1978

# redshift cluster write paths publish the emulator's ephemeral listener port as Endpoint.Port (6 causes)

> _Note: this issue was identified against the code base at commit `c913701858a6afeaf78c9c8a106c2581b09d1978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyClusterIamRoles

## Description
Six net-new causes on the Redshift provisioned control plane, all the same fault seen through six different operations: every operation that returns a `Cluster` envelope from a WRITE publishes `Cluster.Endpoint.Port` as the ephemeral TCP port the emulator happened to bind for that cluster's listener, instead of the cluster's configured Redshift port. All six answer HTTP 200, so a client sees an authoritative-looking mutation envelope carrying a port that exists only inside this process and changes on every run.

This is the WRITE-path half of a derivation whose READ half is already open as 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md (cause 1 there, DescribeClusters). That issue carries only the DescribeClusters replay key, so none of the six mutation steps below is gated by it; they are filed here so each has a fixture binding of its own. Open issues 20261121T203056Z-cloudformation-iam-redshift-an-available-cluster-publishes-the.md, 20261128T090000Z-redshift-the-cluster-endpoint-publishes-a-port-the-core-does-not-bind.md and 20261129T095826Z-redshift-a-cluster-s-published-endpoint-address-port.md describe the same derivation from the CloudFormation and dialability sides and likewise do not cover these steps.

=== Cause 1 of 6: ModifyClusterIamRoles ===
AWS: Smithy (com.amazonaws.redshift): ModifyClusterIamRoles -> ModifyClusterIamRolesResult{Cluster}; Cluster$Endpoint -> Endpoint{Address "The DNS address of the Cluster", Port "The port that the database engine is listening on", VpcEndpoints}. CreateClusterMessage$Port is documented as "The port number on which the cluster accepts incoming connections" with "Default: 5439" and per-family valid ranges (RA3/RG 5431-5455 or 8191-8215; DC2 1150-65535). The published port is therefore a request-derived configuration value: the port the create/modify request asked for, or 5439 when none was named. It is stable across runs and identical in every envelope that carries the cluster.
Emulator: the ModifyClusterIamRoles envelope reports $.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port as the emulator's own listener port (45587 in this run) where the recording has 5439 — the documented default for a cluster created with no Port.
Why: a client that reads the port straight off the mutation response to build a JDBC/ODBC/psql connection string, to write an ingress rule, or to persist the warehouse's port gets a value outside every documented Redshift port range that differs on each run, and that disagrees with the port it asked for.
Fix: the shared cluster-endpoint derivation in the Redshift crate's state (crate::state::cluster_endpoint / attach_cluster_endpoint, used by populate_derived_members and by the create, modify and describe projections). The published Endpoint.Port must be the cluster's CONFIGURED port (CreateCluster$Port, defaulting to 5439); if the served listener must stay dialable it has to be reached on, or mapped to, that published port rather than rewriting the published value.
Traces: redshift-cluster-iam-roles-and-snapshots#task#4 (cluster also covers task#8).

=== Cause 2 of 6: ModifyCluster ===
AWS: Smithy: ModifyCluster -> ModifyClusterResult{Cluster}, same Endpoint shape and same request-derived port rule as cause 1; ModifyClusterMessage$Port additionally lets a caller change the port, so the envelope must echo the cluster's configured port after the change.
Emulator: $.ModifyClusterResponse.ModifyClusterResult.Cluster.Endpoint.Port is the emulator's listener port (45147 in this run) where the recording has 5439.
Why: ModifyCluster is exactly where a caller confirms a port change took effect; the response confirms a port the service was never asked for.
Fix: same shared endpoint derivation as cause 1.
Traces: redshift-cluster-settings-credentials-and-power-cycle#task#7.

=== Cause 3 of 6: PauseCluster ===
AWS: Smithy: PauseCluster -> PauseClusterResult{Cluster}; the Cluster projection, including Endpoint.Port, is the same one DescribeClusters publishes.
Emulator: $.PauseClusterResponse.PauseClusterResult.Cluster.Endpoint.Port is the emulator's listener port (45147) where the recording has 5439.
Why: automation that pauses a cluster and records its endpoint for the later resume stores a port that is not the cluster's.
Fix: same shared endpoint derivation as cause 1.
Traces: redshift-cluster-settings-credentials-and-power-cycle#task#18.

=== Cause 4 of 6: ResumeCluster ===
AWS: Smithy: ResumeCluster -> ResumeClusterResult{Cluster}, same projection and port rule.
Emulator: $.ResumeClusterResponse.ResumeClusterResult.Cluster.Endpoint.Port is the emulator's listener port (45147) where the recording has 5439.
Why: a resumed cluster's envelope is the first place a client re-reads the connection endpoint; it gets a per-run port.
Fix: same shared endpoint derivation as cause 1.
Traces: redshift-cluster-settings-credentials-and-power-cycle#task#21.

=== Cause 5 of 6: RebootCluster ===
AWS: Smithy: RebootCluster -> RebootClusterResult{Cluster}, same projection and port rule.
Emulator: $.RebootClusterResponse.RebootClusterResult.Cluster.Endpoint.Port is the emulator's listener port (45147) where the recording has 5439.
Why: the port must survive a reboot unchanged; the emulator reports whatever its listener is bound to at that moment, so the value can even change across the reboot.
Fix: same shared endpoint derivation as cause 1.
Traces: redshift-cluster-settings-credentials-and-power-cycle#task#24.

=== Cause 6 of 6: DeleteCluster ===
AWS: Smithy: DeleteCluster -> DeleteClusterResult{Cluster}, same projection and port rule; the envelope describes the cluster as it was when deletion began.
Emulator: $.DeleteClusterResponse.DeleteClusterResult.Cluster.Endpoint.Port is the emulator's listener port (45147) where the recording has 5439.
Why: a client that archives the deletion envelope as the cluster's final record keeps a port the cluster never served on.
Fix: same shared endpoint derivation as cause 1.
Traces: redshift-cluster-settings-credentials-and-power-cycle#task#29.

All six causes are ONE derivation; fixing crate::state::cluster_endpoint so the published port is the configured one closes all of them, but each needs its own fixture step re-replayed to confirm.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 62 fixtures, 517 steps, 472 passed, 44 mismatched, score 91.3%). All six steps answered HTTP 200 where AWS answers HTTP 200 — the status matches and the payload does not. The literal expected value 5439 is the DOCUMENTED DEFAULT for a cluster created with no Port, and the literal actual values (45587, 45147) are this run's listener ports; neither literal is itself the requirement, which is "the cluster's configured port".

Cause 1 — fixture redshift-cluster-iam-roles-and-snapshots, step task#4 (ModifyClusterIamRoles), expected 200 / actual 200:
  $.ModifyClusterIamRolesResponse.ModifyClusterIamRolesResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45587')
  Cluster members: redshift-cluster-iam-roles-and-snapshots#task#4, redshift-cluster-iam-roles-and-snapshots#task#8 (affected_count 2).

Cause 2 — fixture redshift-cluster-settings-credentials-and-power-cycle, step task#7 (ModifyCluster), expected 200 / actual 200:
  $.ModifyClusterResponse.ModifyClusterResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45147')

Cause 3 — same fixture, step task#18 (PauseCluster), expected 200 / actual 200:
  $.PauseClusterResponse.PauseClusterResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45147')

Cause 4 — same fixture, step task#21 (ResumeCluster), expected 200 / actual 200:
  $.ResumeClusterResponse.ResumeClusterResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45147')

Cause 5 — same fixture, step task#24 (RebootCluster), expected 200 / actual 200:
  $.RebootClusterResponse.RebootClusterResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45147')

Cause 6 — same fixture, step task#29 (DeleteCluster), expected 200 / actual 200:
  $.DeleteClusterResponse.DeleteClusterResult.Cluster.Endpoint.Port: value_mismatch (expected '5439', got '45147')

Source corroboration: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs documents the one endpoint rule as "the connection endpoint a cluster serves on (one rule, [`cluster_endpoint`]), on a listener this emulator opens for the cluster's PostgreSQL wire" — i.e. the published port is the emulator's listener by construction, on the write paths as well as the read ones.

## Steps to Reproduce
1. CreateCluster with a single-node cluster and NO Port parameter, then poll DescribeClusters until ClusterStatus == 'available' (as the two fixtures below do).
2. Cause 1: call ModifyClusterIamRoles(ClusterIdentifier=<id>, AddIamRoles=[<role arn>]) and read Cluster.Endpoint.Port in the response — it is the emulator's ephemeral listener port instead of the documented default 5439. Re-replay redshift-cluster-iam-roles-and-snapshots#task#4 (and task#8) to confirm.
3. Cause 2: call ModifyCluster(ClusterIdentifier=<id>, ...) and read Cluster.Endpoint.Port; repeat with Port set explicitly (e.g. 8191) and observe the response still does not echo the requested port. Re-replay redshift-cluster-settings-credentials-and-power-cycle#task#7.
4. Cause 3: call PauseCluster(ClusterIdentifier=<id>) and read Cluster.Endpoint.Port. Re-replay redshift-cluster-settings-credentials-and-power-cycle#task#18.
5. Cause 4: call ResumeCluster(ClusterIdentifier=<id>) and read Cluster.Endpoint.Port. Re-replay redshift-cluster-settings-credentials-and-power-cycle#task#21.
6. Cause 5: call RebootCluster(ClusterIdentifier=<id>) and read Cluster.Endpoint.Port. Re-replay redshift-cluster-settings-credentials-and-power-cycle#task#24.
7. Cause 6: call DeleteCluster(ClusterIdentifier=<id>, SkipFinalClusterSnapshot=true) and read Cluster.Endpoint.Port. Re-replay redshift-cluster-settings-credentials-and-power-cycle#task#29.
8. Restart the emulator and repeat any one of the above: the reported port changes, confirming it is a per-run listener port rather than the cluster's configuration.
