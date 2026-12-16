Issue-Source: trace-sweep-divergence
Issue-Trace: textract-document-insights-job-start-and-status
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-document-insights-job-start-and-status textract-sync-text-detection-and-document-analysis
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|GetDocumentInsights|2xx->2xx|$.OutputConfiguration.S3Uri
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].BlockType
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].EntityTypes[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.RotationAngle
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*].Type
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Text
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].TextType
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# Textract document results diverge: insights output URI is the request prefix and AnalyzeDocument blocks are garbled

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDocumentInsights

## Description
Two divergences in what Textract reports about a processed document: where an insights job's results live, and what the synchronous analyzer says is on the page.

Cause 1 of 2: GetDocumentInsights reports the request's output prefix instead of the job's result location.
AWS: Smithy: GetDocumentInsightsResponse$OutputConfiguration is an OutputConfiguration whose required member S3Uri is documented "The Amazon S3 URI where the analysis results are written" (@length 1..1024, pattern ^s3://[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9](/.*)?$), and the structure is "The Amazon S3 location where the results of a document insights job are written". AWS therefore reports the location of THIS job's written results, not the destination prefix the caller supplied: the recorded value is the submitted bucket and prefix extended with the job's own id and the metadata object name, i.e. s3://<output-bucket>/<output-prefix>/<jobId>/job_metadata.json (fixed structure; the bucket, prefix and job id are values from the StartDocumentInsights request and from the job the emulator minted).
Emulator: reports the submitted prefix verbatim — s3://<output-bucket>/<output-prefix> — because the job record stores the caller's URI as InsightsJobRecord.output_s3_uri (services/service-com-amazonaws-textract-textract/src/state/insights.rs:606) and GetDocumentInsights echoes it.
Why: a client reads OutputConfiguration.S3Uri to fetch its results; pointed at the bare prefix it fetches a key that does not exist (see the companion s3 GetObject divergence at this fixture's task#6) instead of the job metadata, so no result is ever retrieved.
Fix: the insights job state plus GetDocumentInsights' output serializer — the record must carry the location the job's output was written to (prefix + job id + job_metadata.json), and the read must report that.
Traces: textract-document-insights-job-start-and-status#task#5.

Cause 2 of 2: AnalyzeDocument returns garbled text and an incomplete KEY/VALUE block set for a form page.
AWS: Smithy: AnalyzeDocument "[a]nalyzes an input document for relationships between detected items" and returns Blocks; a FORMS analysis of a page reading 'Account Number: 48213' yields LINE text exactly as drawn ('Account Number: 48213'), one WORD block per whitespace-separated token with punctuation preserved ('Account', 'Number:', '48213', each BlockType WORD with TextType PRINTED and a Geometry carrying RotationAngle), and a KEY_VALUE_SET pair: the KEY block carries EntityTypes ['KEY'] with TWO relationships — Type VALUE naming the value block and Type CHILD naming its own word blocks — and a second KEY_VALUE_SET block with EntityTypes ['VALUE'] and a CHILD relationship naming the value's word block.
Emulator: the LINE text comes back as 'AccounlNumber 48213' (a 't' read as 'l', the space and the colon dropped), the word segmentation is wrong ('AccounlNumber', '48213' instead of three tokens), the block that should be a WORD is emitted as a KEY_VALUE_SET with no Text/TextType and no Geometry.RotationAngle, the KEY block's EntityTypes is ['VALUE'] instead of ['KEY'] and carries only a CHILD relationship (the VALUE relationship is missing), and the paired VALUE KEY_VALUE_SET block is absent entirely.
Why: a client doing form extraction cannot find the key, cannot follow a key to its value, and reads a corrupted field name — the entire FORMS feature returns unusable data. (Related open issues report the same text-recognition fault on DetectDocumentText: 20261212T123735Z-textract-detectdocumenttext-document-s3object-source-misreads-the-submitted.md and 20261215T024552Z-textract-detectdocumenttext-inline-document-bytes-merges-two-adjacent.md; neither covers AnalyzeDocument or the KEY_VALUE_SET structure, so this cause is net-new.)
Fix: AnalyzeDocument's handler — the page-to-blocks synthesis: tokenize the recognized line on whitespace keeping punctuation, emit a WORD block per token with TextType and Geometry.RotationAngle, and build the KEY_VALUE_SET pair so the KEY block carries both a VALUE and a CHILD relationship and the VALUE block exists with its own CHILD relationship.
Traces: textract-sync-text-detection-and-document-analysis#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator — status 200 in both cases:
- GetDocumentInsights (textract-document-insights-job-start-and-status#task#5): $.OutputConfiguration.S3Uri expected 's3://sim2real-probe-textract-txi-94306943/out/99e9fd6ee333fd7860b7fc71c9389938/job_metadata.json', got 's3://sim2real-probe-textract-txi-94306943/out' (the bucket, prefix 'out' and job id are this run's values; the requirement is prefix + job id + job_metadata.json).
- AnalyzeDocument (textract-sync-text-detection-and-document-analysis#task#2): $.Blocks[1].Text expected 'Account Number: 48213', got 'AccounlNumber 48213'; $.Blocks[2].Text expected 'Account', got 'AccounlNumber'; $.Blocks[3].Text expected 'Number:', got '48213'; $.Blocks[4].BlockType expected 'WORD', got 'KEY_VALUE_SET' with $.Blocks[4].Text ('48213'), $.Blocks[4].TextType ('PRINTED') and $.Blocks[4].Geometry.RotationAngle (0.0) all missing; $.Blocks[5].EntityTypes[0] expected 'KEY', got 'VALUE'; $.Blocks[5].Relationships[0].Type expected 'VALUE', got 'CHILD' and $.Blocks[5].Relationships[1] (the CHILD relationship) missing; $.Blocks[6] (the paired EntityTypes ['VALUE'] KEY_VALUE_SET block with its CHILD relationship) missing entirely.
Code: services/service-com-amazonaws-textract-textract/src/state/insights.rs:604-606 (output_s3_uri stored as supplied).

## Steps to Reproduce
1. Replay textract-document-insights-job-start-and-status: step task#3/task#4 start a document insights job with an S3 output prefix, then step task#5 calls GetDocumentInsights — OutputConfiguration.S3Uri comes back as the bare submitted prefix rather than the job's job_metadata.json location.
2. Replay textract-sync-text-detection-and-document-analysis step task#2 (AnalyzeDocument with FORMS on a page reading 'Account Number: 48213') and compare the Blocks array: the LINE text, the WORD segmentation and the KEY_VALUE_SET KEY/VALUE pair all diverge.
