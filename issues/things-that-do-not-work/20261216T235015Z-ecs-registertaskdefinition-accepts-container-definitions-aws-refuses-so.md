Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers ecs-fargate-task-definition-stop-timeout-bounds ecs-register-task-definition-awsvpc-refuses-container-hostname ecs-register-task-definition-refuses-success-dependency-on-essential-container ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected ecs-task-definition-fault-injection-network-mode
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|$.__type
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|$.message
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|status
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.revision
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.taskDefinitionArn
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes
Issue-Key: ecs|ListTaskDefinitions|2xx->2xx|$.taskDefinitionArns[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.compatibilities[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.networkMode
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.placementConstraints[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.revision
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.taskDefinitionArn
Issue-Related: 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECS RegisterTaskDefinition accepts container definitions AWS refuses, so revisions drift

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
TEN net-new causes, all rooted in RegisterTaskDefinition's missing container-definition validation and in the revision/listing drift that accepting those registrations causes. Every cause below must replay clean before this issue is closed; each names its own fixture and step, and the nine causes beyond the representative are listed in trace_ids.

Cause 1 of 10 — RegisterTaskDefinition answers 200 for container definitions AWS refuses with 400 (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#1; the same cluster covers 12 recorded steps across 8 fixtures: awsvpc extraHosts/dnsServers, awsvpc container hostname, a SUCCESS dependsOn condition on an essential container, a systemControls namespace outside the permitted prefixes, stopTimeout out of bounds, restartPolicy.restartAttemptPeriod out of bounds, restartPolicy.ignoredExitCodes over its limit, an 11th placementConstraint, and a fault-injection networkMode combination).
AWS: Smithy: RegisterTaskDefinition models errors ClientException (400) and InvalidParameterException (400); containerDefinitions is required. The model does not enumerate the cross-field rules, so the specific rules are recorded behavior only. The recordings show AWS answering HTTP 400 with __type 'ClientException' and a message whose fixed text states the rule and whose variable parts are taken from the request — e.g. 'Extra hosts are not supported on container when networkMode=awsvpc.' (fixed text 'Extra hosts are not supported on container'/'when networkMode=' plus the submitted networkMode value), and the parallel refusals for container hostname, SUCCESS dependency on an essential container, non-namespaced systemControls, out-of-range stopTimeout/restartAttemptPeriod, ignoredExitCodes over its limit and the 11th placement constraint.
Emulator: returns HTTP 200 and registers the definition. Replay reports 'status: expected 400, got 200; $.__type: missing (expected ClientException, got None); $.message: missing (expected "Extra hosts are not supported on container when networkMode=awsvpc.", got None)'.
Why: a client that relies on AWS refusing an invalid definition gets a usable revision back instead of a ClientException, so invalid configuration silently reaches the scheduler and no client-side error path is ever exercised.
Fix: RegisterTaskDefinition's input validation in the ecs service crate — the cross-field container-definition rules (networkMode vs extraHosts/dnsServers/hostname, dependsOn conditions, systemControls namespace prefixes, numeric bounds, list caps) must run before the revision is minted.

Cause 2 of 10 — the register response for a VALID definition carries the wrong revision because the refused ones consumed revision numbers (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#3).
AWS: recorded behavior only — a request AWS refuses with 400 mints no revision, so the family's next accepted registration is revision 1 and taskDefinitionArn ends ':1'. Smithy: TaskDefinition.revision/taskDefinitionArn.
Emulator: serves revision 3 and an ARN ending ':3' for what AWS records as ':1'; the same response also omits requiresAttributes entry 'com.amazonaws.ecs.capability.docker-remote-api.1.21'.
Why: every client that stores or references the returned revision/ARN addresses a revision number that does not exist in AWS, so later Describe/Deregister/service updates built on it target the wrong revision.
Fix: follows from Cause 1 (no revision allocated on a refused registration) in RegisterTaskDefinition's handler and the task-definition state's revision counter.

Cause 3 of 10 — same drift one step later, with requiresAttributes absent entirely (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#4).
AWS: revision 2, ARN ending ':2', requiresAttributes [docker-remote-api.1.17, docker-remote-api.1.21].
Emulator: revision 4, ARN ending ':4', requiresAttributes missing (null).
Why: as Cause 2, plus the placement-attribute contract is empty.
Fix: RegisterTaskDefinition handler + requiresAttributes derivation.

Cause 4 of 10 — ListTaskDefinitions enumerates the revisions the refused registrations created (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#5).
AWS: recorded behavior only — the family lists exactly the accepted revisions, so only ':1' and ':2' appear.
Emulator: additionally lists ':3' and ':4'. Replay: '$.taskDefinitionArns[2]: extra ... $.taskDefinitionArns[3]: extra'.
Why: a client paging the family sees revisions AWS never created, so revision counts, 'latest' resolution and cleanup loops all operate on phantom revisions.
Fix: consequence of Cause 1 in the task-definition state.

Cause 5 of 10 — stopTimeout bounds: the accepted-after-refusal revision is off by one (fixture ecs-fargate-task-definition-stop-timeout-bounds, step task#3).
AWS: revision 2, ARN ending ':2'.
Emulator: revision 3, ARN ending ':3'.
Why/Fix: as Cause 2 — RegisterTaskDefinition must refuse the out-of-bounds stopTimeout instead of minting a revision for it.

Cause 6 of 10 — ListTaskDefinitions lists a revision AWS never minted for the awsvpc-hostname family (fixture ecs-register-task-definition-awsvpc-refuses-container-hostname, step task#2).
AWS: the list is empty for the family, because the only registration so far was refused.
Emulator: lists one ARN ending ':1'. Replay: '$.taskDefinitionArns[0]: extra'.
Why/Fix: as Cause 4.

Cause 7 of 10 — DescribeTaskDefinition for the family resolves to the phantom revision, so networkMode and compatibilities are wrong (fixture ecs-register-task-definition-awsvpc-refuses-container-hostname, step task#4).
AWS: taskDefinition.networkMode 'bridge', compatibilities beginning 'EXTERNAL', requiresAttributes containing docker-remote-api.1.17 and docker-remote-api.1.21.
Emulator: networkMode 'awsvpc', compatibilities[0] 'EC2', requiresAttributes missing those entries — i.e. the content of the registration AWS refused.
Why: a describe of the family returns the configuration AWS rejected, so a client reads a networkMode and compatibility set that could never exist in AWS.
Fix: RegisterTaskDefinition validation (Cause 1) plus the compatibilities derivation in the task-definition handler.

Cause 8 of 10 — ListTaskDefinitions lists both phantom restart-policy revisions (fixture ecs-register-task-definition-restart-attempt-period-bounds, step task#3).
AWS: no revisions listed for the family at this point.
Emulator: lists ':1' and ':2'.
Why/Fix: as Cause 4.

Cause 9 of 10 — ListTaskDefinitions lists the 11-placement-constraint revision AWS refused (fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#4).
AWS: only the accepted ':1' is listed.
Emulator: also lists ':2'.
Why/Fix: as Cause 4.

Cause 10 of 10 — DescribeTaskDefinition serves a definition with 11 placementConstraints (fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#5).
AWS: Smithy: RegisterTaskDefinition.placementConstraints -> TaskDefinitionPlacementConstraints; the recordings show AWS capping the list at 10 and refusing an 11th with 400, so the described revision 1 carries exactly 10 constraints and requiresAttributes [docker-remote-api.1.21].
Emulator: describes revision 2 with an 11th constraint {type memberOf, expression attribute:...} present and requiresAttributes missing.
Why: a client reads a definition that violates AWS's own documented cap, so any round-trip of that definition back to AWS fails.
Fix: RegisterTaskDefinition validation (list cap) and the task-definition state.

## Evidence
Representative cluster (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#1, RegisterTaskDefinition), 12 affected steps:
  Expected: HTTP 400, body {"__type": "ClientException", "message": "Extra hosts are not supported on container when networkMode=awsvpc."} — fixed text is the rule sentence; the variable part is the networkMode value from the request (and, for the sibling refusals in this cluster, the offending member name/value).
  Actual: HTTP 200 with a registered taskDefinition; __type and message absent.
  Affected (same cause): ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#1,#task#2; ecs-fargate-task-definition-stop-timeout-bounds#task#2,#task#4; ecs-register-task-definition-awsvpc-refuses-container-hostname#task#1; ecs-register-task-definition-refuses-success-dependency-on-essential-container#task#1; ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes#task#1; ecs-register-task-definition-restart-attempt-period-bounds#task#1,#task#2; ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#1; ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#3; ecs-task-definition-fault-injection-network-mode#task#3.

Other causes, replay detail verbatim:
- ...extra-hosts-and-dns-servers#task#3: '$.taskDefinition.revision: value_mismatch (expected 1, got 3)' / '$.taskDefinition.taskDefinitionArn: value_mismatch (expected ...:1, got ...:3)' / requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"] missing.
- ...extra-hosts-and-dns-servers#task#4: 'revision: expected 2, got 4'; 'requiresAttributes: missing (expected [1.17, 1.21], got None)'.
- ...extra-hosts-and-dns-servers#task#5 (ListTaskDefinitions): '$.taskDefinitionArns[2]: extra', '$.taskDefinitionArns[3]: extra'.
- ecs-fargate-task-definition-stop-timeout-bounds#task#3: 'revision: expected 2, got 3'.
- ecs-register-task-definition-awsvpc-refuses-container-hostname#task#2 (ListTaskDefinitions): '$.taskDefinitionArns[0]: extra'.
- ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4 (DescribeTaskDefinition): 'networkMode: expected bridge, got awsvpc'; 'compatibilities[0]: expected EXTERNAL, got EC2'; requiresAttributes 1.17 and 1.21 missing.
- ecs-register-task-definition-restart-attempt-period-bounds#task#3 (ListTaskDefinitions): two extra ARNs (':1', ':2').
- ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#4 (ListTaskDefinitions): '$.taskDefinitionArns[1]: extra'.
- ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5 (DescribeTaskDefinition): '$.taskDefinition.placementConstraints[10]: extra'; 'revision: expected 1, got 2'.
Status on both sides is 200 for causes 2-10; only the body diverges.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#1: RegisterTaskDefinition with networkMode=awsvpc and a containerDefinition carrying extraHosts. The emulator answers 200 and mints a revision; AWS answers 400 ClientException 'Extra hosts are not supported on container when networkMode=awsvpc.'
4. Continue the same fixture to task#3/task#4 (the valid registrations) and task#5 (ListTaskDefinitions): the revision numbers and ARNs are shifted by the count of registrations the emulator should have refused, and the listing contains those extra revisions.
5. Repeat for each fixture#step binding in trace_ids — ecs-fargate-task-definition-stop-timeout-bounds#task#3, ecs-register-task-definition-awsvpc-refuses-container-hostname#task#2 and #task#4, ecs-register-task-definition-restart-attempt-period-bounds#task#3, ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#4 and #task#5 — to see the same drift in each family.
