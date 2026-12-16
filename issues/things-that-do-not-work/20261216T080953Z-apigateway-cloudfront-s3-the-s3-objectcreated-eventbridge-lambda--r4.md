Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative|run#13|Timeout|time.sleep(5)
Issue-Key: apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative|run#14|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# apigateway__cloudfront__s3: the S3 ObjectCreated -> EventBridge -> Lambda -> CreateInvalidation pipeline still never delivers, so both negative-delivery differentials reach no verdict

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
This issue carries 1 net-new root cause in the apigateway__cloudfront__s3 behavioral service, grounded in 2 failing checks. Neither failing check was marked ALREADY FILED or OWNED by the replay report. Adjacent open issue that lists these check ids but whose recorded replay keys no longer match them (so the report did not treat them as owned): 20261101T214154Z-apigateway-cloudfront-s3-three-more-edge-eventing-root.md — named here only so a fixer can see the family; the sibling edge-plane causes of that issue are separate. Other adjacent families that do NOT cover these checks: 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md, 20261024T182555Z-cloudfront-events-a-matched-eventbridge-rule-never-produces.md.

=== Cause 1 of 1: an S3 Object Created event never reaches an EventBridge rule's Lambda target, so no CloudFront invalidation is ever created ===
AWS: a bucket carrying NotificationConfiguration.EventBridgeConfiguration publishes an "Object Created" event to the default event bus — envelope source "aws.s3", detail-type "Object Created", resources = ["arn:aws:s3:::<bucket>"], detail.object.key = the written key (fixed text: the source and detail-type strings and the resources ARN form; variable: the bucket name and the object key taken from the request). An ENABLED rule whose EventPattern matches that envelope, with a Lambda target for which lambda:AddPermission has granted lambda:InvokeFunction to Principal events.amazonaws.com scoped to the rule ARN, invokes the function. The function's CreateInvalidation then succeeds (Smithy: CreateInvalidation, POST /2020-05-31/distribution/{DistributionId}/invalidation, success code 201, output Invalidation on the HTTP payload plus a Location header; modelled errors AccessDenied 403, BatchTooLarge 413, InconsistentQuantities 400, InvalidArgument 400, MissingBody 400, NoSuchDistribution 404, TooManyInvalidationsInProgress 400), after which ListInvalidations (GET /2020-05-31/distribution/{DistributionId}/invalidation, 200, paginated on InvalidationList.Items) returns an entry whose InvalidationBatch.Paths.Items contains "/<key>" and whose Status is "InProgress" or "Completed". When the invoke grant is absent, or when the rule's pattern names a different bucket ARN in resources, NO invalidation appears — that asymmetry is the whole contract these two checks exercise.
Emulator: the delivery leg is inert in every configuration. In both checks the bounded negative window (60 s, during which no invalidation must appear) is satisfied only vacuously, because nothing is ever delivered for any object written to the bucket; the run is then consumed by the harness budget before the positive control — grant the events.amazonaws.com invoke permission on the same rule/function, or PutRule the pattern back to arn:aws:s3:::<bucket>, then PutObject a new key — can observe the invalidation it must now see. Both checks end with "Error: Check timed out after 60.0s" having never seen ListInvalidations return a single entry. No invalidation is ever created, so no CreateInvalidation 201 and no InvalidationList entry is ever produced by the pipeline.
Why: a client that wires CloudFront cache invalidation off S3 uploads — the canonical S3+EventBridge+Lambda+CloudFront topology — gets no invalidation at all, and stale objects keep being served from the edge. Worse, because the pipeline is always inert, a deliberately broken wiring (Lambda target with no events.amazonaws.com invoke grant; rule pattern scoped to the wrong bucket ARN) is indistinguishable from a correct one, so the emulator silently validates misconfigured infrastructure: the permission boundary and the pattern-ARN scoping that AWS enforces cannot be observed either way.
Fix: the EventBridge rule-target delivery path for Lambda targets (including its evaluation of the target function's resource-based policy for Principal events.amazonaws.com / SourceArn, and its matching of the rule EventPattern's `resources` member against the event envelope), together with S3's EventBridge "Object Created" notification emission, so that the invoked function's CreateInvalidation lands in the distribution's invalidation state and is returned by ListInvalidations.
Traces: apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative, apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative

## Evidence
Suite: simparity-behavioral-aws-v1 — service apigateway__cloudfront__s3 57/61 passed (93%), 4 failed; 2 of those are owned by an open issue, these 2 are not.

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-missing-rule-target-permission-negative
  Expected: with no lambda:InvokeFunction grant for Principal events.amazonaws.com, PutObject of "no-permission/object.txt" yields NO invalidation; then after lam.add_permission(StatementId="AllowEventBridgeInvoke", Action="lambda:InvokeFunction", Principal="events.amazonaws.com", SourceArn=<rule arn>), PutObject of "with-permission/object.txt" yields an invalidation whose InvalidationBatch.Paths.Items contains "/with-permission/object.txt" within 120 s.
  Actual: ListInvalidations never returns any entry for any key; the positive control is never reached — "Error: Check timed out after 60.0s".

[mismatch] apigateway__cloudfront__s3.s3-eventbridge-wrong-bucket-arn-pattern-negative
  Expected: a rule whose pattern sets resources=["arn:aws:s3:::<decoy-bucket>"] matches nothing for the real bucket (no invalidation for "wrong-arn/object.txt"); then PutRule with resources=["arn:aws:s3:::<real-bucket>"], State=ENABLED makes the next PutObject produce an invalidation for that key.
  Actual: no invalidation ever appears, for the mismatched pattern or the corrected one; the corrected-pattern leg is never reached — "Error: Check timed out after 60.0s".

In both cases the negative half of the differential 'passes' only because the pipeline never delivers anything at all, which is why the failure surfaces as an unreached positive control rather than a wrong response body.

## Steps to Reproduce
1. Create an S3 bucket and PutBucketNotificationConfiguration with {"EventBridgeConfiguration": {}}.
2. CreateDistribution (origin domain may be a name string) and wait for GetDistribution Status == "Deployed".
3. Create an IAM role trusted by lambda.amazonaws.com allowing cloudfront:CreateInvalidation, and create a Lambda function that calls CreateInvalidation on that distribution for detail.object.key of the event it receives.
4. PutRule Name=<rule> EventPattern={"source":["aws.s3"],"detail-type":["Object Created"],"resources":["arn:aws:s3:::<bucket>"]} State=ENABLED; PutTargets with the function ARN.
5. Negative A: do NOT call lambda AddPermission for Principal events.amazonaws.com. PutObject a key and poll ListInvalidations for ~60 s — expect no entry. Then AddPermission (Action lambda:InvokeFunction, Principal events.amazonaws.com, SourceArn=<rule arn>), PutObject a second key and poll ListInvalidations — AWS returns an entry whose InvalidationBatch.Paths.Items contains "/<second key>"; the emulator returns none.
6. Negative B: with the invoke grant in place from the start, PutRule the pattern's resources to a DIFFERENT (decoy) bucket ARN. PutObject a key and poll for ~60 s — expect no entry. Then PutRule the pattern back to arn:aws:s3:::<bucket>, PutObject a new key and poll ListInvalidations — AWS returns an entry for "/<new key>"; the emulator returns none.
