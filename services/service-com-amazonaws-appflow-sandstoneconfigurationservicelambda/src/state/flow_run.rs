// SPDX-License-Identifier: CC0-1.0

//! What a flow RUN does: the transfer `StartFlow` performs between the locations a flow's
//! definition names.
//!
//! A flow run is a data transfer, so a run this emulator records has to BE one: an
//! Amazon S3 source and an Amazon S3 destination both live in this emulator's own object
//! store (the Amazon S3 service's state, the single store every service writes an object
//! to), so such a run reads the records at the source location, applies the field mapping
//! the flow's `tasks` declare, writes the result at EVERY destination location the
//! definition names and reports the bytes and records it actually moved. Nothing here
//! reports a transfer it did not perform: a run with an endpoint that is a connector
//! application this emulator does not reach performs nothing and says so, and a run the
//! object store refuses ends in the service's own modelled failure state carrying the
//! reason.
//!
//! The work happens when the run is STARTED, which is when AppFlow does it. Only the
//! TRANSITION to the run's terminal status is owed by the clock (see
//! [`super::ExecutionOutcome`]), so a later read materialises the outcome of work already
//! done rather than performing any.
//!
//! The same read of the source answers what a DEFINITION needs of it: which fields its
//! records carry ([`discovered_source_fields`]), which is the schema a `Map_all` task is
//! expanded against before a flow is stored ([`expand_map_all_tasks`]).
//!
//! # What one run may consume
//!
//! Every part of a run is sized by what a caller put in the source bucket, so each is
//! bounded here and the bound is applied BEFORE the work it caps:
//!
//! * the object store's guard is held only to read the source bodies and the bucket
//!   policies, and again to write the output — never across the parse, the mapping or the
//!   encode, so one run cannot serialise every other object-store request behind it;
//! * that read is capped by [`MAX_SOURCE_OBJECTS_PER_RUN`] and
//!   [`MAX_SOURCE_BYTES_PER_RUN`], checked as the bodies are collected;
//! * the records, the fields of each one and the cells they come to are capped by
//!   [`MAX_RECORDS_PER_RUN`], [`MAX_FIELDS_PER_RUN`] and [`MAX_CELLS_PER_RUN`], spent
//!   INSIDE the parse as each record is produced — so no source file expands into more of
//!   them than one run moves, whatever it holds — and the names those cells stand under
//!   are shared rather than copied per cell ([`FieldNames`]);
//! * the destinations one run writes are capped by [`MAX_DESTINATIONS_PER_RUN`] and the
//!   bytes they come to by [`MAX_OUTPUT_BYTES_PER_RUN`], so the per-destination work and
//!   its output are bounded as well as the per-file factors;
//! * the parse, the mapping and the encode run on the blocking pool and carry their own
//!   deadline ([`RUN_WORK_BUDGET`], asked between every unit of work), so they occupy no
//!   async worker and stop themselves when it is spent.
//!
//! A run that meets any of those ceilings moves nothing and ends in the modelled failure
//! state naming the ceiling, rather than reporting a transfer of the part that fitted.
//!
//! # Lock order
//!
//! Everything here takes the OBJECT STORE's guard, and its callers hold this service's own
//! guard or nothing: the order is therefore always AppFlow then Amazon S3, never the
//! reverse. A later cross-service call that needs both must keep that order.
//! [`perform_run`] holds neither across its caller-sized work.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use ::indexmap::{IndexMap, IndexSet};

use super::profiles_destination::{deliver_profile_objects, ProfilesDelivery};
use super::{nothing_transferred, ExecutionOutcome, ExecutionStatus, Flow};
use crate::ops::types::{
    CustomerProfilesDestinationProperties, ErrorInfo, ExecutionResult, S3DestinationProperties,
    S3SourceProperties, Task,
};

/// One field NAME, shared by every record that carries it.
///
/// A record holds a handle rather than a copy of each name: a tabular source names its
/// fields once, in its header row, and the records under that row can be very many — so a
/// record owning its own copy of every name would cost a multiple of the file it was read
/// from for the names alone. Interned per source file ([`FieldNames`]).
type FieldName = ::std::sync::Arc<str>;

/// The field names one source file's records are read under, each interned once.
#[derive(Debug, Default)]
struct FieldNames(::std::collections::HashSet<FieldName>);

impl FieldNames {
    /// The shared handle for `name`: the one already held for it, or a new one.
    fn intern(&mut self, name: &str) -> FieldName {
        if let Some(held) = self.0.get(name) {
            return ::std::sync::Arc::clone(held);
        }
        let held: FieldName = ::std::sync::Arc::from(name);
        self.0.insert(::std::sync::Arc::clone(&held));
        held
    }
}

/// One record a run moves, as it was READ: the fields the source record carries, each
/// under the name it is written as, in the order the source presented them.
///
/// The order is part of the record: a transfer hands the destination the records it read,
/// so the file a run writes presents each record's fields in the order the source file
/// did, and nothing between the read and the write re-orders them. An order-preserving map
/// is therefore what a record is held in from the moment it is parsed to the moment it is
/// encoded — a map sorted by field name would make the bytes a destination holds differ
/// from the source's for no reason a client can see.
type Record = IndexMap<FieldName, ::serde_json::Value>;

/// One record as the source document carries it, before this run's allowances have
/// admitted it: the same order, with each field still under a name of its own ([`admitted`]
/// is what spends the allowances and interns those names).
type ReadRecord = IndexMap<String, ::serde_json::Value>;

/// The service principal Amazon AppFlow reads a source bucket and writes a destination
/// bucket AS, and so the principal a bucket policy has to grant those actions to. AppFlow
/// acts on the caller's buckets through its own service principal, not as the caller.
pub const APPFLOW_SERVICE_PRINCIPAL: &str = "appflow.amazonaws.com";

/// How AppFlow names the request it refused, in the envelope a definition-time refusal's
/// message opens with (see [`request_failed`]): the operation spelled as the service
/// spells it, so every operation that stores a definition names ITSELF rather than the
/// one whose validation they share.
pub const CREATE_FLOW_REQUEST: &str = "Create Flow";
pub const UPDATE_FLOW_REQUEST: &str = "Update Flow";

/// The envelope a definition-time refusal is stated in: the request AppFlow could not
/// serve, then the reason it could not, in brackets.
///
/// AppFlow validates a whole definition and reports what it found wrapped in the request
/// it was validating, so a client reads which call failed and why from the one sentence.
pub fn request_failed(request: &str, reason: &str) -> String {
    format!("{request} request failed: [{reason}]")
}

/// The IAM actions a run performs on a SOURCE location: it lists the bucket to find the
/// objects under the flow's prefix and reads each one. Both are part of the source bucket
/// policy AppFlow publishes for an Amazon S3 source.
const SOURCE_ACTIONS: [(&str, Addressed); 2] = [
    ("s3:ListBucket", Addressed::Bucket),
    ("s3:GetObject", Addressed::Object),
];

/// The IAM action a run performs on a DESTINATION location: it writes the transferred
/// records as an object under the flow's prefix.
const DESTINATION_ACTIONS: [(&str, Addressed); 1] = [("s3:PutObject", Addressed::Object)];

/// What one action of a run is taken ON: the bucket itself (a listing) or an object in it
/// (a read or a write). The two are different resources in a policy — `arn:aws:s3:::b`
/// and `arn:aws:s3:::b/<key>` — so a grant for one is not a grant for the other.
#[derive(Debug, Clone, Copy)]
enum Addressed {
    Bucket,
    Object,
}

/// The `fileType` a destination writes when its output format names none, and the
/// `s3InputFileType` a source is read as when its input format names none
/// (`smithy_query(query="shape", shape="FileType,S3InputFileType")` — the two enumerations
/// share `CSV` and `JSON`, and JSON is the format a record set needs no further schema to
/// be read as).
const DEFAULT_FILE_TYPE: &str = "JSON";

/// The file types the two enumerations name
/// (`smithy_query(query="shape", shape="FileType,S3InputFileType")`). `JSON` is
/// [`DEFAULT_FILE_TYPE`], the type a location that declares none is read and written as.
const FILE_TYPE_CSV: &str = "CSV";
const FILE_TYPE_PARQUET: &str = "PARQUET";

/// The media type the object a run transfers is WRITTEN with.
///
/// A run uploads the file it assembled as a stream of bytes rather than as a document of a
/// type it declares, so the write names the generic binary media type for every `fileType`
/// the destination may be configured with — the record format is carried by the key's own
/// suffix and by the flow's output configuration, not by the stored object's media type.
/// The write NAMES it, so a later read of that object reports this type rather than the
/// object store's own default for a write that named none.
const TRANSFERRED_OBJECT_CONTENT_TYPE: &str = "application/octet-stream";

/// The task type that PROJECTS the source fields a run reads, and the one that MAPS a
/// read field onto the name it is written under, and the one that maps EVERY field
/// (`smithy_query(query="shape", shape="TaskType")`).
const TASK_TYPE_FILTER: &str = "Filter";
const TASK_TYPE_MAP: &str = "Map";
const TASK_TYPE_MAP_ALL: &str = "Map_all";

/// The task property of a `Map_all` task that names the fields it does NOT map, as one
/// list in a string (`smithy_query(query="shape", shape="OperatorPropertiesKeys")` —
/// `EXCLUDE_SOURCE_FIELDS_LIST`; see [`excluded_source_fields`] for the forms that list is
/// written in).
const EXCLUDE_SOURCE_FIELDS_PROPERTY: &str = "EXCLUDE_SOURCE_FIELDS_LIST";

/// The most source objects one run reads, the most source bytes it reads, the most
/// records it moves, the most FIELDS those records carry between them, the most cells
/// (fields x records) an encode walks, the most destinations one run writes and the most
/// output bytes it produces in all.
///
/// CHOSEN, not documented: AppFlow publishes no per-run ceiling of any of these, so they
/// are this emulator's own. Each is applied BEFORE the work it caps, and together they
/// bound the whole of one run rather than one factor of it: the byte ceiling bounds the
/// bodies read; the record, field and cell ceilings are spent inside the parse as each
/// record is produced ([`Budget`]), so the expansion of those bytes into records — and of
/// each record into the cells it holds, which is what a parse really allocates — is bounded
/// as it happens rather than once every record is in hand; and the destination and output
/// ceilings bound the per-destination work and the bytes it produces, which are multiplied
/// by how many destinations the definition names.
///
/// The destination ceiling is far above anything the API itself serves: "you can only
/// transfer data to one item in this list at a time. Amazon AppFlow does not currently
/// support flows to multiple destinations at once"
/// (`smithy_query(query="doc", shape="CreateFlow")`), so a definition naming more than a
/// handful is beyond the service; one past this ceiling is refused when it is STORED (see
/// [`beyond_destination_ceiling`]) as well as when it is run.
const MAX_SOURCE_OBJECTS_PER_RUN: usize = 1_000;
const MAX_SOURCE_BYTES_PER_RUN: usize = 8 * 1024 * 1024;
const MAX_RECORDS_PER_RUN: usize = 100_000;
pub const MAX_FIELDS_PER_RUN: usize = 1_000;
const MAX_CELLS_PER_RUN: usize = 10_000_000;
const MAX_OUTPUT_BYTES_PER_RUN: usize = 32 * 1024 * 1024;
pub const MAX_DESTINATIONS_PER_RUN: usize = 16;

