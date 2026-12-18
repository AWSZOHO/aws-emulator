Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-catalog-list-reports
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].series
Issue-Related: 20261212T034118Z-artifact-listreports-serves-a-truncated-report-catalog-with.md
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 525b6b641a1801a15e94bca70ab239082941b719

# artifact ListReports report catalog diverges: ASCII-folded typographic punctuation, re-authored ReportSummary fields and absent report entries

> _Note: this issue was identified against the code base at commit `525b6b641a1801a15e94bca70ab239082941b719`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
AWS Artifact's ListReports returns the service's published report catalog. The emulator answers 200 with a `reports` list, but the ReportSummary entries it serves are not the ones AWS serves: the text of `description` is re-encoded, several entries carry metadata belonging to a different document, and a large part of the catalog is absent altogether. This bundle carries 3 causes; all three are observed on the same replayed step (fixture `artifact-catalog-list-reports`, step `task#1`).

NOTE: open issue 20261212T034118Z-artifact-listreports-serves-a-truncated-report-catalog-with.md ("artifact ListReports serves a truncated report catalog with re-authored ReportSummary members") describes the same operation, but the replay report returns this cluster with an EMPTY `owned_by`, i.e. no open issue carries this cluster's current replay key — the cluster's key set now also covers the punctuation-encoding mismatches below. This issue is filed as net-new and that issue should be cross-closed with it.

Cause 1 of 3: ReportSummary.description has its typographic (non-ASCII) punctuation folded to ASCII.
  AWS: Smithy: ListReports -> ListReportsResponse.reports: ReportSummaryList of ReportSummary; ReportSummary.description targets LongStringAttribute @length(min 1, max 2048) @pattern "^[^<>]*$". The pattern excludes only `<` and `>`, so the full Unicode text of the published description is served byte-for-byte, including U+2019 RIGHT SINGLE QUOTATION MARK and U+201C/U+201D LEFT/RIGHT DOUBLE QUOTATION MARK, which AWS uses in its report descriptions (recorded behavior confirms this for the report catalog). The description is a fixed, published string per report: its whole text is the requirement, not a per-run value.
  Emulator: the same description is returned with the typographic marks replaced by ASCII equivalents — U+2019 served as `'` and U+201C/U+201D served as `"`. Replay detail for $.reports[arn="...report/report-CKWRe4CwVxUEA8yg:2"].description: value_mismatch, expected a text containing `European Banking Authority’s` and `(“Circular 285”)`, got the same sentence with `European Banking Authority's` and `("Circular 285")`. Status is 200 in both directions, so the divergence is purely in the serialized value.
  Why: a client that compares, hashes, caches or diffs the catalog (compliance tooling pinning a report description, or any snapshot test) sees a value that never equals what AWS returns, and a client that re-submits the text to a pattern-validated field sees different bytes than AWS stored.
  Fix: the ListReports catalog data/serializer for ReportSummary.description in the artifact service — the description strings must be stored and emitted as the exact Unicode text AWS publishes, with no ASCII punctuation folding or quote normalization.
  Traces: artifact-catalog-list-reports#task#1.

Cause 2 of 3: ReportSummary entries carry re-authored metadata — description, name, series, periodStart and acceptanceType belong to a different document than the one the ARN names.
  AWS: Smithy: ReportSummary.name/series/category target ShortStringAttribute @length(1,256) @pattern "^[a-zA-Z0-9_\\-\\s]*$"; periodStart/periodEnd target TimestampAttribute with @timestampFormat date-time; acceptanceType targets the AcceptanceType enum. Each report resource identified by `arn`/`id`/`version` has one published set of these values, and ListReports returns that set unchanged; the ARN, the name, the series and the validity period are properties of the published artifact, not of the request or of the run.
  Emulator: for reports that ARE present, the member values do not match the ones recorded for the same ARN. Replay detail: $.reports[arn="...report/report-6tWXUYrEgWzLlxAR:9"].description expected the ANS HDS attestation text ("This certification, issued by an independent third-party auditor, validates that AWS complies with the ANS HDS standard. The standard provides technical and governance measures to secure and protect personal health data.") but got a differently authored summary ("This document is the Health Data Hosting (HDS) certification issued for the AWS services in scope of the certification, published in English. ..."), and .periodStart expected '2026-04-21T00:00:00Z' but got '2024-11-01T00:00:00Z'. The same cluster reports value_mismatch on .description/.name/.periodStart/.series for $.reports[arn="...report/report-6V7DLoWXc5DU5VeM:2"] and on .acceptanceType/.description/.name/.periodStart/.series for $.reports[arn="...report/report-ACMviMe3x6fbaA9b:3"], $.reports[arn="...report/report-Cd8YrsCXl2dESBcz:2"] and $.reports[arn="...report/report-Ci1od57vfDdFobb2:1"], plus .periodEnd/.periodStart on $.reports[arn="...report/report-073F0fUCdVVNKJrF:3"] and .name/.periodStart on $.reports[arn="...report/report-0QjvdIs6Bsw4uPxb:2"]. (The specific ARNs and dates quoted here are the recorded examples; the requirement is that every member of a ReportSummary agrees with the report the ARN identifies.)
  Why: ListReports is the discovery step for AWS Artifact — a client picks a report by series/name and validity window and then calls GetReportMetadata/GetReport with that ARN. With re-authored metadata the client selects the wrong document, computes the wrong compliance window from periodStart/periodEnd, or decides it needs no new acceptance because acceptanceType differs from the real one.
  Fix: the artifact service's ListReports handler and its report-catalog state — the per-report records must be keyed by ARN/id/version and populated with the published values for that report rather than independently composed text and dates.
  Traces: artifact-catalog-list-reports#task#1.

