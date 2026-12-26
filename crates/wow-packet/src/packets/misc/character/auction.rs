//! Auction packets.
//!
//! Separated from character.rs under #689.

use super::*;

// ── PlayedTime (SMSG 0x26d5) ─────────────────────────────────────────────────

/// Legacy empty `WorldPackets::AuctionHouse::AuctionListItems` unit marker.
///
/// Kept intact for existing unit-test callers; live `3.4.3.54261` wire decode
/// uses [`AuctionListItemsRequest`] (`0x34CD`, client writer `0x14075bda0` -> `0x140750000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuctionListItems;

impl ClientPacket for AuctionListItems {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionListItems;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// Hard cap on `KnownPets` bitmask bytes in `CMSG_AUCTION_LIST_ITEMS` to prevent
/// unbounded allocation from malformed client frames.
pub const AUCTION_LIST_MAX_KNOWN_PETS_BYTES_LIKE_CPP: usize = 4096;

/// Hard cap on trailing sort `Data` bytes in `CMSG_AUCTION_LIST_ITEMS`.
pub const AUCTION_LIST_MAX_SORT_DATA_BYTES_LIKE_CPP: usize = 4096;

/// Subclass + inventory-type mask entry inside [`AuctionListFilterClass`].
///
/// Exact `3.4.3.54261` wire layout (`0x140750290..0x1407502b6`):
/// `inv_type_mask: u64` (LE), `item_subclass: i32` (LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuctionListFilterSubClass {
    pub inv_type_mask: u64,
    pub item_subclass: i32,
}

/// Class filter entry inside [`AuctionListItemsRequest`].
///
/// Exact `3.4.3.54261` wire layout (`0x140750240..0x1407502dc`):
/// `item_class: i32` (LE), `sub_class_filters.len()` (5 bits via `0x140758ba0`),
/// `flush_bits()`, then `[AuctionListFilterSubClass; sub_count]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListFilterClass {
    pub item_class: i32,
    pub sub_class_filters: Vec<AuctionListFilterSubClass>,
}

/// One decoded sort criterion from [`AuctionListItemsRequest::data`].
///
/// Each pair in `data` is `[column: u8, reverse: u8]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuctionListSortCriterion {
    pub column: u8,
    pub reverse: bool,
}

/// Exact `3.4.3.54261` `CMSG_AUCTION_LIST_ITEMS` (`0x34CD`, client writer `0x14075bda0` -> `0x140750000`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListItemsRequest {
    pub auctioneer: ObjectGuid,
    pub offset: u32,
    pub min_level: u8,
    pub max_level: u8,
    pub quality: i32,
    pub sort_count: u8,
    pub max_pet_level: i8,
    pub known_pets: Vec<u8>,
    pub name: String,
    pub only_usable: bool,
    pub exact_match: bool,
    pub tainted_by: Option<AuctionAddonInfo>,
    pub class_filters: Vec<AuctionListFilterClass>,
    pub data: Vec<u8>,
}

impl AuctionListItemsRequest {
    /// Decode sort pairs `[column: u8, reverse: u8]` from `sort_count` + `data`.
    #[must_use]
    pub fn sorts(&self) -> Vec<AuctionListSortCriterion> {
        self.data
            .chunks_exact(2)
            .take(usize::from(self.sort_count))
            .map(|pair| AuctionListSortCriterion {
                column: pair[0],
                reverse: pair[1] != 0,
            })
            .collect()
    }
}