/// The most records one run DELIVERS to a destination that takes records one by one rather
/// than as a file — an Amazon Connect Customer Profiles domain, which this emulator ingests
/// into through that service's own entry point for taking objects in.
///
/// CHOSEN, not documented, like the ceilings above, and far below
/// [`MAX_RECORDS_PER_RUN`]: each of these records is a call into another service of this
/// process rather than a row of one file, so what it bounds is how many such calls one
/// request makes. Applied BEFORE the delivery it caps.
pub const MAX_INGESTED_RECORDS_PER_RUN: usize = 1_000;

/// How long the caller-sized part of one run may take: the parse, the field mapping and
/// the encode, which run together on the blocking pool.
///
/// CHOSEN, not documented: AppFlow publishes no per-run duration. It is the bound on
/// DURATION that the ceilings above do not give, and it is enforced INSIDE that work (see
/// [`Budget`]) — between source files, between records and between the rows of an encode —
/// so the work stops ITSELF when the budget is spent. The `tokio::time::timeout` around it
/// is only a backstop for the caller's wait: a blocking task that has already started
/// cannot be cancelled from outside, so the deadline the closure checks is what bounds the
/// CPU and the memory one request consumes.
pub const RUN_WORK_BUDGET: Duration = Duration::from_secs(5);

/// Why a run could not be performed, as the sentence its `errorInfo` carries.
///
/// Each one names the ROLE of the location it is about (source or destination) and no
/// caller-supplied text: `ExecutionMessage`'s own pattern admits only
/// `^[\s\w/!@#+=.-]*$` (`smithy_query(query="shape", shape="ExecutionMessage")`), which a
/// bucket name (`^\S+$`) or an object key need not satisfy, so interpolating one could
/// put a value on the wire that the modelled member cannot carry.
const NO_SOURCE_BUCKET: &str = "The Amazon S3 bucket the source location names does not exist.";
const NO_DESTINATION_BUCKET: &str =
    "The Amazon S3 bucket the destination location names does not exist.";
const SOURCE_ACCESS_DENIED: &str = "Access denied reading the source location. Grant the AppFlow service principal appflow.amazonaws.com access to that bucket with a bucket policy.";
const DESTINATION_ACCESS_DENIED: &str = "Access denied writing the destination location. Grant the AppFlow service principal appflow.amazonaws.com access to that bucket with a bucket policy.";
const UNREADABLE_SOURCE: &str =
    "A file at the source location could not be read as the input file type the flow declares.";
const DESTINATION_REFUSED_WRITE: &str =
    "The Amazon S3 destination did not accept the file this flow run wrote.";
const OBJECT_STORE_UNREACHABLE: &str =
    "The Amazon S3 object store is not reachable from this emulator so the flow run was not performed.";
const RECORDS_NOT_ENCODED: &str =
    "The records this flow run read could not be encoded as the output file type the flow declares.";
const TOO_MANY_SOURCE_FILES: &str =
    "The source location holds more files than one run of this emulator transfers.";
const TOO_MUCH_SOURCE_DATA: &str =
    "The source location holds more data than one run of this emulator transfers.";
const TOO_MANY_RECORDS: &str =
    "The source location holds more records than one run of this emulator transfers.";
const TOO_MANY_FIELDS: &str =
    "The records at the source location carry more fields than one run of this emulator transfers.";
const TOO_MANY_CELLS: &str =
    "The records at the source location hold more values together than one run of this emulator transfers.";
const TOO_MANY_DESTINATIONS: &str =
    "This flow names more destinations than one run of this emulator writes.";
const TOO_MUCH_OUTPUT_DATA: &str =
    "This flow run would write more data than one run of this emulator writes.";
const TOO_MANY_INGESTED_RECORDS: &str =
    "The source location holds more records than one run of this emulator delivers to this destination.";
const RUN_TOOK_TOO_LONG: &str =
    "This flow run took longer than one run of this emulator is given and was abandoned.";

/// What the caller-sized part of one run may spend: the instant it has to be finished by,
/// the records and cells it may materialise, and the output bytes it may produce in all.
///
/// Checked INSIDE that work rather than around it, because the one thing an outer
/// `tokio::time::timeout` cannot do is stop a blocking task that has already started: it
/// abandons the result while the closure keeps running. So the closure carries its own
/// deadline and stops itself, which is what makes [`RUN_WORK_BUDGET`] a bound on the CPU
/// and the memory a request consumes rather than only on the caller's wait. The record and
/// cell allowances are spent the same way — as each record is READ, before it is kept, so a
/// source file that would expand into more records or more cells than one run moves is
/// refused while it is being parsed rather than after its records are already held. The
/// output allowance likewise, as each row or column is produced, not once a whole file has
/// been built — so an encode that would amplify its source past
/// [`MAX_OUTPUT_BYTES_PER_RUN`] is abandoned while it is building rather than after the
/// bytes are already held.
#[derive(Debug)]
struct Budget {
    deadline: ::std::time::Instant,
    output_bytes_left: usize,
    records_left: usize,
    cells_left: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            deadline: ::std::time::Instant::now() + RUN_WORK_BUDGET,
            output_bytes_left: MAX_OUTPUT_BYTES_PER_RUN,
            records_left: MAX_RECORDS_PER_RUN,
            cells_left: MAX_CELLS_PER_RUN,
        }
    }

    /// `Err` once the deadline has passed — asked between units of work, so the step that
    /// would follow is never begun.
    fn still_running(&self) -> Result<(), &'static str> {
        if ::std::time::Instant::now() > self.deadline {
            return Err(RUN_TOOK_TOO_LONG);
        }
        Ok(())
    }

    /// Take ONE record out of this run's record allowance, the deadline asked first — so a
    /// parse stops between records both when the run has read as many as it moves and when
    /// its time is spent, rather than running on to the end of whatever the source holds.
    fn take_record(&mut self) -> Result<(), &'static str> {
        self.still_running()?;
        self.records_left = self.records_left.checked_sub(1).ok_or(TOO_MANY_RECORDS)?;
        Ok(())
    }

    /// Spend the cells of ONE record — one per field it carries — or `Err` when that record
    /// carries more fields than one run moves, or when the records read hold more values
    /// together than it moves.
    ///
    /// Spent as the record is read, before it is kept: a cell occupies memory the moment it
    /// exists, so the allowance that bounds how many of them one run materialises is of no
    /// use anywhere else.
    fn spend_record_fields(&mut self, fields: usize) -> Result<(), &'static str> {
        if fields > MAX_FIELDS_PER_RUN {
            return Err(TOO_MANY_FIELDS);
        }
        self.cells_left = self.cells_left.checked_sub(fields).ok_or(TOO_MANY_CELLS)?;
        Ok(())
    }

    /// Spend `bytes` of this run's output allowance, or `Err` when the run would write
    /// more than one run writes in all.
    fn spend_output(&mut self, bytes: usize) -> Result<(), &'static str> {
        self.output_bytes_left = self
            .output_bytes_left
            .checked_sub(bytes)
            .ok_or(TOO_MUCH_OUTPUT_DATA)?;
        Ok(())
    }
}

/// Why a definition names more destinations than one run of this emulator writes, as the
/// sentence the refusal carries, or `None` when it names at most
/// [`MAX_DESTINATIONS_PER_RUN`].
///
/// A definition AppFlow stores has to be one it could run, and the work of a run is
/// multiplied by the destinations it writes — so a definition past that ceiling is refused
/// where it is stored rather than accepted and left to fail every run. Shared by the two
/// operations that store a definition (`CreateFlow`, `UpdateFlow`).
pub fn beyond_destination_ceiling(
    destination_flow_config_list: &[crate::ops::types::DestinationFlowConfig],
) -> Option<String> {
    let named = destination_flow_config_list.len();
    (named > MAX_DESTINATIONS_PER_RUN).then(|| {
        format!(
            "A flow transfers to at most {MAX_DESTINATIONS_PER_RUN} destinations and this \
             definition names {named}."
        )
    })
}

/// What a RUN needs from the flow it runs: the flow's identity, and the part of its
/// definition that decides what moves where.
///
/// Taken from the stored flow under the store guard ([`Flow::run_plan`]) and then used
/// WITHOUT it, which is what lets the transfer run on no lock at all.
#[derive(Debug, Clone)]
pub struct RunPlan {
    pub flow_name: String,
    pub flow_arn: String,
    source: S3SourceProperties,
    destinations: Vec<S3DestinationProperties>,
    /// The Amazon Connect Customer Profiles destinations the run INGESTS its records into,
    /// each the domain and profile object type one `destinationFlowConfigList` entry names.
    /// Held beside the Amazon S3 destinations rather than among them because the two are
    /// written differently: a file lands at an object-store location, while a record is
    /// handed to the service that owns the domain
    /// ([`super::profiles_destination`]).
    profile_destinations: Vec<CustomerProfilesDestinationProperties>,
    tasks: Vec<Task>,
    /// The ARN of the KMS key the flow's own definition records as the one its data is
    /// encrypted under — see [`object_encryption`] — or `None` for a stored flow that
    /// records no key at all.
    encryption_key_arn: Option<String>,
    /// Whether a run of this flow PULLS a window of new or updated records from its
    /// source — see [`Flow::pulls_incrementally`].
    incremental_pull: bool,
}

/// The `dataPullMode` of a scheduled flow whose every run transfers only what changed
/// since the last one (`smithy_query(query="shape", shape="DataPullMode")`).
pub const DATA_PULL_MODE_INCREMENTAL: &str = "Incremental";

impl RunPlan {
    /// How many destinations this run writes in all — what the per-run destination ceiling is
    /// spent against, whichever kind each one is.
    fn destination_count(&self) -> usize {
        self.destinations.len() + self.profile_destinations.len()
    }
}

