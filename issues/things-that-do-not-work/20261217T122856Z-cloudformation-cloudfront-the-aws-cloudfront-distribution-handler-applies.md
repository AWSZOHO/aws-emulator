Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront.deploy-distribution-forwarded-values-without-ttls-reads-schema-default-ttls cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected
Issue-Key: cloudformation__cloudfront.deploy-distribution-forwarded-values-without-ttls-reads-schema-default-ttls|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected|run#21|AssertionError|assert parsed is not None, f"not a CloudFront refusal: {text!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# cloudformation__cloudfront: the AWS::CloudFront::Distribution handler applies no schema TTL defaults (a ForwardedValues-only behaviour rolls the stack back) and its CREATE_FAILED reason is not CloudFormation's wrapped service error

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two causes in the AWS::CloudFront::Distribution resource handler, both visible on CloudFormation deploys of a plain distribution.

Cause 1 of 2: the resource schema's TTL defaults are never applied, so a legal template fails and the wrong parameter is named in the refusal.
AWS: per the AWS::CloudFront::Distribution DefaultCacheBehavior schema, MinTTL, DefaultTTL and MaxTTL have defaults 0, 86400 and 31536000; CloudFormation fills them before calling CloudFront. Consequently (a) a template whose DefaultCacheBehavior sets only TargetOriginId, ViewerProtocolPolicy and ForwardedValues {QueryString: true} reaches CREATE_COMPLETE, and GetDistributionConfig reads MinTTL 0, DefaultTTL 86400, MaxTTL 31536000 back; and (b) a behaviour with NEITHER ForwardedValues NOR a cache policy is refused by CloudFront naming the input that is genuinely missing — "The parameter ForwardedValues is required." — because the TTLs were already supplied.
Emulator: (a) the TTL-less template ends ROLLBACK_COMPLETE — the Cdn resource goes CREATE_FAILED then DELETE_COMPLETE; (b) the no-ForwardedValues template is refused with "The parameter MinTTL is required.", i.e. the handler forwards the template's cache behaviour verbatim and CloudFront stops at the first unset TTL.
Why: every CDK/CloudFormation template that relies on the documented TTL defaults (the overwhelming majority of hand-written distributions) cannot deploy at all, and when a template IS wrong the stack event names a property the user did not have to supply, sending them to fix the wrong thing.
Fix: the AWS::CloudFront::Distribution resource handler's property mapping (its create path) — apply the schema defaults for MinTTL/DefaultTTL/MaxTTL before invoking CloudFront CreateDistribution.
Traces: cloudformation__cloudfront.deploy-distribution-forwarded-values-without-ttls-reads-schema-default-ttls, cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected

Cause 2 of 2: a CREATE_FAILED ResourceStatusReason is not wrapped in CloudFormation's service-error form.
AWS: when a resource handler's downstream API call is refused, the stack event's ResourceStatusReason reads "Invalid request provided: <ResourceType>: <service message> (Service: <Service>, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)" — for this resource "Invalid request provided: AWS::CloudFront::Distribution: <message> (Service: CloudFront, Status Code: 400, ...)" — and the handler error code is InvalidRequest. The fixed text is the "Invalid request provided: " prefix, the resource type and the parenthesised Service/Status Code/Request ID/SDK Attempt Count tail; the service message, status and ids are the variable parts.
Emulator: the reason is the bare service message plus the parenthesised tail — "<message> (Service: CloudFront, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" — with no "Invalid request provided: AWS::CloudFront::Distribution: " prefix, so the reason does not identify the resource type or the handler error class.
Why: tooling and operators that parse stack events to attribute a failure to a resource type and error class (and every assertion written against AWS's reason text) cannot classify the failure.
Fix: the CloudFormation resource-handler error mapping — wrap a downstream service refusal into the "Invalid request provided: <ResourceType>: ..." reason with handler code InvalidRequest.
Traces: cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected

## Evidence
Cause 1: check deploy-distribution-forwarded-values-without-ttls-reads-schema-default-ttls reports "stack ended 'ROLLBACK_COMPLETE': [('OriginBucket','CREATE_COMPLETE'), ('Cdn','CREATE_FAILED'), ('Cdn','DELETE_COMPLETE'), ('<stack>','ROLLBACK_COMPLETE')]" for a template whose DefaultCacheBehavior is {TargetOriginId, ViewerProtocolPolicy: https-only, ForwardedValues: {QueryString: true}}; AWS reaches CREATE_COMPLETE and GetDistributionConfig reads {MinTTL: 0, DefaultTTL: 86400, MaxTTL: 31536000}. Check deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected reports the refusal message "The parameter MinTTL is required." where AWS says "The parameter ForwardedValues is required.".
Cause 2: the same check's assertion "not a CloudFront refusal: 'The parameter MinTTL is required. (Service: CloudFront, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)'" — the reason does not match AWS's required form '^Invalid request provided: <type>: <message> (Service: <service>, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)$' with type AWS::CloudFront::Distribution and handler code InvalidRequest.

## Steps to Reproduce
1. CreateStack with a template containing an S3 bucket and an AWS::CloudFront::Distribution whose DistributionConfig.DefaultCacheBehavior sets only TargetOriginId, ViewerProtocolPolicy and ForwardedValues {QueryString: true} (no MinTTL/DefaultTTL/MaxTTL, Enabled false). Expect CREATE_COMPLETE and GetDistributionConfig TTLs 0/86400/31536000; observe ROLLBACK_COMPLETE.
2. CreateStack with the same distribution but a DefaultCacheBehavior carrying neither ForwardedValues nor CachePolicyId. Inspect the Cdn/Edge resource's CREATE_FAILED ResourceStatusReason: expect "Invalid request provided: AWS::CloudFront::Distribution: The parameter ForwardedValues is required. (Service: CloudFront, Status Code: 400, ...)"; observe the unwrapped "The parameter MinTTL is required. (Service: CloudFront, ...)".