Cause 3 of 3: the report catalog is truncated — a large set of report resources is absent from the `reports` list entirely.
  AWS: Smithy: ListReports returns ListReportsResponse{reports: ReportSummaryList, nextToken} and is paginated (nextToken/maxResults); a page contains one ReportSummary per report resource in the catalog, and a caller that follows nextToken to exhaustion observes every published report. A report resource is identified by its `arn` (LongStringAttribute, @pattern "^[^<>]*$"), so a response omits a report only if that report does not exist.
  Emulator: for a large number of recorded ARNs the whole ReportSummary object is diverged with no member suffix — the cluster's key list contains bare `$.reports[arn="arn:aws:artifact:us-east-1::report/report-<id>:<version>"]` entries (e.g. report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-LIE0oFai46aosWjf:58, report-pMuIoxgVQUTXLcGa:30 and ~250 more), i.e. the recorded catalog entry has no counterpart in the emulator's 200 response. Status is 200 with a well-formed but short list, so nothing signals the omission to the caller.
  Why: a client enumerating the catalog cannot find a report that exists on AWS; discovery by series/category silently returns nothing and the subsequent GetReportMetadata/GetReport call is never made, so a compliance workflow concludes the document is unavailable rather than failing loudly.
  Fix: the artifact service's ListReports handler and the report-catalog state it reads — the seeded catalog must contain every published report resource and the handler must page over the whole set rather than a subset.
  Traces: artifact-catalog-list-reports#task#1.

## Evidence
Fixture artifact-catalog-list-reports, step task#1, operation artifact ListReports, verdict mismatch, expected_status 200, actual_status 200 (the divergence is entirely in the response body; divergence_key `service=artifact|ListReports|status=200->200|keys=...`).

Expected vs actual, as reported by the replay:

1) $.reports[arn="arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2"].description: value_mismatch
   expected: '...related to the European Banking Authority’s (EBA) Guidelines on outsourcing arrangements ... issued by the Bank of Italy on December 17th, 2013 (“Circular 285”), as amended from time to time.'
   actual:   '...related to the European Banking Authority's (EBA) Guidelines on outsourcing arrangements ... issued by the Bank of Italy on December 17th, 2013 ("Circular 285"), as amended from time to time.'
   Fixed text: the whole published description. Differing parts: U+2019 -> ASCII apostrophe, U+201C/U+201D -> ASCII double quote. No part of this string is a per-run value.

2) $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"].description: value_mismatch
   expected: 'This certification, issued by an independent third-party auditor, validates that AWS complies with the ANS HDS standard. The standard provides technical and governance measures to secure and protect personal health data.'
   actual:   'This document is the Health Data Hosting (HDS) certification issued for the AWS services in scope of the certification, published in English. It states the scope of the certification and the period it is held for.'
   $.reports[arn="...report-6tWXUYrEgWzLlxAR:9"].periodStart: value_mismatch, expected '2026-04-21T00:00:00Z', actual '2024-11-01T00:00:00Z'.
   Further value_mismatch members in the same cluster: report-6V7DLoWXc5DU5VeM:2 .description/.name/.periodStart/.series; report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2, report-Ci1od57vfDdFobb2:1 .acceptanceType/.description/.name/.periodStart/.series; report-073F0fUCdVVNKJrF:3 .periodEnd/.periodStart; report-0QjvdIs6Bsw4uPxb:2 .name/.periodStart.