impl Flow {
    /// What a run of this flow would move, or `None` when an endpoint of it is one this
    /// emulator performs no transfer to.
    ///
    /// `None` is the case this emulator performs no transfer for: a connector that is an
    /// application endpoint reached over an outbound connection this emulator does not make,
    /// so such a run is reported as not performed rather than as a transfer nothing backs.
    /// The endpoints it DOES perform are the ones that live in this process: an Amazon S3
    /// location, which is the one object store every service of this emulator writes an
    /// object to, and an Amazon Connect Customer Profiles domain, which is a resource of
    /// another service mounted beside this one. A flow with SEVERAL destinations is planned
    /// in full — each one is written — and one naming any other kind of destination is not
    /// planned at all, so no run of it reports a partial transfer as a success.
    pub fn run_plan(&self) -> Option<RunPlan> {
        let source = self
            .source_flow_config
            .source_connector_properties
            .s3
            .clone()?;
        if self.destination_flow_config_list.is_empty() {
            return None;
        }
        let mut destinations = Vec::with_capacity(self.destination_flow_config_list.len());
        let mut profile_destinations = Vec::new();
        for destination in &self.destination_flow_config_list {
            let properties = &destination.destination_connector_properties;
            match (&properties.s3, &properties.customer_profiles) {
                (Some(location), _) => destinations.push(location.clone()),
                (None, Some(domain)) => profile_destinations.push(domain.clone()),
                (None, None) => return None,
            }
        }
        Some(RunPlan {
            flow_name: self.flow_name.clone(),
            flow_arn: self.flow_arn.clone(),
            source,
            destinations,
            profile_destinations,
            tasks: self.tasks.clone(),
            encryption_key_arn: self.kms_arn.clone(),
            incremental_pull: self.pulls_incrementally(),
        })
    }

    /// `true` when a run of this flow QUERIES its source for the records that are new or
    /// updated, rather than transferring everything the source location holds.
    ///
    /// It is what decides whether a run has a data-pull window to report at all:
    /// `dataPullStartTime` and `dataPullEndTime` are "[t]he timestamp that determines the
    /// first new or updated record to be transferred in the flow run" and the one "that
    /// indicates the last" (`smithy_query(query="shape", shape="ExecutionRecord")`) — the
    /// bounds of that query — so a run that made no such query has neither.
    ///
    /// A flow declares the query in its definition, in either of the two places the model
    /// puts it: `incrementalPullConfig` "[d]efines the configuration for a scheduled
    /// incremental data pull" and names the datetime field it is made over
    /// (`smithy_query(query="doc", shape="SourceFlowConfig",
    /// member="incrementalPullConfig")`), and a scheduled trigger's `dataPullMode`
    /// "[s]pecifies whether a scheduled flow has an incremental data transfer or a
    /// complete data transfer for each flow run" (`smithy_query(query="doc",
    /// shape="ScheduledTriggerProperties", member="dataPullMode")`).
    pub fn pulls_incrementally(&self) -> bool {
        let names_datetime_field = self
            .source_flow_config
            .incremental_pull_config
            .as_ref()
            .and_then(|config| config.datetime_type_field_name.as_deref())
            .is_some_and(|field| !field.is_empty());
        let incremental_schedule = self
            .trigger_config
            .trigger_properties
            .as_ref()
            .and_then(|properties| properties.scheduled.as_ref())
            .and_then(|scheduled| scheduled.data_pull_mode.as_deref())
            == Some(DATA_PULL_MODE_INCREMENTAL);
        names_datetime_field || incremental_schedule
    }
}

/// One file a run writes: where it goes and in what file type.
#[derive(Debug, Clone)]
struct Written {
    bucket: String,
    key: String,
    file_type: String,
}

/// What the READ phase of a run took out of the object store: the source bodies, the
/// volume they came to, and the files the run has to write.
#[derive(Debug)]
struct ReadSource {
    bodies: Vec<Vec<u8>>,
    bytes_processed: i64,
    written: Vec<Written>,
}

/// The output of the caller-sized phase: the bytes of each destination file, how many
/// records they hold, and those records as the JSON objects a destination that takes records
/// one by one is handed.
#[derive(Debug)]
struct Prepared {
    files: Vec<Vec<u8>>,
    records: i64,
    /// One rendered object per record, for a run with a destination that INGESTS records
    /// ([`RunPlan::profile_destinations`]); empty for a run that writes only files, which
    /// needs no second rendering of what it already encoded.
    ingested: Vec<String>,
}

/// Perform the run `execution_id` of the flow `plan` describes, and report its outcome.
///
/// The outcome is the status the run ENDS in and the volume it moved, decided here and
/// now: the transfer itself happens in this call, as it does in AppFlow, and the clock
/// owes the run only the transition to that status (see [`super::ExecutionOutcome`]).
///
/// Four phases, so no lock is held across the caller-sized work: the object store is read
/// under its guard, the parse and encode run on the blocking pool under
/// [`RUN_WORK_BUDGET`], the output is written under the guard again, and the records a
/// Customer Profiles destination takes are delivered to the service that owns it, on no lock
/// at all.
///
/// A record that destination would not take is a PUT FAILURE of the run rather than a failed
/// transfer: "[s]pecifies the failure count for the attempted flow"
/// (`smithy_query(query="shape", shape="ErrorInfo")`) is where a run accounts for the records
/// its destination did not accept, and the run still moved what it read. Only a transfer that
/// could not be made at all ends in the service's modelled failure state.
pub async fn perform_run<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    plan: &RunPlan,
    execution_id: &str,
    started_at: SystemTime,
) -> ExecutionOutcome {
    let read = match read_source(engine, plan, execution_id) {
        Ok(read) => read,
        Err(reason) => return failed(reason),
    };

    // The parse, the field mapping and the encode are sized by what the caller put in the
    // source bucket, so they run OFF the async worker and under a wall-clock budget: a run
    // that exceeds it is abandoned rather than occupying the process.
    let input_file_type = input_file_type(&plan.source).to_string();
    let output_file_types: Vec<String> = read
        .written
        .iter()
        .map(|written| written.file_type.clone())
        .collect();
    let tasks = plan.tasks.clone();
    let bodies = read.bodies;
    let ingests_records = !plan.profile_destinations.is_empty();
    let prepared = ::tokio::time::timeout(
        RUN_WORK_BUDGET,
        ::tokio::task::spawn_blocking(move || {
            prepare(
                &bodies,
                &input_file_type,
                &tasks,
                &output_file_types,
                ingests_records,
            )
        }),
    )
    .await;
    let prepared = match prepared {
        Ok(Ok(Ok(prepared))) => prepared,
        Ok(Ok(Err(reason))) => return failed(reason),
        // The blocking task could not be joined at all, which is this service's own
        // failure rather than anything the request asked for.
        Ok(Err(_)) => return failed(RECORDS_NOT_ENCODED),
        Err(_) => return failed(RUN_TOOK_TOO_LONG),
    };
    let data_pull_end_time = SystemTime::now();

    let bytes_written = match write_output(engine, plan, &read.written, prepared.files) {
        Ok(bytes_written) => bytes_written,
        Err(reason) => return failed(reason),
    };

    // The records a Customer Profiles destination takes, handed to the service that owns the
    // domain — after the files, and on no lock, because that service writes its own store and
    // reports what it could not key on its domain's dead-letter queue.
    let mut delivered = ProfilesDelivery::default();
    for destination in &plan.profile_destinations {
        match deliver_profile_objects(
            ctx,
            &super::request_region(ctx.parts()),
            destination,
            &prepared.ingested,
        )
        .await
        {
            Ok(delivery) => delivered = delivered.and(delivery),
            // A delivery that could not be made at all is a transfer that did not happen.
            Err(reason) => return failed(reason),
        }
    }

    ExecutionOutcome {
        status: ExecutionStatus::Successful,
        result: ExecutionResult {
            // The records a destination would not take, counted as the put failures they
            // are; a run whose destinations took everything they were handed has no error
            // information to report at all.
            error_info: (delivered.put_failures > 0).then_some(ErrorInfo {
                put_failures_count: Some(delivered.put_failures),
                // The sentence `errorInfo` carries states why a FLOW failed, and this one
                // did not: what the per-record failures are reported by is the count
                // beside it.
                execution_message: None,
            }),
            bytes_processed: Some(read.bytes_processed),
            bytes_written: Some(bytes_written.saturating_add(delivered.bytes_written)),
            records_processed: Some(prepared.records),
            // One process read the source and wrote the destinations, and no page size
            // bounded it: `maxPageSize` is "the maximum number of records that Amazon
            // AppFlow receives in each page of the response from your SAP application"
            // (`smithy_query(query="shape", shape="ExecutionResult")`), which an
            // Amazon S3 source has none of — reported as the zero it is, so a client
            // reading the counter can tell "none" from "not reported".
            num_parallel_processes: Some(1),
            max_page_size: Some(0),
        },
        // The window of new or updated records this run pulled, for a run that
        // queried its source for one at all (see [`Flow::pulls_incrementally`]): from
        // when it began reading the source to when it had finished. A run that
        // transfers everything the source location holds made no such query, so it
        // reports neither bound rather than describing a data pull as having happened.
        data_pull_start_time: plan.incremental_pull.then_some(started_at),
        data_pull_end_time: plan.incremental_pull.then_some(data_pull_end_time),
    }
}

