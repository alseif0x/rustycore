use super::*;

#[test]
fn composition_guard_rejects_a_reordered_authority_list() {
    let mut reordered = actual_mounts();
    let authority = authority_index(&reordered);
    reordered[authority].source = mutate_fixture(
        &reordered[authority].source,
        "    wow_world_inventory::register_bank_handlers_like_cpp::<\n        WorldSession,\n        SessionHandlerCatalogsLikeCpp,\n    >(&mut builder)?;\n    wow_world_social::register_social_inspect_handlers_like_cpp::<\n        WorldSession,\n        SessionHandlerCatalogsLikeCpp,\n    >(&mut builder)?;",
        "    wow_world_social::register_social_inspect_handlers_like_cpp::<\n        WorldSession,\n        SessionHandlerCatalogsLikeCpp,\n    >(&mut builder)?;\n    wow_world_inventory::register_bank_handlers_like_cpp::<\n        WorldSession,\n        SessionHandlerCatalogsLikeCpp,\n    >(&mut builder)?;",
    );
    assert_rejected(&reordered, "reordered authority registrar list");
}

#[test]
fn composition_guard_rejects_missing_aliased_and_wrong_equipment_set_use_calls() {
    let mut missing = actual_mounts();
    let authority = authority_index(&missing);
    missing[authority].source = mutate_fixture(
        &missing[authority].source,
        "register_equipment_set_use_handler_like_cpp",
        "unowned_equipment_set_use_handler_like_cpp",
    );
    assert_rejected(&missing, "missing authority EquipmentSetUse registrar");

    let mut broken_fixture = actual_mounts();
    // Index 1 is the session registry mount, which holds only the delegating
    // fixture table: the delegation target is the mutation to reject.
    broken_fixture[1].source = mutate_fixture(
        &broken_fixture[1].source,
        "crate::handler_composition::compose_packet_handlers_like_cpp()",
        "crate::handler_composition::unowned_dispatch_table()",
    );
    assert_rejected(
        &broken_fixture,
        "fixture dispatch builder that no longer delegates to the authority",
    );

    let mut aliased = actual_mounts();
    let authority = authority_index(&aliased);
    aliased[authority].source = mutate_fixture(
        &mutate_fixture(
            &aliased[authority].source,
            "wow_world_inventory::register_equipment_set_use_handler_like_cpp",
            "inventory_alias::register_equipment_set_use_handler_like_cpp",
        ),
        "use std::sync::Arc;",
        "use std::sync::Arc;\nuse wow_world_inventory as inventory_alias;",
    );
    assert_rejected(&aliased, "aliased Inventory EquipmentSetUse registrar");

    let mut wrong_owner = actual_mounts();
    let authority = authority_index(&wrong_owner);
    wrong_owner[authority].source = mutate_fixture(
        &wrong_owner[authority].source,
        "wow_world_inventory::register_equipment_set_use_handler_like_cpp",
        "wow_world_instances::register_instance_handlers_like_cpp",
    );
    assert_rejected(
        &wrong_owner,
        "EquipmentSetUse call substituted with another registrar",
    );

    let mut missing_facade = actual_mounts();
    let inventory_root = missing_facade
        .iter_mut()
        .find(|mount| {
            mount.package == EQUIPMENT_SET_USE_REGISTRAR.package
                && mount
                    .source_path
                    .ends_with("crates/wow-world-inventory/src/lib.rs")
        })
        .expect("Inventory root source mount exists");
    let missing_export = "register_equipment_set_use_handler_like_cpp,";
    assert_eq!(inventory_root.source.matches(missing_export).count(), 1);
    let original_root = inventory_root.source.clone();
    inventory_root.source = inventory_root.source.replace(missing_export, "");
    assert_ne!(inventory_root.source, original_root);
    println!(
        "MISSING FACADE OUTCOME: {:?}",
        validate_composition_mounts(&missing_facade)
    );
    assert_rejected(
        &missing_facade,
        "missing EquipmentSetUse root facade export",
    );

    let mut aliased_facade = actual_mounts();
    let inventory_root = aliased_facade
        .iter_mut()
        .find(|mount| {
            mount.package == EQUIPMENT_SET_USE_REGISTRAR.package
                && mount
                    .source_path
                    .ends_with("crates/wow-world-inventory/src/lib.rs")
        })
        .expect("Inventory root source mount exists");
    let original_root = inventory_root.source.clone();
    inventory_root.source = inventory_root.source.replace(
        "register_equipment_set_use_handler_like_cpp,",
        "register_equipment_set_use_handler_like_cpp as register_use_handler,",
    );
    assert_ne!(inventory_root.source, original_root);
    assert_rejected(
        &aliased_facade,
        "aliased EquipmentSetUse root facade export",
    );
}

