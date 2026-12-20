Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.list-recommendations-pages-own-recommendations-once
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.list-recommendations-pages-own-recommendations-once|_walk_to_end#5|AssertionError|raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: aa09159304a73eb97581b75e62ba41e7914191f1

# ListRecommendations: a maxResults=2 nextToken walk never reaches a last page reporting the jobs StartRecommendation just accepted

> _Note: this issue was identified against the code base at commit `aa09159304a73eb97581b75e62ba41e7914191f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendations

## Description
One net-new cause in the bedrock-agentcore recommendation listing surface.

Cause 1 of 1: a ListRecommendations walk at maxResults=2 does not terminate on a page that reports the recommendation jobs the same caller just started, so a client paging the listing never sees its own jobs and never reaches a page without a nextToken inside its request budget.

AWS: Smithy: ListRecommendations GET /recommendations, @http code 200; input maxResults (Integer, @range 1..100, httpQuery maxResults), nextToken (NextToken, @length 1..2048, @pattern ^\S*$, httpQuery nextToken), statusFilter (RecommendationStatus, httpQuery status); output recommendationSummaries (RecommendationSummaryList, required) and nextToken (same constraints); @paginated {items: recommendationSummaries, inputToken: nextToken, outputToken: nextToken, pageSize: maxResults}. The documented contract for nextToken is "If the total number of results is greater than the maxResults value provided in the request, use this token when making another request" — i.e. a token is present only while results remain, so following the chain from the first page terminates on a page carrying none. StartRecommendation is POST /recommendations @http code 202 with required recommendationId (pattern ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$) and status (RecommendationStatus: PENDING | IN_PROGRESS | COMPLETED | FAILED | DELETING); a job the service accepted with 202 is a job the account holds, and ListRecommendations "Lists all recommendations in the account" — so each accepted job appears on exactly one page of a walk, and three jobs at maxResults=2 occupy at least two pages. Recorded behavior: against AWS the check starts three jobs, walks the token chain to a page with no nextToken, and finds all three ids, each on exactly one page.

Emulator: the walk cannot be completed. The check starts three jobs (StartRecommendation answers successfully — the returned recommendationIds satisfy the modeled pattern, so this is NOT the StartRecommendation timestamp refusal already filed as 20261029T215145Z-bedrock-agentcore-startrecommendation-rejects-rfc3339-timestamps-modeled-as-timestampformat-date.md, whose cause 1 is a cloudwatchLogs date-time member this check does not send), then pages with maxResults=2 and re-reads the chain until the three ids appear. It never gets a completed walk containing them: the check aborts inside the walk with `AssertionError: listing still had a nextToken after 0 pages`, raised by its own guard when the remaining request budget drops below 120s with the walk still unfinished. So either the token chain does not reach a page without a nextToken, or the pages it does report omit the jobs this caller just started while the re-reads consume the whole budget. Hypothesis (neither the model nor the recording states this): the per-page work and the token chain cut from `recommendations_newest_first()` can be walked but the listed page never contains the newest jobs, or the chain is re-issued endlessly; a fixer should assert the terminating-walk property directly (start N jobs, page at maxResults=2, require a final page with no nextToken whose union contains every started id exactly once).

Why: a client that pages ListRecommendations — which is how the SDK paginator and the console list jobs — either loops forever on nextToken or never observes the job it just started, so no caller can enumerate its recommendation jobs. Both the per-page-size contract and the "each job on exactly one page" contract are unobservable here, and the failure is silent: the service keeps answering 200 with a token instead of reporting a last page.

Fix: the ListRecommendations handler and the pagination it cuts its page from (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/list_recommendations.rs, with crate::state::paginate_with / encode_next_token / decode_next_token and ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::recommendations_newest_first in src/state.rs and src/state/recommendations.rs) — the walk must terminate on a page that carries no nextToken, every page must carry at most maxResults summaries, and every job StartRecommendation accepted must appear on exactly one page of that walk.

Traces: bedrock-agentcore.list-recommendations-pages-own-recommendations-once.

## Evidence
Failing check bedrock-agentcore.list-recommendations-pages-own-recommendations-once [mismatch]:

  File "check_bedrock_agentcore_list_recommendations_pages_own_recommendations_once.py", line 156, in <lambda>
    pages = _hold(lambda: _walk_to_end(ctx, client), ...)
  File "check_bedrock_agentcore_list_recommendations_pages_own_recommendations_once.py", line 116, in _walk_to_end
    raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
  AssertionError: listing still had a nextToken after 0 pages

The three StartRecommendation calls that precede the walk returned recommendationIds matching ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$ (the check asserts the pattern before paging and that assertion did not fire), so the jobs were accepted.

Expected (AWS): list_recommendations(maxResults=2) followed by list_recommendations(maxResults=2, nextToken=...) reaches a page whose response has no nextToken; the union of the pages contains each of the three started recommendationIds exactly once, and no page carries more than 2 summaries.
Actual (emulator): the token walk is still unfinished when the request budget runs out, and the three started ids are not reported by any completed walk.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run bedrock-agentcore.list-recommendations-pages-own-recommendations-once, or by hand:
   a. Call StartRecommendation three times with name matching ^[a-zA-Z][a-zA-Z0-9_-]{0,47}$, type='SYSTEM_PROMPT_RECOMMENDATION' and recommendationConfig={'systemPromptRecommendationConfig': {'systemPrompt': {'text': ...}, 'agentTraces': {'sessionSpans': [...]}, 'evaluationConfig': {'evaluators': [{'evaluatorArn': 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness'}]}}}; record the three recommendationIds.
   b. Call ListRecommendations(maxResults=2), then keep calling it with the returned nextToken until a response carries none, collecting the recommendationIds of each page.
3. AWS: the chain terminates on a page with no nextToken, no page carries more than 2 summaries, and each of the three recorded ids appears on exactly one page. Emulator: the walk does not terminate on such a page with the three ids reported, and the client's time budget is exhausted while the listing is still handing out nextTokens.
