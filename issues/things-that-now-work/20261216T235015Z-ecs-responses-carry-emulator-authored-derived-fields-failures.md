Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair ecs-task-definition-fault-injection-network-mode ecs-task-set-epoch-millisecond-timestamps
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:10"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:2"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:3"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:4"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:5"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:6"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:7"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:8"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-31957406:9"]
Issue-Key: ecs|DescribeCapacityProviders|2xx->2xx|$.capacityProviders[*]
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.fault-injection"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.compatibilities[*]
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].taskSets[*].serviceArn
Issue-Related: 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md
Issue-Related: 20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECS responses carry emulator-authored derived fields: failures, default capacity providers, rebalancing

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTaskDefinitions

## Description
EIGHT net-new causes, one shared fault: a 200 response carries a field the emulator derives or defaults for itself where AWS derives it from the request and the account's state. All eight must replay clean before this is closed; the seven beyond the representative are in trace_ids.

Cause 1 of 8 — DeleteTaskDefinitions reports no per-entry failures for revisions that do not exist (fixture ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept, step task#5).
AWS: Smithy: DeleteTaskDefinitions output carries taskDefinitions and failures (Failures); taskDefinitions input is required. The per-entry reason text is recorded behavior only. Recorded: HTTP 200 whose failures list carries one entry per unresolvable identifier, each {'arn': '<family:revision from the request>', 'reason': 'The specified task definition does not exist. Specify a valid account, family, revision and try again.'} — the reason is fixed text, the arn is the identifier the request supplied.
Emulator: HTTP 200 with those failures entries absent.
Why: DeleteTaskDefinitions is a partial-success batch API; the failures list is the only channel telling a client which identifiers were not deleted. An empty failures list reads as 'all deleted', so a client believes revisions were removed that AWS reported as nonexistent.
Fix: DeleteTaskDefinitions' handler in the ecs service crate — emit a failures entry per unresolved identifier instead of dropping it.

Cause 2 of 8 — DescribeCapacityProviders returns nothing for the account's built-in Fargate providers (fixture ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected, step task#2; the cluster also covers that fixture's task#3).
AWS: recorded behavior only — every account has the reserved providers FARGATE and FARGATE_SPOT, returned as {capacityProviderArn: 'arn:aws:ecs:<region>:<account>:capacity-provider/FARGATE', name: 'FARGATE', status: 'ACTIVE', type: 'FARGATE', tags: []} and the FARGATE_SPOT equivalent. Only region/account vary.
Emulator: returns an empty capacityProviders list.
Why: a client enumerating capacity providers to choose a launch target finds none, so Fargate capacity looks unavailable on an account where AWS always exposes it.
Fix: the ecs service crate's capacity-provider state must seed the two reserved Fargate providers per account, and DescribeCapacityProviders must return them.

Cause 3 of 8 — UpdateService defaults availabilityZoneRebalancing to ENABLED (fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5; the cluster also covers that fixture's task#11 and ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair task#15 and task#17).
AWS: Smithy: UpdateService.availabilityZoneRebalancing -> AvailabilityZoneRebalancing (enum), optional with no modelled default. Recorded: a service that never set it reads back 'DISABLED'.
Emulator: the returned service carries 'ENABLED'.
Why: availabilityZoneRebalancing governs whether ECS moves tasks between AZs. A client reading ENABLED on a service AWS reports as DISABLED concludes rebalancing is active and will not enable it when it needs it.
Fix: the service state's default for availabilityZoneRebalancing in the ecs service crate (CreateService/UpdateService handlers).

Cause 4 of 8 — DescribeServices serves the same wrong default (fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#6; also ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair task#16).
AWS: services[].availabilityZoneRebalancing 'DISABLED'.
Emulator: 'ENABLED'.
Why/Fix: as Cause 3 — the read path replays the stored default, so it is fixed with the default itself.

Cause 5 of 8 — DescribeTaskDefinition omits the fault-injection capability attributes (fixture ecs-task-definition-fault-injection-network-mode, step task#2).
AWS: requiresAttributes contains {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'} and {'name': 'ecs.capability.fault-injection'} for a definition with enableFaultInjection set.
Emulator: both absent.
Why/Fix: the requiresAttributes derivation in the task-definition handler (see also the companion issue filed in this sweep, 'ECS task-definition responses omit the derived requiresAttributes capability entries', and the open issue 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md which reports the over-emission side; replay reports owned_by empty for this cluster).

Cause 6 of 8 — RegisterTaskDefinition derives the wrong compatibilities list and no requiresAttributes for a fault-injection definition (fixture ecs-task-definition-fault-injection-network-mode, step task#5).
AWS: Smithy: TaskDefinition.compatibilities -> CompatibilityList. Recorded: compatibilities includes 'MANAGED_INSTANCES' at index 1 and requiresAttributes is [docker-remote-api.1.21, ecs.capability.fault-injection, docker-remote-api.1.18].
Emulator: compatibilities[1] is 'EC2' and requiresAttributes is null.
Why: compatibilities is what a client uses to decide which launch types a definition may run on; omitting MANAGED_INSTANCES makes a definition look unusable on that launch type.
Fix: the compatibilities and requiresAttributes derivation in RegisterTaskDefinition's handler.

Cause 7 of 8 — DescribeTaskDefinition replays that same wrong compatibilities/requiresAttributes (fixture ecs-task-definition-fault-injection-network-mode, step task#6).
AWS/Emulator/Why: as Cause 6, on the read path.
Fix: follows from Cause 6 once the stored derivation is right.

Cause 8 of 8 — a task set's serviceArn is missing its cluster segment (fixture ecs-task-set-epoch-millisecond-timestamps, step task#9).
AWS: recorded behavior only — an ECS service ARN in the new format is 'arn:aws:ecs:<region>:<account>:service/<clusterName>/<serviceName>', and TaskSet.serviceArn carries that form.
Emulator: emits 'arn:aws:ecs:<region>:<account>:service/<serviceName>', dropping the cluster segment.
Why: the cluster name is load-bearing in the new-format service ARN; a client that parses the ARN to recover the cluster, or that passes the ARN back to an ECS or Application Auto Scaling API, gets an ARN AWS does not resolve.
Fix: the service-ARN formatter used when projecting taskSets in DescribeServices (and wherever the ecs service crate builds a service ARN) must include the cluster name.

## Evidence
All eight causes answer HTTP 200 on both sides; only the body diverges.

Representative — ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept#task#5 (DeleteTaskDefinitions):
  Expected: failures contains one entry per nonexistent identifier, e.g. {'arn': '<family>:2', 'reason': 'The specified task definition does not exist. Specify a valid account, family, revision and try again.'} (and the same for revisions 3..10).
  Actual: those entries missing. Replay: '$.failures[arn="<family>:2"]: missing (expected {...}, got None)' repeated for each revision.

- ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected#task#2 (DescribeCapacityProviders, also #task#3):
  Expected: capacityProviders[0] = {'capacityProviderArn': 'arn:aws:ecs:<region>:<account>:capacity-provider/FARGATE', 'name': 'FARGATE', 'status': 'ACTIVE', 'tags': [], 'type': 'FARGATE'}; capacityProviders[1] the FARGATE_SPOT equivalent.
  Actual: both missing (empty list).

- ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 (UpdateService, also #task#11, ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15 and #task#17): '$.service.availabilityZoneRebalancing: value_mismatch (expected DISABLED, got ENABLED)'.
- ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6 (DescribeServices, also ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16): '$.services[0].availabilityZoneRebalancing: value_mismatch (expected DISABLED, got ENABLED)'.
- ecs-task-definition-fault-injection-network-mode#task#2 (DescribeTaskDefinition): requiresAttributes entries 'com.amazonaws.ecs.capability.docker-remote-api.1.21' and 'ecs.capability.fault-injection' missing.
- ecs-task-definition-fault-injection-network-mode#task#5 (RegisterTaskDefinition): '$.taskDefinition.compatibilities[1]: missing (expected MANAGED_INSTANCES, got EC2)'; '$.taskDefinition.requiresAttributes: missing (expected [docker-remote-api.1.21, ecs.capability.fault-injection, docker-remote-api.1.18], got None)'.
- ecs-task-definition-fault-injection-network-mode#task#6 (DescribeTaskDefinition): identical detail on the read path.
- ecs-task-set-epoch-millisecond-timestamps#task#9 (DescribeServices): '$.services[0].taskSets[0].serviceArn: value_mismatch (expected arn:aws:ecs:<region>:<account>:service/<clusterName>/<serviceName>, got arn:aws:ecs:<region>:<account>:service/<serviceName>)'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept, step task#5: call DeleteTaskDefinitions with identifiers for revisions that do not exist. The emulator answers 200 with an empty failures list; AWS answers 200 with one failures entry per identifier.
4. Fixture ecs-describe-capacity-providers-names-beside-cluster-or-max-results-rejected, step task#2: call DescribeCapacityProviders with no names on a fresh account — AWS returns FARGATE and FARGATE_SPOT, the emulator returns nothing.
5. Fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, steps task#5/task#6: UpdateService then DescribeServices on a service that never set availabilityZoneRebalancing — the emulator reports ENABLED, AWS DISABLED.
6. Fixture ecs-task-definition-fault-injection-network-mode, steps task#2/task#5/task#6: register and describe an enableFaultInjection definition — compatibilities omits MANAGED_INSTANCES and requiresAttributes is null.
7. Fixture ecs-task-set-epoch-millisecond-timestamps, step task#9: DescribeServices with include=TASK_SETS and read taskSets[0].serviceArn — the cluster segment is missing.
