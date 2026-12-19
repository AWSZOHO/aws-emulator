Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__logs.codebuild-update-project-with-51-tags-rejected-and-logs-keep-the-old-group codebuild__logs.lambda-compute-build-write-outside-tmp-rejected
Issue-Key: codebuild__logs.codebuild-update-project-with-51-tags-rejected-and-logs-keep-the-old-group|run#8|AssertionError|assert got == ("InvalidInputException", "Too many tags provided."), (
Issue-Key: codebuild__logs.lambda-compute-build-write-outside-tmp-rejected|run#22|AssertionError|assert results["lambda"]["OUTSIDE"] == "refused", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__logs: UpdateProject with 51 tags is refused with the generic constraint sentence instead of 'Too many tags provided.', and a Lambda-compute build can write outside /tmp

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProject

## Description
2 causes.

Cause 1 of 2: UpdateProject with more tags than the limit is refused with the framework constraint sentence.
AWS: Smithy: UpdateProject.tags -> TagList @length min 0 max 50; error InvalidInputException httpError 400. Recorded behavior: 400 / InvalidInputException / fixed message "Too many tags provided." — the whole text is fixed (trailing period included) and it echoes neither the submitted tags nor the count, and the refused update leaves the project's tags and its logsConfig unchanged.
Emulator: 400 / InvalidInputException whose message is the generic Smithy rendering "1 validation error detected: Value '[Tag(key=..., value=...), Tag(key=..., value=...), ...]' at 'tags' failed to satisfy constraint: ...", serializing every submitted tag into the message. The status and code are right; the text is not AWS's, and it leaks the whole request payload into an error string. The open issue 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md owns this family for other operations but not this replay key.
Why: a client that matches CodeBuild's documented tag-limit message, or that logs error messages, gets framework text and an unbounded payload dump instead of one fixed sentence.
Fix: UpdateProject input validation (tag-count check) — emit the service message instead of the generic constraint renderer's.
Traces: codebuild__logs.codebuild-update-project-with-51-tags-rejected-and-logs-keep-the-old-group.

Cause 2 of 2: a Lambda-compute build writes outside /tmp instead of being refused by the runtime.
AWS: recorded behavior — on a BUILD_LAMBDA_* compute type the build container's file system is read-only except /tmp, so a buildspec command that writes under /tmp succeeds while the same write outside /tmp fails (the command errors and the phase reports the failure).
Emulator: both writes succeed — the check reads {'OUTSIDE': 'written', 'INSIDE': 'written'} where only INSIDE may be written.
Why: a buildspec that is portable only because it writes to /tmp cannot be validated against the emulator; a build that would fail on AWS Lambda compute passes, so the difference is discovered only in production.
Fix: the build container for Lambda compute types — mount the build file system read-only apart from /tmp.
Traces: codebuild__logs.lambda-compute-build-write-outside-tmp-rejected.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__logs, 4/6 passed:
- codebuild-update-project-with-51-tags-rejected-and-logs-keep-the-old-group: "AssertionError: 51 tags on UpdateProject must be refused as too many, got ('InvalidInputException', \"1 validation error detected: Value '[Tag(key=sim2real, value=codebuild-tag-limit), Tag(key=limit-00, value=x), ... Tag(key=limit-49, value=x)]' at 'tags' ...\")"; the check asserts ('InvalidInputException', 'Too many tags provided.').
- lambda-compute-build-write-outside-tmp-rejected: "AssertionError: Lambda compute wrote outside /tmp: {'OUTSIDE': 'written', 'INSIDE': 'written'}, expected OUTSIDE refused".
Model evidence: smithy_query operation CreateProject/UpdateProject — tags {target: TagList, length {min: 0, max: 50}}; InvalidInputException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a project with a CloudWatch logs group, then UpdateProject with 51 tags and a different logsConfig — read Error.Message: it is the Smithy sentence carrying all 51 tags, not 'Too many tags provided.'.
3. Create a project with computeType BUILD_LAMBDA_1GB (environment type LINUX_LAMBDA_CONTAINER) whose buildspec writes a file under /tmp and another outside it, and inspect the recorded results — both writes succeed.
4. Re-replay the two check ids in trace_ids.
