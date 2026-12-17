Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs.managed-instance-carries-system-tags-naming-its-cluster-provider-template-and-fleet ec2__ecs.managed-instances-storage-size-sets-the-ebs-data-volume-not-the-root ec2__ecs.service-task-managed-ebs-volume-is-deleted-when-the-task-stops ec2__ecs.update-service-volume-configuration-gives-each-new-task-its-own-ebs-volume ec2__ecs.retained-task-ebs-volume-snapshot-restores-its-bytes-into-a-new-task ec2__ecs.run-task-managed-ebs-volume-without-size-or-snapshot-rejected ec2__ecs.run-task-volume-configuration-for-a-volume-not-configured-at-launch-rejected ec2__ecs.run-task-volume-configuration-for-an-undeclared-volume-rejected ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected ec2__ecs.task-with-a-log-driver-the-agent-config-omits-is-not-placed ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed ec2__ecs.gateway-association-places-no-load-balancer-enis-until-a-service-opts-in ec2__ecs.inbound-security-group-delete-rejected-until-update-gateway-moves-its-load-balancer-off-it
Issue-Key: ecs|RunTask|InvalidParameterException
Issue-Key: ec2__ecs.service-task-managed-ebs-volume-is-deleted-when-the-task-stops|run#27|AssertionError|assert len(ebs) == 1, f"expected one EBS attachment on the task, got {task['attachments']!r}"
Issue-Key: ec2__ecs.update-service-volume-configuration-gives-each-new-task-its-own-ebs-volume|_until#27|Timeout|time.sleep(pause_s)
Issue-Key: ec2__ecs.retained-task-ebs-volume-snapshot-restores-its-bytes-into-a-new-task|run#40|AssertionError|assert second_exit == 0, (
Issue-Key: ec2__ecs.run-task-managed-ebs-volume-without-size-or-snapshot-rejected|run#17|AssertionError|assert got == _EXPECTED, f"a volume with no size and no snapshot gave {got!r}, want {_EXPECTED!r}"
Issue-Key: ec2__ecs.run-task-volume-configuration-for-a-volume-not-configured-at-launch-rejected|run#17|AssertionError|assert got == _EXPECTED, (
Issue-Key: ec2__ecs.run-task-volume-configuration-for-an-undeclared-volume-rejected|run#24|AssertionError|assert got == want, f"a configuration for an undeclared volume gave {got!r}"
Issue-Key: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2__ecs.task-with-a-log-driver-the-agent-config-omits-is-not-placed|run#24|AssertionError|assert drivers - {"awsfirelens"} == set(_DRIVERS), (
Issue-Key: ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed|run#26|AssertionError|assert wanted in required, f"the plugin volume did not require {wanted!r}; required {sorted(required)!r}"
Issue-Key: ec2__ecs.gateway-association-places-no-load-balancer-enis-until-a-service-opts-in|_opt_in_and_place#36|AssertionError|assert redeployed["deployments"][0]["id"] != first_deployment, (
Issue-Key: ec2__ecs.inbound-security-group-delete-rejected-until-update-gateway-moves-its-load-balancer-off-it|_until#58|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2__ecs: 7 net-new causes — managed EBS volumes are never attached to tasks, their validation messages are emulator-authored, cluster-scoped capacity providers are refused by RunTask, and instance capability attributes are missing

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Seven net-new root causes in the ECS/EC2 integration: managed EBS volumes, cluster-scoped capacity providers, container-instance capability attributes and gateway/ENI plumbing. The open issue 20261217T025403Z-ec2-ecs-kms-updateservice-accepts-volumeconfigurations-for-a.md covers a related UpdateService volume gap under a different service heading and carries none of these checks.

Cause 1 of 7: a MANAGED_INSTANCES capacity provider created with a `cluster` is not treated as associated with that cluster, so RunTask refuses to use it.
AWS: CreateCapacityProvider with a `cluster` creates a provider already scoped to (and usable by) that cluster; a RunTask capacityProviderStrategy naming it places a task.
Emulator: RunTask is refused with `InvalidParameterException` and "The specified capacity provider strategy cannot contain a capacity provider that is not associated with the cluster. Associate the capacity provider with the cluster or specify a valid capacity provider and try again." — AWS's wording for a genuinely unassociated provider, applied to one that IS cluster-scoped.
Why: no managed-instances workload can be launched at all; everything downstream (system tags, EBS sizing) is unreachable.
Fix: the capacity-provider association index consulted by RunTask's capacityProviderStrategy resolution (CreateCapacityProvider must register the provider against its `cluster`).
Traces: ec2__ecs.managed-instance-carries-system-tags-naming-its-cluster-provider-template-and-fleet, ec2__ecs.managed-instances-storage-size-sets-the-ebs-data-volume-not-the-root.

