// SPDX-License-Identifier: CC0-1.0

//! The TRANSCRIPTS a bot recommendation is made from: the objects its source names, the
//! utterances those objects hold, and the intents and slot types found in them.
//!
//! `StartBotRecommendation` is handed "the object representing the Amazon S3 bucket
//! containing the transcript, as well as the associated metadata"
//! (`smithy_query(query="shape",shape="TranscriptSourceSetting")`), so the recommendation is
//! over bytes the CALLER staged: the objects under the bucket and the `objectPrefixes` its
//! `pathFormat` narrows the listing to ("specify this list if you only want Lex to read the
//! files under this set of sub-folders") are listed and read through this emulator's own
//! Amazon S3, over the in-process callback ([`::service_common::s3_object_read`], which opens
//! no socket and reaches nothing outside this process). An object a caller wrote with
//! `PutObject` is the object a recommendation reads.
//!
//! ## What a transcript object holds
//!
//! Two documents are read, both of them records of a conversation that was really held, and
//! one object may carry one record, a list of them, or one per line:
//!
//! * a CONTACT ANALYSIS of a contact centre conversation — the document with a `Transcript`
//!   list of turns, each naming the participant that spoke (`ParticipantId`) and what was
//!   said (`Content`), beside the `Participants` that say which of them is the CUSTOMER.
//!   What the customer said is the utterance a bot would have to recognise, so those are the
//!   turns a recommendation is made from, and the agent's are not;
//! * a CONVERSATION LOG record of a turn Amazon Lex itself served — the document this
//!   emulator's own Lex V2 runtime writes for each turn
//!   (`services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0`): the
//!   utterance under `inputTranscript`, the intent it was interpreted as under
//!   `sessionState.intent`, whether it matched no intent at all under `missedUtterance`, and
//!   when the turn was taken under `timestamp`.
//!
//! ## What is found in them
//!
//! An utterance the source states an intent for belongs to that intent, and an intent is
//! reported for each intent the source states, carrying the DISTINCT utterances it recorded
//! for it — so `sampleUtterancesCount` is read off the records and nothing else. A slot type
//! is found the same way, for each slot a recorded turn filled.
//!
//! An utterance the source states NO intent for — every turn of a contact analysis, and a
//! logged turn the bot missed — is what the recommendation itself has to find the intent of:
//! those utterances are GROUPED by the subject they share and one intent is reported per
//! group ([`super::discovered_intents`]), which is the work the automated designer exists to
//! do. A source whose conversations carry no subject raised more than once recommends nothing
//! and is still a source that was READ: the job finishes with the intents it found, however
//! few, and the `Failed` status is kept for a source that genuinely could not be processed —
//! one nothing holds, one the store will not serve, one whose objects are no conversation at
//! all, or one whose turns all fall outside the window its own filter names.
//!
//! Every read is BOUNDED, because the bytes are caller-written: at most
//! [`TRANSCRIPT_OBJECTS_READ`] objects are read, at most [`TRANSCRIPT_OBJECT_MAX_BYTES`] of
//! each, at most [`TRANSCRIPT_TURNS_READ`] turns are taken out of them, at most
//! [`SLOTS_PER_INTENT_QUOTA`] slots are read off one turn, at most
//! [`RECOMMENDED_INTENTS_PER_RECOMMENDATION`] intents and
//! [`RECOMMENDED_SLOT_TYPES_PER_RECOMMENDATION`] slot types are GROUPED at all, and at most
//! [`UTTERANCES_PER_RECOMMENDED_INTENT`] utterances are kept for each — so the WORK and the
//! MEMORY a source can ask for are bounded by a count as well as by the bytes, while the turns
//! are being grouped and not only once the groups are reported, and grouping the turns is
//! linear in them ([`Grouped`]). Parsing them is synchronous CPU work over caller bytes, so the
//! caller runs it on the blocking pool (see `crate::ops::start_bot_recommendation`).

use std::collections::{HashMap, HashSet};

use ::aws_smithy_types::date_time::Format;
use ::serde_json::Value;

use super::*;
use crate::ops::types::{DateRangeFilter, S3BucketTranscriptSource};

/// How many objects of one source a recommendation reads.
///
/// EMULATOR RESOURCE GUARD, not an AWS limit: every object read is buffered and parsed in
/// this process, so a recommendation is bounded rather than sized by however many objects a
/// bucket happens to hold. With [`TRANSCRIPT_OBJECT_MAX_BYTES`] it is what bounds the bytes
/// one recommendation reads at all (the two multiplied).
pub const TRANSCRIPT_OBJECTS_READ: usize = 100;

