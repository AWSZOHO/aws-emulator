// SPDX-License-Identifier: CC0-1.0

//! The CRAWL HISTORY of a crawler: how one crawl is identified, how it is reported as a
//! `CrawlerHistory`, and how a request's `CrawlsFilter` list narrows the crawls reported.
//!
//! A crawl is RECORDED where it is started and comes to rest when the clock settles it
//! ([`super::crawl`]); this module is what a reader of that record sees. Each crawl carries
//! an id of its own, minted once ([`new_crawl_id`]), and the crawler keeps the records of
//! the crawls it has run, newest first and bounded ([`CrawlerEntry::crawl_history`]) — so
//! the history a listing pages over is the same set of crawls `LastCrawl` and the crawler's
//! metrics are read off.

use super::*;

/// How many crawls of ONE crawler this store keeps the record of.
///
/// CHOSEN, not an AWS retention: Glue "retains up to 12 months of crawls"
/// (`ListCrawls`), which a store that lives in resident memory and that any caller can
/// grow cannot be bounded by — so the number of records one crawler holds is bounded
/// here, the oldest dropped first.
pub const MAX_CRAWL_HISTORY: usize = 20;

/// `CrawlerHistory$State` of a crawl that is still under way: of the modelled
/// `CrawlerHistoryState` values (`RUNNING | COMPLETED | FAILED | STOPPED`, whose published
/// list the generated [`crate::ops::types::CRAWLER_HISTORY_STATE_VALUES`] carries), the one
/// that names a crawl the service is still working on.
pub const CRAWLER_HISTORY_STATE_RUNNING: &str = "RUNNING";

/// `CrawlerHistory$State` of a crawl that ran to its end: the `CrawlerHistoryState` the
/// `LastCrawlStatus` of a finished crawl ([`LAST_CRAWL_STATUS_SUCCEEDED`]) is reported as.
pub const CRAWLER_HISTORY_STATE_COMPLETED: &str = "COMPLETED";

/// `CrawlerHistory$State` of a crawl that could not be carried out, which carries the reason
/// in `CrawlerHistory$ErrorMessage`. The state [`LAST_CRAWL_STATUS_FAILED`] is reported as.
pub const CRAWLER_HISTORY_STATE_FAILED: &str = "FAILED";

/// `CrawlerHistory$State` of a crawl that was cut short rather than finishing or failing: the
/// state [`LAST_CRAWL_STATUS_CANCELLED`] is reported as.
pub const CRAWLER_HISTORY_STATE_STOPPED: &str = "STOPPED";

/// How many 64-bit words a crawl id carries: two, i.e. the 128 bits a UUID is.
const CRAWL_ID_WORDS: usize = 2;

/// How many crawl ids this process has minted. A nonce source for [`new_crawl_id`], exactly
/// as the counters beside it are for the other ids this crate mints.
static MINTED_CRAWL_IDS: AtomicU64 = AtomicU64::new(0);

/// A fresh `CrawlId`: "a UUID identifier for each crawl" (`CrawlerHistory$CrawlId`).
///
/// 128 bits spelled the way a UUID is, so two crawls started in the same nanosecond — of one
/// crawler or of two — cannot be given the same identity. Minted once, where the crawl is
/// recorded, and stored on it, so every later read of that crawl reports the same id.
///
/// This names a RESOURCE, not a credential: a credential would come from the credential
/// store, never from here.
#[must_use]
pub fn new_crawl_id() -> String {
    super::iceberg_metadata::uuid_spelling(&mint_hex_id(&MINTED_CRAWL_IDS, CRAWL_ID_WORDS))
}

/// The `CrawlsFilter$FieldName` keying on the crawl's own id.
///
/// Source: the modelled `FieldName` enum, whose published values the generated
/// [`crate::ops::types::FIELD_NAME_VALUES`] carries (`CRAWL_ID`, `STATE`, `START_TIME`,
/// `END_TIME`, `DPU_HOUR`) — each documented by `CrawlsFilter$FieldName` itself.
pub const CRAWLS_FIELD_CRAWL_ID: &str = "CRAWL_ID";

/// The `CrawlsFilter$FieldName` keying on "a string representing the state of the crawl".
/// See [`CRAWLS_FIELD_CRAWL_ID`].
pub const CRAWLS_FIELD_STATE: &str = "STATE";

/// The `CrawlsFilter$FieldName` keying on when the crawl started, which the member documents
/// as "the epoch timestamp in milliseconds". See [`CRAWLS_FIELD_CRAWL_ID`].
pub const CRAWLS_FIELD_START_TIME: &str = "START_TIME";

