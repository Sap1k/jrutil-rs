//! The vehicle blocks of added trips (OVL-R148).

use std::collections::HashMap;

use jr_model::Rule;

/// Blocks of one source that link the same added trips are published as one, under the ID of the
/// first.
///
/// IDS JMK gives one chain of trips another `block_id` for every calendar. Its trips are one trip
/// each for all their days (R146), so their block has to be one too.
pub const OVL_R148: Rule = Rule {
    id: "OVL-R148",
    summary: "blocks linking the same added trips are one",
};

pub const RULES: &[Rule] = &[OVL_R148];

/// One published block.
pub struct Block<'p> {
    pub id: &'p str,
    /// One added trip (by its position in [`Blocks::of`]'s input) of each kind it links.
    pub trips: Vec<usize>,
}

pub struct Blocks<'p> {
    pub blocks: Vec<Block<'p>>,
    /// Per trip, its block.
    pub of_trip: Vec<Option<usize>>,
}

/// An added trip's block, as its source numbers it.
pub struct Blocked<'p> {
    pub source: u32,
    pub block: Option<&'p str>,
    /// Alike for trips that differ in nothing but their days and block.
    pub kind: usize,
}

impl<'p> Blocks<'p> {
    /// R148.
    pub fn of(trips: &[Blocked<'p>]) -> Self {
        let mut linked: HashMap<(u32, &str), Vec<(usize, usize)>> = HashMap::new();
        for (index, trip) in trips.iter().enumerate() {
            if let Some(block) = trip.block {
                let link = linked.entry((trip.source, block)).or_default();
                link.push((trip.kind, index));
            }
        }
        for link in linked.values_mut() {
            link.sort_unstable();
            link.dedup_by_key(|&mut (kind, _)| kind);
        }
        let mut blocks: Vec<Block<'p>> = Vec::new();
        let mut of_link: HashMap<Vec<usize>, usize> = HashMap::new();
        let of_trip = trips
            .iter()
            .map(|trip| {
                let id = trip.block?;
                let link = &linked[&(trip.source, id)];
                let kinds: Vec<usize> = link.iter().map(|&(kind, _)| kind).collect();
                Some(*of_link.entry(kinds).or_insert_with(|| {
                    blocks.push(Block {
                        id,
                        trips: link.iter().map(|&(_, index)| index).collect(),
                    });
                    blocks.len() - 1
                }))
            })
            .collect();
        Self { blocks, of_trip }
    }
}
