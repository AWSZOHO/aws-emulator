Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.code-coverage-sort-by-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.code-coverage-sort-by-outside-enum-rejected|run#24|AssertionError|assert refusal == (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# DescribeCodeCoverages rejects an out-of-enum sortBy with emulator-authored text instead of AWS's enum validation message

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCodeCoverages

## Description
REOPENS 20261212T030940Z-codebuild-describecodecoverages-rejects-an-out-of-enum-sortorder-with.md: its fix left the call refused with emulator-authored text. That issue was closed for DescribeCodeCoverages.sortOrder; the sibling member sortBy on the same operation still answers an emulator-composed sentence, so the fix did not reach the operation's other enum member.

1 cause.

Cause 1 of 1: DescribeCodeCoverages with a sortBy outside ReportCodeCoverageSortByType.
AWS: Smithy: DescribeCodeCoverages.sortBy -> ReportCodeCoverageSortByType enum with values LINE_COVERAGE_PERCENTAGE and FILE_PATH; error InvalidInputException httpError 400. Recorded behavior: 400 / InvalidInputException with the framework constraint rendering — fixed text "1 validation error detected: Value '<v>' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [LINE_COVERAGE_PERCENTAGE, FILE_PATH]", where <v> is the rejected value taken verbatim from the request and the bracketed list is the modeled value set in that order.
Emulator: 400 / InvalidInputException / "Invalid sortBy type specified: <v>" — a service-style sentence AWS does not use for this member, and one that drops the valid value set the caller needs.
Why: the status and code match, but a client or test pinned to AWS's message (and to the enumeration of permitted values inside it) sees different text, and tooling that parses the value set out of the message gets nothing.
Fix: DescribeCodeCoverages input validation — let the constraint renderer produce the enum message for sortBy exactly as it now does for sortOrder, instead of substituting a hand-written sentence.
Traces: codebuild.code-coverage-sort-by-outside-enum-rejected.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, check codebuild.code-coverage-sort-by-outside-enum-rejected:
  AssertionError: a sortBy of FILE_NAME gave ('InvalidInputException', 'Invalid sortBy type specified: FILE_NAME')
The check asserts the refusal is ('InvalidInputException', "1 validation error detected: Value 'FILE_NAME' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [LINE_COVERAGE_PERCENTAGE, FILE_PATH]"). The preceding positive assertions (sorting by FILE_PATH ascending and descending) pass, so only the refusal text diverges.
Model evidence: smithy_query shape ReportCodeCoverageSortByType -> values [LINE_COVERAGE_PERCENTAGE, FILE_PATH]; DescribeCodeCoverages models InvalidInputException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and produce a code-coverage report (build with a buildspec reports section of type CODE_COVERAGE).
2. codebuild.describe_code_coverages(reportArn=<arn>, sortBy='FILE_NAME', sortOrder='ASCENDING').
3. Observe Error.Message 'Invalid sortBy type specified: FILE_NAME' where AWS answers the "1 validation error detected: Value 'FILE_NAME' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [LINE_COVERAGE_PERCENTAGE, FILE_PATH]" rendering.
