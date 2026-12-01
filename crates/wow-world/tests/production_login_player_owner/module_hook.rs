//! The `player.login` hook through the whole production login (#1445 review
//! L3): wow-world without cfg(test), a canonical MapManager, every load
//! answering empty so the login runs to its end, and a probe module.
use super::*;
use std::sync::Mutex;
use wow_module_api::{
    ModuleDescriptor, ModuleHooks, ModuleRegistry, ModuleVersion, PlayerLoginModule,
    PlayerLoginSnapshot, ScopedEffects,
};

pub(super) fn empty_auxiliary_load(
    request: PlayerLoginAuxiliaryLoadRequestLikeCpp,
) -> PersistenceFutureLikeCpp<'static, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
    use PlayerLoginAuxiliaryLoadRequestLikeCpp as Request;
    use PlayerLoginAuxiliaryLoadedLikeCpp as Loaded;
    let loaded = match request {
        Request::Mail { .. } => Loaded::Mail(vec![]),
        Request::Customizations { .. } => Loaded::Customizations(vec![]),
        Request::DeclinedNames { .. } => Loaded::DeclinedNames(None),
        Request::AchievementData { .. } => {
            Loaded::AchievementData(wow_persistence::PlayerAchievementDataLoadLikeCpp {
                completed_achievements: Vec::new(),
                loot_money_criteria_progress: None,
            })
        }
        Request::InstanceTimeRestrictions { .. } => Loaded::InstanceTimeRestrictions(vec![]),
        Request::SpellCooldowns { .. } => Loaded::SpellCooldowns(vec![]),
        Request::SpellCharges { .. } => Loaded::SpellCharges(vec![]),
        Request::TraitEntries { .. } => Loaded::TraitEntries(vec![]),
        Request::TraitConfigs { .. } => Loaded::TraitConfigs(vec![]),
        Request::PetStable { .. } => Loaded::PetStable(vec![]),
        Request::PetAuras { .. } => Loaded::PetAuras(vec![]),
        Request::PetAuraEffects { .. } => Loaded::PetAuraEffects(vec![]),
        Request::PetSpells { .. } => Loaded::PetSpells(vec![]),
        Request::PetSpellCooldowns { .. } => Loaded::PetSpellCooldowns(vec![]),
        Request::PetSpellCharges { .. } => Loaded::PetSpellCharges(vec![]),
        Request::PetDeclinedNames { .. } => Loaded::PetDeclinedNames(vec![]),
        Request::GroupMembership { .. } => Loaded::GroupMembership(vec![]),
        Request::EquipmentSets { .. } => Loaded::EquipmentSets(vec![]),
        Request::TransmogOutfits { .. } => Loaded::TransmogOutfits(vec![]),
        Request::CufProfiles { .. } => Loaded::CufProfiles(vec![]),
        Request::Currencies { .. } => Loaded::Currencies(vec![]),
        Request::Spells { .. } => Loaded::Spells(vec![]),
        Request::SpellFavorites { .. } => Loaded::SpellFavorites(vec![]),
        Request::Skills { .. } => Loaded::Skills(vec![]),
        Request::Talents { .. } => Loaded::Talents(vec![]),
        Request::Glyphs { .. } => Loaded::Glyphs(vec![]),
        Request::ActionButtons { .. } => Loaded::ActionButtons(vec![]),
        Request::Reputation { .. } => Loaded::Reputation(vec![]),
        Request::CharacterAuras { .. } => Loaded::CharacterAuras(vec![]),
        Request::CharacterAuraEffects { .. } => Loaded::CharacterAuraEffects(vec![]),
        Request::CorpseLocation { .. } => Loaded::CorpseLocation(None),
        Request::EquipmentInventory { .. } => Loaded::EquipmentInventory(vec![]),
        Request::BagInventory { .. } => Loaded::BagInventory(vec![]),
        Request::VoidStorage { .. } => Loaded::VoidStorage(vec![]),
    };
    Box::pin(async move { PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(loaded) })
}

