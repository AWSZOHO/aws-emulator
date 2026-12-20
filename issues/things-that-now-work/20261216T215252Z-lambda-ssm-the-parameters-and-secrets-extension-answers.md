Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__ssm.parameters-extension-serves-its-parameter-on-port-2773-and-untokened-request-rejected
Issue-Key: lambda__ssm.parameters-extension-serves-its-parameter-on-port-2773-and-untokened-request-rejected|run#27|AssertionError|assert untokened == {"status": 401, "body": "bad session token or header key"}, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# lambda__ssm: the Parameters and Secrets extension answers 400 'an unexpected error occurred while executing request' instead of 401 for a request without the session token

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameter

## Description
Cause 1 of 1: the AWS Parameters and Secrets Lambda Extension endpoint on localhost:2773 refuses an untokened request with the wrong status and body.
AWS: recorded behavior only. A GET to the extension's /systemsmanager/parameters/get endpoint carrying the X-Aws-Parameters-Secrets-Token header answers HTTP 200 with the GetParameter body; the identical request WITHOUT that header answers HTTP 401 with body exactly "bad session token or header key" (all fixed text).
Emulator: the untokened request answers HTTP 400 with body "an unexpected error occurred while executing request" — a generic internal-error body, and a status that tells the caller its request was malformed rather than unauthenticated.
Why: a function that distinguishes an auth failure (401 — refresh/supply the token) from a bad request (400) takes the wrong branch, and any handler keyed on the documented body text never matches; the generic wording also hides the real reason from logs.
Fix: the extension endpoint's token check — answer 401 with the fixed body when the session-token header is missing or wrong.
Traces: lambda__ssm.parameters-extension-serves-its-parameter-on-port-2773-and-untokened-request-rejected.

## Evidence
AssertionError: the request without the session token answered {'status': 400, 'body': 'an unexpected error occurred while executing request'}; expected {'status': 401, 'body': 'bad session token or header key'}.

## Steps to Reproduce
Create a function with the AWS Parameters and Secrets extension layer and a role allowing ssm:GetParameter on one parameter; from the handler call http://localhost:2773/systemsmanager/parameters/get?name=<param> once with the X-Aws-Parameters-Secrets-Token header and once without, and compare status/body. Re-run the check in trace_ids.