/// The most bytes of ONE transcript object a recommendation buffers. An object past it is
/// skipped rather than read, exactly as [`::service_common::s3_object_read::read_object`]
/// reports it.
pub const TRANSCRIPT_OBJECT_MAX_BYTES: usize = 256 * 1024;

/// How many intents one recommendation reports.
///
/// The intents a recommendation proposes are the intents of ONE bot locale, so what a locale
/// may hold ([`INTENTS_PER_LOCALE_QUOTA`]) is what bounds them: a source yielding more is
/// reported as the most-recorded that many.
pub const RECOMMENDED_INTENTS_PER_RECOMMENDATION: usize = INTENTS_PER_LOCALE_QUOTA;

/// How many slot types one recommendation reports, under the same contract as
/// [`RECOMMENDED_INTENTS_PER_RECOMMENDATION`]: the slot types a recommendation proposes are
/// the slot types of ONE bot locale, so what a locale may hold ([`SLOT_TYPES_PER_LOCALE_QUOTA`])
/// is what bounds them.
pub const RECOMMENDED_SLOT_TYPES_PER_RECOMMENDATION: usize = SLOT_TYPES_PER_LOCALE_QUOTA;

/// How many turns one recommendation reads out of the objects it was given.
///
/// EMULATOR RESOURCE GUARD beside [`TRANSCRIPT_OBJECTS_READ`], and the one that bounds the
/// WORK rather than the bytes: how many turns a given number of bytes holds is the caller's
/// choice (a record of a few dozen bytes is a turn), so the cost of grouping them is bounded
/// by a count here as well. Far beyond the turns a conversation of a contact centre holds.
pub const TRANSCRIPT_TURNS_READ: usize = 20_000;

/// How many distinct utterances one recommended intent or slot type keeps.
///
/// EMULATOR RESOURCE GUARD: the utterances kept are what the artifacts carry and what a
/// search over them serves, so what one intent holds is bounded as well as how many intents
/// there are. Far beyond the sample utterances an authored intent carries.
pub const UTTERANCES_PER_RECOMMENDED_INTENT: usize = 1_000;

/// The participant role whose turns a recommendation is made from: what the CUSTOMER said,
/// which is the half of a conversation a bot would have to recognise. The other roles of a
/// contact analysis (the agent, and the system) are what the bot would say.
const CUSTOMER_PARTICIPANT_ROLE: &str = "CUSTOMER";

/// Why no recommendation could be made from a source — the reasons a failed job reports in
/// `failureReasons`, "If botRecommendationStatus is Failed, Amazon Lex explains why".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptSourceRefused {
    /// The object store answered that it holds no such bucket, or the bucket holds no object
    /// under the prefixes the source named.
    Absent,
    /// The store answered that reading the source is not permitted.
    Denied,
    /// There are objects and none of them holds a conversation this can be read from.
    Unreadable,
    /// Objects were read and conversations found in them, and no turn of those conversations
    /// falls inside the window the source's own date range filter names.
    OutsideWindow,
    /// Nothing answered the listing at all, so nothing is known about the source.
    Unanswered,
}

impl TranscriptSourceRefused {
    /// The sentence a failed recommendation reports for this refusal.
    #[must_use]
    pub fn reason(self) -> String {
        match self {
            Self::Absent => {
                "No transcripts were found in the Amazon S3 location you provided.".to_string()
            }
            Self::Denied => {
                "Amazon Lex couldn't read the Amazon S3 location you provided. Check the \
                 permissions on the bucket and try your request again."
                    .to_string()
            }
            Self::Unreadable => {
                "The transcripts in the Amazon S3 location you provided aren't in the \
                 supported transcript format."
                    .to_string()
            }
            Self::OutsideWindow => {
                "No transcripts in the Amazon S3 location you provided fall inside the date \
                 range you specified."
                    .to_string()
            }
            Self::Unanswered => {
                "Amazon Lex couldn't read the transcripts in the Amazon S3 location you \
                 provided. Try your request again."
                    .to_string()
            }
        }
    }
}

/// One turn of a transcript: what was said, the intent the source recorded for it, and the
/// slots that turn filled.
#[derive(Debug, Clone)]
pub struct TranscriptTurn {
    pub utterance: String,
    /// The intent the transcript names for this turn, or `None` for an utterance it recorded
    /// none for — every turn of a contact analysis, and a logged turn the bot missed.
    pub intent_name: Option<String>,
    pub slot_names: Vec<String>,
}

