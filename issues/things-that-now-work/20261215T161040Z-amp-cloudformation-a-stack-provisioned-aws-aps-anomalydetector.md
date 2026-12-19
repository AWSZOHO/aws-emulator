Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete
Issue-Key: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete|run#20|AssertionError|assert read == want, f"DescribeAnomalyDetector {read!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 6a619d85a5c62e4447350e4820719477b7bd53de

# amp__cloudformation: a stack-provisioned AWS::APS::AnomalyDetector carries none of CloudFormation's aws:cloudformation:* system tags

> _Note: this issue was identified against the code base at commit `6a619d85a5c62e4447350e4820719477b7bd53de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAnomalyDetector

## Description
Cause 1 of 1: CloudFormation adds none of its three system tags to the AWS::APS::AnomalyDetector it provisions, so DescribeAnomalyDetector reports only the caller-supplied/propagated tags.

AWS: recorded behavior only — CloudFormation's tagging of the resources it provisions is not expressed in any Smithy model. Smithy (amp): `AnomalyDetectorDescription$tags` is a `TagMap` (@length max 50) documented "The tags applied to the anomaly detector." AWS CloudFormation stamps every taggable resource it creates with three AWS-reserved keys in addition to the stack-level tags it propagates and the resource's own template `Tags`: `aws:cloudformation:stack-name` (the stack's name), `aws:cloudformation:stack-id` (the stack's StackId ARN) and `aws:cloudformation:logical-id` (the resource's logical id in the template). The recording's DescribeAnomalyDetector therefore reports five keys for a stack with one stack-level tag and one template tag on the detector: the propagated stack tag, the template's own detector tag, and the three `aws:cloudformation:*` keys. Those keys are set by the service side, never by the caller.

Emulator: DescribeAnomalyDetector reports only the propagated stack tag and the template's own tag; all three `aws:cloudformation:*` keys are absent. Stack-tag propagation and the template `Tags` path both work, and every other read member (arn, anomalyDetectorId, alias, evaluationIntervalInSeconds, missingDataAction, configuration, labels) matches — the gap is specific to the system-tag set for this resource type.

Why: a client that attributes an anomaly detector to its owning stack from its tags, or that selects/filters APS resources by `aws:cloudformation:stack-name` / `stack-id` (Resource Groups, tag-based cost allocation, drift detection and stack-scoped cleanup tooling), sees a detector it cannot tie to any stack and will either skip it or treat it as orphaned. The tag VALUES are environment-specific (stack name, StackId ARN, logical id come from the request/template and the emulator's own stack state) — only the presence of the three keys and the source each value is taken from is the requirement.

Fix: the CloudFormation AWS::APS::AnomalyDetector provisioning handler's tag assembly — the system tags must be applied service-side, since amp's public tag validation refuses caller-supplied keys with the reserved `aws:` prefix (`reserved_tag_key` / RESERVED_TAG_KEY_PREFIX in the amp state module). Related open issue 20261213T205413Z-amp-cloudformation-3-net-new-causes-prometheusendpoint-carries.md reports the same missing system-tag set for AWS::APS::RuleGroupsNamespace (its Cause 3); that issue does not carry this check's replay key and does not cover AWS::APS::AnomalyDetector, so this detector-type gap is filed separately — a fix that covers every AWS::APS::* type closes both.

Traces: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete.

## Evidence
Check amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete, assertion `read == want` on the DescribeAnomalyDetector read-back.

Expected tags (five keys): {'sim2real': '<stack-name>', 'sim2real-detector': '<detector-alias>', 'aws:cloudformation:stack-name': '<stack-name>', 'aws:cloudformation:logical-id': 'Detector', 'aws:cloudformation:stack-id': '<stack-id ARN>'}.

Actual tags (two keys): {'sim2real-detector': '<detector-alias>', 'sim2real': '<stack-name>'} — the three aws:cloudformation:* keys are missing.

All other compared members matched exactly: arn (arn:<partition>:aps:<region>:<account>:anomalydetector/<ws-id>/<ad-id>), anomalyDetectorId, alias, evaluationIntervalInSeconds=300, missingDataAction={'skip': True}, configuration.randomCutForest (query/shingleSize/sampleSize/ignoreNearExpectedFromAbove/ignoreNearExpectedFromBelow), labels={'tier': 'checkout'}. The ids, aliases and ARNs in the observed values are per-run and are not part of the finding.

## Steps to Reproduce
1. CreateStack with a stack-level Tag (e.g. Key 'sim2real', Value <stack-name>) and Resources = an AWS::APS::Workspace ('Prom') plus an AWS::APS::AnomalyDetector logical id 'Detector' whose Properties set Workspace={Fn::GetAtt: [Prom, Arn]}, Alias, EvaluationIntervalInSeconds 300, Configuration.RandomCutForest, MissingDataAction.Skip=true, Labels=[{Key: tier, Value: checkout}] and Tags=[{Key: sim2real-detector, Value: <detector-alias>}].
2. Wait for CREATE_COMPLETE, then read the stack Outputs to obtain the workspace id and the detector ARN (its last segment is the anomalyDetectorId).
3. Call amp DescribeAnomalyDetector(workspaceId=<ws-id>, anomalyDetectorId=<ad-id>) and inspect `anomalyDetector.tags`.
4. Observe only the propagated stack tag and the template's own tag; aws:cloudformation:stack-name, aws:cloudformation:stack-id and aws:cloudformation:logical-id are all absent.
