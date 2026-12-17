Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__cloudfront-keyvaluestore__s3.import-source-loads-every-pair-of-the-s3-file-into-the-new-store cloudfront__cloudfront-keyvaluestore__s3.reimport-into-an-existing-store-name-rejected-and-its-pairs-kept
Issue-Key: cloudfront|CreateKeyValueStore|NotImplemented
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# cloudfront-keyvaluestore: CreateKeyValueStore with an ImportSource answers NotImplemented and loads no pairs

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyValueStore

## Description
Cause 1 of 1: CreateKeyValueStore refuses outright whenever the request carries an `ImportSource`.
AWS: recorded behavior only — CreateKeyValueStore with `ImportSource: {SourceType: S3, SourceARN: arn:aws:s3:::<bucket>/<key>}` succeeds, the store becomes READY, and every key/value pair of the named JSON object is loaded into it, so a subsequent GetKey/ListKeys over the store's data-plane ARN serves exactly those pairs. Re-importing into a name that already exists is refused as a duplicate while the existing store keeps its pairs; importing the same file into a NEW store loads the replacement contents.
Emulator: the call fails with HTTP error code `NotImplemented` and the message `CreateKeyValueStore with an ImportSource (S3 arn:aws:s3:::<bucket>/<key>) is not implemented in this emulator: the source object's contents are not loaded into the key value store`. The store is never created, so neither the load nor the duplicate-name refusal can happen.
Why: a CloudFront Function that reads configuration out of a key-value store seeded from S3 — the documented bootstrap path for KVS — has no way to be populated; every lookup misses.
Fix: CreateKeyValueStore's handler — fetch the ImportSource object, parse its pairs and seed the new store's state; then the duplicate-name refusal on re-import.
Traces: the two checks below. The related open issue 20261117T143723Z-cloudfront-cloudfront-keyvaluestore-s3-the-cloudfront-keyvaluestore-data.md concerns the KVS data plane reached through the edge, not the ImportSource load, and does not carry these two replay keys.

## Evidence
Both checks: `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateKeyValueStore operation: CreateKeyValueStore with an ImportSource (S3 arn:aws:s3:::<bucket>/pairs/seed.json) is not implemented in this emulator: the source object's contents are not loaded into the key value store`.
Expected: HTTP 200/202 from CreateKeyValueStore, the store reaching READY, and GetKey returning each pair of the seed file (e.g. `GetKey(Key='greeting')` serving the seed's value). For the re-import check, expected: the second CreateKeyValueStore on the same store NAME refused while the first store's pairs are kept.

## Steps to Reproduce
1. Put a JSON object of key/value pairs at `s3://<bucket>/pairs/seed.json`.
2. Call CreateKeyValueStore(Name=<name>, ImportSource={SourceType: 'S3', SourceARN: 'arn:aws:s3:::<bucket>/pairs/seed.json'}) — the call is refused with NotImplemented.
3. (Blocked) wait for READY and GetKey each seeded key; (blocked) re-run CreateKeyValueStore with the same Name and a different source file and confirm the duplicate-name refusal.