#[test]
fn composition_guard_rejects_missing_duplicate_nested_and_aliased_domain_calls() {
    // #1360 retired the legacy drain: reintroducing its call is rejected.
    let mut reintroduced_legacy = actual_mounts();
    let authority = authority_index(&reintroduced_legacy);
    reintroduced_legacy[authority].source = mutate_fixture(
        &reintroduced_legacy[authority].source,
        "    Ok(Arc::new(builder.build()))",
        "    register_remaining_handlers_like_cpp(&mut builder)?;\n    Ok(Arc::new(builder.build()))",
    );
    assert_rejected(&reintroduced_legacy, "reintroduced legacy authority call");

    let mut duplicate = actual_mounts();
    let authority = authority_index(&duplicate);
    duplicate[authority].source = mutate_fixture(
        &duplicate[authority].source,
        "    Ok(Arc::new(builder.build()))",
        "    wow_world_inventory::register_inventory_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>(&mut builder)?;\n    Ok(Arc::new(builder.build()))",
    );
    assert_rejected(&duplicate, "duplicate domain registration");

    let call = "    wow_world_inventory::register_inventory_handlers_like_cpp::<\n        WorldSession,\n        SessionHandlerCatalogsLikeCpp,\n    >(&mut builder)?;";
    let mut nested = actual_mounts();
    let authority = authority_index(&nested);
    nested[authority].source = mutate_fixture(
        &nested[authority].source,
        call,
        "    if true {\n        wow_world_inventory::register_inventory_handlers_like_cpp::<\n            WorldSession,\n            SessionHandlerCatalogsLikeCpp,\n        >(&mut builder)?;\n    }",
    );
    assert_rejected(&nested, "conditional/nested registration");

    let mut aliased = actual_mounts();
    let authority = authority_index(&aliased);
    aliased[authority].source = mutate_fixture(
        &mutate_fixture(
            &aliased[authority].source,
            "use std::sync::Arc;",
            "use std::sync::Arc;\nuse wow_world_inventory as inventory_owner;",
        ),
        "wow_world_inventory::register_inventory_handlers_like_cpp::<",
        "inventory_owner::register_inventory_handlers_like_cpp::<",
    );
    assert_rejected(&aliased, "alternate registrar alias");

    let mut shadowed_package = actual_mounts();
    let authority = authority_index(&shadowed_package);
    shadowed_package[authority].source = format!(
        "mod wow_world_application {{}}\n{}",
        shadowed_package[authority].source
    );
    assert_rejected(
        &shadowed_package,
        "locally shadowed Application package path",
    );
}

#[test]
fn composition_guard_rejects_wrong_mount_and_aliased_legacy_import() {
    let mut wrong_module = actual_mounts();
    let authority = authority_index(&wrong_module);
    wrong_module[authority].contexts = BTreeSet::from([SourceMountContext {
        logical_module_path: "crate::handlers::other".to_owned(),
        cfg: Vec::new(),
        production_possible: true,
        test_possible: true,
    }]);
    assert_rejected(&wrong_module, "authority mounted outside its owner");

    let mut aliased_legacy = actual_mounts();
    let authority = authority_index(&aliased_legacy);
    aliased_legacy[authority].source = mutate_fixture(
        &aliased_legacy[authority].source,
        "use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};",
        "use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};\nuse wow_world::session::registry::register_remaining_handlers_like_cpp as register_legacy_handlers;",
    );
    aliased_legacy[authority].source = mutate_fixture(
        &aliased_legacy[authority].source,
        "    Ok(Arc::new(builder.build()))",
        "    register_legacy_handlers(&mut builder)?;\n    Ok(Arc::new(builder.build()))",
    );
    assert_rejected(
        &aliased_legacy,
        "aliased legacy registrar import in the ordered authority",
    );
}

#[test]
fn composition_guard_rejects_the_ordered_list_back_in_the_session_tree() {
    let mut relocated = actual_mounts();
    let authority = authority_index(&relocated);
    let authority_source = relocated[authority].source.clone();
    // Index 1 is the session registry mount: the ordered registrar list must not
    // move back into the audited session tree.
    relocated[1].source = authority_source;
    let error = validate_composition_mounts(&relocated)
        .expect_err("the ordered registrar list must not live in the session tree");
    assert!(error.contains("outside the ordered authority"), "{error}");
}

