// SPDX-License-Identifier: CC0-1.0

//! The membership invitations an account has RECEIVED through one region's
//! endpoint: the inbox `CreateInvitations` delivers into and
//! `GetInvitationsCount` sizes.
//!
//! Sending a membership invitation writes BOTH sides of the relationship. The
//! administrator's own side is the member record `CreateMember` holds for the
//! account ([`super::Member`]), which the send moves to the status of an
//! outstanding invitation and stamps with the instant the invitation was sent
//! at. The other side is the invitation the invited account receives, because
//! an invitation that was sent is the invited account's to accept or decline;
//! that is the inbox this module holds, the one a count of received invitations
//! reports.
//!
//! An invitation's `accountId` is the account that SENT it
//! (`smithy_query(query="shape",shape="Invitation")`), and every account this
//! emulator presents carries the one canonical account id
//! (`::engine::emulator_account_id`) — the sending administrator included — so
//! the inbox an invitation is delivered to here is the one that account answers
//! from. The two roles AWS keeps in separate accounts are the same account id
//! here, which is why one region's inbox holds at most the one key.
//!
//! The inbox is per REGION, like everything else Macie holds: the operations
//! that report an invitation name no resource at all (`GetInvitationsCount`
//! binds `GET /invitations/count`), so the inbox a request addresses is the one
//! the region it was signed for serves, and an invitation delivered through one
//! region's endpoint is not in another's.
//!
//! The inbox outlives a region's Macie session. An invitation here was sent TO
//! this account, so it is none of what enabling Macie in a region creates and
//! none of what disabling it deletes
//! ([`super::ComAmazonawsMacie2Macie2State::forget_region`]); that is also why
//! a count of received invitations is answered whatever session the addressed
//! region carries, while the SEND that fills the inbox acts on the sending
//! account's own associations and needs one. Outliving the session is exactly
//! why these records carry a bound of their OWN
//! ([`MAX_RECEIVED_INVITATION_INBOXES`]): the region a request names comes off
//! the wire, so a caller that enables Macie in a region, sends, and disables it
//! again would otherwise leave one record behind per region it names, without
//! limit.

use std::ops::Bound;
use std::time::SystemTime;

/// The `RelationshipStatus` an invitation carries while it has been sent and
/// not yet answered — the membership invitation is outstanding, as
/// [`super::CURRENT_MEMBER_RELATIONSHIP_STATUSES`] states for it. An entry of
/// [`crate::ops::types::RELATIONSHIP_STATUS_VALUES`].
pub const INVITATION_SENT_RELATIONSHIP_STATUS: &str = "Invited";

/// The `RelationshipStatus` of the invitation a receiving account has ACCEPTED:
/// the membership is then in force, which is what that status means. An entry
/// of [`crate::ops::types::RELATIONSHIP_STATUS_VALUES`], and the one status a
/// count of received invitations leaves out — `invitationsCount` is "the total
/// number of invitations that were received by the account, not including the
/// currently accepted invitation".
pub const INVITATION_ACCEPTED_RELATIONSHIP_STATUS: &str = "Enabled";

/// The most received-invitation records one emulator process keeps, across
/// every region. The EMULATOR's own memory bound, on the same footing as
/// [`super::MAX_MEMBERS`]: a send that would open a record past it answers the
/// `ServiceQuotaExceededException` the operation models, and
/// [`super::ComAmazonawsMacie2Macie2State::deliver_invitation_in`] opens none
/// past it either.
///
/// One record is one region and one sending account, and this emulator presents
/// a single account id, so this bounds the regions whose endpoint has received
/// an invitation: [`super::MAX_EMULATED_REGIONS`], the number of regions this
/// process keeps Macie state for at all. The session count cannot stand in for
/// it, because a record outlives the session of the region it belongs to.
pub const MAX_RECEIVED_INVITATION_INBOXES: usize = super::MAX_EMULATED_REGIONS;

