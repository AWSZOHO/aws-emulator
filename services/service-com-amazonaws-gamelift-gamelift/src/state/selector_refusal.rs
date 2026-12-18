// SPDX-License-Identifier: CC0-1.0

//! How the service words the refusal of a request that does not name exactly ONE of a set
//! of mutually exclusive identifier members.
//!
//! Several operations take a target that can be named in more than one way and in only one
//! way at a time — `DescribeGameSessions` ("to retrieve all game sessions that are
//! currently running on all locations in a fleet, provide a fleet or alias ID" versus "to
//! retrieve a specific game session, provide the game session ID"), `CreateGameSession` and
//! `SearchGameSessions` ("each request must reference either a fleet ID or alias ID, but not
//! both"). A request naming none of them, or more than one, answers the modelled
//! `InvalidRequestException` ("one or more parameter values in the request are invalid")
//! with ONE sentence the service words the same way wherever the refusal arises, so that a
//! caller matching on the text recognises it whichever operation it came from.
//!
//! The sentence is FIXED text: it names the alternatives the request had to choose between
//! by their modelled member names, and nothing in it comes from the request or from stored
//! state — neither the members the request did supply nor their values appear in it.

/// The sentence the service refuses such a request with: the fixed opening, the modelled
/// member names of the alternatives in the order the service lists them, the last preceded
/// by `& `, and a terminating period.
///
/// Three or more alternatives are separated by `, ` and the last also carries the
/// conjunction (`A, B, & C.`); two carry the conjunction alone (`A & B.`). `members` is the
/// set in listing order, which the caller states.
pub fn one_selector_message(members: &[&str]) -> String {
    let mut sentence = String::from("Request must contain one and only one of ");
    for (index, member) in members.iter().enumerate() {
        if index > 0 {
            if members.len() > 2 {
                sentence.push_str(", ");
            } else {
                sentence.push(' ');
            }
            if index + 1 == members.len() {
                sentence.push_str("& ");
            }
        }
        sentence.push_str(member);
    }
    sentence.push('.');
    sentence
}

/// The alternatives `DescribeGameSessions` (and `DescribeGameSessionDetails`, which models
/// the same three members) chooses between, in the order the service lists them: the single
/// game session, then the alias, then the fleet.
pub const GAME_SESSION_SELECTORS: [&str; 3] = ["GameSessionId", "AliasId", "FleetId"];

/// The alternatives an operation that targets ONE fleet — `CreateGameSession`,
/// `SearchGameSessions` — chooses between, in that same relative order.
pub const FLEET_SELECTORS: [&str; 2] = ["AliasId", "FleetId"];

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence over selector sets of each size the service refuses on, including the
    /// two the handlers name.
    #[test]
    fn the_refusal_names_every_alternative_and_conjoins_the_last() {
        let cases: [(&str, &[&str], &str); 4] = [
            (
                "the three game session selectors",
                &GAME_SESSION_SELECTORS,
                "Request must contain one and only one of GameSessionId, AliasId, & FleetId.",
            ),
            (
                "the two fleet selectors",
                &FLEET_SELECTORS,
                "Request must contain one and only one of AliasId & FleetId.",
            ),
            (
                "four alternatives",
                &["A", "B", "C", "D"],
                "Request must contain one and only one of A, B, C, & D.",
            ),
            (
                "a single alternative",
                &["Only"],
                "Request must contain one and only one of Only.",
            ),
        ];

        for (case, members, expected) in cases {
            let actual = one_selector_message(members);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
