Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-sort-second-key-orders-ties-of-the-first logs.insights-sorts-first-ignores-case-and-events-without-the-field logs.insights-sortslast-skips-events-without-the-field logs.insights-stddev-reads-only-numeric-values-of-its-field logs.insights-strcontains-number-empty-needle-and-absent-field
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-sort-second-key-orders-ties-of-the-first|run#11|AssertionError|assert got == want, f"{text!r} returned (crew, rank) {got!r}, expected {want!r}"
Issue-Key: logs.insights-sorts-first-ignores-case-and-events-without-the-field|run#19|AssertionError|assert rows == expected, f"{query!r} returned {rows!r}, expected {expected!r}"
Issue-Key: logs.insights-sortslast-skips-events-without-the-field|run#16|AssertionError|assert rows == want, f"{text!r}: expected {want!r}, got {rows!r}"
Issue-Key: logs.insights-stddev-reads-only-numeric-values-of-its-field|run#16|AssertionError|assert "worded" not in row, (
Issue-Key: logs.insights-strcontains-number-empty-needle-and-absent-field|run#15|AssertionError|assert got == want, f"strcontains per event: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 5 net-new causes in Insights sorting and aggregation output — events missing the sort key ordered last, sortsFirst is case-sensitive, and aggregates over absent fields emit empty cells instead of omitting them

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery / GetQueryResults

## Description
Five independent defects in how the emulator orders rows and renders aggregate cells. The queries compile; the rows come back wrong. AWS reference is recorded behavior only in each case (the model does not describe the query language's semantics).

Cause 1 of 5: `sort` places events that lack the first key last instead of first. AWS: `sort crew asc, rank desc` returns the event with no `crew` FIRST, then the crews in order. Emulator: it returns the field-less event LAST.
Check: logs.insights-sort-second-key-orders-ties-of-the-first

Cause 2 of 5: `sortsFirst` compares case-sensitively. AWS: sortsFirst ignores case, so 'banana' sorts before 'Cherry' and 'alpha' before 'Beta'. Emulator returns 'Cherry' and 'Beta' — uppercase first, i.e. a raw byte-order comparison.
Check: logs.insights-sorts-first-ignores-case-and-events-without-the-field

Cause 3 of 5: an aggregate over a group whose events all lack the field emits an empty cell instead of omitting the column. AWS: for the 'bare' group sortsFirst yields NO first_label key at all (the row carries only key and n); for the 'north' group `sortsLast(v)`/`count(v)` yield no cells. Emulator emits first_label='' and last='' with with_v='0'.
Checks: logs.insights-sorts-first-ignores-case-and-events-without-the-field, logs.insights-sortslast-skips-events-without-the-field

Cause 4 of 5: `stddev` over a field the group's events do not carry emits an empty value rather than omitting the cell. AWS: the row has no stddev cell for such a group. Emulator: it reads ''.
Check: logs.insights-stddev-reads-only-numeric-values-of-its-field

Cause 5 of 5: `strcontains` emits a column for events that do not carry the searched field. AWS: an event lacking the field produces no strcontains cells at all (the 'c' event's row is empty, and 'b' carries only the cells whose fields it has). Emulator returns every column for every event, with 0s, including a 'missing' column for all three events.
Check: logs.insights-strcontains-number-empty-needle-and-absent-field

Why: ordering and cell presence are what clients read. A client paging a sorted result gets the field-less events at the wrong end (cause 1) and a different top-N; one that reads sortsFirst to pick a canonical label gets the wrong label (cause 2); and a client that distinguishes 'no value for this group' from 'empty value' — the normal way to tell a group with no data from one measuring zero/empty — is told every group has a value (causes 3-5), which turns missing data into real data in dashboards and alarms.
Fix: the Insights result projection and stats evaluation in the CloudWatch Logs handler — null-ordering in the sort command, case-insensitive comparison in sortsFirst/sortsLast, and omitting (not emptying) a cell when no event of the group supplies the field.

## Evidence
logs.insights-sort-second-key-orders-ties-of-the-first: returned [('east','7'),('east','4'),('east','1'),('north','9'),('north','3'),(None,'5')], expected [(None,'5'),('east','7'),('east','4'),('east','1'),('north','9'),('north','3')]
logs.insights-sorts-first-ignores-case-and-events-without-the-field: returned [{'key':'bare','first_label':'','n':'2'},{'key':'fruit','first_label':'Cherry',...},{'key':'mixed','first_label':'Beta',...}], expected [{'key':'bare','n':'2'},{'key':'fruit','first_label':'banana',...},{'key':'mixed','first_label':'alpha',...}]
logs.insights-sortslast-skips-events-without-the-field: expected [... {'grp':'north','total':'2'} ...], got [... {'grp':'north','last':'','with_v':'0','total':'2'} ...]
logs.insights-stddev-reads-only-numeric-values-of-its-field: pump: stddev over a field the unit's events lack gave ''
logs.insights-strcontains-number-empty-needle-and-absent-field: expected {'a': {...}, 'b': {'empty':'1','strict':'0'}, 'c': {}}, got every column for a, b and c including 'missing':'0'

## Steps to Reproduce
Create a log group and plant the events each check describes, then run: (1) "fields crew, rank | sort crew asc, rank desc" with one event lacking crew; (2)/(3) "stats sortsFirst(label) as first_label, count(*) as n by key | sort key asc" over mixed-case labels and a group whose events lack label; (3) "stats sortsLast(v) as last, count(v) as with_v, count(*) as total by grp"; (4) "stats stddev(x) by unit" where one unit's events lack x; (5) "fields strcontains(...)" over events that do not all carry the searched field. Each returns the rows shown under Evidence.
