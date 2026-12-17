Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__logs.fleet-credentials-create-log-stream-outside-deadline-rejected deadline__logs.stopped-and-restarted-worker-keeps-one-log-stream-and-its-events deadline__logs.host-role-registers-a-worker-whose-fleet-credentials-write-its-log-stream
Issue-Key: cloudwatch-logs|PutLogEvents|ResourceNotFoundException
Issue-Key: deadline__logs.host-role-registers-a-worker-whose-fleet-credentials-write-its-log-stream|_poll#21|Timeout|got = probe()
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.deadline#Deadline
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# deadline__logs: a registered worker's session log stream is never created, so worker log writes are refused ResourceNotFoundException and the worker-logging scenarios reach no verdict

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorker / UpdateWorker (worker session log stream) + logs PutLogEvents

## Description
Cause 1 of 1: Deadline Cloud never creates the CloudWatch Logs stream a worker's fleet credentials are supposed to write to.
AWS: recorded behavior only — when a worker is registered to a fleet and starts, Deadline Cloud creates the worker's log stream under the fleet's log group and the fleet credentials are scoped to exactly that stream; PutLogEvents to it succeeds, writing to any other stream is denied, and a worker that is stopped and restarted keeps ONE stream holding all of its events.
Emulator: the stream is never created. PutLogEvents against the worker's own stream is refused with `ResourceNotFoundException: The specified log stream does not exist.` in two of the checks, and the third (the positive path where the fleet credentials write the worker's stream) never reaches a verdict and is killed at its 60s budget.
Why: a client that reads a worker's logs, or an agent that writes them with fleet credentials, gets a not-found for a stream the service was supposed to provision; the scoping guarantee (credentials may write their own stream and no other) cannot be exercised at all, and a stop/restart cannot be shown to preserve the worker's history.
Fix: the deadline worker lifecycle in the deadline handler/state — registering (and restarting) a worker must create its log stream under the fleet log group and bind the fleet credentials to it; the stream must survive a stop/restart rather than being re-minted.
Traces: deadline__logs.fleet-credentials-create-log-stream-outside-deadline-rejected, deadline__logs.stopped-and-restarted-worker-keeps-one-log-stream-and-its-events, deadline__logs.host-role-registers-a-worker-whose-fleet-credentials-write-its-log-stream

## Evidence
deadline__logs.fleet-credentials-create-log-stream-outside-deadline-rejected:
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the PutLogEvents operation: The specified log stream does not exist.

deadline__logs.stopped-and-restarted-worker-keeps-one-log-stream-and-its-events:
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the PutLogEvents operation: The specified log stream does not exist.

deadline__logs.host-role-registers-a-worker-whose-fleet-credentials-write-its-log-stream:
  Error: Check timed out after 60.0s

Expected: after the worker is registered, its log stream exists under the fleet's log group and fleet credentials can PutLogEvents to it (and only to it); a stop/restart leaves one stream holding every event.
Actual: no such stream exists — writes are refused not-found, and the positive path never settles.

## Steps to Reproduce
1. Create a Deadline farm, queue and fleet, and register a worker with the host role.
2. Obtain the fleet credentials for the worker (AssumeFleetRoleForWorker) and PutLogEvents to the worker's expected log stream under the fleet's log group — the call is refused ResourceNotFoundException 'The specified log stream does not exist.'
3. Stop the worker and start it again, then look for a single stream holding both runs' events — none exists.
