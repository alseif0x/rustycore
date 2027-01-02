use super::super::*;

pub(super) struct GuidAllocatorsBootstrapLikeCpp {
    pub char_db: Arc<CharacterDatabase>,
    pub guid_generator: Arc<ObjectGuidGenerator>,
    pub item_guid_allocator_advisory_lock: ItemGuidAllocatorAdvisoryLockLikeCpp,
    pub item_guid_generator: Arc<ObjectGuidGenerator>,
    pub equipment_set_guid_generator: Arc<EquipmentSetGuidGeneratorLikeCpp>,
    pub void_storage_item_id_generator: Arc<VoidStorageItemIdGeneratorLikeCpp>,
}

fn next_player_guid_allocator_start_like_cpp(max_persisted_guid: Option<u64>) -> Result<i64> {
    let next = max_persisted_guid
        .unwrap_or(0)
        .checked_add(1)
        .context("characters.guid counter overflow")?;
    let next = i64::try_from(next)
        .context("characters.guid counter exceeds the supported integer range")?;
    let generator_limit = ObjectGuid::max_counter(HighGuid::Player) - 1;
    if next >= generator_limit {
        bail!(
            "characters.guid allocator start {next} is outside HighGuid::Player generator range (must be below {generator_limit})"
        );
    }
    Ok(next)
}

async fn query_max_u64_like_cpp(
    char_db: &CharacterDatabase,
    statement: CharStatements,
    query_ctx: &'static str,
    decode_ctx: &'static str,
) -> Result<Option<u64>> {
    let stmt = char_db.prepare(statement);
    let result = char_db.query(&stmt).await.context(query_ctx)?;
    if result.is_empty() || result.is_null(0) {
        return Ok(None);
    }
    Ok(Some(result.try_read(0).context(decode_ctx)?))
}

pub(super) async fn initialize_guid_allocators_like_cpp(
    char_db: CharacterDatabase,
) -> Result<GuidAllocatorsBootstrapLikeCpp> {
    let item_guid_allocator_advisory_lock =
        ItemGuidAllocatorAdvisoryLockLikeCpp::acquire_like_cpp(char_db.pool())
            .await
            .context("failed to acquire the character DB item GUID allocator lock")?;

    let max_guid = next_player_guid_allocator_start_like_cpp(
        query_max_u64_like_cpp(
            &char_db,
            CharStatements::SEL_MAX_GUID,
            "failed to initialize character GUID allocator from characters",
            "failed to decode MAX(characters.guid)",
        )
        .await?,
    )?;
    let guid_generator = Arc::new(ObjectGuidGenerator::new(HighGuid::Player, max_guid));
    info!("GUID generator initialized, next counter: {max_guid}");

    let next_item_guid = next_item_guid_allocator_start_like_cpp(
        query_max_u64_like_cpp(
            &char_db,
            CharStatements::SEL_MAX_ITEM_GUID,
            "failed to initialize item GUID allocator from item_instance",
            "failed to decode MAX(item_instance.guid)",
        )
        .await?,
    )?;
    let next_item_guid_u64 = u64::try_from(next_item_guid)
        .context("item GUID allocator start must be a positive database counter")?;
    char_db
        .commit_transaction(item_guid_reference_cleanup_transaction_like_cpp(
            &char_db,
            next_item_guid_u64,
        ))
        .await
        .context("failed to clean dangling item GUID references before allocator publication")?;
    let item_guid_generator = Arc::new(ObjectGuidGenerator::new(HighGuid::Item, next_item_guid));
    info!("Item GUID generator initialized, next counter: {next_item_guid}");

    let next_equipment_set_guid = next_equipment_set_guid_allocator_start_like_cpp(
        query_max_u64_like_cpp(
            &char_db,
            CharStatements::SEL_MAX_EQUIPMENT_SET_GUID,
            "failed to initialize the equipment-set GUID allocator from character_equipmentsets/character_transmog_outfits",
            "failed to decode the equipment/transmog set GUID maximum",
        )
        .await?,
    )?;
    let equipment_set_guid_generator = Arc::new(EquipmentSetGuidGeneratorLikeCpp::new(
        next_equipment_set_guid,
    ));
    info!("Equipment-set GUID generator initialized, next counter: {next_equipment_set_guid}");

    let next_void_storage_item_id = next_void_storage_item_id_allocator_start_like_cpp(
        query_max_u64_like_cpp(
            &char_db,
            CharStatements::SEL_MAX_VOID_STORAGE_ITEM_ID,
            "failed to initialize the void-storage item ID allocator from character_void_storage",
            "failed to decode the void-storage item ID maximum",
        )
        .await?,
    )?;
    let void_storage_item_id_generator = Arc::new(VoidStorageItemIdGeneratorLikeCpp::new(
        next_void_storage_item_id,
    ));
    info!("Void-storage item ID generator initialized, next counter: {next_void_storage_item_id}");

    Ok(GuidAllocatorsBootstrapLikeCpp {
        char_db: Arc::new(char_db),
        guid_generator,
        item_guid_allocator_advisory_lock,
        item_guid_generator,
        equipment_set_guid_generator,
        void_storage_item_id_generator,
    })
}

#[cfg(test)]
#[test]
fn player_guid_allocator_start_accepts_u64_and_rejects_overflow() {
    assert_eq!(next_player_guid_allocator_start_like_cpp(None).unwrap(), 1);
    assert_eq!(
        next_player_guid_allocator_start_like_cpp(Some(u64::from(u32::MAX) + 7)).unwrap(),
        i64::from(u32::MAX) + 8
    );
    assert!(next_player_guid_allocator_start_like_cpp(Some(u64::MAX)).is_err());
}