/// The `CrawlsFilter$FieldName` keying on when the crawl ended, in the same milliseconds.
/// See [`CRAWLS_FIELD_CRAWL_ID`].
pub const CRAWLS_FIELD_END_TIME: &str = "END_TIME";

/// The `CrawlsFilter$FieldName` keying on "the number of data processing unit (DPU) hours
/// used for the crawl". See [`CRAWLS_FIELD_CRAWL_ID`].
pub const CRAWLS_FIELD_DPU_HOUR: &str = "DPU_HOUR";

/// The `CrawlsFilter$FilterOperator` values, as the member documents them: `GT` greater
/// than, `GE` greater than or equal to, `LT` less than, `LE` less than or equal to, `EQ`
/// equal to and `NE` not equal to.
///
/// Source: the modelled `FilterOperator` enum, whose published values the generated
/// [`crate::ops::types::FILTER_OPERATOR_VALUES`] carries.
pub const CRAWLS_OPERATOR_GT: &str = "GT";
/// See [`CRAWLS_OPERATOR_GT`].
pub const CRAWLS_OPERATOR_GE: &str = "GE";
/// See [`CRAWLS_OPERATOR_GT`].
pub const CRAWLS_OPERATOR_LT: &str = "LT";
/// See [`CRAWLS_OPERATOR_GT`].
pub const CRAWLS_OPERATOR_LE: &str = "LE";
/// See [`CRAWLS_OPERATOR_GT`].
pub const CRAWLS_OPERATOR_EQ: &str = "EQ";
/// See [`CRAWLS_OPERATOR_GT`].
pub const CRAWLS_OPERATOR_NE: &str = "NE";

/// The members of the change document a finished crawl reports as its `Summary`, which is "a
/// run summary for the specific crawl in JSON. Contains the catalog tables and partitions that
/// were added, updated, or deleted" (`CrawlerHistory$Summary`).
///
/// The document is keyed by the kind of catalog ENTITY the crawl changed, then by the CHANGE it
/// made to it, and each change holds one JSON document of its own: the entities it names and
/// how many of them there were. Named here rather than written inline so the document one crawl
/// reports and the one a reader of it expects come from one description.
const SUMMARY_ENTITY_TABLE: &str = "TABLE";
/// See [`SUMMARY_ENTITY_TABLE`]: the entity kind of the slices of a table's data.
const SUMMARY_ENTITY_PARTITION: &str = "PARTITION";
/// See [`SUMMARY_ENTITY_TABLE`]: the change that put an entity in the catalog.
const SUMMARY_ACTION_ADD: &str = "ADD";
/// See [`SUMMARY_ENTITY_TABLE`]: the change that rewrote one the catalog already held.
const SUMMARY_ACTION_UPDATE: &str = "UPDATE";
/// See [`SUMMARY_ENTITY_TABLE`]: the change that took one out of the catalog.
const SUMMARY_ACTION_REMOVE: &str = "REMOVE";
/// See [`SUMMARY_ENTITY_TABLE`]: the member of one change holding what it names.
const SUMMARY_DETAILS: &str = "Details";
/// See [`SUMMARY_ENTITY_TABLE`]: the member of a change's details holding the entity names.
const SUMMARY_NAMES: &str = "names";
/// See [`SUMMARY_ENTITY_TABLE`]: the member of one change holding how many entities it changed.
const SUMMARY_COUNT: &str = "Count";

/// The longest `Summary` a crawl reports: `CrawlerHistory$Summary` is
/// `@length(min: 1, max: 1024)`, so a crawl that changed more entities than their names fit in
/// reports the change by its COUNT alone rather than a document the member would refuse.
const MAX_SUMMARY_LENGTH: usize = 1024;

