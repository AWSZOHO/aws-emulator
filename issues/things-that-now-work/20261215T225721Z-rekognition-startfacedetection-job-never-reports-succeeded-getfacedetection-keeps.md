Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result|_finished#13|AssertionError|raise AssertionError(f"face detection job unfinished after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService
Issue-Commit: 7a0d8374249cce4a5c74563094c3517d78ea40de

# Rekognition StartFaceDetection job never reports SUCCEEDED: GetFaceDetection keeps answering IN_PROGRESS for a stored H.264 clip

> _Note: this issue was identified against the code base at commit `7a0d8374249cce4a5c74563094c3517d78ea40de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFaceDetection

## Description
Cause 1 of 1: a face-detection job started over a small stored H.264 clip is never observed reaching a terminal status, so GetFaceDetection keeps answering JobStatus=IN_PROGRESS and never serves the Faces array the operation is documented to report. Failing check: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result.

AWS: Smithy model for this service (services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model/com-amazonaws-rekognition-rekognitionservice.json) — StartFaceDetection "starts asynchronous detection of faces in a stored video" and returns a JobId; GetFaceDetection.JobStatus is VideoJobStatus (one of FAILED | IN_PROGRESS | SUCCEEDED) and a job that completes "returns an array of detected faces (Faces) sorted by the time the faces were detected", with VideoMetadata reported on every page. AWS moves an asynchronous stored-video job out of IN_PROGRESS within a bounded time proportional to the media's length (a few seconds of video completes in seconds, not minutes), and a completed analysis of a clip containing a face reports at least one FaceDetection per sampled frame. The recording shows the check polling GetFaceDetection and receiving IN_PROGRESS; no refusal and no non-2xx was returned.

Emulator: GetFaceDetection answered JobStatus="IN_PROGRESS" for the job StartFaceDetection minted over the bundled 3-second 320x180 H.264 clip (deployments/face.mp4, uploaded to the emulator's S3 as input/face-clip.mp4), and the check's entire polling window was consumed before the job was ever seen in a terminal status — the suite reports `AssertionError: face detection job unfinished after -30s`, i.e. by the time the first GetFaceDetection answered, the whole check budget had already been spent on the preceding emulator calls (CreateBucket, PutBucketTagging, PutObject, StartFaceDetection) and the remaining poll budget was negative. The job therefore never produced Faces, no NextToken walk was exercised, and the one-result-per-page pagination contract of this operation went unverified.

Hypothesis (neither the model nor the recording states this; given only to point at the component): state/video_jobs.rs computes JobStatus from BOTH the COMPLETION_SPAN clock AND `Measured::has_landed()`, and state/video_analysis.rs lands the measurement from a `tokio::task::spawn_blocking` task that runs `video_media::measured_bytes`. If that measurement never lands — because the H.264 decode of this clip does not finish, because MAX_ANALYSIS_TIME (20 s) is only checked between frames and so does not bound a stall inside one decode, or because the blocking task is starved — the job stays IN_PROGRESS for as long as the store remembers it, which is exactly what was observed. The same mechanism also explains the time the preceding calls took if the start path ended up waiting on that work.

Why: a client that follows the documented poll loop (StartFaceDetection, then GetFaceDetection until JobStatus leaves IN_PROGRESS) never terminates against this emulator for stored-video face detection. It never receives Faces, VideoMetadata or a NextToken, so neither the results nor the pagination of GetFaceDetection can be used at all; every job also keeps occupying a slot of the MAX_CONCURRENT_JOBS ceiling, so after 20 starts further StartFaceDetection calls are refused with LimitExceededException that AWS would accept.

Fix: the stored-video analysis state and the StartFaceDetection start path — the measurement landing in services/service-com-amazonaws-rekognition-rekognitionservice/src/state/video_analysis.rs and the status rule in .../src/state/video_jobs.rs, plus the measurement itself in .../src/state/video_media.rs. A job must reach SUCCEEDED within a bounded span whatever the decode does (the module already documents that a measurement which did not complete lands as one that measured nothing), and the start must answer promptly so the caller's own poll budget is not consumed by it.

Traces: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result (the clip is shipped with the check, so no external media or tool is involved). Related open issues that do NOT cover this (they are about detection CONTENT, not job completion): 20261127T000000Z-rekognition-detectlabels-names-no-real-world-entity-of-a-photograph.md and 20261125T185721Z-rekognition-celebrity-recognition-answers-from-a-synthetic-seeded.md.

## Evidence
Expected (AWS): StartFaceDetection returns a JobId; a GetFaceDetection poll loop over a 3 s stored H.264 clip observes JobStatus leave IN_PROGRESS and reach SUCCEEDED within seconds, the full page carries several FaceDetection entries sorted ascending by Timestamp with no NextToken, and a MaxResults=1 walk yields exactly the same detections one per page.

Actual (emulator): every GetFaceDetection answer observed carried JobStatus="IN_PROGRESS" with no Faces and no VideoMetadata; the job was never seen in a terminal status and the check aborted with `AssertionError: face detection job unfinished after -30s` — the poll budget `min(600.0, ctx.time_left() - 90.0)` was already negative when the first poll returned, so the emulator had consumed the check's whole window across CreateBucket / PutBucketTagging / PutObject / StartFaceDetection without the job ever completing. No error code and no non-2xx status was returned; the divergence is the status value and the missing results, not a refusal.

## Steps to Reproduce
1. Boot the emulator and point boto3 at it.
2. s3.create_bucket(Bucket=<b>) (with CreateBucketConfiguration.LocationConstraint outside us-east-1), then s3.put_object(Bucket=<b>, Key='input/face-clip.mp4', Body=<the 3 s H.264 clip shipped with the check>).
3. job_id = rekognition.start_face_detection(Video={'S3Object': {'Bucket': <b>, 'Name': 'input/face-clip.mp4'}})['JobId'] — note how long this call takes.
4. Poll rekognition.get_face_detection(JobId=job_id) every 2 s. Observe JobStatus stays 'IN_PROGRESS' and no 'Faces'/'VideoMetadata' member ever appears; on AWS it reaches 'SUCCEEDED' with several Faces sorted by Timestamp within seconds.
5. Once it is SUCCEEDED, walk it with MaxResults=1 following NextToken and compare against the full page — this step is currently unreachable.
