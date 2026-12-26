use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::activityfeed::PostId;

use crate::game::activity::wall::{Item, List, Payload, SenderType, Wall};

pub use crate::game::activity::wall::MAX_FEED_ITEMS as MAX_ITEMS;

pub const KIND_EXPLORE_RECORD: u32 = 8;

const NO_POST: PostId = match PostId::new(0) {
    Some(id) => id,
    None => panic!("0 is a post id"),
};

pub fn record_item(poster: u64, now: u32, drop: DropKey, board_value: u32, value: u32) -> Item {
    Item {
        post: NO_POST,
        sender: poster,
        sender_type: SenderType::NONE,
        time: now,
        flag: 0,
        payload: Payload::ExploreRecord { drop, board_value, value },
    }
}

pub fn geotag_item(collector: u64, now: u32, text: String, name: String) -> Item {
    Item {
        post: NO_POST,
        sender: collector,
        sender_type: SenderType::NONE,
        time: now,
        flag: 0,
        payload: Payload::GeotagCollected { text, collector: name },
    }
}

pub fn insert_geotag(wall: &mut Wall, item: Item) {
    wall.insert(List::Geotags, item);
}

pub fn insert_record(wall: &mut Wall, item: Item) {
    wall.insert(List::Feed, item);
}
