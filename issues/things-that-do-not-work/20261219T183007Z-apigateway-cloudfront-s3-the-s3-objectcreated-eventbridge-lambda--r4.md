Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative|run#13|Timeout|time.sleep(5)
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative|run#14|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 104391d5c4c18484ce57c8e8f6e760a6748d9595

# apigateway__cloudfront__s3: the S3 ObjectCreated → EventBridge → Lambda → CreateInvalidation pipeline still never delivers, so both negative-delivery checks are cut off at the 60 s cap with no verdict

> _Note: this issue was identified against the code base at commit `104391d5c4c18484ce57c8e8f6e760a6748d9595`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
This issue carries 1 net-new root cause in the apigateway__cloudfront__s3 behavioral service. Neither failing check below was marked ALREADY FILED or OWNED by the replay report. The adjacent open issue 20261101T214154Z-apigateway-cloudfront-s3-three-more-edge-eventing-root.md names these two check ids in its trace list, but its replay keys pin the timeout to different frames (`run#18|Timeout|lam.add_permission(` and `run#21|Timeout|result = _wait_for_effect(`) and the report did not treat it as owning them — it is named here only so a fixer can see the family; the two checks now die earlier, inside the bounded negative window, i.e. before the positive control is even attempted. Other named-but-not-covering neighbours in the same family: 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, 20261024T043741Z-apigateway-cloudfront-s3-five-more-cloudfront-api-gateway.md.

=== Cause 1 of 1: an S3 ObjectCreated event never reaches an EventBridge rule's Lambda target, so no CloudFront invalidation is ever produced for an uploaded key ===
AWS: recorded behavior only for the delivery leg (S3's EventBridge notification emission and EventBridge rule-target invocation are not described by any single Smithy operation). Real AWS: a bucket whose NotificationConfiguration carries EventBridgeConfiguration emits, on every PutObject, an event with source "aws.s3", detail-type "Object Created", envelope resources = ["arn:aws:s3:::<bucket>"] and detail.object.key = the written key (those strings are fixed text; bucket and key are values taken from the request). An ENABLED rule whose EventPattern matches, with a Lambda target that holds a lambda:AddPermission grant for Principal events.amazonaws.com scoped to the rule ARN, has that function invoked; the function's CreateInvalidation call (Smithy: CreateInvalidation, POST /2020-05-31/distribution/{DistributionId}/invalidation, HTTP 201, output Invalidation; modeled errors AccessDenied 403, BatchTooLarge 413, InconsistentQuantities 400, InvalidArgument 400, MissingBody 400, NoSuchDistribution 404, TooManyInvalidationsInProgress 400) then makes ListInvalidations (Smithy: GET /2020-05-31/distribution/{DistributionId}/invalidation, 200, InvalidationList) return an entry whose InvalidationBatch.Paths.Items contains "/<key>" and whose Status is "InProgress" or "Completed". Withholding the events.amazonaws.com invoke grant, or scoping the rule pattern's `resources` to a different bucket ARN, must suppress exactly that effect — and restoring either one must make it reappear.
Emulator: the pipeline is inert. In both checks the bounded negative window (poll ListInvalidations every 5 s for 60 s, expecting nothing) is satisfied only because nothing is ever delivered for any key, and the run is then killed at the suite's 60 s per-check cap ("Error: Check timed out after 60.0s") before the positive control runs. No invalidation is ever listed for any object written to a bucket with EventBridgeConfiguration enabled, whether the target is correctly permissioned or not, so the leg that must produce the effect never produces it.
Why: a client that wires CloudFront cache invalidation off S3 uploads — the standard pattern — gets no invalidation at all against the emulator. Worse, a deliberately broken wiring (Lambda target missing the events.amazonaws.com invoke permission, or a rule pattern scoped to the wrong bucket ARN) is indistinguishable from a correct one, so the emulator silently validates misconfigured infrastructure that would never work on AWS.
Fix: S3's EventBridge notification emission for Object Created, plus the EventBridge rule-target delivery path for Lambda targets and its evaluation of the target function's resource-based policy, so that the invoked function's CreateInvalidation lands in the distribution's invalidation state and ListInvalidations reports it.
Traces: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative, apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative

## Evidence
Suite: simparity-behavioral-aws-v1, service apigateway__cloudfront__s3 — 57/61 passed (93%), 4 failed; 2 of those are owned by 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, these 2 are not marked ALREADY FILED or OWNED.

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative
  Expected: during the 60 s negative window no invalidation for "/no-permission/object.txt" (target lacks the events.amazonaws.com grant); then, after AddPermission(StatementId=AllowEventBridgeInvoke, Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>), a PutObject of "with-permission/object.txt" yields an invalidation whose InvalidationBatch.Paths.Items contains "/with-permission/object.txt".
  Actual: "Error: Check timed out after 60.0s" — no invalidation observed for any key; the positive control is never reached.

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
  Expected: during the 60 s negative window no invalidation for "/wrong-arn/object.txt" (rule pattern resources scoped to a decoy bucket ARN); then, after PutRule corrects resources to ["arn:aws:s3:::<bucket>"], a PutObject of "correct-arn/object.txt" yields an invalidation whose Status is "InProgress" or "Completed" and whose Paths.Items contains "/correct-arn/object.txt".
  Actual: "Error: Check timed out after 60.0s" — no invalidation observed for any key; the corrected-pattern positive control is never reached.

In both runs the negative assertion can only be reached by an always-inert pipeline, so the emulator produces no evidence that either the invoke-permission boundary or the pattern's bucket-ARN scoping is enforced.

## Steps to Reproduce
1. Create a bucket and PutBucketNotificationConfiguration with NotificationConfiguration={"EventBridgeConfiguration": {}}.
2. CreateDistribution with a single S3OriginConfig origin named after that bucket.
3. Create an IAM role trusted by lambda.amazonaws.com that allows cloudfront:CreateInvalidation on the distribution ARN; CreateFunction (python3.12) whose handler calls CreateInvalidation for detail.object.key with Paths.Items = ["/" + key]; wait for State == Active.
4. PutRule with EventPattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":["<bucket>"]}}} State=ENABLED, then PutTargets with the function ARN.
5. Negative leg A: do NOT AddPermission for Principal events.amazonaws.com; PutObject a key and poll ListInvalidations — no invalidation must appear. Then AddPermission (Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>), PutObject a second key, and poll ListInvalidations — an entry whose Paths.Items contains "/<key2>" must appear. On the emulator nothing appears in either leg.
6. Negative leg B: repeat with the rule's EventPattern resources scoped to a decoy bucket ARN (no invalidation expected), then PutRule with resources=["arn:aws:s3:::<bucket>"] and PutObject a new key — an invalidation with Status InProgress/Completed must appear. On the emulator nothing appears.
