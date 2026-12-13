use super::*;

#[derive(Default)]
pub(super) struct PathCollector {
    pub(super) paths: BTreeSet<Vec<String>>,
}

impl<'ast> Visit<'ast> for PathCollector {
    fn visit_path(&mut self, path: &'ast Path) {
        self.paths
            .insert(path.segments.iter().map(|s| s.ident.to_string()).collect());
        visit::visit_path(self, path);
    }

    fn visit_item_mod(&mut self, _item: &'ast ItemMod) {}

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let mut explicit = Vec::new();
        let mut globs = Vec::new();
        collect_use_specs(&item.tree, &mut Vec::new(), &mut explicit, &mut globs);
        self.paths
            .extend(explicit.into_iter().map(|(_, path)| path));
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.paths.extend(token_paths(&mac.tokens));
    }
}

pub(in crate::bridge_access) fn token_paths(
    tokens: &proc_macro2::TokenStream,
) -> BTreeSet<Vec<String>> {
    use proc_macro2::TokenTree;
    let trees = tokens.clone().into_iter().collect::<Vec<_>>();
    let mut paths = BTreeSet::new();
    for tree in &trees {
        if let TokenTree::Group(group) = tree {
            paths.extend(token_paths(&group.stream()));
        }
    }
    for start in 0..trees.len() {
        if start >= 2
            && matches!(&trees[start - 2], TokenTree::Punct(p) if p.as_char() == ':')
            && matches!(&trees[start - 1], TokenTree::Punct(p) if p.as_char() == ':')
        {
            continue;
        }
        let TokenTree::Ident(first) = &trees[start] else {
            continue;
        };
        let mut path = vec![first.to_string()];
        let mut cursor = start + 1;
        while cursor + 2 < trees.len()
            && matches!(&trees[cursor], TokenTree::Punct(p) if p.as_char() == ':')
            && matches!(&trees[cursor + 1], TokenTree::Punct(p) if p.as_char() == ':')
        {
            let TokenTree::Ident(next) = &trees[cursor + 2] else {
                break;
            };
            path.push(next.to_string());
            cursor += 3;
        }
        paths.insert(path);
    }
    paths
}

pub(super) fn known_authority_name(name: &str) -> bool {
    matches!(
        name,
        "Creature"
            | "WorldCreature"
            | "MapManager"
            | "SharedMapManager"
            | "LegacyMapManager"
            | "SharedCanonicalMapManager"
    )
}

pub(super) fn extracted_application_name(name: &str) -> bool {
    name.starts_with("QUEST_STATUS_")
        || name.starts_with("SpellAcquisition")
        || name.starts_with("PlayerAcquisition")
        || name.starts_with("PlayerSpellAcquisition")
        || name.starts_with("PlayerFuture")
        || name.starts_with("PlayerSkillPersistence")
        || name.starts_with("PlayerSpellPersistence")
}

pub(super) fn recognized_absolute_provenance(segments: &[String]) -> Option<Provenance> {
    let first = segments.first()?.as_str();
    // Application/domain crates provide rule/value or domain vocabulary, not
    // a canonical or legacy runtime owner. Treat those imports as non-authority
    // so aliases do not manufacture bridge debt or masquerade as Core.
    if matches!(
        first,
        "wow_conditions"
            | "wow_spell_acquisition"
            | "wow_world_social"
            | "wow_world_spell"
            | "wow_world_interaction"
            | "wow_world_instances"
            | "wow_world_visibility"
    ) || (first == "crate" && segments.get(1).is_some_and(|s| s == "spell_acquisition"))
    {
        return Some(Provenance::NonAuthority);
    }
    let canonical_map = segments
        .get(1)
        .is_some_and(|s| matches!(s.as_str(), "MapManager" | "ManagedMap" | "Map"))
        || (segments
            .get(1)
            .is_some_and(|s| matches!(s.as_str(), "manager" | "map"))
            && segments
                .get(2)
                .is_some_and(|s| matches!(s.as_str(), "MapManager" | "ManagedMap" | "Map")));
    if (first == "wow_map" && canonical_map)
        || (first == "wow_entities" && segments.get(1).is_some_and(|s| s == "Creature"))
        || (first == "wow_world"
            && (segments
                .get(1)
                .is_some_and(|s| s == "SharedCanonicalMapManager")
                || (segments.get(1).is_some_and(|s| s == "session")
                    && segments
                        .get(2)
                        .is_some_and(|s| s == "SharedCanonicalMapManager"))))
    {
        return Some(Provenance::Authority(BTreeSet::from([
            BridgeSide::Canonical,
        ])));
    }
    let legacy = |name: &str| {
        matches!(
            name,
            "MapManager" | "SharedMapManager" | "LegacyMapManager" | "WorldCreature"
        )
    };
    if first == "wow_world"
        && (segments.get(1).is_some_and(|s| legacy(s))
            || (segments.get(1).is_some_and(|s| s == "map_manager")
                && segments.get(2).is_some_and(|s| legacy(s))))
    {
        return Some(Provenance::Authority(BTreeSet::from([BridgeSide::Legacy])));
    }
    None
}

pub(in crate::bridge_access) fn resolve_module_symbols(
    index: &ModuleIndex,
    errors: &mut Vec<String>,
) -> Vec<Symbols> {
    let mut mounts = BTreeSet::new();
    for module in &index.modules {
        if !mounts.insert((
            &module.package,
            &module.module,
            &module.source_path,
            &module.cfg,
        )) {
            errors.push(format!(
                "duplicate bridge source mount {} {} {}",
                module.package, module.module, module.source_path,
            ));
        }
    }
    Resolver::new(index, errors).all_symbols()
}

pub(in crate::bridge_access) fn build_module_index(
    sources: &[(BridgeSource<'_>, syn::File)],
) -> ModuleIndex {
    let mut index = ModuleIndex::default();
    for (source, syntax) in sources {
        index.add_source(*source, syntax.clone());
    }
    index
}

pub(in crate::bridge_access) fn build_module_index_from_refs(
    sources: &[(BridgeSource<'_>, &syn::File)],
) -> ModuleIndex {
    let mut index = ModuleIndex::default();
    for (source, syntax) in sources {
        index.add_source(*source, (*syntax).clone());
    }
    index
}
