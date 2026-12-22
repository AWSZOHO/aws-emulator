Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__s3.s3-origin-object-served-through-a-distribution-keeps-the-server-amazons3-header cloudfront__s3.s3-origin-missing-key-through-an-oac-distribution-rejected-403-with-server-amazons3
Issue-Key: cloudfront__s3.s3-origin-object-served-through-a-distribution-keeps-the-server-amazons3-header|run#6|AssertionError|assert got.headers.get("Server") == "AmazonS3", (
Issue-Key: cloudfront__s3.s3-origin-missing-key-through-an-oac-distribution-rejected-403-with-server-amazons3|run#11|AssertionError|assert got.headers.get("Server") == "AmazonS3", (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# cloudfront: answers served from an S3 origin lose the origin's Server: AmazonS3 header

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistribution

## Description
Cause 1 of 1: a viewer response that CloudFront proxied from an S3 origin carries no `Server` header at all.
AWS: recorded behavior only — CloudFront forwards the origin's `Server` response header to the viewer, so a 200 served from an S3 origin and a 403 from a missing key behind an OAC-protected S3 origin both reach the viewer with `Server: AmazonS3`. The header's value is the fixed string `AmazonS3`; nothing in it is per-run.
Emulator: the viewer response has no `Server` header (`Server None`) on both the 200 and the 403 path, for an OAC-protected and a plain S3 origin alike.
Why: clients and log pipelines that identify the origin type from `Server` (cache tooling, CDN diagnostics, and the documented way to tell an S3-origin answer from a CloudFront-generated one) cannot distinguish an origin answer from an edge-generated one.
Fix: the CloudFront edge's origin-response header pass-through (the set of origin headers copied onto the viewer response), and/or the S3 data plane's response serializer that should emit `Server: AmazonS3` in the first place — the sibling cause is filed separately under the `s3` service for the direct GetObject/HeadObject path.
Traces: the two checks below. The open issue 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md concerns the standard-log fields of an OAC origin and does not carry these replay keys.

## Evidence
cloudfront__s3.s3-origin-object-served-through-a-distribution-keeps-the-server-amazons3-header — `AssertionError: the S3-origin answer reached the viewer with Server None, expected the origin's 'AmazonS3'`.
cloudfront__s3.s3-origin-missing-key-through-an-oac-distribution-rejected-403-with-server-amazons3 — `AssertionError: the S3-origin 403 reached the viewer with Server None, expected the origin's 'AmazonS3'`.

## Steps to Reproduce
1. Create a bucket with one object and a distribution whose default origin is that bucket (once plain, once behind an OriginAccessControl with the matching bucket policy).
2. GET the object through the distribution's domain and read the response `Server` header — it is absent, expected `AmazonS3`.
3. GET a key that does not exist through the OAC distribution: the 403 also arrives with no `Server` header.
