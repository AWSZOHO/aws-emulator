Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.deploy-bucket-redirect-all-requests-protocol-ftp-rejected
Issue-Key: cloudformation__s3.deploy-bucket-redirect-all-requests-protocol-ftp-rejected|run#21|CapabilityNotOffered|url = ctx.s3_website_urls([outputs["Site"]], bucket)[0].rstrip("/") + "/any/page.html"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# cloudformation: an AWS::S3::Bucket deployed with RedirectAllRequestsTo cannot be exercised because no S3 website endpoint is served

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the emulator serves no S3 static-website endpoint, so a CloudFormation-deployed bucket whose `WebsiteConfiguration.RedirectAllRequestsTo` is set cannot be reached to observe (or refuse) the redirect.
AWS: recorded behavior only — a bucket created with `WebsiteConfiguration` is reachable at its region's website endpoint (`<bucket>.s3-website-<region>.amazonaws.com` / `<bucket>.s3-website.<region>.amazonaws.com`), and a `RedirectAllRequestsTo` whose `Protocol` is outside `http`/`https` (here `ftp`) is refused by the stack, while the valid control redirects every path with an HTTP 3xx to the named host. Smithy: PutBucketWebsite's `RedirectAllRequestsTo.Protocol` targets the `Protocol` enum whose only members are `http` and `https`, so `ftp` is off-enum.
Emulator: the run names no website endpoint at all — the harness raises `CapabilityNotOffered: the emulator offers no S3 website endpoint`, so neither the refusal nor the control redirect can be observed. This is the CloudFormation-side manifestation; the open issue 20261126T115748Z-s3-the-static-website-data-plane-is-unreachable.md carries the s3-service checks, and this check is listed under `cloudformation__s3`, which that issue does not cover.
Why: any template that deploys a redirect-only or index-document bucket produces a resource no client can fetch from, and the protocol-enum refusal boundary is untestable.
Fix: the S3 website data plane (a website endpoint host/listener that the emulator advertises and serves), plus the AWS::S3::Bucket handler's validation of `RedirectAllRequestsTo.Protocol` against the two-value enum.
Traces: cloudformation__s3.deploy-bucket-redirect-all-requests-protocol-ftp-rejected.

## Evidence
`simparity.behavioral.context.CapabilityNotOffered: the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL)` raised from `ctx.s3_website_urls([outputs['Site']], bucket)` — the check never reached the redirect assertion. Expected: a website URL that answers a 3xx to the configured target for `/any/page.html`, and a stack refusal for `Protocol: ftp`.

## Steps to Reproduce
1. CreateStack with an AWS::S3::Bucket whose WebsiteConfiguration is `{RedirectAllRequestsTo: {HostName: <host>, Protocol: ftp}}` — expect the stack to refuse it.
2. CreateStack the control with `Protocol: https` and read the bucket's website URL output.
3. GET `<website url>/any/page.html` — there is no website endpoint to issue the request against.
