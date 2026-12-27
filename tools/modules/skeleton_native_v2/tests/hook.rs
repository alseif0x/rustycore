//! Focused conformance tests for Source API 2 hooks, XP policy, and config validation.

use std::collections::BTreeMap;

use wow_module_api::{
    ModuleConfig, ModuleConfigValue, ModuleId, ModuleRegistry, ObjectGuid,
    PlayerLevelChangedSnapshot, PlayerLoginSnapshot, XpGainSnapshot, XpGainSource,
};

fn config(pairs: &[(&str, ModuleConfigValue)]) -> ModuleConfig {
    ModuleConfig::new(
        &ModuleId::new("__MODULE_ID__").expect("valid id"),
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
    )
}

#[test]
fn greets_on_first_login_scales_xp_and_notifies_level_up() {
    let mut registry = ModuleRegistry::new();
    __MODULE_CRATE__::register(
        &mut registry,
        config(&[
            ("enabled", ModuleConfigValue::Bool(true)),
            ("welcome_text", ModuleConfigValue::Text("hello v2".to_owned())),
            ("xp_percent", ModuleConfigValue::Integer(150)),
        ]),
    )
    .expect("registration");

    let login = PlayerLoginSnapshot {
        guid: ObjectGuid::create_player(1, 1),
        name: "Tester".to_owned(),
        race: 1,
        class: 1,
        level: 1,
        map_id: 0,
        first_login: true,
    };
    let effects = registry.dispatch_player_login(&login).expect("valid");
    assert_eq!(effects.len(), 1);

    let xp = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid: ObjectGuid::create_player(1, 1),
            level: 1,
            base_xp: 100,
            source: XpGainSource::Kill,
        })
        .expect("xp policy");
    assert_eq!(xp.final_xp, 150);

    let level_outcome = registry.dispatch_player_level_changed(&PlayerLevelChangedSnapshot::new(
        ObjectGuid::create_player(1, 1),
        1,
        2,
    ));
    assert!(level_outcome.disabled.is_empty());
    let level_effects = level_outcome.effects.expect("level changed");
    assert_eq!(level_effects.len(), 1);
}

#[test]
fn invalid_xp_percent_or_unknown_key_refuses_registration() {
    for bad in [
        vec![
            ("welcome_text", ModuleConfigValue::Text("ok".to_owned())),
            ("xp_percent", ModuleConfigValue::Integer(0)),
        ],
        vec![
            ("welcome_text", ModuleConfigValue::Text("ok".to_owned())),
            ("unknown_key", ModuleConfigValue::Bool(true)),
        ],
    ] {
        let mut registry = ModuleRegistry::new();
        assert!(__MODULE_CRATE__::register(&mut registry, config(&bad)).is_err());
        assert!(registry.is_empty());
    }
}