/// The most invitations one `ListInvitations` response carries, which is also
/// the page a request naming no `maxResults` gets: that operation's
/// `maxResults` carries a modelled range of 1 to 25
/// (`smithy_query(query="operation",operation="ListInvitations")`), so 25 is
/// the page the service itself bounds this read to — the same page the member
/// listing is bounded to ([`super::MAX_MEMBER_PAGE_SIZE`]), whose `maxResults`
/// carries that same modelled range.
pub const MAX_RECEIVED_INVITATION_PAGE_SIZE: usize = super::MAX_MEMBER_PAGE_SIZE;

/// The `ErrorCode` a per-account report names a failure the CALLER caused
/// under: the two entries of [`crate::ops::types::ERROR_CODE_VALUES`] are
/// `ClientError` and `InternalError`, and an account the current account does
/// not administer is the caller's own doing rather than a fault of the service.
pub const UNPROCESSED_CLIENT_ERROR_CODE: &str = "ClientError";

/// How this service words a request about an account the current account holds
/// no association for: the sentence a read of such an account is refused with,
/// and the explanation carried for an account no invitation can be sent to.
/// The whole sentence is fixed text — it interpolates no request value.
pub const NOT_AN_ASSOCIATED_MEMBER_MESSAGE: &str =
    "The request is rejected because the given account ID is not an associated member of \
     the current account.";

/// How this emulator states its own bound on the invitations it holds.
pub fn inbox_quota_message() -> String {
    format!(
        "This emulator holds received membership invitations for the maximum of {} regions.",
        MAX_RECEIVED_INVITATION_INBOXES
    )
}

/// One membership invitation an account has received through one region's
/// endpoint.
///
/// Every member of the modelled `Invitation` is a field here or the key this
/// record is filed under, so nothing a read reports about an invitation is
/// computed from the request that asked for it.
#[derive(Debug, Clone)]
pub struct ReceivedInvitation {
    /// The account that SENT the invitation, which is also the account half of
    /// this record's key.
    pub account_id: String,
    /// The id the service issued for the invitation, which is how an
    /// acceptance names it.
    pub invitation_id: String,
    /// When the invitation was last sent to this inbox.
    pub invited_at: SystemTime,
    /// `RelationshipStatus` as the wire words it: the status of the
    /// relationship between the account that sent the invitation and the
    /// account that received it.
    pub relationship_status: String,
}

impl ReceivedInvitation {
    /// Whether this invitation is still outstanding — the receiving account has
    /// not accepted it — which is what makes it one of the invitations a count
    /// of received invitations reports.
    pub fn is_pending(&self) -> bool {
        self.relationship_status != INVITATION_ACCEPTED_RELATIONSHIP_STATUS
    }
}

