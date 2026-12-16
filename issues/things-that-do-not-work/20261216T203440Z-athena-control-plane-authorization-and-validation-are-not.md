Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.batch-get-query-execution-refuses-entry-from-workgroup-caller-cannot-access athena.batch-get-query-execution-refuses-every-entry-when-no-workgroup-is-accessible athena.duckdb-workgroup-reserved-names-rejected athena.list-table-metadata-attributes-without-name-rejected athena.start-session-token-reused-in-another-workgroup-rejected athena.list-data-catalogs-summary-agrees-with-get-data-catalog athena.start-calculation-token-reuse-with-changed-code-returns-first-calculation athena.start-calculation-with-both-code-block-members-runs-configuration-code
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.batch-get-query-execution-refuses-entry-from-workgroup-caller-cannot-access|run#14|AssertionError|assert returned == [(allowed_q, allowed_wg, "SUCCEEDED")], (
Issue-Key: athena.batch-get-query-execution-refuses-every-entry-when-no-workgroup-is-accessible|run#18|AssertionError|assert [e["QueryExecutionId"] for e in neighbour["QueryExecutions"]] == [allowed_q], (
Issue-Key: athena.duckdb-workgroup-reserved-names-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Key: athena.list-table-metadata-attributes-without-name-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: athena.start-session-token-reused-in-another-workgroup-rejected|_refusal#13|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: athena.list-data-catalogs-summary-agrees-with-get-data-catalog|run#7|AssertionError|assert detail.get("Status") == _GET_STATUS[kind], (
Issue-Key: athena|StartCalculationExecution|InvalidRequestException
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena: control-plane authorization and validation are not enforced, and two StartCalculationExecution requests AWS accepts are refused (7 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetQueryExecution

## Description
Seven net-new root causes on the Athena control plane: five requests AWS refuses (or scopes) are admitted in full, and two requests AWS accepts are refused.

Cause 1 of 7: BatchGetQueryExecution ignores the caller's workgroup-scoped permissions.
AWS (Smithy: BatchGetQueryExecution returns QueryExecutions plus UnprocessedQueryExecutionIds): a caller whose IAM policy grants athena:GetQueryExecution only on one workgroup gets just the permitted executions in QueryExecutions, and every withheld id comes back in UnprocessedQueryExecutionIds with ErrorCode 'UNAUTHORIZED' and ErrorMessage 'Access to QueryExecution <query-execution-id> is not authorized' (fixed text around the requested id). Reading the same id alone with GetQueryExecution is refused AccessDeniedException 'You are not authorized to perform: athena:GetQueryExecution on the resource. After your AWS administrator or you have updated your permissions, please try again.'
Emulator: the mixed batch returned both executions and left UnprocessedQueryExecutionIds empty; a batch naming only withheld executions returned all of them.
Why: a least-privilege caller reads query text, output locations and statistics from workgroups it has no grant on — a cross-tenant disclosure.
Fix: the BatchGetQueryExecution handler's per-entry authorization and its unprocessed-entry construction.
Traces: athena.batch-get-query-execution-refuses-entry-from-workgroup-caller-cannot-access, athena.batch-get-query-execution-refuses-every-entry-when-no-workgroup-is-accessible

Cause 2 of 7: CreateWorkGroup accepts the reserved DuckDB names.
AWS: a workgroup cannot be named duckdb, athena-duckdb or athenaduckdb in any case; CreateWorkGroup is refused InvalidRequestException 'WorkGroup name is not supported' and GetWorkGroup on that name then answers InvalidRequestException 'WorkGroup is not found.'
Emulator: CreateWorkGroup(Name='DuckDB', ...) answered HTTP 200 with an empty body and the workgroup exists.
Fix: the CreateWorkGroup name validation.
Traces: athena.duckdb-workgroup-reserved-names-rejected

Cause 3 of 7: ListTableMetadata accepts AttributesToGet that omits NAME.
AWS (Smithy: ListTableMetadata.AttributesToGet @length min 1 max 2; error MetadataException): AttributesToGet=['TABLE_TYPE'] is refused MetadataException 'AttributesToGet must contain NAME. (Service: AmazonDataCatalog; Status Code: 400; Error Code: InvalidInputException; Request ID: <request-id>; Proxy: null)' — all fixed text except the request id.
Emulator: HTTP 200 with TableMetadataList [{'Name': ..., 'TableType': 'VIRTUAL_VIEW'}].
Fix: the ListTableMetadata input validation.
Traces: athena.list-table-metadata-attributes-without-name-rejected

Cause 4 of 7: a ClientRequestToken already bound to a session is reusable in another workgroup.
AWS: StartSession in a second workgroup with a token that already identifies a session in the first is refused InvalidRequestException 'The resourceGroup doesn't have access to the session.', and the second workgroup lists no session.
Emulator: HTTP 200 with a brand-new session ('SessionId': 'f2020d92-8fb3-402c-be99-ebcec15e1b2d', 'State': 'CREATING').
Why: idempotency tokens are not scoped to the session's owner, so a retry crossing workgroups silently creates billable capacity.
Fix: the StartSession idempotency-token lookup and its workgroup ownership check.
Traces: athena.start-session-token-reused-in-another-workgroup-rejected

Cause 5 of 7: GetDataCatalog reports Status for a LAMBDA catalog.
AWS (Smithy: GetDataCatalog returns DataCatalog, whose Status is optional): ListDataCatalogs summarises both GLUE and LAMBDA catalogs with Status CREATE_COMPLETE, but GetDataCatalog carries Status only for a GLUE catalog and omits it for a LAMBDA one.
Emulator: GetDataCatalog on the LAMBDA catalog returned Status 'CREATE_COMPLETE'.
Fix: the GetDataCatalog serializer's per-type projection.
Traces: athena.list-data-catalogs-summary-agrees-with-get-data-catalog

Cause 6 of 7: StartCalculationExecution refuses a reused ClientRequestToken instead of returning the first calculation.
AWS (Smithy: StartCalculationExecution.ClientRequestToken is an IdempotencyToken @length 32-128): resubmitting a used token — even with a different CodeBlock — returns the FIRST calculation's CalculationExecutionId and starts nothing new.
Emulator: HTTP 400 InvalidRequestException 'Idempotent parameters do not match'.
Why: a client retrying after a timeout gets an error instead of its original calculation.
Fix: the StartCalculationExecution idempotency path.
Traces: athena.start-calculation-token-reuse-with-changed-code-returns-first-calculation

Cause 7 of 7: StartCalculationExecution refuses a request carrying both CodeBlock members.
AWS (Smithy: CalculationConfiguration is marked @deprecated, CodeBlock @length max 68000): a request sending both CodeBlock and CalculationConfiguration.CodeBlock is accepted and runs the CalculationConfiguration code.
Emulator: HTTP 400 InvalidRequestException 'Either CodeBlock or CalculationConfiguration.CodeBlock must be specified, but not both.'
Why: SDK callers still sending the deprecated member cannot start any calculation.
Fix: the StartCalculationExecution input handling / member precedence.
Traces: athena.start-calculation-with-both-code-block-members-runs-configuration-code

## Evidence
1. expected QueryExecutions == [the permitted id] and UnprocessedQueryExecutionIds == [{'QueryExecutionId': <withheld>, 'ErrorCode': 'UNAUTHORIZED', 'ErrorMessage': 'Access to QueryExecution <withheld> is not authorized'}] | got 2 executions [(False, 'SUCCEEDED'), (True, 'SUCCEEDED')] (permitted-workgroup?, state) and no unprocessed entries; the all-withheld batch likewise 'returned 2 execution(s), expected 1'.
2. expected ('InvalidRequestException', 'WorkGroup name is not supported') | got HTTP 200, content-length 2 (empty JSON body).
3. expected ('MetadataException', 'AttributesToGet must contain NAME. (Service: AmazonDataCatalog; Status Code: 400; Error Code: InvalidInputException; Request ID: <request-id>; Proxy: null)') | got HTTP 200 'TableMetadataList': [{'Name': '<view>', 'TableType': 'VIRTUAL_VIEW'}].
4. expected ('InvalidRequestException', "The resourceGroup doesn't have access to the session.") | got HTTP 200 {'SessionId': 'f2020d92-...', 'State': 'CREATING'}.
5. expected GetDataCatalog Status None for a LAMBDA catalog | got 'CREATE_COMPLETE'.
6. expected the first CalculationExecutionId returned | got InvalidRequestException 'Idempotent parameters do not match'.
7. expected the calculation to run the CalculationConfiguration code | got InvalidRequestException 'Either CodeBlock or CalculationConfiguration.CodeBlock must be specified, but not both.'

## Steps to Reproduce
1. Run one query in workgroup A and one in workgroup B; assume a role whose policy allows athena:GetQueryExecution/BatchGetQueryExecution only on workgroup A; call BatchGetQueryExecution([B_id, A_id]) with that role.
2. CreateWorkGroup(Name='DuckDB'|'duckdb'|'athena-duckdb'|'athenaduckdb', Configuration={'EngineVersion': {'SelectedEngineVersion': 'DuckDB'}}).
3. ListTableMetadata(CatalogName='AwsDataCatalog', DatabaseName=<db>, AttributesToGet=['TABLE_TYPE']).
4. StartSession(WorkGroup=A, ClientRequestToken=T); then StartSession(WorkGroup=B, ClientRequestToken=T).
5. CreateDataCatalog(Type='LAMBDA', ...) then GetDataCatalog(Name=<that catalog>).
6. StartCalculationExecution(SessionId=S, CodeBlock='print(1)', ClientRequestToken=T); repeat with CodeBlock='print(2)' and the same token.
7. StartCalculationExecution(SessionId=S, CodeBlock='print(1)', CalculationConfiguration={'CodeBlock': 'print(2)'}).
