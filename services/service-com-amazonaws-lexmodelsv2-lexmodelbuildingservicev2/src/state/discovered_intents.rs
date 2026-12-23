// SPDX-License-Identifier: CC0-1.0

//! The intents a bot recommendation DISCOVERS in utterances the transcripts state no intent
//! for — the half of the Amazon Lex V2 automated designer that reads the conversations
//! themselves rather than a label somebody wrote beside them.
//!
//! A conversation a contact centre records carries what each participant said and nothing
//! else: the input format is the participants and the turns of
//! `ParticipantId`/`Id`/`Content`, with no intent member anywhere in it
//! (`super::bot_recommendation_transcripts`). So the intents a recommendation over such a
//! source proposes are the SUBJECTS its customers raised, grouped out of the utterances, and
//! a job over a readable source of them finishes with those intents rather than failing for
//! want of a label.
//!
//! ## How a subject is found
//!
//! The grouping is a deterministic lexical one, computed here in this process over the
//! utterances that were read:
//!
//! 1. each utterance is folded into its CONTENT terms — the words it carries, minus the
//!    English function words the published list names (the `stop-words` crate), each folded
//!    to its Snowball stem (the `rust-stemmers` crate), so "reset my password" and "resetting
//!    the passwords" carry the same two terms;
//! 2. every term is weighted by how much it tells the utterances apart (term frequency times
//!    inverse document frequency over the utterances read), and the weighted terms of one
//!    utterance are taken as a unit vector, so two utterances are compared by the cosine
//!    between them — the measure of how much of their distinguishing content they share;
//! 3. the utterances are grouped by that measure: each joins the group it is closest to when
//!    it is at least [`SUBJECT_SIMILARITY`] close to it, and opens a group of its own
//!    otherwise, after which every utterance is placed again against the groups that came out
//!    of the first pass, so a group is what its members have in common rather than what its
//!    first member happened to say;
//! 4. each group is reduced to the utterances that carry the term it weighs most on — the
//!    subject it is about — so an utterance that drifted in over one loose word is not listed
//!    as a sample of a subject it never raised; and
//! 5. a group still carrying at least [`DISCOVERED_INTENT_MIN_UTTERANCES`] distinct utterances
//!    is reported as one recommended intent, named after that subject and the word that weighs
//!    most beside it.
//!
//! What this is NOT is Amazon's trained clustering model: the groups are lexical, so two ways
//! of asking for the same thing that share no content word are two subjects here. The
//! guarantees are the ones a lexical grouping can keep — utterances that share their
//! distinguishing content land in ONE intent, utterances that share none land in different
//! ones, every utterance a reported intent carries is one the transcripts really hold, and
//! the same transcripts always yield the same intents in the same order.
//!
//! Every step is BOUNDED, because the utterances are caller-written: at most
//! [`UTTERANCES_CLUSTERED`] of them are grouped, into at most
//! [`DISCOVERED_INTENTS_PER_SOURCE`] groups, over [`GROUPING_PASSES`] passes.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::*;

/// How close an utterance has to be to a group to join it, as the cosine between the
/// weighted-term vectors of the utterance and of the group.
///
/// A CHOSEN threshold, the one that separates the two things this grouping has to keep apart:
/// two utterances about one subject share the words that distinguish that subject, while two
/// about different subjects share only function words, which carry no weight here at all. Set
/// where a single word in common is not yet a subject in common — an utterance has to carry
/// most of a group's distinguishing content to join it, so one loose word does not gather
/// unrelated utterances into one intent.
const SUBJECT_SIMILARITY: f32 = 0.4;

/// How many times the utterances are placed against the groups.
///
/// The first pass opens the groups in the order the utterances were read; each further pass
/// places every utterance again against the groups the previous one left, so a group settles
/// on what its members have in common rather than on what its first member said. A CHOSEN
/// count: the placement converges quickly and is bounded rather than iterated to a fixed
/// point, because the utterances are caller-written.
const GROUPING_PASSES: usize = 3;

/// How many distinct utterances a group carries to be reported as a recommended intent.
///
/// A CHOSEN floor: a recommendation proposes the intents a bot should be built with, and one
/// phrase said once in a whole source of conversations is evidence of nothing — it is carried
/// among the associated transcripts under no intent instead, exactly as an utterance that
/// joined no group at all is.
const DISCOVERED_INTENT_MIN_UTTERANCES: usize = 2;