impl ClientPacket for AuctionListItemsRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionListItems;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        // 0x140750016..0x1407500a6: fixed fields + KnownPets byte array.
        let auctioneer = pkt.read_packed_guid()?;
        let offset = pkt.read_uint32()?;
        let min_level = pkt.read_uint8()?;
        let max_level = pkt.read_uint8()?;
        let quality = pkt.read_int32()?;
        let sort_count = pkt.read_uint8()?;
        let known_pets_len = pkt.read_uint32()? as usize;
        if known_pets_len > AUCTION_LIST_MAX_KNOWN_PETS_BYTES_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: known_pets_len,
                max: AUCTION_LIST_MAX_KNOWN_PETS_BYTES_LIKE_CPP,
            });
        }
        let max_pet_level = pkt.read_int8()?;
        let known_pets = pkt.read_bytes(known_pets_len)?;

        // 0x1407500a8..0x14075014b: BitStream #1 (has_tainted_by: 1b, name_len: 8b, flush) + name.
        let has_tainted_by = pkt.read_bit()?;
        let name_len = pkt.read_bits(8)? as usize;
        pkt.reset_bits();
        let name = pkt.read_string(name_len)?;

        // 0x140750150..0x1407501ec: BitStream #2 (class_filters.len: 3b, only_usable: 1b, exact_match: 1b, flush).
        let class_filters_len = pkt.read_bits(3)? as usize;
        let only_usable = pkt.read_bit()?;
        let exact_match = pkt.read_bit()?;
        pkt.reset_bits();

        // 0x1407501f1..0x14075020d: optional AddOnInfo.
        let tainted_by = if has_tainted_by {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };

        // 0x140750211..0x1407502e2: class_filters array.
        let mut class_filters = Vec::with_capacity(class_filters_len);
        for _ in 0..class_filters_len {
            let item_class = pkt.read_int32()?;
            let sub_count = pkt.read_bits(5)? as usize;
            pkt.reset_bits();
            let mut sub_class_filters = Vec::with_capacity(sub_count);
            for _ in 0..sub_count {
                let inv_type_mask = pkt.read_uint64()?;
                let item_subclass = pkt.read_int32()?;
                sub_class_filters.push(AuctionListFilterSubClass {
                    inv_type_mask,
                    item_subclass,
                });
            }
            class_filters.push(AuctionListFilterClass {
                item_class,
                sub_class_filters,
            });
        }

        // 0x1407502ef..0x14075030f: trailing sort data length + raw bytes.
        let data_len = pkt.read_uint32()? as usize;
        if data_len > AUCTION_LIST_MAX_SORT_DATA_BYTES_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: data_len,
                max: AUCTION_LIST_MAX_SORT_DATA_BYTES_LIKE_CPP,
            });
        }
        let data = pkt.read_bytes(data_len)?;

        Ok(Self {
            auctioneer,
            offset,
            min_level,
            max_level,
            quality,
            sort_count,
            max_pet_level,
            known_pets,
            name,
            only_usable,
            exact_match,
            tainted_by,
            class_filters,
            data,
        })
    }
}

/// Exact `3.4.3.54261` `CMSG_AUCTION_LIST_OWNER_ITEMS` (`0x34CF`, client writer `0x14075bde0` -> `0x140750330`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListOwnerItemsRequest {
    pub auctioneer: ObjectGuid,
    pub offset: u32,
    pub tainted_by: Option<AuctionAddonInfo>,
}

impl ClientPacket for AuctionListOwnerItemsRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionListOwnerItems;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let auctioneer = pkt.read_packed_guid()?;
        let offset = pkt.read_uint32()?;
        let has_tainted_by = pkt.read_bit()?;
        pkt.reset_bits();
        let tainted_by = if has_tainted_by {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };

        Ok(Self {
            auctioneer,
            offset,
            tainted_by,
        })
    }
}

/// Exact `3.4.3.54261` `CMSG_AUCTION_LIST_BIDDER_ITEMS` (`0x34D0`, client writer `0x14075bca0` + `0x140758d20`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListBidderItemsRequest {
    pub auctioneer: ObjectGuid,
    pub offset: u32,
    pub tainted_by: Option<AuctionAddonInfo>,
    pub outbid_ids: Vec<u32>,
}

