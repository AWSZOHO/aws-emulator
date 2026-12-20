Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.package-version-history-retention-window
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|UpdatePackage|BaseException
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: d81e20d27463810c0aae3d69fb616c1527befe12

# opensearch: a second UpdatePackage on an AVAILABLE package is refused with BaseException "Operation not allowed. The package is not in desired state." because the emulator's 3 s COPYING window outlasts a client's update cadence, so a package's version history never accumulates

> _Note: this issue was identified against the code base at commit `d81e20d27463810c0aae3d69fb616c1527befe12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePackage

## Description
ONE net-new root cause on service `opensearch`, grounded in the single failing behavioral check the suite report marked neither ALREADY FILED nor OWNED (every other opensearch / cloudformation__opensearch / logs__opensearch / ec2__elbv2__opensearch / opensearch__route53 failure in this run is OWNED by an open issue and was skipped). This bundle has exactly ONE cause to close.

This check does NOT fail on a refusal of an operation any *fixed* issue claimed to fix, so nothing is being reopened: the fixed issue 20261202T114152Z-opensearch-2-net-new-causes-every-transient-lifecycle.md is about polling clients paying an interval per transition (its Cause 1 was DECLINED), and this is a refusal of a well-formed write, not a wait that is merely slow. Open issue 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md is named only so it is not re-filed: its Cause 1 is that a *created* package is never observed AVAILABLE at all; here the package DOES reach AVAILABLE and the create leg passes — the failure is on the second and subsequent UpdatePackage.

=== Cause 1 of 1: UpdatePackage refuses a further content import while the previous import's COPYING window is still open, so successive updates of one package are rejected and GetPackageVersionHistory never gains their versions ===
Failing check: opensearch.package-version-history-retention-window.

AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService, 2021-01-01): UpdatePackage (POST /2021-01-01/packages/update, success 200) takes PackageID (required, pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$), PackageSource (required) and CommitMessage (length 0..160, documented as "Commit message for the updated file, which is shown as part of GetPackageVersionHistoryResponse") and answers PackageDetails; its modeled errors are AccessDeniedException (403), BaseException (400), InternalException (500), LimitExceededException (409), ResourceNotFoundException (409) and ValidationException (400). GetPackageVersionHistory (GET /2021-01-01/packages/{PackageID}/history) answers PackageVersionHistoryList of PackageVersionHistory {PackageVersion, CommitMessage, CreatedAt, PluginProperties, PackageConfiguration}. The model fixes no duration for the copy a package import starts and publishes no retention count — recorded behavior only: a TXT-DICTIONARY package created over a readable small S3 object settles AVAILABLE, and three UpdatePackage calls issued back-to-back (≈1.5 s apart, each naming the same readable S3 source and its own CommitMessage) are ALL accepted with HTTP 200, each recording the next numbered version, so GetPackageVersionHistory afterwards holds one entry per update and, ordered by CreatedAt, their CommitMessages appear in the order the updates were made. AWS does not refuse a client that updates a package again while the previous import of that package is still being copied out of S3 at this cadence.

Emulator: the first UpdatePackage is accepted, but it sets the package to COPYING with the move back to AVAILABLE owed one PACKAGE_COPY span (3 s) later on the wall clock; the next UpdatePackage, issued ~1.5 s later, finds status != AVAILABLE and refuses the call with HTTP 400 BaseException and the message "Operation not allowed. The package is not in desired state." (the whole message is fixed text, there is no variable part — it names neither the package nor the status it is in), leaving the version unrecorded. Replay: `botocore.errorfactory.BaseException: An error occurred (BaseException) when calling the UpdatePackage operation: Operation not allowed. The package is not in desired state.` The second and third updates are therefore never recorded and the history assertion is never reached. The gate is an unconditional status check on the stored record, and the window it keys on is a fixed wall-clock span rather than anything the caller can observe or wait out from the response it got.

Why: a client that revises a package's content more than once — the ordinary way custom dictionaries and plugin bundles are maintained, and the only way a version history with more than one entry is produced — has every revision after the first rejected with a 400 it cannot anticipate from the 200 the previous update returned (that response reports PackageDetails, not a token or instant telling it when another import may be issued). Because BaseException is a generic client error, a client cannot distinguish "retry shortly" from a permanent refusal, so it either fails the revision or loops on a 400; and the version history a client reads to audit which content is in place stays at one entry while AWS would show one per update, in CreatedAt order, with the CommitMessages it supplied.

Fix: the UpdatePackage handler's not-in-desired-state gate and the copy window it keys on in the opensearch state module — a further content import of a package whose previous import is still in flight must be accepted and recorded as the next numbered version the way AWS accepts it (the transient COPYING status may still be published, but it must not refuse the next update at a cadence AWS accepts), so GetPackageVersionHistory accumulates one entry per UpdatePackage with the supplied CommitMessage and an increasing CreatedAt. File and line citations are under Traces.

Traces: opensearch.package-version-history-retention-window; services/service-com-amazonaws-opensearch-amazonopensearchservice/src/ops/update_package.rs lines 93-97 (NOT_IN_DESIRED_STATE) and 232-237 (the `package.status != PACKAGE_STATUS_AVAILABLE` refusal), 286-291 (the owed COPYING→AVAILABLE handoff), and src/state.rs line 872 (`PACKAGE_COPY: Duration = Duration::from_secs(3)`).

## Evidence
Failing check — opensearch.package-version-history-retention-window (verdict: error):
  Flow: S3 CreateBucket + PutObject(dictionary.txt) → opensearch.CreatePackage(PackageName=<lowercase name>, PackageType=TXT-DICTIONARY, PackageSource={S3BucketName,S3Key}) → poll DescribePackages(Filters=[{Name:"PackageID",Value:[<id>]}]) until PackageStatus leaves COPYING/VALIDATING (it reached AVAILABLE, so the create leg passed) → three UpdatePackage calls with CommitMessages "sim2real-v2", "sim2real-v3", "sim2real-v4", 1.5 s apart → GetPackageVersionHistory(PackageID=<id>).

  Expected (AWS, recorded): every UpdatePackage answers HTTP 200 with PackageDetails, and GetPackageVersionHistory then reports a PackageVersionHistoryList containing one entry per update; sorting those entries by CreatedAt yields the CommitMessages in the order the updates were made (here ["sim2real-v2", "sim2real-v3", "sim2real-v4"] — the message strings and the package id are values of this run, not part of the requirement; the requirement is one entry per accepted update, carrying the CommitMessage the request supplied and a CreatedAt that increases with update order).

  Actual (emulator): the update issued 1.5 s after the preceding one is refused —
    File "client.py", line 1100, in _make_api_call
      raise error_class(parsed_response, operation_name)
    botocore.errorfactory.BaseException: An error occurred (BaseException) when calling the UpdatePackage operation: Operation not allowed. The package is not in desired state.
  HTTP 400, error code BaseException, message "Operation not allowed. The package is not in desired state." — the entire message is fixed text with no variable part. GetPackageVersionHistory is never reached, so the accumulation and CreatedAt ordering this check exists to pin are unverified on this emulator.

Emulator-side cause visible in the checkout: services/service-com-amazonaws-opensearch-amazonopensearchservice/src/ops/update_package.rs:232-237 refuses with BaseException whenever `package.status != PACKAGE_STATUS_AVAILABLE`, and lines 286-291 of the same handler put the package into PACKAGE_STATUS_COPYING with the move to AVAILABLE owed `now + PACKAGE_COPY`; src/state.rs:872 sets PACKAGE_COPY to 3 s, which is longer than the interval at which a client issues successive revisions, so every update after the first inside that span is rejected.

Not filed from this run (not emulator-caused, named here for completeness): the single `unloadable` entry under apigateway__cloudfront__ecs__elbv2__lambda__opensearch__redshift__stepfunctions — the check could not be LOADED, so the emulator was never asked anything.

## Steps to Reproduce
1. git clone the repo and run the behavioral suite (run_behavioral_suite) so the emulator is built and serving.
2. s3.CreateBucket(Bucket=<name>) (with CreateBucketConfiguration.LocationConstraint outside us-east-1) and s3.PutObject(Bucket=<name>, Key="dictionary.txt", Body=b"sim2real\n").
3. opensearch.CreatePackage(PackageName=<lowercase name>, PackageType="TXT-DICTIONARY", PackageSource={"S3BucketName": <name>, "S3Key": "dictionary.txt"}); poll DescribePackages(Filters=[{"Name":"PackageID","Value":[<PackageID>]}]) until PackageStatus == "AVAILABLE".
4. Call UpdatePackage(PackageID=<id>, PackageSource={same bucket/key}, CommitMessage="sim2real-v2"), sleep ~1.5 s, then UpdatePackage(... CommitMessage="sim2real-v3"). Observe the second call refused with HTTP 400, code BaseException, message "Operation not allowed. The package is not in desired state.", where AWS answers HTTP 200 with PackageDetails.
5. Call GetPackageVersionHistory(PackageID=<id>) and observe the later updates are absent from PackageVersionHistoryList; on AWS it holds one entry per accepted update, with the supplied CommitMessage and an increasing CreatedAt.
6. Re-replay opensearch.package-version-history-retention-window to confirm the fix.