/// What a source's transcripts hold: the intents found in them, the slot types their turns
/// filled, and every utterance read.
#[derive(Debug, Clone, Default)]
pub struct DiscoveredTranscripts {
    /// The intents found, each with the distinct utterances the transcripts recorded for it,
    /// most-recorded first.
    pub intents: Vec<(String, Vec<String>)>,
    /// The slot types those turns filled, each with the distinct utterances whose turn filled
    /// it, in the order they were first seen.
    pub slot_types: Vec<(String, Vec<String>)>,
    /// Every utterance read, with the intent it belongs to.
    pub transcripts: Vec<(Option<String>, String)>,
}

/// Read the transcripts the source names and answer what they hold, or why no recommendation
/// can be made from them.
///
/// Call it with NO state guard held — it awaits the object store, and the parsing of the
/// bytes it read runs on the blocking pool.
pub async fn read_transcripts(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    source: &S3BucketTranscriptSource,
) -> Result<DiscoveredTranscripts, TranscriptSourceRefused> {
    let keys = transcript_keys(ctx, region, source).await?;
    let mut documents: Vec<Vec<u8>> = Vec::new();
    for key in keys {
        let read = ::service_common::s3_object_read::read_object(
            ctx.callback(),
            region,
            &source.s3_bucket_name,
            &key,
            None,
            TRANSCRIPT_OBJECT_MAX_BYTES,
        )
        .await;
        // An object the store will not serve, or one larger than this reads, is not a
        // transcript this recommendation was given: it is skipped, and a source NONE of whose
        // objects could be read is refused below.
        if let ::service_common::s3_object_read::ObjectRead::Served(bytes) = read {
            documents.push(bytes);
        }
    }
    if documents.is_empty() {
        return Err(TranscriptSourceRefused::Unreadable);
    }

    let within = date_range(source);
    let read = ::tokio::task::spawn_blocking(move || discovered(turns(&documents, within)))
        .await
        .map_err(|_| TranscriptSourceRefused::Unanswered)?;
    if read.transcripts.is_empty() {
        // A source whose objects hold conversations none of whose turns the filter admits is
        // reported as the window it falls outside, not as a format this cannot read.
        return Err(if within.is_some() {
            TranscriptSourceRefused::OutsideWindow
        } else {
            TranscriptSourceRefused::Unreadable
        });
    }
    Ok(read)
}

