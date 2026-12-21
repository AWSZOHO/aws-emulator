Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__lambda.oac-lambda-url-origin-post-without-payload-hash-rejected
Issue-Key: cloudfront__lambda.oac-lambda-url-origin-post-without-payload-hash-rejected|run#28|AssertionError|assert re.fullmatch(r"d[a-z0-9]+", edge_label), (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 476276e4cd69eaa705dda842d17a12c7792e2ab1

# cloudfront__lambda: CreateDistribution publishes Distribution.DomainName as the emulator's bare '127.0.0.1:<port>' authority, so it has no d-label CloudFront host

> _Note: this issue was identified against the code base at commit `476276e4cd69eaa705dda842d17a12c7792e2ab1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: the DomainName a created distribution publishes is not a CloudFront domain name at all — it is the emulator's serving authority, host plus port, with no distribution-identifying label.
AWS: Smithy (com.amazonaws.cloudfront#Cloudfront2020_05_31) documents Distribution$DomainName as "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net." The first label is the per-distribution `d`-led label (lowercase letters and digits after the leading `d`), and the value is a DNS host name with no port. CreateDistribution, CreateDistributionWithTags and GetDistribution all publish that same member, and it is the name a viewer resolves to reach the edge.
Emulator: CreateDistribution answered a Distribution whose DomainName is '127.0.0.1:37857' — an IP:port authority. Splitting it on '.' yields a first label of '127', so it carries no d-label and no per-distribution identity; the check's `re.fullmatch(r"d[a-z0-9]+", DomainName.split(".", 1)[0])` fails with "distribution domain name '127.0.0.1:37857' does not lead with its d-label". (The host and port are per-environment values and are not the defect; the absence of a d-led per-distribution host label is.)
Why: a client that does what the contract says — parse the distribution's identity out of the domain name, point a CNAME/alias record or a Host header at it, or derive the edge host for signing or for SNI — gets a value that is not a DNS name and names no distribution. Everything keyed on the published edge host is then impossible, so the OAC payload-hash scenario stops at creation and never reaches the edge. The emulator's own published-URL contract allows a per-resource listener host, so a d-led per-distribution label served on its own interface satisfies both AWS's form and reachability.
Why also, for the fixer: open issues 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md and 20261214T004411Z-cloudfront-malformed-resource-id-paths-answer-invalidaction-with.md (CopyDistribution publishing a host:port DomainName) describe neighbouring symptoms, and 20261125T173623Z-cloudformation-cloudfront-s3-a-cloudformation-provisioned-distribution-publishes.md describes the opposite failure mode (a d-label host that is announced but not served). None carries this check's replay key, and the requirement is both at once: a d-led per-distribution host label that the emulator also answers on.
Fix: the distribution domain-name construction in the CloudFront create/read handlers and the distribution state that stores it, plus the edge listener/Host admission that must accept the name it publishes.
Traces: cloudfront__lambda.oac-lambda-url-origin-post-without-payload-hash-rejected.

## Evidence
Expected (AWS): Distribution$DomainName is the distribution's CloudFront domain name — a DNS host whose first label is the per-distribution d-led label (e.g. d111111abcdef8.cloudfront.net), with no port.

Actual (emulator): CreateDistribution returned DomainName '127.0.0.1:37857'.
  check_cloudfront__lambda_oac_lambda_url_origin_post_without_payload_hash_rejected.py, line 233:
    edge_label = dist["DomainName"].split(".", 1)[0]
    assert re.fullmatch(r"d[a-z0-9]+", edge_label)
    AssertionError: distribution domain name '127.0.0.1:37857' does not lead with its d-label

The IP and port are per-run/per-environment values; the divergence is that the published value is a bare serving authority with a port instead of a d-led per-distribution DNS host name.

## Steps to Reproduce
1. Create a Lambda function with a function URL and an OriginAccessControl of OriginAccessControlOriginType='lambda', SigningBehavior='always', SigningProtocol='sigv4'.
2. CreateDistributionWithTags with one custom origin whose DomainName is the function URL's host and OriginAccessControlId set to that OAC.
3. Read Distribution.DomainName from the response (GetDistribution returns the same value) and split off its first label: it must match d[a-z0-9]+ and the value must be a DNS host with no port.
4. Observe '127.0.0.1:<port>' — no d-label, no per-distribution identity, and a port in the name.
