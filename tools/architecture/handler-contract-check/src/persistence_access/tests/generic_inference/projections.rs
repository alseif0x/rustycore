use super::*;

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
