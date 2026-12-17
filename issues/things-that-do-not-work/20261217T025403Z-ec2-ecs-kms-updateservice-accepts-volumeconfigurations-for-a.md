Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected
Issue-Key: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected|_refused#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# ec2__ecs__kms: UpdateService accepts volumeConfigurations for a task-definition volume that is not configuredAtLaunch

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: a managed-EBS volume configuration is accepted against a revision that never declared the volume as configurable at launch.
AWS: Smithy (ecs): UpdateService models InvalidParameterException (client, 400). A volumeConfigurations entry may only name a task-definition volume declared with configuredAtLaunch=true; naming any other volume is refused 400 InvalidParameterException with the message 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.' (entirely fixed text — no request values appear in it). The refused update leaves the service on its existing revision and stores no volumeConfigurations on the deployment.
Emulator: answers HTTP 200 with the full service object — the update is applied, a new PRIMARY deployment is created on the named revision — even though the revision's volume is not configuredAtLaunch.
Why: a client that mis-wires an encrypted managed EBS volume (here, one naming a KMS key) gets a service that reports as updated while no such volume can ever be provisioned; the InvalidParameterException it is written to handle never arrives, so the misconfiguration is discovered only when tasks fail to start.
Fix: the UpdateService handler's validation — cross-check every volumeConfigurations name against the target task definition's configuredAtLaunch volumes before mutating service state.
Traces: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected

## Evidence
Expected (AWS): ('InvalidParameterException', 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.'), the service left on its prior revision with no volumeConfigurations on its deployment.
Actual (emulator): 'the call was expected to be refused but returned {'service': {'serviceArn': 'arn:aws:ecs:us-west-2:000000000000:service/<cluster>/<service>', ..., 'taskDefinition': 'arn:aws:ecs:...:task-definition/<td>:1', 'deployments': [{'id': 'ecs-svc/0000000000000000002', 'status': 'PRIMARY', ...}]}}' — HTTP 200 and a new deployment.

## Steps to Reproduce
1. RegisterTaskDefinition with a volume that is NOT marked configuredAtLaunch.
2. CreateService on that revision.
3. UpdateService(cluster, service, taskDefinition=<that revision>, volumeConfigurations=[{'name': '<that volume>', 'managedEBSVolume': {'encrypted': True, 'kmsKeyId': '<key arn>', 'sizeInGiB': 1, 'volumeType': 'gp3', 'roleArn': '<infrastructure role>'}}]) -> the emulator answers 200 and updates the service; AWS answers 400 InvalidParameterException.
