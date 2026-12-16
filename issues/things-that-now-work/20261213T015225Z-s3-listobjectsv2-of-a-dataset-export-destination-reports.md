Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-dataset-export-job-of-imported-users
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-dataset-export-job-of-imported-users
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[*].ChecksumAlgorithm
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[*].ETag
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[*].Key
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[*].Size
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 635b34d1115014e0caeb9e0593fd1e0105611ddd

# s3 ListObjectsV2 of a dataset-export destination reports CRC32 and writes the export object at a flat key

> _Note: this issue was identified against the code base at commit `635b34d1115014e0caeb9e0593fd1e0105611ddd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
A ListObjectsV2 listing of the bucket a Personalize dataset-export job wrote back disagrees with the recording in two independent ways. Both are observed on the same listing response (both sides HTTP 200). 2 causes, each with its fixture and step.

Cause 1 of 2: the stored object's default checksum algorithm.
AWS: ListObjectsV2 reports Contents.ChecksumAlgorithm as the algorithm the object was stored with (Smithy: com.amazonaws.s3#Object member ChecksumAlgorithm -> ChecksumAlgorithmList, doc "The algorithm that was used to create a checksum of the object"; the enum com.amazonaws.s3#ChecksumAlgorithm admits CRC32, CRC32C, SHA1, SHA256, CRC64NVME, ...). For an object written without an explicit algorithm choice, that value is CRC64NVME, S3's current default full-object checksum algorithm - recorded behavior only, since the model does not state the default: the recording shows CRC64NVME on EVERY object in the listing, both the service-written export part and the zero-byte sentinel the fixture itself put.
Emulator: reports ChecksumAlgorithm 'CRC32' for every object in the listing.
Why: a client that reads ChecksumAlgorithm to decide how to verify a subsequent download (or which checksum header to request) selects the wrong algorithm and either skips verification or computes a digest S3 would not have produced.
Fix: the S3 object-store write path's default checksum-algorithm selection - when a PUT/upload names no algorithm, the stored object must record CRC64NVME, which is then what the ListObjectsV2 serializer emits for Contents.ChecksumAlgorithm.
Traces: personalize-dataset-export-job-of-imported-users#task#17.

Cause 2 of 2: the dataset-export job's output object is written at a flat key instead of the export path layout, so the listing's key set and its ordering are wrong.
AWS: a dataset export job writes its CSV under the configured jobOutput.s3DataDestination prefix using a nested, service-defined layout - prefix + "AMZN_Personalize/<datasetGroupArn>/<datasetArn>/<jobName>/<yyyy-MM-dd>/part-00000-<uuid>-c000.csv" (Smithy: CreateDatasetExportJob input jobOutput -> DatasetExportJobOutput.s3DataDestination required; the exact layout is recorded behavior only - the model states only that an output destination exists). ListObjectsV2 then returns Contents in ascending UTF-8 binary order of Key, which places the 'AMZN_Personalize/...' entry before a sibling key beginning with '_' (0x41 < 0x5F), and each entry's ETag and Size are those of the object actually stored at that key.
Emulator: writes the export output at a single flat key under the prefix, named after the job ('<prefix>/<jobName>.csv'), with no AMZN_Personalize/<dataset-group ARN>/<dataset ARN>/<jobName>/<date>/part-NNNNN-... segments at all. Because that key sorts after the fixture's '_'-prefixed sentinel object, the two Contents entries come back in the opposite order, and the per-entry ETag and Size therefore belong to the other object (the zero-byte sentinel's ETag/Size appear where the CSV's were recorded and vice versa).
Why: a client that locates export output by listing the destination prefix and parsing the documented AMZN_Personalize/<dataset-group>/<dataset>/<job>/<date>/ path - the only way to attribute an object to the dataset, dataset group and run date that produced it - finds no such key and cannot discover its export at all; code that reads Contents positionally from a prefix listing also reads the wrong object's size and ETag.
Fix: the Personalize CreateDatasetExportJob output writer must compose the export key with the AMZN_Personalize/<datasetGroupArn>/<datasetArn>/<jobName>/<date>/part-... layout under the requested s3DataDestination prefix; the S3 ListObjectsV2 handler's ordering is correct given the keys it holds, so no change is needed there once the keys are right.
Traces: personalize-dataset-export-job-of-imported-users#task#17.

Related but not covering this: open issue 20261209T190429Z-s3-listobjectsv2-reports-crc32-and-a-short-object.md reports the same CRC32-vs-CRC64NVME default on a Glue-written object; this step is a distinct cluster the replay does not mark as owned, and cause 2 is not in that issue at all.

## Evidence
personalize-dataset-export-job-of-imported-users#task#17, ListObjectsV2, expected 200 / actual 200.
Cause 1: $.ListBucketResult.Contents[0].ChecksumAlgorithm expected 'CRC64NVME', got 'CRC32'; $.ListBucketResult.Contents[1].ChecksumAlgorithm expected 'CRC64NVME', got 'CRC32'.
Cause 2: $.ListBucketResult.Contents[0].Key expected 'export/AMZN_Personalize/<datasetGroupArn>/<datasetArn>/<jobName>/<yyyy-MM-dd>/part-00000-<uuid>-c000.csv' (recorded instance: 'export/AMZN_Personalize/arn:aws:personalize:us-west-2:000000000000:dataset-group-.../arn:aws:personalize:us-west-2:000000000000:dataset-...-USERS/<jobName>/0000-00-00/part-00000-00000000-0000-0000-0000-000000000000-c000.csv'), got 'export/_CHECK'; $.ListBucketResult.Contents[1].Key expected 'export/_CHECK', got 'export/<jobName>.csv'. Consequently $.ListBucketResult.Contents[0].Size expected '348' got '0', $.ListBucketResult.Contents[1].Size expected '0' got '348', and $.ListBucketResult.Contents[1].ETag expected the empty-object ETag '"d41d8cd98f00b204e9800998ecf8427e"' got the CSV's ETag. The ARNs, job name, uuid and date above are this recording's values filling the template, not requirements; the required part is the segment layout and the resulting ascending-binary key order.

## Steps to Reproduce
1. Replay trace set simparity-wire-aws-v1 and run fixture personalize-dataset-export-job-of-imported-users.
2. The fixture imports a USERS dataset, runs CreateDatasetExportJob with an s3DataDestination of s3://<bucket>/export/, and puts a zero-byte sentinel object at 'export/_CHECK'.
3. At step task#17 it calls ListObjectsV2 on that bucket with prefix 'export/'. Compare Contents[*].Key, Size, ETag and ChecksumAlgorithm with the recorded listing: the export CSV is at a flat 'export/<jobName>.csv' key instead of the AMZN_Personalize/... path, the two entries come back in the opposite order, and both report ChecksumAlgorithm CRC32 instead of CRC64NVME.