/// The keys of the objects a source names, listed under each of its prefixes.
///
/// A source naming no `objectPrefixes` is every object of the bucket — "specify this object
/// if you only want Lex to read a subset of files in your Amazon S3 bucket" — and one naming
/// prefixes is the objects under them, listed once each. Bounded by
/// [`TRANSCRIPT_OBJECTS_READ`] across every prefix together.
async fn transcript_keys(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    source: &S3BucketTranscriptSource,
) -> Result<Vec<String>, TranscriptSourceRefused> {
    let prefixes: Vec<Option<String>> = source
        .path_format
        .as_ref()
        .and_then(|format| format.object_prefixes.as_ref())
        .map(|prefixes| {
            prefixes
                .iter()
                .map(|prefix| Some(prefix.trim_start_matches('/').to_string()))
                .collect()
        })
        .filter(|prefixes: &Vec<Option<String>>| !prefixes.is_empty())
        .unwrap_or_else(|| vec![None]);

    let mut keys: Vec<String> = Vec::new();
    for prefix in prefixes {
        let listed = ::service_common::ingestion_source::list_source_keys(
            ctx.callback(),
            region,
            &::service_common::ingestion_source::Source {
                bucket: source.s3_bucket_name.clone(),
                owner: None,
                key_prefix: prefix,
            },
        )
        .await;
        match listed {
            ::service_common::ingestion_source::SourceListing::Keys(listed) => {
                for key in listed {
                    if keys.len() >= TRANSCRIPT_OBJECTS_READ {
                        break;
                    }
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
            }
            ::service_common::ingestion_source::SourceListing::Refused(
                ::service_common::ingestion_source::SourceRefusal::NotFound,
            ) => return Err(TranscriptSourceRefused::Absent),
            ::service_common::ingestion_source::SourceListing::Refused(
                ::service_common::ingestion_source::SourceRefusal::AccessDenied,
            ) => return Err(TranscriptSourceRefused::Denied),
            ::service_common::ingestion_source::SourceListing::Unanswered => {
                return Err(TranscriptSourceRefused::Unanswered)
            }
        }
    }
    if keys.is_empty() {
        return Err(TranscriptSourceRefused::Absent);
    }
    Ok(keys)
}

/// The window the source's own filter narrows the transcripts to, as epoch seconds, or `None`
/// where it names none.
///
/// "The object that contains transcript filter details that are associated with a bot
/// recommendation": the one filter the model declares is a date range over the turns
/// (`smithy_query(query="shape",shape="LexTranscriptFilter")`), so a turn the source states
/// an instant for outside that window is not one this recommendation was given.
fn date_range(source: &S3BucketTranscriptSource) -> Option<(f64, f64)> {
    let range: &DateRangeFilter = source
        .transcript_filter
        .as_ref()?
        .lex_transcript_filter
        .as_ref()?
        .date_range_filter
        .as_ref()?;
    Some((
        range.start_date_time.as_secs_f64(),
        range.end_date_time.as_secs_f64(),
    ))
}

/// Every turn the documents hold, inside the window where one is given.
///
/// Synchronous CPU work over caller bytes, bounded by what was read
/// ([`TRANSCRIPT_OBJECTS_READ`] objects of [`TRANSCRIPT_OBJECT_MAX_BYTES`]) and by how many
/// turns one recommendation reads at all ([`TRANSCRIPT_TURNS_READ`]), so the cost of this walk
/// is bounded by a COUNT as well as by the bytes a caller staged.
#[must_use]
pub fn turns(documents: &[Vec<u8>], within: Option<(f64, f64)>) -> Vec<TranscriptTurn> {
    let mut turns: Vec<TranscriptTurn> = Vec::new();
    for document in documents {
        for record in records(document) {
            if turns.len() >= TRANSCRIPT_TURNS_READ {
                return turns;
            }
            let read = TRANSCRIPT_TURNS_READ - turns.len();
            turns.extend(turns_of(&record, within).into_iter().take(read));
        }
    }
    turns
}

/// The records one object carries: one document, a list of them, or one per line — the three
/// forms a file of conversation records is written in.
fn records(document: &[u8]) -> Vec<Value> {
    if let Ok(value) = ::serde_json::from_slice::<Value>(document) {
        return match value {
            Value::Array(records) => records,
            Value::Object(_) => vec![value],
            _ => Vec::new(),
        };
    }
    let Ok(text) = ::std::str::from_utf8(document) else {
        return Vec::new();
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| ::serde_json::from_str::<Value>(line).ok())
        .filter(Value::is_object)
        .collect()
}

/// The turns one record describes: the customer's turns of a contact analysis, or the one
/// turn a conversation log record is of.
fn turns_of(record: &Value, within: Option<(f64, f64)>) -> Vec<TranscriptTurn> {
    let analysed = analysed_turns(record);
    if !analysed.is_empty() {
        return analysed;
    }
    logged_turn(record, within).into_iter().collect()
}

/// The customer's turns of a contact analysis, or nothing when the record is not one.
///
/// Which participant is the customer is read off the record's own `Participants`, and a turn
/// naming a participant the record does not describe is read by its own id, which is the role
/// itself in an analysis that names no participants.
fn analysed_turns(record: &Value) -> Vec<TranscriptTurn> {
    let Some(transcript) = record.get("Transcript").and_then(Value::as_array) else {
        return Vec::new();
    };
    let customers: HashSet<String> = record
        .get("Participants")
        .and_then(Value::as_array)
        .map(|participants| {
            participants
                .iter()
                .filter(|participant| {
                    participant
                        .get("ParticipantRole")
                        .and_then(Value::as_str)
                        .is_some_and(|role| role.eq_ignore_ascii_case(CUSTOMER_PARTICIPANT_ROLE))
                })
                .filter_map(|participant| participant.get("ParticipantId"))
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    transcript
        .iter()
        .filter(|turn| {
            turn.get("ParticipantId")
                .and_then(Value::as_str)
                .is_some_and(|participant| {
                    customers.contains(participant)
                        || participant.eq_ignore_ascii_case(CUSTOMER_PARTICIPANT_ROLE)
                })
        })
        .filter_map(|turn| turn.get("Content").and_then(Value::as_str))
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .map(|content| TranscriptTurn {
            utterance: content.to_string(),
            // A contact analysis records what was said, never an intent it was taken as:
            // the intent such an utterance belongs to is what the recommendation finds.
            intent_name: None,
            slot_names: Vec::new(),
        })
        .collect()
}

/// The one turn a conversation log record is of, or `None` when it is no such record — one
/// carrying no utterance, or one taken outside the window the source's filter names.
fn logged_turn(record: &Value, within: Option<(f64, f64)>) -> Option<TranscriptTurn> {
    let utterance = record
        .get("inputTranscript")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|utterance| !utterance.is_empty())?;
    if let Some((from, to)) = within {
        let at = taken_at(record)?;
        if at < from || at > to {
            return None;
        }
    }
    let intent = interpreted_intent(record);
    // An utterance the log records as matching no intent of the bot names none here either:
    // "the intent used when it can't determine another intent to invoke" is what a log
    // records for one, and a missed utterance is the record's own statement of it.
    let missed = record
        .get("missedUtterance")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let intent_name = intent
        .and_then(|intent| intent.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !missed && *name != FALLBACK_INTENT_NAME && is_modelled_name(name))
        .map(str::to_string);
    // What a turn may have filled is the slots of ONE intent, so a record naming more names no
    // more slots than that ([`SLOTS_PER_INTENT_QUOTA`]): the names are a caller's own JSON, and
    // each one carries this turn's utterance into a group of its own, so the count is bounded
    // here where the names are read rather than once they have been grouped.
    let slot_names = intent
        .and_then(|intent| intent.get("slots"))
        .and_then(Value::as_object)
        .map(|slots| {
            slots
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, _)| name.trim().to_string())
                .filter(|name| !name.is_empty())
                .take(SLOTS_PER_INTENT_QUOTA)
                .collect()
        })
        .unwrap_or_default();
    Some(TranscriptTurn {
        utterance: utterance.to_string(),
        intent_name,
        slot_names,
    })
}

