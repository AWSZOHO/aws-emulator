Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.storage-lens-configuration-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables.storage-lens-configuration-outside-home-region-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# DeleteStorageLensConfiguration returns 200 for a configuration that does not exist in the request Region instead of NotFoundException

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteStorageLensConfiguration

## Description
Cause 1 of 1: `DeleteStorageLensConfiguration` succeeds unconditionally — it treats a Storage Lens for Tables configuration id that this account holds no configuration for (in particular, one whose home Region is a different Region) as an idempotent no-op and answers HTTP 200, instead of refusing it with `NotFoundException`.
Failing check ids: s3tables.storage-lens-configuration-outside-home-region-rejected

AWS: Smithy (services/service-com-amazonaws-s3tables-s3tablebuckets/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json) models `DeleteStorageLensConfiguration` with input member `storageLensId` (StorageLensConfigurationId, @httpLabel, required, @length 1..64, @pattern ^[a-zA-Z0-9-_.]+$), HTTP `DELETE /storagelens/{storageLensId}`, and the error set {AccessDeniedException 403, BadRequestException 400, ForbiddenException 403, InternalServerErrorException 500, NotFoundException 404, TooManyRequestsException 429}. `NotFoundException` is documented as "The request was rejected because the specified resource could not be found." The operation's own documentation states "Send the request to the configuration's home Region", i.e. a configuration is resolvable only in its home Region. Recorded behavior: a Delete issued from a Region that is not the configuration's home Region is refused with error code `NotFoundException` and message `The specified Storage Lens configuration does not exist.` — the same refusal the sibling `GetStorageLensConfiguration` already produces correctly in this emulator for the same id and Region, and the same text `ListStorageLensConfigurations` is consistent with by omitting the configuration. Message template: the whole string `The specified Storage Lens configuration does not exist.` is fixed text for this error class; it carries no variable part taken from the request or state (the id is not interpolated).

Emulator: the handler resolves the id against the REQUEST's Region, then removes the entry and returns success whether or not an entry was present, so an unknown/foreign-Region id answers HTTP 200 with an empty body and no error. The replay shows `{'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '0'}}` where a `ClientError` carrying `NotFoundException` was required. The handler's own comment justifies this by the `@idempotent` trait; `@idempotent` constrains repeat-safety of the operation, it does not license suppressing the modeled `NotFoundException`, and the emulator's own `GetStorageLensConfiguration` on the identical id/Region does refuse — so the two operations disagree with each other as well as with AWS.

Why: a client cannot distinguish "the configuration was deleted" from "this Region never had it". Code that deletes a Storage Lens configuration and relies on the 404 to detect a wrong-Region or already-gone id (cleanup/teardown logic, reconciliation loops, CDK/IaC drift handling, and any error-code branch on `NotFoundException`) silently believes a delete it issued against the wrong Region succeeded, and leaves the real configuration alive in its home Region while reporting success. It also makes Delete non-Region-scoped in appearance, contradicting the documented home-Region rule the Get and List paths honor.

Fix: the `DeleteStorageLensConfiguration` operation handler — the state lookup must return the modeled `NotFoundException` (HTTP 404, code `NotFoundException`, message `The specified Storage Lens configuration does not exist.`) when the Region-scoped ARN key is absent from the store, rather than mapping the absent case to success. The existing `GetStorageLensConfiguration` handler in the same crate is the reference for the refusal this must match.

Traces: s3tables.storage-lens-configuration-outside-home-region-rejected (assertion at check line 113/37: "expected the call to be refused, but it succeeded"). Handler citation: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/delete_storage_lens_configuration.rs lines 184-208 (the `store.storage_lens.remove(&arn)` match whose `None` arm records outcome "unchanged" and still returns `Ok(DeleteStorageLensConfigurationOutput)`).

## Evidence
Expected: `s3tables:DeleteStorageLensConfiguration` issued against a Region that is not the configuration's home Region is refused — HTTP 404, `Error.Code` = `NotFoundException`, `Error.Message` = `The specified Storage Lens configuration does not exist.` (entire message is fixed text for this error class), and the home-Region copy is untouched.

Actual: HTTP 200 with an empty body — `{'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}`. No error is raised, so botocore returns a successful response instead of a `ClientError`.

Corroborating: in the SAME check and against the SAME id and non-home Region, `GetStorageLensConfiguration` DID refuse with `NotFoundException` / `The specified Storage Lens configuration does not exist.` (the check asserts that earlier and passed it), and `ListStorageLensConfigurations` in the non-home Region correctly omitted the id. Only Delete diverges, so the emulator is internally inconsistent about the documented home-Region scoping.

## Steps to Reproduce
1. In the home Region (e.g. the suite's default Region), call `CreateTableBucket` with a unique name; keep the returned `arn`.
2. Call `PutStorageLensConfiguration` with a unique `storageLensId` and a configuration of `{id: <that id>, isEnabled: true, advancedMetricsCategories: [], include: {tableBuckets: [<bucket arn>]}}`. It returns a `storage-lens/<id>` ARN in the home Region.
3. Confirm `GetStorageLensConfiguration(storageLensId=<id>)` in the home Region returns the configuration and `ListStorageLensConfigurations` lists it with `homeRegion` = the home Region.
4. Build an s3tables client for a DIFFERENT Region (e.g. us-west-2 when home is us-east-1) and call `GetStorageLensConfiguration(storageLensId=<id>)` — it is correctly refused with `NotFoundException` / `The specified Storage Lens configuration does not exist.`
5. From that same non-home-Region client call `DeleteStorageLensConfiguration(storageLensId=<id>)`.
   Expected: `ClientError` with code `NotFoundException`, HTTP 404, message `The specified Storage Lens configuration does not exist.`
   Actual: HTTP 200, no error raised.
