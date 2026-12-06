//! Production-linked #486 regressions: `CMSG_QUERY_PLAYER_NAMES` cross-account
//! connected target identity, `CHAR_SEL_CHARACTER_DECLINEDNAMES` login gate,
//! `Player::GetNativeGender`, and unconditional `IsDeleted` from cache.

use super::*;
use wow_constants::Gender;
use wow_core::guid::HighGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::query::{
    NameCacheLookupResult, PlayerGuidLookupData, QueryPlayerNames, QueryPlayerNamesResponse,
};
use wow_world::session::directory::PlayerRegistry;
use wow_world_character::{CharacterLoginHostLikeCpp, CharacterQueryHandlerCxLikeCpp};
use wow_world_core::session::{ObjectMgrCatalogsLikeCpp, SessionHubHostLikeCpp};
use wow_world_inventory::BattlePetSessionHostLikeCpp;

struct DeclinedNamesLoginPort {
    inner: Arc<LoginPort>,
    declined_names: Option<[String; 5]>,
    declined_names_requested: AtomicBool,
}

impl PlayerLifecyclePortLikeCpp for DeclinedNamesLoginPort {
    fn mark_offline_like_cpp<'a>(
        &'a self,
        mark: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.mark_offline_like_cpp(mark)
    }

    fn persist_homebind_like_cpp<'a>(
        &'a self,
        request: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_homebind_like_cpp(request)
    }

    fn clear_buyback_like_cpp<'a>(
        &'a self,
        request: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.clear_buyback_like_cpp(request)
    }

    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        request: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        self.inner.persist_money_transaction_like_cpp(request)
    }

    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        request: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        self.inner.persist_bank_slot_purchase_like_cpp(request)
    }

    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        request: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        self.inner.load_uncage_item_state_like_cpp(request)
    }

    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        request: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_durability_repair_like_cpp(request)
    }

    fn persist_money_write_like_cpp<'a>(
        &'a self,
        request: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_money_write_like_cpp(request)
    }

    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        request: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_currency_save_like_cpp(request)
    }

    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        request: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_talent_reset_like_cpp(request)
    }

    fn persist_xp_like_cpp<'a>(
        &'a self,
        request: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_xp_like_cpp(request)
    }

    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        request: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.refresh_realm_character_count_like_cpp(request)
    }

    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        self.inner.load_initial_world_states_like_cpp()
    }

    fn load_login_transports_like_cpp<'a>(
        &'a self,
        request: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        self.inner.load_login_transports_like_cpp(request)
    }

    fn load_account_collection_like_cpp<'a>(
        &'a self,
        request: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        self.inner.load_account_collection_like_cpp(request)
    }

    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        request: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.persist_login_item_repairs_like_cpp(request)
    }

    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        player_guid: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        self.inner.reset_login_pet_talents_like_cpp(player_guid)
    }

    fn mark_player_online_like_cpp<'a>(
        &'a self,
        request: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.mark_player_online_like_cpp(request)
    }

    fn save_account_collection_like_cpp<'a>(
        &'a self,
        request: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.inner.save_account_collection_like_cpp(request)
    }

    fn save_character_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        self.inner.save_character_like_cpp(request)
    }

    fn load_character_base_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        self.inner.load_character_base_like_cpp(request)
    }

    fn load_login_admission_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        self.inner.load_login_admission_like_cpp(request)
    }

    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        if let PlayerLoginAuxiliaryLoadRequestLikeCpp::DeclinedNames { .. } = request {
            self.declined_names_requested.store(true, Ordering::SeqCst);
            let row = self
                .declined_names
                .clone()
                .map(|names| PlayerDeclinedNamesLoadRowLikeCpp { names });
            return Box::pin(async move {
                PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                    PlayerLoginAuxiliaryLoadedLikeCpp::DeclinedNames(row),
                )
            });
        }
        self.inner.load_login_auxiliary_like_cpp(request)
    }
}

struct StaticNameQueryPort {
    row: PlayerNameQueryRowLikeCpp,
}

impl PlayerNameQueryPersistencePortLikeCpp for StaticNameQueryPort {
    fn load_player_name_like_cpp<'a>(
        &'a self,
        _request: PlayerNameQueryRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerNameQueryOutcomeLikeCpp> {
        let row = self.row.clone();
        Box::pin(async move { PlayerNameQueryOutcomeLikeCpp::Found(row) })
    }
}

