// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Hotfix and DB2 query-bulk handler regression tests migrated from
//! `wow-world` under `#1441` T3a onto [`LifecycleTestHost`].

use wow_constants::ServerOpcodes;
use wow_data::{
    HotfixBlobCache, HotfixId, HotfixRecord, HotfixRecordStatus, TactKeyEntry, TactKeyStore,
    hotfix_locale_mask,
};
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{DbQueryBulk, HotfixRequest};

use crate::test_host_support::LifecycleTestHost;

const TACT_KEY_TABLE_HASH_LIKE_CPP: u32 = 0xDF2F_53CF;

#[tokio::test]
async fn hotfix_request_local_db2_blob_is_not_sent_as_typed_cpp_storage() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    host.core.locale = "esES".into();
    let mut cache = HotfixBlobCache::new();
    cache.insert_blob(0x919B_E54E, 198647, vec![0xAA; 408]);
    cache.insert_hotfix_record_like_cpp(HotfixRecord {
        table_hash: 0x919B_E54E,
        record_id: 198647,
        id: HotfixId {
            push_id: 77,
            unique_id: 88,
        },
        status: HotfixRecordStatus::Valid,
        available_locales_mask: hotfix_locale_mask("esES"),
    });
    let tact_keys = TactKeyStore::from_entries([]);
    host.data_service_cx(&cache, &tact_keys)
        .handle_hotfix_request(HotfixRequest {
            client_build: 54261,
            data_build: 54261,
            hotfixes: vec![77],
        })
        .await;

    let bytes = send_rx.try_recv().expect("hotfix connect");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::HotfixConnect as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 1);
    assert_eq!(pkt.read_int32().unwrap(), 77);
    assert_eq!(pkt.read_uint32().unwrap(), 88);
    assert_eq!(pkt.read_uint32().unwrap(), 0x919B_E54E);
    assert_eq!(pkt.read_int32().unwrap(), 198647);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
    assert_eq!(pkt.read_bits(3).unwrap(), 3);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn hotfix_request_sql_hotfix_blob_keeps_valid_cpp_blob_path() {
    let (mut host, instance_rx, realm_rx) = LifecycleTestHost::new_with_realm_send();
    host.core.locale = "esES".into();
    let mut cache = HotfixBlobCache::new();
    cache.insert_hotfix_blob(0xAABB_CCDD, 123, vec![1, 2, 3, 4]);
    cache.insert_hotfix_record_like_cpp(HotfixRecord {
        table_hash: 0xAABB_CCDD,
        record_id: 123,
        id: HotfixId {
            push_id: 78,
            unique_id: 89,
        },
        status: HotfixRecordStatus::Valid,
        available_locales_mask: hotfix_locale_mask("esES"),
    });
    let tact_keys = TactKeyStore::from_entries([]);
    host.data_service_cx(&cache, &tact_keys)
        .handle_hotfix_request(HotfixRequest {
            client_build: 54261,
            data_build: 54261,
            hotfixes: vec![78],
        })
        .await;

    assert!(instance_rx.try_recv().is_err());
    let bytes = realm_rx
        .try_recv()
        .expect("hotfix connect on realm connection");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::HotfixConnect as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 1);
    assert_eq!(pkt.read_int32().unwrap(), 78);
    assert_eq!(pkt.read_uint32().unwrap(), 89);
    assert_eq!(pkt.read_uint32().unwrap(), 0xAABB_CCDD);
    assert_eq!(pkt.read_int32().unwrap(), 123);
    assert_eq!(pkt.read_uint32().unwrap(), 4);
    assert_eq!(pkt.read_bits(3).unwrap(), 1);
    assert_eq!(pkt.read_uint32().unwrap(), 4);
    assert_eq!(pkt.read_bytes(4).unwrap(), vec![1, 2, 3, 4]);
    assert!(realm_rx.try_recv().is_err());
}

#[tokio::test]
async fn tact_key_db_query_bulk_miss_returns_invalid_like_cpp_client_cache_fallback() {
    let (mut host, instance_rx, realm_rx) = LifecycleTestHost::new_with_realm_send();
    let hotfixes = HotfixBlobCache::new();
    let tact_keys = TactKeyStore::from_entries([]);

    host.data_service_cx(&hotfixes, &tact_keys)
        .handle_db_query_bulk(DbQueryBulk {
            table_hash: TACT_KEY_TABLE_HASH_LIKE_CPP,
            queries: vec![3909],
        })
        .await;

    let bytes = realm_rx.try_recv().expect("db reply");
    assert!(instance_rx.try_recv().is_err());
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::DbReply as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), TACT_KEY_TABLE_HASH_LIKE_CPP);
    assert_eq!(pkt.read_int32().unwrap(), 3909);
    let _timestamp = pkt.read_int32().unwrap();
    assert_eq!(pkt.read_bits(3).unwrap(), 3);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
}

#[tokio::test]
async fn tact_key_db_query_bulk_hit_returns_typed_valid_write_record_like_cpp() {
    let (mut host, instance_rx, realm_rx) = LifecycleTestHost::new_with_realm_send();
    let key = [0xA5; wow_data::TACTKEY_SIZE];
    let hotfixes = HotfixBlobCache::new();
    let tact_keys = TactKeyStore::from_entries([TactKeyEntry { id: 3909, key }]);

    host.data_service_cx(&hotfixes, &tact_keys)
        .handle_db_query_bulk(DbQueryBulk {
            table_hash: TACT_KEY_TABLE_HASH_LIKE_CPP,
            queries: vec![3909],
        })
        .await;

    let bytes = realm_rx.try_recv().expect("db reply");
    assert!(instance_rx.try_recv().is_err());
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::DbReply as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), TACT_KEY_TABLE_HASH_LIKE_CPP);
    assert_eq!(pkt.read_int32().unwrap(), 3909);
    let _timestamp = pkt.read_int32().unwrap();
    assert_eq!(pkt.read_bits(3).unwrap(), 1);
    assert_eq!(pkt.read_uint32().unwrap(), wow_data::TACTKEY_SIZE as u32);
    let data = pkt.read_bytes(wow_data::TACTKEY_SIZE).unwrap();
    assert_eq!(data, key);
}