#[test]
fn composition_guard_rejects_fixture_gate_changes_and_inexact_facades() {
    let mut ungated_fixture = actual_mounts();
    // Index 1 is the session registry mount that owns the fixture dispatch table.
    ungated_fixture[1].source = mutate_fixture(
        &ungated_fixture[1].source,
        "#[cfg(any(test, feature = \"test-fixtures\"))]\n#[must_use]\npub fn build_dispatch_table",
        "#[must_use]\npub fn build_dispatch_table",
    );
    assert_rejected(&ungated_fixture, "missing test-fixtures gate");

    let mut altered_expect = actual_mounts();
    // Index 1 is the session registry mount that owns the fixture dispatch table.
    altered_expect[1].source = mutate_fixture(
        &altered_expect[1].source,
        "invalid duplicate packet handler composition",
        "duplicate handler",
    );
    assert_rejected(&altered_expect, "changed fixture expect contract");

    let mut missing_root_facade = actual_mounts();
    // rustfmt wrapped this export onto its own line, so the mutation has to
    // match the formatted layout to remove anything.
    missing_root_facade[2].source = mutate_fixture(
        &missing_root_facade[2].source,
        "    register_inventory_handlers_like_cpp,\n",
        "",
    );
    assert_rejected(&missing_root_facade, "missing root facade export");

    let mut aliased_handler_facade = actual_mounts();
    aliased_handler_facade[3].source = mutate_fixture(
        &aliased_handler_facade[3].source,
        "    register_inventory_handlers_like_cpp,\n",
        "    register_inventory_handlers_like_cpp as register_handlers,\n",
    );
    assert_rejected(&aliased_handler_facade, "aliased handlers facade export");

    let mut extra_handler_glob = actual_mounts();
    extra_handler_glob[3].source = mutate_fixture(
        &extra_handler_glob[3].source,
        "    register_inventory_handlers_like_cpp,\n};",
        "    register_inventory_handlers_like_cpp,\n    *,\n};",
    );
    assert_rejected(&extra_handler_glob, "extra glob in handlers facade");

    let mut extra_handler_alias = actual_mounts();
    extra_handler_alias[3].source = mutate_fixture(
        &extra_handler_alias[3].source,
        "    register_inventory_handlers_like_cpp,\n};",
        "    register_inventory_handlers_like_cpp,\n    EquipmentSetsSaveCxLikeCpp as SaveCx,\n};",
    );
    assert_rejected(&extra_handler_alias, "extra alias in handlers facade");

    let mut missing_instances_root_facade = actual_mounts();
    // The Instances root facade (index 8) lists this export on the same line as
    // the next one, so the mutation has to match the real formatting to remove anything.
    missing_instances_root_facade[8].source = mutate_fixture(
        &missing_instances_root_facade[8].source,
        "    register_instance_handlers_like_cpp, reset_represented_instances_like_cpp,\n",
        "    reset_represented_instances_like_cpp,\n",
    );
    assert_rejected(
        &missing_instances_root_facade,
        "missing Instances root facade export",
    );

    let mut aliased_instances_module_facade = actual_mounts();
    aliased_instances_module_facade[6].source = mutate_fixture(
        &aliased_instances_module_facade[6].source,
        "pub use registration::register_instance_handlers_like_cpp;",
        "pub use registration::register_instance_handlers_like_cpp as register_handlers;",
    );
    assert_rejected(
        &aliased_instances_module_facade,
        "aliased Instances registration facade",
    );
}

