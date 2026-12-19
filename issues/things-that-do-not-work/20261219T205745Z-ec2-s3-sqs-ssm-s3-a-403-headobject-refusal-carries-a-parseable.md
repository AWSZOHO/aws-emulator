Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure
Issue-Key: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure|_assert_denied_job_leaves_nothing#7|AssertionError|assert man["head_error_code"] == "403", (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# s3: a 403 HeadObject refusal carries a parseable error body, so clients see AccessDenied where AWS gives a bare 403

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
Cause 1 of 1: the emulator answers a refused HeadObject with an error document, so an SDK reports the error code `AccessDenied` where AWS can only report the bare status.

AWS: HeadObject is an HTTP HEAD, so its response has NO body by definition; a refusal is the status line alone. Smithy: HeadObject's response carries only headers (no payload), and the S3 documentation states HEAD requests return no body, so an error code cannot be transported. Every AWS SDK therefore surfaces a refused HeadObject as the HTTP status — "403" — and not as a named S3 error code, even though the same refusal on GetObject carries `<Error><Code>AccessDenied</Code>...` in its body.

Emulator: the in-guest client reading the same refused key through HeadObject obtained the error code `AccessDenied`, which can only come from a response body (or an error-code header) the emulator added to a HEAD reply.

Why: a client cannot rely on HEAD/GET asymmetry — code that distinguishes "I was refused and know why" (GET, with a code) from "I was refused and all I have is a status" (HEAD) behaves differently against the emulator, and any client parsing the unexpected HEAD body may break.

Fix: the S3 response serializer for HEAD-bound operations (HeadObject/HeadBucket) — a refusal must emit the status and headers only, with no error document and no error-code payload.

Traces: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure.

## Evidence
Expected: HeadObject on a key the caller may not read surfaces as a bare 403 — the manifest field head_error_code == "403" because the response has no body to carry an error code.
Actual: AssertionError: "HeadObject on the same refused key must surface as a bare 403 -- it has no response body to carry an error code; the guest saw 'AccessDenied'" (check line 339).

## Steps to Reproduce
1. Upload a multipart object and deny the reading principal s3:GetObject on its key (bucket policy).
2. From that principal, call GetObject (expect a body-borne AccessDenied) and HeadObject on the same key.
3. Inspect the HeadObject failure: the emulator yields the code 'AccessDenied'; AWS yields only the HTTP status 403.