Cause 2 of 7: ECS-managed EBS volumes are never created or attached to a task.
AWS: a task launched with a managed EBS volume configuration gets an `AmazonElasticBlockStorage` attachment (status ATTACHED) beside its ENI attachment, each task gets its OWN volume, the volume's bytes survive into a volume created from its snapshot, and the volume is deleted when the task stops.
Emulator: DescribeTasks shows only the ElasticNetworkInterface attachment ("expected one EBS attachment on the task, got [{... 'type': 'ElasticNetworkInterface' ...}]"), and the snapshot-restore reader exits 7, meaning the restored file is missing or differs.
Why: no stateful ECS workload can be modelled — data written by a task is not durable and the per-task volume lifecycle (create, attach, delete-on-stop, snapshot) is entirely absent.
Fix: the managed-EBS volume lifecycle in the task runtime/state (attachment records on RunTask/service deployments, volume creation from size/snapshot, delete-on-task-stop).
Traces: ec2__ecs.service-task-managed-ebs-volume-is-deleted-when-the-task-stops, ec2__ecs.update-service-volume-configuration-gives-each-new-task-its-own-ebs-volume, ec2__ecs.retained-task-ebs-volume-snapshot-restores-its-bytes-into-a-new-task.

Cause 3 of 7: the RunTask refusal for a managed EBS volume with neither size nor snapshot carries an emulator-authored message.
AWS: `InvalidParameterException` with "ECS managed EBS volume configuration was invalid for volume '<volumeName>'. Encountered 'MissingParameter' error from AmazonEC2: \"The request must contain the parameter size/snapshot\"" — fixed text apart from `<volumeName>`, which is the volume name from the request (Smithy: ServiceManagedEBSVolumeConfiguration.sizeInGiB "You must specify either a volume size or a snapshot ID").
Emulator: `InvalidParameterException` with "You must specify either a volume size or a snapshot ID." — a paraphrase that drops the volume name and the relayed EC2 error.
Why: a client cannot tell WHICH volume of a multi-volume task was invalid, and message-matching breaks.
Fix: RunTask's volumeConfigurations validation message.
Traces: ec2__ecs.run-task-managed-ebs-volume-without-size-or-snapshot-rejected.

Cause 4 of 7: RunTask answers one generic message for every volume-configuration mismatch instead of naming the volume.
AWS: when a runtime volume configuration names a volume that is not `configuredAtLaunch` in the revision (or is not declared at all), the refusal is `InvalidParameterException` with "The volume name '<volumeName>' in your request does not have a matching volume in your Task Definition that is configurable at launch." — fixed text with the requested volume name.
Emulator: both cases answer "Task definition has configuredAtLaunch volume but no volume configuration provided at runtime.", which describes the OPPOSITE condition (a missing configuration) and names no volume.
Why: a client is told its request omitted a configuration it actually supplied, and cannot identify the offending volume.
Fix: RunTask's volumeConfigurations-vs-revision validation (per-volume matching and its message).
Traces: ec2__ecs.run-task-volume-configuration-for-a-volume-not-configured-at-launch-rejected, ec2__ecs.run-task-volume-configuration-for-an-undeclared-volume-rejected.

Cause 5 of 7: UpdateService accepts `volumeConfigurations` naming a volume the service's revision does not have.
AWS: the request is refused with a 400 InvalidParameterException naming the volume and no deployment starts.
Emulator: HTTP 200 with a new PRIMARY deployment.
Why: the client's typo becomes a deployment that cannot exist on AWS.
Fix: UpdateService validation of volumeConfigurations.
Traces: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected.

