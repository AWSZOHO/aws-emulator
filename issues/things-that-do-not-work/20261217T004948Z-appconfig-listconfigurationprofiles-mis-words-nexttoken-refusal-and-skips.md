Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-list-profiles-next-token-length-bound
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-list-profiles-next-token-length-bound appconfig-list-profiles-type-filter-pattern
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|ListConfigurationProfiles|4xx->4xx|$.Message
Issue-Key: appconfig|ListConfigurationProfiles|4xx->2xx|$.Message
Issue-Key: appconfig|ListConfigurationProfiles|4xx->2xx|$.ResourceName
Issue-Key: appconfig|ListConfigurationProfiles|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|ListConfigurationProfiles|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig ListConfigurationProfiles mis-words NextToken refusal and skips the type-filter check

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurationProfiles

## Description
Two net-new root causes on ListConfigurationProfiles' query parameters.

Cause 1 of 2: a bad next_token is refused with an emulator-worded message that echoes the token.
AWS: Smithy ListConfigurationProfiles.NextToken is an httpQuery member (next_token) targeting appconfig#NextToken (@length 1..2048); errors {BadRequestException 400, ResourceNotFoundException 404, InternalServerException 500}. A token the service cannot decode is refused 400 with the short fixed Message "Bad 'NextToken'." — no variable part at all, and specifically NOT the submitted token.
Emulator: returns 400 with 'Invalid nextToken parameter <the whole submitted token>' — its own wording, and it reflects the entire (here ~2KB) token back into the error body.
Why: a client that keys on the refusal text to distinguish a stale pagination token from any other bad request never matches; and reflecting an opaque, caller-supplied token into an error body is behavior AWS does not exhibit, so log-scrubbing and response-size expectations differ.
Fix: the next_token validation/refusal in ListConfigurationProfiles' handler — emit the fixed BadRequestException message "Bad 'NextToken'."
Traces: appconfig-list-profiles-next-token-length-bound#task#7.

Cause 2 of 2: an unusable type filter is not refused at all.
AWS: ListConfigurationProfiles.Type is an httpQuery member (type) targeting ConfigurationProfileType (@pattern ^[a-zA-Z0-9\\.\\-]+$); ListConfigurationProfiles models ResourceNotFoundException (httpError 404), whose body carries a ResourceName member. The recording refuses the call 404 with Message 'Invalid type, cannot filter on type: <type>' (fixed text 'Invalid type, cannot filter on type: ' plus the type from the request) and $.ResourceName 'ConfigurationProfileType'.
Emulator: answers 200 with a profile list — no Message, no ResourceName, no x-amzn-errortype.
Why: a caller filtering on a type AppConfig will not filter on receives what looks like an authoritative, successfully filtered page. Because the emulator silently ignores the filter rather than refusing, the returned Items can include profiles of other types, so the caller acts on a list AWS would never have returned.
Fix: ListConfigurationProfiles' validation/handler for the type query parameter — refuse an unfilterable type with ResourceNotFoundException naming ResourceName='ConfigurationProfileType' instead of ignoring it.
Traces: appconfig-list-profiles-type-filter-pattern#task#6.

## Evidence
Cause 1: expected_status 400 == actual_status 400; $.Message expected "Bad 'NextToken'.", got 'Invalid nextToken parameter <2048-byte token echoed in full>'.
Cause 2: expected status 404, got 200; $.Message missing (expected 'Invalid type, cannot filter on type: AWS.Freeform'), $.ResourceName missing (expected 'ConfigurationProfileType'), $headers.x-amzn-errortype missing.
The token bytes in Cause 1 and the exact type token in Cause 2 are request-supplied values filling the template.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): ListConfigurationProfiles input NextToken httpQuery 'next_token' @length 1..2048, Type httpQuery 'type' @pattern ^[a-zA-Z0-9\\.\\-]+$; errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404}; paginated inputToken/outputToken NextToken.

## Steps to Reproduce
1. ListConfigurationProfiles with next_token set to a 2048-byte undecodable token -> 400 whose Message is 'Invalid nextToken parameter <token>' instead of "Bad 'NextToken'." (Cause 1).
2. ListConfigurationProfiles with type='AWS.Freeform' on an application whose profiles are not filterable on that type -> 200 with a list instead of 404 'Invalid type, cannot filter on type: AWS.Freeform' plus ResourceName='ConfigurationProfileType' (Cause 2).
3. Replay the fixtures named under Traces.
