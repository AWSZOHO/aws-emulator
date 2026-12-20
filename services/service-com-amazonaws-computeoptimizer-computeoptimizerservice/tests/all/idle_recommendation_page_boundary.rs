// SPDX-License-Identifier: CC0-1.0

//! Paging `GetIdleRecommendations` ACROSS a change to the live inventory its selection is swept
//! from, and across a change to the savings figure its `orderBy` places that selection by.
//!
//! RULE: a reader whose selection is re-derived from live state on every call, and re-ordered on
//! every call by the figure the request asks for, resumes a walk at the first entry of that
//! selection whose PLACE — the channel it is reported in, the figure it is ordered by and the ARN
//! of the resource it is about — is at or after the place its `nextToken` names, so every token it
//! minted stays resumable: nothing the walk already reported is reported again, nothing still
//! ahead of it is stepped over, and a walk whose place has been run past ends with an empty last
//! page rather than a refusal.
//!
//! A POSITION cannot carry that: the entry a token names is one the walk has not reported yet, and
//! the resource it is about can leave the account's inventory, be resized, or have its savings
//! figure moved between two pages — after which the entry at that position is a different
//! resource, so the walk either steps over a resource it never reported or reports one twice.
//!
//! Every change made between two pages is made in the store that OWNS the resource — Amazon EC2's
//! own volume record — exactly as a client changing its inventory would, and the recommendations
//! are read back only over the wire.
//!
//! The rows span what the rule generalises over: WHAT happened to the boundary resource between
//! the two pages (nothing, it was attached to an instance, its record left Amazon EC2's store, it
//! was resized so the figure the ordering places it by changed, and a departure with an arrival at
//! once), crossed with the page sizes that put the boundary at a different resource and with the
//! selections a request can take the walk over (every idle resource of the account, the ones one
//! finding selects, the same ones ordered by their savings figure, and the ones a `resourceArns`
//! list names — which reports a resource it no longer holds a recommendation for in the answer's
//! other channel).
//!
//! Nothing here waits for a span: the analysis an enrollment starts is made due by moving the
//! stored enrollment record back, so every condition holds however fast or loaded the host is.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_engine, error_code, make_analysis_due, opt_in, register_volume,
};

/// The sentence this service answers a `nextToken` it cannot resume with
/// (`crate::state::INVALID_NEXT_TOKEN_MESSAGE`), spelled out here rather than imported from the
/// implementation so a wrong wording cannot make this suite pass.
const INVALID_NEXT_TOKEN_MESSAGE: &str = "The value supplied for parameter nextToken is not valid.";

/// The region the harness signs for, and so the regional endpoint every call below addresses.
const REGION: &str = "us-east-1";

/// The volume type every volume of this suite is: a gp2 volume is priced per provisioned GiB, so
/// its size is what it costs its account — and what dropping it saves, which is the figure an
/// `orderBy` dimension places its recommendation by.
const VOLUME_TYPE: &str = "gp2";

/// The Amazon EBS volumes this suite walks, by volume id and provisioned size in GiB, in the
/// volume-id order the analysis places them in. Each is attached to nothing, which is what the
/// idle analysis of this service finds `Unattached`, and each has a size of its own, so no two of
/// them carry the same savings figure.
const WALKED: &[(&str, i32)] = &[
    ("vol-0d00000000000d001", 10),
    ("vol-0d00000000000d003", 20),
    ("vol-0d00000000000d005", 30),
    ("vol-0d00000000000d007", 40),
    ("vol-0d00000000000d009", 50),
    ("vol-0d00000000000d011", 60),
];

/// The volume that JOINS the account's inventory mid-walk: its id sorts between the first volume
/// of [`WALKED`] and the second, and it is the cheapest of them all, so it joins the selection
/// behind the page boundary of some of the walks below and ahead of it in the others.
const JOINER: (&str, i32) = ("vol-0d00000000000d002", 5);

/// How many GiB a volume grows by where a row RESIZES it: enough that its savings figure equals no
/// other volume's, so an ordering by that figure places it somewhere new.
const RESIZE_BY: i32 = 25;

/// The device a volume is presented as where a row attaches it to an instance.
const ATTACHED_DEVICE: &str = "/dev/sdf";

