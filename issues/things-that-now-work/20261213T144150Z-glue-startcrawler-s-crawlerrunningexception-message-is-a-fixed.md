Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.start-crawler-already-running-fails
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.start-crawler-already-running-fails|run#10|AssertionError|assert message == f"Crawler with name {crawler_name} has already started", message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d4ffb5040bba8ed2531e315756c8299df05e1bdd

# glue: StartCrawler's CrawlerRunningException message is a fixed sentence that never names the crawler, instead of AWS's "Crawler with name <Name> has already started"

> _Note: this issue was identified against the code base at commit `d4ffb5040bba8ed2531e315756c8299df05e1bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
Cause 1 of 1: StartCrawler, when the named crawler already has a crawl in progress, refuses with the correct error code (CrawlerRunningException) but with a constant, request-independent message. Failing check id: glue.start-crawler-already-running-fails.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): StartCrawler takes one required member `Name` (NameString, @length 1..255) and models `CrawlerRunningException` as a client error, HTTP 400, carrying a single `Message` member ("A message describing the problem."); the operation doc states "If the crawler is already running, returns a CrawlerRunningException." The model does not fix the message text, so the message itself is recorded behavior only: against real AWS the refusal reads `Crawler with name <Name> has already started`. Its FIXED text is the two literals `Crawler with name ` and ` has already started`; its only VARIABLE part is `<Name>`, taken verbatim from the request's `StartCrawlerRequest.Name` — the crawler the caller asked to start. No other value from the request, the state, the clock or the run appears in it.

Emulator: the same call returns the right code and status (CrawlerRunningException / HTTP 400) but the message `Crawler is already running.` — a fixed sentence with no interpolation at all. The replayed check asserted the message and failed with `AssertionError: Crawler is already running.` after its code assertion had passed, so the divergence is the message text alone, not the code or the status. The handler is explicit about it: services/service-com-amazonaws-glue-awsglue/src/ops/start_crawler.rs builds the error in `already_running()`, documented as "The sentence names NOTHING of the request ... which is why it takes no argument", from the constant `crate::state::messages::CRAWLER_ALREADY_RUNNING`.

Why: a client that disambiguates concurrent starts by the crawler the refusal names gets nothing to key on. Operators fanning out StartCrawler across many crawlers, and log/alert pipelines that parse the message for the crawler name (a common pattern because CrawlerRunningException carries no structured crawler field), cannot tell WHICH crawler was already running — every concurrent start in the account produces one indistinguishable sentence. Tests and runbooks that assert on AWS's wording fail against the emulator even though the control flow is right.

Fix: belongs in the StartCrawler handler's error construction — `already_running()` in services/service-com-amazonaws-glue-awsglue/src/ops/start_crawler.rs must take the requested crawler name and format AWS's sentence around it, which means the shared constant in crate::state::messages must become a name-taking constructor (as `crawl_crawler_not_found(name)` already is for this operation's EntityNotFoundException). Both call sites in the handler — the pre-walk check and the re-check under the guard after the walk — must use it, so the refusal reads identically whichever one sees the in-progress crawl. The code (CrawlerRunningException) and status (400) are already correct and must not change.

Traces: glue.start-crawler-already-running-fails — creates a crawler with an S3 target, polls it to RUNNING, then calls StartCrawler again and asserts the refusal's code and message. Handler citation: services/service-com-amazonaws-glue-awsglue/src/ops/start_crawler.rs lines 178-180 and 229-231 (the two refusal sites) and lines 300-305 (`already_running()`).

## Evidence
Check: glue.start-crawler-already-running-fails (verdict: mismatch).

Expected (AWS): HTTP 400, Error.Code = CrawlerRunningException, Error.Message = "Crawler with name <Name> has already started", where <Name> is the StartCrawlerRequest.Name of the crawler whose crawl is in progress and the surrounding text is fixed.

Actual (emulator): HTTP 400, Error.Code = CrawlerRunningException (correct), Error.Message = "Crawler is already running." — a constant that names no crawler.

Replay output:
  File "check_glue_start_crawler_already_running_fails.py", line 140, in run
    assert message == f"Crawler with name {crawler_name} has already started", message
  AssertionError: Crawler is already running.

The preceding assertion `code == "CrawlerRunningException"` passed, isolating the divergence to the message text.

Source: services/service-com-amazonaws-glue-awsglue/src/ops/start_crawler.rs:300-305
  fn already_running() -> StartCrawlerError {
      StartCrawlerErrorModeled::CrawlerRunningException(CrawlerRunningException {
          message: Some(crate::state::messages::CRAWLER_ALREADY_RUNNING.to_string()),
      })
      .into()
  }
and its doc comment at lines 294-299: "The sentence names NOTHING of the request ... which is why it takes no argument."

## Steps to Reproduce
1. Create a Glue-assumable IAM role and a database.
2. glue.create_crawler(Name=<crawler>, Role=<role>, DatabaseName=<db>, Targets={"S3Targets": [{"Path": "s3://example-bucket/data/"}]}).
3. glue.start_crawler(Name=<crawler>) and poll glue.get_crawler(Name=<crawler>)["Crawler"]["State"] until it is RUNNING.
4. Call glue.start_crawler(Name=<crawler>) a second time while the crawler is RUNNING.
5. Inspect the ClientError: Error.Code is CrawlerRunningException (correct) but Error.Message is "Crawler is already running." instead of AWS's "Crawler with name <crawler> has already started".
