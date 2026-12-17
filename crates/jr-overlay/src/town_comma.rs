//! The feed evidence of the town comma (OVL-R141, THRU-R009): a feed's named, positioned stops.

use jr_formats::gtfs::Feed;
use jr_geo::towns::FeedNames;
use jr_model::Coord;

/// `feed`'s stop names with their positions, for `TownPositions::town_comma`'s third tier.
pub(crate) fn feed_names(feed: &Feed) -> FeedNames {
    FeedNames::new(feed.stops.iter().filter_map(|stop| {
        let coord = Coord::new(stop.stop_lon?, stop.stop_lat?);
        Some((stop.stop_name.as_deref()?, coord))
    }))
}