/// How many groups the utterances of one source are placed into.
///
/// EMULATOR RESOURCE GUARD beside the bounds the read itself is made under
/// (`super::bot_recommendation_transcripts`): each utterance is measured against every group,
/// so the work of grouping a source is bounded by this times the utterances grouped. Well
/// above the intents a designed bot locale carries.
pub const DISCOVERED_INTENTS_PER_SOURCE: usize = 100;

/// How many utterances of one source are grouped.
///
/// EMULATOR RESOURCE GUARD, as [`DISCOVERED_INTENTS_PER_SOURCE`] is: the distinct utterances
/// a source records no intent for are grouped in this process, so the count is bounded rather
/// than taken from however many a caller staged. The ones past it are carried among the
/// associated transcripts under no intent.
pub const UTTERANCES_CLUSTERED: usize = 5_000;

/// How many terms the name of a discovered intent is built from.
///
/// A CHOSEN count: the name states the subject the group is about, which two content words
/// ("order pizza", "reset password") carry, and the modelled `Name` shape admits far more.
const NAME_TERMS: usize = 2;

/// The name a group whose terms spell nothing the modelled `Name` shape admits is reported
/// under, numbered by the order the groups are reported in — the name Amazon Lex gives an
/// intent nothing named yet.
const UNNAMED_INTENT_PREFIX: &str = "NewIntent";

/// The intents found in `utterances`, each with the utterances grouped under it.
///
/// `utterances` are the DISTINCT utterances a source recorded no intent for, in the order they
/// were read; `taken` are the names already in use for that source's intents, which a
/// discovered name never collides with. The groups come back most-recorded first, and by name
/// where two carry alike, so one source always yields one listing.
///
/// Every utterance a reported intent carries STATES that intent's subject: a group is reduced
/// to the utterances carrying the term it is named after, so an utterance that drifted into a
/// group over one loose word is carried under no intent rather than listed as a sample of a
/// subject it never raised.
///
/// Synchronous CPU work over caller bytes, bounded as the module header states; call it off
/// the request path (the caller runs the read it belongs to on the blocking pool).
#[must_use]
pub fn discovered_intents(
    utterances: &[String],
    taken: &HashSet<String>,
) -> Vec<(String, Vec<String>)> {
    let folded = folded_utterances(utterances);
    if folded.is_empty() {
        return Vec::new();
    }
    let (vectors, terms) = weighted(&folded);
    let mut groups = grouped(&vectors);
    // Reported most-recorded first, so a group is named in the order the listing serves it and
    // a numbered name agrees with its own position; the first utterance read breaks a tie, so
    // one source always yields one order.
    groups.sort_by(|left, right| {
        right
            .len()
            .cmp(&left.len())
            .then_with(|| left.first().cmp(&right.first()))
    });

    let mut named: HashSet<String> = taken.clone();
    let mut discovered: Vec<(String, Vec<String>)> = Vec::new();
    for members in groups {
        let Some(subject) = subject_term(&vectors, &members) else {
            continue;
        };
        let members: Vec<usize> = members
            .into_iter()
            .filter(|member| vectors[*member].iter().any(|(term, _)| *term == subject))
            .collect();
        if members.len() < DISCOVERED_INTENT_MIN_UTTERANCES {
            continue;
        }
        let name = intent_name(
            &folded,
            &members,
            &terms[subject],
            discovered.len(),
            &mut named,
        );
        let held: Vec<String> = members
            .iter()
            .map(|member| folded[*member].utterance.clone())
            .take(UTTERANCES_PER_RECOMMENDED_INTENT)
            .collect();
        discovered.push((name, held));
    }
    discovered.sort_by(|left, right| {
        right
            .1
            .len()
            .cmp(&left.1.len())
            .then_with(|| left.0.cmp(&right.0))
    });
    discovered.truncate(DISCOVERED_INTENTS_PER_SOURCE);
    discovered
}

/// The term one group is ABOUT: the one weighing most across its members, which is the word
/// they have most in common that tells their subject from the others. `None` for a group of
/// utterances carrying no term at all.
fn subject_term(vectors: &[Vector], members: &[usize]) -> Option<usize> {
    let mut summed: BTreeMap<usize, f32> = BTreeMap::new();
    for member in members {
        for (term, weight) in &vectors[*member] {
            *summed.entry(*term).or_insert(0.0) += *weight;
        }
    }
    summed
        .into_iter()
        // Most weight first, and the term seen first where two weigh alike, so one group
        // always yields one subject.
        .fold(None, |best: Option<(usize, f32)>, (term, weight)| {
            match best {
                Some((_, highest)) if highest >= weight => best,
                _ => Some((term, weight)),
            }
        })
        .map(|(term, _)| term)
}

