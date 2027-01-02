//! Hotfix database prepared statement definitions.
//!
//! These correspond to the `hotfixes` database used by C++ `DB2Manager`.

use super::StatementDef;

/// Chosen RustyCore hotfix statement strategy.
///
/// C++ generates one prepared statement family per DB2 mirror table, while
/// `DB2Manager::LoadHotfixData/Blob/OptionalData` still reads the three control
/// tables directly. RustyCore keeps the control-table statements and ports DB2
/// mirror-table statements only when a typed store consumes them; the generated
/// helpers below preserve exact C++ SQL for broader coverage tests and future
/// store ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotfixStatementStrategyLikeCpp {
    ControlTablesAndSelectedDb2Overlays,
}

pub const HOTFIX_STATEMENT_STRATEGY_LIKE_CPP: HotfixStatementStrategyLikeCpp =
    HotfixStatementStrategyLikeCpp::ControlTablesAndSelectedDb2Overlays;

/// Prepared statements for the hotfix database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types)]
pub enum HotfixStatements {
    /// C++ `HOTFIX_SEL_AREA_TABLE`.
    SEL_AREA_TABLE,
    /// C++ `HOTFIX_SEL_MOUNT`.
    SEL_MOUNT,
    /// C++ `HOTFIX_SEL_MOUNT_CAPABILITY`.
    SEL_MOUNT_CAPABILITY,
    /// C++ `HOTFIX_SEL_MOUNT_TYPE_X_CAPABILITY`.
    SEL_MOUNT_TYPE_X_CAPABILITY,
    /// C++ `HOTFIX_SEL_MOUNT_X_DISPLAY`.
    SEL_MOUNT_X_DISPLAY,
    /// C++ `HOTFIX_SEL_CREATURE_DISPLAY_INFO`.
    SEL_CREATURE_DISPLAY_INFO,
    /// C++ `HOTFIX_SEL_CREATURE_MODEL_DATA`.
    SEL_CREATURE_MODEL_DATA,
    /// C++ `HOTFIX_SEL_VEHICLE`.
    SEL_VEHICLE,
    /// C++ `HOTFIX_SEL_VEHICLE_SEAT`.
    SEL_VEHICLE_SEAT,
    /// C++ `HOTFIX_SEL_POWER_TYPE`.
    SEL_POWER_TYPE,
    /// C++ `HOTFIX_SEL_CHR_SPECIALIZATION`.
    SEL_CHR_SPECIALIZATION,
    /// Typed projection used to fail closed on unsupported shapeshift display links.
    SEL_CHR_CUSTOMIZATION_DISPLAY_INFO,
    /// C++ `HOTFIX_SEL_DIFFICULTY` projected to represented gameplay fields.
    SEL_DIFFICULTY,
    /// C++ `HOTFIX_SEL_ITEM_SPARSE` projected to `(ID, SellPrice)` for catalog overlay.
    SEL_ITEM_SPARSE_SELL_PRICE,
    /// Effective `SellPrice` for one item from `item_sparse` (official then custom build order).
    /// Args: item ID (u32).
    SEL_ITEM_SELL_PRICE,
    /// C++ `HOTFIX_SEL_SKILL_LINE` projected to represented acquisition fields.
    SEL_SKILL_LINE,
    /// C++ `HOTFIX_SEL_SKILL_LINE_ABILITY`.
    SEL_SKILL_LINE_ABILITY,
    /// C++ `HOTFIX_SEL_SKILL_LINE_X_TRAIT_TREE`.
    SEL_SKILL_LINE_X_TRAIT_TREE,
    /// C++ `HOTFIX_SEL_SKILL_RACE_CLASS_INFO`.
    SEL_SKILL_RACE_CLASS_INFO,
    /// `DB2Manager::LoadHotfixData`.
    SEL_HOTFIX_DATA,
    /// `DB2Manager::LoadHotfixBlob`.
    SEL_HOTFIX_BLOB,
    /// `DB2Manager::LoadHotfixOptionalData`.
    SEL_HOTFIX_OPTIONAL_DATA,
    /// C++ `HOTFIX_SEL_PHASE`.
    SEL_PHASE,
    /// C++ `HOTFIX_SEL_PHASE_X_PHASE_GROUP`.
    SEL_PHASE_X_PHASE_GROUP,
    /// C++ `HOTFIX_SEL_UI_MAP_X_MAP_ART`.
    SEL_UI_MAP_X_MAP_ART,
    /// C++ `HOTFIX_SEL_LFG_DUNGEONS`.
    SEL_LFG_DUNGEONS,
    /// C++ `HOTFIX_SEL_BROADCAST_TEXT`.
    SEL_BROADCAST_TEXT,
    /// C++ `HOTFIX_SEL_BROADCAST_TEXT_LOCALE`.
    SEL_BROADCAST_TEXT_LOCALE,
    /// Effective localized `Text_lang` for one `broadcast_text_locale` record by ID and locale.
    /// Args: ID (u32), locale (String).
    SEL_BROADCAST_TEXT_LOCALE_BY_ID,
    /// C++ `HOTFIX_SEL_SPELL_INTERRUPTS`.
    SEL_SPELL_INTERRUPTS,
    /// C++ `HOTFIX_SEL_SPELL_NAME`.
    SEL_SPELL_NAME,
    /// Generated C++ base hotfix statement.
    GENERATED_BASE {
        /// Exact SQL from C++ `PrepareStatement(HOTFIX_SEL_..., ...)`.
        sql: &'static str,
    },
    /// Generated C++ `*_MAX_ID` statement for a hotfix table.
    GENERATED_MAX_ID {
        /// Hotfix table name, e.g. `area_table`.
        table: &'static str,
    },
    /// Generated C++ `*_LOCALE` statement for a hotfix table.
    GENERATED_LOCALE {
        /// Base hotfix table name without `_locale`, e.g. `area_table`.
        table: &'static str,
        /// Locale columns after `ID`, preserving C++ selected order.
        columns: &'static str,
    },
}