impl super::ComAmazonawsMacie2Macie2State {
    /// The invitations the inbox `region`'s endpoint serves holds, ordered by
    /// the account that sent each one and then by its id — a TOTAL order over
    /// the records, so an enumeration of the inbox is stable.
    ///
    /// The store is keyed by exactly that pair, so this walks the key range of
    /// the one region rather than the whole map, and the order the map holds IS
    /// the order above.
    pub fn received_invitations_in<'a>(
        &'a self,
        region: &'a str,
    ) -> impl Iterator<Item = &'a ReceivedInvitation> {
        let first = (region.to_string(), String::new());
        self.received_invitations
            .range((Bound::Included(first), Bound::Unbounded))
            .take_while(move |((invitation_region, _), _)| invitation_region == region)
            .map(|(_, invitation)| invitation)
    }

    /// ONE page of the inbox `region`'s endpoint serves: the invitations that
    /// follow `resume_after` in the order [`Self::received_invitations_in`]
    /// holds them, at most `page_size` of them, together with the cursor the
    /// next page resumes from.
    ///
    /// The cursor is the sending account of the record the page ended on, which
    /// is the key half the order runs over, so a page starts just past the
    /// record the previous one ended on however the inbox changed in between.
    /// It is `Some` only while the inbox holds a record past this page, so a
    /// caller stops paging exactly when the enumeration is exhausted.
    ///
    /// A READ: the records are reported as they are held, and nothing here
    /// writes.
    pub fn received_invitation_page(
        &self,
        region: &str,
        resume_after: Option<&str>,
        page_size: usize,
    ) -> (Vec<ReceivedInvitation>, Option<String>) {
        let held: Vec<&ReceivedInvitation> = self.received_invitations_in(region).collect();
        let start = match resume_after {
            Some(cursor) => {
                held.partition_point(|invitation| invitation.account_id.as_str() <= cursor)
            }
            None => 0,
        };
        let end = start.saturating_add(page_size).min(held.len());
        let page: Vec<ReceivedInvitation> = held
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .copied()
            .cloned()
            .collect();
        let cursor = (end < held.len())
            .then(|| page.last().map(|invitation| invitation.account_id.clone()))
            .flatten();
        (page, cursor)
    }

    /// How many invitations that inbox reports as received: the ones it holds
    /// that the account has not accepted, because `invitationsCount` is "the
    /// total number of invitations that were received by the account, not
    /// including the currently accepted invitation".
    pub fn pending_received_invitations_in(&self, region: &str) -> usize {
        self.received_invitations_in(region)
            .filter(|invitation| invitation.is_pending())
            .count()
    }

    /// Whether a send by `sender_account_id` through `region`'s endpoint would
    /// have to open a record this store has no room for
    /// ([`MAX_RECEIVED_INVITATION_INBOXES`]).
    ///
    /// Asked by the send BEFORE it writes anything, so a send this bound
    /// refuses leaves the store exactly as it found it. A sender whose record
    /// that region already holds needs no new one, so the bound never refuses a
    /// re-send.
    pub fn received_invitation_inbox_is_full(&self, region: &str, sender_account_id: &str) -> bool {
        !self
            .received_invitations
            .contains_key(&(region.to_string(), sender_account_id.to_string()))
            && self.received_invitations.len() >= MAX_RECEIVED_INVITATION_INBOXES
    }

    /// Deliver into the inbox `region`'s endpoint serves the invitation an
    /// account sending one through that endpoint has just sent.
    ///
    /// ONE invitation of one sending account is outstanding at a time — an
    /// acceptance names the invitation by that account and the id alone
    /// (`smithy_query(query="operation",operation="AcceptInvitation")`) — so a
    /// send made while the invitation it sent is still outstanding re-sends
    /// THAT invitation: it keeps the id an acceptance would name and carries
    /// the instant of this send, the instant the invitation was last sent at.
    /// An invitation the receiving account has accepted is answered, so a later
    /// send issues a fresh one with an id of its own.
    ///
    /// A record past [`MAX_RECEIVED_INVITATION_INBOXES`] is not opened, so this
    /// store cannot be grown without limit by the regions a caller names. No
    /// request reaches that: the send answers
    /// [`Self::received_invitation_inbox_is_full`] with the modelled quota
    /// error before it writes, so a refused send is stated rather than
    /// silently dropped.
    pub fn deliver_invitation_in(
        &mut self,
        region: &str,
        sender_account_id: &str,
        now: SystemTime,
    ) {
        let key = (region.to_string(), sender_account_id.to_string());
        if let Some(outstanding) = self
            .received_invitations
            .get_mut(&key)
            .filter(|invitation| invitation.is_pending())
        {
            outstanding.invited_at = now;
            return;
        }
        if self.received_invitation_inbox_is_full(region, sender_account_id) {
            return;
        }
        let seed = self.next_id_seed();
        let invitation = ReceivedInvitation {
            account_id: sender_account_id.to_string(),
            // The grammar this service's service-issued ids follow
            // ([`super::new_resource_id`]), minted from a seed handed out once,
            // so no two invitations of one store can carry the same id.
            invitation_id: super::new_resource_id(seed, now),
            invited_at: now,
            relationship_status: INVITATION_SENT_RELATIONSHIP_STATUS.to_string(),
        };
        self.received_invitations.insert(key, invitation);
    }
}

#[cfg(test)]
mod tests {
    //! The inbox's own rules, stated over the store: the operations that fill
    //! it and report it are driven end to end over the wire in this crate's
    //! member-plane suite.

