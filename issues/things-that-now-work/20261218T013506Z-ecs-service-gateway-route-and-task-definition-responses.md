Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-deployment-pause-hook-continue
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-deployment-pause-hook-continue ecs-service-lifecycle-on-cluster ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive ecs-gateway-route-describe-for-connected-service ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers ecs-register-task-definition-awsvpc-refuses-container-hostname
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DeleteService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*]
Issue-Key: ecs|DescribeGatewayRoute|2xx->2xx|$.gatewayRoute.resources.hostSharedAlb[*].acmCertificateArn
Issue-Key: ecs|DescribeGatewayRoute|2xx->2xx|$.gatewayRoute.resources.hostSharedAlb[*].listenerRuleArn
Issue-Key: ecs|DescribeGatewayRoute|2xx->2xx|$.gatewayRoute.resources.hostSharedAlb[*].serviceSecurityGroupArn
Issue-Key: ecs|DescribeGatewayRoute|2xx->2xx|$.gatewayRoute.serviceUrl
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]
Issue-Related: 20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# ECS service, gateway-route and task-definition responses omit or default AWS-derived fields

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Four net-new causes in the ECS emulator, all of them response bodies that drop or default a value AWS derives and serves. Each cause is independent and must be closed on its own; the shared fault is that the ECS `Service`, `GatewayRoute` and `TaskDefinition` serializers/state emit emulator defaults instead of AWS-derived content.

Cause 1 of 4: `availabilityZoneRebalancing` is never carried on a service, so every Service body answers DISABLED.
  AWS: Smithy `Service$availabilityZoneRebalancing` targets enum `AvailabilityZoneRebalancing` with values ENABLED | DISABLED, and its documentation states the default explicitly: "For create service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED" and "For update service requests, when no value is specified ... Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value." `UpdateService` accepts `availabilityZoneRebalancing` on input; `DeleteService` and `DescribeServices` both return the same `Service` shape. So a service created without the member must report ENABLED, and must keep reporting ENABLED through UpdateService, DescribeServices and DeleteService until a request sets DISABLED.
  Emulator: every Service body reports `availabilityZoneRebalancing: "DISABLED"` where the recording has ENABLED. It diverges identically on three operations that return `Service` — UpdateService ($.service.availabilityZoneRebalancing, expected 'ENABLED', got 'DISABLED'), DeleteService ($.service.availabilityZoneRebalancing, same), and DescribeServices ($.services[0].availabilityZoneRebalancing, same) — all at HTTP 200, so the status and error class are correct and only the field value is wrong. The uniformity across create/update/delete/describe shows the value is defaulted at serialization (or defaulted to DISABLED at create) rather than stored per service.
  Why: a client that reads `availabilityZoneRebalancing` to decide whether AZ rebalancing is on sees it OFF on a service where AWS has it ON. Anything that reconciles desired-vs-actual service configuration (CDK/CloudFormation drift detection, a Terraform refresh, an operator script that enables rebalancing only when it reads DISABLED) will either report false drift or issue a redundant UpdateService forever, and a client that enables rebalancing explicitly cannot observe that it took effect.
  Fix: the service state and the `Service` serializer — default the member to ENABLED when CreateService omits it, persist whatever CreateService/UpdateService supplies, carry the stored value forward when UpdateService omits it, and render the stored value from the one Service serializer shared by CreateService, UpdateService, DescribeServices and DeleteService.
  Traces: ecs-service-deployment-pause-hook-continue#task#6 (UpdateService; also ecs-service-lifecycle-on-cluster#task#5 and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11); ecs-service-lifecycle-on-cluster#task#11 (DeleteService; also ...-tag-change-then-inactive#task#13); ecs-service-lifecycle-on-cluster#task#12 (DescribeServices; also ...-tag-change-then-inactive#task#12 and #task#14).

