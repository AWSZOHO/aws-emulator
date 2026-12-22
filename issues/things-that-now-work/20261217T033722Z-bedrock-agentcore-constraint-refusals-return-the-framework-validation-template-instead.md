Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-capacity-provider-session-delete-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-capacity-provider-session-delete-refusals bedrock-agentcore-dataset-generation-delete-identifier-bounds delete-dataset-generation-id-charset-and-suffix-refused bedrock-agentcore-dataset-generation-read-identifier-bounds get-dataset-generation-id-charset-and-suffix-refused bedrock-agentcore-list-dataset-generations-dataset-id-character-class list-recommendations-next-token-pattern-edge payment-balance-chain-and-token-enum-edges bedrock-agentcore-runtime-command-account-id-pattern batch-create-memory-records-string-list-member-bound-before-memory-lookup bedrock-agentcore-browser-proxy-domain-pattern-length-limit
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|DeleteCapacityProviderSession|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|DeleteDatasetGeneration|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|ListDatasetGenerations|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|ListRecommendations|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetPaymentInstrumentBalance|4xx->4xx|$.Message
Issue-Key: bedrock-agentcore|BatchCreateMemoryRecords|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|StartBrowserSession|4xx->4xx|$.message
Issue-Related: 20261217T033722Z-bedrock-agentcore-request-validation-preempts-authorization-payments-and-cross-account.md
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# Constraint refusals return the framework validation template instead of AWS's operation-specific message text

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCapacityProviderSession

## Description
9 causes. The status is right in every one of these; the MESSAGE is wrong. The emulator renders every refusal from one generic template ("1 validation error detected: Value at '<member>' failed to satisfy constraint: ..." with the raw Smithy pattern/length echoed, or an internal phrasing), whereas AWS words these particular refusals operation-specifically, names the resource by ARN, or reports the member path and the constraint set differently. An error message is a requirement: clients and SDK tests match on it.

Cause 1 of 9: DeleteCapacityProviderSession — malformed capacityProviderId.
  AWS: Smithy: DeleteCapacityProviderSession.capacityProviderId @pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$, @length 12..59, httpLabel; error ValidationException 400. Recorded response: HTTP 400 with message 'Invalid capacity provider ID format' — entirely fixed text, no variable part.
  Emulator: HTTP 400 with "1 validation error detected: Value at 'capacityProviderId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}".
  Why: a client asserting on AWS's short message never matches.
  Fix: DeleteCapacityProviderSession validation — emit the operation's own message for the identifier-format rule.
  Traces: bedrock-agentcore-capacity-provider-session-delete-refusals#task#2.

Cause 2 of 9: DeleteDatasetGeneration — malformed datasetId.
  AWS: Smithy: DeleteDatasetGeneration.datasetId @pattern ^[a-zA-Z0-9_-]{1,110}$ (httpLabel); error ValidationException 400. Recorded response: HTTP 400, message 'Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens' — fixed text whose bounds (1, 110) come from the member's pattern.
  Emulator: HTTP 400, "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{1,110}".
  Fix: DeleteDatasetGeneration validation — use the dataset-id prose message.
  Why: as cause 1.
  Traces: bedrock-agentcore-dataset-generation-delete-identifier-bounds#task#3 (cluster also covers delete-dataset-generation-id-charset-and-suffix-refused#task#3).

Cause 3 of 9: GetDatasetGeneration — same datasetId rule, same divergence.
  AWS: Smithy: GetDatasetGeneration.datasetId @pattern ^[a-zA-Z0-9_-]{1,110}$. Recorded: HTTP 400 'Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens'.
  Emulator: the generic "1 validation error detected: Value at 'datasetId' ... regular expression pattern: [a-zA-Z0-9_-]{1,110}".
  Why: as cause 1.
  Fix: GetDatasetGeneration validation (shared dataset-id validator).
  Traces: bedrock-agentcore-dataset-generation-read-identifier-bounds#task#3 (cluster also covers get-dataset-generation-id-charset-and-suffix-refused#task#3).

Cause 4 of 9: ListDatasetGenerations — same datasetId rule.
  AWS: Recorded: HTTP 400 'Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens'.
  Emulator: the generic pattern template.
  Why: as cause 1.
  Fix: ListDatasetGenerations validation (shared dataset-id validator).
  Traces: bedrock-agentcore-list-dataset-generations-dataset-id-character-class#task#3.

Cause 5 of 9: ListRecommendations — a nextToken that this emulator did not issue.
  AWS: Smithy: ListRecommendations.nextToken -> NextToken @length 1..2048 @pattern ^\\S*$, paginated(inputToken=nextToken); error ValidationException 400. Recorded response: HTTP 400 with message 'Invalid nextToken' — fixed text only; AWS does not disclose token provenance.
  Emulator: HTTP 400 with 'nextToken is not a token this operation issued'.
  Why: pagination clients that special-case AWS's 'Invalid nextToken' do not recognise the refusal.
  Fix: ListRecommendations handler/pagination-token validation — emit 'Invalid nextToken'.
  Traces: list-recommendations-next-token-pattern-edge#task#2. (Open issue 20261216T194527Z-bedrock-agentcore-control-invalid-pagination-tokens-rejected-with-wrong-message-and.md reports the analogous control-plane fault and does not cover this data-plane operation.)