impl ClientPacket for AuctionListBidderItemsRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionListBidderItems;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let auctioneer = pkt.read_packed_guid()?;
        let offset = pkt.read_uint32()?;
        // 0x140758d20 writes OutbidCount in 7 bits, followed by 1-bit has_addon -> 1 byte total.
        let outbid_count = pkt.read_bits(7)? as usize;
        let has_tainted_by = pkt.read_bit()?;
        pkt.reset_bits();
        let tainted_by = if has_tainted_by {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };
        let mut outbid_ids = Vec::with_capacity(outbid_count);
        for _ in 0..outbid_count {
            outbid_ids.push(pkt.read_uint32()?);
        }

        Ok(Self {
            auctioneer,
            offset,
            tainted_by,
            outbid_ids,
        })
    }
}

/// Exact `3.4.3.54261` `CMSG_AUCTION_LIST_PENDING_SALES` (`0x34D2`, client writer `0x14075be70`).
///
/// 0-byte payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuctionListPendingSalesRequest;

impl ClientPacket for AuctionListPendingSalesRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionListPendingSales;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionReplicateItems`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionReplicateItems {
    pub auctioneer: ObjectGuid,
    pub change_number_global: u32,
    pub change_number_cursor: u32,
    pub change_number_tombstone: u32,
    pub count: u32,
    pub tainted_by: Option<AuctionAddonInfo>,
}

impl ClientPacket for AuctionReplicateItems {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionReplicateItems;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let auctioneer = pkt.read_packed_guid()?;
        let change_number_global = pkt.read_uint32()?;
        let change_number_cursor = pkt.read_uint32()?;
        let change_number_tombstone = pkt.read_uint32()?;
        let count = pkt.read_uint32()?;
        let tainted_by = if pkt.read_bit()? {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };

        Ok(Self {
            auctioneer,
            change_number_global,
            change_number_cursor,
            change_number_tombstone,
            count,
            tainted_by,
        })
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionRemoveItem`. The 3.4.3.54261 client writes
/// `guid, u32 AuctionID, bit TaintedBy, flush, [AddOnInfo]`; the verified 14-byte fixture and
/// reader analysis are documented in `docs/audits/auction-packets-54261.md` (contributor evidence).
/// No item ID is present in this client's packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionRemoveItem {
    pub auctioneer: ObjectGuid,
    pub auction_id: i32,
    pub tainted_by: Option<AuctionAddonInfo>,
}

impl ClientPacket for AuctionRemoveItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionRemoveItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let auctioneer = pkt.read_packed_guid()?;
        let auction_id = pkt.read_int32()?;
        let tainted_by = if pkt.read_bit()? {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };

        Ok(Self {
            auctioneer,
            auction_id,
            tainted_by,
        })
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionItemForSale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuctionItemForSale {
    pub guid: ObjectGuid,
    pub use_count: u32,
}

impl AuctionItemForSale {
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            guid: pkt.read_packed_guid()?,
            use_count: pkt.read_uint32()?,
        })
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionSellItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionSellItem {
    pub auctioneer: ObjectGuid,
    pub min_bid: u64,
    pub buyout_price: u64,
    pub runtime: u32,
    pub tainted_by: Option<AuctionAddonInfo>,
    pub items: Vec<AuctionItemForSale>,
}

impl ClientPacket for AuctionSellItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionSellItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let auctioneer = pkt.read_packed_guid()?;
        let min_bid = pkt.read_uint64()?;
        let buyout_price = pkt.read_uint64()?;
        let runtime = pkt.read_uint32()?;
        let tainted_by_present = pkt.read_bit()?;
        let item_count = pkt.read_bits(6)? as usize;
        let tainted_by = if tainted_by_present {
            Some(AuctionAddonInfo::read(pkt)?)
        } else {
            None
        };
        let mut items = Vec::with_capacity(item_count);
        for _ in 0..item_count {
            items.push(AuctionItemForSale::read(pkt)?);
        }

        Ok(Self {
            auctioneer,
            min_bid,
            buyout_price,
            runtime,
            tainted_by,
            items,
        })
    }
}

/// SMSG_AUCTION_LIST_BIDDER_ITEMS_RESULT — empty bidder list.
pub struct AuctionListBidderItemsResult;

