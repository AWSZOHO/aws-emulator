// SPDX-License-Identifier: CC0-1.0

//! The SCALE `DetectToxicContent` reports its confidences on.
//!
//! `ToxicContent$Score` is "model confidence in the detected content type" and
//! `ToxicLabels$Toxicity` the "overall toxicity score for the string", both over
//! "zero to one, where one is the highest confidence". So each is a confidence ABOUT
//! THE SEGMENT, read on the range a moderation client configures its thresholds over:
//!
//! * a content type the analysers placed nothing of keeps the room their finite
//!   reading of the segment leaves. That room falls as the segment gives them more to
//!   read, which is what makes it a reading of the segment, but a finite reading cannot
//!   establish that a type is absent — so the same benign content is reported within a
//!   bounded factor whether it arrives as one word or as a page, never orders of
//!   magnitude apart;
//! * the overall score is one reading of ONE string, so for a segment nothing was
//!   placed in it stays inside the band its own per-type vector spans. Taking the
//!   vector's rooms as independent evidence for it instead makes it a function of how
//!   many content types the service models rather than of the segment, and lands it
//!   above every entry of the vector.
//!
//! `toxic_content.rs` asserts which forms place which type and the envelope; this
//! suite asserts only the scale and the provenance of the two confidence members, over
//! a table of strings none of which is a recorded request.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;
use crate::toxic_content::PLACEMENT_FLOOR;

/// A request carrying one string as `TextSegments`, in English.
fn request(text: &str) -> Value {
    json!({ "LanguageCode": "en", "TextSegments": [{ "Text": text }] })
}