Cause 6 of 9: GetPaymentInstrumentBalance — a JSON number supplied where a string member is modeled.
  AWS: recorded behavior only (a deserialization refusal is not modeled). Recorded response: HTTP 400 whose body key is 'Message' (capital M) with AWS's coercion text 'NUMBER_VALUE cannot be converted to String' — fixed text; the 'NUMBER_VALUE' token names the JSON type found, not the value.
  Emulator: HTTP 400 with 'expected string, got number' and x-amzn-errortype 'ValidationException'.
  Why: the deserializer-level refusal is reported with emulator-internal wording, so clients cannot tell a type-coercion failure from a constraint failure.
  Fix: the JSON deserializer for the payments input shapes — emit AWS's '<JSON_TYPE> cannot be converted to <TargetType>' text.
  Traces: payment-balance-chain-and-token-enum-edges#task#4.

Cause 7 of 9: InvokeAgentRuntimeCommand — the not-found message identifies the agent by bare name instead of by ARN.
  AWS: Smithy: InvokeAgentRuntimeCommand.agentRuntimeArn (httpLabel), ResourceNotFoundException 404. Recorded response: HTTP 404, message "No endpoint or agent found with qualifier '<qualifier>' for agent '<agentRuntimeArn>'" — fixed text with two variable parts: the resolved qualifier (default 'DEFAULT') and the agent runtime ARN exactly as supplied in the request path.
  Emulator: same status and same template but substitutes only the runtime NAME for the second slot (the ARN's trailing resource id), dropping the arn:aws:bedrock-agentcore:<region>:<account>:runtime/ prefix.
  Why: a client that echoes or parses the ARN out of the message gets an unqualified name, and log-based correlation by ARN fails.
  Fix: InvokeAgentRuntimeCommand handler's not-found path — format the message with the request's ARN, not the parsed name. (Open issue 20261102T113600Z-bedrock-agentcore-agentcore-not-found-refusals-diverge-wrong-status-wrong.md owns the InvokeAgentRuntime instances of this template; this InvokeAgentRuntimeCommand step is not covered by it.)
  Traces: bedrock-agentcore-runtime-command-account-id-pattern#task#4.

Cause 8 of 9: BatchCreateMemoryRecords — nested list-member constraint message reports the wrong path and only one constraint.
  AWS: Smithy: BatchCreateMemoryRecords records[].metadata.labels[].stringListValue members are length/pattern constrained; ValidationException 400. Recorded response: HTTP 400 whose message names the path of the CONSTRAINED MEMBER itself ('records.1.member.metadata.labels.member.stringListValue') and lists the full constraint set for that member: "Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\\s._:/=+@-]*]".
  Emulator: HTTP 400 naming the offending ELEMENT path ('...stringListValue.1.member') and reporting only the single violated bound: 'Member must have length less than or equal to 64'.
  Why: clients and conformance tests that key on the member path or on the bracketed constraint list see a different error for the same input.
  Fix: the shared validation-message formatter for list-of-constrained-member shapes — render the collection member's path with the aggregated constraint list.
  Traces: batch-create-memory-records-string-list-member-bound-before-memory-lookup#task#1. (Open issue 20261216T200854Z-bedrock-agentcore-9-net-new-memory-data-plane.md mentions per-element constraint messages for other memory operations; this step is not covered by it.)

Cause 9 of 9: StartBrowserSession — same nested-member formatting fault on proxy domain patterns.
  AWS: Smithy: StartBrowserSession proxyConfiguration.proxies[].externalProxy.domainPatterns members are @length 1..253 with a hostname @pattern. Recorded response: HTTP 400 naming '...externalProxy.domainPatterns' with the full bracketed set "[Member must have length less than or equal to 253, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (\\.)?[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}[a-zA-Z0-9])?(\\.[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}[a-zA-Z0-9])?)*, Member must not be null]".
  Emulator: HTTP 400 naming '...domainPatterns.1.member' with only 'Member must have length less than or equal to 253'.
  Why: as cause 8.
  Fix: same shared validation-message formatter, reached from StartBrowserSession's proxy-configuration validation.
  Traces: bedrock-agentcore-browser-proxy-domain-pattern-length-limit#task#3.

## Evidence
DeleteCapacityProviderSession 400: expected 'Invalid capacity provider ID format', got "1 validation error detected: Value at 'capacityProviderId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}".
DeleteDatasetGeneration / GetDatasetGeneration / ListDatasetGenerations 400: expected 'Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens', got "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{1,110}".
ListRecommendations 400: expected 'Invalid nextToken', got 'nextToken is not a token this operation issued'.
GetPaymentInstrumentBalance 400: expected $.Message 'NUMBER_VALUE cannot be converted to String', got 'expected string, got number'.
InvokeAgentRuntimeCommand 404: expected "No endpoint or agent found with qualifier 'DEFAULT' for agent 'arn:aws:bedrock-agentcore:<region>:<account>:runtime/<name>'", got the same text with the bare '<name>'.
BatchCreateMemoryRecords 400: expected path '...labels.member.stringListValue' + bracketed 3-constraint set, got path '...stringListValue.1.member' + single length constraint.
StartBrowserSession 400: expected path '...externalProxy.domainPatterns' + bracketed 4-constraint set, got '...domainPatterns.1.member' + single length constraint.

## Steps to Reproduce
1. Replay bedrock-agentcore-capacity-provider-session-delete-refusals#task#2 (representative).
2. Replay bedrock-agentcore-dataset-generation-delete-identifier-bounds#task#3, bedrock-agentcore-dataset-generation-read-identifier-bounds#task#3, bedrock-agentcore-list-dataset-generations-dataset-id-character-class#task#3, list-recommendations-next-token-pattern-edge#task#2, payment-balance-chain-and-token-enum-edges#task#4, bedrock-agentcore-runtime-command-account-id-pattern#task#4, batch-create-memory-records-string-list-member-bound-before-memory-lookup#task#1, bedrock-agentcore-browser-proxy-domain-pattern-length-limit#task#3.
3. For each, compare only the response message/path text against the recording; the HTTP status already matches.
