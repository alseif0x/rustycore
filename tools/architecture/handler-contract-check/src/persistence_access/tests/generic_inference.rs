//! Regressions for generic inference.

use super::*;

#[test]
fn persistence_inventory_substitutes_generic_bound_type_arguments() {
    let dto = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::dto",
        source_path: "src/dto.rs",
        inherited_cfg: &[],
        source: r#"
                pub type Db = wow_database::CharacterDatabase;
                pub struct Holder(pub Db);
            "#,
    };
    let declaration = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::maker",
        source_path: "src/maker.rs",
        inherited_cfg: &[],
        source: r#"
                pub trait Maker<T> { fn make(&self) -> T; }
            "#,
    };
    let consumer = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::consumer",
        source_path: "src/consumer.rs",
        inherited_cfg: &[],
        source: r#"
                use crate::dto::Holder;
                fn cross_file_persistent<M: crate::maker::Maker<Holder>>(factory: &M) {
                    consume(factory.make().0.pool());
                }
                fn cross_file_where<M>(factory: &M)
                where
                    M: crate::maker::Maker<Holder>,
                {
                    consume(factory.make().0.pool());
                }
            "#,
    };

    let baseline = inventory_persistence_accesses(&[consumer, declaration, dto]).unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn cross_file_persistent"
            && row.target == PersistenceTarget::CharacterDatabase
            && row.operation == PersistenceOperation::PoolAccess
    }));
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn cross_file_where"
            && row.target == PersistenceTarget::CharacterDatabase
            && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_substitutes_turbofish_into_recorded_returns() {
    let baseline = inventory(
        r#"
                struct Factory;
                impl Factory { fn make<T>(&self) -> T { unreachable!() } }
                fn make_selected<T>() -> T { unreachable!() }
                pub struct External;
                fn persistent_method() {
                    consume(Factory.make::<wow_database::CharacterDatabase>().pool());
                }
                fn persistent_free() {
                    consume(make_selected::<wow_database::WorldDatabase>().pool());
                }
                fn persistent_unknown(external: &External) {
                    consume(external.make::<wow_database::LoginDatabase>().pool());
                }
                fn clean() {
                    consume(Factory.make::<u8>());
                }
            "#,
    )
    .unwrap();

    let pool_row = |enclosing: &str, target: PersistenceTarget| {
        baseline.accesses.iter().any(|row| {
            row.enclosing == enclosing
                && row.target == target
                && row.operation == PersistenceOperation::PoolAccess
        })
    };
    assert!(pool_row(
        "fn persistent_method",
        PersistenceTarget::CharacterDatabase
    ));
    assert!(pool_row(
        "fn persistent_free",
        PersistenceTarget::WorldDatabase
    ));
    assert!(pool_row(
        "fn persistent_unknown",
        PersistenceTarget::LoginDatabase
    ));
    assert!(
        !baseline
            .accesses
            .iter()
            .any(|row| row.enclosing == "fn clean")
    );
}

#[test]
fn persistence_inventory_instantiates_generic_container_flow() {
    let baseline = inventory(
        r#"
                struct Holder<T>(T);
                fn persistent(database: wow_database::CharacterDatabase) {
                    let holder = Holder(database);
                    send(holder);
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent"
            && row.target == PersistenceTarget::CharacterDatabase
            && row.operation == PersistenceOperation::ArgumentEscape
            && row.symbol == "send"
    }));
}

#[test]
fn persistence_inventory_substitutes_generic_trait_arguments_in_default_returns() {
    let baseline = inventory(
        r#"
                struct Holder(wow_database::CharacterDatabase);
                trait Maker<T> { fn make(&self) -> T { unreachable!() } }
                struct Factory;
                impl Maker<Holder> for Factory {}
                fn persistent(factory: &Factory) { consume(factory.make().0.pool()); }
            "#,
    )
    .unwrap();
    assert!(
        baseline
            .accesses
            .iter()
            .any(|row| row.enclosing == "fn persistent"
                && row.operation == PersistenceOperation::PoolAccess)
    );
}

#[test]
fn persistence_inventory_propagates_inferred_generic_function_arguments() {
    let baseline = inventory(
        r#"
                fn identity<T>(value: T) -> T { value }
                fn persistent(database: wow_database::CharacterDatabase) {
                    consume(identity(database).pool());
                }
            "#,
    )
    .unwrap();
    assert!(
        baseline
            .accesses
            .iter()
            .any(|row| row.enclosing == "fn persistent"
                && row.operation == PersistenceOperation::PoolAccess)
    );
}

