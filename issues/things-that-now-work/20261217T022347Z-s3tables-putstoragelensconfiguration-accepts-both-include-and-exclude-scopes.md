Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-storage-lens-configuration-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-storage-lens-configuration-lifecycle s3tables-put-rows-opens-the-default-channel
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|PutStorageLensConfiguration|4xx->2xx|$.message
Issue-Key: s3tables|PutStorageLensConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: s3tables|PutStorageLensConfiguration|4xx->2xx|status
Issue-Key: s3tables|GetStorageLensConfiguration|2xx->2xx|$.storageLensConfiguration.exclude
Issue-Key: s3tables|GetStorageLensConfiguration|4xx->4xx|$.message
Issue-Key: s3tables|PutStorageLensConfiguration|4xx->4xx|$.message
Issue-Key: s3tables|GetChannel|4xx->4xx|$.message
Issue-Key: s3tables|PutRows|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 0a0168360f410b3220307851cbe83b73585dbe59

# s3tables: PutStorageLensConfiguration accepts both include and exclude scopes, and four refusal messages are reworded

> _Note: this issue was identified against the code base at commit `0a0168360f410b3220307851cbe83b73585dbe59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutStorageLensConfiguration

## Description
Six net-new root causes in the s3tables emulator, from two wire fixtures. They share one fault: requests the service must refuse are not refused, and the refusals it does make are worded differently from AWS, so a client cannot recognise them.

Cause 1 of 6: PutStorageLensConfiguration accepts a configuration carrying BOTH include and exclude scopes (fixture/step: s3tables-storage-lens-configuration-lifecycle#task#8).
AWS: Smithy: PutStorageLensConfiguration (PUT /storagelens/{storageLensId}) models BadRequestException at HTTP 400; StorageLensConfiguration.include is documented "The table buckets and Regions to include in the configuration. You can specify include or exclude, but not both. If you specify include, it must contain at least one table bucket or Region", and .exclude carries the mirror sentence. The two scopes are therefore mutually exclusive and a request naming both must be refused. The recorded refusal is HTTP 400 with the message "StorageLensConfiguration cannot have both include and exclude scopes set." — fixed text in its entirety for this error class, naming the shape member pair; nothing in it comes from the request.
Emulator: the request is ACCEPTED — HTTP 200 with a storage-lens ARN, no error body at all (status: expected 400, got 200; $.message missing; x-amzn-errortype missing). The handler validates the id/path match, the metrics categories, the data-export destinations, the tag keys and the quota, but never compares include against exclude: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_storage_lens_configuration.rs lines 371-372 store `include: configuration.include.map(stored_scope)` and `exclude: configuration.exclude.map(stored_scope)` side by side.
Why: a client that sends a contradictory scope — the common case being code that switches a configuration from an include list to an exclude list and forgets to clear the old member — believes the configuration was stored as written. On AWS the call fails and the previous configuration is untouched; here a configuration that AWS can never hold is persisted, and the metrics it will be read as scoping are not the ones the caller asked for.
Fix: the PutStorageLensConfiguration handler's validation, before the record is written (the same place the id/path mismatch is checked).

Cause 2 of 6: the rejected put's state change is persisted, so a later GetStorageLensConfiguration reports an exclude scope the configuration must not hold (fixture/step: s3tables-storage-lens-configuration-lifecycle#task#9).
AWS: Smithy: GetStorageLensConfiguration (GET /storagelens/{storageLensId}) returns @required storageLensConfiguration. Recorded behavior: because the both-scopes put was refused, the stored configuration is unchanged and still carries only the scope its last accepted put set — the response has include and NO exclude member at all.
Emulator: the response carries "exclude": {"regions": [...]} beside the rest of the configuration ($.storageLensConfiguration.exclude: unexpected_present, expected None), because the put in Cause 1 was accepted and written. This is the persisted consequence of Cause 1 and is fixed with it; it is listed separately because it is its own replay step and must be re-replayed to confirm the write no longer happens.
Why: the divergence outlives the request. Every later read of that configuration — by a console, an export job, or a client reconciling desired against actual state — sees a scope AWS would never have stored, and a client that compares the read-back to what it sent concludes the contradictory document was valid.
Fix: same as Cause 1 — refusing the request before the store insert leaves nothing to read back.

Cause 3 of 6: the PutStorageLensConfiguration id/path mismatch refusal is reworded (fixture/step: s3tables-storage-lens-configuration-lifecycle#task#7).
AWS: Smithy: PutStorageLensConfiguration.storageLensId is @httpLabel @required, and StorageLensConfiguration.id is documented "The ID of the S3 Storage Lens configuration. In a PutStorageLensConfiguration request, it must match storageLensId". The recorded refusal is HTTP 400, BadRequestException, message "The storageLensId path parameter does not match the id in the storageLensConfiguration body." — fixed text in its entirety, naming the two shape members (storageLensId, storageLensConfiguration); it carries no value from the request.
Emulator: status and class are right (400 BadRequestException) but the message reads "The storageLensId must match the id in the storage lens configuration." The sentence comes from crate::state::STORAGE_LENS_ID_MISMATCH_MESSAGE, returned at services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_storage_lens_configuration.rs lines 280-282.
Why: BadRequestException is this service's one refusal class for every malformed put — scope, metrics category, destination, tag keys, quota and this mismatch all share it — so the message is the only thing that tells a client or an operator WHICH field is wrong. The reworded sentence does not match what AWS emits, so message-matching clients and docs-driven troubleshooting both fail.
Fix: the s3tables state message constant STORAGE_LENS_ID_MISMATCH_MESSAGE, used by the PutStorageLensConfiguration handler.

Cause 4 of 6: the Storage Lens NotFoundException message is reworded — "storage lens" instead of "Storage Lens" (fixture/step: s3tables-storage-lens-configuration-lifecycle#task#2; the same refusal is asserted again at #task#16, after the configuration is deleted).
AWS: Smithy: GetStorageLensConfiguration models NotFoundException at HTTP 404. The recorded refusal for an id the account has no configuration for — both before it is created and after it is deleted — is HTTP 404, NotFoundException, message "The specified Storage Lens configuration does not exist." — fixed text in its entirety, with the product name capitalised "Storage Lens"; nothing in it comes from the request.
Emulator: HTTP 404 and NotFoundException are right, but the message reads "The specified storage lens configuration does not exist." The sentence comes from crate::state::STORAGE_LENS_CONFIGURATION_NOT_FOUND_MESSAGE (see services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_storage_lens_configuration.rs).
Why: a client that matches the documented sentence to distinguish "no such configuration" from the other NotFoundException cases does not match, and any UI surfacing the message shows wording AWS never emits.
Fix: the s3tables state message constant STORAGE_LENS_CONFIGURATION_NOT_FOUND_MESSAGE, shared by the Get and Delete Storage Lens handlers. NOTE: the open issue 20261216T192633Z-s3tables-3-net-new-causes-putrows-never-commits.md reports the same constant from a BEHAVIORAL check (the out-of-home-Region refusal) and carries no wire replay key, so this wire step is not covered by it; closing one closes both, but this step must be replayed to confirm.

Cause 5 of 6: the GetChannel NotFoundException message is reworded (fixture/step: s3tables-put-rows-opens-the-default-channel#task#4).
AWS: Smithy: GetChannel (GET /tables/channel, input tableARN @required, channelId default "default") models NotFoundException at HTTP 404; the default channel exists only once PutRows has written to the table, and until then GetChannel fails with NotFoundException. The recorded refusal for a table no rows have reached is HTTP 404, NotFoundException, message "The request was rejected because the specified channel could not be found." — fixed text in its entirety; it carries no value from the request or from state.
Emulator: HTTP 404 and NotFoundException are right, but the message reads "The specified channel does not exist.", from crate::state::CHANNEL_NOT_FOUND_MESSAGE via not_found() in services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_channel.rs.
Why: every NotFoundException this operation returns shares one code, so the message is the only way to tell "this table has no channel yet" — a normal pre-first-write state — from an unknown table or a bad id. A client that matches it treats a routine state as an unknown failure.
Fix: the s3tables state message constant CHANNEL_NOT_FOUND_MESSAGE, used by the GetChannel handler. NOTE: the same constant is reported from a behavioral check in open issue 20261216T192633Z-s3tables-3-net-new-causes-putrows-never-commits.md, which carries no wire replay key for this step.

Cause 6 of 6: the PutRows refusal for a channelId other than the default is reworded (fixture/step: s3tables-put-rows-opens-the-default-channel#task#7).
AWS: Smithy: PutRows (POST /tables/rows) takes channelId with default "default" (@length 1..64, pattern ^[a-z0-9-]+$) and models BadRequestException at HTTP 400. Recorded behavior: a write naming any other channel id is refused HTTP 400 with the message "The requested channel is not supported. Use the 'default' channel." — fixed text in its entirety, quoting the one supported channel id; it echoes no value from the request.
Emulator: status and class are right (400) but the message reads "Only the default channel is supported."
Why: the message is the only part of the refusal that tells a client what to do about it — AWS's wording names the channel id to use, the emulator's does not — and a client matching the documented sentence to retry on the default channel never matches it.
Fix: the s3tables state message constant for the unsupported-channel refusal, used by the PutRows handler.

Traces: s3tables-storage-lens-configuration-lifecycle#task#8 (Cause 1), #task#9 (Cause 2), #task#7 (Cause 3), #task#2 and #task#16 (Cause 4); s3tables-put-rows-opens-the-default-channel#task#4 (Cause 5), #task#7 (Cause 6).

## Evidence
Cause 1 — PutStorageLensConfiguration(storageLensId=<id>, storageLensConfiguration={id=<id>, isEnabled, advancedMetricsCategories, include={...}, exclude={...}}) (step task#8): expected HTTP 400 with an error body whose Message is "StorageLensConfiguration cannot have both include and exclude scopes set." and an x-amzn-errortype header; actual HTTP 200 with a storage-lens ARN and no message or errortype header at all (status: expected 400, got 200).

Cause 2 — GetStorageLensConfiguration(storageLensId=<id>) right after that put (step task#9): expected HTTP 200 whose storageLensConfiguration has NO exclude member; actual HTTP 200 with $.storageLensConfiguration.exclude = {"regions": ["<region>"]} present (unexpected_present, expected None).

Cause 3 — PutStorageLensConfiguration with storageLensId in the path differing from storageLensConfiguration.id (step task#7): expected HTTP 400 Message "The storageLensId path parameter does not match the id in the storageLensConfiguration body."; actual HTTP 400 Message "The storageLensId must match the id in the storage lens configuration."

Cause 4 — GetStorageLensConfiguration for an id with no configuration (step task#2, and again after delete at task#16): expected HTTP 404 NotFoundException Message "The specified Storage Lens configuration does not exist."; actual HTTP 404 NotFoundException Message "The specified storage lens configuration does not exist."

Cause 5 — GetChannel(tableArn=<table no rows have reached>) (step task#4): expected HTTP 404 NotFoundException Message "The request was rejected because the specified channel could not be found."; actual HTTP 404 NotFoundException Message "The specified channel does not exist."

Cause 6 — PutRows(tableArn=<table>, channelId=<non-default id>) (step task#7): expected HTTP 400 Message "The requested channel is not supported. Use the 'default' channel."; actual HTTP 400 Message "Only the default channel is supported."

## Steps to Reproduce
Replay fixtures s3tables-storage-lens-configuration-lifecycle (steps task#2, task#7, task#8, task#9, task#16) and s3tables-put-rows-opens-the-default-channel (steps task#4, task#7). Equivalently, by hand:
1) GetStorageLensConfiguration(storageLensId=<unused id>) — 404 with the lowercased "storage lens" message instead of "Storage Lens" (Cause 4).
2) PutStorageLensConfiguration(storageLensId="a", storageLensConfiguration.id="b") — 400 with the reworded mismatch message (Cause 3).
3) PutStorageLensConfiguration(storageLensId=<id>, configuration with include only) — accepted.
4) PutStorageLensConfiguration(storageLensId=<id>, same configuration but carrying BOTH include and exclude) — the emulator answers 200 instead of 400 "StorageLensConfiguration cannot have both include and exclude scopes set." (Cause 1).
5) GetStorageLensConfiguration(storageLensId=<id>) — the read-back now carries the exclude scope that the refused put should never have stored (Cause 2).
6) DeleteStorageLensConfiguration(storageLensId=<id>) then GetStorageLensConfiguration(storageLensId=<id>) — 404 with the lowercased message again (Cause 4).
7) Create a table bucket, namespace and table; GetChannel(tableArn=<table>) before any PutRows — 404 with "The specified channel does not exist." instead of "The request was rejected because the specified channel could not be found." (Cause 5).
8) PutRows(tableArn=<table>, channelId="not-default", payloadFormat=JSON, payload=<one row>) — 400 with "Only the default channel is supported." instead of "The requested channel is not supported. Use the 'default' channel." (Cause 6).
