Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one|run#12|AssertionError|assert got == ("ValidationException", "Invalid `nextToken` provided."), f"a nextToken ListAgentSpaces never issued answered {got!r}"
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: f43118c40e24e584dfa9bf8abddb74e4f4a38918

# devops-agent ListAgentSpaces still refuses an unissued nextToken with "Invalid pagination token format" instead of AWS's "Invalid `nextToken` provided."

> _Note: this issue was identified against the code base at commit `f43118c40e24e584dfa9bf8abddb74e4f4a38918`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgentSpaces

## Description
REOPENS 20261217T043344Z-devops-agent-listagentspaces-forged-nexttoken-refused-with-wrong.md: its fix left the call refused. ListAgentSpaces still answers a `nextToken` it never issued with the wrong ValidationException message, exactly as that resolved issue described; this is not a new defect.

Cause 1 of 1: the fixed text of the ValidationException message ListAgentSpaces words its "this nextToken is not one I issued" refusal in. Failing check: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one.

AWS: Smithy — ListAgentSpaces input member `nextToken` (target NextToken, @length(min 1, max 2048), bound @httpQuery("nextToken")), @paginated(inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: agentSpaces); modeled refusal ValidationException, @error(client), httpError 400 ("The input fails to satisfy the constraints specified by the service."). The model does not state the refusal text, so the required wording is recorded behavior only: a well-formed token within NextToken's 1..2048 length that the service never issued is refused with HTTP 400, error code `ValidationException`, and the message `Invalid `nextToken` provided.` That message is WHOLLY FIXED text — it has no variable part: it echoes neither the offending token value nor the member name, names no limit, and carries no `fieldList`. Status (400) and code (ValidationException) are already correct in the emulator; only the message text diverges.

Emulator: the same call answers HTTP 400 / `ValidationException` with the message `Invalid pagination token format`. The check asserted (code, message) == ("ValidationException", "Invalid `nextToken` provided.") and got ('ValidationException', 'Invalid pagination token format'). The wording reaches the response through this service's single shared non-asset pagination-refusal constant, which the handler raises verbatim, so ListAgentSpaces is wearing another operation's recorded wording.

Why: a client that classifies a stale or forged cursor by the refusal text — a pagination wrapper that restarts a walk when the service says the cursor is unreadable, a retry/alarm matcher, or a test asserting on Error.Message recorded against AWS — does not recognise the emulator's refusal and silently takes the wrong branch. Status and code match, so the divergence is invisible until a consumer reads the message. The rest of the pagination contract holds (the genuine issued token still resumes correctly after the refusal), so the message is the only observable divergence and it is exactly the part such a client reads.

Fix: the refusal raised in the ListAgentSpaces handler's `nextToken` decode path. NOTE FOR THE FIXER — this is why the previous fix did not stick: ListAgentSpaces must NOT share one message constant with the other non-asset listings. The open issues 20261220T163716Z-devops-agent-every-non-asset-listing-refuses-an.md and 20261221T115935Z-devops-agent-listings-refuse-an-unissued-nexttoken-with.md record that ListBacklogTasks/ListGoals/ListJournalRecords/ListTriggers/ListChats word this refusal `Invalid pagination token format`, while the recording for ListAgentSpaces words it `Invalid `nextToken` provided.`; retuning the one shared constant satisfies one group at the other's expense. Give ListAgentSpaces its own recorded wording (and correct the constant's doc comment, which still claims every other listing shares its words). Nothing about the status, error code, absent fieldList or paging behaviour changes. Leave the asset-plane constants alone.

Traces: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one (mismatch). Citations: services/service-com-amazonaws-devopsagent-devopsagent/src/ops/list_agent_spaces.rs:172-180 raises ValidationException { message: crate::state::INVALID_PAGINATION_TOKEN_MESSAGE, field_list: None }; services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2705 defines that constant as "Invalid pagination token format".

## Evidence
Failing check devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one (verdict: mismatch), in check_devops_agent_list_agent_spaces_refuses_forged_token_but_resumes_issued_one.py line 103:

  assert got == ("ValidationException", "Invalid `nextToken` provided."), f"a nextToken ListAgentSpaces never issued answered {got!r}"
  AssertionError: a nextToken ListAgentSpaces never issued answered ('ValidationException', 'Invalid pagination token format')

Request (after two agent spaces were created and the listing walked one item at a time, which passed):
  ListAgentSpaces(maxResults=1, nextToken=<a well-formed token within NextToken's 1..2048 length that the service never issued>)

Expected (AWS, recorded): HTTP 400, Error.Code `ValidationException`, Error.Message exactly `Invalid `nextToken` provided.` — fixed text in full; variable parts: none (no token value, no member name, no limit), and no fieldList.
Actual (emulator): HTTP 400, Error.Code `ValidationException`, Error.Message `Invalid pagination token format`.

Everything else in the check passed: maxResults=1 yields one-item pages, each created space is listed exactly once with the name and description it was created with, and the genuine issued token re-sent after the refusal still returns the same single space — so only the refusal's message diverges.

Source of the emulator's text: services/service-com-amazonaws-devopsagent-devopsagent/src/ops/list_agent_spaces.rs:176 (raises crate::state::INVALID_PAGINATION_TOKEN_MESSAGE) and services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2705 (the constant's value).

## Steps to Reproduce
1. Boot the emulator from this checkout and point a devops-agent client at it.
2. CreateAgentSpace twice with any unique names and descriptions, so the listing has more than one page at maxResults=1.
3. Walk ListAgentSpaces(maxResults=1), following each returned nextToken, to confirm paging works and to capture a genuine issued token.
4. Call ListAgentSpaces(maxResults=1, nextToken="Zm9yZ2VkLXBhZ2UtbWFya2VyLTAwMDE=") — a well-formed token inside the modeled 1..2048 length that the service never issued.
5. Observe the refusal: HTTP 400 / ValidationException with message "Invalid pagination token format" where AWS answers HTTP 400 / ValidationException with message "Invalid `nextToken` provided." (no fieldList in either).
6. Re-send the genuine token from step 3 and confirm it still returns the same single space — that part already matches AWS and must keep working after the fix.
7. Re-replay behavioral check devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one to confirm the fix, and re-replay the non-asset listing checks named in 20261220T163716Z-devops-agent-every-non-asset-listing-refuses-an.md to confirm their wording was not broken by the change.