#[test]
fn persistence_inventory_maps_inferred_generics_to_their_formal_inputs() {
    let baseline = inventory(
        r#"
                fn first<T, U>(first: T, _second: U) -> T { first }
                fn clean(database: wow_database::CharacterDatabase) {
                    consume(first(1_u8, database).pool());
                }
            "#,
    )
    .unwrap();
    assert!(!baseline.accesses.iter().any(
        |row| row.enclosing == "fn clean" && row.operation == PersistenceOperation::PoolAccess
    ));
}

#[test]
fn persistence_inventory_propagates_inferred_generic_method_arguments() {
    let baseline = inventory(
        r#"
                struct Factory;
                impl Factory { fn identity<T>(&self, value: T) -> T { value } }
                fn persistent(factory: &Factory, database: wow_database::CharacterDatabase) {
                    consume(factory.identity(database).pool());
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_aligns_inferred_generic_arguments_for_ufcs_methods() {
    let baseline = inventory(
        r#"
                struct Factory;
                impl Factory { fn identity<T>(&self, value: T) -> T { value } }
                fn persistent(factory: &Factory, database: wow_database::CharacterDatabase) {
                    consume(Factory::identity(factory, database).pool());
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_propagates_qualified_generic_function_arguments() {
    let factory = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::factory",
        source_path: "src/factory.rs",
        inherited_cfg: &[],
        source: "fn identity<T>(value: T) -> T { value }",
    };
    let consumer = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::consumer",
        source_path: "src/consumer.rs",
        inherited_cfg: &[],
        source: r#"
                fn persistent(database: wow_database::CharacterDatabase) {
                    consume(crate::factory::identity(database).pool());
                }
            "#,
    };
    let baseline = inventory_persistence_accesses(&[consumer, factory]).unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_propagates_inferred_generic_trait_method_arguments() {
    let baseline = inventory(
        r#"
                trait Identity { fn identity<T>(&self, value: T) -> T { value } }
                struct Factory;
                impl Identity for Factory {}
                fn persistent(factory: &Factory, database: wow_database::CharacterDatabase) {
                    consume(factory.identity(database).pool());
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_applies_turbofish_to_function_item_aliases() {
    let baseline = inventory(
        r#"
                struct Clean;
                impl Clean { fn pool(self) {} }
                fn make<T>() -> T { unreachable!() }
                fn persistent() {
                    let factory = make::<wow_database::CharacterDatabase>;
                    consume(factory().pool());
                }
                fn clean() {
                    let factory = make::<Clean>;
                    consume(factory().pool());
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
    assert!(!baseline.accesses.iter().any(|row| {
        row.enclosing == "fn clean" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_substitutes_associated_types_in_generic_bounds() {
    let baseline = inventory(
        r#"
                trait Maker { type Output; fn make(&self) -> Self::Output; }
                fn persistent<T: Maker<Output = wow_database::CharacterDatabase>>(value: &T) {
                    consume(value.make().pool());
                }
            "#,
    )
    .unwrap();
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_rejects_generic_persistence_in_block_local_functions() {
    let error = inventory(
        r#"
                trait HasPool { fn pool(&self); }
                fn hidden(database: wow_database::CharacterDatabase) {
                    fn use_pool<T: HasPool>(value: T) { value.pool(); }
                    use_pool(database);
                }
            "#,
    )
    .unwrap_err();
    assert!(
        error.contains("block-local function with persistence-shaped operations (pool)"),
        "{error}"
    );
}

#[test]
fn persistence_inventory_rejects_generic_module_persistence_operations() {
    let error = inventory(
        r#"
                trait HasPool { fn pool(&self); }
                fn use_pool<T: HasPool>(value: T) { value.pool(); }
                fn hidden(database: wow_database::CharacterDatabase) { use_pool(database); }
            "#,
    )
    .unwrap_err();
    assert!(
        error.contains("fn use_pool is generic and contains persistence-shaped operations (pool)"),
        "{error}"
    );
}

#[test]
fn persistence_inventory_distinguishes_generic_from_concrete_open_calls() {
    let concrete = inventory(
        r#"
                struct Wdc4Reader;
                impl Wdc4Reader { fn open(_: &str) -> Self { Self } }
                fn load<T>(path: &str) { let _ = Wdc4Reader::open(path); }
            "#,
    );
    assert!(concrete.is_ok(), "{concrete:?}");

    let error = inventory(
        r#"
                trait Opens { fn open(_: &str) -> Self; }
                fn load<T: Opens>(path: &str) { let _ = T::open(path); }
            "#,
    )
    .unwrap_err();
    assert!(error.contains("operations (open)"), "{error}");
}

#[test]
fn persistence_inventory_infers_generic_function_item_alias_arguments() {
    let baseline = inventory(
        r#"
                struct Clean;
                impl Clean { fn pool(self) {} }
                fn first<T, U>(value: T, _other: U) -> T { value }
                fn clean(database: wow_database::CharacterDatabase) {
                    let first_alias = first;
                    first_alias(Clean, database).pool();
                }
                fn persistent(database: wow_database::CharacterDatabase) {
                    let first_alias = first;
                    first_alias(database, Clean).pool();
                }
            "#,
    )
    .unwrap();
    assert!(!baseline.accesses.iter().any(|row| {
        row.enclosing == "fn clean" && row.operation == PersistenceOperation::PoolAccess
    }));
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

#[test]
fn persistence_inventory_instantiates_generic_named_type_fields() {
    let baseline = inventory(
        r#"
                struct Clean;
                impl Clean { fn pool(self) {} }
                struct Holder<T>(T);
                fn clean(holder: Holder<Clean>) { holder.0.pool(); }
                fn persistent(holder: Holder<wow_database::CharacterDatabase>) {
                    holder.0.pool();
                }
            "#,
    )
    .unwrap();
    assert!(!baseline.accesses.iter().any(|row| {
        row.enclosing == "fn clean" && row.operation == PersistenceOperation::PoolAccess
    }));
    assert!(baseline.accesses.iter().any(|row| {
        row.enclosing == "fn persistent" && row.operation == PersistenceOperation::PoolAccess
    }));
}

/// The F5 host-trait shapes from #1437: persistence-shaped names on receivers
/// the analyzer types without the function's type parameters, and a call to a
/// module-qualified workspace free function, are audited like any other call.
#[test]
fn persistence_inventory_accepts_parameter_free_receivers_in_generic_functions() {
    let result = inventory(
        r#"
                #[derive(Default)]
                pub struct Outcome { pub actions: Vec<u32> }
                impl Outcome { pub fn append(&mut self, other: Outcome) { let _ = other; } }
                pub struct Finalization;
                impl Finalization { pub fn begin(&mut self, step: u8) -> bool { step > 0 } }
                pub struct Lifecycle { finalization: Option<Finalization> }
                impl Lifecycle {
                    pub fn finalization_mut(&mut self) -> Option<&mut Finalization> {
                        self.finalization.as_mut()
                    }
                }
                pub trait Host {
                    fn read(&self) -> u32;
                    fn lifecycle_mut(&mut self) -> &mut Lifecycle;
                }
                pub mod player_cast {
                    pub fn prepare<H: super::Host>(host: &mut H) -> bool { host.read() > 0 }
                }
                pub fn apply<H: Host>(host: &mut H) -> Outcome {
                    let mut outcome = Outcome::default();
                    let mut list = Vec::new();
                    let mut more = vec![host.read()];
                    list.append(&mut more);
                    outcome.actions.append(&mut list);
                    outcome.append(Outcome::default());
                    if host.lifecycle_mut().finalization_mut().unwrap().begin(1) {}
                    if host.lifecycle_mut().finalization_mut().expect("x").begin(2) {}
                    if crate::player_cast::prepare(host) {}
                    outcome
                }
            "#,
    );
    assert!(result.is_ok(), "{result:?}");
}

/// Receivers that may still be a type parameter keep failing (#1437).
#[test]
fn persistence_inventory_rejects_parameter_dependent_receivers_in_generic_functions() {
    let rejected = |body: &str, operation: &str| {
        let source = format!(
            r#"
                pub trait HasPool {{ fn pool(&self); fn begin(&self) -> bool; }}
                pub struct Holder<T>(pub T);
                pub struct Wrapper<T> {{ pub inner: T }}
                impl<T> Wrapper<T> {{ pub fn begin(&self) -> bool {{ true }} }}
                pub trait Host {{ type Db: HasPool; fn db(&mut self) -> &mut Self::Db; }}
                pub trait Exec {{ fn execute(&self); }}
                {body}
            "#
        );
        let error = inventory(&source).unwrap_err();
        assert!(
            error.contains(&format!("persistence-shaped operations ({operation})")),
            "{body}: {error}"
        );
    };
    rejected(
        "pub fn f<T: HasPool>(value: T) { let held = Holder(value); held.0.pool(); }",
        "pool",
    );
    rejected("pub fn f<T>(value: Wrapper<T>) { value.begin(); }", "begin");
    rejected(
        "pub fn f<T: HasPool>(value: Option<T>) { value.unwrap().pool(); }",
        "pool",
    );
    rejected(
        "pub fn f<H: Host>(host: &mut H) { host.db().begin(); }",
        "begin",
    );
    rejected(
        "pub fn f<T: Exec>(value: T) { Exec::execute(&value); }",
        "execute",
    );
    rejected(
        "pub fn f<T: HasPool>(value: T) { unknown_root::prepare(value); }",
        "prepare",
    );
    rejected(
        "pub fn f<T: Exec>(value: T) { crate::Exec::execute(&value); }",
        "execute",
    );
    // F1: a projection collapses to its last segment; a same-named declared
    // struct or enum variant must not make it look parameter-free.
    rejected(
        "pub struct Db; pub fn f<H: Host>(host: &mut H) { host.db().begin(); }",
        "begin",
    );
    rejected(
        "pub enum E { Db } pub fn f<H: Host>(host: &mut H) { host.db().begin(); }",
        "begin",
    );
    // F4: argument-position `impl Trait` is an anonymous type parameter.
    rejected("pub fn f(value: impl HasPool) { value.pool(); }", "pool");
}

/// F2 (#1437): a concrete receiver's generic method is audited at its own
/// definition, so passing a generic value into it cannot hide persistence.
#[test]
fn persistence_inventory_guards_generic_impl_methods() {
    let error = inventory(
        r#"
                pub trait Exec { fn execute(&self); }
                pub struct Runner;
                impl Runner {
                    pub fn execute<D: Exec>(&self, database: D) { database.execute(); }
                }
                pub trait Host { type Db: Exec; fn db(&mut self) -> Self::Db; }
                pub fn f<H: Host>(host: &mut H, runner: &Runner) { runner.execute(host.db()); }
            "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "impl Runner::execute is generic and contains persistence-shaped operations (execute)"
        ),
        "{error}"
    );

    let error = inventory(
        r#"
                pub trait Exec { fn execute(&self); }
                pub struct Holder<T>(pub T);
                impl<T: Exec> Holder<T> {
                    pub fn run(&self) { self.0.execute(); }
                }
            "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "impl Holder < T >::run is generic and contains persistence-shaped operations (execute)"
        ),
        "{error}"
    );

    // `Self::name` reaches a function of the same inherent impl, audited at
    // its own definition; a name the impl does not define stays a site.
    let accepted = inventory(
        r#"
                pub struct Database<S>(S);
                impl<S> Database<S> {
                    pub fn open(statements: S) -> Self { Self::open_with_pool_size(statements, 10) }
                    pub fn open_with_pool_size(statements: S, size: u32) -> Self {
                        let _ = size;
                        Database(statements)
                    }
                }
            "#,
    );
    assert!(accepted.is_ok(), "{accepted:?}");
    let error = inventory(
        r#"
                pub trait Exec { fn execute(value: u8); }
                pub struct Database<S>(S);
                impl<S> Database<S> {
                    pub fn run(&self) { Self::execute(1); }
                }
                impl<S> Exec for Database<S> { fn execute(value: u8) { let _ = value; } }
            "#,
    )
    .unwrap_err();
    assert!(
        error.contains("impl Database < S >::run is generic and contains persistence-shaped operations (execute)"),
        "{error}"
    );

    let accepted = inventory(
        r#"
                #[derive(Default)]
                pub struct Outcome { pub actions: Vec<u32> }
                pub struct Runner;
                impl Runner {
                    pub fn merge<T>(&self, value: T) -> Outcome {
                        let _ = value;
                        let mut outcome = Outcome::default();
                        let mut more = Vec::new();
                        outcome.actions.append(&mut more);
                        outcome
                    }
                }
            "#,
    );
    assert!(accepted.is_ok(), "{accepted:?}");
}

/// Across packages (#1437): a dependency's free function and declared type
/// are parameter-free, while the dependency's own generic body is still held
/// to the check at its definition, and an undeclared root is not trusted.
#[test]
fn persistence_inventory_audits_dependency_free_functions_at_their_definition() {
    let source = |package, source| ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package,
        module: "crate",
        source_path: "src/lib.rs",
        inherited_cfg: &[],
        source,
    };
    let provider = source(
        "provider-a",
        r#"
            pub trait Host { fn lifecycle_mut(&mut self) -> &mut Lifecycle; }
            pub struct Lifecycle;
            impl Lifecycle { pub fn begin(&mut self) -> bool { true } }
            pub mod player_cast {
                pub fn prepare<H: super::Host>(host: &mut H) -> bool {
                    host.lifecycle_mut().begin()
                }
            }
        "#,
    );
    let consumer = source(
        "consumer-b",
        r#"
            pub fn tick<H: provider_alias::Host>(host: &mut H) -> bool {
                provider_alias::player_cast::prepare(host) && host.lifecycle_mut().begin()
            }
        "#,
    );
    // Test builds see the normal dependencies too, as Cargo does.
    // `sqlx` is the one external crate the alias map carries (ownership.rs).
    let aliases = BTreeMap::from([(
        "consumer-b".to_owned(),
        BTreeMap::from([
            ("provider_alias".to_owned(), "provider_a".to_owned()),
            ("sqlx".to_owned(), "sqlx".to_owned()),
        ]),
    )]);
    let dependencies = WorkspaceDependencyAliases {
        production: aliases.clone(),
        test: aliases,
    };
    let accepted =
        inventory_persistence_accesses_with_dependencies(&[consumer, provider], &dependencies);
    assert!(accepted.is_ok(), "{accepted:?}");

    let generic_provider = source(
        "provider-a",
        r#"
            pub trait HasPool { fn pool(&self); }
            pub mod player_cast {
                pub fn prepare<T: super::HasPool>(value: T) { value.pool(); }
            }
        "#,
    );
    let generic_consumer = source(
        "consumer-b",
        r#"
            pub fn tick<T: provider_alias::HasPool>(value: T) {
                provider_alias::player_cast::prepare(value);
            }
            pub fn untrusted<T: provider_alias::HasPool>(value: T) {
                unrelated_provider::player_cast::prepare(value);
            }
        "#,
    );
    let error = inventory_persistence_accesses_with_dependencies(
        &[generic_consumer, generic_provider],
        &dependencies,
    )
    .unwrap_err();
    assert!(
        error.contains("fn prepare is generic and contains persistence-shaped operations (pool)"),
        "{error}"
    );
    assert!(
        error.contains(
            "fn untrusted is generic and contains persistence-shaped operations (prepare)"
        ),
        "{error}"
    );
    assert!(!error.contains("fn tick "), "{error}");

    // F3: `sqlx` is never a trusted free-function root, even under a renamed
    // Cargo alias. Directly verify `names_inventoried_free_function` rejects
    // `sqlx::query::prepare` (distinguishing the guard from downstream SQLx
    // row classification) and that the inventory still tracks the call.
    let sqlx_symbols = {
        let mut symbols = ModuleSymbols::default();
        symbols.dependency_crate_aliases = std::sync::Arc::new(BTreeMap::from([
            ("sqlx".to_owned(), "sqlx".to_owned()),
            ("sqlx_alias".to_owned(), "sqlx".to_owned()),
        ]));
        symbols.workspace_free_functions = std::sync::Arc::new(BTreeSet::from([
            "provider_a::player_cast::prepare".to_owned(),
        ]));
        symbols
    };
    let sqlx_path: syn::ExprPath = syn::parse_str("sqlx::query::prepare").unwrap();
    let sqlx_alias_path: syn::ExprPath = syn::parse_str("sqlx_alias::query::prepare").unwrap();
    assert!(!names_inventoried_free_function(
        &sqlx_path,
        &sqlx_symbols,
        &BTreeSet::new(),
    ));
    assert!(!names_inventoried_free_function(
        &sqlx_alias_path,
        &sqlx_symbols,
        &BTreeSet::new(),
    ));

    let external = source(
        "consumer-b",
        r#"
            pub fn external<T: provider_alias::HasPool>(value: T) {
                sqlx::query::prepare(value);
            }
        "#,
    );
    let provider = source("provider-a", "pub trait HasPool { fn pool(&self); }");
    match inventory_persistence_accesses_with_dependencies(&[external, provider], &dependencies) {
        Err(error) => assert!(
            error.contains(
                "fn external is generic and contains persistence-shaped operations (prepare)"
            ),
            "{error}"
        ),
        Ok(baseline) => assert!(
            baseline
                .accesses
                .iter()
                .any(|row| row.enclosing == "fn external" && row.symbol == "prepare"),
            "{baseline:?}"
        ),
    }
}

#[test]
fn persistence_inventory_does_not_mask_unresolved_generic_sites_by_name() {
    // Case A: concrete `fn run` in another module must not mask generic `fn run`
    // calling an unresolved `begin()`.
    let concrete = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::concrete",
        source_path: "src/concrete.rs",
        inherited_cfg: &[],
        source: r#"
            pub async fn run(db: wow_database::CharacterDatabase) {
                let _ = db.pool().begin().await;
            }
        "#,
    };
    let generic = ClassifiedPersistenceSource {
        classification: "database_adapter_core",
        package: "fixture",
        module: "crate::generic",
        source_path: "src/generic.rs",
        inherited_cfg: &[],
        source: r#"
            pub trait Host { fn db(&self); }
            pub fn run<H: Host>(host: &H) {
                host.db().begin();
            }
        "#,
    };
    let error = inventory_persistence_accesses(&[concrete, generic]).unwrap_err();
    assert!(
        error.contains("fn run is generic and contains persistence-shaped operations (begin)"),
        "cross-module concrete row must not mask generic unresolved site: {error}"
    );

    // Case B: inside one generic function, a concrete `db.pool().execute(...)`
    // must not mask a sibling unresolved `host.db().execute(...)`.
    let error = inventory(
        r#"
            pub trait Host { fn db(&self); }
            pub async fn both<H: Host>(host: &H, db: wow_database::CharacterDatabase) {
                let _ = db.pool().execute("SELECT 1").await;
                host.db().execute("SELECT 1");
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains("fn both is generic and contains persistence-shaped operations (execute)"),
        "same-function concrete row must not mask unresolved generic site: {error}"
    );
}

#[test]
fn persistence_inventory_detects_projections_from_syntax_not_leaf_name() {
    // External trait projections (`<H as Ext>::Connection`, `H::Connection`)
    // must fail closed even when a non-generic workspace `struct Connection`
    // shares the same leaf name.
    let error = inventory(
        r#"
            pub struct Connection;
            impl Connection { pub fn begin(&mut self) {} }
            pub fn qself_proj<H>(conn: <H as ExternalAcquire>::Connection) {
                conn.begin();
            }
            pub fn param_proj<H>(conn: H::Connection) {
                conn.begin();
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "fn qself_proj is generic and contains persistence-shaped operations (begin)"
        ),
        "{error}"
    );
    assert!(
        error.contains(
            "fn param_proj is generic and contains persistence-shaped operations (begin)"
        ),
        "{error}"
    );

    // Conversely, concrete non-generic workspace types named `Item` or `Output`
    // are NOT projections even when a trait declares associated types with those
    // names.
    let ok = inventory(
        r#"
            pub trait IteratorLike { type Item; type Output; }
            pub struct Item;
            impl Item { pub fn begin(&self) {} }
            pub struct Output;
            impl Output { pub fn begin(&self) {} }
            pub fn concrete_names<H>(_host: &H, item: &Item, output: &Output) {
                item.begin();
                output.begin();
            }
        "#,
    );
    assert!(
        ok.is_ok(),
        "concrete Item/Output must not false-positive: {ok:?}"
    );
}

#[test]
fn persistence_inventory_guards_dyn_trait_arguments_and_trait_default_bodies() {
    // `dyn Trait` input must trigger the generic guard.
    let error = inventory(
        r#"
            pub trait Host { fn db(&self); }
            pub fn run_dyn(host: &mut dyn Host) {
                host.db().begin();
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains("fn run_dyn is generic and contains persistence-shaped operations (begin)"),
        "{error}"
    );

    // Trait default method bodies are always generic over `Self` and must pass
    // the generic guard when they invoke unresolved persistence-shaped methods.
    let error = inventory(
        r#"
            pub trait UnresolvedDefault {
                fn db(&self);
                fn run(&self) {
                    self.db().begin();
                }
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "trait UnresolvedDefault::run is generic and contains persistence-shaped operations (begin)"
        ),
        "{error}"
    );

    // Trait default method calling a method on a concrete parameter-free return
    // type passes cleanly.
    let ok = inventory(
        r#"
            pub struct Finalization;
            impl Finalization { pub fn begin(&mut self) -> bool { true } }
            pub trait CleanDefault {
                fn finalization(&mut self) -> &mut Finalization;
                fn start(&mut self) -> bool {
                    self.finalization().begin()
                }
            }
        "#,
    );
    assert!(ok.is_ok(), "{ok:?}");
}

#[test]
fn persistence_inventory_scopes_self_impl_exemption_by_cfg_and_nested_items() {
    // A `#[cfg(test)]` method on an inherent impl must not exempt `Self::execute()`
    // in a production method of that impl.
    let error = inventory(
        r#"
            pub struct Runner<T>(T);
            impl<T> Runner<T> {
                #[cfg(test)]
                fn execute(_: &T) {}
                pub fn prod(&self) {
                    Self::execute(&self.0);
                }
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "impl Runner < T >::prod is generic and contains persistence-shaped operations (execute)"
        ),
        "{error}"
    );

    // Inside a nested `impl`, `Self` is the nested type, so the outer impl's
    // `execute` must not exempt `Self::execute()` inside the nested impl.
    let error = inventory(
        r#"
            pub struct Outer<T>(T);
            impl<T> Outer<T> {
                fn execute() {}
                pub fn with_nested(&self) {
                    struct Inner;
                    impl Inner {
                        fn run<U>(value: U) {
                            Self::execute(value);
                        }
                    }
                    let _ = Inner;
                }
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains("execute"),
        "nested impl must not inherit outer Self::execute exemption: {error}"
    );
}

#[test]
fn persistence_inventory_rejects_lowercase_types_and_external_vec_leaf() {
    // Lowercase non-module type with an associated `prepare` function is NOT an
    // inventoried workspace free function and must be rejected.
    let error = inventory(
        r#"
            #[allow(non_camel_case_types)]
            pub struct db;
            impl db {
                pub fn prepare<T>(_: T) {}
            }
            pub fn run<T>(value: T) {
                crate::db::prepare(value);
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains("fn run is generic and contains persistence-shaped operations (prepare)"),
        "lowercase struct associated fn must not be treated as a free function: {error}"
    );

    // Qualified external `dep::Vec<T>` and imported `use dep::Vec` must fail
    // closed instead of matching `std::vec::Vec`.
    let error = inventory(
        r#"
            pub fn qualified_vec<T>(v: dep::Vec<T>) {
                v.begin();
            }
            pub fn imported_vec<T>() {
                use dep::Vec;
                let v: Vec<T> = make();
                v.begin();
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "fn qualified_vec is generic and contains persistence-shaped operations (begin)"
        ),
        "{error}"
    );
    assert!(
        error.contains(
            "fn imported_vec is generic and contains persistence-shaped operations (begin)"
        ),
        "{error}"
    );
}

#[test]
fn persistence_inventory_isolates_enum_variant_exclusion_and_same_impl_generic_receiver() {
    // Enum variant `E::Ext` must not clear an unresolved external `Ext<T>` type.
    let error = inventory(
        r#"
            pub enum E { Ext }
            pub fn f<T>(v: Ext<T>) {
                v.begin();
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains("fn f is generic and contains persistence-shaped operations (begin)"),
        "enum variant E::Ext must not clear Ext<T>: {error}"
    );

    // Same-impl forwarding on a generic receiver (`Self::execute(self)` /
    // `self.execute()`) delegates auditing to `Wrapper<T>::execute`, which is
    // guarded at its own definition.
    let error = inventory(
        r#"
            pub struct Wrapper<T>(T);
            impl<T> Wrapper<T> {
                fn execute(&self) {
                    self.0.execute();
                }
                pub fn run_ufcs(&self) {
                    Self::execute(self);
                }
                pub fn run_method(&self) {
                    self.execute();
                }
            }
        "#,
    )
    .unwrap_err();
    assert!(
        error.contains(
            "impl Wrapper < T >::execute is generic and contains persistence-shaped operations (execute)"
        ),
        "{error}"
    );
    assert!(!error.contains("run_ufcs"), "{error}");
    assert!(!error.contains("run_method"), "{error}");
}
