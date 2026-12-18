Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__bedrock.appsync-bedrock-request-without-operation-rejected appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message
Issue-Key: appsync__bedrock.appsync-bedrock-request-without-operation-rejected|run#25|AssertionError|assert status == 200 and not answer.get("errors"), f"the control query failed: {answer!r}"
Issue-Key: appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message|_model_body#28|AssertionError|raise AssertionError(f"the resolver returned no model body: {status} {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# AppSync resolvers bound to an AMAZON_BEDROCK_RUNTIME data source are never executed

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeModel

## Description
Cause 1 of 1: an AppSync field whose resolver is attached to a data source of type AMAZON_BEDROCK_RUNTIME never calls Bedrock Runtime.

AWS: a JS resolver on an AMAZON_BEDROCK_RUNTIME data source returns a request object carrying `operation` ('InvokeModel' or 'Converse') plus `modelId` and `body`; AppSync calls Bedrock Runtime with it and the field resolves to the model's result (`ctx.result`), including the guardrail's withheld-output message when a guardrail intervenes. A request object that omits `operation` is refused at the field with `errorType` "Code" and the message "Value for field '$[operation]' not found." (recorded behavior only; reference: AppSync Bedrock resolver reference). Fixed text of that refusal is the whole sentence; its only variable part is the field path `$[operation]`.
Emulator: every field backed by such a data source resolves to `data.<field> = null` with `errors[0].message = "This endpoint does not call the AMAZON_BEDROCK_RUNTIME data source <dataSourceName>."` and no errorType, so even the positive control (a request object WITH operation: 'InvokeModel') fails and the missing-operation refusal is never reached. The data source name in the message is the only value taken from state.
Why: a client that wires a GraphQL field to Bedrock through AppSync gets a null field and a non-AWS error string for every call — neither the success path nor the documented field-level rejection can be exercised, so resolver code that branches on `ctx.error.type` or on the model's answer is untestable.
Fix: the AppSync resolver-execution path for data sources of type AMAZON_BEDROCK_RUNTIME (resolver invocation/data-source dispatch), which must evaluate the request object, validate `operation`, and call the Bedrock Runtime emulator.
Traces: appsync__bedrock.appsync-bedrock-request-without-operation-rejected, appsync__bedrock.appsync-invoke-model-guardrail-answers-with-its-withheld-message

## Evidence
Check appsync-bedrock-request-without-operation-rejected: control query expected 200 with a model answer, got {'data': {'withOperation': None}, 'errors': [{'path': ['withOperation'], 'message': 'This endpoint does not call the AMAZON_BEDROCK_RUNTIME data source runtime.', ...}]}.
Check appsync-invoke-model-guardrail-answers-with-its-withheld-message: expected the resolver to return a model body, got 200 {'data': {'ask': None}, 'errors': [{'path': ['ask'], 'message': 'This endpoint does not call the AMAZON_BEDROCK_RUNTIME data source models.', ...}]}.
Expected for the negative case: errorType 'Code' and message "Value for field '$[operation]' not found."

## Steps to Reproduce
1. CreateGraphqlApi with API_KEY auth and a schema exposing a String field taking a prompt.
2. CreateDataSource of type AMAZON_BEDROCK_RUNTIME with a role allowing bedrock:InvokeModel.
3. CreateResolver (APPSYNC_JS) whose request() returns {operation: 'InvokeModel', modelId: <inference profile or model id>, body: {messages: [...], inferenceConfig: {maxTokens: 8}}}.
4. POST the GraphQL query with the x-api-key header: AWS answers the model's text; the emulator answers data=null with "This endpoint does not call the AMAZON_BEDROCK_RUNTIME data source <name>."
5. Drop `operation` from the request object and repeat: AWS refuses at the field with errorType Code and "Value for field '$[operation]' not found."