Cause 6 of 7: a container instance registers no log-driver or docker-plugin capability attributes, so placement constraints derived from them never bind.
AWS: the agent registers `ecs.capability.logging-driver.<driver>` for each driver in its config and `ecs.capability.docker-plugin.<name>` for each installed volume plugin; a revision using a driver or plugin gets the matching `requiresAttributes` entry and is NOT placed on an instance lacking it.
Emulator: the instance registers none of them ("the config lists log drivers ['awslogs','json-file'], the instance registered []") and the revision derives no plugin requirement ("the plugin volume did not require 'ecs.capability.docker-plugin.sim2realvolumes'; required []").
Why: tasks that real ECS refuses to place on an unequipped host are placed, so log delivery and volume plugins silently fail at runtime instead of being caught by placement.
Fix: RegisterContainerInstance's attribute derivation and RegisterTaskDefinition's requiresAttributes derivation for log drivers and docker volume plugins.
Traces: ec2__ecs.task-with-a-log-driver-the-agent-config-omits-is-not-placed, ec2__ecs.task-needing-a-volume-plugin-the-instance-lacks-is-not-placed.

Cause 7 of 7: opting a service into a gateway starts no deployment, and a gateway's load-balancer ENIs never move to a new inbound security group.
AWS: an UpdateService that adds a gateway connector starts a new deployment (the tasks must be re-placed behind the gateway), and an UpdateGateway that moves the load balancer to a new inbound security group re-associates the load balancer's ENIs, after which the old security group can be deleted.
Emulator: "the update that opts the ctrl service in started no new deployment", and the ENIs keep both old groups — "gave up waiting for the load balancer's interfaces to move to the new inbound group; last read [['sg-…9c','sg-…a2'], ['sg-…9c','sg-…a2']]".
Why: gateway opt-in appears to succeed while nothing is re-deployed or re-wired, and a security group that AWS would release stays referenced, so DeleteSecurityGroup keeps failing.
Fix: UpdateService's gateway-connector deployment trigger, and UpdateGateway's load-balancer ENI/security-group reconciliation.
Traces: ec2__ecs.gateway-association-places-no-load-balancer-enis-until-a-service-opts-in, ec2__ecs.inbound-security-group-delete-rejected-until-update-gateway-moves-its-load-balancer-off-it.

## Evidence
1: `botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the RunTask operation: The specified capacity provider strategy cannot contain a capacity provider that is not associated with the cluster. Associate the capacity provider with the cluster or specify a valid capacity provider and try again.` for a provider created WITH that cluster.
2: "expected one EBS attachment on the task, got [{'id': ..., 'type': 'ElasticNetworkInterface', 'status': 'ATTACHED', ...}]"; "the reader task should read back the writer's bytes and exit 0, got 7".
3: actual ('InvalidParameterException', 'You must specify either a volume size or a snapshot ID.'); expected ('InvalidParameterException', 'ECS managed EBS volume configuration was invalid for volume \'data\'. Encountered \'MissingParameter\' error from AmazonEC2: "The request must contain the parameter size/snapshot"').
4: actual ('InvalidParameterException', 'Task definition has configuredAtLaunch volume but no volume configuration provided at runtime.'); expected ('InvalidParameterException', "The volume name '<volumeName>' in your request does not have a matching volume in your Task Definition that is configurable at launch.").
5: expected a refusal; actual HTTP 200 with a PRIMARY deployment on the service.
6: "the config lists log drivers ['awslogs', 'json-file'], the instance registered []"; "the plugin volume did not require 'ecs.capability.docker-plugin.sim2realvolumes'; required []".
7: "the update that opts the ctrl service in started no new deployment"; "gave up waiting for the load balancer's interfaces to move to the new inbound group".

## Steps to Reproduce
1. CreateCapacityProvider of type MANAGED_INSTANCES with `cluster` set, then RunTask with a capacityProviderStrategy naming it (cause 1).
2. RunTask / CreateService with a managed EBS volumeConfiguration and read DescribeTasks attachments; stop the task and re-create from its snapshot (cause 2).
3. RunTask with a managedEBSVolume lacking both sizeInGiB and snapshotId (cause 3); with a volumeConfiguration for a volume that is not configuredAtLaunch and for a volume not declared at all (cause 4).
4. UpdateService with a volumeConfiguration naming an unknown volume (cause 5).
5. Register a container instance whose agent config lists log drivers and a docker volume plugin; read its attributes and the requiresAttributes of a revision using them (cause 6).
6. Associate a gateway with a cluster, UpdateService to add its connector (cause 7a); UpdateGateway to a new inbound security group and then delete the old one (cause 7b).
