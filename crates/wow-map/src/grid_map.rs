//! GridMap — parser and terrain/area/liquid query for a single TrinityCore `.map` tile.
//!
//! Faithful port of `GridMap::loadAreaData`, `loadHeightData`, `loadLiquidData`,
//! `getArea`, `getHeightFrom{Float,Uint16,Uint8,Flat}`, `isHole`, and the
//! data-independent geometry half of `GetLiquidStatus` from legacy C++
//! (`src/server/game/Maps/GridMap.cpp`) for WoW 3.4.3.
//! Tile files are `maps/{mapId:04}_{gridX:02}_{gridY:02}.map`, magic `"MAPS"` v10
//! (`src/common/Collision/Maps/MapDefines.{h,cpp}`).

// C++ GridDefines.h
const MAP_RESOLUTION: i32 = 128;
const SIZE_OF_GRIDS: f32 = 533.333_3;
const CENTER_GRID_ID: f32 = 32.0;

/// C++ `INVALID_HEIGHT` sentinel (GridDefines.h) — "no terrain height here".
pub const INVALID_HEIGHT: f32 = -100_000.0;

/// C++ `GROUND_LEVEL_OFFSET_HACK` (`GridMap.cpp:596`).
const GROUND_LEVEL_OFFSET_HACK: f32 = 0.02;

const MAP_MAGIC: [u8; 4] = *b"MAPS";
const MAP_VERSION_MAGIC: u32 = 10;
const AREA_MAGIC: [u8; 4] = *b"AREA";
const HEIGHT_MAGIC: [u8; 4] = *b"MHGT";
const LIQUID_MAGIC: [u8; 4] = *b"MLIQ";

// map_areaHeader flags (MapDefines.h)
const FLAG_AREA_NO_AREA: u16 = 0x0001;

// map_heightHeaderFlags (MapDefines.h)
const FLAG_NO_HEIGHT: u32 = 0x0001;
const FLAG_HEIGHT_AS_INT16: u32 = 0x0002;
const FLAG_HEIGHT_AS_INT8: u32 = 0x0004;

// map_liquidHeaderFlags (MapDefines.h)
const FLAG_LIQUID_NO_TYPE: u8 = 0x01;
const FLAG_LIQUID_NO_HEIGHT: u8 = 0x02;

// V9 = 129x129 corner grid, V8 = 128x128 cell-center grid.
const V9_SIZE: usize = 129 * 129;
const V8_SIZE: usize = 128 * 128;
const AREA_MAP_SIZE: usize = 16 * 16;
const LIQUID_CELLS_SIZE: usize = 16 * 16;
const HOLES_SIZE: usize = 16 * 16 * 8;

/// Raw `.map` liquid sample before DB2 `LiquidType.db2` / `AreaTable.db2` resolution.
///
/// Keeps `wow-map` decoupled from `wow-data` while preserving every geometric input
/// `GridMap::GetLiquidStatus` (`GridMap.cpp:599-694`) needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawGridLiquidSampleLikeCpp {
    pub entry: u32,
    pub raw_flags: u8,
    pub liquid_level: f32,
    pub ground_level: f32,
    pub area_id: u16,
}

#[derive(Debug)]
struct LiquidDataChunk {
    global_flags: u8,
    global_entry: u16,
    offset_x: u8,
    offset_y: u8,
    width: u8,
    height: u8,
    global_level: f32,
    entry_map: Option<Vec<u16>>,
    flags_map: Option<Vec<u8>>,
    height_map: Option<Vec<f32>>,
}

/// Packed height storage, mirroring the three C++ on-disk encodings + the flat case.
#[derive(Debug)]
enum Heights {
    /// `NoHeight` flag: every query returns `grid_height`.
    Flat,
    Float {
        v9: Vec<f32>,
        v8: Vec<f32>,
    },
    Int16 {
        v9: Vec<u16>,
        v8: Vec<u16>,
        mult: f32,
    },
    Int8 {
        v9: Vec<u8>,
        v8: Vec<u8>,
        mult: f32,
    },
}