/// Shape of a generated hotfix `SELECT`'s projection.
///
/// The table alone is too coarse: `spell_db2.rs` loads full rows from the same
/// tables that `spell_info_keys.rs` queries for keys only, so two statements
/// with different results would share one identity and swapping them would
/// leave the trace unchanged. The column count separates them without pinning
/// the SQL text, so a reformat still cannot move a golden.
fn hotfix_projection_shape_like_cpp(sql: &str) -> usize {
    let lowered = sql.to_ascii_lowercase();
    let Some(start) = lowered.find("select ") else {
        return 0;
    };
    let rest = &sql[start + "select ".len()..];
    let projection = match rest.to_ascii_lowercase().find(" from ") {
        Some(end) => &rest[..end],
        None => rest,
    };
    projection
        .split(',')
        .filter(|part| !part.trim().is_empty())
        .count()
}

/// Table a generated hotfix `SELECT` reads, used as its trace identity.
///
/// Derived from the statement's `FROM` clause rather than from the query text:
/// the 27 call sites pass their SQL as a constant, and the table is the stable
/// fact that survives reformatting. Falls back to `unknown` rather than
/// leaking SQL into an identity.
fn hotfix_base_table_like_cpp(sql: &str) -> &str {
    let mut tokens = sql.split_whitespace();
    while let Some(token) = tokens.next() {
        if token.eq_ignore_ascii_case("FROM") {
            return tokens.next().unwrap_or("unknown");
        }
    }
    "unknown"
}