/// What happens to one resource of the walk between two of its pages.
type Departure = fn(&Arc<engine::InMemoryEngine>, &str);

/// The control: Amazon EC2 holds the volume exactly as it did.
fn nothing_happens(_engine: &Arc<engine::InMemoryEngine>, _volume_id: &str) {}

/// The volume is ATTACHED to an instance: Amazon EBS publishes a volume's utilization while it is
/// attached, so a volume something holds is no idle resource of this analysis.
fn is_attached(engine: &Arc<engine::InMemoryEngine>, volume_id: &str) {
    register_volume(
        engine,
        volume_id,
        VOLUME_TYPE,
        size_of(volume_id),
        Some(ATTACHED_DEVICE),
        &[],
    );
}

/// Amazon EC2 no longer holds the volume AT ALL, the state its record reaches once a deleted
/// volume is dropped.
fn leaves_the_inventory(engine: &Arc<engine::InMemoryEngine>, volume_id: &str) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let mut store = state.lock();
    assert!(
        store.volumes.remove(volume_id).is_some(),
        "Amazon EC2 must hold {volume_id} for its record to leave"
    );
}

/// The volume is RESIZED: what a gp2 volume costs its account is what its provisioned size costs,
/// so the savings figure the ordering places its recommendation by moves with it.
fn is_resized(engine: &Arc<engine::InMemoryEngine>, volume_id: &str) {
    register_volume(
        engine,
        volume_id,
        VOLUME_TYPE,
        size_of(volume_id) + RESIZE_BY,
        None,
        &[],
    );
}

/// WHICH resource of the walk a change is made to.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// The resource the page token NAMED: the first one the walk has not reported.
    Boundary,
    /// A resource the first page ALREADY REPORTED: the one the walk started at. A change to it
    /// moves every later resource's position in the selected sequence while changing nothing
    /// about what the walk still has to report.
    Reported,
}

/// One row of the table: which resource of the walk changed between the two pages, what happened
/// to it, and whether a volume joined the account's inventory at the same time.
struct Change {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The resource the change is made to.
    target: Target,
    /// What happened to it.
    departure: Departure,
    /// Whether [`JOINER`] joined the account's inventory as well.
    joins: bool,
}

/// The changes the swept inventory, and the figures read off it, can undergo mid-walk.
fn changes() -> Vec<Change> {
    vec![
        Change {
            case: "nothing happens to the boundary volume",
            target: Target::Boundary,
            departure: nothing_happens,
            joins: false,
        },
        Change {
            case: "the boundary volume is attached to an instance",
            target: Target::Boundary,
            departure: is_attached,
            joins: false,
        },
        Change {
            case: "the boundary volume's record leaves Amazon EC2's store",
            target: Target::Boundary,
            departure: leaves_the_inventory,
            joins: false,
        },
        Change {
            case: "the boundary volume is resized, so its savings figure changes",
            target: Target::Boundary,
            departure: is_resized,
            joins: false,
        },
        Change {
            case: "the boundary volume leaves while another volume joins",
            target: Target::Boundary,
            departure: leaves_the_inventory,
            joins: true,
        },
        Change {
            case: "a volume the first page reported leaves Amazon EC2's store",
            target: Target::Reported,
            departure: leaves_the_inventory,
            joins: false,
        },
        Change {
            case: "a volume the first page reported is attached to an instance",
            target: Target::Reported,
            departure: is_attached,
            joins: false,
        },
        Change {
            case: "a volume the first page reported is resized",
            target: Target::Reported,
            departure: is_resized,
            joins: false,
        },
        Change {
            case: "a volume joins while nothing leaves",
            target: Target::Boundary,
            departure: nothing_happens,
            joins: true,
        },
    ]
}

/// One selection a walk below is taken over.
struct Selection {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The request members other than `maxResults` and `nextToken`.
    request: Value,
    /// Whether the request asks the recommendations to be ordered on their savings figure, and in
    /// which direction (`true` for `Desc`) — `None` where it asks for no ordering at all, which
    /// leaves them placed by their ARN alone.
    ordering: Option<bool>,
}

