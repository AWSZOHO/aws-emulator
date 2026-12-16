Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.cfn-s3-bucket-versioning-and-getatt-read-back-then-no-such-bucket-after-delete cloudformation__s3.deploy-bucket-domain-name-in-template-ignored-for-service-set-value cloudformation__s3.deploy-bucket-regional-domain-name-declared-in-template-is-overridden-by-s3 cloudformation__s3.deploy-bucket-dualstack-domain-name-declared-in-template-is-overridden-by-s3 cloudformation__s3.cdk-bootstrap-legacy-public-access-block-false-omits-the-block-and-tags-the-bucket cloudformation__s3.cdk-bootstrap-two-legacy-toolkit-stacks-in-one-environment-keep-separate-buckets-and-tags cloudformation__s3.cfn-s3-bucket-declared-website-url-is-overridden-by-the-service-value
Issue-Key: cloudformation__s3.cfn-s3-bucket-versioning-and-getatt-read-back-then-no-such-bucket-after-delete|run#16|AssertionError|assert host.split(".", 1)[0] == bucket and "/" not in host and ":" not in host, (
Issue-Key: cloudformation__s3.deploy-bucket-domain-name-in-template-ignored-for-service-set-value|run#16|AssertionError|assert (got or "").split(".")[:2] == [claimed, "s3"], (
Issue-Key: cloudformation__s3.deploy-bucket-regional-domain-name-declared-in-template-is-overridden-by-s3|run#18|AssertionError|assert parts[0] == claimed_bucket and ctx.region in parts, (
Issue-Key: cloudformation__s3.deploy-bucket-dualstack-domain-name-declared-in-template-is-overridden-by-s3|run#17|AssertionError|assert labels[0] == valued_bucket and "dualstack" in labels and ctx.region in labels, (
Issue-Key: cloudformation__s3.cdk-bootstrap-legacy-public-access-block-false-omits-the-block-and-tags-the-bucket|_assert_bucket_domain#7|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__s3.cdk-bootstrap-two-legacy-toolkit-stacks-in-one-environment-keep-separate-buckets-and-tags|_assert_bucket_domain#11|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__s3.cfn-s3-bucket-declared-website-url-is-overridden-by-the-service-value|run#9|AssertionError|assert parsed.scheme == "http", f"WebsiteURL scheme is {parsed.scheme!r}, expected 'http'"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2

# cloudformation: AWS::S3::Bucket host-name attributes resolve to '<endpoint-host>:<port>/<bucket>' and WebsiteURL to an https scheme, instead of S3's virtual-hosted host names and http website endpoint

