Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-catalog-get-dashboard
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-catalog-get-dashboard
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].description
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].title
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 70d8294c9ad29bd45dfbc7f8df7665b04526731e

# bcm-dashboards: AWS-managed Compute catalog dashboard serves invented widget title/description instead of the published prose

> _Note: this issue was identified against the code base at commit `70d8294c9ad29bd45dfbc7f8df7665b04526731e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboard

## Description
One root cause: the AWS-managed dashboard catalog this service seeds into a fresh store publishes the wrong `title` and `description` for one panel of the `Compute` entry, so a detail read of an AWS-published dashboard serves prose the service does not publish.

=== Cause 1 of 1: GetDashboard on the AWS-managed `Compute` dashboard returns emulator-authored prose for the by-linked-account EC2 panel ===

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) only BOUNDS this text — GetDashboard output member `widgets` targets WidgetList (@length 0..20) of Widget, whose `title` targets WidgetTitle (@length 2..50) and whose `description` targets Description (@length 1..200, @pattern `^(?!.* {2})[ a-zA-Z0-9.,!?;:@#$%&\-_/\\]*$`); `DashboardType` enumerates `CUSTOM` alone, so the catalog's CONTENTS are observed behavior and not modeled. What the recording shows: GetDashboard on the AWS-managed `Compute` dashboard answers HTTP 200 and, for the widget whose `id` is the 32-hex panel id the catalog publishes for the by-linked-account EC2 panel, publishes `title` = "EC2 Savings Per Account" and `description` = "Monthly amortized EC2 Savings Plans and Spot cost attributed per linked account.". This is the SERVICE's own published data, not the account's: it is identical for every account, stable across reads and restarts, and derived from nothing in the request — the request carries only the dashboard ARN. The panel id, its layout (wide, table display) and its query (amortized cost grouped by LINKED_ACCOUNT, filtered to the EC2 charges and the discounted purchase types) all match already; only the two text members diverge.

Emulator: for the same panel id on the same dashboard it returns `title` = "EC2 Savings Plans And Spot Cost By Account" and `description` = "Monthly amortized EC2 cost bought as Savings Plans or Spot, by linked account." — text the emulator author wrote rather than the text the service publishes. The seed is explicit about this: services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/state/managed_catalog/compute.rs:160-166 and its module doc at lines 25-32 assert that "the record's own title and description for it are not disclosed" and that "Only its title and description are this emulator's, written to that reading". The wire fixture contradicts that assumption: the recorded detail read DOES disclose both strings for this panel, so the placeholder prose is a defect rather than a documented gap. Status (200), shape and every other member are correct.

Why: these two strings are what a client RENDERS. A console, a dashboard exporter, or a test that pins the AWS-published catalog (snapshotting the managed `Compute` dashboard, or looking a panel up by its published title) reads labels that do not exist on the real service, so it cannot be developed or regression-tested against the emulator; the divergence is silent because the call succeeds with a well-formed 200. The breakage is confined to display text on one seeded panel — the panel's identity, scope, metric, grouping and layout are right — hence LOW.

Fix: the seeded managed-catalog table, not any handler. GetDashboard is a pure projection of the stored record (src/ops/get_dashboard.rs) and is correct; the wrong values are the two literals the `Compute` entry's by-account panel is built with in src/state/managed_catalog/compute.rs. Correct them to the published prose and drop the module-doc claim that this panel's text is undisclosed, so a later edit does not re-introduce invented text.

Traces: bcm-dashboards-catalog-get-dashboard#task#2

## Evidence
Fixture bcm-dashboards-catalog-get-dashboard, step task#2 — verdict: mismatch. Expected status 200, actual status 200 (status and envelope agree; two body members diverge).

Replay detail, verbatim:
  $.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].title: value_mismatch
    expected: 'EC2 Savings Per Account'
    actual:   'EC2 Savings Plans And Spot Cost By Account'
  $.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].description: value_mismatch
    expected: 'Monthly amortized EC2 Savings Plans and Spot cost attributed per linked account.'
    actual:   'Monthly amortized EC2 cost bought as Savings Plans or Spot, by linked account.'

Both expected strings are FIXED published text in their entirety: the AWS-managed catalog is service-owned data that is byte-identical for every account and every read, so there is no variable part filled in from the request or from emulator state here (the only request-derived value in the response is the dashboard `arn`, which matched). The widget id in the JSON path is the catalog's published panel id, which also matched — the panel was located correctly and only its prose is wrong.

Source of the actual strings: services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/state/managed_catalog/compute.rs:163-180 (the `wide_panel(WIDGET_ID_COST_PER_ACCOUNT, ...)` entry, with WIDGET_ID_COST_PER_ACCOUNT = "064adb1bb9690bf0fa1c85e9876c9ae4" at line 58). The catalog is seeded into a fresh store by src/state/managed_catalog.rs (`managed_dashboard_catalog`), and GetDashboard projects the stored record unchanged (src/ops/get_dashboard.rs:192-200), so the divergence originates in the seed data.

Not covered by either open bcm-dashboards issue: 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md concerns CreateDashboard @pattern enforcement, two not-found/constraint error messages and CreateScheduledReport idempotency; 20261207T181254Z-bcm-dashboards-listdashboards-range-validationexception-message-omits-the--r3.md concerns a ListDashboards @range ValidationException message. Neither touches the seeded managed catalog's widget prose, and the divergence reported no `owned_by`.

## Steps to Reproduce
1. Boot the emulator from this checkout (fresh store, so the AWS-managed catalog is seeded) and point a botocore bcm-dashboards client at it.
2. list_dashboards() and pick the AWS-managed entry named "Compute" (type AWS_MANAGED); take its `arn`.
3. get_dashboard(arn=<that arn>) and locate the widget whose `id` is the catalog's published by-linked-account EC2 panel id ("064adb1bb9690bf0fa1c85e9876c9ae4").
4. Expected (recorded): that widget's `title` is "EC2 Savings Per Account" and its `description` is "Monthly amortized EC2 Savings Plans and Spot cost attributed per linked account.".
   Observed: `title` is "EC2 Savings Plans And Spot Cost By Account" and `description` is "Monthly amortized EC2 cost bought as Savings Plans or Spot, by linked account."; HTTP 200 either way, and the panel's id, width/height/offset, table display and amortized-cost-by-LINKED_ACCOUNT query all match.
5. Re-replay fixture bcm-dashboards-catalog-get-dashboard, step task#2, to confirm the fix.