/// The selections the walks below are taken over: every idle resource of the account, the ones one
/// finding selects (every volume of this suite, and nothing else the analysis holds), the same ones
/// ordered by the savings figure, and the ones a `resourceArns` list names — the volumes this suite
/// registers plus the one that joins later, which the account does not own when the token is minted
/// and so is reported as a resource with no recommendation then.
fn selections() -> Vec<Selection> {
    let unattached = json!({"filters": [{"name": "Finding", "values": ["Unattached"]}]});
    let named: Vec<String> = WALKED
        .iter()
        .chain(std::iter::once(&JOINER))
        .map(|(volume_id, _)| volume_arn(volume_id))
        .collect();
    vec![
        Selection {
            case: "every idle resource of the account",
            request: json!({}),
            ordering: None,
        },
        Selection {
            case: "the resources one finding selects",
            request: unattached.clone(),
            ordering: None,
        },
        Selection {
            case: "those resources ordered by their savings figure, descending",
            request: json!({
                "filters": [{"name": "Finding", "values": ["Unattached"]}],
                "orderBy": {"dimension": "SavingsValue", "order": "Desc"},
            }),
            ordering: Some(true),
        },
        Selection {
            case: "the resources resourceArns names",
            request: json!({"resourceArns": named}),
            ordering: None,
        },
    ]
}

/// One place in the sequence a walk reports, as the answer states it: which channel reports the
/// entry, the savings figure the request asked it to be placed by, and the ARN of the resource it
/// is about.
///
/// The key the implementation pages by, stated here from the WIRE alone, so a reader that ordered
/// or resumed its walk by anything else fails this suite.
#[derive(Clone, Debug)]
struct Entry {
    /// `0` for a recommendation, `1` for a named resource this endpoint has no recommendation for:
    /// the answer reports the recommendations first and those resources after them.
    channel: u8,
    /// The savings figure the walk is ordered by, where the request asked for an ordering —
    /// negated for a descending order, so a place is always read in ascending order.
    place_by: Option<f64>,
    /// The ARN of the resource the entry is about.
    arn: String,
}

/// Whether `entry` sits AT OR AFTER `boundary` in the sequence a walk reports: everything at or
/// after the place a token names is still ahead of the walk, and everything before it was reported
/// on an earlier page.
fn at_or_after(entry: &Entry, boundary: &Entry) -> bool {
    match entry.channel.cmp(&boundary.channel) {
        Ordering::Less => false,
        Ordering::Greater => true,
        Ordering::Equal => match (entry.place_by, boundary.place_by) {
            (Some(entry_figure), Some(boundary_figure))
                if entry_figure.total_cmp(&boundary_figure) != Ordering::Equal =>
            {
                entry_figure > boundary_figure
            }
            _ => entry.arn >= boundary.arn,
        },
    }
}

/// One answer as the sequence of places it reports, in the order it reports them.
fn sequence(case: &str, body: &Value, ordering: Option<bool>) -> Vec<Entry> {
    let recommendations = body["idleRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: idleRecommendations must be a list, got {body}"));
    let errors = body["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: errors must be a list, got {body}"));
    let reported = recommendations.iter().map(|recommendation| Entry {
        channel: 0,
        place_by: ordering.map(|descending| {
            let figure = recommendation["savingsOpportunity"]["estimatedMonthlySavings"]["value"]
                .as_f64()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: every recommendation states its estimated monthly \
                         savings, got {recommendation}"
                    )
                });
            if descending {
                -figure
            } else {
                figure
            }
        }),
        arn: text(case, recommendation, "resourceArn"),
    });
    let without = errors.iter().map(|error| Entry {
        channel: 1,
        place_by: None,
        arn: text(case, error, "identifier"),
    });
    reported.chain(without).collect()
}