/// One utterance folded into the terms it carries: the utterance itself, and the stem of each
/// content word with the word it was spelled as.
#[derive(Debug, Clone)]
struct Folded {
    utterance: String,
    /// The stems of the content words, in the order the utterance spells them, with repeats.
    stems: Vec<String>,
    /// The word each stem was spelled as, first spelling kept — what a name is built from, so
    /// a name reads as the transcripts wrote it rather than as the stemmer folded it.
    spelled: HashMap<String, String>,
}

/// Every utterance that carries a content word at all, folded — one that carries none (a bare
/// "yes", a greeting) states no subject and is grouped into nothing.
fn folded_utterances(utterances: &[String]) -> Vec<Folded> {
    utterances
        .iter()
        .take(UTTERANCES_CLUSTERED)
        .filter_map(|utterance| {
            let mut stems: Vec<String> = Vec::new();
            let mut spelled: HashMap<String, String> = HashMap::new();
            for word in content_words(utterance) {
                let stem = stemmer().stem(&word).into_owned();
                spelled.entry(stem.clone()).or_insert(word);
                stems.push(stem);
            }
            (!stems.is_empty()).then(|| Folded {
                utterance: utterance.clone(),
                stems,
                spelled,
            })
        })
        .collect()
}

/// The content words of one utterance, lowercased: the words it carries minus the English
/// function words, which every utterance carries and which therefore tell none of them apart.
fn content_words(utterance: &str) -> Vec<String> {
    let function_words = function_words();
    utterance
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .filter(|word| !function_words.contains(word))
        .collect()
}

/// The English function words, lowercased: the published list the `stop-words` crate carries,
/// rather than a list written out here. Built once and shared.
fn function_words() -> &'static HashSet<String> {
    static FUNCTION_WORDS: ::std::sync::OnceLock<HashSet<String>> = ::std::sync::OnceLock::new();
    FUNCTION_WORDS.get_or_init(|| {
        ::stop_words::get(::stop_words::LANGUAGE::English)
            .into_iter()
            .map(|word| word.to_lowercase())
            .collect()
    })
}

/// The Snowball English stemmer, built once and shared like [`function_words`]: a subject is
/// the same subject however the utterance inflects the words it is asked in.
fn stemmer() -> &'static ::rust_stemmers::Stemmer {
    static STEMMER: ::std::sync::OnceLock<::rust_stemmers::Stemmer> = ::std::sync::OnceLock::new();
    STEMMER.get_or_init(|| ::rust_stemmers::Stemmer::create(::rust_stemmers::Algorithm::English))
}

/// One utterance as the weighted terms it carries: the term, and its weight, ordered by term
/// so two of them are compared in one walk. Always a unit vector, so the dot product of two is
/// the cosine between them.
type Vector = Vec<(usize, f32)>;

/// Every folded utterance as its weighted-term vector, with the stem each term index names.
///
/// A term weighs what it tells the utterances APART: how often this utterance says it, times
/// how few of them say it at all (the inverse of the share that do). A word every utterance
/// carries therefore weighs almost nothing, and the word that marks a subject weighs most.
fn weighted(folded: &[Folded]) -> (Vec<Vector>, Vec<String>) {
    let mut terms: HashMap<&str, usize> = HashMap::new();
    let mut named: Vec<String> = Vec::new();
    let mut carried_by: Vec<usize> = Vec::new();
    let mut counted: Vec<BTreeMap<usize, f32>> = Vec::with_capacity(folded.len());
    for one in folded {
        let mut counts: BTreeMap<usize, f32> = BTreeMap::new();
        for stem in &one.stems {
            let next = terms.len();
            let term = *terms.entry(stem.as_str()).or_insert(next);
            if term == carried_by.len() {
                carried_by.push(0);
                named.push(stem.clone());
            }
            *counts.entry(term).or_insert(0.0) += 1.0;
        }
        for term in counts.keys() {
            carried_by[*term] += 1;
        }
        counted.push(counts);
    }

    let utterances = folded.len() as f32;
    let vectors = counted
        .into_iter()
        .map(|counts| {
            let vector: Vector = counts
                .into_iter()
                .map(|(term, count)| {
                    let carried = carried_by[term] as f32;
                    (term, count * (((utterances + 1.0) / (carried + 1.0)).ln() + 1.0))
                })
                .collect();
            unit(vector)
        })
        .collect();
    (vectors, named)
}