/// The READ phase: everything this run needs out of the object store, taken under its
/// guard and nothing else done while it is held.
///
/// It also resolves every location the run will write and checks the grant on it BEFORE
/// anything is read into records, so a run that could not write anywhere reports that
/// instead of the work it would have done. `Err` is the sentence the run reports.
fn read_source<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    plan: &RunPlan,
    execution_id: &str,
) -> Result<ReadSource, &'static str> {
    let Some(object_store) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)
    else {
        return Err(OBJECT_STORE_UNREACHABLE);
    };
    // The work of a run is multiplied by the destinations it writes, so the count is
    // capped before anything is read — a definition past the ceiling is refused where it
    // is stored, and this is what holds for one that was stored before that refusal
    // existed.
    if plan.destination_count() > MAX_DESTINATIONS_PER_RUN {
        return Err(TOO_MANY_DESTINATIONS);
    }

    // Held for this block only: the bodies and the policy documents are copied out, and
    // every judgement over them is made after the guard is dropped.
    let (bodies, bytes_processed, source_policy, written) = {
        let store = object_store.lock();
        let Some(source_bucket) = store.bucket(&plan.source.bucket_name) else {
            return Err(NO_SOURCE_BUCKET);
        };
        let source_prefix = plan.source.bucket_prefix.clone().unwrap_or_default();
        let source_policy = source_bucket.policy.clone();
        let mut keyed: Vec<(&str, &::service_com_amazonaws_s3_amazons3::state::StoredBytes)> =
            source_bucket
            .objects()
            .filter(|(key, _)| key.starts_with(&source_prefix))
            .map(|(key, object)| (key, &object.body))
            .collect();
        if keyed.len() > MAX_SOURCE_OBJECTS_PER_RUN {
            return Err(TOO_MANY_SOURCE_FILES);
        }
        keyed.sort_by(|left, right| left.0.cmp(right.0));
        // The byte ceiling is applied BEFORE the bodies are copied, so the copy itself is
        // bounded rather than checked afterwards.
        let mut bytes_processed = 0usize;
        for (_, body) in &keyed {
            bytes_processed += body.len();
            if bytes_processed > MAX_SOURCE_BYTES_PER_RUN {
                return Err(TOO_MUCH_SOURCE_DATA);
            }
        }
        // Each body is taken as one buffer, which the object store bounds the size of: a body
        // it will not hold as one is not read at all, so the run transfers what it could read.
        let bodies: Vec<Vec<u8>> = keyed
            .into_iter()
            .filter_map(|(_, body)| body.read_whole())
            .collect();

        let mut written = Vec::with_capacity(plan.destinations.len());
        for destination in &plan.destinations {
            let Some(bucket) = store.bucket(&destination.bucket_name) else {
                return Err(NO_DESTINATION_BUCKET);
            };
            written.push((
                Written {
                    bucket: destination.bucket_name.clone(),
                    key: destination_key(
                        destination.bucket_prefix.as_deref(),
                        &plan.flow_name,
                        execution_id,
                    ),
                    file_type: output_file_type(destination).to_string(),
                },
                bucket.policy.clone(),
            ));
        }
        (bodies, bytes_processed as i64, source_policy, written)
    };

    if !admits(
        source_policy.as_deref(),
        &SOURCE_ACTIONS,
        &plan.source.bucket_name,
        plan.source.bucket_prefix.as_deref().unwrap_or_default(),
        Some(&plan.flow_arn),
    ) {
        return Err(SOURCE_ACCESS_DENIED);
    }
    let mut destinations = Vec::with_capacity(written.len());
    for (destination, policy) in written {
        if !admits(
            policy.as_deref(),
            &DESTINATION_ACTIONS,
            &destination.bucket,
            &destination.key,
            Some(&plan.flow_arn),
        ) {
            return Err(DESTINATION_ACCESS_DENIED);
        }
        destinations.push(destination);
    }

    Ok(ReadSource {
        bodies,
        bytes_processed,
        written: destinations,
    })
}

/// The caller-sized phase: read the records out of the source bodies, map each one, and
/// encode the result once per destination file type.
///
/// Runs on the blocking pool with no lock held, and bounds ITSELF: at most
/// [`MAX_RECORDS_PER_RUN`] records are allocated (the remaining budget is passed INTO the
/// parse, so a source holding more is reported rather than materialised), the encode is
/// refused before it begins when the records carry more fields than
/// [`MAX_FIELDS_PER_RUN`] or more cells than [`MAX_CELLS_PER_RUN`] between them, the bytes
/// it produces are spent from one allowance, and the deadline is asked between every unit
/// of work — so a run that exceeds any of them stops here rather than running on.
fn prepare(
    bodies: &[Vec<u8>],
    input_file_type: &str,
    tasks: &[Task],
    output_file_types: &[String],
    ingests_records: bool,
) -> Result<Prepared, &'static str> {
    let mut budget = Budget::new();
    let mapping = FieldMapping::of(tasks);
    // The field names this run's records stand under, interned as the files are read so no
    // cell carries a copy of the name it is written under.
    let mut names = FieldNames::default();
    let mut records: Vec<Record> = Vec::new();
    for body in bodies {
        budget.still_running()?;
        // The record, field and cell allowances are spent INSIDE the parse, as each record
        // is produced, so a source holding more than one run moves is refused while it is
        // being read rather than after all of it has been materialised.
        for record in records_of_source_file(body, input_file_type, &mut names, &mut budget)? {
            records.push(mapping.applied_to(&record, &mut names));
        }
    }

    // The encode walks every field of every record, so its cost is their PRODUCT: the
    // distinct columns are counted here, over records whose own fields and cells the parse
    // has already bounded one by one.
    let columns = columns_of(&records);
    if columns.len() > MAX_FIELDS_PER_RUN {
        return Err(TOO_MANY_FIELDS);
    }
    if columns.len().saturating_mul(records.len()) > MAX_CELLS_PER_RUN {
        return Err(TOO_MANY_CELLS);
    }
    let mut files = Vec::with_capacity(output_file_types.len());
    for file_type in output_file_types {
        budget.still_running()?;
        // The output allowance is spent INSIDE the encode, row by row, so a file that
        // would exceed it is abandoned while it is being built rather than after it has
        // been held whole in memory.
        files.push(encode_records(&records, &columns, file_type, &mut budget)?);
    }
    Ok(Prepared {
        files,
        records: records.len() as i64,
        ingested: ingested_objects(&records, ingests_records, &mut budget)?,
    })
}

/// The records of this run as the JSON objects a destination that INGESTS records one by one
/// is handed, or none at all for a run with no such destination.
///
/// Each object is rendered from the record AS HELD, so the destination service receives the
/// record's fields under the names and in the order the source presented them — the same
/// rendering a JSON file of this run carries ([`JsonObject`]). The bytes are charged to the
/// run's output allowance and the deadline is asked between records, exactly as an encode
/// spends them, and how many records one run delivers this way is capped BEFORE any of them
/// is rendered.
fn ingested_objects(
    records: &[Record],
    ingests_records: bool,
    budget: &mut Budget,
) -> Result<Vec<String>, &'static str> {
    if !ingests_records {
        return Ok(Vec::new());
    }
    if records.len() > MAX_INGESTED_RECORDS_PER_RUN {
        return Err(TOO_MANY_INGESTED_RECORDS);
    }
    let mut objects = Vec::with_capacity(records.len());
    for record in records {
        budget.still_running()?;
        let object =
            ::serde_json::to_string(&JsonObject(record)).map_err(|_| RECORDS_NOT_ENCODED)?;
        budget.spend_output(object.len())?;
        objects.push(object);
    }
    Ok(objects)
}

/// The records of ONE source file a run transfers: read as the input file type the
/// definition declares, and — for a file that is not of that type at all — as the OTHER type
/// `S3InputFileType` names (`smithy_query(query="shape", shape="S3InputFileType")` declares
/// exactly two).
///
/// A file still holds the records it holds whatever the definition said it would, and a
/// source location carries no per-file declaration — the `s3InputFormatConfig` is the
/// location's, and a definition may carry none at all — so a run that gave up on such a file
/// would move nothing for a source this emulator can read perfectly well. This is the rule a
/// schema discovery over the same files already follows ([`source_fields_in`]), applied where
/// the records themselves are read, so the fields a definition is expanded against and the
/// records a run moves come out of one reading of the source.
///
/// The allowances and the deadline are spent by the reading that produced the records, as
/// they are for a file read as the declared type at first ask; only a file the declared
/// reader could not read AT ALL ([`UNREADABLE_SOURCE`]) is offered to the other one, so a
/// ceiling a parse met is the run's outcome rather than a reason to parse the file again.
fn records_of_source_file(
    body: &[u8],
    file_type: &str,
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Vec<Record>, &'static str> {
    match parse_records(body, file_type, names, budget) {
        Err(reason) if reason == UNREADABLE_SOURCE => {
            parse_records(body, other_file_type(file_type), names, budget)
        }
        read => read,
    }
}

/// The other of the two types `S3InputFileType` names.
fn other_file_type(file_type: &str) -> &'static str {
    if file_type == FILE_TYPE_CSV {
        DEFAULT_FILE_TYPE
    } else {
        FILE_TYPE_CSV
    }
}

/// The WRITE phase: one file per destination, under the object store's guard, answering
/// the bytes written in all. `Err` is the sentence the run reports.
fn write_output<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    plan: &RunPlan,
    written: &[Written],
    files: Vec<Vec<u8>>,
) -> Result<i64, &'static str> {
    let Some(object_store) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)
    else {
        return Err(OBJECT_STORE_UNREACHABLE);
    };
    let mut store = object_store.lock();
    let mut bytes_written = 0i64;
    for (destination, body) in written.iter().zip(files) {
        bytes_written += body.len() as i64;
        let object = stored_object(
            &store,
            &destination.bucket,
            plan.encryption_key_arn.as_deref(),
            body,
        );
        if !matches!(
            store.put_object(&destination.bucket, &destination.key, object),
            Some(
                ::service_com_amazonaws_s3_amazons3::state::ObjectWrite::Created
                    | ::service_com_amazonaws_s3_amazons3::state::ObjectWrite::Replaced
            )
        ) {
            return Err(DESTINATION_REFUSED_WRITE);
        }
    }
    Ok(bytes_written)
}

/// One end of a transfer, as the definition names it: the bucket, the key the actions are
/// taken on, and the actions that end's grant has to cover.
type Location<'definition> = (
    &'definition str,
    String,
    &'static [(&'static str, Addressed)],
);

/// Why an Amazon S3 location a definition names is one AppFlow could not use, as the
/// sentence the refusal carries, or `None` when every location it names is usable.
///
/// A definition AppFlow STORES has to be one it could run: the bucket each Amazon S3
/// location names has to exist, and its policy has to grant the AppFlow service principal
/// the actions a run takes on that end of the transfer (see [`admits`]) — so a flow that
/// could never move data is refused when it is defined rather than created and left to
/// fail every run. A location naming any other connector is a connector application
/// endpoint, which no bucket policy governs.
///
/// Shared by every operation that stores a definition (`CreateFlow`, `UpdateFlow`), so one
/// cannot accept a flow the other would refuse; `request` is how the refusal names the
/// call it refused ([`CREATE_FLOW_REQUEST`], [`UPDATE_FLOW_REQUEST`]). The object store's
/// guard is held only to copy the policy documents; the decision over them is made after
/// it is dropped.
pub fn unusable_s3_location<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    request: &str,
    flow_name: &str,
    flow_arn: &str,
    source_flow_config: &crate::ops::types::SourceFlowConfig,
    destination_flow_config_list: &[crate::ops::types::DestinationFlowConfig],
) -> Option<String> {
    let object_store = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)?;
    let mut locations: Vec<Location<'_>> = Vec::new();
    if let Some(source) = &source_flow_config.source_connector_properties.s3 {
        locations.push((
            &source.bucket_name,
            source.bucket_prefix.clone().unwrap_or_default(),
            &SOURCE_ACTIONS,
        ));
    }
    for destination in destination_flow_config_list {
        if let Some(target) = &destination.destination_connector_properties.s3 {
            locations.push((
                &target.bucket_name,
                // The path a run writes under, which is what the destination grant has to
                // cover; the run itself appends its own identifier below it.
                format!(
                    "{}{flow_name}",
                    target
                        .bucket_prefix
                        .as_deref()
                        .map(|prefix| format!("{}/", prefix.trim_end_matches('/')))
                        .unwrap_or_default()
                ),
                &DESTINATION_ACTIONS,
            ));
        }
    }

    let policies: Vec<Option<Option<String>>> = {
        let store = object_store.lock();
        locations
            .iter()
            .map(|(bucket, _, _)| store.bucket(bucket).map(|held| held.policy.clone()))
            .collect()
    };
    for ((bucket, key, actions), policy) in locations.into_iter().zip(policies) {
        let Some(policy) = policy else {
            return Some(format!(
                "Amazon S3 bucket {bucket} does not exist. Create the bucket and try again."
            ));
        };
        let missing = missing_actions(policy.as_deref(), actions, bucket, &key, Some(flow_arn));
        if !missing.is_empty() {
            // What the caller has to repair, named as AppFlow names it: the bucket, the
            // actions its policy still does not grant, the principal they have to be
            // granted to, and the two resources the grant has to cover — the bucket itself
            // (a listing) and every object in it (a read or a write).
            return Some(request_failed(
                request,
                &format!(
                    "The provided S3 Bucket [{bucket}] is missing the following permitted \
                     actions: [{missing}]\n. These policies must be applied to the \
                     [{APPFLOW_SERVICE_PRINCIPAL}] service principal and must be attached to \
                     all the following resources: [{bucket_arn}, {objects_arn}]",
                    missing = missing.join(", "),
                    bucket_arn =
                        ::service_com_amazonaws_s3_amazons3::state::bucket_arn(bucket),
                    objects_arn =
                        ::service_com_amazonaws_s3_amazons3::state::object_arn(bucket, "*"),
                ),
            ));
        }
    }
    None
}

