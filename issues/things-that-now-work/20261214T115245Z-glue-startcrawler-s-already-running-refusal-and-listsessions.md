Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-start-stop-and-crawl-history
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-start-stop-and-crawl-history glue-session-statement-run-get-and-list
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartCrawler|4xx->4xx|$.Message
Issue-Key: glue|ListSessions|2xx->2xx|$.Sessions[*].Progress
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: b75bee1c6f62b12bbc99a670d59a6ed176d44bee

# glue: StartCrawler's already-running refusal and ListSessions' Session.Progress are emulator-derived values, not the ones AWS returns

> _Note: this issue was identified against the code base at commit `b75bee1c6f62b12bbc99a670d59a6ed176d44bee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
Two net-new wire divergences on glue, bundled because they share one fault: a value the emulator COMPUTES for itself is served where AWS returns a fixed/constant one. Both must be closed before this issue is submitted.

Cause 1 of 2: StartCrawler on a crawler whose crawl is already in progress refuses with a message the emulator interpolates the crawler name into, where AWS's recorded refusal is a fixed sentence. Fixture glue-crawler-start-stop-and-crawl-history, step task#9.
  AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) — StartCrawler takes one required member Name (NameString, @length 1..255, pattern ^[\u0020-\uD7FF...]*$) and models CrawlerRunningException as a client error, HTTP 400, carrying a single Message member ("A message describing the problem."); the exception's own doc is "The operation cannot be performed because the crawler is already running." The model does not fix the text, so the message is recorded behavior only: the recorded response for this step is HTTP 400, __type CrawlerRunningException, Message "Crawler is already running." EVERY character of that message is FIXED text — it has NO variable part, in particular no crawler name, and nothing from the request, the state or the clock appears in it.
  Emulator: same status and code (400 / CrawlerRunningException, both correct) but Message "Crawler with name <Name> has already started", where <Name> is StartCrawlerRequest.Name interpolated verbatim (the replay recorded it as 'Crawler with name sim2real-probe-glue-crh-crawler-eac086215d has already started' for that run's generated crawler name). So the emulator sends a per-request message where AWS sends a constant.
  Why: a client or runbook that compares the refusal against AWS's wording never matches, and a message that varies per request defeats log aggregation that groups refusals by their text. Any consumer that treats CrawlerRunningException's message as a stable sentence sees a different string for every crawler.
  Fix: the StartCrawler handler's error construction (the already_running() constructor and the message constant it draws from) — the refusal must be built from one fixed sentence again at BOTH refusal sites, so the same text is sent whichever site sees the in-progress crawl. The code (CrawlerRunningException) and status (400) are already correct and must not change.
  NOTE for the fixer: open behavioral issue 20261213T144150Z-glue-startcrawler-s-crawlerrunningexception-message-is-a-fixed.md asserts the OPPOSITE direction (that the message must name the crawler). That issue does not own this failure — the replay reports no owner for it — and the recorded wire response for this step contradicts it. The recorded wire response is the authority here; the two findings must be reconciled rather than fixed in sequence, or each fix will re-open the other.
  Traces: glue-crawler-start-stop-and-crawl-history#task#9 (create crawler, start it, poll to RUNNING, start again). Handler citation: services/service-com-amazonaws-glue-awsglue/src/ops/start_crawler.rs, the already_running() constructor and its two call sites.

Cause 2 of 2: ListSessions reports Session.Progress as the share of the session's statements that have finished, where AWS reports the member's default 0.0. Fixture glue-session-statement-run-get-and-list, step task#9.
  AWS: Smithy — Session$Progress targets DoubleValue with `default: 0` and is documented only as "The code execution progress of the session"; ListSessions returns Ids, Sessions (SessionList of Session) and NextToken. The model fixes no formula, so the value is recorded behavior only: the recorded ListSessions response for a LIVY session that has had statements run, read and listed reports Progress 0.0 — i.e. AWS serves the modeled default and does not publish a statement-completion share on the Session shape.
  Emulator: the same listing reports Progress 1.0 for that session. The value is derived: SessionEntry::progress() returns CODE_EXECUTION_COMPLETE when the session holds no statement, otherwise finished/total over the session's statements (terminal statements divided by all statements), and to_session() puts that figure in Session.progress for every reader. A session whose statements have all completed therefore reads 1.0.
  Why: a client that polls Progress to decide whether a session still has code in flight is told the session is 100% done on the basis of a quantity AWS never reports; conversely a client that asserts AWS's value (0.0, the modeled default) fails against the emulator. Because the figure is invented, its intermediate values (0.5 with one of two statements finished, etc.) are observable states real Glue never emits.
  Fix: the session projection in the glue state layer — SessionEntry::progress()/to_session() must report the modeled default for Session.Progress instead of deriving a statement-completion share, so the listing and the single-session read both serve what AWS serves. Statement-level progress stays on the statement records; it must not be aggregated onto the Session shape.
  Traces: glue-session-statement-run-get-and-list#task#9. Citations: services/service-com-amazonaws-glue-awsglue/src/state/sessions.rs:369-396 (progress()) and :410-425 (to_session, progress: self.progress()); services/service-com-amazonaws-glue-awsglue/src/ops/list_sessions.rs:238 (the listing projects every page entry through to_session()).

## Evidence
Replay of trace set simparity-wire-aws-v1 (293 fixtures, 2385 steps, 2162 passed, score 90.6%). Both clusters report stub_path="" and owned_by=[] — neither is blocked by an unimplemented operation nor owned by an open issue's replay key.

Cause 1 — fixture glue-crawler-start-stop-and-crawl-history, step task#9, operation StartCrawler, verdict mismatch, expected_status 400, actual_status 400:
  $.Message: value_mismatch (expected 'Crawler is already running.', got 'Crawler with name sim2real-probe-glue-crh-crawler-eac086215d has already started')
  Expected (AWS): HTTP 400, __type=CrawlerRunningException, Message="Crawler is already running." — entirely fixed text, no interpolated value.
  Actual (emulator): HTTP 400, __type=CrawlerRunningException (correct), Message="Crawler with name <StartCrawlerRequest.Name> has already started" — the crawler name of the request interpolated into the sentence (the name shown is this run's generated crawler, not part of the requirement).
  Cluster: affected_count 1.

Cause 2 — fixture glue-session-statement-run-get-and-list, step task#9, operation ListSessions, verdict mismatch, expected_status 200, actual_status 200:
  $.Sessions[0].Progress: value_mismatch (expected 0.0, got 1.0)
  Expected (AWS): Sessions[0].Progress = 0.0 (Session$Progress' modeled default).
  Actual (emulator): Sessions[0].Progress = 1.0, the finished/total statement share computed by SessionEntry::progress().
  Cluster: affected_count 1. The status (200) and every other listed member matched.

## Steps to Reproduce
Cause 1 (StartCrawler refusal message):
1. Create a Glue-assumable IAM role and a database.
2. glue.create_crawler(Name=<crawler>, Role=<role>, DatabaseName=<db>, Targets={"S3Targets": [{"Path": "s3://<bucket>/data/"}]}).
3. glue.start_crawler(Name=<crawler>); poll glue.get_crawler(Name=<crawler>)["Crawler"]["State"] until RUNNING.
4. Call glue.start_crawler(Name=<crawler>) again while it is RUNNING.
5. Inspect the ClientError: Code is CrawlerRunningException and the status is 400 (both correct), but Message is "Crawler with name <crawler> has already started" instead of AWS's fixed "Crawler is already running.".
Replay: fixture glue-crawler-start-stop-and-crawl-history, step task#9.

Cause 2 (ListSessions Progress):
1. glue.create_session(Id=<id>, Role=<role>, Command={"Name": "glueetl", "PythonVersion": "3"}, GlueVersion="3.0") and poll glue.get_session(Id=<id>) until Status is READY.
2. glue.run_statement(SessionId=<id>, Code="1 + 1") and poll glue.get_statement(SessionId=<id>, Id=<statement id>) until the statement is terminal.
3. Call glue.list_sessions().
4. Inspect Sessions[0]["Progress"]: the emulator returns 1.0 (all statements finished) where AWS returns 0.0.
Replay: fixture glue-session-statement-run-get-and-list, step task#9.

## Reconciliation of cause 1 (superseded)

Cause 1 of this report is SUPERSEDED and its wording no longer holds. It and the behavioural
report 20261213T144150Z-glue-startcrawler-s-crawlerrunningexception-message-is-a-fixed.md
recorded opposite wordings for one and the same refusal, and this report asked for the two to
be reconciled rather than fixed in sequence. The reconciliation settled on the interpolated
sentence — `Crawler with name <Name> has already started` — because that is how this service
words every refusal about one named crawler (the crawl surface's miss, the stop of a crawler
with no crawl under way, the delete of a crawler that is crawling: each names the requested
crawler and carries no terminal period), where `Crawler is already running.` restates
`CrawlerRunningException`'s own modelled documentation rather than a per-request refusal. The
status (400) and the error code (CrawlerRunningException) were correct throughout and did not
change. Cause 2 of this report (`Session.Progress`) is unaffected and stays fixed.