/// Records the call, what the port had persisted by then, whether the
/// canonical MapManager lock was free, and greets.
struct Probe {
    port: Arc<LoginPort>,
    manager: Arc<std::sync::Mutex<wow_map::MapManager>>,
    calls: Mutex<Vec<(PlayerLoginSnapshot, Vec<&'static str>, bool)>>,
}

impl PlayerLoginModule for Probe {
    fn on_player_login(&self, snapshot: &PlayerLoginSnapshot, effects: &mut ScopedEffects<'_>) {
        let persisted = self.port.events.lock().unwrap().clone();
        let map_free = self.manager.try_lock().is_ok();
        self.calls
            .lock()
            .unwrap()
            .push((snapshot.clone(), persisted, map_free));
        effects.send_system_message_self("Welcome from the probe module.");
    }
}

pub(super) struct Fixture {
    pub(super) session: WorldSession,
    pub(super) port: Arc<LoginPort>,
    pub(super) send_rx: flume::Receiver<Vec<u8>>,
    pub(super) manager: Arc<std::sync::Mutex<wow_map::MapManager>>,
    pub(super) maps: Arc<MapStore>,
}

/// A session ready to log character 42 in through the production login.
pub(super) fn fixture() -> Fixture {
    let (_, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "fixture".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        wow_world::session::registry::build_dispatch_table(),
    );
    let guid = ObjectGuid::create_player(1, 42);
    let manager = Arc::new(std::sync::Mutex::new(wow_map::MapManager::new(300_000, 10)));
    let port = Arc::new(LoginPort {
        retain_after_save: AtomicBool::new(false),
        finalization_probe: std::sync::Mutex::new(None),
        save_probe: std::sync::Mutex::new(None),
        reached_pet_load: AtomicBool::new(false),
        reached_inventory_load: AtomicBool::new(false),
        stop_at_pet_load: false,
        manager: Arc::clone(&manager),
        full_login: AtomicBool::new(true),
        seed_self_res_spells_on_customizations_load: AtomicBool::new(false),
        unit_flags2_load_probe: std::sync::Mutex::new(None),
        events: std::sync::Mutex::new(Vec::new()),
    });
    let maps = Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]));
    session.set_map_store(Arc::clone(&maps));
    session.set_canonical_map_manager(Arc::clone(&manager));
    session.set_player_lifecycle_port_like_cpp(port.clone());
    session.set_player_loading(Some(guid));
    Fixture {
        session,
        port,
        send_rx,
        manager,
        maps,
    }
}

/// Run the production login to its end.
pub(super) async fn run_login(session: &mut WorldSession, maps: &Arc<MapStore>) {
    run_login_with_features(session, maps, SupportFeaturePolicyLikeCpp::default()).await;
}