/// The outcome of a run that ended in the service's modelled failure state, carrying why.
///
/// Every counter is a true zero: a run that failed moved nothing, and reporting a volume
/// for it would be a fabricated result. `putFailuresCount` is zero for the same reason —
/// no record was ever put.
fn failed(message: &str) -> ExecutionOutcome {
    ExecutionOutcome {
        status: ExecutionStatus::Error,
        result: nothing_transferred(Some(ErrorInfo {
            put_failures_count: Some(0),
            execution_message: Some(message.to_string()),
        })),
        // No data-pull window: nothing was pulled.
        data_pull_start_time: None,
        data_pull_end_time: None,
    }
}

/// Whether the bucket policy `policy` grants the AppFlow service principal every action a
/// run takes on that location — that is, whether [`missing_actions`] finds none missing.
fn admits(
    policy: Option<&str>,
    actions: &[(&str, Addressed)],
    bucket: &str,
    key: &str,
    source_arn: Option<&str>,
) -> bool {
    missing_actions(policy, actions, bucket, key, source_arn).is_empty()
}

/// Whether the bucket policy `policy` grants the AppFlow service principal what READING an
/// object-store location takes — the listing and the object read of [`SOURCE_ACTIONS`].
///
/// The one reading of a bucket policy this service makes, offered to the reads that are not a
/// flow's: a call AppFlow makes for no resource of this account names no `aws:SourceArn`, so
/// `source_arn` is `None` for one. What is granted is decided the same way either way
/// ([`missing_actions`]).
pub(super) fn read_is_admitted(
    policy: Option<&str>,
    bucket: &str,
    key: &str,
    source_arn: Option<&str>,
) -> bool {
    admits(policy, &SOURCE_ACTIONS, bucket, key, source_arn)
}

/// Which of `actions` the bucket policy `policy` does NOT grant the AppFlow service
/// principal on that location, in the order a run takes them, each as IAM spells it in a
/// policy but lowercased — the form AppFlow enumerates a missing grant in.
///
/// Each action is decided on its own, by the tree's one evaluation of a resource-based
/// policy against a request (`service_common::iam_authorization`) over the resource that
/// action is taken on, so AppFlow reads a bucket policy exactly as the object store itself
/// does: an explicit `Deny` wins, and a policy that says nothing about the action grants
/// nothing — which is what makes every action missing at a bucket with NO policy at all,
/// and only the rest missing at one whose policy covers part of what a run does.
///
/// The request carries the two condition keys AppFlow answers when it acts on a caller's
/// bucket — the account the flow belongs to and the flow's own ARN — so a policy that
/// confines its grant to this account's flows still grants it.
fn missing_actions(
    policy: Option<&str>,
    actions: &[(&str, Addressed)],
    bucket: &str,
    key: &str,
    source_arn: Option<&str>,
) -> Vec<String> {
    let Some(document) = policy else {
        return actions
            .iter()
            .map(|(action, _)| action.to_lowercase())
            .collect();
    };
    let principals = [APPFLOW_SERVICE_PRINCIPAL.to_string()];
    let mut context = vec![(
        "aws:SourceAccount".to_string(),
        ::engine::EMULATOR_ACCOUNT_ID.to_string(),
    )];
    // A call made FOR a resource of this account answers that resource's ARN; one made for no
    // resource of it — a read that describes a connector entity rather than running a flow —
    // answers the key at all, so a policy confining its grant to a flow does not grant it.
    if let Some(source_arn) = source_arn {
        context.push(("aws:SourceArn".to_string(), source_arn.to_string()));
    }
    actions
        .iter()
        .filter(|(action, addressed)| {
            let resource = match addressed {
                Addressed::Bucket => {
                    ::service_com_amazonaws_s3_amazons3::state::bucket_arn(bucket)
                }
                Addressed::Object => {
                    ::service_com_amazonaws_s3_amazons3::state::object_arn(bucket, key)
                }
            };
            let request =
                ::service_common::iam_authorization::Request::new(action, &resource, &principals)
                    .with_context(&context);
            ::service_common::iam_authorization::resource_decision(document, &request)
                != ::service_common::iam_authorization::Decision::Allowed
        })
        .map(|(action, _)| action.to_lowercase())
        .collect()
}

/// The object a run writes at a destination location.
///
/// Everything a stored object carries that a WRITE does not choose is left as a
/// `PutObject` of the same bytes would leave it: the entity tag is settled from the bytes
/// and the encryption by the object store's own function, and the checksum is the one
/// Amazon S3 itself adds to a whole-object write that names no algorithm. The encryption is
/// the one the flow's definition settles for everything it moves ([`object_encryption`]).
///
/// What the write DOES choose is the media type it uploads the file under
/// ([`TRANSFERRED_OBJECT_CONTENT_TYPE`]).
fn stored_object(
    store: &::service_com_amazonaws_s3_amazons3::state::ComAmazonawsS3Amazons3State,
    bucket: &str,
    encryption_key_arn: Option<&str>,
    body: Vec<u8>,
) -> ::service_com_amazonaws_s3_amazons3::state::Object {
    let encryption = object_encryption(store, bucket, encryption_key_arn);
    ::service_com_amazonaws_s3_amazons3::state::Object {
        // The entity tag of the bytes stored, except for an object sealed with a KMS key,
        // whose tag is not that digest — the object store's own rule for the encryption the
        // write settled on, so the transferred object carries the tag a `PutObject` of the
        // same bytes under the same encryption carries.
        etag: ::service_com_amazonaws_s3_amazons3::state::stored_object_etag(
            &::service_com_amazonaws_s3_amazons3::state::object_etag(&body),
            &encryption,
        ),
        // A run writes the file whole and names no checksum algorithm, so the object store
        // settles the checksum such a write carries — its default algorithm over all of
        // the bytes — through its own function for it, and a read or a listing of the
        // transferred object reports what the same bytes put through `PutObject` report.
        checksum: ::service_com_amazonaws_s3_amazons3::state::stored_object_checksum(None, &body),
        body: ::service_com_amazonaws_s3_amazons3::state::StoredBytes::from(body),
        version_id: None,
        last_modified: SystemTime::now(),
        storage_class: ::service_com_amazonaws_s3_amazons3::state::DEFAULT_STORAGE_CLASS
            .to_string(),
        // The upload names the media type it writes ([`TRANSFERRED_OBJECT_CONTENT_TYPE`]),
        // so this is one of the few things a transferred object does NOT leave to the
        // object store's default for a write that named none.
        content_type: Some(TRANSFERRED_OBJECT_CONTENT_TYPE.to_string()),
        cache_control: None,
        content_disposition: None,
        content_encoding: None,
        content_language: None,
        expires: None,
        website_redirect_location: None,
        metadata: ::std::collections::BTreeMap::new(),
        tags: Vec::new(),
        encryption,
        // A transferred object carries no Object Lock retention, event hold, legal hold,
        // restore, annotation or ACL of its own, and is written whole: each of those is placed
        // on a stored object afterwards by Amazon S3's own operation for it.
        retention: None,
        event_hold: None,
        legal_hold: None,
        restore: None,
        annotations: ::std::collections::BTreeMap::new(),
        acl: None,
        parts: Vec::new(),
        // And no multipart upload assembled it, so no upload id addresses its bytes.
        completed_upload_id: None,
        replication: None,
    }
}

/// How the object a run writes is encrypted at rest: under the flow's own encryption key.
///
/// A flow carries the key its data is encrypted under, and every stored flow has one: the
/// key its definition named, or the key AppFlow manages for the account when the definition
/// named none ("This is required if you do not want to use the Amazon AppFlow-managed KMS
/// key. If you don't provide anything here, Amazon AppFlow uses the Amazon AppFlow-managed
/// KMS key", `smithy_query(query="doc", shape="CreateFlowRequest", member="kmsArn")`). So
/// the object a run writes is stored with KMS server-side encryption under THAT key, and a
/// later read of it reports the mode it was stored under together with the key id that
/// encrypted it — the same key `DescribeFlow` reports for the flow, so the two readings of
/// one flow's encryption cannot disagree.
///
/// A flow recording no key at all asks for no encryption of its own, which is the case the
/// destination bucket's own default encryption configuration decides, exactly as it decides
/// for any other write to that bucket that names none.
///
/// WHICH configuration either case comes to is the object store's own rule, shared with
/// every other service that writes an object into a bucket
/// ([`::service_com_amazonaws_s3_amazons3::state::written_object_encryption`]), so a flow
/// run's output and a delivery's cannot be stored under different records of one key.
fn object_encryption(
    store: &::service_com_amazonaws_s3_amazons3::state::ComAmazonawsS3Amazons3State,
    bucket: &str,
    encryption_key_arn: Option<&str>,
) -> ::service_com_amazonaws_s3_amazons3::state::ObjectEncryption {
    ::service_com_amazonaws_s3_amazons3::state::written_object_encryption(
        store,
        bucket,
        encryption_key_arn,
    )
}

/// The key a run writes its file at: the destination prefix, then the flow, then the run
/// that produced the file — three segments, with no further path element and no file-name
/// extension.
///
/// The run's own identifier is the LAST segment, so two runs of one flow never overwrite
/// each other's output and a reader can tell which run wrote what; the flow name is above
/// it, so two flows writing under one prefix stay apart. A destination naming no prefix
/// writes at the top of the bucket.
fn destination_key(prefix: Option<&str>, flow_name: &str, execution_id: &str) -> String {
    let within_flow = format!("{flow_name}/{execution_id}");
    match prefix
        .map(|prefix| prefix.trim_end_matches('/'))
        .filter(|prefix| !prefix.is_empty())
    {
        Some(prefix) => format!("{prefix}/{within_flow}"),
        None => within_flow,
    }
}