Cause 2 of 4: DescribeServices returns an empty `services` list for a service that exists.
  AWS: Smithy `DescribeServices` -> `DescribeServicesResponse { services: Services, failures: Failures }`; a named service that exists in the named cluster is returned as one element of `services`, and only a name that cannot be resolved goes to `failures`. Recorded behavior: HTTP 200 with one `services[0]` object carrying the service's clusterArn, createdAt, createdBy, currentServiceDeployment, currentServiceRevisions, deploymentConfiguration, deploymentController, deployments (one PRIMARY deployment with rolloutState COMPLETED), desiredCount, enableECSManagedTags, enableExecuteCommand and its `events` list including the steady-state event.
  Emulator: HTTP 200, but `$.services[0]` is absent entirely — the comparison reports `$.services[0]: missing (expected {...}, got None)`, i.e. the emulator served an empty `services` array (and no element at index 0) for the very service it had just created and updated in earlier steps of the same fixture. Note the same fixture's later DescribeServices (task#12) DOES return the service, so the service is in state; this call specifically resolves to nothing. Hypothesis: the lookup for this call does not match the service by the identifier form or cluster scoping the step uses, so it falls through to an empty result instead of returning the stored service.
  Why: DescribeServices is the primary read of ECS service state. A client that polls it after create/update — every deployment waiter, every `aws ecs wait services-stable`, every console-style reconciliation loop — sees the service as non-existent, so it either waits forever or concludes the service was never created and retries creation.
  Fix: the DescribeServices handler's service lookup and its empty-result path — resolve the requested service against the cluster's stored services, return it in `services`, and only emit a `failures` entry (never a silently empty `services`) when it genuinely cannot be resolved.
  Traces: ecs-service-lifecycle-on-cluster#task#6.

Cause 3 of 4: DescribeGatewayRoute omits serviceUrl and the ARNs of the ALB resources the gateway manages.
  AWS: Smithy `DescribeGatewayRoute` -> `DescribeGatewayRouteResponse { gatewayRoute: GatewayRoute }`. `GatewayRoute$serviceUrl` is documented as "The URL for accessing the service, including the https:// scheme", and `GatewayRoute$resources` is the union `GatewayRouteResources` whose `hostSharedAlb` member is a `GatewayRouteAlbResourcesList` of `GatewayRouteAlbResources`. That structure documents `acmCertificateArn` ("the ARN of the AWS Certificate Manager certificate"), `listenerRuleArn` ("the ARN of the listener rule for production traffic") and `serviceSecurityGroupArn` ("the ARN of the service security group in which the gateway manages the ingress rule for this route"). For a route attached to a connected service these are the infrastructure the gateway provisioned, so AWS populates them.
  Emulator: HTTP 200 with a `gatewayRoute` whose `serviceUrl` is absent and whose `resources.hostSharedAlb[0]` is present but missing `acmCertificateArn`, `listenerRuleArn` and `serviceSecurityGroupArn` (each reported `missing (expected '<shaped-not-asserted>', got None)`). The emulator answers the route's identity but never materialises the managed ALB/ACM/security-group resources behind it or the URL that fronts them. (The open issue 20261217T071158Z-ecs-describegatewayroute-stub.md was filed when this operation was an unimplemented scaffold; the operation now answers 200, and this divergence — a 200 with the resource fields hollowed out — is not covered by it and is not marked owned by it in the replay report.)
  Why: the whole point of a gateway route is the endpoint and the infrastructure it wires up. A client that reads `serviceUrl` to send traffic to the service gets nothing to connect to, and a client that reads `resources.hostSharedAlb[0].listenerRuleArn` / `serviceSecurityGroupArn` / `acmCertificateArn` to modify, audit or tear down the gateway-managed listener rule, ingress rule or certificate has no ARN to act on — so gateway-fronted service workflows cannot proceed past describe.
  Fix: the DescribeGatewayRoute handler and the gateway-route state — provision and store the managed ALB listener rule, service security group and ACM certificate when the route is created for a connected service, and render their ARNs plus the https:// serviceUrl from the stored route in the GatewayRoute serializer.
  Traces: ecs-gateway-route-describe-for-connected-service#task#12.