/// Run the production login to its end with an explicit feature policy.
pub(super) async fn run_login_with_features(
    session: &mut WorldSession,
    maps: &Arc<MapStore>,
    features: SupportFeaturePolicyLikeCpp,
) {
    let maps = Arc::clone(maps);
    let bootstrap = PlayerBootstrapCatalogsLikeCpp {
        create_info: Arc::new(PlayerCreateInfoStoreLikeCpp::from_rows_like_cpp(
            [PlayerCreateInfoRowLikeCpp {
                race: 1,
                class: 1,
                create_position: PlayerCreatePositionLikeCpp {
                    map_id: 0,
                    position: Position::new(1.0, 2.0, 3.0, 0.0),
                    transport_guid: None,
                },
                create_position_npe: None,
                npe_transport_template_valid: true,
            }],
            &maps,
            |_| true,
            |_| true,
            |_| true,
        )),
        cast_spells: Arc::new(PlayerCreateInfoCastSpellStoreLikeCpp::default()),
        glyph_properties: Arc::new(wow_data::GlyphPropertiesStore::from_entries([])),
        talent_tabs: Arc::new(wow_data::TalentTabStore::from_entries([])),
        trait_node_entries: Arc::new(wow_data::trait_tree::TraitNodeEntryStore::from_entries([])),
        custom_spells: Arc::new(PlayerCreateInfoCustomSpellStoreLikeCpp::default()),
        start_all_spells: false,
        start_all_explored: false,
        start_all_reputation: false,
    };
    let creatures = CreatureSpawnCatalogsLikeCpp {
        difficulty: Arc::new(CreatureDifficultyStoreLikeCpp::default()),
        base_stats: Arc::new(CreatureBaseStatsStoreLikeCpp::default()),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        addons: Arc::new(CreatureAddonStoreLikeCpp::default()),
        equipment: Arc::new(CreatureEquipmentStoreLikeCpp::default()),
        power_types: Arc::new(PowerTypeStore::from_entries([])),
        localized_names: Arc::new(Default::default()),
    };
    let progression = ProgressionCatalogsLikeCpp {
        no_reset_talent_cost: false,
        player_xp: Arc::new(vec![0, 400]),
        exploration_base_xp: Arc::new(ExplorationBaseXpStoreLikeCpp::default()),
        exploration_xp_rate: 1.0,
        min_discovered_scaled_xp_ratio: 0,
    };
    let grid: PlayerGridLoadResolverLikeCpp =
        Arc::new(|_, _, _| PlayerGridLoadOutcomeLikeCpp::default());
    let generator = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let rest = PlayerRestRatePolicyLikeCpp::default();
    session
        .handle_continue_player_login_with_catalogs_like_cpp(
            &generator,
            &creatures,
            &bootstrap,
            &rest,
            &progression,
            &features,
            &grid,
        )
        .await;
}

fn probe_registry(probe: Arc<Probe>) -> ModuleRegistry {
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            ModuleDescriptor::new(
                "alpha.probe",
                ModuleVersion {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
                "Probe",
            )
            .unwrap(),
            ModuleHooks::new().player_login(probe),
        )
        .unwrap();
    registry
}

const GREETING: &str = "Welcome from the probe module.";

fn carries(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|window| window == text.as_bytes())
}

#[tokio::test]
async fn production_login_greets_once_after_the_online_mark_with_no_map_guard() {
    let mut fixture = fixture();
    let probe = Arc::new(Probe {
        port: Arc::clone(&fixture.port),
        manager: Arc::clone(&fixture.manager),
        calls: Mutex::new(Vec::new()),
    });
    fixture
        .session
        .install_module_hooks_like_cpp(Arc::new(probe_registry(Arc::clone(&probe))));

    run_login(&mut fixture.session, &fixture.maps).await;

    let calls = probe.calls.lock().unwrap();
    assert_eq!(calls.len(), 1, "the login hook runs exactly once");
    let (snapshot, persisted, map_free) = &calls[0];
    assert_eq!(snapshot.guid, ObjectGuid::create_player(1, 42));
    assert_eq!(snapshot.name, "Bootstrap");
    assert_eq!(
        persisted,
        &vec!["online"],
        "the module runs after the online mark persisted"
    );
    assert!(
        *map_free,
        "no canonical map guard is held during the callback"
    );

    let packets: Vec<Vec<u8>> = fixture.send_rx.try_iter().collect();
    assert!(packets.len() > 1, "the login sequence was published");
    assert!(
        carries(packets.last().unwrap(), GREETING),
        "the greeting is the last packet of the login"
    );
    assert_eq!(
        packets
            .iter()
            .filter(|bytes| carries(bytes, GREETING))
            .count(),
        1
    );
}

#[tokio::test]
async fn production_login_with_zero_modules_sends_no_greeting() {
    let mut fixture = fixture();
    run_login(&mut fixture.session, &fixture.maps).await;
    assert_eq!(*fixture.port.events.lock().unwrap(), vec!["online"]);
    let packets: Vec<Vec<u8>> = fixture.send_rx.try_iter().collect();
    assert!(!packets.is_empty());
    assert!(!packets.iter().any(|bytes| carries(bytes, GREETING)));
}

