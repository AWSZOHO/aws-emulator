Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.prompt-from-absent-object-rejected
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.prompt-from-absent-object-rejected|run#33|AssertionError|assert fmt == (7, 1, 8000, 8000, 1, 8), (
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 0228b1da102430cf85c85d2758b14e496b64a690

# connect: CreatePrompt stores the source object verbatim, so GetPromptFile's URL serves the caller's original WAV encoding instead of the 8 kHz mono 8-bit mu-law prompt file AWS produces

> _Note: this issue was identified against the code base at commit `0228b1da102430cf85c85d2758b14e496b64a690`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPromptFile

## Description
This issue carries 1 net-new root cause in the connect crate.

Note on existing issues: the open issue "connect: prompt and quick-connect lifecycle reads survive delete, and conflict/timestamp fidelity diverges" (20261213T045029Z-connect-prompt-and-quick-connect-lifecycle-reads-survive.md) covers the prompt resource's DELETE observability, the CreatePrompt duplicate-name message and the LastModifiedTime serialization. It says nothing about the CONTENT served at the prompt's presigned URL, which is what this cause is about; the replay reports this check as unowned.

Cause 1 of 1 — the audio served at the GetPromptFile presigned URL is the uploaded source file, not a prompt file in Amazon Connect's prompt audio format.