/// The file type a source location's files are read as: the one its input format declares,
/// or [`DEFAULT_FILE_TYPE`] when it declares none.
fn input_file_type(source: &S3SourceProperties) -> &str {
    source
        .s3_input_format_config
        .as_ref()
        .and_then(|config| config.s3_input_file_type.as_deref())
        .unwrap_or(DEFAULT_FILE_TYPE)
}

/// The file type a destination location's file is written as: the one its output format
/// declares, or [`DEFAULT_FILE_TYPE`] when it declares none.
fn output_file_type(destination: &S3DestinationProperties) -> &str {
    destination
        .s3_output_format_config
        .as_ref()
        .and_then(|config| config.file_type.as_deref())
        .unwrap_or(DEFAULT_FILE_TYPE)
}

/// The records of one source file, or the sentence the run reports: [`UNREADABLE_SOURCE`]
/// when the file is not that file type at all, and the ceiling's own sentence when it holds
/// more records, fields or cells than one run moves ([`Budget`], spent as the records are
/// produced).
///
/// A `JSON` file is read as the records it carries in any of the three shapes a record set
/// is written in — one object, an array of them, or one object per line — because all
/// three are JSON and a flow declares only the type, not the shape. A `CSV` file is read
/// through a maintained CSV reader, whose first row names the fields.
fn parse_records(
    body: &[u8],
    file_type: &str,
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Vec<Record>, &'static str> {
    match file_type {
        FILE_TYPE_CSV => parse_csv(body, names, budget),
        // Every other declared input type is JSON: `S3InputFileType` names only the two
        // (`smithy_query(query="shape", shape="S3InputFileType")`).
        _ => parse_json(body, names, budget),
    }
}

/// The records of a JSON source file.
///
/// Each record is read into [`Record`], so the fields of every record come out in the
/// order the source file wrote them — which is the order they are written back out in.
/// Anything that is not a record, or a set of them, is not this file type at all.
///
/// An array is read ELEMENT BY ELEMENT, each record admitted by this run's allowances
/// before the next one is read ([`AdmittedRecords`]), so a document holding more records
/// than one run moves never has all of them materialised at once. Every member a record
/// carries is read as a field of it, under the name the document wrote: the names of a
/// record set are the caller's data, so no reading here reserves one of them for a purpose
/// of its own.
///
/// WHICH shape a document is written in is settled by the first thing it holds, BEFORE any
/// of it is read: an allowance is spent as a record is produced, so a shape attempted and
/// then abandoned would charge a run for records another shape's reading charges it for
/// again.
fn parse_json(
    body: &[u8],
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Vec<Record>, &'static str> {
    match leading_token(body) {
        // A set of records written as one document: an array of them.
        Some(b'[') => {
            let mut elements = ::serde_json::Deserializer::from_slice(body);
            let read = ::serde::de::DeserializeSeed::deserialize(
                AdmittedRecords { names, budget },
                &mut elements,
            )
            .map_err(|_| UNREADABLE_SOURCE)?;
            // An allowance of the run is spent, which is this run's outcome.
            let records = read?;
            // The array is a record set only if it is the whole document.
            elements.end().map_err(|_| UNREADABLE_SOURCE)?;
            Ok(records)
        }
        // One record on its own: the whole document is that record — or, where it is not,
        // the records that document was appended to, one per line.
        Some(b'{') => match ::serde_json::from_slice::<ReadRecord>(body) {
            Ok(read) => Ok(vec![admitted(read, names, budget)?]),
            Err(_) => records_per_line(body, names, budget),
        },
        _ => records_per_line(body, names, budget),
    }
}

/// The records of a document written one record per LINE: the shape a record set is written
/// in when it is appended to rather than built as one document.
fn records_per_line(
    body: &[u8],
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Vec<Record>, &'static str> {
    let text = ::std::str::from_utf8(body).map_err(|_| UNREADABLE_SOURCE)?;
    let mut records = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        records.push(record_of(line.as_bytes(), names, budget)?);
    }
    Ok(records)
}

/// The first thing a document holds, whatever white space leads up to it — the one byte
/// that says which shape its record set is written in.
fn leading_token(body: &[u8]) -> Option<u8> {
    body.iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
}

/// The records of a JSON array, read and admitted ONE element at a time.
///
/// A seed rather than a collection the whole array is read into first: each record is built
/// and spent from the run's allowances as the element it comes from is reached, and the
/// first record the allowances refuse stops the read — so a document holding more records,
/// fields or cells than one run moves is refused as its records are produced rather than
/// materialised and then refused.
///
/// It is also a reading in which a record's member NAMES are nothing but field names. A
/// reading that borrows each element's raw text instead has to reserve one member name for
/// the JSON implementation's own use, and a source record may carry any name a JSON
/// document can write.
struct AdmittedRecords<'run> {
    names: &'run mut FieldNames,
    budget: &'run mut Budget,
}

impl<'de> ::serde::de::DeserializeSeed<'de> for AdmittedRecords<'_> {
    type Value = Result<Vec<Record>, &'static str>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: ::serde::Deserializer<'de>,
    {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> ::serde::de::Visitor<'de> for AdmittedRecords<'_> {
    type Value = Result<Vec<Record>, &'static str>;

    fn expecting(&self, formatter: &mut ::std::fmt::Formatter) -> ::std::fmt::Result {
        formatter.write_str("an array of records")
    }

    fn visit_seq<A>(self, mut elements: A) -> Result<Self::Value, A::Error>
    where
        A: ::serde::de::SeqAccess<'de>,
    {
        let mut records = Vec::new();
        while let Some(read) = elements.next_element::<ReadRecord>()? {
            match admitted(read, &mut *self.names, &mut *self.budget) {
                Ok(record) => records.push(record),
                Err(refusal) => return Ok(Err(refusal)),
            }
        }
        Ok(Ok(records))
    }
}

/// One record out of the JSON text `body`, admitted by this run's allowances.
fn record_of(
    body: &[u8],
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Record, &'static str> {
    let read: ReadRecord = ::serde_json::from_slice(body).map_err(|_| UNREADABLE_SOURCE)?;
    admitted(read, names, budget)
}

/// `read` as a record this run KEEPS: its record and its cells spent from the run's
/// allowances first — so a source expanding into more than one run moves is refused as its
/// records are produced — and its field names interned, so the record shares them with
/// every other record of the same file.
fn admitted(
    read: ReadRecord,
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Record, &'static str> {
    budget.take_record()?;
    budget.spend_record_fields(read.len())?;
    Ok(read
        .into_iter()
        .map(|(field, value)| (names.intern(&field), value))
        .collect())
}

/// The records of a CSV source file, read by the `csv` crate: the first row names the
/// fields — in the order it names them, which is the order the records it heads carry their
/// fields in — and every later row is a record of string values.
///
/// The header row's names are interned ONCE for the file, so a row costs the values it
/// carries and not a copy of every name it carries them under.
fn parse_csv(
    body: &[u8],
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<Vec<Record>, &'static str> {
    let mut reader = ::csv::Reader::from_reader(body);
    let headers: Vec<FieldName> = reader
        .headers()
        .map_err(|_| UNREADABLE_SOURCE)?
        .iter()
        .map(|field| names.intern(field))
        .collect();
    let mut records = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|_| UNREADABLE_SOURCE)?;
        budget.take_record()?;
        budget.spend_record_fields(row.len().min(headers.len()))?;
        records.push(
            headers
                .iter()
                .map(::std::sync::Arc::clone)
                .zip(
                    row.iter()
                        .map(|value| ::serde_json::Value::String(value.to_string())),
                )
                .collect(),
        );
    }
    Ok(records)
}

/// The bytes of the destination file holding `records`, in `file_type`, whose columns are
/// `columns` — spending `budget` as it goes, so an encode stops as soon as the run's
/// deadline has passed or its output allowance is gone instead of building the rest.
fn encode_records(
    records: &[Record],
    columns: &[FieldName],
    file_type: &str,
    budget: &mut Budget,
) -> Result<Vec<u8>, &'static str> {
    match file_type {
        FILE_TYPE_CSV => encode_csv(records, columns, budget),
        FILE_TYPE_PARQUET => encode_parquet(records, columns, budget),
        // Every other declared output type is JSON: `FileType` names only the three
        // (`smithy_query(query="shape", shape="FileType")`).
        _ => encode_json(records, budget),
    }
}

/// `records` as a JSON file: one record per line, which is the shape a record set is read
/// back from a file it was appended to.
///
/// Each line is charged to the run's output allowance BEFORE it is appended, so the file
/// this builds can never be larger than the allowance that was left.
fn encode_json(records: &[Record], budget: &mut Budget) -> Result<Vec<u8>, &'static str> {
    let mut body = String::new();
    for record in records {
        budget.still_running()?;
        // The record is written AS HELD, so its members land in the order the source
        // record presented them rather than in any order of this encoder's choosing.
        let line = ::serde_json::to_string(&JsonObject(record)).map_err(|_| RECORDS_NOT_ENCODED)?;
        budget.spend_output(line.len() + 1)?;
        body.push_str(&line);
        body.push('\n');
    }
    Ok(body.into_bytes())
}

/// One record as the JSON object a line of a JSON file carries: its fields in the order
/// the record holds them, each under the name it is written as.
///
/// The adapter exists because a record's field names are SHARED handles ([`FieldName`]) and
/// the serializer is given the name itself rather than the handle; the order is the record's
/// own either way.
struct JsonObject<'record>(&'record Record);

impl ::serde::Serialize for JsonObject<'_> {
    fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(field, value)| (&**field, value)))
    }
}

/// `records` as a CSV file, written by the `csv` crate: one header row naming every field
/// any record carries, then one row per record with an empty cell for a field that record
/// does not carry.
///
/// Every row is charged to the run's output allowance as it lands — the bytes the writer
/// actually produced, read back off its own buffer — so the file this builds can never be
/// larger than the allowance that was left.
fn encode_csv(
    records: &[Record],
    columns: &[FieldName],
    budget: &mut Budget,
) -> Result<Vec<u8>, &'static str> {
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    let mut charged = 0usize;
    writer
        .write_record(columns.iter().map(|column| column.as_bytes()))
        .map_err(|_| RECORDS_NOT_ENCODED)?;
    for record in records {
        budget.still_running()?;
        let row: Vec<String> = columns
            .iter()
            .map(|column| record.get(column).map(cell).unwrap_or_default())
            .collect();
        writer.write_record(&row).map_err(|_| RECORDS_NOT_ENCODED)?;
        // Flushed so what the writer has produced so far IS what its buffer holds, and
        // the growth since the last row is what this row cost.
        writer.flush().map_err(|_| RECORDS_NOT_ENCODED)?;
        let produced = writer.get_ref().len();
        budget.spend_output(produced.saturating_sub(charged))?;
        charged = produced;
    }
    writer.into_inner().map_err(|_| RECORDS_NOT_ENCODED)
}