#[tokio::test]
async fn production_login_create_projects_ordered_self_res_spells() {
    let mut fixture = fixture();
    fixture
        .port
        .seed_self_res_spells_on_customizations_load
        .store(true, Ordering::SeqCst);

    run_login(&mut fixture.session, &fixture.maps).await;
    assert_eq!(*fixture.port.events.lock().unwrap(), vec!["online"]);
    assert!(
        !fixture
            .port
            .seed_self_res_spells_on_customizations_load
            .load(Ordering::SeqCst)
    );

    const SELF_RES_VALUES: [u8; 12] = [
        0xD2, 0x0B, 0, 0, // 3026
        0xB1, 0x52, 0, 0, // 21169
        0xD2, 0x0B, 0, 0, // duplicate 3026
    ];
    const SELF_RES_SIZES: [u8; 12] = [
        0, 0, 0, 0, // ConditionalTransmog.Size
        3, 0, 0, 0, // SelfResSpells.Size
        0, 0, 0, 0, // CharacterRestrictions.Size
    ];
    let packets: Vec<Vec<u8>> = fixture.send_rx.try_iter().collect();
    let self_create = packets
        .iter()
        .find(|packet| {
            packet.len() >= 2
                && u16::from_le_bytes([packet[0], packet[1]])
                    == wow_constants::ServerOpcodes::UpdateObject as u16
                && packet
                    .windows(SELF_RES_VALUES.len())
                    .any(|window| window == SELF_RES_VALUES)
        })
        .expect("login self CREATE carries the canonical self-res list");
    let explored = [0xDEAD_BEEF_1234_5678_u64, 0x0102_0304_9ABC_DEF0]
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect::<Vec<_>>();
    assert!(self_create.windows(explored.len()).any(|w| w == explored));
    assert_eq!(
        packets.iter().find(|packet| {
            packet.starts_with(&(wow_constants::ServerOpcodes::UpdateObject as u16).to_le_bytes())
        }),
        Some(self_create),
        "loading persisted exploration must not send player VALUES before Map::SendInitSelf"
    );
    assert!(
        self_create
            .windows(SELF_RES_SIZES.len())
            .any(|window| window == SELF_RES_SIZES),
        "the owner CREATE includes the SelfResSpells size slot"
    );
    assert_eq!(
        fixture
            .manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(ObjectGuid::create_player(1, 42))
            .unwrap()
            .self_res_spells()
            .to_vec(),
        vec![3026, 21169, 3026],
        "building login CREATE reads without reinitializing the canonical list"
    );
}

#[tokio::test]
async fn native_login_seeds_flags2_before_auras_and_never_restores_a_later_removal() {
    const UNRELATED: u32 = 0x8000_0000;
    for remove_at_aura_load in [false, true] {
        let mut fixture = fixture();
        *fixture.port.unit_flags2_load_probe.lock().unwrap() =
            Some((UNRELATED, remove_at_aura_load));
        run_login(&mut fixture.session, &fixture.maps).await;
        assert!(
            fixture
                .port
                .events
                .lock()
                .unwrap()
                .contains(&"flags2-before-auras")
        );
        assert_eq!(fixture.session.state(), SessionState::LoggedIn);
        let (handle, _) = fixture
            .manager
            .lock()
            .unwrap()
            .current_player_admission_like_cpp(ObjectGuid::create_player(1, 42))
            .unwrap();
        let expected = UNRELATED
            | if remove_at_aura_load {
                0
            } else {
                wow_constants::UnitFlags2::REGENERATE_POWER.bits()
            };
        assert_eq!(
            fixture
                .manager
                .lock()
                .unwrap()
                .with_player_like_cpp(handle, |player| player.unit().data().flags2),
            Some(expected)
        );
    }
}
