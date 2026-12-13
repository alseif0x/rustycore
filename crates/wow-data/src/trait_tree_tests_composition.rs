// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[test]
fn trait_index_retains_composed_definition_and_currency_source_locale_stores() {
    let defs = TraitDefinitionStore::from_entries([TraitDefinitionEntry {
        id: 77,
        override_name: "Base Name".into(),
        override_subtext: String::new(),
        override_description: "Base Desc".into(),
        spell_id: 100,
        override_icon: 0,
        overrides_spell_id: 0,
        visible_spell_id: 0,
    }]);
    let currency_sources = TraitCurrencySourceStore::from_entries([TraitCurrencySourceEntry {
        id: 88,
        requirement: "Base Req".into(),
        trait_currency_id: 1,
        amount: 5,
        quest_id: 0,
        achievement_id: 0,
        player_level: 10,
        trait_node_entry_id: 0,
        order_index: 0,
    }]);
    let def_locales = compose_trait_definition_locale_like_cpp(
        &defs,
        "esES",
        vec![TraitCatalogLocaleOverlayRowLikeCpp {
            table: TraitCatalogOverlayTableLikeCpp::TraitDefinitionLocale,
            locale: "esES".into(),
            values: vec![
                TraitCatalogOverlayValueLikeCpp::Integer(77),
                TraitCatalogOverlayValueLikeCpp::Text("Nombre ES".into()),
                TraitCatalogOverlayValueLikeCpp::Text("Sub ES".into()),
                TraitCatalogOverlayValueLikeCpp::Text("Desc ES".into()),
            ],
        }],
        Vec::new(),
    )
    .expect("valid definition locale");
    let curr_locales = compose_trait_currency_source_locale_like_cpp(
        &currency_sources,
        "esES",
        Vec::new(),
        vec![TraitCatalogLocaleOverlayRowLikeCpp {
            table: TraitCatalogOverlayTableLikeCpp::TraitCurrencySourceLocale,
            locale: "esES".into(),
            values: vec![
                TraitCatalogOverlayValueLikeCpp::Integer(88),
                TraitCatalogOverlayValueLikeCpp::Text("Req ES".into()),
            ],
        }],
    )
    .expect("valid currency source locale");

    let index = TraitTreeSkillLineIndexLikeCpp::default()
        .with_trait_locale_stores_like_cpp(def_locales, curr_locales);
    assert_eq!(
        index
            .trait_definition_locale_store_like_cpp()
            .locale_like_cpp(),
        "esES"
    );
    assert_eq!(
        index
            .trait_definition_locale_like_cpp(77)
            .map(|e| e.override_name.as_str()),
        Some("Nombre ES")
    );
    assert!(index.trait_definition_locale_like_cpp(999).is_none());
    assert_eq!(
        index
            .trait_currency_source_locale_like_cpp(88)
            .map(|e| e.requirement.as_str()),
        Some("Req ES")
    );
    assert!(index.trait_currency_source_locale_like_cpp(999).is_none());
}

