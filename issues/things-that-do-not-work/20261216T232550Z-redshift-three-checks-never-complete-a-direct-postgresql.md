Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.primary-key-and-unique-constraints-are-informational-and-duplicates-store redshift.varchar-width-counts-utf8-bytes-and-one-byte-over-rejected redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.primary-key-and-unique-constraints-are-informational-and-duplicates-store|_session#4|Timeout|time.sleep(2)
Issue-Key: redshift.varchar-width-counts-utf8-bytes-and-one-byte-over-rejected|_session#4|Timeout|time.sleep(2)
Issue-Key: redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair|_expect_selection#13|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift: three checks never complete — a direct PostgreSQL session to the published cluster endpoint hangs, and DescribeEventSubscriptions tag filtering stalls (2 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusters

## Description
Two net-new causes, both observed as checks that consume the whole 60 s budget without returning. Numbered below with their own failing check ids; both must be closed.

Cause 1 of 2: a direct PostgreSQL (psycopg) session opened against the cluster's published Endpoint.Address/Port never establishes, so the check hangs until the budget expires.
  AWS: recorded behavior only — an available Redshift cluster publishes Endpoint.Address and Endpoint.Port (5439 by default) that accept a PostgreSQL wire session from any client that can reach them; the recordings open that session and run DDL/DML through it.
  Emulator: the psycopg connect to the published address/port neither connects nor fails — the check is killed by "Check timed out after 60.0s" with no AWS-side error at all. The emulator announced an endpoint it does not serve on, so a client is left blocked rather than refused.
  Why: every client that reaches Redshift the normal way (a JDBC/ODBC/psycopg driver against the published endpoint) hangs instead of connecting or getting a connection error, which is strictly worse than a refusal: there is no error to handle and the caller must rely on its own timeout.
  Hypothesis: the same root cause as the open issue 20261128T090000Z-redshift-the-cluster-endpoint-publishes-a-port-the-core-does-not-bind.md (and 20261129T095826Z-redshift-a-cluster-s-published-endpoint-address-port.md), which owns the replay keys of several sibling checks but NOT the two listed here; those two are unowned and are filed by this issue.
  Fix: the cluster-endpoint publication and the SQL listener — Endpoint.Address/Port must name an address the core actually binds and accepts PostgreSQL sessions on, and an unreachable endpoint must refuse the connection rather than hang.
  Traces: redshift.primary-key-and-unique-constraints-are-informational-and-duplicates-store, redshift.varchar-width-counts-utf8-bytes-and-one-byte-over-rejected

Cause 2 of 2: the event-subscription tag-filter read path does not complete within the budget.
  AWS: recorded behavior only — DescribeEventSubscriptions accepts TagKeys and TagValues filters and returns promptly, selecting the subscriptions matching a key, a value, and a key/value pair respectively (a control-plane list call, answered in well under a second).
  Emulator: the check (create the subscriptions, then describe them under each tag filter) is killed by "Check timed out after 60.0s" — the control-plane call path never settles. Unlike cause 1 this check makes no SQL connection at all, so the stall is in the Redshift control plane itself.
  Why: a client filtering event subscriptions by tag blocks indefinitely instead of getting a list, so tag-based discovery of subscriptions is unusable and the caller's own request timeouts are the only exit.
  Fix: DescribeEventSubscriptions' tag-filter handling and the state it reads (and whatever in the create/describe path for event subscriptions does not terminate).
  Traces: redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair

## Evidence
Cause 1 — redshift.primary-key-and-unique-constraints-are-informational-and-duplicates-store and redshift.varchar-width-counts-utf8-bytes-and-one-byte-over-rejected both report only "Error: Check timed out after 60.0s". Both checks import psycopg and dial SQL_PORT = 5439 at the cluster's published endpoint (check sources show SQL_PORT = 5439, DB = "warehouse", OWNER = "ownerdba"). Neither check is marked ALREADY FILED or OWNED in the replay report.

Cause 2 — redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair reports only "Error: Check timed out after 60.0s"; its source (GROUP = "event-subscription", SERVICES = ["redshift"]) uses no psycopg and no SQL port — it exercises CreateEventSubscription/DescribeEventSubscriptions with TagKeys/TagValues filters only.

## Steps to Reproduce
Cause 1: CreateCluster a single-node cluster, wait for available, read Endpoint.Address and Endpoint.Port from DescribeClusters, then open a psycopg connection to that address:port as the master user — the connect neither succeeds nor errors.
Cause 2: CreateEventSubscription for several subscriptions carrying distinct tags, then call DescribeEventSubscriptions with TagKeys=[<key>], with TagValues=[<value>], and with both — the call does not return within 60 s.