/// The intent a logged turn was interpreted as: the one its dialog state carries, or the
/// first of its interpretations, which is the one Amazon Lex ranked highest.
fn interpreted_intent(record: &Value) -> Option<&Value> {
    record
        .get("sessionState")
        .and_then(|state| state.get("intent"))
        .or_else(|| {
            record
                .get("interpretations")
                .and_then(Value::as_array)
                .and_then(|interpretations| interpretations.first())
                .and_then(|interpretation| interpretation.get("intent"))
        })
}

/// When the turn a log record describes was taken, as epoch seconds, or `None` when it states
/// no instant.
///
/// A log record states it as the ISO-8601 instant in UTC the conversation log writes, and a
/// document written by an AWS JSON client states a timestamp as epoch seconds, so both are
/// read.
fn taken_at(record: &Value) -> Option<f64> {
    let at = record.get("timestamp")?;
    if let Some(seconds) = at.as_f64() {
        return Some(seconds);
    }
    let text = at.as_str()?;
    ::aws_smithy_types::DateTime::from_str(text, Format::DateTime)
        .ok()
        .map(|parsed| parsed.as_secs_f64())
}

/// Is `name` a value the modelled `Name` shape admits — what an intent this service reports
/// has to carry (len 1..100, pattern `^([0-9a-zA-Z][_-]?){1,100}$`,
/// `smithy_query(query="shape",shape="Name")`)?
///
/// The names are read from, or built out of, a caller's own file, so one that shape would not
/// admit names no intent this listing can report.
pub(crate) fn is_modelled_name(name: &str) -> bool {
    if !(1..=100).contains(&name.chars().count()) {
        return false;
    }
    if name
        .chars()
        .next()
        .is_none_or(|first| !first.is_ascii_alphanumeric())
    {
        return false;
    }
    let mut previous_separator = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            previous_separator = false;
            continue;
        }
        if (character == '_' || character == '-') && !previous_separator {
            previous_separator = true;
            continue;
        }
        return false;
    }
    true
}