impl ServerPacket for AuctionListBidderItemsResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListBidderItemsResult;
    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(0); // Items.Count
        pkt.write_int32(0); // TotalCount
        pkt.write_int32(0); // DesiredDelay (ms)
    }
}

/// SMSG_AUCTION_LIST_OWNER_ITEMS_RESULT — empty owner list.
pub struct AuctionListOwnerItemsResult;

impl ServerPacket for AuctionListOwnerItemsResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListOwnerItemsResult;
    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(0); // Items.Count
        pkt.write_int32(0); // TotalCount
        pkt.write_int32(0); // DesiredDelay
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionableTokenSell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuctionableTokenSell;

impl ClientPacket for AuctionableTokenSell {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionableTokenSell;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionableTokenSellAtMarketPrice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuctionableTokenSellAtMarketPrice;

impl ClientPacket for AuctionableTokenSellAtMarketPrice {
    const OPCODE: ClientOpcodes = ClientOpcodes::AuctionableTokenSellAtMarketPrice;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

#[cfg(test)]
mod tests_54261 {
    use super::*;
    use wow_core::guid::HighGuid;

    fn write_addon_taint(
        pkt: &mut WorldPacket,
        name: &str,
        version: &str,
        loaded: bool,
        disabled: bool,
    ) {
        let name_wire_len = if name.is_empty() {
            0
        } else {
            name.len() as u32 + 1
        };
        let version_wire_len = if version.is_empty() {
            0
        } else {
            version.len() as u32 + 1
        };
        pkt.write_bits(name_wire_len, 10);
        pkt.write_bits(version_wire_len, 10);
        pkt.write_bit(loaded);
        pkt.write_bit(disabled);
        pkt.flush_bits();
        if !name.is_empty() {
            pkt.write_cstring(name);
        }
        if !version.is_empty() {
            pkt.write_cstring(version);
        }
    }

    #[test]
    fn auction_list_items_54261_exact_disasm_roundtrip_with_filters_sorts_and_addon() {
        let auctioneer =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 8_719, 101);
        let name = "Frostweave";
        let mut pkt = WorldPacket::new_empty();

        // Mirror exact client writer 0x140750000 byte-for-byte.
        pkt.write_packed_guid(&auctioneer);
        pkt.write_uint32(50); // Offset
        pkt.write_uint8(70); // MinLevel
        pkt.write_uint8(80); // MaxLevel
        pkt.write_int32(2); // Quality (Uncommon+)
        pkt.write_uint8(2); // SortCount
        pkt.write_uint32(3); // KnownPets.len()
        pkt.write_int8(25); // MaxPetLevel
        pkt.write_bytes(&[0x01, 0x80, 0xFF]); // KnownPets

        // BitStream #1 (0x1407500a8..0x14075012b): 1-bit has_addon + 8-bit name_len + flush.
        let name_len = name.len() as u8; // 10 = 0b0000_1010
        let bs1_b0 = 0x80u8 | (name_len >> 1);
        let bs1_b1 = (name_len & 1) << 7;
        pkt.write_uint8(bs1_b0);
        pkt.write_uint8(bs1_b1);
        pkt.write_string(name);

        // BitStream #2 (0x140750150..0x1407501ec): 3-bit class_filters.len (2) + 1-bit only_usable (1) + 1-bit exact_match (1).
        // (2 << 5) | (1 << 4) | (1 << 3) = 0b0101_1000 = 0x58
        pkt.write_uint8(0x58);

        // Optional AddOnInfo (0x1407501f1..0x14075020d).
        write_addon_taint(&mut pkt, "Auctionator", "10.2", true, false);

        // ClassFilter #0: Weapon (2) with 1 SubClassFilter (Sword=7, inv_type_mask=0x2000).
        pkt.write_int32(2);
        pkt.write_uint8(1u8 << 3); // 5-bit count=1 flushed to MSB
        pkt.write_uint64(1u64 << 13);
        pkt.write_int32(7);