impl CrawlRecord {
    /// This crawl's `CrawlerHistoryState`: the crawl still in flight is the one that is
    /// RUNNING, the crawl a caller asked to STOP is the one that was cut short, and any
    /// other crawl that has finished reports the state its `LastCrawlStatus` names — so the
    /// two vocabularies this store publishes a crawl's outcome in cannot disagree about one
    /// crawl.
    pub fn history_state(&self) -> &'static str {
        if self.finished_at.is_none() {
            return CRAWLER_HISTORY_STATE_RUNNING;
        }
        match self.status.as_str() {
            // The crawl a caller asked to stop is the run that was cut short …
            LAST_CRAWL_STATUS_SUCCEEDED if self.stopped => CRAWLER_HISTORY_STATE_STOPPED,
            LAST_CRAWL_STATUS_SUCCEEDED => CRAWLER_HISTORY_STATE_COMPLETED,
            LAST_CRAWL_STATUS_CANCELLED => CRAWLER_HISTORY_STATE_STOPPED,
            // … while a crawl that FAILED reports the failure whether or not a stop was asked
            // for: the error is what became of it.
            _ => CRAWLER_HISTORY_STATE_FAILED,
        }
    }

    /// "The number of data processing units (DPU) used in hours for the crawl"
    /// (`CrawlerHistory$DPUHour`).
    ///
    /// The crawl walks its targets in this process rather than on a fleet this emulator
    /// provisions, so no data processing unit was used and the figure stays at the member's
    /// own default of 0 — exactly as a column statistics task run reports its `DpuSeconds`
    /// and a job run its worker count.
    pub fn dpu_hour(&self) -> f64 {
        0.0
    }

    /// This crawl as the modelled `CrawlerHistory`: "the information for a run of a
    /// crawler", for the crawler named `crawler`.
    ///
    /// Every member is this crawl's own: the id minted for it, the state it stands in, the
    /// instants it ran between — a crawl still in flight has not ended, so it reports no
    /// end instant — the summary of what it wrote and the reason it failed, if it did.
    ///
    /// `LogGroup`, `LogStream` and `MessagePrefix` are the CloudWatch Logs binding every crawl
    /// carries, the same one `LastCrawl` reports it with
    /// ([`CrawlRecord::to_last_crawl_info`]): one report of a crawl cannot send a reader to a
    /// different log than the other.
    pub fn to_crawler_history(&self, crawler: &str) -> CrawlerHistory {
        CrawlerHistory {
            crawl_id: Some(self.crawl_id.clone()),
            state: Some(self.history_state().to_string()),
            start_time: Some(to_date_time(self.started_at)),
            end_time: self.finished_at.map(to_date_time),
            // What the crawl wrote is published when it comes to rest, exactly as its
            // `LastCrawl` is: a crawl still in flight has produced no summary, and one that
            // changed no catalog entity at all has no change to report.
            summary: self.finished_at.and_then(|_| self.run_summary()),
            error_message: self.error_message.clone(),
            log_group: Some(CRAWL_LOG_GROUP.to_string()),
            log_stream: Some(crawler.to_string()),
            message_prefix: Some(self.crawl_id.clone()),
            dpu_hour: self.dpu_hour(),
        }
    }

    /// This crawl's place in a listing of a crawler's crawls, as that listing's continuation
    /// token renders it: the shared history cursor ([`history_page_cursor`]) over the instant
    /// the crawl started and its own id, exactly as this crate's other run histories page.
    pub fn page_cursor(&self) -> String {
        history_page_cursor(self.started_at, &self.crawl_id)
    }

    /// "A run summary for the specific crawl in JSON. Contains the catalog tables and
    /// partitions that were added, updated, or deleted" — the changes this crawl's own writes
    /// made to the catalog, as the per-entity change document that member carries, or `None`
    /// for a crawl that changed nothing: a crawl that wrote no table and no partition made no
    /// change to summarise.
    ///
    /// The document is keyed by the kind of entity changed and then by the change made to it,
    /// and each change states the entities it names and how many there were
    /// ([`SUMMARY_ENTITY_TABLE`]). A partition is named by no name of its own — it is addressed
    /// by the values that place it under its table — so a change to partitions states its
    /// count alone, and a document whose names do not fit the member states every change by its
    /// count ([`MAX_SUMMARY_LENGTH`]).
    fn run_summary(&self) -> Option<String> {
        // Named first; the counts-only document below is the same set of changes, so both are
        // built from one description of what this crawl changed.
        let summary = self.change_document(true)?;
        if summary.len() <= MAX_SUMMARY_LENGTH {
            return Some(summary);
        }
        // The names of what this crawl changed do not fit the member the summary is reported
        // in, so every change is reported by its count alone — a document of the same shape,
        // within the bound, which the counts cannot pass.
        self.change_document(false)
    }

    /// The change document of what this crawl's writes changed, with the entities each change
    /// made NAMED or counted alone, or `None` for a crawl that changed nothing. See
    /// [`Self::run_summary`].
    fn change_document(&self, named: bool) -> Option<String> {
        let tables: Vec<(&str, &Vec<String>)> = vec![
            (SUMMARY_ACTION_ADD, &self.tables_added),
            (SUMMARY_ACTION_UPDATE, &self.tables_changed),
            (SUMMARY_ACTION_REMOVE, &self.tables_removed),
        ];
        let mut changed = ::serde_json::Map::new();
        for (action, names) in tables {
            if names.is_empty() {
                continue;
            }
            let count = i32::try_from(names.len()).unwrap_or(i32::MAX);
            changed.insert(
                action.to_string(),
                if named {
                    named_change(names)
                } else {
                    counted_change(count)
                },
            );
        }
        let mut document = ::serde_json::Map::new();
        if !changed.is_empty() {
            document.insert(
                SUMMARY_ENTITY_TABLE.to_string(),
                ::serde_json::Value::Object(changed),
            );
        }
        let mut changed = ::serde_json::Map::new();
        // A partition carries no name of its own, so a change to partitions states its count
        // whether or not the entities of a change are named.
        for (action, count) in [
            (SUMMARY_ACTION_ADD, self.partitions_created),
            (SUMMARY_ACTION_REMOVE, self.partitions_deleted),
        ] {
            if count <= 0 {
                continue;
            }
            changed.insert(action.to_string(), counted_change(count));
        }
        if !changed.is_empty() {
            document.insert(
                SUMMARY_ENTITY_PARTITION.to_string(),
                ::serde_json::Value::Object(changed),
            );
        }
        if document.is_empty() {
            return None;
        }
        Some(::serde_json::Value::Object(document).to_string())
    }

    /// The value this crawl carries for the field a filter keys on, or `None` when the crawl
    /// has none: a crawl still in flight has no end instant, so there is no value of that
    /// field to compare against.
    fn filter_value(&self, field: &str) -> Option<CrawlFieldValue> {
        match field {
            CRAWLS_FIELD_CRAWL_ID => Some(CrawlFieldValue::Text(self.crawl_id.clone())),
            CRAWLS_FIELD_STATE => Some(CrawlFieldValue::Text(self.history_state().to_string())),
            CRAWLS_FIELD_START_TIME => Some(CrawlFieldValue::Number(
                to_unix_millis(self.started_at) as f64,
            )),
            CRAWLS_FIELD_END_TIME => self
                .finished_at
                .map(|at| CrawlFieldValue::Number(to_unix_millis(at) as f64)),
            CRAWLS_FIELD_DPU_HOUR => Some(CrawlFieldValue::Number(self.dpu_hour())),
            _ => None,
        }
    }
}