impl HotfixStatements {
    // C++ HOTFIX_SEL_* statements for the TraitMgr catalog.  They are kept as
    // generated identities so the shared statement trace remains keyed by the
    // table and projection shape while preserving the exact SQL text.
    pub const SEL_SPEC_SET_MEMBER: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, ChrSpecializationID, SpecSetID FROM spec_set_member WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_COND: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, CondType, TraitTreeID, GrantedRanks, QuestID, AchievementID, SpecSetID, TraitNodeGroupID, TraitNodeID, TraitCurrencyID, SpentAmountRequired, Flags, RequiredLevel, FreeSharedStringID, SpendMoreSharedStringID FROM trait_cond WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_COST: Self = Self::GENERATED_BASE {
        sql: "SELECT InternalName, ID, Amount, TraitCurrencyID FROM trait_cost WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_CURRENCY: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, Type, CurrencyTypesID, Flags, Icon FROM trait_currency WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_CURRENCY_SOURCE: Self = Self::GENERATED_BASE {
        sql: "SELECT Requirement, ID, TraitCurrencyID, Amount, QuestID, AchievementID, PlayerLevel, TraitNodeEntryID, OrderIndex FROM trait_currency_source WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_CURRENCY_SOURCE_LOCALE: Self = Self::GENERATED_LOCALE {
        table: "trait_currency_source",
        columns: "Requirement_lang",
    };
    pub const SEL_TRAIT_DEFINITION: Self = Self::GENERATED_BASE {
        sql: "SELECT OverrideName, OverrideSubtext, OverrideDescription, ID, SpellID, OverrideIcon, OverridesSpellID, VisibleSpellID FROM trait_definition WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_DEFINITION_LOCALE: Self = Self::GENERATED_LOCALE {
        table: "trait_definition",
        columns: "OverrideName_lang, OverrideSubtext_lang, OverrideDescription_lang",
    };
    pub const SEL_TRAIT_DEFINITION_EFFECT_POINTS: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitDefinitionID, EffectIndex, OperationType, CurveID FROM trait_definition_effect_points WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_EDGE: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, VisualStyle, LeftTraitNodeID, RightTraitNodeID, Type FROM trait_edge WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitTreeID, PosX, PosY, Type, Flags FROM trait_node WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_ENTRY: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitDefinitionID, MaxRanks, NodeEntryType FROM trait_node_entry WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_ENTRY_X_TRAIT_COND: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitCondID, TraitNodeEntryID FROM trait_node_entry_x_trait_cond WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_ENTRY_X_TRAIT_COST: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitNodeEntryID, TraitCostID FROM trait_node_entry_x_trait_cost WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_GROUP: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitTreeID, Flags FROM trait_node_group WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_GROUP_X_TRAIT_COND: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitCondID, TraitNodeGroupID FROM trait_node_group_x_trait_cond WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_GROUP_X_TRAIT_COST: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitNodeGroupID, TraitCostID FROM trait_node_group_x_trait_cost WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_GROUP_X_TRAIT_NODE: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitNodeGroupID, TraitNodeID, `Index` FROM trait_node_group_x_trait_node WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_X_TRAIT_COND: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitCondID, TraitNodeID FROM trait_node_x_trait_cond WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_X_TRAIT_COST: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitNodeID, TraitCostID FROM trait_node_x_trait_cost WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_NODE_X_TRAIT_NODE_ENTRY: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitNodeID, TraitNodeEntryID, `Index` FROM trait_node_x_trait_node_entry WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_TREE: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitSystemID, Unused1000_1, FirstTraitNodeID, PlayerConditionID, Flags, Unused1000_2, Unused1000_3 FROM trait_tree WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_TREE_LOADOUT: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitTreeID, ChrSpecializationID FROM trait_tree_loadout WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_TREE_LOADOUT_ENTRY: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitTreeLoadoutID, SelectedTraitNodeID, SelectedTraitNodeEntryID, NumPoints, OrderIndex FROM trait_tree_loadout_entry WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_TREE_X_TRAIT_COST: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, TraitTreeID, TraitCostID FROM trait_tree_x_trait_cost WHERE (`VerifiedBuild` > 0) = ?",
    };
    pub const SEL_TRAIT_TREE_X_TRAIT_CURRENCY: Self = Self::GENERATED_BASE {
        sql: "SELECT ID, `Index`, TraitTreeID, TraitCurrencyID FROM trait_tree_x_trait_currency WHERE (`VerifiedBuild` > 0) = ?",
    };

    /// Whether this statement backs C++ `DB2Manager::LoadHotfix*`.
    pub const fn is_control_table_like_cpp(self) -> bool {
        matches!(
            self,
            Self::SEL_HOTFIX_DATA | Self::SEL_HOTFIX_BLOB | Self::SEL_HOTFIX_OPTIONAL_DATA
        )
    }

    /// Whether this statement is a typed DB2 mirror-table overlay.
    pub const fn is_selected_overlay_like_cpp(self) -> bool {
        matches!(
            self,
            Self::SEL_AREA_TABLE
                | Self::SEL_MOUNT
                | Self::SEL_MOUNT_CAPABILITY
                | Self::SEL_MOUNT_TYPE_X_CAPABILITY
                | Self::SEL_MOUNT_X_DISPLAY
                | Self::SEL_CREATURE_DISPLAY_INFO
                | Self::SEL_CREATURE_MODEL_DATA
                | Self::SEL_VEHICLE
                | Self::SEL_VEHICLE_SEAT
                | Self::SEL_POWER_TYPE
                | Self::SEL_CHR_SPECIALIZATION
                | Self::SEL_CHR_CUSTOMIZATION_DISPLAY_INFO
                | Self::SEL_DIFFICULTY
                | Self::SEL_ITEM_SPARSE_SELL_PRICE
                | Self::SEL_SKILL_LINE
                | Self::SEL_SKILL_LINE_ABILITY
                | Self::SEL_SKILL_LINE_X_TRAIT_TREE
                | Self::SEL_SKILL_RACE_CLASS_INFO
                | Self::SEL_PHASE
                | Self::SEL_PHASE_X_PHASE_GROUP
                | Self::SEL_UI_MAP_X_MAP_ART
                | Self::SEL_LFG_DUNGEONS
                | Self::SEL_BROADCAST_TEXT
                | Self::SEL_BROADCAST_TEXT_LOCALE
                | Self::SEL_SPELL_INTERRUPTS
                | Self::SEL_SPELL_NAME
        )
    }

    /// Build a generated C++ base hotfix statement from exact SQL.
    pub const fn base(sql: &'static str) -> Self {
        Self::GENERATED_BASE { sql }
    }

    /// Build a generated C++ `PREPARE_MAX_ID_STMT` equivalent.
    ///
    /// C++ generates these as `SELECT MAX(ID) + 1 FROM <table>` immediately
    /// after the base hotfix statement.
    pub const fn max_id(table: &'static str) -> Self {
        Self::GENERATED_MAX_ID { table }
    }

    /// Build a generated C++ `PREPARE_LOCALE_STMT` equivalent.
    ///
    /// C++ generated locale statements select `ID` plus localized columns from
    /// `<table>_locale` with the same `VerifiedBuild`/`locale` parameters.
    pub const fn locale(table: &'static str, columns: &'static str) -> Self {
        Self::GENERATED_LOCALE { table, columns }
    }
}

impl StatementDef for HotfixStatements {
    fn database() -> crate::persistence_trace::LogicalDatabase {
        crate::persistence_trace::LogicalDatabase::Hotfix
    }

