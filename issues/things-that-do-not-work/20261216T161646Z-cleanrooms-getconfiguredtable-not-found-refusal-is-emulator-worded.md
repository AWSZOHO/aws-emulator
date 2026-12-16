Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-configured-table-association-get-and-table-listing
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-configured-table-association-get-and-table-listing configured-table-update-round-trip
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetConfiguredTable|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 2a3905b5b8c2c77052845a40bd4284e909a3ab15

# cleanrooms GetConfiguredTable not-found refusal is emulator-worded instead of AWS's "No such table"

> _Note: this issue was identified against the code base at commit `2a3905b5b8c2c77052845a40bd4284e909a3ab15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfiguredTable

## Description
One cause.

Cause 1 of 1: GetConfiguredTable's 404 carries the emulator's own sentence rather than AWS's.
  AWS: Smithy: GetConfiguredTable is GET /configuredTables/{configuredTableIdentifier} (success 200, readonly) and declares ResourceNotFoundException (errorKind client, httpError 404), whose message, resourceId and resourceType members are all required. Recorded behavior: reading a configured table id that does not exist (or has been deleted) answers HTTP 404 ResourceNotFoundException with message "No such table '<configuredTableIdentifier>'" — the FIXED text is "No such table '" and the closing apostrophe; the only VARIABLE part is the configured table identifier taken verbatim from the request path.
  Emulator: the status (404) and the error class (ResourceNotFoundException) are right, but the message is "configured table <configuredTableIdentifier> not found" — the emulator's own word order, with the quoting dropped and the subject re-named.
  Why: a client or test that keys on AWS's refusal sentence — or an operator reading it in a log — does not recognise the emulator's refusal even though the class matches, so 'has this table been deleted yet?' logic that matches on the message misclassifies a missing configured table.
  Fix: the ResourceNotFoundException message template used by the GetConfiguredTable handler's lookup path (message only; the status and error class are already correct), and the shared not-found helper it calls if that template is shared across configured-table reads.
  Traces: cleanrooms-configured-table-association-get-and-table-listing#task#17 and configured-table-update-round-trip#task#11, both GetConfiguredTable. The open issue 20261216T053831Z-cleanrooms-protected-job-plane-does-not-run-validate.md states the same "No such table '<id>'" template for DeleteConfiguredTable (its behavioral cause 1); GetConfiguredTable is a separate handler and a separate replay key, so this divergence is not closed by it.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true; 654 of 761 steps passed, so this is a fidelity divergence, not a bootstrap gap).

cleanrooms-configured-table-association-get-and-table-listing#task#17 (GetConfiguredTable), status 404 expected and 404 received:
  $.message: value_mismatch (expected "No such table '<configuredTableIdentifier>'", got 'configured table <configuredTableIdentifier> not found')
Same cluster: configured-table-update-round-trip#task#11.
(The recorded identifier was 1ce08710-d56e-47a1-b03c-3e9ac4f6de16 — a per-run value filling the template; the requirement is the 404, the ResourceNotFoundException class and the message template.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. GET /configuredTables/{anyUuidThatWasNeverCreated} (or create a configured table, delete it, then read it back).
3. Compare the 404 body's message with AWS's "No such table '<configuredTableIdentifier>'": the emulator answers 'configured table <id> not found'.
4. Re-replay cleanrooms-configured-table-association-get-and-table-listing step task#17 and configured-table-update-round-trip step task#11.
