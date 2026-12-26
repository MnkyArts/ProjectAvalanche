use super::fits;
use super::samples::{content, event, geo_id, post_id};
use crate::activityfeed::{DeleteWallPosts, GetDevWalls, PeekWhileOut, PostNotification, PostRef, TouchWallPost};
use crate::activityfeed::{WhileOut, Withdraw};
use crate::association::GetLists;
use crate::gamereporting::SubmitOfflineGameReport;
use crate::geocache::{
    AddGeoCacheRecord, DeleteGeoCache, DeleteGeoCacheRecord, GeoCacheDisplayed, GeoCacheIds, GetFriendsGeoCacheData,
    GetGeoCacheConfig, GetGeoCacheUpdates, ItemsRequest, MAX_ITEMS, MAX_RECORDS, RecordIds, SetGeoCacheData,
};
use crate::geocache::{GeoCacheCollected, GetGeoCacheData, GetUserGeoCacheData};
use crate::liveevents::{
    EndCompeting, EventRequest, JoinEvent, QueryEvent, SubscribeBrackets, SubscribeEventInfo, TimingPing,
    UnsubscribeBrackets, UnsubscribeEventInfo,
};
use crate::locker::{
    ConfirmUpload, ConfirmUploadAnswer, ContentInfo, CreateContent, CreateContentRequest, GetContentInfo,
};
use crate::locker::{GetContentInfoRequest, GhostCategory, SetOwnerGroup, SetOwnerGroupRequest};
use crate::notifications::{self, Poll, PollRequest};
use crate::stats::{GetKeyScopesMap, GetStatGroup};
use crate::util::{FetchClientConfig, SettingKey, SettingsLoadRequest, UserSettingsLoad, UserSettingsSave};
use crate::{Empty, Endpoint};

fn empty_request<E: Endpoint<Request = Empty>>() {
    fits(&Empty {}, E::MAX_REQUEST_BYTES);
}

fn empty_response<E: Endpoint<Response = Empty>>() {
    fits(&Empty {}, E::MAX_RESPONSE_BYTES);
}

fn event_request<E: Endpoint<Request = EventRequest>>() {
    fits(&EventRequest { event: event(u32::MAX) }, E::MAX_REQUEST_BYTES);
}

#[test]
fn empty_bodies_fit() {
    empty_request::<GetKeyScopesMap>();
    empty_response::<GetKeyScopesMap>();
    empty_request::<GetStatGroup>();
    empty_request::<FetchClientConfig>();
    empty_response::<UserSettingsSave>();
    empty_request::<GetLists>();
    empty_response::<SubmitOfflineGameReport>();
    empty_response::<JoinEvent>();
    empty_response::<EndCompeting>();
    empty_response::<SubscribeBrackets>();
    empty_response::<UnsubscribeBrackets>();
    empty_response::<SubscribeEventInfo>();
    empty_response::<UnsubscribeEventInfo>();
    empty_request::<PeekWhileOut>();
    empty_response::<DeleteWallPosts>();
    empty_response::<SetOwnerGroup>();
    empty_response::<PostNotification>();
    empty_request::<GetDevWalls>();
    empty_response::<TouchWallPost>();
    empty_response::<SetGeoCacheData>();
    empty_response::<AddGeoCacheRecord>();
    empty_response::<DeleteGeoCacheRecord>();
    empty_request::<GetFriendsGeoCacheData>();
    empty_response::<GeoCacheDisplayed>();
    empty_request::<GetGeoCacheUpdates>();
    empty_request::<GetGeoCacheConfig>();
}

#[test]
fn fixed_bodies_fit() {
    fits(&ConfirmUploadAnswer { content: content(i32::MAX) }, ConfirmUpload::MAX_RESPONSE_BYTES);
    for key in [SettingKey::DlcKey, SettingKey::FirstTimeFlag] {
        fits(&SettingsLoadRequest { key }, UserSettingsLoad::MAX_REQUEST_BYTES);
    }
    for category in [GhostCategory::Explore, GhostCategory::LiveEvent, GhostCategory::Developer] {
        fits(&CreateContentRequest { category, expires: i32::MAX }, CreateContent::MAX_REQUEST_BYTES);
        let get = GetContentInfoRequest { content: content(i32::MAX), category };
        fits(&get, GetContentInfo::MAX_REQUEST_BYTES);
        fits(&SetOwnerGroupRequest { content: content(i32::MAX), category }, SetOwnerGroup::MAX_REQUEST_BYTES);
        let info = ContentInfo { content: content(i32::MAX), category, size: crate::ghost::LOAD_BUFFER_BYTES as u32 };
        fits(&info, GetContentInfo::MAX_RESPONSE_BYTES);
    }
    event_request::<EndCompeting>();
    event_request::<SubscribeBrackets>();
    event_request::<UnsubscribeBrackets>();
    event_request::<SubscribeEventInfo>();
    event_request::<UnsubscribeEventInfo>();
    event_request::<TimingPing>();
    event_request::<QueryEvent>();
    let most =
        WhileOut { unk_gwin: u32::MAX, unk_gchl: u32::MAX, unk_gern: u32::MAX, unk_leea: u32::MAX, unk_gcea: u32::MAX };
    fits(&most, Withdraw::MAX_RESPONSE_BYTES);
    fits(&PostRef { post: post_id(u32::MAX - 1) }, TouchWallPost::MAX_REQUEST_BYTES);
    fits(&ItemsRequest { items: vec![u32::MAX; MAX_ITEMS] }, DeleteGeoCacheRecord::MAX_REQUEST_BYTES);
    let ids = GeoCacheIds { ids: (0..MAX_RECORDS as u64).map(|n| geo_id(u64::MAX - n)).collect() };
    fits(&RecordIds { ids: ids.ids.clone() }, GeoCacheDisplayed::MAX_REQUEST_BYTES);
    fits(&ids, DeleteGeoCache::MAX_REQUEST_BYTES);
    fits(&ids, GeoCacheCollected::MAX_RESPONSE_BYTES);
    let poll = PollRequest {
        ack: notifications::MAX_SEQ,
        connection: notifications::MAX_SEQ,
        wait_ms: notifications::MAX_WAIT_MS,
    };
    fits(&poll, Poll::MAX_REQUEST_BYTES);
    assert_eq!(GetGeoCacheData::MAX_RESPONSE_BYTES, GetUserGeoCacheData::MAX_RESPONSE_BYTES);
}
