Issue-Source: trace-sweep-divergence
Issue-Trace: polly-speech-synthesis-task-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-speech-synthesis-task-lifecycle
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|StartSpeechSynthesisTask|2xx->2xx|$.SynthesisTask.OutputUri
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: fc18c0f5a8abe5b07c7b803a270f33f09f75d757

# Polly StartSpeechSynthesisTask announces an OutputUri that does not identify the task's output object

> _Note: this issue was identified against the code base at commit `fc18c0f5a8abe5b07c7b803a270f33f09f75d757`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisTask

## Description
Cause 1 of 1: the SynthesisTask.OutputUri a successful StartSpeechSynthesisTask reports does not identify the output object the task writes, so the comparator resolves it to no resource (verdict `resource_not_identified`).

AWS: Smithy: StartSpeechSynthesisTask (restJson1, POST /v1/synthesisTasks, success 200) returns SynthesisTask; its OutputUri member targets com.amazonaws.polly#OutputUri and is documented only as "Pathway for the output speech file". The operation's input requires OutputS3BucketName (pattern ^[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9]$) and optionally OutputS3KeyPrefix, and the operation doc states the service stores the synthesis output in that Amazon S3 bucket. Beyond that the model states nothing about the URI's composition, so: recorded behavior only. The recording shows the pathway as an S3 object address under the request's own bucket whose key is the task's OWN identifier plus the suffix of the requested OutputFormat, i.e. `<s3-endpoint>/<OutputS3BucketName>/[<OutputS3KeyPrefix>.]<TaskId>.<suffix>` -- the recorded step's value is `https://s3.us-west-2.amazonaws.com/<bucket>/<task-id>.mp3`. The REQUIREMENT this states is the correspondence, not the literal value: the pathway's bucket is the bucket the request named, its object id is the TaskId the SAME response reports, its suffix is the requested format -- and following the pathway reaches the object. The recorded host, port and uuid are this recording's environment and run, and are NOT requirements; an emulator is expected to root the pathway at its own reachable endpoint.

Emulator: answers 200 and reports `$.SynthesisTask.OutputUri` as `https://127.0.0.1:<port>/<bucket>/<uuid>.mp3`, which the replay rejects as `resource_not_identified` -- the announced pathway resolves to no object the response itself identifies. Two things about the announced value are visible in the replay: the object id in the key is not reconcilable with the task identity the response reports, and the pathway is rooted at a bare loopback literal on a port that is not the data listener the corpus's own request arrived on (the replay reached the emulator on its :34565 data listener and was handed a pathway on :42691). Either way, the caller that was just handed a task cannot follow the pathway to the audio.

Why: the whole point of the asynchronous synthesis API is that the caller takes OutputUri (or GetSpeechSynthesisTask's copy of it) and reads the rendered speech from it. A client given a pathway whose object id is not the task's own derives the wrong key -- a GetObject by `[<prefix>.]<TaskId>.<suffix>`, which is what SDK samples and most pipelines compute, misses the object -- and a client that follows the announced address verbatim dials a host:port it never configured and that need not be listening, so a 200 "task started" is followed by a 404 or a connection failure and the speech is never retrieved. Nothing in the response tells the client the pathway is unusable.

Fix: the OutputUri composition on the StartSpeechSynthesisTask response path -- the per-response rooting in the service's output-location helper (announced_output_base / announced_object_uri) and the object-identity it is applied to (the task's bucket and key as the handler mints them). The pathway must root at the address the ANSWERING request arrived on, as that helper's own documented rule states, and address the task's own object path-style beneath it, so the id in the key is the TaskId the same response reports and the URI is reachable by the caller that received it. Not the bucket or key validation, which the step already satisfies.

Traces: polly-speech-synthesis-task-lifecycle#task#2.

Not covered by an already-filed issue: this cluster reported stub_path "" and owned_by []. Open issue 20261022T175007Z-polly-startspeechsynthesistask-stub.md records the operation as an unimplemented scaffold stub, but it now answers 200; open issue 20261217T001221Z-polly-startspeechsynthesistask-serializes-synthesistask-creationtime-in-a-shape.md is about SynthesisTask.CreationTime's serialized form, a different member, and neither covers OutputUri.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 74 steps, 70 passed), fixture polly-speech-synthesis-task-lifecycle, step task#2, operation StartSpeechSynthesisTask, expected status 200 / actual 200, verdict mismatch:

  $.SynthesisTask.OutputUri: resource_not_identified (expected 'https://s3.us-west-2.amazonaws.com/sim2real-probe-polly-synthbucket-0173ba44/ffb4619c-db31-4696-9ca7-de10defc06c2.mp3', got 'https://127.0.0.1:42691/sim2real-probe-polly-synthbucket-0173ba44/26d2a0b4-f22a-4ccb-84c6-0f7f769ac1ff.mp3')

Reading of that line: the bucket segment matches the bucket the request named, so what the comparator could not identify is the object the pathway addresses. The recorded host `s3.us-west-2.amazonaws.com` and the recorded uuid `ffb4619c-db31-4696-9ca7-de10defc06c2` are this recording's environment and run and are not themselves requirements -- the requirement they witness is that the key's object id is the TaskId the same response reports and that the announced base is an address the caller can reach. The emulator was reached on its :34565 data listener (the replay reports '/__admin/health answered 200 and the :34565 data listener accepts') yet announced :42691, an address other than the one the answering request arrived on.

No other member of SynthesisTask diverged in this step; affected_count for the cluster is 1, stub_path "", owned_by [].

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture polly-speech-synthesis-task-lifecycle, step task#2: POST /v1/synthesisTasks (polly StartSpeechSynthesisTask) naming OutputFormat mp3, the probe's OutputS3BucketName, Text and VoiceId.
4. Read $.SynthesisTask.OutputUri and $.SynthesisTask.TaskId from the 200 response: the uuid in the URI's object key is not reconcilable with the task identity the response reports, and the URI is rooted at a loopback host:port other than the endpoint the request was sent to.
5. Follow the announced OutputUri, and separately fetch <bucket>/<TaskId>.mp3: neither reaches the rendered audio from the client that started the task.
