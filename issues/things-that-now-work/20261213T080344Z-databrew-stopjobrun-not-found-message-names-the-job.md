Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-job-run-and-session-name-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-job-run-and-session-name-bounds
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|StopJobRun|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 4096fe866061fc2e58cc4d023b610c081b6ee67c

# databrew StopJobRun not-found message names the job name instead of the requested RunId

> _Note: this issue was identified against the code base at commit `4096fe866061fc2e58cc4d023b610c081b6ee67c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopJobRun

## Description
Cause 1 of 1: StopJobRun's 404 not-found refusal interpolates the wrong request member into its message.

AWS: StopJobRun is POST /jobs/{Name}/jobRun/{RunId}/stopJobRun (Smithy: StopJobRun input Name -> JobName @httpLabel @required @length 1..240, RunId -> JobRunId @httpLabel @required @length 1..255; modelled errors ResourceNotFoundException (httpError 404) and ValidationException (httpError 400)). The model documents no message text, so the message template is recorded behavior only: for a StopJobRun against a job/run that does not exist, the recorded response is HTTP 404 with an error type shaped as a not-found client error and body member Message whose fixed text is "The job " ... " wasn't found", with the single variable part taken from the request's RunId path label (the recording shows the jr_-prefixed job-run id from the request URI, not the job name). Hypothesis: DataBrew resolves the job-run identifier before the job name, so the identifier it reports is the RunId it failed to resolve.

Emulator: returns the correct HTTP 404, but builds the Message from the Name path label instead of the RunId path label — the replayed step reports $.Message value_mismatch, expected "The job <RunId from request> wasn't found", got "The job <Name from request> wasn't found" (recorded run: expected "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found", got "The job sim2real-probe-databrew-nojob-a39edce2 wasn't found"). Those literal values are one run's identifiers and are not themselves the requirement; the requirement is which request member fills the slot.

Why: a client that parses or matches on the not-found message to learn WHICH identifier was rejected is misled — it is told the job name is unknown when AWS reports the unresolvable run id. Retry/cleanup logic that keys on the reported identifier (e.g. deciding whether to re-resolve the job or to drop a stale run id) takes the wrong branch, and log/alarm matching on the AWS message text fails to match.

Fix: the StopJobRun handler's not-found path in the databrew service crate — the construction of the ResourceNotFoundException message must interpolate the request's RunId path label, keeping the fixed text "The job "/" wasn't found" byte-for-byte as AWS words it (note: no trailing period).

Traces: databrew-job-run-and-session-name-bounds#task#4 (cluster of 1).

## Evidence
Replay of fixture databrew-job-run-and-session-name-bounds, step task#4 (operation StopJobRun, service databrew), verdict mismatch.
Expected status 404, actual status 404 (status agrees).
Detail: $.Message: value_mismatch (expected "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found", got "The job sim2real-probe-databrew-nojob-a39edce2 wasn't found").
Expected Message = fixed text "The job " + <request RunId path label> + " wasn't found"; emulator Message = fixed text "The job " + <request Name path label> + " wasn't found".
Smithy (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json): StopJobRun http POST /jobs/{Name}/jobRun/{RunId}/stopJobRun, errors ResourceNotFoundException(404), ValidationException(400).
Not covered by any open databrew issue: the four other databrew clusters in this replay are owned by 20261210T114853Z-databrew-ruleset-handlers-4-net-new-causes-rule.md (ruleset handlers), and the other open databrew issues cover StartJobRun concurrency (20261212T220802Z) and profile-job run states (20261213T053141Z) — none touch StopJobRun's not-found message.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture databrew-job-run-and-session-name-bounds.
2. At step task#4 the fixture issues POST /jobs/<non-existent job name>/jobRun/<jr_-prefixed run id>/stopJobRun (StopJobRun) for a job/run that was never created.
3. Observe the response: HTTP 404 with body member Message = "The job <job name> wasn't found".
4. AWS answers HTTP 404 with Message = "The job <RunId from the request URI> wasn't found" — the identifier in the message is the RunId path label, not the Name path label.
