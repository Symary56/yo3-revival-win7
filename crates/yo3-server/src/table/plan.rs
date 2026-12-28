//! Who sits where at a duel's table: two teams of two seats, 0 and 1 a team (its leader, its partner), 2 and 3 the other.
//! A duel of one against one leaves both partners' seats empty.

/// Who a seat is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagSeat {
    Player { id: u32, name: String },
    /// The computer, as one of the game's characters.
    Computer { npc: u32, name: String },
    /// Nobody: the other of the team plays alone, every turn of it (against two, with twice the LP).
    Nobody,
}

impl TagSeat {
    pub fn player(&self) -> Option<u32> {
        match self { TagSeat::Player { id, .. } => Some(*id), _ => None }
    }

    pub fn name(&self) -> &str {
        match self { TagSeat::Player { name, .. } | TagSeat::Computer { name, .. } => name, TagSeat::Nobody => "" }
    }
}

/// The four seats of a duel, each team's leader first. A leader's seat always has a duelist; a partner's may be
/// [`TagSeat::Nobody`]'s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagPlan {
    pub seats: [TagSeat; 4],
    /// Partners see each other's hand and Extra Deck, the lobby's host's choice.
    pub partner_cards: bool,
}

/// The player id of a seat for whoever comes: a duel between two players seats them in the order they connect.
const ANYONE: u32 = 0;

impl TagPlan {
    /// One duelist against another, each alone.
    pub fn one_against_one(a: TagSeat, b: TagSeat) -> TagPlan {
        TagPlan { seats: [a, TagSeat::Nobody, b, TagSeat::Nobody], partner_cards: true }
    }

    /// Two players, seated as they come.
    pub fn whoever_comes() -> TagPlan {
        let open = || TagSeat::Player { id: ANYONE, name: String::new() };
        TagPlan::one_against_one(open(), open())
    }

    /// The seat `player` takes when they come: theirs, else the first one for whoever comes.
    pub fn seat_for(&self, player: u32) -> Option<usize> {
        self.seat_of(player).or_else(|| self.seat_of(ANYONE))
    }

    pub fn seat_of(&self, player: u32) -> Option<usize> {
        self.seats.iter().position(|s| s.player() == Some(player))
    }

    pub fn players(&self) -> Vec<u32> {
        self.seats.iter().filter_map(TagSeat::player).collect()
    }

    /// Whether any team has a partner: a tag duel.
    pub fn is_tag(&self) -> bool {
        self.seats[1] != TagSeat::Nobody || self.seats[3] != TagSeat::Nobody
    }

    /// Whether a team is one duelist against two.
    pub fn alone(&self, team: usize) -> bool {
        self.seats[team * 2 + 1] == TagSeat::Nobody && self.seats[(1 - team) * 2 + 1] != TagSeat::Nobody
    }

    /// A team's LP at the start when each duel starts with `lp`: twice for one against two.
    pub fn lp(&self, team: usize, lp: u32) -> u32 {
        if self.alone(team) && i64::from(lp) < crate::wire::INFINITY_FROM { lp * 2 } else { lp }
    }

    /// A player's partner, when a person.
    pub fn partner(&self, player: u32) -> Option<u32> {
        self.seats[self.seat_of(player)? ^ 1].player()
    }

    /// The people on the other team.
    pub fn opponents(&self, player: u32) -> Vec<u32> {
        let Some(seat) = self.seat_of(player) else { return vec![] };
        let other = (1 - seat / 2) * 2;
        self.seats[other..other + 2].iter().filter_map(TagSeat::player).collect()
    }
}