3) Whole-object divergences (recorded report has no counterpart in the emulator's list), reported as bare `$.reports[arn=...]` keys with no member, including report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-1eeKakKqkqNogdxu:2, report-2qxiJVQcB8Y6i4h4:11, report-6kppaB7Xqr53biLL:16, report-9RNhIQWolrSBhJxz:20, report-HDnyY89Xu5CWmbG1:19, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30 and roughly 250 more ARNs in the same cluster key list.

Model references used: Smithy com.amazonaws.artifact#ReportSummary — description: LongStringAttribute @length(1,2048) @pattern "^[^<>]*$"; name/series/category/companyName/productName: ShortStringAttribute @length(1,256) @pattern "^[a-zA-Z0-9_\\-\\s]*$"; periodStart/periodEnd: TimestampAttribute @timestampFormat("date-time"); acceptanceType: AcceptanceType enum; arn: LongStringAttribute @pattern "^[^<>]*$".

Replay summary for this run: trace_set simparity-wire-aws-v1, emulator_up true, steps_total 31, steps_passed 29, steps_mismatched 2, score 93.5%.

## Steps to Reproduce
1. Boot the emulator from this checkout (the data listener answers on its advertised port; /__admin/health returns 200).
2. Replay wire fixture `artifact-catalog-list-reports`, step `task#1` — a single artifact ListReports call against the emulator's artifact endpoint.
3. Compare the 200 response body with the recorded one:
   a. Pick the ReportSummary whose arn ends `report/report-CKWRe4CwVxUEA8yg:2` and compare its `description` byte-for-byte with the recording: the emulator's copy has ASCII `'` and `"` where the recording has U+2019 and U+201C/U+201D (Cause 1).
   b. Pick the ReportSummary whose arn ends `report/report-6tWXUYrEgWzLlxAR:9` and compare `description` and `periodStart`: a different summary text and periodStart '2024-11-01T00:00:00Z' instead of '2026-04-21T00:00:00Z' (Cause 2). Repeat for report-6V7DLoWXc5DU5VeM:2, report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2, report-Ci1od57vfDdFobb2:1, report-073F0fUCdVVNKJrF:3, report-0QjvdIs6Bsw4uPxb:2.
   c. Follow `nextToken` to exhaustion and index both catalogs by `arn`: the recorded catalog contains ~250 ARNs (e.g. report-0nXRsThNM4eHtuyn:4, report-LIE0oFai46aosWjf:58, report-pMuIoxgVQUTXLcGa:30) for which the emulator returns no ReportSummary at all (Cause 3).
4. All three causes reproduce on that one step; the step reports verdict `mismatch` with expected_status 200 and actual_status 200.

## Resolution

Cause 1 FIXED: the published title and description of a report are stored and served as the
exact Unicode text they are published as — no ASCII folding of typographic punctuation. The
description of the report keyed `report-CKWRe4CwVxUEA8yg` now carries its U+2019 and
U+201C/U+201D as published, and the rule is pinned by
`services/service-com-amazonaws-artifact-artifact/tests/all/published_text_encoding.rs`
across `ListReports`, `ListReportVersions` and `GetReportMetadata`.

Cause 2 FIXED for every member a reading of the published record discloses: the health-data
certification (`report-6tWXUYrEgWzLlxAR`) now carries its published description and the
anniversary cycle its published reporting-period start names. DECLINED for
`report-ACMviMe3x6fbaA9b:3`, `report-Cd8YrsCXl2dESBcz:2` and `report-Ci1od57vfDdFobb2:1`
(the 15 keys above): the recorded listing keys those entries by ARN only and discloses no
member of them, AWS Artifact has no `CreateReport`, and the model fixes the shape of an
entry and never the catalog's content — so no rule of the service produces a published
title, description, series, acceptance type or issue date for those ids, and the rows stay
the catalog's stated inference (marked INFERRED in `src/state/nda_reports.rs`) until a
reading of the published record discloses the identity behind their keys.

Cause 3 DECLINED on the same ground: the absent ARNs are AWS's live published inventory of
roughly 250 documents under opaque ids, whose members no rule produces and whose latest
versions drift between recordings. The handler already pages over the whole stored catalog
at every `maxResults`, so what the listing holds is catalog content, and the catalog grows
only as a reading of the published record discloses an identity.

So this report is resolved for the punctuation-encoding cause it is titled for; the catalog
divergence its other two causes describe is not gone, and the open issue naming the same
step carries it.