/// The string `member` of one reported entry.
fn text(case: &str, entry: &Value, member: &str) -> String {
    entry[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: every entry carries {member:?}, got {entry}"))
        .to_string()
}

/// The places of a sequence as the pair that identifies each of them: the channel it was reported
/// in and the ARN of its resource. One resource can be reported in BOTH channels over one walk —
/// it had a recommendation when the first page was read and has none now — which is one entry of
/// each channel and not the same entry twice.
fn places(entries: &[Entry]) -> Vec<(u8, String)> {
    entries
        .iter()
        .map(|entry| (entry.channel, entry.arn.clone()))
        .collect()
}

/// The ARNs of a sequence, for an assertion message.
fn arns(entries: &[Entry]) -> Vec<String> {
    entries.iter().map(|entry| entry.arn.clone()).collect()
}

/// Read one page, asserting the call was served, and answer the whole response body.
async fn read(
    router: &MultiServiceRouter,
    case: &str,
    selection: &Selection,
    max_results: Option<usize>,
    token: Option<&str>,
) -> Value {
    let mut request = selection.request.clone();
    if let Some(size) = max_results {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    let (status, body) = call(router, "GetIdleRecommendations", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The places one read reports, in the order it reports them.
async fn read_sequence(
    router: &MultiServiceRouter,
    case: &str,
    selection: &Selection,
    max_results: Option<usize>,
    token: Option<&str>,
) -> Vec<Entry> {
    let body = read(router, case, selection, max_results, token).await;
    sequence(case, &body, selection.ordering)
}

/// The `nextToken` a page handed out.
fn token_of(case: &str, body: &Value) -> String {
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a page of a longer sequence must hand out a nextToken, got {body}"
            )
        })
        .to_string()
}

/// The ARN the endpoint in [`REGION`] reports `volume_id` under.
fn volume_arn(volume_id: &str) -> String {
    format!(
        "arn:aws:ec2:{REGION}:{}:volume/{volume_id}",
        ::engine::emulator_account_id()
    )
}

/// The volume id the ARN of a volume names.
fn volume_id_of(case: &str, arn: &str) -> String {
    arn.rsplit('/')
        .next()
        .filter(|volume_id| volume_id.starts_with("vol-"))
        .unwrap_or_else(|| panic!("case {case:?}: {arn} must name a volume of this suite"))
        .to_string()
}

/// How many GiB `volume_id` is provisioned with in this suite's fixture.
fn size_of(volume_id: &str) -> i32 {
    WALKED
        .iter()
        .chain(std::iter::once(&JOINER))
        .find(|(id, _)| *id == volume_id)
        .map(|(_, size)| *size)
        .unwrap_or_else(|| panic!("{volume_id} is no volume of this suite"))
}

/// Put one unattached volume of the fixture into Amazon EC2's own volume store.
fn register_idle_volume(engine: &Arc<engine::InMemoryEngine>, volume_id: &str) {
    register_volume(engine, volume_id, VOLUME_TYPE, size_of(volume_id), None, &[]);
}

/// An emulator whose account is enrolled, whose analysis is due, and whose Amazon EC2 inventory
/// holds [`WALKED`] with nothing attached to any of them.
async fn walked_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    for (volume_id, _) in WALKED {
        register_idle_volume(&engine, volume_id);
    }
    opt_in(&router).await;
    // The instant the analysis an enrollment started comes due is derived from the stored
    // enrollment record, so the fixture moves that record back instead of waiting for the clock.
    make_analysis_due(&engine);
    (router, engine)
}

