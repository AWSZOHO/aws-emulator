Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-export-activation-jobs-complete
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-export-activation-jobs-complete
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents.Key
Issue-Related: 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: f1240dba0e63895d076a2ad2c6d7a35edc0c6034

# s3 ListObjectsV2 of an Omics read-set export destination reports CRC32 and a flattened export key

> _Note: this issue was identified against the code base at commit `f1240dba0e63895d076a2ad2c6d7a35edc0c6034`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
A ListObjectsV2 listing of the S3 bucket an Omics StartReadSetExportJob wrote its read-set files back to disagrees with the recording in two independent ways, both observed on the same HTTP 200 listing response. 2 causes, each with its fixture and step.

Cause 1 of 2: the exported object is written at a flattened key instead of the per-source export path layout.
AWS: StartReadSetExportJob writes each exported read-set source under the requested destination prefix in a nested, service-defined layout — '<prefix>/<readSetId>/<sourceName>/<originalFileName>', i.e. a directory per read set, then a directory per source member ('source1', 'source2'), then the base file name the read set's file was imported under. (Smithy: com.amazonaws.omics#StartReadSetExportJob input destination -> S3Destination @pattern ^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])/?((.{1,1024})/)?$ with sources -> ExportReadSetList; the key layout BELOW that prefix is not modelled, so it is recorded behavior only — the recording shows the exported object at '<prefix>/<readSetId>/source1/<importedFileName>'.) ListObjectsV2 then reports Contents.Key as the key the object is actually stored at (Smithy: com.amazonaws.s3#Object member Key, doc 'The name that you assign to an object').
Emulator: collapses the per-source directory into the file name and renames the file after the read set — it stores the export at '<prefix>/<readSetId>/<readSetName>_<sourceName>.fastq.gz', with no '<sourceName>/' path segment and not the imported file's own base name.
Why: a client that locates exported read-set files by listing the destination prefix and parsing the '<readSetId>/<source>/<file>' path — the only way to attribute an exported object to the read set and the source (source1 vs source2 of a paired-end read set) that produced it, and the way a downstream pipeline reconstructs the original FASTQ file names — finds no such key and cannot attribute or re-consume its export.
Fix: the Omics read-set export writer (the StartReadSetExportJob handler's object-write path), which must compose '<destination prefix>/<readSetId>/<sourceName>/<imported file base name>' per exported source; the S3 ListObjectsV2 handler itself is correct given the keys it holds.
Traces: omics-read-set-import-export-activation-jobs-complete#task#14.

Cause 2 of 2: the stored object's default checksum algorithm.
AWS: ListObjectsV2 reports Contents.ChecksumAlgorithm as the algorithm the object was stored with (Smithy: com.amazonaws.s3#Object member ChecksumAlgorithm -> ChecksumAlgorithmList, doc 'The algorithm that was used to create a checksum of the object'; enum com.amazonaws.s3#ChecksumAlgorithm admits CRC32, CRC32C, SHA1, SHA256, CRC64NVME, ...). For an object written without an explicit algorithm choice — which is the case for a service-written export object — that value is CRC64NVME, S3's current default full-object checksum algorithm. Recorded behavior only: the model does not state the default, and the recorded listing shows CRC64NVME.
Emulator: reports ChecksumAlgorithm 'CRC32'.
Why: a client that reads ChecksumAlgorithm to decide how to verify a subsequent download, or which checksum header to request on GetObject, selects the wrong algorithm and either skips verification or computes a digest S3 would never have produced.
Fix: the S3 object-store write path's default checksum-algorithm selection — an upload naming no algorithm must record CRC64NVME, which is then what the ListObjectsV2 serializer emits for Contents.ChecksumAlgorithm.
Traces: omics-read-set-import-export-activation-jobs-complete#task#14.

Related but not covering this step: open issues 20261213T015225Z-s3-listobjectsv2-of-a-dataset-export-destination-reports.md, 20261213T065958Z-s3-listobjectsv2-of-an-elasticache-serverless-snapshot-export.md and 20261209T190429Z-s3-listobjectsv2-reports-crc32-and-a-short-object.md report the same CRC32-vs-CRC64NVME default and flat-key shape on Personalize-, ElastiCache- and Glue-written objects; this Omics export listing is a distinct cluster the replay does not mark as owned. Open issue 20261213T073203Z-omics-getreadsetmetadata-names-imported-read-set-files-by.md covers the sibling naming defect on GetReadSetMetadata's s3Uri, not this export key.

## Evidence
omics-read-set-import-export-activation-jobs-complete#task#14, s3 ListObjectsV2, expected HTTP 200 / actual HTTP 200 (so the divergence is in the body, not the status).
Cause 1: $.ListBucketResult.Contents.Key expected '<prefix>/<readSetId>/<sourceName>/<importedFileName>' — recorded instance 'exported/3000000000/source1/flowcell9.fastq.gz' — got '<prefix>/<readSetId>/<readSetName>_<sourceName>.fastq.gz', recorded instance 'exported/3000000000/sim2real-probe-omics-fc9-22e78a6a_source1.fastq.gz'. The read-set id, the generated probe read-set name and the imported file name above are this recording's values filling the template; the requirement is the path layout — a '<sourceName>/' directory segment followed by the imported file's own base name, not a '<readSetName>_<sourceName>' flattening.
Cause 2: $.ListBucketResult.Contents.ChecksumAlgorithm expected 'CRC64NVME', got 'CRC32'. Both the fixed value and the member are requirements; nothing here is per-run.

## Steps to Reproduce
1. Replay trace set simparity-wire-aws-v1 and run fixture omics-read-set-import-export-activation-jobs-complete.
2. The fixture creates a sequence store, imports a read set from S3 (source file base name 'flowcell9.fastq.gz' as source1), waits for the import job to complete, then calls omics StartReadSetExportJob with a destination of s3://<bucket>/exported/ and that read set as its single source, and waits for the export job to complete.
3. At step task#14 it calls s3 ListObjectsV2 on the destination bucket. Compare Contents.Key and Contents.ChecksumAlgorithm with the recorded listing: the exported object is at a flattened '<readSetId>/<readSetName>_source1.fastq.gz' key instead of '<readSetId>/source1/flowcell9.fastq.gz', and ChecksumAlgorithm comes back CRC32 instead of CRC64NVME.
