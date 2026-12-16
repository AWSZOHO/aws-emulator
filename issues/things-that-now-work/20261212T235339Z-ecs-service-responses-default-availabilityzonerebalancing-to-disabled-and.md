Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-lifecycle-on-cluster
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-lifecycle-on-cluster ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive ecs-service-deployment-pause-hook-continue
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*]
Issue-Key: ecs|DeleteService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Related: 20261210T053416Z-ecs-daemon-deployment-and-task-definition-reads-omit.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 18c29725b8d8e1ad45cd0e74a734097655337484

# ECS service responses default availabilityZoneRebalancing to DISABLED and misreport deployment progress

> _Note: this issue was identified against the code base at commit `18c29725b8d8e1ad45cd0e74a734097655337484`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
This bundle has 5 CAUSES, all in the ECS service record that CreateService builds and that UpdateService, DescribeServices and DeleteService all serialize back. The shared fault: the emulator never materializes the create-time default for the modeled `availabilityZoneRebalancing` member (and, on the deployment sub-record, never advances the rollout progress fields), so every read and write path of a service echoes a stale/wrong value. All five causes must be closed before submitting.

Cause 1 of 5: UpdateService returns service.availabilityZoneRebalancing = DISABLED (fixture ecs-service-lifecycle-on-cluster, step task#5).
AWS: Smithy ecs#Service member `availabilityZoneRebalancing` targets enum ecs#AvailabilityZoneRebalancing (values ENABLED, DISABLED). Its own model documentation states the rule: "For create service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value." So a service created without the member must report ENABLED, and an UpdateService that does not carry the member must echo the stored value unchanged.
Emulator: HTTP 200, but `$.service.availabilityZoneRebalancing` = 'DISABLED' where the recording has 'ENABLED'.
Why: a client that reads back the member to decide whether AZ rebalancing is on sees it off on a service where AWS has it on, and any configuration-drift or idempotency check that compares the submitted/stored value against the response reports a spurious difference and may issue a corrective UpdateService that AWS would never need.
Fix: the CreateService handler's service-record construction (apply the modeled ENABLED default when the member is absent) plus the service state record, so the value UpdateService echoes comes from state rather than a hardcoded DISABLED.
Traces: ecs-service-lifecycle-on-cluster#task#5 (also ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11).

Cause 2 of 5: DeleteService returns service.availabilityZoneRebalancing = DISABLED (fixture ecs-service-lifecycle-on-cluster, step task#11).
AWS: same Smithy member and same documented create-time ENABLED default; DeleteService returns the ecs#Service shape, so the deleted service's record carries the same value the service had.
Emulator: HTTP 200, `$.service.availabilityZoneRebalancing` = 'DISABLED', recorded 'ENABLED'.
Why: the final view a client keeps of a deleted service misstates its configuration, so audit/record-keeping of the torn-down service is wrong.
Fix: the DeleteService response serializer must read the member from the stored service record (which Cause 1 populates), not emit a DISABLED default.
Traces: ecs-service-lifecycle-on-cluster#task#11 (also ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#13).

Cause 3 of 5: DescribeServices returns services[0].availabilityZoneRebalancing = DISABLED (fixture ecs-service-lifecycle-on-cluster, step task#12).
AWS: same Smithy member/enum and documented default; DescribeServices returns the same ecs#Service shape.
Emulator: HTTP 200, `$.services[0].availabilityZoneRebalancing` = 'DISABLED', recorded 'ENABLED'.
Why: the canonical read path reports the wrong rebalancing mode, which is the value most clients and IaC tools actually consult.
Fix: the DescribeServices serializer / shared service-to-wire projection, fed by the state fix in Cause 1.
Traces: ecs-service-lifecycle-on-cluster#task#12 (also ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#12 and #task#14).

Cause 4 of 5: UpdateService misreports the in-flight deployment's progress fields (fixture ecs-service-deployment-pause-hook-continue, step task#6).
AWS: recorded behavior only — the ecs#Deployment shape in the on-disk model does not declare `scale` or `stabilityStatus`, so the requirement comes from the recording: after the update is applied the newly created deployment reports scale {unit: PERCENT, value: 100.0} and stabilityStatus STEADY_STATE, alongside availabilityZoneRebalancing ENABLED on the service itself (the Cause 1 fault again, in the same response).
Emulator: HTTP 200, but `$.service.deployments[1].scale.value` = 0.0 (recorded 100.0), `$.service.deployments[1].stabilityStatus` = 'STABILIZING' (recorded 'STEADY_STATE'), and `$.service.availabilityZoneRebalancing` = 'DISABLED' (recorded 'ENABLED').
Why: a client that waits on a deployment by polling stabilityStatus/scale never observes the deployment reach steady state and the full scale it actually holds, so a deploy-and-wait workflow stalls or times out against the emulator where it completes against AWS.
Fix: the UpdateService handler's deployment-record bookkeeping (set the new deployment's scale from the applied desired count and advance stabilityStatus once the deployment has settled), plus the service state record for the rebalancing member.
Traces: ecs-service-deployment-pause-hook-continue#task#6.

Cause 5 of 5: DescribeServices' whole services[0] object diverges right after the update (fixture ecs-service-lifecycle-on-cluster, step task#6).
AWS: the replay compares the whole `$.services[0]` object; the recorded object carries availabilityZoneRebalancing 'ENABLED' (Smithy ecs#Service member, documented create-time ENABLED default) together with its deployments[0] progress fields (scale {unit: PERCENT, value: 100.0}, stabilityStatus 'STABILIZING', rolloutState 'COMPLETED' with rolloutStateReason 'ECS deployment <deploymentId> completed.' — fixed text 'ECS deployment ' + the deployment id from state + ' completed.'), which is recorded behavior only for the members the model does not declare.
Emulator: HTTP 200, but the whole `$.services[0]` object does not match the recorded service record; the replay detail for this step is truncated, so re-run this step to enumerate the remaining member differences. The members visible in the recorded object that this emulator is independently shown to get wrong are availabilityZoneRebalancing (DISABLED vs ENABLED, see Causes 1-3) and the deployment scale/stability fields (see Cause 4).
Why: a client reading a service back immediately after an update gets a record that differs from AWS's in configuration and in deployment progress, so both drift detection and deployment waiters behave differently than against AWS.
Fix: the DescribeServices projection of the stored service record plus the service/deployment state updated by UpdateService; close Causes 1-4 first, then re-replay this step and fix whatever members still differ.
Traces: ecs-service-lifecycle-on-cluster#task#6.

No open issue covers these: the replay report marks all five clusters unowned and not stub-blocked, and no open issue mentions availabilityZoneRebalancing. Neighbouring open ECS service issues (20261110T175605Z-ecs-service-deployments-never-reflect-the-circuit-breaker.md, 20261210T053416Z-ecs-container-instance-registration-never-materializes-cluster-counts.md) own different clusters and different members.

## Evidence
All five clusters are mismatches on HTTP 200 responses (expected 200, got 200) — the status is right and the body is wrong.

Cause 1 — ecs-service-lifecycle-on-cluster#task#5, UpdateService:
  $.service.availabilityZoneRebalancing: expected 'ENABLED', got 'DISABLED'
  (same cluster: ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11)

Cause 2 — ecs-service-lifecycle-on-cluster#task#11, DeleteService:
  $.service.availabilityZoneRebalancing: expected 'ENABLED', got 'DISABLED'
  (same cluster: ecs-service-zero-desired-...-then-inactive#task#13)

Cause 3 — ecs-service-lifecycle-on-cluster#task#12, DescribeServices:
  $.services[0].availabilityZoneRebalancing: expected 'ENABLED', got 'DISABLED'
  (same cluster: ecs-service-zero-desired-...-then-inactive#task#12, #task#14)

Cause 4 — ecs-service-deployment-pause-hook-continue#task#6, UpdateService:
  $.service.availabilityZoneRebalancing: expected 'ENABLED', got 'DISABLED'
  $.service.deployments[1].scale.value: expected 100.0, got 0.0
  $.service.deployments[1].stabilityStatus: expected 'STEADY_STATE', got 'STABILIZING'

Cause 5 — ecs-service-lifecycle-on-cluster#task#6, DescribeServices:
  $.services[0]: missing/diverged against the recorded service record, whose members include availabilityZoneRebalancing 'ENABLED', deployments[0].scale {'unit':'PERCENT','value':100.0}, deployments[0].stabilityStatus 'STABILIZING', deployments[0].rolloutState 'COMPLETED', deployments[0].rolloutStateReason 'ECS deployment <deploymentId> completed.' (the ARNs, ids, counts and timestamps in the recording are per-run values, not requirements). The replay detail for this step is truncated mid-object, so the full member list must be read from a re-replay.

Model basis (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json): ecs#Service.availabilityZoneRebalancing -> ecs#AvailabilityZoneRebalancing enum [ENABLED, DISABLED], documented to default to ENABLED on create and to the existing value on update. ecs#Deployment declares neither `scale` nor `stabilityStatus`, so those two are recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture ecs-service-lifecycle-on-cluster and inspect step task#5 — the UpdateService response's service.availabilityZoneRebalancing. Equivalently: CreateService without AvailabilityZoneRebalancing, then UpdateService without it, and read the member back.
3. Cause 2: same fixture, step task#11 — the DeleteService response's service.availabilityZoneRebalancing.
4. Cause 3: same fixture, step task#12 — DescribeServices, services[0].availabilityZoneRebalancing.
5. Cause 4: replay fixture ecs-service-deployment-pause-hook-continue, step task#6 — UpdateService, service.deployments[1].scale.value and .stabilityStatus (plus availabilityZoneRebalancing).
6. Cause 5: replay fixture ecs-service-lifecycle-on-cluster, step task#6 — DescribeServices, the whole services[0] object; diff it against the recorded record to enumerate every remaining member difference.
7. After fixing, re-replay all of: ecs-service-lifecycle-on-cluster (task#5, task#6, task#11, task#12), ecs-service-deployment-pause-hook-continue (task#6), and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive (task#11, task#12, task#13, task#14).
