Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle
Issue-Key: athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle|phase#12|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2

# cloudfront: creating a distribution with standard logging to an S3 bucket never adds the awslogsdelivery FULL_CONTROL grant to that bucket's ACL, so GetBucketAcl shows the owner grant only

> _Note: this issue was identified against the code base at commit `f9385d471c2aada73a652c3ddfa9caaf5b9c1cf2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
This issue carries 1 net-new root cause of the athena__glue__s3 group. The failing check below is marked neither ALREADY FILED nor OWNED by an open issue in this replay, so the cause is not covered.

Cause 1 of 1: a CloudFront distribution whose DistributionConfig.Logging names an S3 bucket is created (here by CreateStack deploying the check's log estate) without CloudFront writing its log-delivery grant into that bucket's access control list, so S3's GetBucketAcl reports only the bucket owner's grant. Failing check: athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle.
AWS: recorded behavior only for the GRANT (Smithy models the configuration but not the side effect: com.amazonaws.cloudfront#LoggingConfig {Enabled, IncludeCookies, Bucket, Prefix} on DistributionConfig, and com.amazonaws.s3#GetBucketAcl, GET /{Bucket}?acl, output Owner + Grants under xmlName AccessControlList, each Grant carrying a Grantee with an ID for a CanonicalUser, modeled errors: []). What the recording shows: once a distribution with standard (legacy) logging enabled to a bucket whose ObjectOwnership is BucketOwnerPreferred has been created, that bucket's ACL carries, in addition to the owner's, a grant to the CanonicalUser whose ID is CloudFront's log-delivery account — the fixed, account-independent canonical user id c4c1ede66af53448b93c283ce9448c4ba468c9432aa01d700d3878632f77d2d0 (awslogsdelivery). That ID is a constant of AWS, not a per-run value; the bucket name and the owner's canonical id are the per-run values.
Emulator: after the stack carrying the bucket and the logging distribution reaches its deployed state, GetBucketAcl on the log bucket returns exactly one grantee — the bucket owner — and no awslogsdelivery grant: 'AssertionError: [phase 1/6 deploy] deploying the distribution did not grant awslogsdelivery on the bucket: {\'f7b11509f4d675c3c44f0dd37ca830bb02e8cfa58f04c46283c4bfcbdce1ff45\'}'. Everything asserted before it passed: the distribution's logging configuration reads back Enabled=True with the estate bucket and an empty prefix, the bucket is versioned, and its ownership controls read [{"ObjectOwnership": "BucketOwnerPreferred"}]. So the configuration is stored and echoed, but the grant CloudFront must place on the target bucket is never written.
Why: a client that enables standard logging and then verifies, audits or reproduces the permission chain (the documented prerequisite for CloudFront to be ABLE to write log files) sees a bucket that is not actually authorised for log delivery, while the distribution reports logging enabled. Any workflow that reads the ACL to confirm, or that re-applies an ACL and must preserve the delivery grant, diverges: on AWS the grant is there and dropping it breaks delivery, on the emulator there is nothing to preserve. It also means an ACL-based negative test (removing the grant must stop delivery) cannot be expressed at all.
Fix: the cloudfront crate's CreateDistribution/UpdateDistribution handler and the state it shares with s3 — when LoggingConfig.Enabled is true and Bucket names a bucket in this account, the distribution's creation must add a FULL_CONTROL grant for the awslogsdelivery CanonicalUser (ID c4c1ede66af53448b93c283ce9448c4ba468c9432aa01d700d3878632f77d2d0) to that bucket's ACL state, so that s3's GetBucketAcl serialises it among Grants.
Traces: athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle (phase 1/6 'deploy').

## Evidence
Replay detail (verdict [mismatch]):

  [mismatch] athena__glue__s3.e2e-athena-table-cloudfront-logs-lifecycle
  File "contextlib.py", line 158, in __exit__
    self.gen.throw(value)
  File "check_athena__glue__s3_e2e_athena_table_cloudfront_logs_lifecycle.py", line 333, in phase
    raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
  AssertionError: [phase 1/6 deploy] deploying the distribution did not grant awslogsdelivery on the bucket: {'f7b11509f4d675c3c44f0dd37ca830bb02e8cfa58f04c46283c4bfcbdce1ff45'}

The assertion is
  grantees = {g["Grantee"].get("ID") for g in s3.get_bucket_acl(Bucket=bucket)["Grants"]}
  assert _AWSLOGSDELIVERY in grantees   # _AWSLOGSDELIVERY = "c4c1ede66af53448b93c283ce9448c4ba468c9432aa01d700d3878632f77d2d0"

Expected: GetBucketAcl on the CloudFront log bucket lists, besides the owner, a Grant whose Grantee is the CanonicalUser c4c1ede66af53448b93c283ce9448c4ba468c9432aa01d700d3878632f77d2d0 (awslogsdelivery) — this canonical user id is AWS's fixed value, not a per-run one.
Actual: the Grants list contains a single grantee ID, the bucket owner's (the 'f7b115…' value in the message is this run's owner canonical id and is not itself the finding), and no awslogsdelivery grant.

Assertions that passed immediately before, showing the rest of the deploy is intact:
  - GetDistributionConfig's Logging reads (Enabled, Bucket, Prefix) == (True, <estate bucket domain>, "").
  - GetBucketVersioning on the log bucket == "Enabled".
  - GetBucketOwnershipControls == [{"ObjectOwnership": "BucketOwnerPreferred"}] (the configuration standard logging requires so ACLs apply).

Phases 2-6 of the check (pre_invoke, solve, post_invoke, cleanup, destroy) never ran, so the Athena/Glue table lifecycle over the delivered log objects is unobserved.

## Steps to Reproduce
1. Create an S3 bucket with versioning enabled and ownership controls {"ObjectOwnership": "BucketOwnerPreferred"} (directly, or via a CloudFormation stack as this check does).
2. Create a CloudFront distribution whose DistributionConfig.Logging is {"Enabled": true, "IncludeCookies": false, "Bucket": "<bucket>.s3.amazonaws.com", "Prefix": ""} and wait for it to be deployed.
3. GetDistributionConfig — Logging reads back Enabled=true with that bucket and prefix (passes today).
4. GetBucketAcl on the log bucket. Expected: Grants contain the bucket owner AND a grant to the CanonicalUser with ID c4c1ede66af53448b93c283ce9448c4ba468c9432aa01d700d3878632f77d2d0 (awslogsdelivery). Observed: Grants contain only the bucket owner, so the set of grantee IDs lacks the awslogsdelivery id and the check fails in its first phase.