    fn trace_identity(self) -> String {
        // `GENERATED_BASE` carries its SQL, so the derived `Debug` identity
        // would embed the whole query and move every golden on a reformat —
        // the same defect fixed for `CharStatements::GENERATED_CPP`. The
        // sibling generated variants carry a table name, which is already a
        // semantic identity, so they need no special case.
        match self {
            Self::GENERATED_BASE { sql } => format!(
                "GENERATED_BASE:{}:{}",
                hotfix_base_table_like_cpp(sql),
                hotfix_projection_shape_like_cpp(sql)
            ),
            other => format!("{other:?}"),
        }
    }

    fn sql(self) -> &'static str {
        match self {
            Self::SEL_AREA_TABLE => concat!(
                "SELECT ID, ZoneName, AreaName, ContinentID, ParentAreaID, AreaBit, SoundProviderPref, ",
                "SoundProviderPrefUnderwater, AmbienceID, UwAmbience, ZoneMusic, UwZoneMusic, ExplorationLevel, IntroSound, UwIntroSound, FactionGroupMask, ",
                "AmbientMultiplier, MountFlags, PvpCombatWorldStateID, WildBattlePetLevelMin, WildBattlePetLevelMax, WindSettingsID, Flags1, Flags2, ",
                "LiquidTypeID1, LiquidTypeID2, LiquidTypeID3, LiquidTypeID4 FROM area_table WHERE VerifiedBuild > 0"
            ),
            Self::SEL_MOUNT => concat!(
                "SELECT Name, SourceText, Description, ID, MountTypeID, Flags, SourceTypeEnum, SourceSpellID, ",
                "PlayerConditionID, MountFlyRideHeight, UiModelSceneID FROM mount WHERE VerifiedBuild > 0"
            ),
            Self::SEL_MOUNT_CAPABILITY => concat!(
                "SELECT ID, Flags, ReqRidingSkill, ReqAreaID, ReqSpellAuraID, ReqSpellKnownID, ModSpellAuraID, ",
                "ReqMapID FROM mount_capability WHERE VerifiedBuild > 0"
            ),
            Self::SEL_MOUNT_TYPE_X_CAPABILITY => {
                "SELECT ID, MountTypeID, MountCapabilityID, OrderIndex FROM mount_type_x_capability WHERE VerifiedBuild > 0"
            }
            Self::SEL_MOUNT_X_DISPLAY => {
                "SELECT ID, CreatureDisplayInfoID, PlayerConditionID, MountID FROM mount_x_display WHERE VerifiedBuild > 0"
            }
            Self::SEL_CREATURE_DISPLAY_INFO => concat!(
                "SELECT ID, ModelID, SoundID, SizeClass, CreatureModelScale, CreatureModelAlpha, BloodID, ",
                "ExtendedDisplayInfoID, NPCSoundID, ParticleColorID, PortraitCreatureDisplayInfoID, ",
                "PortraitTextureFileDataID, ObjectEffectPackageID, AnimReplacementSetID, Flags, ",
                "StateSpellVisualKitID, PlayerOverrideScale, PetInstanceScale, UnarmedWeaponType, ",
                "MountPoofSpellVisualKitID, DissolveEffectID, Gender, DissolveOutEffectID, CreatureModelMinLod, ",
                "TextureVariationFileDataID1, TextureVariationFileDataID2, TextureVariationFileDataID3, ",
                "TextureVariationFileDataID4 FROM creature_display_info WHERE VerifiedBuild > 0"
            ),
            Self::SEL_CREATURE_MODEL_DATA => concat!(
                "SELECT ID, GeoBox1, GeoBox2, GeoBox3, GeoBox4, GeoBox5, GeoBox6, Flags, FileDataID, ",
                "BloodID, FootprintTextureID, FootprintTextureLength, FootprintTextureWidth, FootprintParticleScale, ",
                "FoleyMaterialID, FootstepCameraEffectID, DeathThudCameraEffectID, SoundID, SizeClass, ",
                "CollisionWidth, CollisionHeight, WorldEffectScale, CreatureGeosetDataID, HoverHeight, ",
                "AttachedEffectScale, ModelScale, MissileCollisionRadius, MissileCollisionPush, MissileCollisionRaise, ",
                "MountHeight, OverrideLootEffectScale, OverrideNameScale, OverrideSelectionRadius, TamedPetBaseScale ",
                "FROM creature_model_data WHERE VerifiedBuild > 0"
            ),
            Self::SEL_VEHICLE => concat!(
                "SELECT ID, Flags, FlagsB, TurnSpeed, PitchSpeed, PitchMin, PitchMax, MouseLookOffsetPitch, ",
                "CameraFadeDistScalarMin, CameraFadeDistScalarMax, CameraPitchOffset, FacingLimitRight, ",
                "FacingLimitLeft, CameraYawOffset, VehicleUIIndicatorID, MissileTargetingID, VehiclePOITypeID, ",
                "UiLocomotionType, SeatID1, SeatID2, SeatID3, SeatID4, SeatID5, SeatID6, SeatID7, SeatID8, ",
                "PowerDisplayID1, PowerDisplayID2, PowerDisplayID3 FROM vehicle WHERE VerifiedBuild > 0"
            ),
            Self::SEL_VEHICLE_SEAT => concat!(
                "SELECT ID, AttachmentOffsetX, AttachmentOffsetY, AttachmentOffsetZ, CameraOffsetX, CameraOffsetY, ",
                "CameraOffsetZ, Flags, FlagsB, FlagsC, AttachmentID, EnterPreDelay, EnterSpeed, EnterGravity, ",
                "EnterMinDuration, EnterMaxDuration, EnterMinArcHeight, EnterMaxArcHeight, EnterAnimStart, ",
                "EnterAnimLoop, RideAnimStart, RideAnimLoop, RideUpperAnimStart, RideUpperAnimLoop, ExitPreDelay, ",
                "ExitSpeed, ExitGravity, ExitMinDuration, ExitMaxDuration, ExitMinArcHeight, ExitMaxArcHeight, ",
                "ExitAnimStart, ExitAnimLoop, ExitAnimEnd, VehicleEnterAnim, VehicleEnterAnimBone, VehicleExitAnim, ",
                "VehicleExitAnimBone, VehicleRideAnimLoop, VehicleRideAnimLoopBone, PassengerAttachmentID, ",
                "PassengerYaw, PassengerPitch, PassengerRoll, VehicleEnterAnimDelay, VehicleExitAnimDelay, ",
                "VehicleAbilityDisplay, EnterUISoundID, ExitUISoundID, UiSkinFileDataID, UiSkin, CameraEnteringDelay, ",
                "CameraEnteringDuration, CameraExitingDelay, CameraExitingDuration, CameraPosChaseRate, ",
                "CameraFacingChaseRate, CameraEnteringZoom, CameraSeatZoomMin, CameraSeatZoomMax, EnterAnimKitID, ",
                "RideAnimKitID, ExitAnimKitID, VehicleEnterAnimKitID, VehicleRideAnimKitID, VehicleExitAnimKitID, ",
                "CameraModeID FROM vehicle_seat WHERE VerifiedBuild > 0"
            ),
            Self::SEL_POWER_TYPE => concat!(
                "SELECT ID, NameGlobalStringTag, CostGlobalStringTag, PowerTypeEnum, MinPower, ",
                "MaxBasePower, CenterPower, DefaultPower, DisplayModifier, RegenInterruptTimeMS, ",
                "RegenPeace, RegenCombat, Flags FROM power_type WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_CHR_SPECIALIZATION => concat!(
                "SELECT Name, FemaleName, Description, ID, ClassID, OrderIndex, PetTalentType, Role, Flags, ",
                "SpellIconFileID, PrimaryStatPriority, AnimReplacements, MasterySpellID1, MasterySpellID2 ",
                "FROM chr_specialization WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_CHR_CUSTOMIZATION_DISPLAY_INFO => concat!(
                "SELECT ID, ShapeshiftFormID, DisplayID FROM chr_customization_display_info ",
                "WHERE (`VerifiedBuild` > 0) = ? AND ShapeshiftFormID <> 0"
            ),
            Self::SEL_DIFFICULTY => concat!(
                "SELECT ID, Name, InstanceType, OrderIndex, OldEnumValue, FallbackDifficultyID, ",
                "MinPlayers, MaxPlayers, Flags, ItemContext, ToggleDifficultyID, ",
                "GroupSizeHealthCurveID, GroupSizeDmgCurveID, GroupSizeSpellPointsCurveID ",
                "FROM difficulty WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_ITEM_SPARSE_SELL_PRICE => {
                "SELECT ID, SellPrice FROM item_sparse WHERE (`VerifiedBuild` > 0) = ?"
            }
            // C++ `DB2StorageBase::LoadFromDB` loads official rows
            // (`VerifiedBuild > 0`) first and custom rows second, each in
            // primary-key order, so the effective ItemSparse record is the
            // last one loaded. `SellPrice` stays `INT UNSIGNED`; a `COALESCE`
            // with a literal widens it to DECIMAL, which the u64 reader rejects.
            Self::SEL_ITEM_SELL_PRICE => concat!(
                "SELECT SellPrice FROM item_sparse WHERE ID = ? ",
                "ORDER BY (VerifiedBuild > 0) ASC, VerifiedBuild DESC LIMIT 1",
            ),
            Self::SEL_SKILL_LINE => concat!(
                "SELECT ID, CategoryID, ParentSkillLineID, ParentTierIndex FROM skill_line ",
                "WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_SKILL_LINE_ABILITY => concat!(
                "SELECT RaceMask, ID, SkillLine, Spell, MinSkillLineRank, ClassMask, ",
                "SupercedesSpell, AcquireMethod, TrivialSkillLineRankHigh, ",
                "TrivialSkillLineRankLow, Flags, NumSkillUps, UniqueBit, ",
                "TradeSkillCategoryID, SkillupSkillLineID, CharacterPoints1, ",
                "CharacterPoints2 FROM skill_line_ability WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_SKILL_LINE_X_TRAIT_TREE => concat!(
                "SELECT ID, SkillLineID, TraitTreeID, OrderIndex FROM skill_line_x_trait_tree ",
                "WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_SKILL_RACE_CLASS_INFO => concat!(
                "SELECT ID, RaceMask, SkillID, ClassMask, Flags, Availability, ",
                "MinLevel, SkillTierID FROM skill_race_class_info ",
                "WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_HOTFIX_DATA => {
                "SELECT Id, UniqueId, TableHash, RecordId, Status FROM hotfix_data ORDER BY Id"
            }
            Self::SEL_HOTFIX_BLOB => {
                "SELECT TableHash, RecordId, locale, `Blob` FROM hotfix_blob ORDER BY TableHash"
            }
            Self::SEL_HOTFIX_OPTIONAL_DATA => {
                "SELECT TableHash, RecordId, locale, `Key`, `Data` FROM hotfix_optional_data ORDER BY TableHash"
            }
            Self::SEL_PHASE => "SELECT ID, Flags FROM phase WHERE VerifiedBuild > 0",
            Self::SEL_PHASE_X_PHASE_GROUP => {
                "SELECT ID, PhaseID, PhaseGroupID FROM phase_x_phase_group WHERE VerifiedBuild > 0"
            }
            Self::SEL_UI_MAP_X_MAP_ART => {
                "SELECT ID, PhaseID, UiMapArtID, UiMapID FROM ui_map_x_map_art WHERE VerifiedBuild > 0"
            }
            Self::SEL_LFG_DUNGEONS => concat!(
                "SELECT ID, Name, Description, MinLevel, MaxLevel, TypeID, Subtype, Faction, IconTextureFileID, ",
                "RewardsBgTextureFileID, PopupBgTextureFileID, ExpansionLevel, MapID, DifficultyID, MinGear, GroupID, OrderIndex, RequiredPlayerConditionId, ",
                "TargetLevel, TargetLevelMin, TargetLevelMax, RandomID, ScenarioID, FinalEncounterID, CountTank, CountHealer, CountDamage, MinCountTank, ",
                "MinCountHealer, MinCountDamage, BonusReputationAmount, MentorItemLevel, MentorCharLevel, Flags1, Flags2 FROM lfg_dungeons WHERE VerifiedBuild > 0"
            ),
            Self::SEL_BROADCAST_TEXT => concat!(
                "SELECT `Text`, Text1, ID, LanguageID, ConditionID, EmotesID, Flags, ChatBubbleDurationMs, ",
                "VoiceOverPriorityID, SoundKitID1, SoundKitID2, EmoteID1, EmoteID2, EmoteID3, ",
                "EmoteDelay1, EmoteDelay2, EmoteDelay3 FROM broadcast_text WHERE VerifiedBuild > 0"
            ),
            Self::SEL_BROADCAST_TEXT_LOCALE => concat!(
                "SELECT ID, Text_lang, Text1_lang FROM broadcast_text_locale ",
                "WHERE VerifiedBuild > 0 AND locale = ?"
            ),
            Self::SEL_BROADCAST_TEXT_LOCALE_BY_ID => concat!(
                "SELECT Text_lang FROM broadcast_text_locale WHERE ID = ? AND locale = ? ",
                "ORDER BY (VerifiedBuild > 0) ASC, VerifiedBuild DESC LIMIT 1",
            ),
            Self::SEL_SPELL_INTERRUPTS => concat!(
                "SELECT ID, DifficultyID, InterruptFlags, AuraInterruptFlags1, AuraInterruptFlags2, ",
                "ChannelInterruptFlags1, ChannelInterruptFlags2, SpellID FROM spell_interrupts WHERE (`VerifiedBuild` > 0) = ?"
            ),
            Self::SEL_SPELL_NAME => {
                "SELECT ID, Name FROM spell_name WHERE (`VerifiedBuild` > 0) = ?"
            }
            Self::GENERATED_BASE { sql } => sql,
            Self::GENERATED_MAX_ID { table } => {
                Box::leak(format!("SELECT MAX(ID) + 1 FROM {table}").into_boxed_str())
            }
            Self::GENERATED_LOCALE { table, columns } => Box::leak(
                format!(
                    "SELECT ID, {columns} FROM {table}_locale WHERE (`VerifiedBuild` > 0) = ? AND locale = ?"
                )
                .into_boxed_str(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        HOTFIX_STATEMENT_STRATEGY_LIKE_CPP, HotfixStatementStrategyLikeCpp, HotfixStatements,
    };
    use crate::statements::StatementDef;

    fn cpp_hotfix_database_cpp() -> PathBuf {
        let root = std::env::var_os("RUSTYCORE_CPP_REFERENCE_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/home/server/woltk-trinity-legacy"));
        root.join("src/server/database/Database/Implementation/HotfixDatabase.cpp")
    }

    fn cpp_max_id_tables() -> Vec<String> {
        let contents = std::fs::read_to_string(cpp_hotfix_database_cpp())
            .expect("C++ HotfixDatabase.cpp must be available for parity tests");
        let marker = "SELECT MAX(ID) + 1 FROM ";
        contents
            .lines()
            .filter_map(|line| {
                if !line.contains("PREPARE_MAX_ID_STMT") {
                    return None;
                }
                let start = line.find(marker)? + marker.len();
                let tail = &line[start..];
                let end = tail.find('"')?;
                Some(tail[..end].to_string())
            })
            .collect()
    }

    fn cpp_string_literals(block: &str) -> String {
        let mut output = String::new();
        let bytes = block.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'"' {
                i += 1;
                continue;
            }

            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    if i + 1 < bytes.len() {
                        output.push(bytes[i + 1] as char);
                        i += 2;
                        continue;
                    }
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                output.push(bytes[i] as char);
                i += 1;
            }
        }
        output
    }

    fn cpp_locale_sql() -> Vec<String> {
        let contents = std::fs::read_to_string(cpp_hotfix_database_cpp())
            .expect("C++ HotfixDatabase.cpp must be available for parity tests");
        let mut sql = Vec::new();
        let mut offset = 0;
        while let Some(relative_start) = contents[offset..].find("PREPARE_LOCALE_STMT(") {
            let start = offset + relative_start;
            let Some(relative_end) = contents[start..].find("CONNECTION_SYNCH);") else {
                break;
            };
            let end = start + relative_end + "CONNECTION_SYNCH);".len();
            let block = &contents[start..end];
            if block.contains("SELECT ID") {
                sql.push(cpp_string_literals(block));
            }
            offset = end;
        }
        sql
    }

    fn cpp_base_sql() -> Vec<String> {
        let contents = std::fs::read_to_string(cpp_hotfix_database_cpp())
            .expect("C++ HotfixDatabase.cpp must be available for parity tests");
        let mut sql = Vec::new();
        let mut offset = 0;
        while let Some(relative_start) = contents[offset..].find("PrepareStatement(HOTFIX_SEL_") {
            let start = offset + relative_start;
            let Some(relative_end) = contents[start..].find("CONNECTION_SYNCH);") else {
                break;
            };
            let end = start + relative_end + "CONNECTION_SYNCH);".len();
            let block = &contents[start..end];
            sql.push(cpp_string_literals(block));
            offset = end;
        }
        sql
    }

    fn locale_parts(sql: &str) -> (&str, &str) {
        let rest = sql
            .strip_prefix("SELECT ID, ")
            .expect("C++ locale SQL must select ID first");
        let from = rest
            .find(" FROM ")
            .expect("C++ locale SQL must contain FROM");
        let columns = &rest[..from];
        let table_tail = &rest[from + " FROM ".len()..];
        let table = table_tail
            .strip_suffix("_locale WHERE (`VerifiedBuild` > 0) = ? AND locale = ?")
            .expect("C++ locale SQL must target table_locale with VerifiedBuild and locale");
        (table, columns)
    }

    #[test]
    fn hotfix_strategy_is_control_tables_plus_selected_overlays() {
        assert_eq!(
            HOTFIX_STATEMENT_STRATEGY_LIKE_CPP,
            HotfixStatementStrategyLikeCpp::ControlTablesAndSelectedDb2Overlays
        );
        assert!(HotfixStatements::SEL_HOTFIX_DATA.is_control_table_like_cpp());
        assert!(HotfixStatements::SEL_HOTFIX_BLOB.is_control_table_like_cpp());
        assert!(HotfixStatements::SEL_HOTFIX_OPTIONAL_DATA.is_control_table_like_cpp());
        assert!(!HotfixStatements::SEL_AREA_TABLE.is_control_table_like_cpp());
        assert!(HotfixStatements::SEL_AREA_TABLE.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_VEHICLE_SEAT.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_POWER_TYPE.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_CHR_SPECIALIZATION.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SKILL_LINE.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SKILL_LINE_ABILITY.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SKILL_LINE_X_TRAIT_TREE.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SKILL_RACE_CLASS_INFO.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SPELL_INTERRUPTS.is_selected_overlay_like_cpp());
        assert!(HotfixStatements::SEL_SPELL_NAME.is_selected_overlay_like_cpp());
        assert!(!HotfixStatements::SEL_HOTFIX_DATA.is_selected_overlay_like_cpp());
    }

    #[test]
    fn spell_interrupts_overlay_statement_matches_cpp_columns() {
        assert_eq!(
            HotfixStatements::SEL_SPELL_INTERRUPTS.sql(),
            concat!(
                "SELECT ID, DifficultyID, InterruptFlags, AuraInterruptFlags1, AuraInterruptFlags2, ",
                "ChannelInterruptFlags1, ChannelInterruptFlags2, SpellID FROM spell_interrupts WHERE (`VerifiedBuild` > 0) = ?"
            )
        );
    }

    #[test]
    fn spell_name_overlay_statement_matches_cpp_columns() {
        assert_eq!(
            HotfixStatements::SEL_SPELL_NAME.sql(),
            "SELECT ID, Name FROM spell_name WHERE (`VerifiedBuild` > 0) = ?"
        );
    }

    #[test]
    fn trait_catalog_statements_match_cpp_columns() {
        assert_eq!(
            HotfixStatements::SEL_SPEC_SET_MEMBER.sql(),
            "SELECT ID, ChrSpecializationID, SpecSetID FROM spec_set_member WHERE (`VerifiedBuild` > 0) = ?"
        );
        assert_eq!(
            HotfixStatements::SEL_TRAIT_COND.sql(),
            "SELECT ID, CondType, TraitTreeID, GrantedRanks, QuestID, AchievementID, SpecSetID, TraitNodeGroupID, TraitNodeID, TraitCurrencyID, SpentAmountRequired, Flags, RequiredLevel, FreeSharedStringID, SpendMoreSharedStringID FROM trait_cond WHERE (`VerifiedBuild` > 0) = ?"
        );
        assert_eq!(
            HotfixStatements::SEL_TRAIT_DEFINITION.sql(),
            "SELECT OverrideName, OverrideSubtext, OverrideDescription, ID, SpellID, OverrideIcon, OverridesSpellID, VisibleSpellID FROM trait_definition WHERE (`VerifiedBuild` > 0) = ?"
        );
        assert_eq!(
            HotfixStatements::SEL_TRAIT_TREE_X_TRAIT_CURRENCY.sql(),
            "SELECT ID, `Index`, TraitTreeID, TraitCurrencyID FROM trait_tree_x_trait_currency WHERE (`VerifiedBuild` > 0) = ?"
        );
        assert_eq!(
            HotfixStatements::SEL_TRAIT_CURRENCY_SOURCE_LOCALE.sql(),
            "SELECT ID, Requirement_lang FROM trait_currency_source_locale WHERE (`VerifiedBuild` > 0) = ? AND locale = ?"
        );
        assert_eq!(
            HotfixStatements::SEL_TRAIT_DEFINITION_LOCALE.sql(),
            "SELECT ID, OverrideName_lang, OverrideSubtext_lang, OverrideDescription_lang FROM trait_definition_locale WHERE (`VerifiedBuild` > 0) = ? AND locale = ?"
        );
    }

    #[test]
    fn power_type_overlay_statement_matches_cpp_columns() {
        assert_eq!(
            HotfixStatements::SEL_POWER_TYPE.sql(),
            concat!(
                "SELECT ID, NameGlobalStringTag, CostGlobalStringTag, PowerTypeEnum, MinPower, ",
                "MaxBasePower, CenterPower, DefaultPower, DisplayModifier, RegenInterruptTimeMS, ",
                "RegenPeace, RegenCombat, Flags FROM power_type WHERE (`VerifiedBuild` > 0) = ?"
            )
        );
    }

    #[test]
    fn chr_specialization_overlay_statement_matches_cpp_columns() {
        assert_eq!(
            HotfixStatements::SEL_CHR_SPECIALIZATION.sql(),
            concat!(
                "SELECT Name, FemaleName, Description, ID, ClassID, OrderIndex, PetTalentType, Role, Flags, ",
                "SpellIconFileID, PrimaryStatPriority, AnimReplacements, MasterySpellID1, MasterySpellID2 ",
                "FROM chr_specialization WHERE (`VerifiedBuild` > 0) = ?"
            )
        );
    }

    #[test]
    fn generated_max_id_statements_cover_cpp_hotfix_tables() {
        let tables = cpp_max_id_tables();
        assert_eq!(tables.len(), 325);

        for table in tables {
            let table: &'static str = Box::leak(table.into_boxed_str());
            assert_eq!(
                HotfixStatements::max_id(table).sql(),
                format!("SELECT MAX(ID) + 1 FROM {table}")
            );
        }
    }

    #[test]
    fn generated_base_statements_cover_cpp_hotfix_tables() {
        let statements = cpp_base_sql();
        assert_eq!(statements.len(), 325);

        for cpp_sql in statements {
            let sql: &'static str = Box::leak(cpp_sql.into_boxed_str());
            assert_eq!(HotfixStatements::base(sql).sql(), sql);
            assert!(sql.contains(" WHERE (`VerifiedBuild` > 0) = ?"));
        }
    }

    #[test]
    fn generated_locale_statements_cover_cpp_hotfix_tables() {
        let statements = cpp_locale_sql();
        assert_eq!(statements.len(), 95);

        for cpp_sql in statements {
            let (table, columns) = locale_parts(&cpp_sql);
            let table: &'static str = Box::leak(table.to_string().into_boxed_str());
            let columns: &'static str = Box::leak(columns.to_string().into_boxed_str());
            assert_eq!(HotfixStatements::locale(table, columns).sql(), cpp_sql);
        }
    }
}