/// What one field of a crawl is COMPARED as: the two kinds of value the fields a
/// `CrawlsFilter` keys on carry.
///
/// A crawl's id and its state are text, so they compare as text; the instants it ran between
/// and its DPU hours are numbers — "the epoch timestamp in milliseconds" and "the number of
/// data processing unit (DPU) hours used for the crawl" (`CrawlsFilter$FieldName`) — so they
/// compare as numbers, which is why `10` and `9` order the way the numbers do and not the way
/// their digits do.
#[derive(Debug, Clone)]
enum CrawlFieldValue {
    /// A field compared as text.
    Text(String),
    /// A field compared as a number.
    Number(f64),
}

/// ONE `CrawlsFilter` of a request, read against the field it keys on: "a list of fields,
/// comparators and value that you can use to filter the crawler runs for a specified
/// crawler".
///
/// Read once per request rather than per crawl, so a filter the request cannot be served
/// with is refused before any crawl is walked and the value it compares against is parsed
/// exactly once.
#[derive(Debug, Clone)]
pub struct CrawlsPredicate {
    /// The `FieldName` this filter keys on, one of the modelled values.
    field: String,
    /// The `FilterOperator` it compares with, one of the modelled values.
    operator: String,
    /// The `FieldValue` it compares against, read in the kind the field is compared as.
    value: CrawlFieldValue,
}

impl CrawlsPredicate {
    /// Read every filter the request stated, in the order it stated them.
    ///
    /// `Err` is the reason the request is no filter on a crawler's runs, for the caller to
    /// refuse it with its own `InvalidInputException`: a filter that states no field, no
    /// comparator or no value compares nothing, a field or a comparator outside the modelled
    /// values names no comparison, and a value that is no number cannot be compared against
    /// a field that is a number.
    pub fn parse_all(filters: &[CrawlsFilter]) -> Result<Vec<Self>, String> {
        filters.iter().map(Self::parse).collect()
    }

