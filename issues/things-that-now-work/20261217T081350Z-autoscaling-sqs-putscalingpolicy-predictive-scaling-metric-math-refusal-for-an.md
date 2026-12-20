Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected
Issue-Key: autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected|run#20|AssertionError|assert got == expected, f"an undefined Id in the expression should be refused: {got!r}"
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# PutScalingPolicy: predictive-scaling metric-math refusal for an undefined query Id uses a home-grown message instead of AWS's MetricDataQuery wording

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
One net-new root cause on the Auto Scaling control plane, grounded in a failing behavioral check of the `autoscaling__sqs` suite.

Cause 1 of 1 — PutScalingPolicy refuses a predictive-scaling configuration whose customized scaling metric contains a metric-math Expression naming an Id that no query in the same MetricDataQueries list defines, but it words the refusal itself instead of using AWS's wording for that error class.

AWS: a PredictiveScaling policy whose CustomizedScalingMetricSpecification.MetricDataQueries contains an entry with an Expression referencing an undefined Id is refused with HTTP 400, error code `ValidationError` and the message:
`The MetricDataQuery object for the customized scaling metric has a problem or incorrect syntax. Verify that the object is valid by using the CloudWatch GetMetricData API to investigate the issue and try again.`
That message is entirely FIXED text — it has no variable parts: AWS deliberately does not name the offending Id or the offending query, it points the caller at CloudWatch GetMetricData. AWS words the same class of failure per metric specification, so the `customized scaling metric` segment is the fixed text that identifies WHICH specification failed (the load-metric counterpart names the customized load metric). The refused policy is not stored: DescribePolicies(PolicyNames=[<that name>]) lists nothing afterwards, and a previously accepted policy on the same group is unchanged. Smithy: PutScalingPolicy takes PredictiveScalingConfiguration; the model declares only LimitExceededFault / ResourceContentionFault / ServiceLinkedRoleFailure for this operation and places no constraint on MetricDataQuery.Expression, so the Id-resolution rule and its message are service behavior — recorded behavior only for the exact string.

Emulator: refuses with the right code (`ValidationError`) but its own message `Error in expression 'backlog_per_instance': ID 'instance_count' not found` — a template that is nowhere in AWS's vocabulary, and which interpolates two values from the request (the Expression query's Id and the undefined Id it references) into text AWS keeps fixed and value-free.

Why: a client keying on the refusal text — including the SDK/console surfaces and any test asserting the documented metric-math refusal — sees a message AWS never emits, so validation-error handling and user-facing diagnostics diverge. It also leaks a per-request detail AWS intentionally withholds, so code written against the emulator's message will match nothing in production, while code written against AWS's message will fail to classify the emulator's refusal at all.

Fix: the message template in PutScalingPolicy's predictive-scaling validation (the metric-math Id-resolution check over PredictiveScalingConfiguration.MetricSpecifications[*].CustomizedScalingMetricSpecification.MetricDataQueries). The check itself fires at the right point and the code and status are already right — only the emitted message must become AWS's fixed text, with the matching `customized load metric` variant for the load-metric specification.

Traces: autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected.

Note on scope: this is not covered by any open issue. The nearest-titled open issue, 20261217T004809Z-application-autoscaling-list-member-constraint-messages-and-the-predictive-resourcelabel.md, is against `application-autoscaling` and concerns list-member constraint messages and the predictive ResourceLabel bound, not EC2 Auto Scaling's metric-math Id resolution.

## Evidence
Check autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected, assertion at line 174 of the check:

  AssertionError: an undefined Id in the expression should be refused: ('ValidationError', "Error in expression 'backlog_per_instance': ID 'instance_count' not found")

Expected (code, message):
  ('ValidationError', 'The MetricDataQuery object for the customized scaling metric has a problem or incorrect syntax. Verify that the object is valid by using the CloudWatch GetMetricData API to investigate the issue and try again.')

Got (code, message):
  ('ValidationError', "Error in expression 'backlog_per_instance': ID 'instance_count' not found")

Fixed vs variable: the expected message is 100% fixed text with no variable parts. In the emulator's message, `backlog_per_instance` is the Id of the Expression query in the request and `instance_count` is the undefined Id the Expression references — both are request values that AWS's message never contains. The error code (ValidationError) and HTTP 400 status already match; only the message diverges.

Positive control in the same check passed: the policy whose expression is `queue_size / running_capacity` (both Ids defined by sibling queries) is accepted, returns Alarms == [] and a PolicyARN ending `:autoScalingGroupName/<group>:policyName/<policy>`, and DescribePolicies round-trips the three query Ids in order with the Expression unchanged — so the emulator's expression handling is otherwise correct and the divergence is confined to the refusal message.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point autoscaling, ec2, ssm and sqs clients at it.
2. Create an SQS queue, and an Auto Scaling group of MinSize/MaxSize/DesiredCapacity 0/1/0 on a launch template in a one-subnet VPC.
3. Positive control: PutScalingPolicy(AutoScalingGroupName=<group>, PolicyName='queue-backlog', PolicyType='PredictiveScaling', PredictiveScalingConfiguration={Mode: ForecastOnly, MetricSpecifications: [{TargetValue: 100.0, CustomizedScalingMetricSpecification: {MetricDataQueries: [{Id: 'queue_size', ReturnData: false, MetricStat: AWS/SQS ApproximateNumberOfMessagesVisible for the queue}, {Id: 'running_capacity', ReturnData: false, MetricStat: AWS/AutoScaling GroupInServiceInstances for the group}, {Id: 'backlog_per_instance', Expression: 'queue_size / running_capacity', ReturnData: true}]}, CustomizedLoadMetricSpecification: {MetricDataQueries: [the queue-size query with ReturnData: true]}}]}) — this is accepted.
4. Repeat the same call under PolicyName='queue-backlog-typo' with the Expression changed to 'queue_size / instance_count' (no query defines the Id `instance_count`).
5. Capture the ClientError's HTTP status, Error.Code and Error.Message and compare against the AWS wording above.
6. Call DescribePolicies(AutoScalingGroupName=<group>, PolicyNames=['queue-backlog-typo']) to confirm the refused policy was not stored, and DescribePolicies for 'queue-backlog' to confirm the accepted policy is unchanged.
