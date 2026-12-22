Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected
Issue-Key: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected|run#34|AssertionError|assert observed == expected, f"refusal was {observed!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.s3#AmazonS3
Issue-Commit: d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18

# elasticbeanstalk__s3: the SourceBundleDeletionFailure refusal still omits the S3 service-detail parenthetical, so the AccessDenied/403 detail map is empty

> _Note: this issue was identified against the code base at commit `d9ab3b52461ec6d36b7ee1a66c1ae0c00b949b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplicationVersion

## Description
REOPENS 20261217T035410Z-elasticbeanstalk-s3-elasticbeanstalk-2-net-new-causes-sourcebundledeletionfailure-loses-the.md (cause 1 of that issue): its fix restored the S3 authorization sentence inside the message, but the refusal still carries no S3 service-detail parenthetical, so the very same check fails on the very same assertion. This is not a new defect — it is the unfinished remainder of that fix.

Cause 1 of 1: DeleteApplicationVersion(DeleteSourceBundle=true) whose underlying s3:DeleteObject is refused by an explicit Deny in the bucket policy answers 400 SourceBundleDeletionFailure, and the sentence quoting S3's denial is now correct, but the trailing parenthetical that carries S3's own response details is missing entirely. Failing check id: elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): DeleteApplicationVersion takes ApplicationName (@required, @length 1-100), VersionLabel (@required, @length 1-100) and DeleteSourceBundle (boolean), returns Unit, and models SourceBundleDeletionException with awsQueryError code 'SourceBundleDeletionFailure' and httpError 400 — the status and code the emulator already produces. The message text is not in the model, so for the wording this is recorded behavior only: the message is the fixed prefix 'Application version deleted but unable to delete S3 source bundle: ', then S3's own denial sentence ('User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "<object arn>" with an explicit deny in a resource-based policy'), then the fixed suffix ': S3Bucket=<bucket>, S3Key=<key>', AND THEN a parenthetical of S3's response details in the AWS SDK form ' (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'. Fixed text: the prefix, the authorization sentence's wording, the 'S3Bucket='/'S3Key=' suffix, and the detail keys 'Service'/'Status Code'/'Error Code'/'Request ID'/'Proxy' with the values 'Amazon S3', '403', 'AccessDenied' and 'null' for a policy deny. Variable parts taken from the request/state: the caller ARN, the object ARN, the bucket, the key, and the per-call Request ID (which the check itself drops before comparing, so it is NOT a requirement).

Emulator: the refusal ends at '...: S3Bucket=<bucket>, S3Key=<key>' with no ' (Service: Amazon S3; ...)' parenthetical at all, so the detail map parsed out of the message is {} instead of {'Status Code': '403', 'Error Code': 'AccessDenied', 'Proxy': 'null'}. Status (400) and code (SourceBundleDeletionFailure) match; only the detail parenthetical diverges.

Why: automation that reads the embedded S3 detail — the originating service, the 403 status and the AccessDenied code — to decide whether the bundle survived because of an authorization deny (retry after lifting the policy) or because of some other S3 failure (retry is pointless) finds nothing to read, and an operator loses the request id needed to correlate with S3 access logs.

Fix: DeleteApplicationVersion's source-bundle deletion error path — the SourceBundleDeletionException message builder must append S3's response-detail parenthetical (service name, status code, error code, request id, proxy) after the S3Bucket/S3Key suffix, not only the authorization sentence.

Traces: cause 1 — elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 201/245 passed (82.0%); 39 mismatched, 5 errored, 0 skipped, 0 unloadable. Section `### elasticbeanstalk__s3` 8/9 passed, 1 failed; that one failure is NOT marked ALREADY FILED or OWNED in this replay.

[mismatch] elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected
  check_elasticbeanstalk__s3_eb_version_delete_bundle_denied_by_bucket_policy_rejected.py line 157:
  AssertionError: refusal was (400, 'SourceBundleDeletionFailure', 'Application version deleted but unable to delete S3 source bundle: User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "<object arn>" with an explicit deny in a resource-based policy: S3Bucket=<bucket>, S3Key=<key>', {}),
  expected (400, 'SourceBundleDeletionFailure', <the same head>, {'Status Code': '403', 'Error Code': 'AccessDenied', 'Proxy': 'null'})

The check splits the message on ' (Service: Amazon S3; ', compares the head verbatim and compares the parsed detail fields after discarding 'Request ID'. The head now matches; the observed field map is empty because the emulator's message has no such parenthetical.

Expected (AWS): 400 / SourceBundleDeletionFailure / 'Application version deleted but unable to delete S3 source bundle: User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "<object arn>" with an explicit deny in a resource-based policy: S3Bucket=<bucket>, S3Key=<key> (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'.
Actual (emulator): identical up to and including 'S3Key=<key>', then nothing.

Not requirements: the generated bucket and application names, the object key path, the account id in the caller ARN, the per-call S3 Request ID (the check removes it), the emulator's host and port. The requirements are the 400 status, the SourceBundleDeletionFailure code, the full message template above including the service-detail parenthetical, and its Service/Status Code/Error Code/Proxy values for a resource-policy deny.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay elasticbeanstalk__s3.eb-version-delete-bundle-denied-by-bucket-policy-rejected.

By hand:
2. CreateBucket B; PutObject B/open/app.zip and B/guarded/app.zip (small zips).
3. PutBucketPolicy on B with a single statement: Effect Deny, Principal {"AWS": "arn:aws:iam::<account>:root"}, Action s3:DeleteObject, Resource arn:aws:s3:::B/guarded/app.zip.
4. CreateApplication A; CreateApplicationVersion(A, VersionLabel='open', SourceBundle={S3Bucket:B, S3Key:'open/app.zip'}, Process=False); DeleteApplicationVersion(A, 'open', DeleteSourceBundle=True) — succeeds and HeadObject on open/app.zip answers 404 (positive control; this already passes).
5. CreateApplicationVersion(A, VersionLabel='guarded', SourceBundle={S3Bucket:B, S3Key:'guarded/app.zip'}, Process=False); DeleteApplicationVersion(A, 'guarded', DeleteSourceBundle=True).
6. The call must be refused with HTTP 400, Error.Code 'SourceBundleDeletionFailure' and Error.Message 'Application version deleted but unable to delete S3 source bundle: User: <caller arn> is not authorized to perform: s3:DeleteObject on resource: "arn:aws:s3:::B/guarded/app.zip" with an explicit deny in a resource-based policy: S3Bucket=B, S3Key=guarded/app.zip (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'. Today everything from ' (Service: Amazon S3;' onwards is absent.
7. The version must be gone from DescribeApplicationVersions and the guarded object must still be readable with its original bytes (both already hold).
