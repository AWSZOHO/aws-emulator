Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete
Issue-Key: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e7c2f1f487b5a4eb6e48cb525e98f57fef943e76

# REOPENS: AWS::APS::AnomalyDetector still cannot be provisioned — the Detector resource goes CREATE_FAILED and takes the whole stack to ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `e7c2f1f487b5a4eb6e48cb525e98f57fef943e76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnomalyDetector

## Description
REOPENS 20261209T124555Z-amp-cloudformation-cloudformation-does-not-register-any-aws-aps-resource.md: its fix left the call refused.

Cause 1 of 1: a CloudFormation template declaring an AWS::APS::AnomalyDetector is now accepted at CreateStack (the registry gap that issue filed is closed for the sibling types), but the Detector resource itself fails to provision, so the stack rolls back.

AWS: Smithy: CreateAnomalyDetector is POST /workspaces/{workspaceId}/anomalydetectors with @httpResponseCode 202; input requires `alias` (AnomalyDetectorAlias, @length 1..64, @pattern ^[0-9A-Za-z][-.0-9A-Z_a-z]*$) and `configuration` (AnomalyDetectorConfiguration), and accepts `evaluationIntervalInSeconds` (@range 30..86400, @default 60), `missingDataAction`, `labels` (PrometheusMetricLabelMap, @length max 140) and `tags` (@length max 50); output carries `anomalyDetectorId` (@pattern ^ad-[0-9A-Za-z][-.0-9A-Z_a-z]*$), `arn` (@pattern ^arn:aws[-a-z]*:aps:[-a-z0-9]+:[0-9]{12}:anomalydetector/ws-.+/ad-.+$) and `status`. Its modelled refusals are AccessDeniedException(403), ConflictException(409), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400), InternalServerException(500). For the CloudFormation side this is recorded behavior only (the resource-type registry is not in any Smithy model): the recording shows a stack holding an AWS::APS::Workspace plus an AWS::APS::AnomalyDetector reaching CREATE_COMPLETE, with Fn::GetAtt Arn / Ref resolving to arn:<partition>:aps:<region>:<account>:anomalydetector/<ws-id>/<ad-id> and DescribeAnomalyDetector reading back every templated property (alias, evaluationIntervalInSeconds 300, configuration.randomCutForest with query/shingleSize/sampleSize/ignoreNearExpectedFromAbove.amount/ignoreNearExpectedFromBelow.ratio, missingDataAction.skip, labels, tags).

Emulator: the Workspace provisions (Prom CREATE_COMPLETE) and the Detector is then refused — the recorded event sequence is [('Prom','CREATE_COMPLETE'), ('Detector','CREATE_FAILED'), ('Detector','DELETE_COMPLETE'), ('Prom','DELETE_COMPLETE'), ('<stack-name>','ROLLBACK_COMPLETE')], so DescribeStacks reports StackStatus 'ROLLBACK_COMPLETE' where AWS reports 'CREATE_COMPLETE'. No stack outputs exist, so nothing downstream of the create is reachable. Hypothesis: the AWS::APS::AnomalyDetector provisioner refuses the template's property mapping (Configuration.RandomCutForest / MissingDataAction / Labels / EvaluationIntervalInSeconds) or never reaches amp at all — amp's own surface answers direct calls, since every amp-only check passes (22/22), and the three sibling APS types (Workspace, ResourcePolicy, RuleGroupsNamespace) now reach CREATE_COMPLETE in the other checks of this same service.

Why: an Amazon Managed Service for Prometheus anomaly detector cannot be deployed through CloudFormation at all, and because the failure rolls the stack back it also destroys the workspace declared beside it — a client gets a deleted stack instead of a deployed monitoring stack, and every downstream read (Ref, GetAtt Arn, DescribeAnomalyDetector, the child-only update that drops the detector, the stack delete) is unreachable.

Fix: the CloudFormation AWS::APS::AnomalyDetector resource provisioner — its template-property mapping onto the amp CreateAnomalyDetector input and the CREATE_FAILED reason it records (DescribeStackEvents should carry a ResourceStatusReason naming the refusal, which is the only way this is diagnosable today).

Traces: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete.

## Evidence
Expected: wait_stack(DescribeStacks) returns 'CREATE_COMPLETE' for a stack whose Resources are {Prom: AWS::APS::Workspace, Detector: AWS::APS::AnomalyDetector}.
Actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Prom', 'CREATE_COMPLETE'), ('Detector', 'CREATE_FAILED'), ('Detector', 'DELETE_COMPLETE'), ('Prom', 'DELETE_COMPLETE'), ('<stack-name>', 'ROLLBACK_COMPLETE')]  (check file line 244).
The fixed issue 20261209T124555Z-amp-cloudformation-cloudformation-does-not-register-any-aws-aps-resource.md claimed "AWS::APS::* provisioning handlers wired to the amp service state" and listed this exact check in its Issue-Trace-Ids; the type is no longer refused at CreateStack, but the resource create is still refused.

## Steps to Reproduce
1. Replay amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete.
2. CreateStack with Resources {"Prom": {"Type": "AWS::APS::Workspace", "Properties": {"Alias": "<alias>"}}, "Detector": {"Type": "AWS::APS::AnomalyDetector", "Properties": {"Workspace": {"Fn::GetAtt": ["Prom", "Arn"]}, "Alias": "<detector-alias>", "EvaluationIntervalInSeconds": 300, "Configuration": {"RandomCutForest": {"Query": "max(rate(sim2real_checkout_latency_seconds_sum[5m]))", "ShingleSize": 12, "SampleSize": 512, "IgnoreNearExpectedFromAbove": {"Amount": 2.5}, "IgnoreNearExpectedFromBelow": {"Ratio": 0.25}}}, "MissingDataAction": {"Skip": true}, "Labels": [{"Key": "tier", "Value": "checkout"}], "Tags": [{"Key": "sim2real-detector", "Value": "<detector-alias>"}]}}}.
3. Poll DescribeStacks until terminal: observe ROLLBACK_COMPLETE, and DescribeStackEvents showing Detector CREATE_FAILED, instead of CREATE_COMPLETE.