Cause 4 of 4: RegisterTaskDefinition omits a derived requiresAttributes entry and its revision counter drifts.
  AWS: Smithy `RegisterTaskDefinition` -> `RegisterTaskDefinitionResponse { taskDefinition: TaskDefinition }`. AWS derives `taskDefinition.requiresAttributes` from the features the container definitions actually use — for a definition using a container `hostname` override the recording shows the entry `{"name": "com.amazonaws.ecs.capability.docker-remote-api.1.17"}` — and AWS assigns `revision` as the next revision of that family, so the Nth accepted registration of a family is revision N and `taskDefinitionArn` ends in `:N`.
  Emulator: HTTP 200 (status correct) but the response drops the `com.amazonaws.ecs.capability.docker-remote-api.1.17` element from `requiresAttributes`, and reports `revision: 4` with `taskDefinitionArn` ending `:4` where AWS reports revision 2 and `:2`. The revision inflation is the downstream consequence of the emulator accepting registrations AWS refuses with 400 earlier in the same family (see Cause-1-adjacent fixtures), so the family's counter runs ahead of AWS's; the missing capability entry is an independent gap in the derivation. Two open issues describe these phenomena generally — 20261216T235015Z-ecs-task-definition-responses-omit-the-derived-requiresattributes.md and 20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md — but neither carries this fixture/step as a replay key (the replay report lists this cluster as unowned), so it is filed here and must be re-replayed against this step.
  Why: `taskDefinitionArn` is the handle every RunTask/CreateService/UpdateService call uses. A client that registers a definition and then references revision 2 (or re-reads the ARN it was handed) points at a different revision than AWS would hand it, so deployments pin the wrong revision; and a client that reads `requiresAttributes` to decide whether a container instance can run the definition (the documented purpose of the list) concludes the docker-remote-api 1.17 requirement does not exist and places the task on an instance that cannot honour the hostname override.
  Fix: the RegisterTaskDefinition handler's requiresAttributes derivation (emit the docker-remote-api capability entries implied by the container definitions, including 1.17 for a container `hostname`), and its input validation so that registrations AWS refuses with 400 do not consume a revision number in the family counter held in task-definition state.
  Traces: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#4; ecs-register-task-definition-awsvpc-refuses-container-hostname#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 2138 steps, 2006 passed, 120 mismatched, score 93.8%). Six divergence clusters with no owning issue and no blocking stub, all service=ecs:

Cause 1 — availabilityZoneRebalancing defaulted to DISABLED (3 clusters, 8 steps):
  UpdateService, ecs-service-deployment-pause-hook-continue#task#6, expected 200 / got 200:
    $.service.availabilityZoneRebalancing: value_mismatch (expected 'ENABLED', got 'DISABLED')
    affected: ecs-service-deployment-pause-hook-continue#task#6, ecs-service-lifecycle-on-cluster#task#5, ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11
  DeleteService, ecs-service-lifecycle-on-cluster#task#11, expected 200 / got 200:
    $.service.availabilityZoneRebalancing: value_mismatch (expected 'ENABLED', got 'DISABLED')
    affected: ecs-service-lifecycle-on-cluster#task#11, ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#13
  DescribeServices, ecs-service-lifecycle-on-cluster#task#12, expected 200 / got 200:
    $.services[0].availabilityZoneRebalancing: value_mismatch (expected 'ENABLED', got 'DISABLED')
    affected: ecs-service-lifecycle-on-cluster#task#12, ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#12, ...#task#14
  Smithy: Service$availabilityZoneRebalancing -> enum AvailabilityZoneRebalancing [ENABLED, DISABLED]; its docs state CreateService defaults to ENABLED and UpdateService inherits the existing value.

Cause 2 — DescribeServices serves an empty services list (1 cluster, 1 step):
  DescribeServices, ecs-service-lifecycle-on-cluster#task#6, expected 200 / got 200:
    $.services[0]: missing (expected {'availabilityZoneRebalancing': 'ENABLED', 'clusterArn': ..., 'createdBy': ..., 'currentServiceDeployment': ..., 'currentServiceRevisions': [...], 'deploymentConfiguration': {...}, 'deploymentController': {'type': 'ECS'}, 'deployments': [{... 'rolloutState': 'COMPLETED', 'status': 'PRIMARY' ...}], 'desiredCount': 0, 'enableECSManagedTags': False, 'enableExecuteCommand': False, 'events': [...]}, got None)
  The same fixture's DescribeServices at task#12 does return the service, so the service exists in emulator state and this specific call resolves to nothing.

Cause 3 — DescribeGatewayRoute hollow resources (1 cluster, 1 step):
  DescribeGatewayRoute, ecs-gateway-route-describe-for-connected-service#task#12, expected 200 / got 200:
    $.gatewayRoute.serviceUrl: missing (expected '<shaped-not-asserted>', got None)
    $.gatewayRoute.resources.hostSharedAlb[0].acmCertificateArn: missing (expected '<shaped-not-asserted>', got None)
    $.gatewayRoute.resources.hostSharedAlb[0].listenerRuleArn: missing (expected '<shaped-not-asserted>', got None)
    $.gatewayRoute.resources.hostSharedAlb[0].serviceSecurityGroupArn: missing (expected '<shaped-not-asserted>', got None)
  Smithy: GatewayRoute$serviceUrl (String, 'URL for accessing the service, including the https:// scheme'); GatewayRoute$resources -> union GatewayRouteResources { hostSharedAlb: GatewayRouteAlbResourcesList } -> GatewayRouteAlbResources { acmCertificateArn, loadBalancerArn, listenerArn, listenerRuleArn, testListenerRuleArns, loadBalancerSecurityGroups, serviceSecurityGroupArn }.

