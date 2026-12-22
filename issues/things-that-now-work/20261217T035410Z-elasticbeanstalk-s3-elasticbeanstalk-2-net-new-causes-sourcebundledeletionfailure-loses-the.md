Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected elasticbeanstalk__s3.storage-location-bucket-keeps-object-acls-enabled
Issue-Key: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected|run#34|AssertionError|assert observed == expected, f"refusal was {observed!r}, expected {expected!r}"
Issue-Key: elasticbeanstalk__s3.storage-location-bucket-keeps-object-acls-enabled|run#8|AssertionError|assert ownership and "BucketOwnerEnforced" not in ownership, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# elasticbeanstalk: 2 net-new causes — SourceBundleDeletionFailure loses the S3 denial detail, and the storage-location bucket is created with ACLs disabled

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplicationVersion

## Description
Two independent defects in Elastic Beanstalk's S3 storage-location handling.

Cause 1 of 2: the `SourceBundleDeletionFailure` refusal is reduced to a bare `Forbidden` and drops the S3 error detail.
AWS: recorded behavior only — when DeleteApplicationVersion with `DeleteSourceBundle=true` cannot delete the bundle because the bucket policy explicitly denies it, the application version IS deleted and the call ends 400 `SourceBundleDeletionFailure` whose message is `Application version deleted but unable to delete S3 source bundle: ` followed by the underlying S3 AccessDenied sentence (`User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "<object arn>" with an explicit deny in a resource-based policy`), then `: S3Bucket=<bucket>, S3Key=<key>`; the response additionally carries the detail map `{'Status Code': '403', 'Error Code': 'AccessDenied', 'Proxy': 'null'}`. Fixed text: the `Application version deleted but unable to delete S3 source bundle: ` prefix, the authorization sentence's wording and the `S3Bucket=`/`S3Key=` suffix; variable parts: the caller ARN, the object ARN, the bucket and the key, all taken from the request and the bucket policy.
Emulator: answers 400 `SourceBundleDeletionFailure` with `Application version deleted but unable to delete S3 source bundle: Forbidden` and an empty detail map.
Why: an operator gets no indication of which principal, action or resource the deny covered, and automation that reads the `Error Code`/`Status Code` detail finds nothing.
Fix: DeleteApplicationVersion's source-bundle deletion error path — propagate the S3 refusal's sentence and populate the response detail map.
Traces: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected.

Cause 2 of 2: the storage-location bucket is created with ACLs disabled.
AWS: recorded behavior only — the bucket CreateStorageLocation returns has object ACLs ENABLED: GetBucketOwnershipControls reports no `BucketOwnerEnforced` rule (Beanstalk's own tooling writes bundles with canned ACLs into it).
Emulator: the storage bucket's ObjectOwnership rules are `['BucketOwnerEnforced']`.
Why: any client (including the Beanstalk CLI's own upload path) that puts a bundle with an object ACL into the storage location is refused with `AccessControlListNotSupported`.
Fix: CreateStorageLocation's bucket creation — its ObjectOwnership/ownership-controls setting.
Traces: elasticbeanstalk__s3.storage-location-bucket-keeps-object-acls-enabled.

## Evidence
Cause 1 — got `(400, 'SourceBundleDeletionFailure', 'Application version deleted but unable to delete S3 source bundle: Forbidden', {})`; expected `(400, 'SourceBundleDeletionFailure', 'Application version deleted but unable to delete S3 source bundle: User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "<object arn>" with an explicit deny in a resource-based policy: S3Bucket=<bucket>, S3Key=<key>', {'Status Code': '403', 'Error Code': 'AccessDenied', 'Proxy': 'null'})`.
Cause 2 — `AssertionError: storage bucket ObjectOwnership rules are ['BucketOwnerEnforced'], expected ACLs enabled (no BucketOwnerEnforced rule)`.

## Steps to Reproduce
1. CreateApplicationVersion from a bundle in a bucket, put a bucket policy that explicitly denies s3:DeleteObject on `guarded/app.zip`, then DeleteApplicationVersion(DeleteSourceBundle=True) and read the error code, message and detail map — cause 1.
2. Call CreateStorageLocation and GetBucketOwnershipControls on the returned bucket — cause 2.