/// `vector` scaled to length one, so a dot product with another such vector is the cosine
/// between them. A vector of no terms is left as it is and matches nothing.
fn unit(mut vector: Vector) -> Vector {
    let length = vector
        .iter()
        .map(|(_, weight)| weight * weight)
        .sum::<f32>()
        .sqrt();
    if length > 0.0 {
        for (_, weight) in &mut vector {
            *weight /= length;
        }
    }
    vector
}

/// The cosine between two unit vectors, computed in one walk over the terms both carry.
fn similarity(left: &Vector, right: &Vector) -> f32 {
    let (mut here, mut there) = (0, 0);
    let mut shared = 0.0;
    while here < left.len() && there < right.len() {
        match left[here].0.cmp(&right[there].0) {
            ::std::cmp::Ordering::Less => here += 1,
            ::std::cmp::Ordering::Greater => there += 1,
            ::std::cmp::Ordering::Equal => {
                shared += left[here].1 * right[there].1;
                here += 1;
                there += 1;
            }
        }
    }
    shared
}

/// The utterances grouped by the subject they share: the indices of each group's members, in
/// the order they were read.
///
/// Each pass places every utterance in the group it is closest to, provided it is at least
/// [`SUBJECT_SIMILARITY`] close to it, and opens a group of its own otherwise; the groups the
/// pass leaves are what the next pass places against. An utterance that is close to no group
/// once the groups are full belongs to none.
fn grouped(vectors: &[Vector]) -> Vec<Vec<usize>> {
    let mut centres: Vec<Vector> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for pass in 0..GROUPING_PASSES {
        let mut placed: Vec<Vec<usize>> = vec![Vec::new(); centres.len()];
        for (index, vector) in vectors.iter().enumerate() {
            match closest(vector, &centres) {
                Some(group) => placed[group].push(index),
                None => {
                    if centres.len() < DISCOVERED_INTENTS_PER_SOURCE {
                        centres.push(vector.clone());
                        placed.push(vec![index]);
                    }
                }
            }
        }
        groups = placed.into_iter().filter(|group| !group.is_empty()).collect();
        // The last pass's groups are the answer; every earlier one only moves the centres to
        // what the members it gathered have in common.
        if pass + 1 < GROUPING_PASSES {
            centres = groups.iter().map(|group| centre(vectors, group)).collect();
        }
    }
    groups
}

/// The group `vector` is closest to, or `None` when it is close to none of them.
fn closest(vector: &Vector, centres: &[Vector]) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (group, centre) in centres.iter().enumerate() {
        let measure = similarity(vector, centre);
        if measure >= SUBJECT_SIMILARITY && best.is_none_or(|(_, highest)| measure > highest) {
            best = Some((group, measure));
        }
    }
    best.map(|(group, _)| group)
}

/// What the members of one group have in common: the mean of their vectors, scaled back to
/// length one so it is compared with an utterance exactly as an utterance is.
fn centre(vectors: &[Vector], group: &[usize]) -> Vector {
    let mut summed: BTreeMap<usize, f32> = BTreeMap::new();
    for member in group {
        for (term, weight) in &vectors[*member] {
            *summed.entry(*term).or_insert(0.0) += *weight;
        }
    }
    unit(summed.into_iter().collect())
}