#[test]
fn cross_store_trait_composition_rejects_malformed_base_or_locale_before_publication() {
    let base_defs = TraitDefinitionStore::from_entries([TraitDefinitionEntry {
        id: 50,
        override_name: "Orig".into(),
        override_subtext: String::new(),
        override_description: String::new(),
        spell_id: 10,
        override_icon: 0,
        overrides_spell_id: 0,
        visible_spell_id: 0,
    }]);
    let make_base_effect_points = || {
        TraitDefinitionEffectPointsStore::from_entries_with_table_hash_like_cpp(
            [TraitDefinitionEffectPointsEntry {
                id: 1,
                trait_definition_id: 50,
                effect_index: 0,
                operation_type: 0,
                curve_id: 100,
            }],
            0x1234,
        )
    };
    let removals = Db2HotfixRemovalStoreLikeCpp::default();

    // 1. Malformed TraitDefinitionEffectPoints hotfix row must fail before publishing.
    let bad_effect_row = TraitCatalogOverlayRowLikeCpp {
        table: TraitCatalogOverlayTableLikeCpp::TraitDefinitionEffectPoints,
        values: vec![TraitCatalogOverlayValueLikeCpp::Integer(1)], // missing columns
    };
    let mut published: Option<TraitTreeSkillLineIndexLikeCpp> = None;
    let stage = || -> anyhow::Result<TraitTreeSkillLineIndexLikeCpp> {
        let ep = make_base_effect_points().apply_trait_catalog_hotfix_like_cpp(
            vec![bad_effect_row],
            Vec::new(),
            &removals,
        )?;
        let def_loc =
            compose_trait_definition_locale_like_cpp(&base_defs, "enUS", Vec::new(), Vec::new())?;
        Ok(TraitTreeSkillLineIndexLikeCpp::default()
            .with_trait_definition_effect_points_like_cpp(&ep)
            .with_trait_locale_stores_like_cpp(def_loc, TraitCurrencySourceLocaleStore::default()))
    };
    assert!(stage().is_err());
    assert!(
        published.is_none(),
        "no partial index published on base error"
    );

    // 2. Valid base + effect points, followed by malformed locale row, must fail with no publication.
    let bad_locale_row = TraitCatalogLocaleOverlayRowLikeCpp {
        table: TraitCatalogOverlayTableLikeCpp::TraitDefinitionLocale,
        locale: "enUS".into(),
        values: vec![TraitCatalogOverlayValueLikeCpp::Integer(50)], // missing text columns
    };
    let stage_locale_fail = || -> anyhow::Result<TraitTreeSkillLineIndexLikeCpp> {
        let ep = make_base_effect_points().apply_trait_catalog_hotfix_like_cpp(
            Vec::new(),
            Vec::new(),
            &removals,
        )?;
        let def_loc = compose_trait_definition_locale_like_cpp(
            &base_defs,
            "enUS",
            vec![bad_locale_row],
            Vec::new(),
        )?;
        Ok(TraitTreeSkillLineIndexLikeCpp::default()
            .with_trait_definition_effect_points_like_cpp(&ep)
            .with_trait_locale_stores_like_cpp(def_loc, TraitCurrencySourceLocaleStore::default()))
    };
    assert!(stage_locale_fail().is_err());
    assert!(
        published.is_none(),
        "no partial index published on locale error"
    );

    // 3. Valid base + effect points + locale publishes the complete atomic index.
    let good_locale_row = TraitCatalogLocaleOverlayRowLikeCpp {
        table: TraitCatalogOverlayTableLikeCpp::TraitDefinitionLocale,
        locale: "enUS".into(),
        values: vec![
            TraitCatalogOverlayValueLikeCpp::Integer(50),
            TraitCatalogOverlayValueLikeCpp::Text("Localized".into()),
            TraitCatalogOverlayValueLikeCpp::Text(String::new()),
            TraitCatalogOverlayValueLikeCpp::Text(String::new()),
        ],
    };
    let ep = make_base_effect_points()
        .apply_trait_catalog_hotfix_like_cpp(Vec::new(), Vec::new(), &removals)
        .expect("valid effect points");
    let def_loc = compose_trait_definition_locale_like_cpp(
        &base_defs,
        "enUS",
        vec![good_locale_row],
        Vec::new(),
    )
    .expect("valid locale");
    published = Some(
        TraitTreeSkillLineIndexLikeCpp::default()
            .with_trait_definition_effect_points_like_cpp(&ep)
            .with_trait_locale_stores_like_cpp(def_loc, TraitCurrencySourceLocaleStore::default()),
    );
    let idx = published.as_ref().expect("complete atomic index published");
    assert_eq!(
        idx.trait_definition_effect_point_modifiers_like_cpp(50)
            .map(<[_]>::len),
        Some(1)
    );
    assert_eq!(
        idx.trait_definition_locale_like_cpp(50)
            .map(|e| e.override_name.as_str()),
        Some("Localized")
    );
}
