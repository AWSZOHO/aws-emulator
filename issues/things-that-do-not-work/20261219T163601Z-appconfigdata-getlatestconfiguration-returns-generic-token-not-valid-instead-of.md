Issue-Source: trace-sweep-divergence
Issue-Trace: appconfigdata-latest-configuration-token-whitespace-pattern
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfigdata-latest-configuration-token-whitespace-pattern
Issue-Shape-Id: com.amazonaws.appconfigdata#AppConfigData
Issue-Key: appconfigdata|GetLatestConfiguration|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 30761eab92fabab3e307731e777817cda2f3d588

# GetLatestConfiguration returns generic "Token not valid" instead of the modeled configurationToken pattern validation message

> _Note: this issue was identified against the code base at commit `30761eab92fabab3e307731e777817cda2f3d588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLatestConfiguration

## Description
Cause 1 of 1: GetLatestConfiguration does not perform the modeled @pattern constraint check on the ConfigurationToken request member, so a token containing whitespace is rejected with a hand-written opaque message instead of AWS's constraint-violation message.

AWS: Smithy (services/service-com-amazonaws-appconfigdata-appconfigdata/smithy-model/com-amazonaws-appconfigdata-appconfigdata.json): GetLatestConfiguration.ConfigurationToken -> shape Token, required, bound as httpQuery 'configuration_token', @pattern "^\\S{1,8192}$"; modeled errors BadRequestException (400), ResourceNotFoundException (404), ThrottlingException (429), InternalServerException (500). A value that violates the member pattern is refused by AWS's input-constraint validation BEFORE any token lookup, with HTTP 400 and the standard constraint message:
  "1 validation error detected: Value '<the rejected configurationToken value, verbatim from the request query string>' at 'configurationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S{1,8192}"
Fixed text of that template: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the offending value (taken verbatim from the request), the member name in lowerCamelCase as bound on the wire ('configurationToken'), and the pattern body from the model ('\\S{1,8192}', i.e. the modeled regex with its ^/$ anchors stripped). The recorded response keeps HTTP status 400 and the same error code the emulator already returns; only the message body differs.

Emulator: for the same request the emulator answers HTTP 400 but with Message = 'Token not valid' — a fixed, context-free string that names neither the offending value, nor the member, nor the constraint. Replay detail: "$.Message: value_mismatch (expected \"1 validation error detected: Value '<token> probe' at 'configurationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S{1,8192}\", got 'Token not valid')".

Why: a client that sends a malformed configurationToken (whitespace injected by logging, shell quoting, URL re-encoding or a copy/paste) cannot tell a malformed-input error from a token that is simply unknown or expired. Callers and SDK test suites that assert on the constraint message, or that parse the member name out of it to point the user at the bad field, see no indication that the fault is the token's shape. It also hides the class of fault: 'Token not valid' reads as a lookup failure, so clients retry a mint/poll cycle that can never succeed instead of fixing the value they sent.

Fix: the input validation stage of the GetLatestConfiguration handler in the appconfigdata service crate. The modeled @pattern on the ConfigurationToken member must be enforced on the deserialized 'configuration_token' query parameter before the token is resolved against session state, and the violation must be rendered with the standard constraint-violation message template (offending value, wire member name, pattern body) rather than the handler's generic token-rejection string. The generic path should remain only for tokens that are well-formed but unknown/expired.

Traces: appconfigdata-latest-configuration-token-whitespace-pattern#task#9 (representative) and appconfigdata-latest-configuration-token-whitespace-pattern#task#10 (same cluster).

Note: the open issue 20261216T013605Z-appconfigdata-getlatestconfiguration-refuses-a-re-presented-configurationtoken-with-400 concerns a well-formed, re-presented token wrongly refused as "Token expired"; it does not cover the missing @pattern constraint validation reported here.

## Evidence
Fixture appconfigdata-latest-configuration-token-whitespace-pattern, step task#9 (cluster also covers task#10).
Operation: GetLatestConfiguration (GET /configuration?configuration_token=...).
Expected (recorded AWS): HTTP 400, body $.Message = "1 validation error detected: Value '<configurationToken value as sent> probe' at 'configurationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S{1,8192}".
Actual (emulator): HTTP 400, body $.Message = "Token not valid".
Status and error code match; the message diverges. Replay verdict: mismatch; divergence_key service=appconfigdata|GetLatestConfiguration|status=400->400|keys=$.Message.
Model evidence: ConfigurationToken member carries @pattern "^\\S{1,8192}$" and is @required, so a whitespace-bearing token is a constraint violation, not a token-resolution failure.

## Steps to Reproduce
1. Call StartConfigurationSession to mint an InitialConfigurationToken for an application/environment/profile.
2. Call GetLatestConfiguration with that token mutated so it contains a whitespace character (e.g. append ' probe' to it), i.e. GET /configuration?configuration_token=<token>%20probe.
3. Observe the emulator answers HTTP 400 with {"Message":"Token not valid"}.
4. AWS answers HTTP 400 with {"Message":"1 validation error detected: Value '<token> probe' at 'configurationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S{1,8192}"}.
5. Replay fixture appconfigdata-latest-configuration-token-whitespace-pattern, steps task#9 and task#10, to confirm.