/// What the turns hold: the intents found in them with the distinct utterances recorded for
/// each, the slot types those turns filled, and every utterance read.
///
/// An utterance the source records an intent for belongs to that intent. The utterances it
/// records none for are grouped by the subject they share and one intent is reported per
/// group ([`super::discovered_intents`]), which is what makes a recommendation over a contact
/// centre's conversations — a source that labels nothing — the recommendation it is; an
/// utterance that joined no group is carried among the transcripts under no intent.
///
/// The intents are ordered by how many utterances were recorded for each, most-recorded
/// first, and by name where two were recorded alike, so one source always yields one order.
/// At most [`RECOMMENDED_INTENTS_PER_RECOMMENDATION`] of them are kept, each holding at most
/// [`UTTERANCES_PER_RECOMMENDED_INTENT`] utterances — and membership is answered by a SET
/// beside the ordered list, so grouping the turns costs one lookup per turn rather than a
/// scan of what is already held.
#[must_use]
pub fn discovered(turns: Vec<TranscriptTurn>) -> DiscoveredTranscripts {
    let mut utterances_of: Grouped = Grouped::new(RECOMMENDED_INTENTS_PER_RECOMMENDATION);
    let mut utterances_of_slot_type: Grouped =
        Grouped::new(RECOMMENDED_SLOT_TYPES_PER_RECOMMENDATION);
    let mut transcripts: Vec<(Option<String>, String)> = Vec::new();
    let mut unlabelled: Vec<String> = Vec::new();
    let mut unlabelled_held: HashSet<String> = HashSet::new();
    let mut recorded_names: HashSet<String> = HashSet::new();
    for turn in turns {
        for slot_name in turn.slot_names {
            utterances_of_slot_type.add(slot_name, &turn.utterance);
        }
        match turn.intent_name.clone() {
            Some(intent_name) => {
                recorded_names.insert(intent_name.clone());
                utterances_of.add(intent_name, &turn.utterance);
            }
            // The utterances nothing labelled are what the recommendation finds the intents
            // of, each of them once: the subject an utterance states is stated by its words,
            // not by how many turns repeated it.
            None => {
                if unlabelled_held.insert(turn.utterance.clone()) {
                    unlabelled.push(turn.utterance.clone());
                }
            }
        }
        transcripts.push((turn.intent_name, turn.utterance));
    }

    // The intents the source states none of are DISCOVERED from the utterances themselves, and
    // the transcripts of each one are carried under the intent it was found for, so a search
    // over the recommendation's transcripts answers for a discovered intent exactly as it does
    // for a recorded one.
    let discovered = super::discovered_intents(&unlabelled, &recorded_names);
    let mut intent_of: HashMap<&str, &str> = HashMap::new();
    for (intent_name, utterances) in &discovered {
        for utterance in utterances {
            intent_of.insert(utterance.as_str(), intent_name.as_str());
        }
    }
    for (intent_name, utterance) in &mut transcripts {
        if intent_name.is_none() {
            *intent_name = intent_of.get(utterance.as_str()).map(|found| (*found).to_string());
        }
    }
    for (intent_name, utterances) in discovered {
        for utterance in utterances {
            utterances_of.add(intent_name.clone(), &utterance);
        }
    }

    let mut intents = utterances_of.into_groups();
    intents.sort_by(|left, right| {
        right
            .1
            .len()
            .cmp(&left.1.len())
            .then_with(|| left.0.cmp(&right.0))
    });
    intents.truncate(RECOMMENDED_INTENTS_PER_RECOMMENDATION);
    let mut slot_types = utterances_of_slot_type.into_groups();
    slot_types.sort_by(|left, right| left.0.cmp(&right.0));
    slot_types.truncate(RECOMMENDED_SLOT_TYPES_PER_RECOMMENDATION);
    DiscoveredTranscripts {
        intents,
        slot_types,
        transcripts,
    }
}

/// The distinct utterances grouped under each name, in the order they were first seen, with a
/// CAP on how many groups there are.
///
/// The order is the list; whether an utterance is already held is answered by the set beside
/// it, so adding one costs a hash lookup rather than a scan of the list — which is what keeps
/// grouping the turns of a source LINEAR in the turns read. Each group is capped at
/// [`UTTERANCES_PER_RECOMMENDED_INTENT`], and the NUMBER of groups at the cap the grouping was
/// opened with, so the memory one source's turns can ask for is bounded while they are grouped
/// and not only once the groups are reported: a name past the cap is dropped rather than
/// opening a group that a later truncation would discard anyway.
#[derive(Debug)]
struct Grouped {
    groups: HashMap<String, (HashSet<String>, Vec<String>)>,
    /// How many groups this may hold — see the type's own documentation.
    cap: usize,
}

impl Grouped {
    /// Nothing grouped yet, and at most `cap` groups to come.
    fn new(cap: usize) -> Self {
        Self {
            groups: HashMap::new(),
            cap,
        }
    }

    /// Add `utterance` to the group `name`, unless that group already holds it or is full, or
    /// the grouping already holds every group it may.
    fn add(&mut self, name: String, utterance: &str) {
        if !self.groups.contains_key(&name) && self.groups.len() >= self.cap {
            return;
        }
        let (held, ordered) = self.groups.entry(name).or_default();
        if ordered.len() >= UTTERANCES_PER_RECOMMENDED_INTENT || held.contains(utterance) {
            return;
        }
        held.insert(utterance.to_string());
        ordered.push(utterance.to_string());
    }