/// A TOKEN THIS READER MINTED ALWAYS RESUMES ITS WALK: the page a `nextToken` resumes reports every
/// entry the selection holds at or after the place that token named, in order and each one once —
/// whatever became of the resource that place named, and whatever else joined or left the account's
/// inventory, between the two pages.
#[tokio::test]
async fn a_resumed_walk_reports_the_entries_from_the_place_its_token_named() {
    for selection in selections() {
        for page_size in [3_usize, 4] {
            for change in changes() {
                let case = format!(
                    "{} / maxResults={page_size} / {}",
                    selection.case, change.case
                );
                let (router, engine) = walked_emulator().await;

                let everything = read_sequence(&router, &case, &selection, None, None).await;
                assert!(
                    everything.len() > page_size + 1,
                    "case {case:?}: this selection must reach past the boundary for a resume to \
                     be observable, got {:?}",
                    arns(&everything)
                );
                let body = read(&router, &case, &selection, Some(page_size), None).await;
                let first = places(&sequence(&case, &body, selection.ordering));
                assert_eq!(
                    first,
                    places(&everything[..page_size]),
                    "case {case:?}: the first page must hold the first {page_size} entries of the \
                     selection, got {first:?}"
                );
                let token = token_of(&case, &body);
                // The place the token named: the first entry this walk has NOT reported.
                let boundary = everything[page_size].clone();
                // The resource the change below is made to: the one that place names, or one the
                // first page already reported.
                let changed = match change.target {
                    Target::Boundary => boundary.arn.clone(),
                    Target::Reported => everything[page_size - 1].arn.clone(),
                };

                (change.departure)(&engine, &volume_id_of(&case, &changed));
                if change.joins {
                    register_idle_volume(&engine, JOINER.0);
                }

                // The selection as it stands AFTER the change, read unpaged: what the resumed walk
                // must report is every entry of it at or after the place the token named.
                let after = read_sequence(&router, &case, &selection, None, None).await;
                let expected: Vec<(u8, String)> = places(
                    &after
                        .iter()
                        .filter(|entry| at_or_after(entry, &boundary))
                        .cloned()
                        .collect::<Vec<Entry>>(),
                );

                let mut rest: Vec<(u8, String)> = Vec::new();
                let mut next_token = Some(token);
                let mut pages = 1_usize;
                while let Some(resume_at) = next_token.clone() {
                    let body = read(
                        &router,
                        &case,
                        &selection,
                        Some(page_size),
                        Some(&resume_at),
                    )
                    .await;
                    rest.extend(places(&sequence(&case, &body, selection.ordering)));
                    next_token = body["nextToken"].as_str().map(ToString::to_string);
                    pages += 1;
                    assert!(
                        pages <= after.len() + 2,
                        "case {case:?}: the walk must terminate, reached {rest:?} in {pages} pages"
                    );
                }

                assert_eq!(
                    rest, expected,
                    "case {case:?}: the resumed walk must report every entry from {:?} on, \
                     expected {expected:?}, got {rest:?}",
                    boundary.arn
                );
                let walked: Vec<(u8, String)> = first.into_iter().chain(rest).collect();
                let unique: BTreeSet<&(u8, String)> = walked.iter().collect();
                assert_eq!(
                    unique.len(),
                    walked.len(),
                    "case {case:?}: no resource may be reported twice in one walk, got {walked:?}"
                );
            }
        }
    }
}

/// A WALK THE SELECTION HAS RUN PAST ENDS WITH AN EMPTY LAST PAGE: once the boundary resource and
/// every resource behind it have left the selection, what follows that place is nothing, which is
/// reported as the empty final page and no token — not as a refusal of a token this service itself
/// handed out, which would leave a client unable to finish a walk this reader started.
///
/// The rows differ in HOW the resources left, because what the rule turns on is the selection no
/// longer holding them.
#[tokio::test]
async fn a_walk_whose_remainder_emptied_ends_with_an_empty_last_page() {
    let departures: [(&str, Departure); 2] = [
        ("they are attached to an instance", is_attached),
        (
            "their records leave Amazon EC2's store",
            leaves_the_inventory,
        ),
    ];

    for (case, depart) in departures {
        let (router, engine) = walked_emulator().await;
        // Only the volumes of this suite, so the whole remainder of the walk can leave.
        let selection = Selection {
            case,
            request: json!({"filters": [{"name": "Finding", "values": ["Unattached"]}]}),
            ordering: None,
        };
        let everything = read_sequence(&router, case, &selection, None, None).await;
        assert_eq!(
            arns(&everything),
            WALKED
                .iter()
                .map(|(volume_id, _)| volume_arn(volume_id))
                .collect::<Vec<String>>(),
            "case {case:?}: the finding must select exactly this suite's volumes"
        );

        let body = read(&router, case, &selection, Some(1), None).await;
        let token = token_of(case, &body);
        assert_eq!(
            arns(&sequence(case, &body, selection.ordering)),
            arns(&everything[..1]),
            "case {case:?}: the first page must hold the first volume, got {body}"
        );

        // Everything the walk had not reported leaves the selection.
        for (volume_id, _) in &WALKED[1..] {
            depart(&engine, volume_id);
        }

        let resumed = read(&router, case, &selection, Some(1), Some(&token)).await;
        assert_eq!(
            arns(&sequence(case, &resumed, selection.ordering)),
            Vec::<String>::new(),
            "case {case:?}: nothing follows that place, so the last page is empty, got {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {case:?}: the last page of a walk carries no token, got {resumed}"
        );
    }
}