/// The name one group is reported under: the term it is ABOUT together with the word that
/// weighs most beside it, in the order its utterances spell them, spelled as the transcripts
/// spelled them.
///
/// The name has to be one the modelled `Name` shape admits (len 1..100, pattern
/// `^([0-9a-zA-Z][_-]?){1,100}$`), and no two intents of one recommendation may carry the same
/// name — a group whose words spell nothing admissible, or whose name is taken, is numbered
/// instead.
fn intent_name(
    folded: &[Folded],
    group: &[usize],
    subject: &str,
    position: usize,
    named: &mut HashSet<String>,
) -> String {
    let mut weight_of: HashMap<&str, f32> = HashMap::new();
    let mut first_said_at: HashMap<&str, usize> = HashMap::new();
    for member in group {
        for (at_word, stem) in folded[*member].stems.iter().enumerate() {
            *weight_of.entry(stem.as_str()).or_insert(0.0) += 1.0;
            let at = first_said_at.entry(stem.as_str()).or_insert(at_word);
            *at = (*at).min(at_word);
        }
    }
    let mut ranked: Vec<(&str, f32)> = weight_of
        .into_iter()
        .filter(|(stem, _)| *stem != subject)
        .collect();
    // Most said first, and alphabetically where two were said alike, so one group always
    // yields one name.
    ranked.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(::std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(right.0))
    });
    // The subject the group is about is always named, so the name states what every utterance
    // under it carries.
    let mut chosen: Vec<&str> = ::std::iter::once(subject)
        .chain(ranked.into_iter().map(|(stem, _)| stem))
        .take(NAME_TERMS)
        .collect();
    // Named in the order ONE utterance of the group says the words — the first of them that
    // says them all — so "reset my password" names ResetPassword rather than PasswordReset,
    // and by where each word was first said where no single utterance says them all.
    let says_them_all = group
        .iter()
        .map(|member| &folded[*member])
        .find(|one| {
            chosen
                .iter()
                .all(|stem| one.stems.iter().any(|said| said == stem))
        });
    chosen.sort_by_key(|stem| match says_them_all {
        Some(one) => one
            .stems
            .iter()
            .position(|said| said == stem)
            .unwrap_or(usize::MAX),
        None => first_said_at.get(stem).copied().unwrap_or(usize::MAX),
    });

    let spelled: Vec<String> = chosen
        .iter()
        .filter_map(|stem| {
            group
                .iter()
                .find_map(|member| folded[*member].spelled.get(*stem))
                .map(|word| capitalized(word))
        })
        .collect();
    let name = spelled.concat();
    let name = if is_modelled_name(&name) {
        name
    } else {
        format!("{UNNAMED_INTENT_PREFIX}{}", position + 1)
    };
    let mut unique = name.clone();
    let mut repeat = 1;
    while named.contains(&unique) {
        repeat += 1;
        unique = format!("{name}{repeat}");
    }
    named.insert(unique.clone());
    unique
}

