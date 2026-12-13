Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-export-activation-jobs-complete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-export-activation-jobs-complete omics-read-set-import-from-own-bucket-completes
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetReadSetMetadata|2xx->2xx|$.files.source1.s3Access.s3Uri
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: d5dbfef25d1e6586334a8442d899176799f99da0

# omics GetReadSetMetadata names imported read-set files by read-set instead of source file

> _Note: this issue was identified against the code base at commit `d5dbfef25d1e6586334a8442d899176799f99da0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReadSetMetadata

## Description
Cause 1 of 1: the S3 URI GetReadSetMetadata reports for an imported read-set file ends in a name the emulator synthesizes from the read set, not the name of the file that was imported.
AWS: Smithy GetReadSetMetadata output files (ReadSetFiles) -> source1/source2/index (FileInformation) -> s3Access (ReadSetS3Access) -> s3Uri (S3Uri, pattern ^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])/(.{1,1024})$). Recorded behavior for the key layout: AWS addresses the sequence store's access-point alias bucket and the object key is <accountId>/sequenceStore/<storeId>/readSet/<readSetId>/<name of the imported source file>, i.e. the final segment is the base name of the S3 object the import job read (here the imported FASTQ's own file name), not a name derived from the read set's name.
Emulator: returns that same key layout but with the final segment synthesized as '<readSetName>_source1.fastq.gz', discarding the imported file's name. (The access-point alias segment of the bucket host also differs, but that alias is a generated per-environment value and is not part of the requirement.)
Why: a client that follows files.source1.s3Access.s3Uri expects the object it imported, and anything that correlates the store's objects back to the source files it submitted (or lists the store prefix and matches names) resolves to a key that does not describe the imported file; the name AWS reports is the only link back to the import source.
Fix: the read-set import path's object-key construction and the GetReadSetMetadata serializer that reports s3Access.s3Uri — carry the imported source file's base name onto the stored read-set file instead of deriving the last key segment from the read-set name.
Traces: omics-read-set-import-export-activation-jobs-complete#task#9 (same cluster also at omics-read-set-import-from-own-bucket-completes#task#8).

## Evidence
GetReadSetMetadata 200 -> 200, $.files.source1.s3Access.s3Uri value_mismatch — expected 's3://<alias-bucket>/<accountId>/sequenceStore/<storeId>/readSet/<readSetId>/flowcell9.fastq.gz' (recorded: s3://000000000000-7630144-kchmkoqt7mbxa6kdki5ow8b9ugf1husw2b-s3alias/000000000000/sequenceStore/1000000000/readSet/3000000000/flowcell9.fastq.gz), got 's3://000000000000-1000000000-wprvvyx6shdcbsuatq46i30erhseqab-s3alias/000000000000/sequenceStore/1000000000/readSet/3000000000/sim2real-probe-omics-fc9-5f7b6867_source1.fastq.gz'. The account id, store id, read-set id and the alias bucket's random component are per-run values; the diverging requirement is the final key segment, which must be the imported source file's base name ('flowcell9.fastq.gz' in this recording) rather than '<readSetName>_source1.fastq.gz'.

## Steps to Reproduce
1. Replay omics-read-set-import-export-activation-jobs-complete up to task#9: a read set is imported from an S3 object whose file name differs from the read set's name, then GetReadSetMetadata is called for the resulting read set.
2. Inspect files.source1.s3Access.s3Uri in the 200 body — its last path segment is '<readSetName>_source1.fastq.gz' instead of the imported object's file name.
3. The same divergence appears at omics-read-set-import-from-own-bucket-completes#task#8.
