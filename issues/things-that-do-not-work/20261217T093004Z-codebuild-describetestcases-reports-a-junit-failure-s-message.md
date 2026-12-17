Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite|run#28|AssertionError|assert message == src_dir, (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 481a4c9ad415d6b1c1f14c1c0414a6c33870beb7

# codebuild DescribeTestCases reports a JUnit failure's message attribute instead of the failure element's text as TestCase.message

> _Note: this issue was identified against the code base at commit `481a4c9ad415d6b1c1f14c1c0414a6c33870beb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTestCases

## Description
1 cause.

Cause 1 of 1: the JUnit report ingestion populates TestCase.message from the <failure> element's `message` ATTRIBUTE instead of the failure element's text content.
AWS: Smithy: codebuild#TestCase.message -> String, documented as "A message associated with a test case. For example, an error message or stack trace." (DescribeTestCases output, TestCase member). The mapping from JUnit XML onto that member is recorded behavior only: for a case reported as <testcase ...><failure message="<attr>">&lt;body text&gt;</failure></testcase>, CodeBuild ingests the failure element's TEXT CONTENT (the stack-trace/body) as the case's `message`; it is not the value of the `message` attribute. In this scenario the buildspec writes the build's $CODEBUILD_SRC_DIR into the failure element body, and the same value is also written to an S3 artifact, so the recording shows TestCase.message equal to that source directory (an absolute path such as /codebuild/output/src/src — the path value itself is per-run, only the mapping is the requirement) while the attribute text ('right side failed' here) does not appear.
Emulator: DescribeTestCases returns HTTP 200 with the failed case's `message` set to the failure element's `message` attribute value ('right side failed' in this recording), so the failure body text is dropped entirely.
Why: a client reading a test report (a CI dashboard, a triage tool) gets the one-line attribute summary where AWS gives the stack trace / failure body, so the diagnostic payload of every failed case is lost and tools that parse the body (file paths, assertion diffs) see nothing.
Fix: the JUnit/report ingestion that builds TestCase records for BatchPutTestCases/DescribeTestCases — take the failure (and error) element's text content as `message`, falling back to the attribute only when the element has no text.
Note: this check stops at the first divergence, so the later assertions in the same check (per-case testRawDataPath equal to <CODEBUILD_SRC_DIR>/results/<raw file>) were never evaluated and may diverge too; a fixer should re-replay the check to the end. No open issue carries this check's replay key — the open codebuild issues listed by the replay report own other checks.
Traces: codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, check describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite [mismatch]:
  AssertionError: the failed case's message was 'right side failed', expected the failure text '/codebuild/output/src/src'
(check_codebuild_describe_test_cases_entries_carry_report_arn_raw_data_path_and_suite.py line 206: `assert message == src_dir`, where src_dir is read back from the S3 artifact the build wrote from $CODEBUILD_SRC_DIR, and the ingested JUnit is
  <testcase classname="pkg.Right" name="right_case" time="1.5"><failure message="right side failed">$CODEBUILD_SRC_DIR</failure></testcase>.)
Everything before this assertion matched: the report ARN shape, both case names, and each case's reportArn/status/testSuiteName/prefix/durationInNanoSeconds.
Model evidence: smithy_query shape TestCase — members reportArn, testRawDataPath, prefix, name, status, durationInNanoSeconds, message, expired, testSuiteName.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateReportGroup (type TEST, exportConfigType NO_EXPORT) and create a NO_SOURCE project whose buildspec writes a JUnit file containing <failure message="right side failed">$CODEBUILD_SRC_DIR</failure> and declares that report group under `reports` with file-format JUNITXML.
3. StartBuild and poll BatchGetBuilds until buildComplete; take the single entry of build.reportArns.
4. DescribeTestCases(reportArn=<that arn>) and read the FAILED case's `message`: it is the attribute text 'right side failed' instead of the failure element's body (the build's source directory).
5. Re-replay the check id in trace_ids.