Cause 4 — RegisterTaskDefinition requiresAttributes omission + revision drift (1 cluster, 2 steps):
  RegisterTaskDefinition, ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#4, expected 200 / got 200:
    $.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.17'}, got None)
    $.taskDefinition.revision: value_mismatch (expected 2, got 4)
    $.taskDefinition.taskDefinitionArn: value_mismatch (expected '...:task-definition/<family>:2', got '...:task-definition/<family>:4')
    affected: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#4, ecs-register-task-definition-awsvpc-refuses-container-hostname#task#3
  (The ARN/revision values above are that recording's instance of the rule 'the Nth accepted registration of a family is revision N and its ARN ends in :N'; the family name and account are per-environment, not requirements.)

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), then inspect these steps:

Cause 1: replay fixture ecs-service-deployment-pause-hook-continue step task#6 (UpdateService) and read $.service.availabilityZoneRebalancing — it is 'DISABLED', AWS records 'ENABLED'. Repeat on ecs-service-lifecycle-on-cluster step task#11 (DeleteService, $.service.availabilityZoneRebalancing) and step task#12 (DescribeServices, $.services[0].availabilityZoneRebalancing). Equivalently by hand: CreateService without an availabilityZoneRebalancing member, then DescribeServices — AWS returns ENABLED (model-documented create default), the emulator returns DISABLED.

Cause 2: replay fixture ecs-service-lifecycle-on-cluster step task#6 (DescribeServices) and read $.services — it has no element at index 0, where AWS returns the one service created earlier in the fixture. Compare with step task#12 of the same fixture, where the same service IS returned.

Cause 3: replay fixture ecs-gateway-route-describe-for-connected-service step task#12 (DescribeGatewayRoute) and read $.gatewayRoute.serviceUrl and $.gatewayRoute.resources.hostSharedAlb[0] — serviceUrl, acmCertificateArn, listenerRuleArn and serviceSecurityGroupArn are all absent.

Cause 4: replay fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers step task#4 (RegisterTaskDefinition) and read $.taskDefinition.requiresAttributes — the com.amazonaws.ecs.capability.docker-remote-api.1.17 entry is absent — and $.taskDefinition.revision / taskDefinitionArn, which run ahead of AWS's revision because earlier registrations in the family that AWS refuses with 400 were accepted and consumed revision numbers. Also replay ecs-register-task-definition-awsvpc-refuses-container-hostname step task#3.

All four causes must be closed and all listed fixture#step pairs re-replayed before this issue is submitted.

## Resolution

Causes 1 and 2 (`availabilityZoneRebalancing` on every Service body, and the empty `services` list)
were already closed on mainline before this issue was picked up: their four keys replay `fixed`.

Cause 3 is closed: a gateway now provisions, per route, the listener rule and target group in
Elastic Load Balancing, the certificate in AWS Certificate Manager (held with the load balancer
whose published host it covers) and the ingress rule in the service's own Amazon EC2 security
group, and reports their ARNs beside the `https://` URL of the address its load balancer is
dialled at. All four `DescribeGatewayRoute` keys replay `fixed` and the
ecs-gateway-route-describe-for-connected-service fixture replays clean.

Cause 4 is closed for both halves this report names: `RegisterTaskDefinition` refuses the
container members an `awsvpc` task's own elastic network interface owns (`extraHosts`,
`dnsServers`, `dnsSearchDomains` and `hostname`) with the status, class and message AWS answers,
so such a registration consumes no revision of the family, and `requiresAttributes` carries the
`com.amazonaws.ecs.capability.docker-remote-api.1.17` a container's own hostname requires. The
two fixtures of that cluster still diverge at one later step on a DIFFERENT derived entry,
`com.amazonaws.ecs.capability.docker-remote-api.1.21`, which is owned by
20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md (key
`ecs|RegisterTaskDefinition|2xx->2xx|…docker-remote-api.1.21`) and
20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md (key
`ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes`): those two issues own
which revisions carry that entry, and it is left to them.