/// `records` as an Apache Parquet file, written by the Apache implementation of the
/// format: one OPTIONAL UTF-8 column per field any record carries, and one row per record
/// whose cell is absent where that record carries no value for the field.
///
/// Each column's values are charged to the run's output allowance before they are handed
/// to the writer, so the bytes this holds can never exceed the allowance that was left.
fn encode_parquet(
    records: &[Record],
    columns: &[FieldName],
    budget: &mut Budget,
) -> Result<Vec<u8>, &'static str> {
    use ::parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
    use ::parquet::data_type::{ByteArray, ByteArrayType};
    use ::parquet::file::properties::WriterProperties;
    use ::parquet::file::writer::SerializedFileWriter;
    use ::parquet::schema::types::Type as SchemaType;

    let mut fields = Vec::with_capacity(columns.len());
    for column in columns {
        fields.push(::std::sync::Arc::new(
            SchemaType::primitive_type_builder(column, PhysicalType::BYTE_ARRAY)
                // Optional: a record need not carry a value for every field the file has
                // a column for.
                .with_repetition(Repetition::OPTIONAL)
                .with_converted_type(ConvertedType::UTF8)
                .build()
                .map_err(|_| RECORDS_NOT_ENCODED)?,
        ));
    }
    let schema = SchemaType::group_type_builder("flow_record")
        .with_fields(fields)
        .build()
        .map_err(|_| RECORDS_NOT_ENCODED)?;
    let mut writer = SerializedFileWriter::new(
        Vec::new(),
        ::std::sync::Arc::new(schema),
        ::std::sync::Arc::new(WriterProperties::builder().build()),
    )
    .map_err(|_| RECORDS_NOT_ENCODED)?;
    if !records.is_empty() {
        let mut row_group = writer.next_row_group().map_err(|_| RECORDS_NOT_ENCODED)?;
        let mut column = 0usize;
        while let Some(mut column_writer) =
            row_group.next_column().map_err(|_| RECORDS_NOT_ENCODED)?
        {
            budget.still_running()?;
            // One column per field, in the order the schema declares them, so the writer
            // and the schema cannot disagree about which field is being written.
            let name = columns.get(column).ok_or(RECORDS_NOT_ENCODED)?;
            let mut values: Vec<ByteArray> = Vec::new();
            let mut levels: Vec<i16> = Vec::with_capacity(records.len());
            for record in records {
                match record.get(name) {
                    Some(value) => {
                        let text = cell(value);
                        budget.spend_output(text.len())?;
                        values.push(ByteArray::from(text.as_bytes()));
                        levels.push(1);
                    }
                    None => levels.push(0),
                }
            }
            column_writer
                .typed::<ByteArrayType>()
                .write_batch(&values, Some(&levels), None)
                .map_err(|_| RECORDS_NOT_ENCODED)?;
            column_writer.close().map_err(|_| RECORDS_NOT_ENCODED)?;
            column += 1;
        }
        row_group.close().map_err(|_| RECORDS_NOT_ENCODED)?;
    }
    writer
        .into_inner()
        .map_err(|_| RECORDS_NOT_ENCODED)
        .map(|buffer| buffer.to_vec())
}

/// Every field any record carries, in the order the records present them — the columns of
/// a tabular destination file.
///
/// First appearance first: the columns of a file are the fields of the records it holds, so
/// they stand in the order those records carry them (see [`Record`]) and a record set whose
/// later records carry a field the first did not have it appended. Deterministic, so the
/// same records always produce the same file.
fn columns_of(records: &[Record]) -> Vec<FieldName> {
    let mut columns: IndexSet<&FieldName> = IndexSet::new();
    for record in records {
        columns.extend(record.keys());
    }
    columns.into_iter().map(::std::sync::Arc::clone).collect()
}

/// One field's value as the text a tabular file's cell holds: a string value as itself,
/// anything else as the JSON it is.
fn cell(value: &::serde_json::Value) -> String {
    match value {
        ::serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The field mapping a flow's `tasks` declare: which source fields a run reads, and the
/// name each one is written under.
///
/// The three rules it holds are the task types' own
/// (`smithy_query(query="shape", shape="TaskType")`):
///
/// * a `Filter` task PROJECTS the source fields a run reads, so a flow that carries one
///   reads those fields and no others, and a flow that carries none reads every field a
///   record holds;
/// * a `Map` task maps one read field onto the `destinationField` it is written under, and
///   a field no task maps keeps its own name;
/// * a `Map_all` task maps every field, except the ones its
///   `EXCLUDE_SOURCE_FIELDS_LIST` property names — which are therefore not written at all.
#[derive(Debug, Default)]
struct FieldMapping {
    /// The fields a run reads, or `None` for every field a record holds.
    projected: Option<BTreeSet<String>>,
    /// The fields no run writes.
    excluded: BTreeSet<String>,
    /// The name a read field is written under, for the fields a task renames.
    renamed: BTreeMap<String, String>,
}

impl FieldMapping {
    /// The mapping `tasks` declare.
    fn of(tasks: &[Task]) -> Self {
        let mut mapping = Self::default();
        for task in tasks {
            match task.task_type.as_str() {
                TASK_TYPE_FILTER => {
                    mapping
                        .projected
                        .get_or_insert_with(BTreeSet::new)
                        .extend(task.source_fields.iter().cloned());
                }
                TASK_TYPE_MAP => {
                    if let (Some(source), Some(destination)) =
                        (task.source_fields.first(), task.destination_field.as_ref())
                    {
                        mapping.renamed.insert(source.clone(), destination.clone());
                    }
                }
                TASK_TYPE_MAP_ALL => {
                    mapping.excluded.extend(excluded_source_fields(task));
                }
                // Every other task type transforms a VALUE rather than deciding which
                // field is written where, so it is not part of the mapping.
                _ => {}
            }
        }
        mapping
    }

    /// `record` as this mapping writes it, field order kept: a mapping decides which field
    /// is written under which name, never the order they are written in.
    fn applied_to(&self, record: &Record, names: &mut FieldNames) -> Record {
        let mut written = Record::new();
        for (field, value) in record {
            let name: &str = field;
            if self.excluded.contains(name) {
                continue;
            }
            if self
                .projected
                .as_ref()
                .is_some_and(|projected| !projected.contains(name))
            {
                continue;
            }
            let written_as = match self.renamed.get(name) {
                Some(destination) => names.intern(destination),
                None => ::std::sync::Arc::clone(field),
            };
            written.insert(written_as, value.clone());
        }
        written
    }
}

/// The fields a `Map_all` task does NOT map, as its `EXCLUDE_SOURCE_FIELDS_LIST` property
/// states them.
///
/// The property carries a LIST inside one string, and a client writes that list either as
/// the bracketed form a console emits (`["a","b"]`, and `[]` for the empty list) or as the
/// bare names on their own (`a,b`) — so both are read here, by taking the brackets and the
/// quotes off each element and dropping the empties. One reading of the property for
/// everything that asks what a `Map_all` excludes: the mapping a run applies
/// ([`FieldMapping::of`]) and the expansion a stored definition gets
/// ([`expand_map_all_tasks`]) cannot disagree about which fields a task leaves out.
fn excluded_source_fields(task: &Task) -> Vec<String> {
    let Some(stated) = task
        .task_properties
        .as_ref()
        .and_then(|properties| properties.get(EXCLUDE_SOURCE_FIELDS_PROPERTY))
    else {
        return Vec::new();
    };
    stated
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|field| field.trim().trim_matches('"').trim())
        .filter(|field| !field.is_empty())
        .map(::std::string::ToString::to_string)
        .collect()
}

/// The most source objects ONE schema discovery reads, and the most bytes it reads in all.
///
/// CHOSEN, not documented: AppFlow publishes no bound on what it reads to learn a source's
/// schema. They are far tighter than the ceilings on a RUN ([`MAX_SOURCE_OBJECTS_PER_RUN`],
/// [`MAX_SOURCE_BYTES_PER_RUN`]) because a discovery happens on the request that DEFINES or
/// READS a flow rather than on one that transfers data, and only the field NAMES of the
/// source come out of it, which the first files under the prefix already carry. A source
/// holding more than this is read as far as the bound and the definition is stored either
/// way: a discovery is not a refusal path.
///
/// They bound every schema discovery this service makes, the one a read of a connector entity
/// makes included ([`super::connector_entities`]).
pub(super) const MAX_SCHEMA_SOURCE_OBJECTS: usize = 16;
pub(super) const MAX_SCHEMA_SOURCE_BYTES: usize = 1024 * 1024;

/// The fields the records at a flow's SOURCE location carry — the schema AppFlow discovers
/// for the source connector a definition names — in the order the source presents them,
/// each field once.
///
/// Discovered from the source ITSELF, which is the only place the field names exist: for an
/// Amazon S3 source that is the files under the configured `bucketPrefix` in this emulator's
/// own object store, read as the `s3InputFileType` the definition declares — the HEADER ROW
/// of a tabular file names its fields, and a document file names them on its records. Every
/// other connector is an application endpoint this emulator makes no outbound connection to,
/// so NO schema is discovered for one and nothing about such a flow is invented: the answer
/// is empty, exactly as it is for a source that holds nothing yet.
///
/// Only the NAMES come out of this: a `Map_all` expansion maps fields by name. The same
/// reading also settles the KIND of value each field holds, which is what a read that
/// DESCRIBES a connector entity reports ([`fields_of_objects`]).
///
/// Bounded by [`MAX_SCHEMA_SOURCE_OBJECTS`], [`MAX_SCHEMA_SOURCE_BYTES`] and
/// [`MAX_FIELDS_PER_RUN`], and the object store's guard is held only to copy the bodies out
/// — the parse happens after it is dropped, exactly as a run's does.
pub fn discovered_source_fields<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    source_flow_config: &crate::ops::types::SourceFlowConfig,
) -> Vec<String> {
    let Some(source) = &source_flow_config.source_connector_properties.s3 else {
        return Vec::new();
    };
    let Some(object_store) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)
    else {
        return Vec::new();
    };
    let bodies = {
        let store = object_store.lock();
        let Some(bucket) = store.bucket(&source.bucket_name) else {
            return Vec::new();
        };
        let prefix = source.bucket_prefix.clone().unwrap_or_default();
        let mut keyed: Vec<(&str, &::service_com_amazonaws_s3_amazons3::state::StoredBytes)> =
            bucket
                .objects()
                .filter(|(key, _)| key.starts_with(&prefix))
                .map(|(key, object)| (key, &object.body))
                .collect();
        // The files are taken in key order, so the schema a definition is expanded against
        // is the same one whichever order the objects were written in.
        keyed.sort_by(|left, right| left.0.cmp(right.0));
        let mut bodies: Vec<Vec<u8>> = Vec::new();
        let mut bytes = 0usize;
        for (_, body) in keyed.into_iter().take(MAX_SCHEMA_SOURCE_OBJECTS) {
            bytes += body.len();
            if bytes > MAX_SCHEMA_SOURCE_BYTES {
                break;
            }
            if let Some(whole) = body.read_whole() {
                bodies.push(whole);
            }
        }
        bodies
    };

    let file_type = input_file_type(source);
    let mut discovered = DiscoveredFields::new();
    let mut names = FieldNames::default();
    let mut budget = Budget::new();
    for body in &bodies {
        if source_fields_in(body, file_type, &mut discovered, &mut names, &mut budget).is_err() {
            // A file this emulator could not read as the declared type, or one past what a
            // discovery spends, names no further fields: what the files before it named is
            // the schema discovered.
            break;
        }
        if discovered.len() >= MAX_FIELDS_PER_RUN {
            break;
        }
    }
    discovered.into_keys().take(MAX_FIELDS_PER_RUN).collect()
}

