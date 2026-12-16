Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: f422e3ac0ce2b5159927949f0452b1b044761853

# Execution report omits the CloudWatch alarm states the model says it contains

_Filed: 2026-12-16T03:57:39Z_
_Operation: GetPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f422e3ac0ce2b5159927949f0452b1b044761853`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ReportConfiguration` is documented as producing a report that "includes execution events, plan configuration, and CloudWatch alarm states". The report this crate generates for a finished execution (`report_document`, written to the bucket the plan's `reportConfiguration` names and reported back through `GetPlanExecution$generatedReportDetails`) carries the first two of those three items only: for the plan's `associatedAlarms` it writes the alarms' CONFIGURATION (`name`, `resourceIdentifier`, `alarmType`, `crossAccountRole`) and no alarm state at all.

The crate admits the omission in a comment, and justifies it with a reason this repo refutes: "nothing in this emulator observes a CloudWatch alarm". A CloudWatch emulator is mounted in the same tree and holds every alarm's `StateValue` in its own store, and THIS crate already reaches into another emulated service's store through that service's own accessors for exactly this class of question — `execution_role.rs` resolves the plan's `executionRole` against the IAM service's store, and `service_quota_warnings.rs` does the same under a stated lock order (this service's store first, the other service's second). So the one documented item the report drops is the one the crate declines to look up, on grounds that do not hold.

An `AssociatedAlarm` names the alarm it is about (`resourceIdentifier`, `@required`, "The resource identifier for alarms that you associate with a plan"), so the record already carries what a lookup would need.

## Evidence

Smithy (the sentence that states the content):
  smithy_query(query="doc", shape="ReportConfiguration") -> "Configuration for automatic report generation for plan executions. When configured, Region switch automatically generates a report after each plan execution that includes execution events, plan configuration, and CloudWatch alarm states."

The comment that admits the gap, services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_reports.rs:28-32:
  "The
   alarms a plan associates are recorded as the plan associates them — their identifier and
   type — and no alarm STATE is written for them, because nothing in this emulator observes
   a CloudWatch alarm"

The code under it, services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_reports.rs:337 and :380-395:
  337:             "associatedAlarms": associated_alarms(plan),
  386-392:         .map(|(name, alarm)| {
                       json!({
                           "name": name,
                           "resourceIdentifier": alarm.resource_identifier,
                           "alarmType": alarm.alarm_type,
                           "crossAccountRole": alarm.cross_account_role,
                       })
                   })
(no state member of any kind)

The reason is refuted in this tree — services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state.rs:2449-2450:
  2449:     /// Metric alarms by alarm name.
  2450:     pub alarms: HashMap<String, StoredAlarm>,
and that store's alarms carry a `StateValue` (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_history_documents.rs:85: `state_value: alarm.state_value.clone(),`).

The sibling path in THIS crate that does reach another service's store — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_role.rs:36-45:
  "pub fn execution_role_refusal<Eng: Send + Sync + 'static>(engine: &Eng, role_arn: &str) -> Option<String> {
       let iam = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)?;"
and services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/service_quota_warnings.rs:32-33:
  "LOCK ORDER: this service's own store is taken first and IAM's second, and the IAM guard is never held while another store is taken."

Test coverage: tests/all/execution_report_generation.rs exercises report generation and delivery; no case asserts an alarm state, and the `associated_alarms` unit tests in execution_reports.rs assert only the four configuration members.

## Steps to Reproduce

1. CreatePlan with a `reportConfiguration` naming an S3 `bucketPath`, and an `associatedAlarms` entry whose `resourceIdentifier` names a CloudWatch alarm that exists in the mounted CloudWatch emulator (PutMetricAlarm + SetAlarmState to put it in ALARM).
2. StartPlanExecution against that plan and let the execution reach a terminal state (or CancelPlanExecution it).
3. GetPlanExecution and read `generatedReportDetails[0].reportOutput.s3ReportOutput.s3ObjectKey`.
4. GetObject that key from S3 and inspect `planConfiguration.associatedAlarms`.
5. Expected per the quoted `ReportConfiguration` sentence: the report includes the CloudWatch alarm states. Actual: each entry carries only `name`, `resourceIdentifier`, `alarmType` and `crossAccountRole`; no alarm state appears anywhere in the document.