AWS: recorded behavior only — the Smithy model describes the control-plane surface and nothing about audio encoding. Smithy: CreatePrompt -> PUT /prompts/{InstanceId} with required S3Uri (@length 1..2000, pattern ^s3://\S+/.+|https://\S+\.s3\.\S+\.amazonaws\.com/\S+$) returning {PromptId, PromptARN}; GetPromptFile -> GET /prompts/{InstanceId}/{PromptId}/file returning {PromptPresignedUrl (@length 1..2000), LastModifiedTime, LastModifiedRegion}. The model is silent on the file's bytes, so the requirement here comes from the recording: Amazon Connect INGESTS the object named by S3Uri and stores the prompt in its own telephony audio format, and the object fetched from PromptPresignedUrl is a RIFF/WAVE file whose `fmt ` chunk reads (wFormatTag, nChannels, nSamplesPerSec, nAvgBytesPerSec, nBlockAlign, wBitsPerSample) = (7, 1, 8000, 8000, 1, 8) — WAVE_FORMAT_MULAW, 8 kHz mono 8-bit G.711 mu-law — regardless of the encoding of the source object. The `data` chunk holds one mu-law code per source sample (same sample count as the source for an 8 kHz mono source), each code being the G.711 mu-law encoding of that source sample widened to 16-bit linear. The format tuple (7, 1, 8000, 8000, 1, 8) is the fixed requirement; the sample COUNT and the particular code values are functions of the object the request's S3Uri named, not constants of the template.

Emulator: the served file is the source object returned byte-for-byte. For a source uploaded as 8 kHz mono 8-bit unsigned PCM, the presigned URL answers 200 with a RIFF/WAVE file whose `fmt ` chunk reads (1, 1, 8000, 8000, 1, 8) — wFormatTag 1 (WAVE_FORMAT_PCM) where AWS emits 7 (WAVE_FORMAT_MULAW) — and whose `data` chunk still holds the raw PCM sample bytes rather than their mu-law codes. Everything else about the response is right: GetPromptFile answers 200, announces a URL, and the GET of that URL answers 200. The handler (services/service-com-amazonaws-connect-amazonconnectservice/src/ops/get_prompt_file.rs, lines 173-197) reads back `prompt.s3_uri` as stored by CreatePrompt and hands it to `crate::state::prompt_file_url`, so no conversion step exists on either the write or the read path.

Why: a client that fetches the prompt file and feeds it to anything that cares about telephony audio — a codec, a player pinned to G.711, a validator asserting Connect's documented prompt format, or a pipeline that re-uploads the retrieved prompt — gets a stream in the wrong encoding with no indication of it. Because the wFormatTag still correctly describes the bytes present, the mis-encoding is silent: the file parses, and only playback or a format assertion reveals it. Code that trusts Connect to normalize source audio (the reason Connect ingests rather than links the object) breaks against the emulator while passing against AWS, and conversely a test that uploads an already-mu-law source will pass here for the wrong reason.

Fix: the connect crate's CreatePrompt handler / the prompt state it writes — the prompt should be stored as an ingested, converted artifact in Connect's prompt format (8 kHz mono 8-bit mu-law) at create time, rather than as a pointer to the untouched source object — together with GetPromptFile's URL-announcing path, which must serve that stored artifact instead of re-announcing the source location.

Traces: behavioral check connect.prompt-from-absent-object-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### connect` (emulator up; 4/6 connect checks passed).

[mismatch] connect.prompt-from-absent-object-rejected
  File "check_connect_prompt_from_absent_object_rejected.py", line 186, in run
    assert fmt == (7, 1, 8000, 8000, 1, 8), (
  AssertionError: (format, channels, rate, byte rate, block align, bits) of the served file were (1, 1, 8000, 8000, 1, 8), expected 8 kHz mono 8-bit mu-law (7, 1, 8000, 8000, 1, 8)

What the check did before that assertion (all of it passed):
  - S3 PutObject of Key "hold.wav", Body = an 8 kHz mono 8-bit unsigned PCM WAV whose `fmt ` chunk is struct.pack("<HHIIHH", 1, 1, 8000, 8000, 1, 8) and whose 4096-byte `data` chunk is one constant sample value repeated.
  - CreatePrompt(InstanceId, Name, Description="hold tone", S3Uri=s3://<bucket>/hold.wav, Tags=...) -> 200, PromptId a UUID, PromptARN = <instance ARN>/prompt/<PromptId>.
  - DescribePrompt and ListPrompts agree on the name/description/id.
  - GetPromptFile(InstanceId, PromptId) -> 200 with PromptPresignedUrl; GET of that URL -> 200.

Expected vs actual for the served body:
  `fmt ` chunk (wFormatTag, nChannels, nSamplesPerSec, nAvgBytesPerSec, nBlockAlign, wBitsPerSample):
    expected (7, 1, 8000, 8000, 1, 8)   # WAVE_FORMAT_MULAW
    actual   (1, 1, 8000, 8000, 1, 8)   # WAVE_FORMAT_PCM — the source object's own header
  `data` chunk: AWS serves the mu-law code of each source sample; the emulator serves the
  source PCM bytes unchanged. The check's follow-on assertion on the sample values
  (set(data) == {mulaw(source_sample)}) has the same single root cause and is not reached
  because the format assertion fails first.

The divergence is the ENCODING of the served file, not its length, its URL, its host/port or any per-run id — the sample count matches the source in both cases.

Model basis (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json): GetPromptFile -> GET /prompts/{InstanceId}/{PromptId}/file, output {PromptPresignedUrl, LastModifiedTime, LastModifiedRegion}; CreatePrompt -> PUT /prompts/{InstanceId}, required InstanceId/Name/S3Uri. Neither shape constrains the audio bytes, hence "recorded behavior only" for the format requirement.

Emulator code: services/service-com-amazonaws-connect-amazonconnectservice/src/ops/get_prompt_file.rs lines 173-197 — reads `prompt.s3_uri` from the store and returns `crate::state::prompt_file_url(ctx, &s3_uri)`; no ingestion or transcoding on either the create or the read path.

## Steps to Reproduce
1. CreateBucket(<bucket>), then PutObject(Bucket=<bucket>, Key=hold.wav, ContentType=audio/wav, Body=<an 8 kHz mono 8-bit unsigned PCM RIFF/WAVE file: `fmt ` chunk = (1, 1, 8000, 8000, 1, 8), `data` chunk = a constant sample byte repeated N times>).
2. CreateInstance(IdentityManagementType=CONNECT_MANAGED, ...) and poll DescribeInstance until InstanceStatus leaves CREATION_IN_PROGRESS.
3. CreatePrompt(InstanceId=<id>, Name=<n>, Description="hold tone", S3Uri=s3://<bucket>/hold.wav) -> 200 {PromptId, PromptARN}.
4. GetPromptFile(InstanceId=<id>, PromptId=<PromptId>) -> 200; take PromptPresignedUrl.
5. HTTP GET that URL -> 200. Parse the RIFF/WAVE sub-chunks of the body and unpack the first 16 bytes of the `fmt ` chunk as "<HHIIHH".
   Expect (7, 1, 8000, 8000, 1, 8) — WAVE_FORMAT_MULAW, 8 kHz mono 8-bit mu-law.
   Observe (1, 1, 8000, 8000, 1, 8) — the source object's WAVE_FORMAT_PCM header, served unchanged.
6. Compare the `data` chunk against the G.711 mu-law encoding of the uploaded samples: AWS serves the mu-law codes, the emulator serves the original PCM bytes.