/// The fields a reading of an object-store location discovered, in the order the files
/// present them: the name the records carry each field under, and the KIND of value it holds
/// (`None` where nothing the files hold establishes one — a field whose every value is null,
/// or a tabular file read for its header row alone).
pub type DiscoveredFields = ::indexmap::IndexMap<String, Option<&'static str>>;

/// The kinds of value a field discovered at an object-store location holds.
///
/// `FieldType` is a free-form string in the model (`smithy_query(query="shape",
/// shape="FieldType")`), so these are the kinds the records themselves carry: the cells of a
/// tabular file are text, and a document file's values carry the kind JSON wrote them as.
const FIELD_TYPE_STRING: &str = "string";
const FIELD_TYPE_BOOLEAN: &str = "boolean";
const FIELD_TYPE_INTEGER: &str = "integer";
const FIELD_TYPE_DOUBLE: &str = "double";
const FIELD_TYPE_STRUCT: &str = "struct";
const FIELD_TYPE_LIST: &str = "list";

/// The kind of value `value` is, or `None` for a null — which establishes no kind at all, so a
/// later record carrying a value for the same field settles it.
fn field_type_of(value: &::serde_json::Value) -> Option<&'static str> {
    match value {
        ::serde_json::Value::Null => None,
        ::serde_json::Value::Bool(_) => Some(FIELD_TYPE_BOOLEAN),
        ::serde_json::Value::Number(number) => Some(if number.is_f64() {
            FIELD_TYPE_DOUBLE
        } else {
            FIELD_TYPE_INTEGER
        }),
        ::serde_json::Value::String(_) => Some(FIELD_TYPE_STRING),
        ::serde_json::Value::Array(_) => Some(FIELD_TYPE_LIST),
        ::serde_json::Value::Object(_) => Some(FIELD_TYPE_STRUCT),
    }
}

/// The `s3InputFileType` an object at `key` is read as when nothing declares one: the type its
/// own name says it holds.
///
/// A location a flow reads declares the type in its `s3InputFormatConfig`
/// ([`input_file_type`]); an object addressed on its own carries no such declaration, so the
/// key's suffix is what names its type — and a file that is not of that type at all is still
/// read as the OTHER type the enumeration names ([`source_fields_in`]).
fn file_type_of_key(key: &str) -> &'static str {
    if key.to_ascii_lowercase().ends_with(".csv") {
        FILE_TYPE_CSV
    } else {
        DEFAULT_FILE_TYPE
    }
}

/// The fields the objects `objects` carry, in the order the files present them, each once.
///
/// Each entry pairs an object's KEY with its bytes: the key is what names the file type the
/// object is read as ([`file_type_of_key`]), since an object addressed on its own carries no
/// declaration of one. The same reading a schema discovery over a flow's source makes
/// ([`discovered_source_fields`]), so the fields a flow maps and the fields a read reports for
/// the same location come out of one reading of it.
///
/// Bounded by [`MAX_FIELDS_PER_RUN`] and by the per-read allowances of [`Budget`].
pub(super) fn fields_of_objects(objects: &[(String, Vec<u8>)]) -> DiscoveredFields {
    let mut discovered = DiscoveredFields::new();
    let mut names = FieldNames::default();
    let mut budget = Budget::new();
    for (key, body) in objects {
        let file_type = file_type_of_key(key);
        if source_fields_in(body, file_type, &mut discovered, &mut names, &mut budget).is_err() {
            break;
        }
        if discovered.len() >= MAX_FIELDS_PER_RUN {
            break;
        }
    }
    discovered.truncate(MAX_FIELDS_PER_RUN);
    discovered
}

/// Add the fields ONE source file names to `discovered`, in the order that file presents
/// them.
///
/// Read as the input file type the definition declares, and — for a file that is not of that
/// type at all — as the OTHER type `S3InputFileType` names
/// (`smithy_query(query="shape", shape="S3InputFileType")` declares exactly two), because a
/// file still names its fields whatever the definition said it would hold, and a schema
/// discovery that gave up on it would report a flow that maps nothing. A file neither reader
/// can read names no fields: that is the `Err`.
fn source_fields_in(
    body: &[u8],
    file_type: &str,
    discovered: &mut DiscoveredFields,
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<(), &'static str> {
    match fields_read_as(body, file_type, discovered, names, budget) {
        Ok(()) => Ok(()),
        Err(_) => fields_read_as(
            body,
            other_file_type(file_type),
            discovered,
            names,
            budget,
        ),
    }
}

/// The fields one source file names when it is read as `file_type`, each with the kind of
/// value it holds.
///
/// A tabular file names its fields in its HEADER ROW, so only that row is read for one —
/// which is what lets a schema be discovered from a file that holds no records yet, and what
/// makes its cells text wherever one carries a value. A document file names its fields on its
/// records, so its records are read, through the same parse a run reads them with, and each
/// field takes the kind of the FIRST value a record carries for it — a field nothing but nulls
/// stands under establishes no kind. Nothing is added for a file this reader cannot read.
fn fields_read_as(
    body: &[u8],
    file_type: &str,
    discovered: &mut DiscoveredFields,
    names: &mut FieldNames,
    budget: &mut Budget,
) -> Result<(), &'static str> {
    if file_type == FILE_TYPE_CSV {
        let mut reader = ::csv::Reader::from_reader(body);
        for field in reader.headers().map_err(|_| UNREADABLE_SOURCE)?.iter() {
            discovered
                .entry(field.to_string())
                .or_insert(Some(FIELD_TYPE_STRING));
        }
        return Ok(());
    }
    for record in parse_records(body, file_type, names, budget)? {
        for (field, value) in &record {
            let kind = discovered.entry(field.to_string()).or_insert(None);
            if kind.is_none() {
                *kind = field_type_of(value);
            }
        }
    }
    Ok(())
}

/// Expand a `Map_all` task against the schema discovered at the flow's source, which is the
/// mapping AppFlow reports for a definition that carries one.
///
/// A `Map_all` task says "map every source field" without naming one, so the definition a
/// client reads back states which fields the flow actually transfers and to which
/// destination field: beside the declared task, the stored definition carries one `Map` task
/// per discovered field — that field as its `sourceFields` and the same name as its
/// `destinationField`, since a whole-record map renames nothing — and one trailing `Filter`
/// task projecting those fields. A field the task's `EXCLUDE_SOURCE_FIELDS_LIST` names is
/// not transferred at all, so it is not in the expansion either.
///
/// Only what the definition does not already state is added: a field a declared `Map` task
/// already maps keeps that mapping rather than being mapped onto its own name twice, and a
/// definition that declares a projection of its own keeps it rather than having a second one
/// appended. The expansion is therefore the same whether a client sends the declaration or
/// sends a definition it read back, which is what lets `DescribeFlow` output be handed to
/// `UpdateFlow`.
///
/// Where NO schema can be discovered — a source whose records this emulator cannot read, or
/// a connector it reaches no endpoint of ([`discovered_source_fields`]) — nothing is added:
/// a flow reports the task it was given rather than a mapping of fields nobody found.
///
/// Shared by every operation that stores a definition (`CreateFlow`, `UpdateFlow`), so the
/// two cannot store two different shapes of one flow — and by the read that REPORTS one
/// (`DescribeFlow`), so a flow defined before its source carried anything still reports the
/// fields it moves. Adding only what is missing is what makes the two agree: applying it to a
/// definition that already carries its expansion changes nothing, so the read is a read.
pub fn expand_map_all_tasks<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    source_flow_config: &crate::ops::types::SourceFlowConfig,
    tasks: &mut Vec<Task>,
) {
    if !tasks
        .iter()
        .any(|task| task.task_type == TASK_TYPE_MAP_ALL)
    {
        return;
    }
    let excluded: BTreeSet<String> = tasks
        .iter()
        .filter(|task| task.task_type == TASK_TYPE_MAP_ALL)
        .flat_map(excluded_source_fields)
        .collect();
    let mapped: Vec<String> = discovered_source_fields(engine, source_flow_config)
        .into_iter()
        .filter(|field| !excluded.contains(field))
        .collect();
    if mapped.is_empty() {
        return;
    }
    let already_mapped: BTreeSet<&str> = tasks
        .iter()
        .filter(|task| task.task_type == TASK_TYPE_MAP)
        .filter_map(|task| task.source_fields.first().map(String::as_str))
        .collect();
    let already_projected = tasks
        .iter()
        .any(|task| task.task_type == TASK_TYPE_FILTER);
    let mut expanded: Vec<Task> = mapped
        .iter()
        .filter(|field| !already_mapped.contains(field.as_str()))
        .map(|field| Task {
            source_fields: vec![field.clone()],
            // A task AppFlow materialised carries the properties container every stored
            // task carries, with nothing inside it: the expansion configures nothing.
            task_properties: Some(::std::collections::HashMap::new()),
            connector_operator: None,
            destination_field: Some(field.clone()),
            task_type: TASK_TYPE_MAP.to_string(),
        })
        .collect();
    if !already_projected {
        expanded.push(Task {
            source_fields: mapped,
            task_properties: Some(::std::collections::HashMap::new()),
            connector_operator: None,
            // A projection names no destination field: it decides WHICH fields are
            // transferred, not what they are written as.
            destination_field: None,
            task_type: TASK_TYPE_FILTER.to_string(),
        });
    }
    tasks.append(&mut expanded);
}