> _Note: this issue was identified against the code base at commit `f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This issue carries 2 net-new root causes of the cloudformation__s3 group. None of the 7 failing checks listed below is marked ALREADY FILED or OWNED by an open issue in this replay, so neither cause is covered. Open issues that look related but do NOT carry any of these replay keys (they are filed for other service groups / other failures and therefore do not cover these checks): 20261216T081749Z-cloudformation-ecr-iam-lambda-logs-s3-ss-cloudformation-the-cdk-toolkit-stack-s-bucketdomainname-output.md, 20261216T081749Z-cloudformation-ec2-ecr-iam-lambda-logs-s-cloudformation-the-session-tagged-cdk-bootstrap-check-fails.md, 20261216T081731Z-cloudformation-ecr-iam-s3-ssm-sts-the-toolkit.md, 20261216T081731Z-cloudformation-ecr-iam-s3-sqs-ssm-sts-the.md, 20261216T081731Z-cloudformation-dynamodb-ecr-iam-s3-ssm-the-toolkit.md (all the same BucketDomainName defect but keyed to other groups), and 20261214T162018Z-cloudformation-s3-cloudformation-aws-s3-bucket-fn-getatt-websiteurl-cannot.md (the WebsiteURL checks that abort with CapabilityNotOffered before any value is compared — the check in Cause 2 here DOES get a value back and it is wrong).

Cause 1 of 2: every host-name attribute of AWS::S3::Bucket — DomainName, RegionalDomainName, DualStackDomainName, and the CDK toolkit stack's BucketDomainName output (which is Fn::GetAtt [StagingBucket, DomainName]) — resolves to the emulator's endpoint authority with the bucket appended as a PATH segment ('<host>:<port>/<bucket>') instead of a bucket-leading DNS host name. Failing checks: cloudformation__s3.cfn-s3-bucket-versioning-and-getatt-read-back-then-no-such-bucket-after-delete, cloudformation__s3.deploy-bucket-domain-name-in-template-ignored-for-service-set-value, cloudformation__s3.deploy-bucket-regional-domain-name-declared-in-template-is-overridden-by-s3, cloudformation__s3.deploy-bucket-dualstack-domain-name-declared-in-template-is-overridden-by-s3, cloudformation__s3.cdk-bootstrap-legacy-public-access-block-false-omits-the-block-and-tags-the-bucket, cloudformation__s3.cdk-bootstrap-two-legacy-toolkit-stacks-in-one-environment-keep-separate-buckets-and-tags.
AWS: recorded behavior only — these are CloudFormation resource attributes and have no Smithy member; the S3 model (Smithy: com.amazonaws.s3#GetBucketWebsite GET /{Bucket}?website, com.amazonaws.s3#GetBucketAcl GET /{Bucket}?acl, GetBucketLocation's LocationConstraint) models configuration only and no endpoint host. The recordings show each attribute resolving to a bare DNS host name — never a URL, never with a port, never with a '/' — whose FIRST label is the bucket name: DomainName = <bucket>.s3.amazonaws.com (labels start [<bucket>, 's3']), RegionalDomainName = <bucket>.s3.<region>.amazonaws.com (first label the bucket, the region present as its own label), DualStackDomainName = <bucket>.s3.dualstack.<region>.amazonaws.com (first label the bucket, carrying both the 'dualstack' and the region labels). The bucket name and region are values taken from the request and from the bucket's state; the LABEL STRUCTURE is the requirement. The same recordings show that a value written for these read-only properties in the template is ignored and the service-computed value is what GetAtt returns.
Emulator: GetAtt returns the emulator's own endpoint authority plus a path — 'GetAtt DomainName \'127.0.0.1:35793/sim2real-behav-cfn-s3bkt-1db04fc2f1a8\' is not a host name whose first label is the bucket', 'GetAtt RegionalDomainName \'127.0.0.1:40107/sim2real-xsvc-rdn-b-8290f3917f43\' should lead with the bucket and name \'us-west-2\'', 'GetAtt DualStackDomainName \'127.0.0.1:39975/sim2real-xsvc-dsn-b-d65d83611add\' should lead with the bucket and carry the dualstack and region labels', and for the CDK legacy toolkit stacks 'toolkit output BucketDomainName is \'127.0.0.1:36543/sim2real-cdkleg-effe36252cc5-stagingbucket-853876c5ab94\'. The value is path-style and carries a port, so it is not a host name at all; the host/port shown are per-run environment values and are not themselves the finding — the SHAPE is.
Why: every consumer of these outputs is wired to something that is not a host. A CloudFront custom origin, a Route 53 alias or CNAME target, an SDK endpoint override, a cross-stack Export, or `cdk deploy` reading the legacy toolkit's BucketDomainName all expect a DNS name they can resolve or sign against; given '<ip>:<port>/<bucket>' they build URLs with a doubled path or fail DNS outright, while the stack still reports CREATE_COMPLETE. Clients also cannot distinguish regional from dualstack endpoints, because all three attributes collapse to the same string.
Fix: the cloudformation crate's AWS::S3::Bucket resource handler and its Fn::GetAtt attribute resolution — DomainName / RegionalDomainName / DualStackDomainName must be computed from the bucket name and the bucket's region as virtual-hosted DNS names (bucket as the first label, no scheme, no port, no path), and a value declared for them in the template must be ignored in favour of that computed one.
Traces: cloudformation__s3.cfn-s3-bucket-versioning-and-getatt-read-back-then-no-such-bucket-after-delete; cloudformation__s3.deploy-bucket-domain-name-in-template-ignored-for-service-set-value; cloudformation__s3.deploy-bucket-regional-domain-name-declared-in-template-is-overridden-by-s3; cloudformation__s3.deploy-bucket-dualstack-domain-name-declared-in-template-is-overridden-by-s3; cloudformation__s3.cdk-bootstrap-legacy-public-access-block-false-omits-the-block-and-tags-the-bucket; cloudformation__s3.cdk-bootstrap-two-legacy-toolkit-stacks-in-one-environment-keep-separate-buckets-and-tags.

Cause 2 of 2: Fn::GetAtt [Bucket, WebsiteURL] on a bucket that declares a WebsiteConfiguration resolves to an https URL. Failing check: cloudformation__s3.cfn-s3-bucket-declared-website-url-is-overridden-by-the-service-value.
AWS: recorded behavior only (the S3 website ADDRESS is not modeled; Smithy covers only com.amazonaws.s3#PutBucketWebsite / GetBucketWebsite, GET|PUT /{Bucket}?website, output RedirectAllRequestsTo / IndexDocument / ErrorDocument / RoutingRules under xmlName WebsiteConfiguration). S3 static-website endpoints are HTTP-only: the recordings show WebsiteURL resolving to a URL whose scheme is exactly 'http' and whose host is the bucket's region-specific website endpoint in one of the two documented shapes, http://<bucket>.s3-website-<region>.amazonaws.com or http://<bucket>.s3-website.<region>.amazonaws.com; a WebsiteURL value written into the template is ignored and this service value is returned. The scheme and the host shape are the requirement; the bucket name and region are values from the request and the bucket's state.
Emulator: the stack reaches CREATE_COMPLETE and an output IS produced, but its scheme is 'https' — 'AssertionError: WebsiteURL scheme is \'https\', expected \'http\'' — i.e. the attribute is synthesised from the emulator's own (TLS) endpoint rather than from the bucket's website endpoint template.
Why: a client that feeds WebsiteURL to a CloudFront origin, a redirect, or a browser is pointed at a scheme S3's website endpoint never serves; a TLS handshake against a website endpoint is exactly what AWS refuses, so code that worked against the emulator breaks on AWS and vice versa. It also silently hides that the declared template value must be overridden.
Fix: the cloudformation crate's AWS::S3::Bucket attribute resolution for WebsiteURL (and, underneath it, the s3 crate's website endpoint naming) must yield the http-scheme, region-specific website host for the bucket, not the emulator's https REST endpoint.
Traces: cloudformation__s3.cfn-s3-bucket-declared-website-url-is-overridden-by-the-service-value.

## Evidence
Cause 1 — replay details (verdict [mismatch]); the IPs, ports and generated bucket names are per-run values, the shape is the finding:

  cloudformation__s3.cfn-s3-bucket-versioning-and-getatt-read-back-then-no-such-bucket-after-delete
    check_..._cfn_s3_bucket_versioning_and_getatt_read_back_then_no_such_bucket_after_delete.py, line 104, in run
      assert host.split(".", 1)[0] == bucket and "/" not in host and ":" not in host
    AssertionError: GetAtt DomainName '127.0.0.1:35793/sim2real-behav-cfn-s3bkt-1db04fc2f1a8' is not a host name whose first label is the bucket 'sim2real-behav-cfn-s3bkt-1db04fc2f1a8'

  cloudformation__s3.deploy-bucket-domain-name-in-template-ignored-for-service-set-value
    line 80, in run: assert (got or "").split(".")[:2] == [claimed, "s3"]
    AssertionError: GetAtt DomainName was '127.0.0.1:36131/sim2real-xsvc-dn-a-3e8439764ee8'; expected its labels to start with the bucket and 's3'

  cloudformation__s3.deploy-bucket-regional-domain-name-declared-in-template-is-overridden-by-s3
    line 98, in run: assert parts[0] == claimed_bucket and ctx.region in parts
    AssertionError: GetAtt RegionalDomainName '127.0.0.1:40107/sim2real-xsvc-rdn-b-8290f3917f43' should lead with 'sim2real-xsvc-rdn-b-8290f3917f43' and name 'us-west-2'

  cloudformation__s3.deploy-bucket-dualstack-domain-name-declared-in-template-is-overridden-by-s3
    line 95, in run: assert labels[0] == valued_bucket and "dualstack" in labels and ctx.region in labels
    AssertionError: GetAtt DualStackDomainName '127.0.0.1:39975/sim2real-xsvc-dsn-b-d65d83611add' should lead with 'sim2real-xsvc-dsn-b-d65d83611add' and carry the dualstack and 'us-west-2' labels

  cloudformation__s3.cdk-bootstrap-legacy-public-access-block-false-omits-the-block-and-tags-the-bucket
    _assert_bucket_domain, line 331: assert domain.startswith(labels)
    AssertionError: toolkit output BucketDomainName is '127.0.0.1:36543/sim2real-cdkleg-effe36252cc5-stagingbucket-853876c5ab94', expected the host sim2real-cdkleg-effe36252cc5-stagingbucket-853876c5ab94.s3.us-west-2.<domain>

  cloudformation__s3.cdk-bootstrap-two-legacy-toolkit-stacks-in-one-environment-keep-separate-buckets-and-tags
    _assert_bucket_domain, line 349: assert domain.startswith(labels)
    AssertionError: toolkit output BucketDomainName is '127.0.0.1:38363/sim2real-cdkleg-9d413cd0bfb9-1-stagingbucket-efed5c497f29', expected the host sim2real-cdkleg-9d413cd0bfb9-1-stagingbucket-efed5c497f29.s3.us-west-2.<domain>

Expected (Cause 1): a bare DNS host name whose first label is the bucket name, no scheme, no ':' and no '/': DomainName -> <bucket>.s3.amazonaws.com; RegionalDomainName -> <bucket>.s3.<region>.amazonaws.com; DualStackDomainName -> <bucket>.s3.dualstack.<region>.amazonaws.com; the CDK legacy toolkit's BucketDomainName output -> <staging-bucket>.s3.<region>.<domain>.
Actual (Cause 1): '<endpoint-host>:<port>/<bucket>' for all of them — an authority-plus-path URL base, identical whichever of the three attributes is asked for.

Cause 2 — replay detail (verdict [mismatch]):

  cloudformation__s3.cfn-s3-bucket-declared-website-url-is-overridden-by-the-service-value
    check_..._cfn_s3_bucket_declared_website_url_is_overridden_by_the_service_value.py, line 89, in run
      assert parsed.scheme == "http", f"WebsiteURL scheme is {parsed.scheme!r}, expected 'http'"
    AssertionError: WebsiteURL scheme is 'https', expected 'http'

Expected (Cause 2): with the template declaring the read-only WebsiteURL as 'http://site.example.com/' and a WebsiteConfiguration of IndexDocument 'front.html' / ErrorDocument 'missing.html', the stack reaches CREATE_COMPLETE and the output is the SERVICE value: an http-scheme URL on the bucket's region-specific website host (http://<bucket>.s3-website-<region>.amazonaws.com or http://<bucket>.s3-website.<region>.amazonaws.com), not the declared one.
Actual (Cause 2): an output whose scheme is 'https' — the emulator's REST endpoint scheme, not S3's HTTP-only website endpoint.

## Steps to Reproduce
Cause 1:
1. CreateStack with {"Resources": {"B": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>}}}, "Outputs": {"D": {"Value": {"Fn::GetAtt": ["B", "DomainName"]}}}}. Wait for CREATE_COMPLETE and read the output. Expected: <name>.s3.amazonaws.com — first label the bucket, no port, no '/'. Observed: '127.0.0.1:<port>/<name>'.
2. Repeat with the attribute "RegionalDomainName" (expect <name>.s3.<region>.amazonaws.com, the region as its own label) and with "DualStackDomainName" (expect <name>.s3.dualstack.<region>.amazonaws.com, both 'dualstack' and the region as labels). Observed: the same '<host>:<port>/<name>' string for both.
3. Repeat steps 1-2 with the same attribute ALSO written as a property in the template (e.g. "RegionalDomainName": "site.example.invalid", "DualStackDomainName": "dual.example.invalid"). Expected: the declared value is ignored and the computed host is returned. Observed: the path-style endpoint string again, so the override cannot even be observed.
4. Run `cdk bootstrap` in legacy (v1) mode and read the toolkit stack's BucketDomainName output — it is Fn::GetAtt [StagingBucket, DomainName]. Expected: <staging-bucket>.s3.<region>.<domain>. Observed: '127.0.0.1:<port>/<staging-bucket>'.

Cause 2:
5. CreateStack with {"Resources": {"B": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>, "WebsiteConfiguration": {"IndexDocument": "front.html", "ErrorDocument": "missing.html"}, "WebsiteURL": "http://site.example.com/"}}}, "Outputs": {"U": {"Value": {"Fn::GetAtt": ["B", "WebsiteURL"]}}}}.
6. Wait for CREATE_COMPLETE and parse the U output. Expected: scheme 'http' and host <name>.s3-website-<region>.amazonaws.com (or the dot form <name>.s3-website.<region>.amazonaws.com) — the declared value overridden by the service value. Observed: scheme 'https'.