/// A `nextToken` whose PLACE is respelled names no page either: a token is opaque, so the only
/// value that names a place of a walk is the byte string that walk handed out, and a payload that
/// merely decodes to the same place — a channel or a savings rank written with a leading zero or a
/// leading `+` — was never minted by any walk of this reader.
///
/// The control is the token AS MINTED, which still resumes the walk it stopped.
#[tokio::test]
async fn a_token_whose_place_is_respelled_is_refused() {
    let (router, _engine) = walked_emulator().await;
    // An ordered selection, so the place the token names carries a savings rank as well as a
    // channel and an ARN.
    let selection = Selection {
        case: "the volumes ordered by their savings figure",
        request: json!({
            "filters": [{"name": "Finding", "values": ["Unattached"]}],
            "orderBy": {"dimension": "SavingsValue", "order": "Desc"},
        }),
        ordering: Some(true),
    };
    let everything = read_sequence(&router, selection.case, &selection, None, None).await;
    let body = read(&router, selection.case, &selection, Some(1), None).await;
    let token = token_of(selection.case, &body);

    let decoded: Value = ::serde_json::from_slice(
        &::hex::decode(&token).expect("a token of this service is hex"),
    )
    .expect("a token of this service encodes a JSON document");
    let fingerprint = decoded["selection"]
        .as_str()
        .expect("a token names the selection it was minted for")
        .to_string();
    let place = decoded["startAt"]
        .as_str()
        .expect("a token names the place its next page starts at")
        .to_string();
    let mut fields = place.splitn(3, ':');
    let channel = fields.next().expect("a place names its channel").to_string();
    let rank = fields.next().expect("a place names its rank").to_string();
    let arn = fields.next().expect("a place names its resource").to_string();
    let figure: i64 = rank.parse().expect("an ordered walk ranks its places");

    let mut respellings = vec![(
        "its channel written with a leading zero",
        format!("0{channel}:{rank}:{arn}"),
    )];
    for spelling in if figure < 0 {
        [
            format!("-0{}", figure.unsigned_abs()),
            format!("-000{}", figure.unsigned_abs()),
        ]
    } else {
        [format!("0{figure}"), format!("+{figure}")]
    } {
        respellings.push((
            "its savings rank respelled",
            format!("{channel}:{spelling}:{arn}"),
        ));
    }

    for (case, respelled) in respellings {
        assert_ne!(
            respelled, place,
            "case {case:?}: a respelling must differ from the place as minted"
        );
        let token = ::hex::encode(
            ::serde_json::json!({"selection": fingerprint, "startAt": respelled}).to_string(),
        );
        let mut request = selection.request.clone();
        request["maxResults"] = json!(1);
        request["nextToken"] = json!(token);
        let (status, answered) = call(&router, "GetIdleRecommendations", request.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {request} to be refused with 400, got {status}: {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the one sentence this service refuses such a value with, got \
             {answered}"
        );
    }

    let resumed = read(
        &router,
        selection.case,
        &selection,
        Some(1),
        Some(&token),
    )
    .await;
    assert_eq!(
        arns(&sequence(selection.case, &resumed, selection.ordering)),
        arns(&everything[1..2]),
        "the token as minted must resume at the entry its page stopped before, got {resumed}"
    );
}

/// A `nextToken` NO WALK of this reader handed out is still refused, with this service's one
/// sentence for such a value: a token carries the fingerprint of the selection it was minted for,
/// and neither a resource's ARN nor a position in the sequence is a token of this walk.
#[tokio::test]
async fn a_token_no_walk_minted_is_refused() {
    let (router, _engine) = walked_emulator().await;

    for (case, token) in [
        ("a value that is not hex", "not-a-token".to_string()),
        ("hex of text no walk encoded", ::hex::encode("not-a-token")),
        (
            "the boundary volume's ARN, carried as the token itself",
            volume_arn(WALKED[1].0),
        ),
        (
            "a position in the sequence, hex-encoded",
            ::hex::encode("2:not-a-fingerprint"),
        ),
    ] {
        let (status, body) = call(
            &router,
            "GetIdleRecommendations",
            json!({"maxResults": 1, "nextToken": token}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the value to be refused with 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected InvalidParameterValueException, got {body}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the one sentence this service refuses such a value with, got \
             {body}"
        );
        assert!(
            body["idleRecommendations"].is_null(),
            "case {case:?}: a refused read reports no page at all, got {body}"
        );
    }
}
