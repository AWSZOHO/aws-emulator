Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-automation-rules-v2-list-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-automation-rules-v2-list-refusals securityhub-finding-statistics-v2-refusal securityhub-findings-v2-refusal securityhub-list-export-jobs-v2-invalid-query
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Code
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Message
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$.Type
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|ListAutomationRulesV2|4xx->4xx|status
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|$.message
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingStatisticsV2|4xx->4xx|status
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|$.message
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingsV2|4xx->4xx|status
Issue-Key: securityhub|ListExportJobsV2|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|ListExportJobsV2|4xx->4xx|status
Issue-Related: 20261209T214731Z-securityhub-export-job-validation-messages-render-the-constraint.md
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: 9764d5d3c11de80f5a96d815b50c5f7c4b19b23d

# securityhub V2 operations return the wrong refusal: AccessDeniedException and input validation are swapped

> _Note: this issue was identified against the code base at commit `9764d5d3c11de80f5a96d815b50c5f7c4b19b23d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomationRulesV2

## Description
This issue bundles 4 causes that share one root fault: for the Security Hub V2 API surface the emulator takes its refusal decision from the wrong place. It answers AccessDeniedException (403) on requests AWS admits to the operation (where AWS then refuses with the operation's own modeled error - ConflictException for a V2 hub that is not enabled, ValidationException for an off-enum query value), and it runs request-parameter validation (400 ValidationException) on requests AWS refuses at authorization (403 AccessDeniedException). The authorization verdict and the validation stage are effectively transposed, so a client's error class, HTTP status and message are all wrong on four V2 refusal paths.

Cause 1 of 4: ListAutomationRulesV2 is denied instead of reporting that Security Hub V2 is not enabled.
AWS: Smithy (com-amazonaws-securityhub-securityhubapiservice) ListAutomationRulesV2, GET /automationrulesv2/list; modeled errors AccessDeniedException (403), ConflictException (409), ValidationException (400), ThrottlingException (429), InternalServerException (500). The recorded response is status 409 with Code/Type 'ConflictException' and Message "Security Hub V2 is not enabled for <accountId>" - i.e. AWS authorizes the caller, finds no V2 hub in the account and refuses with a CONFLICT. Fixed text of the message: "Security Hub V2 is not enabled for "; variable part: the caller's 12-digit account id, taken from the request's credentials/state (000000000000 is this recording's account filling the template, not part of it).
Emulator: status 403 with Code/Type 'AccessDeniedException', x-amzn-errortype 'AccessDeniedException' and message "User: arn:aws:iam::<accountId>:user/<user> is not authorized to perform: securityhub:ListAutomationRulesV2" - it never reaches the hub-enablement check.
Why: a client that handles ConflictException by enabling Security Hub V2 and retrying instead sees a permissions failure; 403 is not retryable or self-correctable, so onboarding flows dead-end and operators chase a non-existent IAM problem.
Fix: the ListAutomationRulesV2 handler and the securityhub V2 request pipeline's authorization gate - the caller must be admitted and the V2-hub-enabled precondition must be evaluated, emitting ConflictException (409) with the documented message when no V2 hub exists.
Traces: fixture securityhub-automation-rules-v2-list-refusals, step task#3.

Cause 2 of 4: GetFindingStatisticsV2 validates MaxStatisticResults instead of refusing the unauthorized caller.
AWS: Smithy GetFindingStatisticsV2, POST /findingsv2/statistics, input member MaxStatisticResults @range min 1 max 400; modeled errors AccessDeniedException (403), ValidationException (400), ConflictException (409), ThrottlingException (429), InternalServerException (500). The recorded response is status 403 with message "User: <principal-arn> is not authorized to perform: securityhub:GetAdhocInsightResults" - AWS evaluates authorization BEFORE input validation, and the V2 statistics operation authorizes against the IAM action securityhub:GetAdhocInsightResults, not an action named after the operation. Fixed text: "User: ", " is not authorized to perform: "; variable parts: the caller's principal ARN (from the request credentials) and the IAM action for the operation.
Emulator: status 400, x-amzn-errortype 'ValidationException', message "Invalid parameter 'MaxStatisticResults'. '<value>' is greater than maximum value: 400." - validation runs first and the authorization decision is never taken (and its own message does not use AWS's "1 validation error detected: ..." rendering either).
Why: a caller with insufficient permissions is told its parameters are wrong. Error-class-driven code (surface a permissions remediation vs. fix the request, retry vs. do not) branches the wrong way, and credential/permission probes that assert 403 see 200-class request faults instead.
Fix: the securityhub V2 request pipeline - authorization must be evaluated before input validation, and GetFindingStatisticsV2 must authorize against the IAM action securityhub:GetAdhocInsightResults rather than an action derived from the operation name.
Traces: fixture securityhub-finding-statistics-v2-refusal, step task#3.

Cause 3 of 4: GetFindingsV2 validates MaxResults instead of refusing the unauthorized caller.
AWS: Smithy GetFindingsV2, POST /findingsv2, input member MaxResults @range min 1 max 100; modeled errors AccessDeniedException (403), ValidationException (400), ConflictException (409), ThrottlingException (429), InternalServerException (500). The recorded response is status 403 with message "User: <principal-arn> is not authorized to perform: securityhub:GetFindings" - authorization precedes validation, and GetFindingsV2 authorizes against the IAM action securityhub:GetFindings (the legacy action name), not one named after the V2 operation. Same fixed/variable split as cause 2.
Emulator: status 400, x-amzn-errortype 'ValidationException', message "Invalid parameter 'MaxResults'. '<value>' is greater than maximum value: 100."
Why: as cause 2 - the status and error code a client keys on are wrong, so a permissions failure is reported as a malformed request and never surfaces to whoever can grant the permission.
Fix: same pipeline as cause 2 (authorization before validation) plus the GetFindingsV2 handler's IAM action mapping to securityhub:GetFindings.
Traces: fixture securityhub-findings-v2-refusal, step task#3.

Cause 4 of 4: ListExportJobsV2 with an off-enum Status is denied instead of validated.
AWS: Smithy ListExportJobsV2, GET /exportjobsv2, input member Status @httpQuery targeting the ExportStatus enum; modeled errors AccessDeniedException (403), ValidationException (400), ThrottlingException (429), InternalServerException (500). The recorded response is status 400 with message "1 validation error detected: Value '<value>' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, CANCELLED, FAILED, RUNNING]" - the caller IS authorized for this operation and the off-enum query value is what is refused. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]"; variable parts: the rejected value and the member name from the request, plus the enum set as AWS orders it.
Emulator: status 403 with x-amzn-errortype 'AccessDeniedException' and message "User: <principal-arn> is not authorized to perform: securityhub:ListExportJobsV2" - the request is denied before any validation, so no ValidationException is produced at all.
Why: a client sending a bad filter value is told it lacks permission for an operation it is allowed to call; the actionable part (which enum values are accepted) is never returned, so the caller cannot correct the request.
Fix: the securityhub V2 authorization gate must not deny ListExportJobsV2 for an authorized principal, and the ListExportJobsV2 handler must validate the Status query parameter against ExportStatus and refuse with ValidationException (400).
Note on existing issues: open issue 20261209T214731Z-securityhub-export-job-validation-messages-render-the-constraint.md covers the WORDING of this ValidationException (enum set order) for the same fixture, on the assumption the emulator answers 400 there; it does not cover the emulator answering 403 and emitting no validation error at all, which is what the current replay shows and which must be fixed before that message can be asserted. Open issues 20261029T180317Z (mutation read-back) and 20261119T005715Z (control-definition catalog) are unrelated.
Traces: fixture securityhub-list-export-jobs-v2-invalid-query, step task#3 (cluster also covers task#4).

## Evidence
Cluster service=securityhub|ListAutomationRulesV2|status=409->403|keys=$.Code,$.Message,$.Type,$headers.x-amzn-errortype,status - fixture securityhub-automation-rules-v2-list-refusals, step task#3, verdict mismatch, expected_status 409, actual_status 403. Detail: "status: expected 409, got 403 / $.Code: value_mismatch (expected 'ConflictException', got 'AccessDeniedException') / $.Type: value_mismatch (expected 'ConflictException', got 'AccessDeniedException') / $.Message: value_mismatch (expected 'Security Hub V2 is not enabled for 000000000000', got 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:ListAutomationRulesV2') / $headers.x-amzn-errortype: shape_mismatch (got 'AccessDeniedException')".

Cluster service=securityhub|GetFindingStatisticsV2|status=403->400|keys=$.message,$headers.x-amzn-errortype,status - fixture securityhub-finding-statistics-v2-refusal, step task#3, expected_status 403, actual_status 400. Detail: expected $.message 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetAdhocInsightResults', got "Invalid parameter 'MaxStatisticResults'. '401' is greater than maximum value: 400."; x-amzn-errortype 'ValidationException'.

Cluster service=securityhub|GetFindingsV2|status=403->400|keys=$.message,$headers.x-amzn-errortype,status - fixture securityhub-findings-v2-refusal, step task#3, expected_status 403, actual_status 400. Detail: expected $.message 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:GetFindings', got "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."; x-amzn-errortype 'ValidationException'.

Cluster service=securityhub|ListExportJobsV2|status=400->403|keys=$.message,$headers.x-amzn-errortype,status - fixture securityhub-list-export-jobs-v2-invalid-query, steps task#3 and task#4, expected_status 400, actual_status 403. Detail: expected $.message "1 validation error detected: Value 'PENDING' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, CANCELLED, FAILED, RUNNING]", got 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: securityhub:ListExportJobsV2'; x-amzn-errortype 'AccessDeniedException'.

Smithy corroboration (services/service-com-amazonaws-securityhub-securityhubapiservice/smithy-model/com-amazonaws-securityhub-securityhubapiservice.json): ListAutomationRulesV2 GET /automationrulesv2/list errors {AccessDeniedException 403, ConflictException 409, ValidationException 400, ...}; GetFindingStatisticsV2 POST /findingsv2/statistics, MaxStatisticResults @range 1..400, errors {AccessDeniedException 403, ValidationException 400, ...}; GetFindingsV2 POST /findingsv2, MaxResults @range 1..100, same error set; ListExportJobsV2 GET /exportjobsv2, Status @httpQuery -> ExportStatus enum, errors {AccessDeniedException 403, ValidationException 400, ...}. All four refusals are modeled on every operation, so which one is emitted is the emulator's choice, and in each cluster it chooses the opposite of what the recording shows. Account ids, principal ARNs and the specific out-of-range numbers above are this recording's values filling the message templates, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout (replay_wire_corpus against trace set simparity-wire-aws-v1).
2. Replay fixture securityhub-automation-rules-v2-list-refusals, step task#3: GET /automationrulesv2/list against an account with no Security Hub V2 hub. Observe 403 AccessDeniedException where the recording has 409 ConflictException 'Security Hub V2 is not enabled for <accountId>'.
3. Replay securityhub-finding-statistics-v2-refusal, step task#3: POST /findingsv2/statistics with MaxStatisticResults above the modeled maximum from a principal not authorized for securityhub:GetAdhocInsightResults. Observe 400 ValidationException where the recording has 403 AccessDeniedException.
4. Replay securityhub-findings-v2-refusal, step task#3: POST /findingsv2 with MaxResults above the modeled maximum from a principal not authorized for securityhub:GetFindings. Observe 400 ValidationException where the recording has 403 AccessDeniedException.
5. Replay securityhub-list-export-jobs-v2-invalid-query, steps task#3 and task#4: GET /exportjobsv2?Status=<off-enum value>. Observe 403 AccessDeniedException where the recording has 400 ValidationException naming the accepted ExportStatus set.
