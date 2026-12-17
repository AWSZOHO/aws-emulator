Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-calculation-run-read-and-stop-terminal
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-calculation-run-read-and-stop-terminal
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-crc64nvme
Issue-Related: 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# s3: a stored Athena calculation-result object is served as text/plain instead of application/octet-stream

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
One net-new cause.
AWS (recorded behavior; S3 echoes the Content-Type the object was stored with): the calculation result/stdout object that Athena writes for a Spark calculation is stored with Content-Type 'application/octet-stream', so GetObject answers 200 with that content-type header, and the checksum header (x-amz-checksum-crc64nvme) is the CRC64NVME of the stored bytes.
Emulator: GetObject answers 200 but with Content-Type 'text/plain', and the CRC64NVME header differs because the stored bytes differ from the recorded calculation output. (The checksum VALUE itself is derived from the body and is not a requirement in its own right; it is evidence that the object's bytes, as well as its content-type, are not what Athena stores.)
Why: a client reading a calculation result branches on Content-Type — an 'application/octet-stream' payload handed over as 'text/plain' is decoded as text (and may be re-encoded or line-ending-normalized by HTTP tooling), and a client verifying the checksum against the bytes AWS stored mismatches.
Fix: the content-type the Athena calculation-result writer puts on the object it PUTs into the result bucket (and the bytes it writes), as served back by S3's GetObject response headers.
Traces: athena-spark-calculation-run-read-and-stop-terminal#task#10

## Evidence
GetObject at athena-spark-calculation-run-read-and-stop-terminal#task#10, status 200 as expected: $headers.content-type expected 'application/octet-stream' | got 'text/plain'; $headers.x-amz-checksum-crc64nvme expected 'VDfwaVmhxaA=' | got '5uIHzTP93N0=' (the body bytes differ from the recorded calculation output).

## Steps to Reproduce
1. StartSession on a Spark-enabled workgroup, StartCalculationExecution with a code block that prints output, and wait for COMPLETED.
2. Read the calculation's result/stdout S3 URI from GetCalculationExecution.
3. GetObject on that key and inspect the Content-Type response header (expect application/octet-stream) and the body against the recorded calculation output.