    /// Read ONE filter. See [`Self::parse_all`].
    fn parse(filter: &CrawlsFilter) -> Result<Self, String> {
        let field = filter
            .field_name
            .as_deref()
            .ok_or_else(|| messages::crawls_filter_without_member("FieldName"))?;
        let operator = filter
            .filter_operator
            .as_deref()
            .ok_or_else(|| messages::crawls_filter_without_member("FilterOperator"))?;
        let stated = filter
            .field_value
            .as_deref()
            .ok_or_else(|| messages::crawls_filter_without_member("FieldValue"))?;
        if !crate::ops::types::FILTER_OPERATOR_VALUES.contains(&operator) {
            return Err(messages::crawls_filter_operator_unknown(operator));
        }
        // The kind the field is compared as is what the field IS, so an unknown field name
        // is the one case there is no kind for.
        let value = match field {
            CRAWLS_FIELD_CRAWL_ID | CRAWLS_FIELD_STATE => CrawlFieldValue::Text(stated.to_string()),
            CRAWLS_FIELD_START_TIME | CRAWLS_FIELD_END_TIME | CRAWLS_FIELD_DPU_HOUR => {
                CrawlFieldValue::Number(
                    stated
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| messages::crawls_filter_value_not_a_number(field, stated))?,
                )
            }
            _ => return Err(messages::crawls_filter_field_unknown(field)),
        };
        Ok(Self {
            field: field.to_string(),
            operator: operator.to_string(),
            value,
        })
    }

    /// Whether `crawl` satisfies this filter.
    ///
    /// A crawl that carries NO value for the field keyed on satisfies no comparison on it:
    /// there is nothing to compare, so a filter on a crawl's end instant selects the crawls
    /// that have ended.
    pub fn admits(&self, crawl: &CrawlRecord) -> bool {
        let Some(held) = crawl.filter_value(&self.field) else {
            return false;
        };
        let Some(order) = compare(&held, &self.value) else {
            return false;
        };
        match self.operator.as_str() {
            CRAWLS_OPERATOR_GT => order.is_gt(),
            CRAWLS_OPERATOR_GE => order.is_ge(),
            CRAWLS_OPERATOR_LT => order.is_lt(),
            CRAWLS_OPERATOR_LE => order.is_le(),
            CRAWLS_OPERATOR_EQ => order.is_eq(),
            CRAWLS_OPERATOR_NE => order.is_ne(),
            // Every modelled operator is answered above; a value outside them never reaches
            // here, because the read refuses it.
            _ => false,
        }
    }
}

/// ONE change of a crawl's run summary, naming the entities it changed: the names and how many
/// there were, as the JSON document that change carries ([`SUMMARY_ENTITY_TABLE`]).
///
/// The document is carried as a STRING inside the summary, which is how the service nests it:
/// the summary is itself one JSON document, so a change inside it is a document rendered as the
/// text of its value.
fn named_change(names: &[String]) -> ::serde_json::Value {
    ::serde_json::Value::String(
        ::serde_json::json!({
            SUMMARY_DETAILS: { SUMMARY_NAMES: names },
            SUMMARY_COUNT: names.len(),
        })
        .to_string(),
    )
}

/// ONE change of a crawl's run summary that names nothing: how many entities it changed, for a
/// kind of entity that carries no name of its own. See [`named_change`].
fn counted_change(count: i32) -> ::serde_json::Value {
    ::serde_json::Value::String(
        ::serde_json::json!({ SUMMARY_COUNT: count }).to_string(),
    )
}

/// Whether every one of `filters` admits `crawl`, which is what filtering "by the criteria
/// you specify in a list of `CrawlsFilter` objects" (`ListCrawlsRequest$Filters`) asks: each
/// criterion narrows the crawls further, so a crawl is reported only when it satisfies them
/// all. An empty list narrows nothing.
pub fn crawl_admitted(crawl: &CrawlRecord, filters: &[CrawlsPredicate]) -> bool {
    filters.iter().all(|filter| filter.admits(crawl))
}

/// How the value a crawl holds for a field orders against the value a filter compares it
/// with, or `None` when the two are of different kinds — which cannot happen, because both
/// are read off the same field name.
fn compare(held: &CrawlFieldValue, against: &CrawlFieldValue) -> Option<::std::cmp::Ordering> {
    match (held, against) {
        (CrawlFieldValue::Text(held), CrawlFieldValue::Text(against)) => Some(held.cmp(against)),
        (CrawlFieldValue::Number(held), CrawlFieldValue::Number(against)) => {
            held.partial_cmp(against)
        }
        _ => None,
    }
}
