Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-deployment-pause-hook-continue
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-deployment-pause-hook-continue ecs-taskset-lifecycle-ec2
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].sourceServiceRevisions[*].requestedTestTrafficWeight
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].targetServiceRevision.requestedTestTrafficWeight
Issue-Key: ecs|DeleteService|2xx->2xx|$.service.taskSets[*].serviceArn
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8771d35588552b2c1c703eca19741b5ee651f961

# ECS service-deployment and task-set responses carry wrong field values

> _Note: this issue was identified against the code base at commit `8771d35588552b2c1c703eca19741b5ee651f961`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServiceDeployments

## Description
2 net-new causes in the ecs response serializers/state, bundled; both must be closed.

Cause 1 of 2: DescribeServiceDeployments reports the test-traffic weight on the wrong service revision — the weights of the source and target revisions are transposed.
AWS: Smithy: ServiceRevisionSummary.requestedTestTrafficWeight -> Double, documented as 'the percentage of test traffic that is directed to this service revision'; it is reported per revision on ServiceDeployment.sourceServiceRevisions[] and ServiceDeployment.targetServiceRevision. The model does not state the value for a paused deployment, so the distribution is recorded behavior only: at this point of the deployment the recording shows all test traffic still attributed to the source revision (sourceServiceRevisions[0].requestedTestTrafficWeight = 100.0) and none to the target revision (targetServiceRevision.requestedTestTrafficWeight = 0.0). The requirement is which revision the weight is attributed to, not the literal numbers of one run.
Emulator: status 200, but the two weights are swapped: sourceServiceRevisions[0].requestedTestTrafficWeight = 0.0 and targetServiceRevision.requestedTestTrafficWeight = 100.0.
Why: a client driving a blue/green or paused rolling deployment reads these weights to decide whether test traffic has been shifted to the new revision. With the values transposed, the client concludes the shift has already happened (target at 100%) while AWS reports it has not, so it continues or promotes a deployment prematurely — and the inverse reading makes a rollback decision on the wrong revision.
Fix: the ServiceDeployment/ServiceRevisionSummary projection used by the DescribeServiceDeployments handler in the ecs service crate (the mapping from deployment state to source vs target revision weights), and the deployment state that assigns the weights.
Traces: ecs-service-deployment-pause-hook-continue#task#11.

Cause 2 of 2: the TaskSet.serviceArn the emulator serves embeds the cluster name, so it is not the service ARN AWS reports for a task set.
AWS: Smithy: TaskSet.serviceArn -> String, 'the Amazon Resource Name (ARN) of the service the task set exists in'. The ARN layout is recorded behavior only: the recorded DeleteService response reports it as arn:aws:ecs:<region>:<account>:service/<service-name> — a single 'service/' resource segment naming the service, with no cluster-name segment. The fixed text is the arn:aws:ecs:...:service/ prefix; region, account id and the service name are values taken from the request and from state, and never literal values from one recording.
Emulator: status 200, but serviceArn is rendered with an extra cluster segment: arn:aws:ecs:<region>:<account>:service/<cluster-name>/<service-name>.
Why: the ARN is an identity a client feeds straight back into other calls and into IAM resource matching. An ARN with an extra path segment does not equal the service ARN the same client got from CreateService/DescribeServices in AWS, so ARN equality checks, resource-policy/condition matching and any CodeDeploy/external-deployment flow that keys task sets by their owning service ARN all fail or bind nothing.
Fix: the TaskSet serializer / task-set state in the ecs service crate — the place that formats serviceArn when projecting task sets onto the DeleteService (and any other task-set-carrying) response. Hypothesis: the code reuses the cluster-qualified service-ARN builder used elsewhere in the crate for this member.
Traces: ecs-taskset-lifecycle-ec2#teardown#12.

Neither cluster is owned by an open issue (replay reported owned_by empty for both). The open issue 20261029T175259Z-ecs-deletetaskset-stub.md concerns an unimplemented DeleteTaskSet operation and does not cover the serviceArn rendering; 20261212T235339Z-ecs-service-responses-default-availabilityzonerebalancing-to-disabled-and.md covers availabilityZoneRebalancing and deployment progress, not the test-traffic weights.

## Evidence
Cause 1 — fixture ecs-service-deployment-pause-hook-continue step task#11, DescribeServiceDeployments, expected status 200 / actual 200:
  '$.serviceDeployments[0].sourceServiceRevisions[0].requestedTestTrafficWeight: value_mismatch (expected 100.0, got 0.0)'
  '$.serviceDeployments[0].targetServiceRevision.requestedTestTrafficWeight: value_mismatch (expected 0.0, got 100.0)'
  i.e. AWS attributes the test traffic to the SOURCE revision at this stage; the emulator attributes it to the TARGET revision.

Cause 2 — fixture ecs-taskset-lifecycle-ec2 step teardown#12, DeleteService, expected status 200 / actual 200:
  '$.service.taskSets[0].serviceArn: value_mismatch (expected 'arn:aws:ecs:us-west-2:000000000000:service/sim2real-probe-ecs-ecs-ts-svc-e01ca05b', got 'arn:aws:ecs:us-west-2:000000000000:service/sim2real-probe-ecs-ecs-ts-cluster-e01ca05b/sim2real-probe-ecs-ecs-ts-svc-e01ca05b')'
  The divergence is the extra <cluster-name> path segment, not the probe-generated names: expected shape is arn:aws:ecs:<region>:<account>:service/<service-name>.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Cause 1: follow fixture ecs-service-deployment-pause-hook-continue to step task#11 — create a service with a deployment that pauses at a hook, then call DescribeServiceDeployments. Compare serviceDeployments[0].sourceServiceRevisions[0].requestedTestTrafficWeight and serviceDeployments[0].targetServiceRevision.requestedTestTrafficWeight against the recording: the two values are transposed.
4. Cause 2: follow fixture ecs-taskset-lifecycle-ec2 to step teardown#12 — create an EXTERNAL-deployment service with a task set on an EC2 cluster, then DeleteService. Read service.taskSets[0].serviceArn: it carries an extra cluster-name segment ('service/<cluster>/<service>') where AWS reports 'service/<service>'.