    /// The groups, each with its ordered utterances.
    fn into_groups(self) -> Vec<(String, Vec<String>)> {
        self.groups
            .into_iter()
            .map(|(name, (_, ordered))| (name, ordered))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! What the records of a source yield, over the forms one object is written in; the read
    //! itself is driven end to end against the Amazon S3 this emulator mounts in
    //! `tests/all/bot_recommendations.rs`.

    use super::*;

    /// One conversation-log record, as the Lex V2 runtime of this emulator writes one.
    fn logged(utterance: &str, intent: &str, missed: bool, at: &str) -> String {
        ::serde_json::json!({
            "inputTranscript": utterance,
            "sessionState": { "intent": { "name": intent, "slots": {} } },
            "missedUtterance": missed,
            "timestamp": at,
        })
        .to_string()
    }

    /// One contact analysis of a conversation, as a contact centre writes one: the
    /// participants, and the turns each of them took.
    fn analysed(turns: &[(&str, &str)]) -> String {
        ::serde_json::json!({
            "Version": "1.1.0",
            "Participants": [
                { "ParticipantId": "AGENT", "ParticipantRole": "AGENT" },
                { "ParticipantId": "CUSTOMER", "ParticipantRole": "CUSTOMER" },
            ],
            "Transcript": turns
                .iter()
                .enumerate()
                .map(|(position, (participant, content))| {
                    ::serde_json::json!({
                        "Id": format!("T{position}"),
                        "ParticipantId": participant,
                        "Content": content,
                        "BeginOffsetMillis": position * 1000,
                    })
                })
                .collect::<Vec<::serde_json::Value>>(),
        })
        .to_string()
    }

    /// RULE: what one turn may have filled is the slots of ONE intent, so a record naming more
    /// slot names than that names no more slot types, and the grouping holds no more groups
    /// than it may report — the memory a caller's own JSON can ask for is bounded while the
    /// turns are grouped, not only once the groups are reported.
    #[test]
    fn a_record_naming_more_slots_than_an_intent_holds_names_no_more_slot_types() {
        let slots: ::serde_json::Map<String, ::serde_json::Value> = (0..SLOTS_PER_INTENT_QUOTA
            * 3)
            .map(|position| {
                (
                    format!("Slot{position}"),
                    ::serde_json::json!({ "value": { "interpretedValue": "x" } }),
                )
            })
            .collect();
        let document = ::serde_json::json!({
            "inputTranscript": "book a flight to Berlin",
            "sessionState": { "intent": { "name": "BookFlight", "slots": slots } },
            "missedUtterance": false,
            "timestamp": "2026-01-01T00:00:00Z",
        })
        .to_string()
        .into_bytes();

        let read = turns(::std::slice::from_ref(&document), None);
        let named = read.first().map(|turn| turn.slot_names.len());
        assert_eq!(
            named,
            Some(SLOTS_PER_INTENT_QUOTA),
            "expected at most the slots of one intent to be read off a turn, got {named:?}"
        );
        let found = discovered(read);
        assert_eq!(
            found.slot_types.len(),
            SLOTS_PER_INTENT_QUOTA,
            "expected one slot type per slot read, got {}",
            found.slot_types.len()
        );
    }

    /// RULE: the turns of a source are read from every form one object is written in — one
    /// record, a list of records, and one record per line — and from both documents a
    /// conversation is recorded as.
    #[test]
    fn every_form_of_a_transcript_object_is_read() {
        let one = logged("book a flight", "BookFlight", false, "2026-01-01T00:00:00Z");
        let call = analysed(&[
            ("AGENT", "Thank you for calling, how can I help?"),
            ("CUSTOMER", "I would like to book a flight"),
            ("CUSTOMER", "to Berlin please"),
        ]);
        let rows: &[(&str, Vec<u8>, usize)] = &[
            ("one log record", one.clone().into_bytes(), 1),
            (
                "a list of log records",
                format!("[{one},{one}]").into_bytes(),
                2,
            ),
            (
                "one log record per line",
                format!("{one}\n{one}\n{one}\n").into_bytes(),
                3,
            ),
            (
                "a contact analysis, whose customer turns alone are read",
                call.clone().into_bytes(),
                2,
            ),
            (
                "a list of contact analyses",
                format!("[{call},{call}]").into_bytes(),
                4,
            ),
            ("bytes that are no document", b"not json".to_vec(), 0),
        ];
        for (case, document, expected) in rows {
            let actual = turns(::std::slice::from_ref(document), None).len();
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} turn(s), got {actual}"
            );
        }
    }

    /// RULE: an utterance the source recorded an intent for belongs to that intent, and the
    /// intent carries the DISTINCT utterances recorded for it.
    #[test]
    fn the_intents_of_logged_turns_are_the_ones_the_log_recorded() {
        let document = [
            logged("book a flight", "BookFlight", false, "2026-01-01T00:00:00Z"),
            logged("book a flight", "BookFlight", false, "2026-01-01T00:01:00Z"),
            logged("i want a hotel", "BookFlight", false, "2026-01-01T00:02:00Z"),
            logged("cancel my trip", "CancelTrip", false, "2026-01-01T00:03:00Z"),
        ]
        .join("\n")
        .into_bytes();

        let found = discovered(turns(::std::slice::from_ref(&document), None));
        let reported: Vec<(String, usize)> = found
            .intents
            .iter()
            .map(|(name, utterances)| (name.clone(), utterances.len()))
            .collect();
        assert_eq!(
            reported,
            vec![
                ("BookFlight".to_string(), 2),
                ("CancelTrip".to_string(), 1)
            ],
            "expected the recorded intents with their distinct utterances, got {reported:?}"
        );
        assert_eq!(
            found.transcripts.len(),
            4,
            "every utterance read is carried, got {:?}",
            found.transcripts
        );
    }

    /// RULE: the utterances a source records NO intent for are grouped by the subject they
    /// share and reported as the intents of that source, each carrying the utterances it was
    /// found from — and the transcripts name the intent they were grouped under.
    #[test]
    fn the_utterances_no_intent_was_recorded_for_are_grouped_into_intents() {
        let document = analysed(&[
            ("AGENT", "Thank you for calling, how can I help?"),
            ("CUSTOMER", "I would like to order a pizza please"),
            ("CUSTOMER", "can I order a pizza for tonight"),
            ("CUSTOMER", "I would like to cancel my delivery"),
            ("CUSTOMER", "please cancel the delivery of my order"),
        ])
        .into_bytes();

        let found = discovered(turns(::std::slice::from_ref(&document), None));
        let reported: Vec<(String, usize)> = found
            .intents
            .iter()
            .map(|(name, utterances)| (name.clone(), utterances.len()))
            .collect();
        assert_eq!(
            reported.len(),
            2,
            "expected one intent per subject the customers raised, got {reported:?}"
        );
        assert!(
            reported.iter().all(|(_, utterances)| *utterances >= 2),
            "expected each discovered intent to carry the utterances it was found from, got \
             {reported:?}"
        );
        let unlabelled = found
            .transcripts
            .iter()
            .filter(|(intent_name, _)| intent_name.is_none())
            .count();
        assert_eq!(
            unlabelled, 0,
            "expected every grouped utterance to name the intent it was grouped under, got \
             {:?}",
            found.transcripts
        );
    }

    /// RULE: an utterance that states no subject of its own — one carrying no content word at
    /// all — is carried among the transcripts under no intent, and the agent's turns are not
    /// carried at all.
    #[test]
    fn an_utterance_that_states_no_subject_recommends_none() {
        let document = analysed(&[
            ("AGENT", "Thank you for calling, how can I help?"),
            ("CUSTOMER", "yes"),
            ("CUSTOMER", "no thanks"),
        ])
        .into_bytes();

        let found = discovered(turns(::std::slice::from_ref(&document), None));
        assert!(
            found.intents.is_empty() && found.slot_types.is_empty(),
            "a source stating no subject recommends nothing, got {:?}",
            found.intents
        );
        let carried: Vec<(Option<String>, String)> = found.transcripts.clone();
        assert_eq!(
            carried,
            vec![
                (None, "yes".to_string()),
                (None, "no thanks".to_string()),
            ],
            "every customer utterance is carried under no intent, the agent's are not: got \
             {carried:?}"
        );
    }

    /// RULE: a turn the source states an instant for outside the window its own date range
    /// filter names is not one the recommendation was given.
    #[test]
    fn a_turn_outside_the_filtered_window_is_not_read() {
        let document = [
            logged("book a flight", "BookFlight", false, "2026-01-01T00:00:00Z"),
            logged("cancel my trip", "CancelTrip", false, "2026-03-01T00:00:00Z"),
        ]
        .join("\n")
        .into_bytes();
        let at = |instant: &str| {
            ::aws_smithy_types::DateTime::from_str(instant, Format::DateTime)
                .expect("the window is stated at parsable instants")
                .as_secs_f64()
        };

        let found = discovered(turns(
            ::std::slice::from_ref(&document),
            Some((at("2026-01-01T00:00:00Z"), at("2026-02-01T00:00:00Z"))),
        ));
        let names: Vec<String> = found.intents.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(
            names,
            vec!["BookFlight".to_string()],
            "expected only the turn inside the window, got {names:?}"
        );
    }

    /// RULE: an intent name the modelled `Name` shape would not admit names no intent this
    /// service can report.
    #[test]
    fn a_name_the_model_does_not_admit_names_no_intent() {
        let rows: &[(&str, &str, bool)] = &[
            ("a plain name", "BookFlight", true),
            ("a name with one separator", "Book_Flight", true),
            ("a name with a digit", "Book2Flight", true),
            ("two separators in a row", "Book__Flight", false),
            ("a leading separator", "_BookFlight", false),
            ("a space", "Book Flight", false),
            ("nothing at all", "", false),
            ("a word of another script", "予約", false),
        ];
        for (case, name, expected) in rows {
            let actual = is_modelled_name(name);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} for {name:?}, got {actual}"
            );
        }
    }
}