        // ClassFilter #1: Trade Goods (7) with 0 SubClassFilters.
        pkt.write_int32(7);
        pkt.write_uint8(0); // 5-bit count=0 flushed

        // Trailing sort Data (0x1407502ef..0x14075030f): [col=2, rev=0, col=0, rev=1].
        let sort_data = [2u8, 0, 0, 1];
        pkt.write_uint32(sort_data.len() as u32);
        pkt.write_bytes(&sort_data);
        pkt.reset_read();

        let req = AuctionListItemsRequest::read(&mut pkt).unwrap();
        assert_eq!(pkt.remaining(), 0);
        assert_eq!(req.auctioneer, auctioneer);
        assert_eq!(req.offset, 50);
        assert_eq!(req.min_level, 70);
        assert_eq!(req.max_level, 80);
        assert_eq!(req.quality, 2);
        assert_eq!(req.sort_count, 2);
        assert_eq!(req.max_pet_level, 25);
        assert_eq!(req.known_pets, vec![0x01, 0x80, 0xFF]);
        assert_eq!(req.name, "Frostweave");
        assert!(req.only_usable);
        assert!(req.exact_match);
        assert_eq!(
            req.tainted_by,
            Some(AuctionAddonInfo {
                name: "Auctionator".to_string(),
                version: "10.2".to_string(),
                loaded: true,
                disabled: false,
            })
        );
        assert_eq!(
            req.class_filters,
            vec![
                AuctionListFilterClass {
                    item_class: 2,
                    sub_class_filters: vec![AuctionListFilterSubClass {
                        inv_type_mask: 1u64 << 13,
                        item_subclass: 7,
                    }],
                },
                AuctionListFilterClass {
                    item_class: 7,
                    sub_class_filters: Vec::new(),
                },
            ]
        );
        assert_eq!(req.data, sort_data);
        assert_eq!(
            req.sorts(),
            vec![
                AuctionListSortCriterion {
                    column: 2,
                    reverse: false,
                },
                AuctionListSortCriterion {
                    column: 0,
                    reverse: true,
                },
            ]
        );
    }

    #[test]
    fn auction_list_items_54261_empty_name_no_addon_odd_length_bit_boundary() {
        let auctioneer = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 8_719, 1);
        let name = "Cloth"; // odd len = 5 -> tests low bit in byte 1!
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&auctioneer);
        pkt.write_uint32(0);
        pkt.write_uint8(0);
        pkt.write_uint8(0);
        pkt.write_int32(-1);
        pkt.write_uint8(0);
        pkt.write_uint32(0);
        pkt.write_int8(0);
        // BitStream #1: has_addon=0, name_len=5 (0b0000_0101) -> byte0 = 0x02, byte1 = 0x80.
        pkt.write_uint8(0x02);
        pkt.write_uint8(0x80);
        pkt.write_string(name);
        // BitStream #2: class_filters=0, only_usable=0, exact_match=1 -> (1 << 3) = 0x08.
        pkt.write_uint8(0x08);
        pkt.write_uint32(0); // data_len = 0
        pkt.reset_read();