/// One parsed `.map` terrain tile's height, area, and liquid data.
#[derive(Debug)]
pub struct GridMap {
    grid_area: u16,
    area_map: Option<Vec<u16>>,
    grid_height: f32,
    heights: Heights,
    liquid: Option<LiquidDataChunk>,
    /// 16*16*8 hole bitmask, when the tile has holes.
    holes: Option<Vec<u8>>,
}

/// Minimal little-endian reader over the `.map` bytes.
struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    fn u8_at(&self, off: usize) -> Option<u8> {
        self.buf.get(off).copied()
    }
    fn u16_at(&self, off: usize) -> Option<u16> {
        let b = self.buf.get(off..off + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32_at(&self, off: usize) -> Option<u32> {
        let b = self.buf.get(off..off + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32_at(&self, off: usize) -> Option<f32> {
        Some(f32::from_bits(self.u32_at(off)?))
    }
    fn tag_at(&self, off: usize) -> Option<[u8; 4]> {
        let b = self.buf.get(off..off + 4)?;
        Some([b[0], b[1], b[2], b[3]])
    }
}

impl GridMap {
    /// Parse a `.map` tile from its raw bytes, loading `MHGT` (required) plus
    /// optional `AREA`, `MLIQ`, and hole chunks.
    ///
    /// Returns `None` if the file magic/version is wrong, the height magic is
    /// wrong, or any present chunk arrays are truncated — mirroring C++ `loadData`.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<GridMap> {
        let r = Reader { buf: bytes };

        // map_fileheader (MapDefines.h): magic[4], version, build, then 4 (offset,size)
        // pairs (area, height, liquid, holes).
        if r.tag_at(0)? != MAP_MAGIC || r.u32_at(4)? != MAP_VERSION_MAGIC {
            return None;
        }
        let area_offset = r.u32_at(12)? as usize;
        let area_size = r.u32_at(16)? as usize;
        let height_offset = r.u32_at(20)? as usize;
        let liquid_offset = r.u32_at(28)? as usize;
        let liquid_size = r.u32_at(32)? as usize;
        let holes_offset = r.u32_at(36)? as usize;
        let holes_size = r.u32_at(40)? as usize;

        // Optional map_areaHeader (`GridMap::loadAreaData`, `GridMap.cpp:138-154`):
        // magic[4] = "AREA", flags(u16), gridArea(u16), then u16[256] when !(flags & NoArea).
        let (grid_area, area_map) = if area_offset != 0 && area_size != 0 {
            if r.tag_at(area_offset)? != AREA_MAGIC {
                return None;
            }
            let area_flags = r.u16_at(area_offset + 4)?;
            let grid_area = r.u16_at(area_offset + 6)?;
            let map = if area_flags & FLAG_AREA_NO_AREA == 0 {
                Some(read_u16_array(&r, area_offset + 8, AREA_MAP_SIZE)?)
            } else {
                None
            };
            (grid_area, map)
        } else {
            (0, None)
        };

        // map_heightHeader: magic[4], flags(u32), gridHeight(f32), gridMaxHeight(f32).
        if r.tag_at(height_offset)? != HEIGHT_MAGIC {
            return None;
        }
        let flags = r.u32_at(height_offset + 4)?;
        let grid_height = r.f32_at(height_offset + 8)?;
        let grid_max_height = r.f32_at(height_offset + 12)?;
        let data_off = height_offset + 16;

        let heights = if flags & FLAG_NO_HEIGHT != 0 {
            Heights::Flat
        } else if flags & FLAG_HEIGHT_AS_INT16 != 0 {
            let v9 = read_u16_array(&r, data_off, V9_SIZE)?;
            let v8 = read_u16_array(&r, data_off + V9_SIZE * 2, V8_SIZE)?;
            Heights::Int16 {
                v9,
                v8,
                mult: (grid_max_height - grid_height) / 65535.0,
            }
        } else if flags & FLAG_HEIGHT_AS_INT8 != 0 {
            let v9 = bytes.get(data_off..data_off + V9_SIZE)?.to_vec();
            let v8 = bytes
                .get(data_off + V9_SIZE..data_off + V9_SIZE + V8_SIZE)?
                .to_vec();
            Heights::Int8 {
                v9,
                v8,
                mult: (grid_max_height - grid_height) / 255.0,
            }
        } else {
            let v9 = read_f32_array(&r, data_off, V9_SIZE)?;
            let v8 = read_f32_array(&r, data_off + V9_SIZE * 4, V8_SIZE)?;
            Heights::Float { v9, v8 }
        };

        // Optional map_liquidHeader (`GridMap::loadLiquidData`, `GridMap.cpp:245-302`):
        // magic[4] = "MLIQ", flags(u8), liquidFlags(u8), liquidType(u16),
        // offsetX(u8), offsetY(u8), width(u8), height(u8), liquidLevel(f32).
        let liquid = if liquid_offset != 0 && liquid_size != 0 {
            if r.tag_at(liquid_offset)? != LIQUID_MAGIC {
                return None;
            }
            let liq_flags = r.u8_at(liquid_offset + 4)?;
            let global_flags = r.u8_at(liquid_offset + 5)?;
            let global_entry = r.u16_at(liquid_offset + 6)?;
            let offset_x = r.u8_at(liquid_offset + 8)?;
            let offset_y = r.u8_at(liquid_offset + 9)?;
            let width = r.u8_at(liquid_offset + 10)?;
            let height = r.u8_at(liquid_offset + 11)?;
            let global_level = r.f32_at(liquid_offset + 12)?;
            let mut cursor = liquid_offset + 16;

            let (entry_map, flags_map) = if liq_flags & FLAG_LIQUID_NO_TYPE == 0 {
                let entries = read_u16_array(&r, cursor, LIQUID_CELLS_SIZE)?;
                cursor += LIQUID_CELLS_SIZE * 2;
                let cell_flags = bytes.get(cursor..cursor + LIQUID_CELLS_SIZE)?.to_vec();
                cursor += LIQUID_CELLS_SIZE;
                (Some(entries), Some(cell_flags))
            } else {
                (None, None)
            };

            let height_map = if liq_flags & FLAG_LIQUID_NO_HEIGHT == 0 {
                let count = usize::from(width) * usize::from(height);
                Some(read_f32_array(&r, cursor, count)?)
            } else {
                None
            };

            Some(LiquidDataChunk {
                global_flags,
                global_entry,
                offset_x,
                offset_y,
                width,
                height,
                global_level,
                entry_map,
                flags_map,
                height_map,
            })
        } else {
            None
        };

        let holes = if holes_size != 0 {
            Some(bytes.get(holes_offset..holes_offset + HOLES_SIZE)?.to_vec())
        } else {
            None
        };

        Some(GridMap {
            grid_area,
            area_map,
            grid_height,
            heights,
            liquid,
            holes,
        })
    }

    /// Port of `GridMap::getArea` (`GridMap.cpp:365-378`).
    #[must_use]
    pub fn get_area(&self, x: f32, y: f32) -> u16 {
        let Some(area_map) = &self.area_map else {
            return self.grid_area;
        };
        let lx = (16.0 * (CENTER_GRID_ID - x / SIZE_OF_GRIDS)) as i32 & 15;
        let ly = (16.0 * (CENTER_GRID_ID - y / SIZE_OF_GRIDS)) as i32 & 15;
        area_map[lx as usize * 16 + ly as usize]
    }

    /// Port of the geometry half of `GridMap::GetLiquidStatus` (`GridMap.cpp:599-660`).
    ///
    /// Returns `None` when the cell has no liquid, `(x, y)` falls outside the
    /// sub-grid liquid rect, or `liquid_level` / `z` sits below `ground_level - 0.02`.
    #[must_use]
    pub fn sample_liquid_raw(&self, x: f32, y: f32, z: f32) -> Option<RawGridLiquidSampleLikeCpp> {
        let liq = self.liquid.as_ref()?;
        if liq.global_flags == 0 && liq.flags_map.is_none() {
            return None;
        }

        let cx = MAP_RESOLUTION as f32 * (CENTER_GRID_ID - x / SIZE_OF_GRIDS);
        let cy = MAP_RESOLUTION as f32 * (CENTER_GRID_ID - y / SIZE_OF_GRIDS);
        let x_int = cx as i32 & (MAP_RESOLUTION - 1);
        let y_int = cy as i32 & (MAP_RESOLUTION - 1);

        let cell_idx = ((x_int >> 3) * 16 + (y_int >> 3)) as usize;
        let raw_flags = liq
            .flags_map
            .as_ref()
            .map_or(liq.global_flags, |m| m[cell_idx]);
        let entry = u32::from(
            liq.entry_map
                .as_ref()
                .map_or(liq.global_entry, |m| m[cell_idx]),
        );
        if raw_flags == 0 {
            return None;
        }

        let liquid_level = if let Some(height_map) = &liq.height_map {
            let lx_int = x_int - i32::from(liq.offset_y);
            let ly_int = y_int - i32::from(liq.offset_x);
            if lx_int < 0
                || lx_int >= i32::from(liq.height)
                || ly_int < 0
                || ly_int >= i32::from(liq.width)
            {
                return None;
            }
            height_map[lx_int as usize * usize::from(liq.width) + ly_int as usize]
        } else {
            liq.global_level
        };

        let ground_level = self.get_height(x, y);
        if liquid_level < ground_level - GROUND_LEVEL_OFFSET_HACK
            || z < ground_level - GROUND_LEVEL_OFFSET_HACK
        {
            return None;
        }

        Some(RawGridLiquidSampleLikeCpp {
            entry,
            raw_flags,
            liquid_level,
            ground_level,
            area_id: self.get_area(x, y),
        })
    }

    /// Terrain height at world `(x, y)` for this tile, or [`INVALID_HEIGHT`] in a hole.
    ///
    /// Port of `GridMap::getHeightFrom*` (GridMap.cpp). The interpolation is
    /// identical across encodings (triangle pick + linear solve); only the source
    /// type and the int→world scale differ.
    #[must_use]
    pub fn get_height(&self, x: f32, y: f32) -> f32 {
        if let Heights::Flat = self.heights {
            return self.grid_height;
        }

        let gx = MAP_RESOLUTION as f32 * (CENTER_GRID_ID - x / SIZE_OF_GRIDS);
        let gy = MAP_RESOLUTION as f32 * (CENTER_GRID_ID - y / SIZE_OF_GRIDS);
        let xi_raw = gx as i32;
        let yi_raw = gy as i32;
        let fx = gx - xi_raw as f32;
        let fy = gy - yi_raw as f32;
        let xi = (xi_raw & (MAP_RESOLUTION - 1)) as usize;
        let yi = (yi_raw & (MAP_RESOLUTION - 1)) as usize;

        if self.is_hole(xi, yi) {
            return INVALID_HEIGHT;
        }

        // h1..h4 = V9 corners, h5 = 2 * V8 cell center (C++ getHeightFromFloat).
        let v9 = |dx: usize, dy: usize| -> f32 {
            let idx = (xi + dx) * 129 + (yi + dy);
            match &self.heights {
                Heights::Float { v9, .. } => v9[idx],
                Heights::Int16 { v9, .. } => f32::from(v9[idx]),
                Heights::Int8 { v9, .. } => f32::from(v9[idx]),
                Heights::Flat => unreachable!(),
            }
        };
        let v8_center = || -> f32 {
            let idx = xi * 128 + yi;
            match &self.heights {
                Heights::Float { v8, .. } => v8[idx],
                Heights::Int16 { v8, .. } => f32::from(v8[idx]),
                Heights::Int8 { v8, .. } => f32::from(v8[idx]),
                Heights::Flat => unreachable!(),
            }
        };

        let h1 = v9(0, 0);
        let h2 = v9(1, 0);
        let h3 = v9(0, 1);
        let h4 = v9(1, 1);
        let h5 = 2.0 * v8_center();

        let (a, b, c) = if fx + fy < 1.0 {
            if fx > fy {
                (h2 - h1, h5 - h1 - h2, h1) // tri 1: h1,h2,h5
            } else {
                (h5 - h1 - h3, h3 - h1, h1) // tri 2: h1,h3,h5
            }
        } else if fx > fy {
            (h2 + h4 - h5, h4 - h2, h5 - h4) // tri 3: h2,h4,h5
        } else {
            (h4 - h3, h3 + h4 - h5, h5 - h4) // tri 4: h3,h4,h5
        };

        let interpolated = a * fx + b * fy + c;
        match &self.heights {
            // Int variants store raw values; scale into world height (GridMap.cpp:461/531).
            Heights::Int16 { mult, .. } | Heights::Int8 { mult, .. } => {
                interpolated * *mult + self.grid_height
            }
            _ => interpolated,
        }
    }

    /// Port of `GridMap::isHole` (GridMap.cpp:534): 8x8 sub-squares per cell.
    fn is_hole(&self, row: usize, col: usize) -> bool {
        let Some(holes) = &self.holes else {
            return false;
        };
        let cell_row = row / 8;
        let cell_col = col / 8;
        let hole_row = row % 8;
        let hole_col = col % 8;
        (holes[cell_row * 16 * 8 + cell_col * 8 + hole_row] & (1 << hole_col)) != 0
    }
}

fn read_f32_array(r: &Reader<'_>, off: usize, count: usize) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(r.f32_at(off + i * 4)?);
    }
    Some(out)
}

fn read_u16_array(r: &Reader<'_>, off: usize, count: usize) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = r.buf.get(off + i * 2..off + i * 2 + 2)?;
        out.push(u16::from_le_bytes([b[0], b[1]]));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a synthetic float `.map` tile: V9/V8 filled by the given closures.
    fn build_float_map(
        grid_height: f32,
        v9: impl Fn(usize, usize) -> f32,
        v8: impl Fn(usize, usize) -> f32,
        holes: Option<&[u8; HOLES_SIZE]>,
    ) -> Vec<u8> {
        // Layout: [fileheader 44][heightheader 16][V9][V8]([holes]).
        let height_off = 44u32;
        let data_off = height_off + 16;
        let v9_bytes = V9_SIZE * 4;
        let v8_bytes = V8_SIZE * 4;
        let holes_off = data_off + v9_bytes as u32 + v8_bytes as u32;
        let holes_size = if holes.is_some() {
            HOLES_SIZE as u32
        } else {
            0
        };

        let mut b = Vec::new();
        b.extend_from_slice(&MAP_MAGIC);
        b.extend_from_slice(&MAP_VERSION_MAGIC.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // build
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapOffset
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapSize
        b.extend_from_slice(&height_off.to_le_bytes()); // heightMapOffset
        b.extend_from_slice(&0u32.to_le_bytes()); // heightMapSize
        b.extend_from_slice(&0u32.to_le_bytes()); // liquidMapOffset
        b.extend_from_slice(&0u32.to_le_bytes()); // liquidMapSize
        b.extend_from_slice(&holes_off.to_le_bytes()); // holesOffset
        b.extend_from_slice(&holes_size.to_le_bytes()); // holesSize

        // height header
        b.extend_from_slice(&HEIGHT_MAGIC);
        b.extend_from_slice(&0u32.to_le_bytes()); // flags (float)
        b.extend_from_slice(&grid_height.to_le_bytes());
        b.extend_from_slice(&grid_height.to_le_bytes()); // gridMaxHeight (unused for float)
        for r in 0..129 {
            for c in 0..129 {
                b.extend_from_slice(&v9(r, c).to_le_bytes());
            }
        }
        for r in 0..128 {
            for c in 0..128 {
                b.extend_from_slice(&v8(r, c).to_le_bytes());
            }
        }
        if let Some(h) = holes {
            b.extend_from_slice(h);
        }
        b
    }

    #[test]
    fn flat_tile_returns_grid_height() {
        // NoHeight flag → getHeightFromFlat returns gridHeight everywhere.
        let mut b = Vec::new();
        b.extend_from_slice(&MAP_MAGIC);
        b.extend_from_slice(&MAP_VERSION_MAGIC.to_le_bytes());
        for _ in 0..9 {
            b.extend_from_slice(&0u32.to_le_bytes());
        }
        // patch heightMapOffset (index 5 → byte 20) to 44
        b[20..24].copy_from_slice(&44u32.to_le_bytes());
        b.extend_from_slice(&HEIGHT_MAGIC);
        b.extend_from_slice(&FLAG_NO_HEIGHT.to_le_bytes());
        b.extend_from_slice(&123.5f32.to_le_bytes()); // gridHeight
        b.extend_from_slice(&123.5f32.to_le_bytes());

        let gm = GridMap::parse(&b).expect("flat map parses");
        assert_eq!(gm.get_height(0.0, 0.0), 123.5);
        assert_eq!(gm.get_height(100.0, -250.0), 123.5);
    }

    #[test]
    fn constant_float_tile_returns_that_constant() {
        let b = build_float_map(0.0, |_, _| 75.0, |_, _| 75.0, None);
        let gm = GridMap::parse(&b).expect("parses");
        // For a constant grid every triangle solves to the constant.
        assert!((gm.get_height(0.0, 0.0) - 75.0).abs() < 1e-3);
        assert!((gm.get_height(123.4, -456.7) - 75.0).abs() < 1e-3);
    }

    #[test]
    fn planar_ramp_interpolates_like_cpp() {
        // A grid that increases linearly with the V9 row index. At x=0 the world
        // maps to V9 row 0 (gx = 128*32 = 4096 → x_int&127 = 0, frac 0); pick a y
        // that lands mid-cell to exercise interpolation, and compare against the
        // same triangle math computed here.
        let v9 = |r: usize, _c: usize| r as f32; // height == row index
        let v8 = |r: usize, _c: usize| r as f32 + 0.5; // cell-center between rows
        let b = build_float_map(0.0, v9, v8, None);
        let gm = GridMap::parse(&b).expect("parses");

        // x=0 → row 0, frac 0; y chosen so gy frac is ~0 too (column boundary).
        // At a corner (frac 0,0) the result is exactly h1 = V9[0,0] = 0.
        assert!(gm.get_height(0.0, 0.0).abs() < 1e-3);

        // One full V9 row south is +1 in height. x for row 1: gx=4097 → need
        // x/SIZE_OF_GRIDS such that 128*(32 - x/533.3333) = 4097 → x = -SIZE/128.
        let x_row1 = -SIZE_OF_GRIDS / 128.0;
        assert!((gm.get_height(x_row1, 0.0) - 1.0).abs() < 1e-2);
    }

    #[test]
    fn hole_cell_returns_invalid_height() {
        let mut holes = [0u8; HOLES_SIZE];
        // Mark sub-square (row 0, col 0): cell (0,0), holeRow 0, holeCol 0 → bit 0.
        holes[0] = 0b0000_0001;
        let b = build_float_map(0.0, |_, _| 10.0, |_, _| 10.0, Some(&holes));
        let gm = GridMap::parse(&b).expect("parses");
        // x=0,y=0 → x_int=0,y_int=0 → hole.
        assert_eq!(gm.get_height(0.0, 0.0), INVALID_HEIGHT);
    }

    #[test]
    fn int16_tile_scales_into_world_height() {
        // gridHeight 0, gridMaxHeight 65535 → mult = 1.0, raw value == world height.
        let height_off = 44u32;
        let mut b = Vec::new();
        b.extend_from_slice(&MAP_MAGIC);
        b.extend_from_slice(&MAP_VERSION_MAGIC.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // build
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapOffset
        b.extend_from_slice(&0u32.to_le_bytes()); // areaMapSize
        b.extend_from_slice(&height_off.to_le_bytes());
        for _ in 0..5 {
            b.extend_from_slice(&0u32.to_le_bytes()); // remaining offsets/sizes
        }
        b.extend_from_slice(&HEIGHT_MAGIC);
        b.extend_from_slice(&FLAG_HEIGHT_AS_INT16.to_le_bytes());
        b.extend_from_slice(&0.0f32.to_le_bytes()); // gridHeight
        b.extend_from_slice(&65535.0f32.to_le_bytes()); // gridMaxHeight → mult 1.0
        for _ in 0..V9_SIZE {
            b.extend_from_slice(&500u16.to_le_bytes());
        }
        for _ in 0..V8_SIZE {
            b.extend_from_slice(&500u16.to_le_bytes());
        }
        let gm = GridMap::parse(&b).expect("int16 parses");
        // constant 500 raw * mult 1.0 + base 0 = 500.
        assert!((gm.get_height(0.0, 0.0) - 500.0).abs() < 1e-2);
    }

    #[test]
    fn rejects_bad_file_magic() {
        let mut b = vec![0u8; 64];
        b[0..4].copy_from_slice(b"XXXX");
        assert!(GridMap::parse(&b).is_none());
    }

    #[test]
    fn rejects_truncated_height_arrays() {
        let mut b = build_float_map(0.0, |_, _| 1.0, |_, _| 1.0, None);
        b.truncate(60); // header ok, arrays cut off
        assert!(GridMap::parse(&b).is_none());
    }

    #[test]
    fn parses_area_and_global_liquid_chunk_like_cpp() {
        let mut b = Vec::new();
        b.extend_from_slice(&MAP_MAGIC);
        b.extend_from_slice(&MAP_VERSION_MAGIC.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // build
        let area_off = 44u32;
        let area_size = 8u32;
        let height_off = area_off + area_size;
        let height_size = 16u32;
        let liq_off = height_off + height_size;
        let liq_size = 16u32;
        b.extend_from_slice(&area_off.to_le_bytes());
        b.extend_from_slice(&area_size.to_le_bytes());
        b.extend_from_slice(&height_off.to_le_bytes());
        b.extend_from_slice(&height_size.to_le_bytes());
        b.extend_from_slice(&liq_off.to_le_bytes());
        b.extend_from_slice(&liq_size.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());

        // AREA header (flat grid_area = 1519)
        b.extend_from_slice(&AREA_MAGIC);
        b.extend_from_slice(&FLAG_AREA_NO_AREA.to_le_bytes());
        b.extend_from_slice(&1519u16.to_le_bytes());

        // MHGT flat at z = 10.0
        b.extend_from_slice(&HEIGHT_MAGIC);
        b.extend_from_slice(&FLAG_NO_HEIGHT.to_le_bytes());
        b.extend_from_slice(&10.0f32.to_le_bytes());
        b.extend_from_slice(&10.0f32.to_le_bytes());

        // MLIQ global water at level = 25.0, entry = 1, flags = 0x01
        b.extend_from_slice(&LIQUID_MAGIC);
        b.push(FLAG_LIQUID_NO_TYPE | FLAG_LIQUID_NO_HEIGHT);
        b.push(0x01);
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&[0u8, 0, 0, 0]);
        b.extend_from_slice(&25.0f32.to_le_bytes());

        let gm = GridMap::parse(&b).expect("area + liquid map parses");
        assert_eq!(gm.get_area(0.0, 0.0), 1519);
        let sample = gm
            .sample_liquid_raw(0.0, 0.0, 20.0)
            .expect("liquid above ground");
        assert_eq!(sample.entry, 1);
        assert_eq!(sample.raw_flags, 0x01);
        assert_eq!(sample.liquid_level, 25.0);
        assert_eq!(sample.ground_level, 10.0);
        assert_eq!(sample.area_id, 1519);
        // Probe below ground - 0.02 is rejected like C++ GridMap.cpp:651.
        assert!(gm.sample_liquid_raw(0.0, 0.0, 9.0).is_none());
    }

    #[test]
    fn parses_per_cell_liquid_height_rect_and_offsets_like_cpp() {
        let mut b = Vec::new();
        b.extend_from_slice(&MAP_MAGIC);
        b.extend_from_slice(&MAP_VERSION_MAGIC.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let height_off = 44u32;
        let liq_off = height_off + 16;
        let liq_size = 16u32 + (LIQUID_CELLS_SIZE * 2) as u32 + LIQUID_CELLS_SIZE as u32 + 4 * 4;
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&height_off.to_le_bytes());
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&liq_off.to_le_bytes());
        b.extend_from_slice(&liq_size.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());

        b.extend_from_slice(&HEIGHT_MAGIC);
        b.extend_from_slice(&FLAG_NO_HEIGHT.to_le_bytes());
        b.extend_from_slice(&5.0f32.to_le_bytes());
        b.extend_from_slice(&5.0f32.to_le_bytes());

        // MLIQ with per-cell types & 2x2 height rect at offsetX=0, offsetY=0
        b.extend_from_slice(&LIQUID_MAGIC);
        b.push(0); // both per-cell type and per-cell height
        b.push(0);
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(&[0u8, 0, 2, 2]); // offX=0, offY=0, width=2, height=2
        b.extend_from_slice(&0.0f32.to_le_bytes());
        for idx in 0..LIQUID_CELLS_SIZE {
            let entry = if idx == 0 { 3u16 } else { 0u16 };
            b.extend_from_slice(&entry.to_le_bytes());
        }
        for idx in 0..LIQUID_CELLS_SIZE {
            b.push(if idx == 0 { 0x04 } else { 0x00 }); // Magma on cell (0,0)
        }
        for h in [12.0f32, 13.0, 14.0, 15.0] {
            b.extend_from_slice(&h.to_le_bytes());
        }

        let gm = GridMap::parse(&b).expect("per-cell liquid parses");
        // x=0, y=0 -> x_int=0, y_int=0 -> height[0] = 12.0, entry = 3, flags = 0x04
        let sample = gm
            .sample_liquid_raw(0.0, 0.0, 10.0)
            .expect("cell (0,0) has magma");
        assert_eq!(sample.entry, 3);
        assert_eq!(sample.raw_flags, 0x04);
        assert_eq!(sample.liquid_level, 12.0);
        // x_int=1, y_int=0 -> height[1*2 + 0] = 14.0
        let x_row1 = -SIZE_OF_GRIDS / 128.0;
        let sample_row1 = gm
            .sample_liquid_raw(x_row1, 0.0, 10.0)
            .expect("row 1 inside 2x2 rect");
        assert_eq!(sample_row1.liquid_level, 14.0);
        // x_int=2 -> outside height=2 rect -> None
        let x_row2 = -2.0 * SIZE_OF_GRIDS / 128.0;
        assert!(gm.sample_liquid_raw(x_row2, 0.0, 10.0).is_none());
    }
}