/// `word` with its first character in upper case and the rest as it was spelled — how a word
/// reads inside the name of an intent.
fn capitalized(word: &str) -> String {
    let mut characters = word.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    //! What the utterances of a source yield when nothing labelled them, over the properties a
    //! lexical grouping keeps.

    use super::*;

    /// Discover over `utterances` with no name taken, as a source of its own.
    fn discovered(utterances: &[&str]) -> Vec<(String, Vec<String>)> {
        let said: Vec<String> = utterances.iter().map(|said| (*said).to_string()).collect();
        discovered_intents(&said, &HashSet::new())
    }

    /// The names of what was discovered.
    fn names(found: &[(String, Vec<String>)]) -> Vec<String> {
        found.iter().map(|(name, _)| name.clone()).collect()
    }

    /// RULE: utterances that share their distinguishing content are grouped into ONE intent,
    /// and utterances that share none into different ones — so a source whose customers
    /// raised several subjects yields one intent per subject, named after it.
    #[test]
    fn a_subject_the_customers_raised_is_one_discovered_intent() {
        let found = discovered(&[
            "I would like to reset my password",
            "can you reset the password on my account",
            "my password needs resetting",
            "I want to check my balance",
            "what is the balance of my account",
            "check the balance please",
        ]);
        let reported: Vec<(String, usize)> = found
            .iter()
            .map(|(name, utterances)| (name.clone(), utterances.len()))
            .collect();
        assert_eq!(
            reported,
            vec![
                ("CheckBalance".to_string(), 3),
                ("ResetPassword".to_string(), 3),
            ],
            "expected one intent per subject raised, got {reported:?}"
        );
    }

    /// RULE: every utterance a discovered intent carries is one the transcripts really hold,
    /// and it is carried by exactly one intent.
    #[test]
    fn a_discovered_intent_carries_the_utterances_that_were_read() {
        let said = [
            "I need to book a flight to Berlin",
            "book a flight for tomorrow",
            "I want to rent a car",
            "rent a car for the weekend",
        ];
        let found = discovered(&said);
        let mut carried: Vec<String> = found
            .iter()
            .flat_map(|(_, utterances)| utterances.clone())
            .collect();
        carried.sort();
        let mut expected: Vec<String> = said.iter().map(|one| (*one).to_string()).collect();
        expected.sort();
        assert_eq!(
            carried, expected,
            "expected every utterance read, each under one intent, got {carried:?}"
        );
    }

    /// RULE: a subject stated once in a whole source is carried under no intent, as is an
    /// utterance that states no subject at all.
    #[test]
    fn a_phrase_said_once_recommends_no_intent() {
        let rows: &[(&str, &[&str], usize)] = &[
            (
                "one phrase, said once",
                &["I would like to order a pizza"],
                0,
            ),
            (
                "the same phrase said twice",
                &["I would like to order a pizza", "order a pizza please"],
                1,
            ),
            (
                "utterances carrying no content word at all",
                &["yes", "no", "yes please", "okay"],
                0,
            ),
            (
                "two subjects, one of them said once",
                &[
                    "I would like to order a pizza",
                    "order a pizza please",
                    "where is my delivery driver",
                ],
                1,
            ),
        ];
        for (case, utterances, expected) in rows {
            let found = discovered(utterances);
            assert_eq!(
                found.len(),
                *expected,
                "case {case:?}: expected {expected} intent(s), got {:?}",
                names(&found)
            );
        }
    }

    /// RULE: every utterance a discovered intent carries states the subject the intent is
    /// about — the utterances of one intent have a content word in common — so no intent
    /// gathers utterances about different things.
    ///
    /// The rows differ in what else the conversations hold beside the subjects: the filler a
    /// contact centre's calls are full of, and a subject raised in words another subject also
    /// uses.
    #[test]
    fn the_utterances_of_one_intent_have_their_subject_in_common() {
        let rows: &[(&str, &[&str])] = &[
            (
                "subjects raised among the filler of a call",
                &[
                    "I would like to reset my password",
                    "can you reset the password on my account",
                    "that sounds good to me",
                    "that would be great thank you",
                    "I want to report a lost card",
                    "my card was lost yesterday",
                    "is there anything else I should know",
                ],
            ),
            (
                "two subjects asked in words that overlap",
                &[
                    "I want to change my family plan",
                    "can I change the family plan on my line",
                    "I want to change my billing address",
                    "change the billing address on my account",
                ],
            ),
        ];
        for (case, utterances) in rows {
            for (name, carried) in discovered(utterances) {
                let mut shared: Option<HashSet<String>> = None;
                for utterance in &carried {
                    let stems: HashSet<String> = content_words(utterance)
                        .iter()
                        .map(|word| stemmer().stem(word).into_owned())
                        .collect();
                    shared = Some(match shared {
                        Some(held) => held.intersection(&stems).cloned().collect(),
                        None => stems,
                    });
                }
                assert!(
                    shared.is_some_and(|shared| !shared.is_empty()),
                    "case {case:?}: intent {name:?} gathers utterances with no word in \
                     common: {carried:?}"
                );
            }
        }
    }

    /// RULE: a discovered name is one the modelled `Name` shape admits, and never one already
    /// taken by an intent of the same recommendation.
    #[test]
    fn a_discovered_name_is_admissible_and_unused() {
        let said: Vec<String> = [
            "予約 を 変更 したい",
            "予約 を 変更 したい です",
            "I would like to reset my password",
            "please reset my password",
        ]
        .iter()
        .map(|one| (*one).to_string())
        .collect();
        let taken: HashSet<String> = ["ResetPassword".to_string()].into_iter().collect();

        let found = discovered_intents(&said, &taken);
        let reported = names(&found);
        for name in &reported {
            assert!(
                is_modelled_name(name),
                "expected a name the model admits, got {name:?} among {reported:?}"
            );
            assert!(
                !taken.contains(name),
                "expected a name no intent of the recommendation holds, got {name:?}"
            );
        }
        assert_eq!(
            reported.len(),
            2,
            "expected both subjects discovered, got {reported:?}"
        );
    }

    /// RULE: the same transcripts always yield the same intents in the same order, whatever
    /// order the utterances were read in they are reported most-recorded first.
    #[test]
    fn the_same_transcripts_yield_the_same_intents() {
        let said = [
            "I want to check my balance",
            "check the balance of my account",
            "what is my account balance",
            "I would like to order a pizza",
            "order a pizza please",
        ];
        let first = discovered(&said);
        let again = discovered(&said);
        assert_eq!(
            names(&first),
            names(&again),
            "expected one source to yield one listing, got {:?} then {:?}",
            names(&first),
            names(&again)
        );
        let counts: Vec<usize> = first
            .iter()
            .map(|(_, utterances)| utterances.len())
            .collect();
        let mut descending = counts.clone();
        descending.sort_by(|left, right| right.cmp(left));
        assert_eq!(
            counts, descending,
            "expected the most-recorded intent first, got {counts:?}"
        );
    }
}