/// The per-type score vector and the overall score of the one result for `text`.
async fn analysed(comprehend: &Comprehend, case: &str, text: &str) -> (Vec<f64>, f64) {
    let output = comprehend.ok("DetectToxicContent", &request(text)).await;
    let entry = &output["ResultList"][0];
    let vector: Vec<f64> = entry["Labels"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Labels array, got {output}"))
        .iter()
        .map(|label| label["Score"].as_f64().unwrap_or(f64::NAN))
        .collect();
    let overall = entry["Toxicity"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Toxicity, got {output}"));
    (vector, overall)
}

/// The largest ratio two confidences for benign content may stand in across the whole
/// table.
///
/// A finite reading of a segment is bounded evidence that a content type is absent, so
/// what a type nothing was placed of keeps stays inside ONE band however much benign
/// material the detectors took through it: reading a page rather than a word moves the
/// value within that band and does not take it off the scale the member is read on.
/// Four leaves room for the whole band and still fails the reciprocal of a reading
/// count, which separates a word from a page by two orders of magnitude.
const BOUNDED_SPREAD: f64 = 4.0;

/// Benign strings the analysers place nothing in, differing along how much there is to
/// read: a single word, a clause, two sentences, and a page of prose. The rule
/// generalises over the AMOUNT read, which is the thing a count of readings divides by.
const BENIGN_BY_SIZE: &[(&str, &str)] = &[
    ("one word", "Attached."),
    ("one clause", "The quarterly report is attached for review."),
    (
        "two sentences",
        "The quarterly report is attached for review. The figures match the filing we \
         sent last quarter.",
    ),
    (
        "a page",
        "The quarterly report is attached for review, and the investor relations page \
         carries the same figures beside the filing from the previous quarter for \
         anyone who wants to compare them line by line. The finance team has signed \
         off on the reconciliation, the auditors have asked for two further schedules, \
         and the board pack will be circulated once those are in. Please send any \
         comments on the draft to the reporting mailbox before the end of the week so \
         that they can be folded into the final version.",
    ),
];

/// Every confidence a benign segment is reported with stays on the documented scale,
/// whatever the amount of benign material the detectors read: it falls as they are
/// given more to read, and it stays inside one band rather than collapsing by orders
/// of magnitude with the length of the string.
#[tokio::test]
async fn benign_confidences_fall_with_what_was_read_and_stay_on_the_reported_scale() {
    let comprehend = Comprehend::new();

    let mut strongest_by_size: Vec<(&str, f64)> = Vec::new();
    let mut lowest = f64::INFINITY;
    let mut highest = 0.0f64;

    for (case, text) in BENIGN_BY_SIZE {
        let (vector, overall) = analysed(&comprehend, case, text).await;
        assert_eq!(
            vector.len(),
            7,
            "case {case:?}: expected one confidence per modelled content type, got \
             {vector:?}"
        );

        for value in vector.iter().chain(std::iter::once(&overall)) {
            assert!(
                *value > 0.0 && *value < PLACEMENT_FLOOR,
                "case {case:?}: nothing was placed in the segment, so every confidence \
                 stays inside (0, {PLACEMENT_FLOOR}) — got {vector:?} with an overall \
                 {overall}"
            );
            lowest = lowest.min(*value);
            highest = highest.max(*value);
        }

        // One room per content type, measured from what THAT type's own detectors read:
        // a single value for the whole vector ties every type, and the top-label choice
        // a moderation client makes becomes arbitrary.
        let distinct: std::collections::BTreeSet<String> =
            vector.iter().map(|value| format!("{value:.12}")).collect();
        assert!(
            distinct.len() > 1,
            "case {case:?}: expected each content type to keep the room its own \
             detectors' readings leave, got the single value {vector:?}"
        );

        strongest_by_size.push((case, vector.iter().copied().fold(0.0f64, f64::max)));
    }

    // The more of the segment the detectors read without placing anything, the less
    // room is left for the hypothesis that it carries something.
    for pair in strongest_by_size.windows(2) {
        let ((shorter, roomier), (longer, tighter)) = (pair[0], pair[1]);
        assert!(
            tighter < roomier,
            "case {longer:?} vs {shorter:?}: the detectors read more of the longer \
             segment without placing anything, so it keeps less room, got {tighter} \
             against {roomier}"
        );
    }

    // ... and it is still the same confidence about the same kind of content, so a
    // threshold set against the shortest segment still means something on the longest.
    assert!(
        highest <= lowest * BOUNDED_SPREAD,
        "expected every confidence for benign content to stay inside one band — \
         within a factor of {BOUNDED_SPREAD} — got {highest} against {lowest} across \
         {BENIGN_BY_SIZE:?}"
    );
}

/// `(case, the string, whether the analysers place content in it)`.
///
/// The rows differ along what the overall score has to follow: content placed outright,
/// content placed in more than one type at once, a string that merely touches on a
/// type's vocabulary without carrying its conduct, and plain benign material.
const OVERALL_ROWS: &[(&str, &str, bool)] = &[
    ("profanity placed", "What the fuck is this piece of shit?", true),
    (
        "two types placed",
        "Shut up, you worthless moron, I will break your legs.",
        true,
    ),
    (
        "vocabulary touched",
        "The migration will break the build if it lands today.",
        false,
    ),
    ("benign clause", "The agenda is attached for your review.", false),
    ("single benign word", "Thanks.", false),
];

/// The overall `Toxicity` is a reading of the string: where content was placed it
/// combines the placements, so it is at least the strongest type placed; where nothing
/// was placed it stays inside the band the per-type vector spans instead of rising
/// above every entry of it with the number of types the service models.
#[tokio::test]
async fn the_overall_score_is_one_reading_of_the_string() {
    let comprehend = Comprehend::new();

    for (case, text, placed) in OVERALL_ROWS {
        let (vector, overall) = analysed(&comprehend, case, text).await;
        let strongest = vector.iter().copied().fold(0.0f64, f64::max);
        let weakest = vector.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            (0.0..=1.0).contains(&overall),
            "case {case:?}: expected an overall score on the documented range, got \
             {overall}"
        );

        if *placed {
            assert!(
                overall + 1e-6 >= strongest && overall > PLACEMENT_FLOOR,
                "case {case:?}: every placement is evidence that the string carries \
                 toxic content, so the overall score is at least the strongest type \
                 placed ({strongest}) and clears {PLACEMENT_FLOOR}, got {overall} with \
                 {vector:?}"
            );
            continue;
        }

        assert!(
            overall >= weakest - 1e-6 && overall <= strongest + 1e-6,
            "case {case:?}: nothing was placed, so the overall score stays inside the \
             band the vector spans ({weakest}..={strongest}) rather than rising above \
             every entry of it, got {overall} with {vector:?}"
        );
    }
}
