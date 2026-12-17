Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.python312-arm64-uname-machine-is-aarch64-and-interpreter-is-3-12 lambda.python313-x86-64-uname-machine-is-x86-64-and-interpreter-is-3-13 lambda.python-putenv-bypasses-environ-and-reserved-key-override-rejected lambda.python312-init-exception-fails-invoke-with-error-document-and-init-report-tail-rejected lambda.python-sync-invoke-of-31-second-handler-returns-its-result lambda.python-handler-three-empty-long-polls-finish-inside-its-timeout lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.python312-arm64-uname-machine-is-aarch64-and-interpreter-is-3-12|run#14|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Key: lambda.python313-x86-64-uname-machine-is-x86-64-and-interpreter-is-3-13|run#14|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Key: lambda.python-putenv-bypasses-environ-and-reserved-key-override-rejected|_call#4|AssertionError|assert (resp["StatusCode"], resp.get("FunctionError")) == (200, None), (
Issue-Key: lambda.python312-init-exception-fails-invoke-with-error-document-and-init-report-tail-rejected|run#12|AssertionError|assert init_errors, f"invoke {attempt}: no INIT_REPORT error line in the tail:\n{tail}"
Issue-Key: lambda.python-sync-invoke-of-31-second-handler-returns-its-result|run#22|AssertionError|assert readings["first"] - readings["after"] >= 31000 - 1, (
Issue-Key: lambda.python-handler-three-empty-long-polls-finish-inside-its-timeout|run#21|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion|run#20|Timeout|time.sleep(2)
Issue-Key: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected|_assert_fits#5|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt|run#42|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda python runtime and sandbox: 5 causes — subprocess cannot exec, long invocations are cut off by host time, MemorySize is not enforced, layer content is not under /opt

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Five net-new causes in the managed Python execution environment and the sandbox it runs in.

Cause 1 of 5: subprocess cannot execute a program, and building the child environment raises.
AWS: a python3.12/3.13 function may `subprocess.run(["uname", "-m"])` and read 'aarch64'/'x86_64'; os.putenv bypasses os.environ, and the child environment is built from os.environ without error.
Emulator: FileNotFoundError "[Errno 2] No such file or directory: 'uname'" raised from the runtime's own subprocess shim (the traceback ends in `subprocess.py, line 482, in _performed / raise _not_started(...)`), and AttributeError "'str' object has no attribute 'decode'" raised from `<frozen os>, line 791, in decode` while the shim materialises the environment.
Fix: the sandbox's process-exec support and the subprocess/os.environ shim in the Python execution environment.
Traces: lambda.python312-arm64-uname-machine-is-aarch64-and-interpreter-is-3-12; lambda.python313-x86-64-uname-machine-is-x86-64-and-interpreter-is-3-13; lambda.python-putenv-bypasses-environ-and-reserved-key-override-rejected

Cause 2 of 5: an init-time exception produces no INIT_REPORT error line.
AWS: when the handler module raises at import, the invoke fails with an error document AND the log tail carries an INIT_REPORT line recording the init error.
Emulator: 'invoke 1: no INIT_REPORT error line in the tail'.
Fix: the init/report log emission in the Python runtime's bootstrap.
Traces: lambda.python312-init-exception-fails-invoke-with-error-document-and-init-report-tail-rejected

Cause 3 of 5: a long invocation is cut off by host time and the remaining-time clock does not track wall clock.
AWS: a handler that sleeps 31 s inside a longer Timeout returns its result, and context.get_remaining_time_in_millis falls by roughly the elapsed 31 s; three empty long polls finish inside the handler's timeout; a 35 s async event invoke runs once to completion.
Emulator: 'remaining time fell only 20001 ms over a 31 s sleep'; the long-poll handler failed with {'errorType': 'Runtime.ExitError', 'errorMessage': 'the invocation took more host time than one run may take'}; the 35 s async check ran out its budget. The emulator imposes its own host-time ceiling below the function's configured Timeout.
Fix: the sandbox's per-invocation time accounting (the deadline must be the function Timeout, and the remaining-time clock must follow wall clock).
Traces: lambda.python-sync-invoke-of-31-second-handler-returns-its-result; lambda.python-handler-three-empty-long-polls-finish-inside-its-timeout; lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion

Cause 4 of 5: MemorySize is not the memory the sandbox enforces.
AWS: allocating 1536 MiB in a function configured with MemorySize 2048 succeeds; only an allocation above the configured size is killed with Runtime.OutOfMemory.
Emulator: nodejs22.x allocating 1536 MiB at MemorySize 2048 raised {'errorType': 'Runtime.OutOfMemory', 'errorMessage': 'Runtime exited with error: signal: killed'}.
Fix: the sandbox's memory cgroup/limit wiring to the function's MemorySize (including after an UpdateFunctionConfiguration that lowers it).
Traces: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected

Cause 5 of 5: a layer's content is not served under /opt.
AWS: a layer published from S3 is extracted whole under /opt, so a 6000-file layer's files (e.g. /opt/nodejs/blob.bin) are readable from the handler.
Emulator: the invoke answered 200 'Unhandled' with {'errorMessage': "ENOENT: no such file or directory, stat '/opt/nodejs/blob.bin'", 'errorType': 'Error'}.
Fix: layer extraction/mounting into the execution environment.
Traces: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt

Why: handlers that shell out, read layer content, run longer than ~20 s, or use the memory they paid for all fail against the emulator with errors AWS never produces.

## Evidence
Cause 1 — AssertionError: invoke answered 200 FunctionError='Unhandled': {"errorMessage": "[Errno 2] No such file or directory: 'uname'", "errorType": "FileNotFoundError", ... "/var/lang/lib/python3.12/subprocess.py\", line 482, in _performed\n    raise _not_started(...)"}; AssertionError: python3.12: payload {'errorMessage': "'str' object has no attribute 'decode'", 'errorType': 'AttributeError', ... '<frozen os>, line 791, in decode'}.
Cause 2 — AssertionError: invoke 1: no INIT_REPORT error line in the tail:
Cause 3 — AssertionError: remaining time fell only 20001 ms over a 31 s sleep; AssertionError: the invocation failed with 'Unhandled': {'errorType': 'Runtime.ExitError', 'errorMessage': 'the invocation took more host time than one run may take'}; Error: Check timed out after 60.0s.
Cause 4 — AssertionError: nodejs22.x: 1536 MiB at 2048 MB raised 'Unhandled': {'errorType': 'Runtime.OutOfMemory', 'errorMessage': 'RequestId: <id> Error: Runtime exited with error: signal: killed'}.
Cause 5 — AssertionError: invoke answered 200 'Unhandled': {'errorMessage': "ENOENT: no such file or directory, stat '/opt/nodejs/blob.bin'", 'errorType': 'Error', 'trace': [... 'at exports.handler (/var/task/index.js:36:22)']}.

## Steps to Reproduce
1. Invoke a python3.12 function doing subprocess.run(['uname','-m']) and one doing os.putenv then subprocess.run with the inherited environment.
2. Deploy a python3.12 function that raises at module import; Invoke and read the log tail for INIT_REPORT.
3. Invoke a handler that sleeps 31 s with Timeout 60 and print get_remaining_time_in_millis; invoke a handler doing three empty SQS long polls; async-invoke a 35 s handler.
4. Set MemorySize 2048 and allocate 1536 MiB.
5. PublishLayerVersion from S3 with a 6000-file archive, attach it, and stat /opt/nodejs/blob.bin from the handler.
