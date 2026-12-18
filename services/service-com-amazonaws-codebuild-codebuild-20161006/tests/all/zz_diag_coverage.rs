// SPDX-License-Identifier: CC0-1.0

//! The REPORT RUN a build mints for each group its buildspec's `reports` section declares,
//! driven over the wire the router serves through the harness
//! [`super::project_build_lifecycle`] owns.
//!
//! The rule under test: a build whose buildspec declares a `reports` section writes ONE
//! report run per declared report group — read from the result files the build's own commands
//! wrote, in the `file-format` that section declares — the build reports that run's ARN in
//! `reportArns`, `ListReportsForReportGroup` names it under the group it belongs to, and the
//! run carries the totals the document it was read from states.
//!
//! The rows span the `file-format` values the CodeBuild buildspec reference lists for a
//! CODE_COVERAGE group — CLOVERXML, COBERTURAXML, JACOCOXML and SIMPLECOV — beside the
//! default format of a section that declares none, which the same reference states is
//! JUNITXML and which holds test cases rather than coverage.

use serde_json::{json, Value};

use crate::project_build_lifecycle::{
    call, create_project, emulator, read_until_complete, start_build,
};
use crate::report_group_lifecycle::create_report_group_body;

/// One row: the case, the `ReportType` of the group, the `file-format` the section declares
/// (`None` for a section that declares none), the document the build writes, and the line
/// counts the run must report as `(covered, missed)` — `None` for a run of test cases.
type Row = (
    &'static str,
    &'static str,
    Option<&'static str>,
    String,
    Option<(i64, i64)>,
);

/// A Clover document counting ten statements, seven of them covered.
fn clover() -> String {
    r#"<coverage><project><metrics statements="10" coveredstatements="7" conditionals="4" coveredconditionals="2"/><file path="src/a.rb"><metrics statements="10" coveredstatements="7"/></file></project></coverage>"#.to_string()
}

/// A Cobertura document counting the same ten lines on its root element.
fn cobertura() -> String {
    r#"<coverage lines-valid="10" lines-covered="7" branches-valid="4" branches-covered="2"><packages><package><classes><class filename="src/a.py"><lines><line number="1" hits="1"/><line number="2" hits="0"/></lines></class></classes></package></packages></coverage>"#.to_string()
}

/// A JaCoCo document counting seven covered and three missed lines in one source file.
fn jacoco() -> String {
    r#"<report><package name="pkg"><sourcefile name="A.java"><counter type="LINE" missed="3" covered="7"/><counter type="BRANCH" missed="2" covered="2"/></sourcefile></package></report>"#.to_string()
}

/// A SimpleCov result set whose one suite counted ten lines of one file, seven of them hit.
fn simplecov() -> String {
    let hits: Vec<String> = (0..10)
        .map(|index| if index < 7 { "1" } else { "0" }.to_string())
        .collect();
    format!(
        r#"{{"RSpec":{{"coverage":{{"src/a.rb":{{"lines":[{}]}}}}}}}}"#,
        hits.join(",")
    )
}

/// A JUnit document holding one test case that passed.
fn junit() -> String {
    r#"<testsuite name="suite"><testcase classname="pkg.Case" name="passes" time="1.5"/></testsuite>"#.to_string()
}

/// The rows, each a build of its own.
fn rows() -> Vec<Row> {
    vec![
        (
            "a Clover coverage document",
            "CODE_COVERAGE",
            Some("CLOVERXML"),
            clover(),
            Some((7, 3)),
        ),
        (
            "a Cobertura coverage document",
            "CODE_COVERAGE",
            Some("COBERTURAXML"),
            cobertura(),
            Some((7, 3)),
        ),
        (
            "a JaCoCo coverage document",
            "CODE_COVERAGE",
            Some("JACOCOXML"),
            jacoco(),
            Some((7, 3)),
        ),
        (
            "a SimpleCov result set",
            "CODE_COVERAGE",
            Some("SIMPLECOV"),
            simplecov(),
            Some((7, 3)),
        ),
        (
            // The default format of a section that declares none, which holds test cases.
            "a JUnit document under the default format",
            "TEST",
            None,
            junit(),
            None,
        ),
    ]
}

/// The reports `ListReportsForReportGroup` names under `group_arn`.
async fn listed_reports(
    router: &smithy_server_runtime::MultiServiceRouter,
    group_arn: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListReportsForReportGroup",
        json!({"reportGroupArn": group_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListReportsForReportGroup: expected 200, got {status} with {body}"
    );
    body["reports"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect()
}

/// RULE: a declared `reports` section mints one run per group, whatever format its files are
/// in, and the run carries what those files counted.
#[tokio::test]
async fn a_declared_reports_section_mints_one_run_per_group() {
    for (index, (case, report_type, file_format, document, lines)) in
        rows().into_iter().enumerate()
    {
        let router = emulator();
        let group = format!("report-formats-{index:02}");
        let (status, created) = call(
            &router,
            "CreateReportGroup",
            create_report_group_body(
                &group,
                report_type,
                json!({"exportConfigType": "NO_EXPORT"}),
                None,
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateReportGroup expected 200, got {status} with {created}"
        );
        let group_arn = created["reportGroup"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a group ARN, got {created}"))
            .to_string();

        let mut section = json!({"files": ["report.out"], "base-directory": "results"});
        if let (Value::Object(target), Some(format)) = (&mut section, file_format) {
            target.insert("file-format".to_string(), json!(format));
        }
        let buildspec = json!({
            "version": 0.2,
            "phases": {"build": {"commands": [
                "mkdir -p results",
                format!("printf '%s' '{document}' > results/report.out"),
            ]}},
            "reports": {group_arn.clone(): section},
        })
        .to_string();
        let project = format!("report-formats-project-{index:02}");
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
        )
        .await;

        let started = start_build(&router, json!({"projectName": project})).await;
        let id = started["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a build id, got {started}"))
            .to_string();
        let settled = read_until_complete(&router, &id).await;
        assert_eq!(
            settled["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build writing its result file must succeed, got {settled}"
        );

        let report_arns: Vec<String> = settled["reportArns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            report_arns.len(),
            1,
            "case {case:?}: a build declaring one group mints one run, got {settled}"
        );
        assert_eq!(
            listed_reports(&router, &group_arn).await,
            report_arns,
            "case {case:?}: the group must name the run the build minted"
        );

        let (status, reports) = call(
            &router,
            "BatchGetReports",
            json!({"reportArns": report_arns.clone()}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetReports expected 200, got {status} with {reports}"
        );
        let report = reports["reports"][0].clone();
        assert_eq!(
            report["type"],
            json!(report_type),
            "case {case:?}: the run takes the kind of report its format holds, got {report}"
        );
        match lines {
            Some((covered, missed)) => {
                assert_eq!(
                    report["codeCoverageSummary"]["linesCovered"],
                    json!(covered),
                    "case {case:?}: expected {covered} covered lines, got {report}"
                );
                assert_eq!(
                    report["codeCoverageSummary"]["linesMissed"],
                    json!(missed),
                    "case {case:?}: expected {missed} missed lines, got {report}"
                );
            }
            None => {
                assert_eq!(
                    report["testSummary"]["total"],
                    json!(1),
                    "case {case:?}: expected the one test case the document holds, got {report}"
                );
            }
        }
    }
}