        let req = AuctionListItemsRequest::read(&mut pkt).unwrap();
        assert_eq!(pkt.remaining(), 0);
        assert_eq!(req.quality, -1);
        assert_eq!(req.name, "Cloth");
        assert!(!req.only_usable);
        assert!(req.exact_match);
        assert!(req.tainted_by.is_none());
        assert!(req.class_filters.is_empty());
        assert!(req.sorts().is_empty());
    }

    #[test]
    fn auction_list_items_54261_rejects_excessive_known_pets_capacity() {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&ObjectGuid::EMPTY);
        pkt.write_uint32(0);
        pkt.write_uint8(0);
        pkt.write_uint8(0);
        pkt.write_int32(-1);
        pkt.write_uint8(0);
        pkt.write_uint32((AUCTION_LIST_MAX_KNOWN_PETS_BYTES_LIKE_CPP + 1) as u32);
        pkt.reset_read();

        assert!(matches!(
            AuctionListItemsRequest::read(&mut pkt),
            Err(PacketError::InvalidArrayCapacity { .. })
        ));
    }

    #[test]
    fn auction_list_owner_items_54261_decodes_with_and_without_addon() {
        let auctioneer =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 8_719, 12);

        // Without addon: guid, offset u32, 0x00 bit byte.
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&auctioneer);
        pkt.write_uint32(10);
        pkt.write_uint8(0x00);
        pkt.reset_read();
        let req = AuctionListOwnerItemsRequest::read(&mut pkt).unwrap();
        assert_eq!(pkt.remaining(), 0);
        assert_eq!(req.auctioneer, auctioneer);
        assert_eq!(req.offset, 10);
        assert!(req.tainted_by.is_none());

        // With addon: guid, offset u32, 0x80 bit byte, AddOnInfo.
        let mut pkt2 = WorldPacket::new_empty();
        pkt2.write_packed_guid(&auctioneer);
        pkt2.write_uint32(0);
        pkt2.write_uint8(0x80);
        write_addon_taint(&mut pkt2, "TSM", "4.12", true, false);
        pkt2.reset_read();
        let req2 = AuctionListOwnerItemsRequest::read(&mut pkt2).unwrap();
        assert_eq!(pkt2.remaining(), 0);
        assert_eq!(req2.auctioneer, auctioneer);
        assert_eq!(req2.tainted_by.as_ref().unwrap().name, "TSM");

        // Truncated (missing offset/bit) fails strictly.
        let mut truncated = WorldPacket::new_empty();
        truncated.write_packed_guid(&auctioneer);
        truncated.reset_read();
        assert!(AuctionListOwnerItemsRequest::read(&mut truncated).is_err());
    }

    #[test]
    fn auction_list_bidder_items_54261_decodes_7bit_count_plus_1bit_addon_byte() {
        let auctioneer =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 8_719, 33);
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&auctioneer);
        pkt.write_uint32(5); // Offset
        // Exact 0x140758d20 (7 bits) + 1-bit has_addon: count=3, has_addon=true -> (3 << 1) | 1 = 0x07.
        pkt.write_uint8(0x07);
        write_addon_taint(&mut pkt, "Aux", "1.0", true, true);
        pkt.write_uint32(1001);
        pkt.write_uint32(2002);
        pkt.write_uint32(3003);
        pkt.reset_read();

        let req = AuctionListBidderItemsRequest::read(&mut pkt).unwrap();
        assert_eq!(pkt.remaining(), 0);
        assert_eq!(req.auctioneer, auctioneer);
        assert_eq!(req.offset, 5);
        assert_eq!(req.outbid_ids, vec![1001, 2002, 3003]);
        assert_eq!(
            req.tainted_by,
            Some(AuctionAddonInfo {
                name: "Aux".to_string(),
                version: "1.0".to_string(),
                loaded: true,
                disabled: true,
            })
        );

        // No addon, 2 outbids: (2 << 1) | 0 = 0x04.
        let mut pkt2 = WorldPacket::new_empty();
        pkt2.write_packed_guid(&auctioneer);
        pkt2.write_uint32(0);
        pkt2.write_uint8(0x04);
        pkt2.write_uint32(77);
        pkt2.write_uint32(88);
        pkt2.reset_read();
        let req2 = AuctionListBidderItemsRequest::read(&mut pkt2).unwrap();
        assert_eq!(pkt2.remaining(), 0);
        assert!(req2.tainted_by.is_none());
        assert_eq!(req2.outbid_ids, vec![77, 88]);
    }

    #[test]
    fn auction_list_pending_sales_54261_decodes_empty_payload() {
        let mut pkt = WorldPacket::new_empty();
        let req = AuctionListPendingSalesRequest::read(&mut pkt).unwrap();
        assert_eq!(req, AuctionListPendingSalesRequest);
        assert_eq!(pkt.remaining(), 0);
    }
}