#[test]
fn composition_guard_derives_two_owner_call_set_and_rejects_partial_or_alternate_calls() {
    let contracts = DIRECT_REGISTRAR_CONTRACTS;
    let actual = actual_mounts();
    validate_composition_mounts_with_contracts(&actual, contracts).expect(
        "both source-analyzed finite owners are composed in production and fixture builders",
    );

    let mut missing = actual_mounts();
    let authority = authority_index(&missing);
    missing[authority].source = mutate_fixture(
        &missing[authority].source,
        "wow_world_instances::register_instance_handlers_like_cpp",
        "wow_world_instances::unowned_instance_registration",
    );
    assert!(validate_composition_mounts_with_contracts(&missing, contracts).is_err());

    let mut duplicated = actual_mounts();
    let authority = authority_index(&duplicated);
    duplicated[authority].source = mutate_fixture(
        &duplicated[authority].source,
        "    Ok(Arc::new(builder.build()))",
        "    wow_world_inventory::register_inventory_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>(&mut builder)?;\n    Ok(Arc::new(builder.build()))",
    );
    assert!(validate_composition_mounts_with_contracts(&duplicated, contracts).is_err());

    let mut aliased = actual_mounts();
    let authority = authority_index(&aliased);
    aliased[authority].source = mutate_fixture(
        &mutate_fixture(
            &aliased[authority].source,
            "wow_world_instances::register_instance_handlers_like_cpp",
            "instances_alias::register_instance_handlers_like_cpp",
        ),
        "use std::sync::Arc;",
        "use std::sync::Arc;\nuse wow_world_instances as instances_alias;",
    );
    assert!(validate_composition_mounts_with_contracts(&aliased, contracts).is_err());

    let mut outside_composer = actual_mounts();
    outside_composer.push(mount(
        "wow-world-instances",
        "crate::handlers::other",
        "crates/wow-world-instances/src/handlers/other.rs",
        "fn extra() { let _ = wow_world_instances::register_instance_handlers_like_cpp::<WorldSession, SessionHandlerCatalogsLikeCpp>; }",
    ));
    assert!(validate_composition_mounts_with_contracts(&outside_composer, contracts).is_err());

    let mut wrong_type_arguments = actual_mounts();
    let authority = authority_index(&wrong_type_arguments);
    wrong_type_arguments[authority].source = mutate_fixture(
        &wrong_type_arguments[authority].source,
        "WorldSession,",
        "OtherSession,",
    );
    assert!(validate_composition_mounts_with_contracts(&wrong_type_arguments, contracts).is_err());

    let mut conditional_owner_mount = actual_mounts();
    let owner_source = conditional_owner_mount
        .iter_mut()
        .find(|mount| {
            mount.package == "wow-world-instances"
                && mount.source_path.ends_with("handlers/registration.rs")
        })
        .expect("Instances registrar mount exists");
    owner_source.contexts = BTreeSet::from([SourceMountContext {
        logical_module_path: "crate::handlers::registration".to_owned(),
        cfg: vec!["test".to_owned()],
        production_possible: true,
        test_possible: true,
    }]);
    assert!(
        validate_composition_mounts_with_contracts(&conditional_owner_mount, contracts).is_err()
    );

    let mut conditional_root = actual_mounts();
    let app_root = conditional_root
        .iter_mut()
        .find(|mount| {
            mount.package == "wow-world-application" && mount.source_path.ends_with("lib.rs")
        })
        .expect("Application root source mount exists");
    app_root.contexts = BTreeSet::from([SourceMountContext {
        logical_module_path: "crate".to_owned(),
        cfg: vec!["feature = application-fixtures".to_owned()],
        production_possible: true,
        test_possible: true,
    }]);
    assert!(validate_composition_mounts_with_contracts(&conditional_root, contracts).is_err());

    let mut missing_registrar_source = actual_mounts();
    missing_registrar_source.retain(|mount| {
        !(mount.package == "wow-world-instances"
            && mount.source_path.ends_with("handlers/registration.rs"))
    });
    assert!(
        validate_composition_mounts_with_contracts(&missing_registrar_source, contracts).is_err()
    );

    let extra_owner_facades: &[RegistrarFacadeContract] = &[RegistrarFacadeContract {
        module: "crate",
        child: "handlers",
        exports: &["register_unconfigured_handlers_like_cpp"],
    }];
    let extra_owner = DirectRegistrarContract {
        owner: "SyntheticExtraOwner",
        package: "synthetic-extra-owner",
        module: "crate::handlers",
        registrar: "register_unconfigured_handlers_like_cpp",
        host_trait: "SyntheticExtraHostLikeCpp",
        production_type_args: &["WorldSession", "SessionHandlerCatalogsLikeCpp"],
        facades: extra_owner_facades,
    };
    let mut extra_configured_owner = actual_mounts();
    extra_configured_owner.push(mount(
        "synthetic-extra-owner",
        "crate",
        "synthetic-extra-owner/src/lib.rs",
        "pub use handlers::register_unconfigured_handlers_like_cpp;",
    ));
    assert!(
        validate_composition_mounts_with_contracts(
            &extra_configured_owner,
            &[INVENTORY_REGISTRAR, INSTANCES_REGISTRAR, extra_owner],
        )
        .is_err()
    );

    assert!(
        validate_composition_mounts_with_contracts(&actual, &[INVENTORY_REGISTRAR],).is_err(),
        "a configured set missing an actual owner is rejected"
    );
}