    use std::time::{Duration, SystemTime};

    use super::{
        INVITATION_ACCEPTED_RELATIONSHIP_STATUS, INVITATION_SENT_RELATIONSHIP_STATUS,
        MAX_RECEIVED_INVITATION_INBOXES, MAX_RECEIVED_INVITATION_PAGE_SIZE, ReceivedInvitation,
    };
    use crate::state::ComAmazonawsMacie2Macie2State;

    /// The region whose inbox each case fills.
    const REGION: &str = "us-west-2";

    /// A second region, whose inbox is its own.
    const OTHER_REGION: &str = "eu-west-1";

    /// The account every send of these cases is made by.
    const SENDER: &str = "000000000000";

    /// An instant to stamp a delivery with; no case reads the clock.
    fn instant() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_000)
    }

    /// File one invitation from `sender` in `region`'s inbox, under `status`.
    fn hold(
        state: &mut ComAmazonawsMacie2Macie2State,
        region: &str,
        sender: &str,
        status: &str,
        now: SystemTime,
    ) {
        state.received_invitations.insert(
            (region.to_string(), sender.to_string()),
            ReceivedInvitation {
                account_id: sender.to_string(),
                invitation_id: format!("invitation-of-{sender}"),
                invited_at: now,
                relationship_status: status.to_string(),
            },
        );
    }

    /// The invitations one region's inbox holds, in the order it holds them.
    fn held_in(state: &ComAmazonawsMacie2Macie2State, region: &str) -> Vec<ReceivedInvitation> {
        state
            .received_invitations_in(region)
            .cloned()
            .collect::<Vec<_>>()
    }

    /// A count of received invitations reports the invitations one region's
    /// inbox holds, less the one the account has accepted.
    ///
    /// The rows differ along how many invitations the inbox holds, which
    /// statuses they carry — every status that is not the accepted one is an
    /// invitation that was received and not answered — and whether another
    /// region's inbox holds any.
    #[test]
    fn the_count_leaves_out_the_accepted_invitation() {
        let now = instant();
        for (case, held, elsewhere, expected) in [
            ("an inbox that holds nothing", vec![], vec![], 0_usize),
            (
                "one outstanding invitation",
                vec![("111111111111", INVITATION_SENT_RELATIONSHIP_STATUS)],
                vec![],
                1,
            ),
            (
                "one invitation, accepted",
                vec![("111111111111", INVITATION_ACCEPTED_RELATIONSHIP_STATUS)],
                vec![],
                0,
            ),
            (
                "one accepted beside one outstanding",
                vec![
                    ("111111111111", INVITATION_ACCEPTED_RELATIONSHIP_STATUS),
                    ("222222222222", INVITATION_SENT_RELATIONSHIP_STATUS),
                ],
                vec![],
                1,
            ),
            (
                "a status that is neither: the invitation reached no address",
                vec![("111111111111", "EmailVerificationFailed")],
                vec![],
                1,
            ),
            (
                "three senders, one of them accepted",
                vec![
                    ("111111111111", INVITATION_SENT_RELATIONSHIP_STATUS),
                    ("222222222222", INVITATION_ACCEPTED_RELATIONSHIP_STATUS),
                    ("333333333333", "Paused"),
                ],
                vec![],
                2,
            ),
            (
                "another region's inbox is not this one's",
                vec![],
                vec![("111111111111", INVITATION_SENT_RELATIONSHIP_STATUS)],
                0,
            ),
        ] {
            let mut state = ComAmazonawsMacie2Macie2State::default();
            for (sender, status) in &held {
                hold(&mut state, REGION, sender, status, now);
            }
            for (sender, status) in &elsewhere {
                hold(&mut state, OTHER_REGION, sender, status, now);
            }
            let actual = state.pending_received_invitations_in(REGION);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected} received invitation(s), got {actual}"
            );
            let enumerated = held_in(&state, REGION).len();
            assert_eq!(
                enumerated,
                held.len(),
                "case {case:?}: the region's inbox holds {} record(s), got {enumerated}",
                held.len()
            );
        }
    }

    /// A send made while the invitation it sent is still outstanding re-sends
    /// that same invitation — one id, restamped — and a send after the
    /// receiving account accepted one issues a fresh invitation instead.
    #[test]
    fn a_send_keeps_an_outstanding_invitation_and_replaces_an_accepted_one() {
        let sent_at = instant();
        let resent_at = sent_at + Duration::from_secs(900);
        let mut state = ComAmazonawsMacie2Macie2State::default();

        state.deliver_invitation_in(REGION, SENDER, sent_at);
        let first = held_in(&state, REGION);
        assert_eq!(
            first.len(),
            1,
            "case \"one send\": the inbox must hold one invitation, got {first:?}"
        );
        let first_id = first[0].invitation_id.clone();
        assert_eq!(
            first[0].account_id, SENDER,
            "case \"one send\": the invitation names the sending account, got {:?}",
            first[0].account_id
        );
        assert_eq!(
            first[0].relationship_status, INVITATION_SENT_RELATIONSHIP_STATUS,
            "case \"one send\": a delivered invitation is outstanding, got {:?}",
            first[0].relationship_status
        );

        state.deliver_invitation_in(REGION, SENDER, resent_at);
        let resent = held_in(&state, REGION);
        assert_eq!(
            resent.len(),
            1,
            "case \"re-send\": the same invitation is re-sent, got {resent:?}"
        );
        assert_eq!(
            resent[0].invitation_id, first_id,
            "case \"re-send\": the invitation keeps its id, got {:?}",
            resent[0].invitation_id
        );
        assert_eq!(
            resent[0].invited_at, resent_at,
            "case \"re-send\": the invitation carries the instant it was last sent at, got {:?}",
            resent[0].invited_at
        );

        state
            .received_invitations
            .get_mut(&(REGION.to_string(), SENDER.to_string()))
            .expect("the inbox holds the invitation this case just delivered")
            .relationship_status = INVITATION_ACCEPTED_RELATIONSHIP_STATUS.to_string();
        state.deliver_invitation_in(REGION, SENDER, resent_at + Duration::from_secs(900));
        let fresh = held_in(&state, REGION);
        assert_eq!(
            fresh.len(),
            1,
            "case \"send after an acceptance\": one invitation is outstanding, got {fresh:?}"
        );
        assert_ne!(
            fresh[0].invitation_id, first_id,
            "case \"send after an acceptance\": a fresh invitation carries an id of its own, \
             got {:?}",
            fresh[0].invitation_id
        );
        assert_eq!(
            fresh[0].relationship_status, INVITATION_SENT_RELATIONSHIP_STATUS,
            "case \"send after an acceptance\": the fresh invitation is outstanding, got {:?}",
            fresh[0].relationship_status
        );
        assert_eq!(
            state.pending_received_invitations_in(REGION),
            1,
            "case \"send after an acceptance\": the count reports the outstanding invitation"
        );
    }

    /// The records are bounded however many regions a caller names: once the
    /// store holds the most it keeps, a region it holds none for opens none,
    /// while a region it already holds one for still takes a re-send.
    #[test]
    fn the_inbox_is_bounded_by_the_regions_it_already_holds() {
        let now = instant();
        let mut state = ComAmazonawsMacie2Macie2State::default();
        for index in 0..MAX_RECEIVED_INVITATION_INBOXES {
            state.deliver_invitation_in(&format!("region-{index:04}"), SENDER, now);
        }
        assert_eq!(
            state.received_invitations.len(),
            MAX_RECEIVED_INVITATION_INBOXES,
            "case \"a full store\": the store must hold what each send delivered, got {}",
            state.received_invitations.len()
        );

        let beyond = "region-beyond";
        assert!(
            state.received_invitation_inbox_is_full(beyond, SENDER),
            "case \"a region the store holds nothing for\": the bound must refuse it"
        );
        state.deliver_invitation_in(beyond, SENDER, now);
        assert_eq!(
            state.pending_received_invitations_in(beyond),
            0,
            "case \"a region the store holds nothing for\": no record is opened past the bound"
        );
        assert_eq!(
            state.received_invitations.len(),
            MAX_RECEIVED_INVITATION_INBOXES,
            "case \"a region the store holds nothing for\": the store must not grow, got {}",
            state.received_invitations.len()
        );

        let held = "region-0000";
        assert!(
            !state.received_invitation_inbox_is_full(held, SENDER),
            "case \"a region the store already holds one for\": the bound must not refuse a re-send"
        );
        let later = now + Duration::from_secs(900);
        state.deliver_invitation_in(held, SENDER, later);
        let records = held_in(&state, held);
        assert_eq!(
            records.len(),
            1,
            "case \"a region the store already holds one for\": one invitation, got {records:?}"
        );
        assert_eq!(
            records[0].invited_at, later,
            "case \"a region the store already holds one for\": the re-send restamps it, got {:?}",
            records[0].invited_at
        );
    }

    /// The inbox hands out ONE page at a time: a page carries at most the
    /// records asked for, in the order the inbox holds them, the next page
    /// starts just past the record the last one ended on, and a cursor is
    /// handed out only while a record remains — so walking the pages yields
    /// every record the region's inbox holds, exactly once and in order,
    /// whatever page size the walk uses.
    ///
    /// The rows differ along how many invitations the inbox holds, which
    /// statuses they carry — the ACCEPTED invitation is one of the records an
    /// enumeration reports, unlike the count beside it — and whether another
    /// region's inbox holds any. Each row is walked at several page sizes,
    /// including one past the most records one page carries.
    #[test]
    fn a_page_of_the_inbox_resumes_just_past_the_record_the_last_one_ended_on() {
        let now = instant();
        let many: Vec<(String, &str)> = (0..MAX_RECEIVED_INVITATION_PAGE_SIZE + 3)
            .map(|index| {
                (
                    format!("{index:012}"),
                    if index % 3 == 0 {
                        INVITATION_ACCEPTED_RELATIONSHIP_STATUS
                    } else {
                        INVITATION_SENT_RELATIONSHIP_STATUS
                    },
                )
            })
            .collect();
        for (case, held, elsewhere) in [
            ("an inbox that holds nothing", vec![], vec![]),
            (
                "one outstanding invitation",
                vec![(
                    "111111111111".to_string(),
                    INVITATION_SENT_RELATIONSHIP_STATUS,
                )],
                vec![],
            ),
            (
                "one accepted invitation, which an enumeration still reports",
                vec![(
                    "111111111111".to_string(),
                    INVITATION_ACCEPTED_RELATIONSHIP_STATUS,
                )],
                vec![],
            ),
            (
                "three senders, one accepted, filed out of order",
                vec![
                    (
                        "333333333333".to_string(),
                        INVITATION_SENT_RELATIONSHIP_STATUS,
                    ),
                    (
                        "111111111111".to_string(),
                        INVITATION_ACCEPTED_RELATIONSHIP_STATUS,
                    ),
                    ("222222222222".to_string(), "EmailVerificationFailed"),
                ],
                vec![],
            ),
            (
                "another region's inbox is not this one's",
                vec![(
                    "111111111111".to_string(),
                    INVITATION_SENT_RELATIONSHIP_STATUS,
                )],
                vec![(
                    "999999999999".to_string(),
                    INVITATION_SENT_RELATIONSHIP_STATUS,
                )],
            ),
            ("more invitations than one page carries", many, vec![]),
        ] {
            let mut state = ComAmazonawsMacie2Macie2State::default();
            for (sender, status) in &held {
                hold(&mut state, REGION, sender, status, now);
            }
            for (sender, status) in &elsewhere {
                hold(&mut state, OTHER_REGION, sender, status, now);
            }

            let mut expected: Vec<String> = held.iter().map(|(sender, _)| sender.clone()).collect();
            expected.sort();

            for page_size in [1_usize, 2, 7, MAX_RECEIVED_INVITATION_PAGE_SIZE] {
                let mut seen: Vec<String> = Vec::new();
                let mut cursor: Option<String> = None;
                // One read per page, plus one, so a cursor that never clears
                // fails this case rather than looping for ever.
                for _ in 0..=expected.len() {
                    let (page, next) =
                        state.received_invitation_page(REGION, cursor.as_deref(), page_size);
                    assert!(
                        page.len() <= page_size,
                        "case {case:?} at page size {page_size}: a page carries at most the \
                         records asked for, got {page:?}"
                    );
                    for invitation in &page {
                        let status = held
                            .iter()
                            .find(|(sender, _)| *sender == invitation.account_id)
                            .map(|(_, status)| *status);
                        assert_eq!(
                            Some(invitation.relationship_status.as_str()),
                            status,
                            "case {case:?} at page size {page_size}: the record is reported as \
                             the inbox holds it, got {invitation:?}"
                        );
                        assert_eq!(
                            invitation.invited_at, now,
                            "case {case:?} at page size {page_size}: the record carries the \
                             instant it was sent at, got {invitation:?}"
                        );
                        seen.push(invitation.account_id.clone());
                    }
                    cursor = next;
                    if cursor.is_none() {
                        break;
                    }
                }
                assert!(
                    cursor.is_none(),
                    "case {case:?} at page size {page_size}: the enumeration must end, got a \
                     cursor after {seen:?}"
                );
                assert_eq!(
                    seen, expected,
                    "case {case:?} at page size {page_size}: expected {expected:?} in order, \
                     got {seen:?}"
                );
            }

            // The region a page is asked for is the only inbox it reports, and
            // a read leaves every record where it was.
            let other: Vec<String> = state
                .received_invitation_page(
                    OTHER_REGION,
                    None,
                    MAX_RECEIVED_INVITATION_PAGE_SIZE,
                )
                .0
                .iter()
                .map(|invitation| invitation.account_id.clone())
                .collect();
            let mut expected_elsewhere: Vec<String> =
                elsewhere.iter().map(|(sender, _)| sender.clone()).collect();
            expected_elsewhere.sort();
            assert_eq!(
                other, expected_elsewhere,
                "case {case:?}: another region enumerates its own inbox, got {other:?}"
            );
            assert_eq!(
                held_in(&state, REGION).len(),
                expected.len(),
                "case {case:?}: reading the pages must leave the inbox as it was"
            );
        }
    }

    /// A cursor names a position in the order the inbox holds its records, so
    /// a page resumed from one starts just past that record — including a
    /// cursor naming an account the inbox holds no record for, which is the
    /// position that account would occupy.
    #[test]
    fn a_cursor_names_a_position_in_the_order() {
        let now = instant();
        let mut state = ComAmazonawsMacie2Macie2State::default();
        for sender in ["111111111111", "222222222222", "333333333333"] {
            hold(
                &mut state,
                REGION,
                sender,
                INVITATION_SENT_RELATIONSHIP_STATUS,
                now,
            );
        }
        for (case, cursor, expected) in [
            (
                "no cursor",
                None,
                vec!["111111111111", "222222222222", "333333333333"],
            ),
            (
                "the first record",
                Some("111111111111"),
                vec!["222222222222", "333333333333"],
            ),
            ("the last record", Some("333333333333"), vec![]),
            (
                "an account the inbox holds none for, between two it does",
                Some("111111111112"),
                vec!["222222222222", "333333333333"],
            ),
            (
                "an account past every record",
                Some("999999999999"),
                vec![],
            ),
        ] {
            let (page, next) = state.received_invitation_page(
                REGION,
                cursor,
                MAX_RECEIVED_INVITATION_PAGE_SIZE,
            );
            let accounts: Vec<&str> = page
                .iter()
                .map(|invitation| invitation.account_id.as_str())
                .collect();
            assert_eq!(
                accounts, expected,
                "case {case:?}: expected {expected:?} past the cursor, got {accounts:?}"
            );
            assert!(
                next.is_none(),
                "case {case:?}: the whole remainder fits one page, got {next:?}"
            );
        }
    }
}