#[tokio::test]
async fn production_login_gates_declined_names_load_on_config_like_cpp() {
    let guid = ObjectGuid::create_player(1, 42);
    let registry = Arc::new(PlayerRegistry::new());
    let mut fx = module_hook::fixture();
    let wrapped = Arc::new(DeclinedNamesLoginPort {
        inner: Arc::clone(&fx.port),
        declined_names: Some([
            "Gen".into(),
            "Dat".into(),
            "Acc".into(),
            "Ins".into(),
            "Pre".into(),
        ]),
        declined_names_requested: AtomicBool::new(false),
    });
    fx.session
        .set_player_lifecycle_port_like_cpp(wrapped.clone());
    fx.session.set_player_registry(Arc::clone(&registry));

    module_hook::run_login_with_features(
        &mut fx.session,
        &fx.maps,
        SupportFeaturePolicyLikeCpp {
            declined_names_used: false,
            ..Default::default()
        },
    )
    .await;

    assert!(
        !wrapped.declined_names_requested.load(Ordering::SeqCst),
        "C++ CharacterHandler.cpp:188 skips CHAR_SEL_CHARACTER_DECLINEDNAMES when CONFIG_DECLINED_NAMES_USED is false"
    );
    let snapshot = registry
        .player_name_query_snapshot_like_cpp(guid)
        .expect("logged-in player registered in PlayerRegistry");
    assert_eq!(snapshot.declined_names, None);
}

#[tokio::test]
async fn production_cross_account_query_player_names_returns_declined_native_gender_and_is_deleted()
{
    let target_guid = ObjectGuid::create_player(1, 42);
    let registry = Arc::new(PlayerRegistry::new());
    let declined = [
        "Genitive".to_owned(),
        "Dative".to_owned(),
        "Accusative".to_owned(),
        "Instrumental".to_owned(),
        "Prepositional".to_owned(),
    ];

    let mut fx = module_hook::fixture();
    fx.session.set_battlenet_account_id(902);
    let wrapped = Arc::new(DeclinedNamesLoginPort {
        inner: Arc::clone(&fx.port),
        declined_names: Some(declined.clone()),
        declined_names_requested: AtomicBool::new(false),
    });
    fx.session
        .set_player_lifecycle_port_like_cpp(wrapped.clone());
    fx.session.set_player_registry(Arc::clone(&registry));

    module_hook::run_login_with_features(
        &mut fx.session,
        &fx.maps,
        SupportFeaturePolicyLikeCpp {
            declined_names_used: true,
            ..Default::default()
        },
    )
    .await;

    assert!(wrapped.declined_names_requested.load(Ordering::SeqCst));

    // Mutate canonical Player so unit display gender differs from native gender,
    // then re-register to verify PlayerNameQuerySnapshot projects native_sex.
    {
        let mut manager = fx.manager.lock().unwrap();
        let player = manager
            .find_map_mut(0, 0)
            .expect("login map")
            .map_mut()
            .get_typed_player_mut(target_guid)
            .expect("canonical Player");
        player.set_native_gender(Gender::Female);
        player.unit_mut().set_gender(Gender::Male);
    }
    fx.session.register_in_player_registry();

    // Second cross-account session (account=100, bnet=100) executes CMSG_QUERY_PLAYER_NAMES
    // against the shared PlayerRegistry and cache port.
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut querier = WorldSession::new(
        100,
        "querier".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        realm_tx,
        wow_world::session::registry::build_dispatch_table(),
    );
    querier.set_battlenet_account_id(100);
    querier.set_player_registry(Arc::clone(&registry));
    querier
        .lifecycle_mut()
        .set_player_name_query_persistence_port_like_cpp(Arc::new(StaticNameQueryPort {
            row: PlayerNameQueryRowLikeCpp {
                name: "StaleCache".to_owned(),
                race: 2,
                class: 8,
                sex: 0,
                level: 1,
                account_id: 1,
                battlenet_account_id: 902,
                is_deleted: true,
            },
        }));

    let object_mgr = Arc::new(ObjectMgrCatalogsLikeCpp {
        creature: Arc::default(),
        gameobject: Arc::default(),
        gameobject_quest_items: Arc::default(),
        page_text: Arc::default(),
    });
    {
        let (lifecycle, hub) = querier.split_lifecycle_mut();
        CharacterQueryHandlerCxLikeCpp::new(hub, object_mgr, lifecycle)
            .handle_query_player_names(QueryPlayerNames {
                players: vec![target_guid],
            })
            .await;
    }

    let response = realm_rx
        .try_recv()
        .expect("SMSG_QUERY_PLAYER_NAMES_RESPONSE on Realm channel");
    let expected = QueryPlayerNamesResponse {
        players: vec![NameCacheLookupResult {
            player: target_guid,
            result: 0,
            data: Some(PlayerGuidLookupData {
                name: "Bootstrap".to_owned(),
                race: 1,
                // C++ QueryPackets.cpp:181: native gender (Female=1), not display gender (Male=0).
                sex: Gender::Female as u8,
                class: 1,
                level: 1,
                guid_actual: target_guid,
                account_id: ObjectGuid::new((HighGuid::WowAccount as i64) << 58, 1),
                bnet_account_id: ObjectGuid::new((HighGuid::BNetAccount as i64) << 58, 902),
                virtual_realm_address: querier.core().virtual_realm_address(),
                // C++ QueryPackets.cpp:202: IsDeleted always comes from CharacterCache.
                is_deleted: true,
                declined_names: declined,
                ..Default::default()
            }),
        }],
    }
    .to_bytes();
    assert_eq!(response, expected);
}
