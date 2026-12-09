//! Static VMap `WorldModel`, `GroupModel`, `WmoLiquid`, `ModelSpawn`, and
//! `ModelInstance` binary deserialization and ray/point queries.
//!
//! C++ anchors:
//! - `common/Collision/VMapDefinitions.h` (`VMAP_MAGIC = "VMAP_4.B"`)
//! - `common/Collision/Models/WorldModel.cpp`
//! - `common/Collision/Models/ModelInstance.cpp`

use std::io::{self, Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use super::bih::{Bih, read_chunk, read_f32, read_u8, read_u32, read_vec3};
use super::math::{AaBox, Mat3, Ray, Vec3, intersect_triangle};

/// C++ `VMAP::VMAP_MAGIC` (`VMapDefinitions.h:27`).
pub const VMAP_MAGIC: &[u8; 8] = b"VMAP_4.B";

/// C++ `ModelFlags` (`ModelInstance.h:35-40`).
pub const MOD_M2: u8 = 1;
pub const MOD_HAS_BOUND: u8 = 1 << 1;
pub const MOD_PARENT_SPAWN: u8 = 1 << 2;

const MAX_MODEL_NAME_LEN: usize = 500;

/// C++ `VMAP::ModelIgnoreFlags` (`ModelIgnoreFlags.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelIgnoreFlags {
    #[default]
    Nothing,
    M2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeshTriangle {
    pub idx0: u32,
    pub idx1: u32,
    pub idx2: u32,
}

#[derive(Debug, Clone)]
pub struct WmoLiquid {
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub corner: Vec3,
    pub liquid_type: u32,
    pub heights: Vec<f32>,
    pub flags: Option<Vec<u8>>,
}

impl WmoLiquid {
    /// Exact port of `WmoLiquid::readFromFile` (`WorldModel.cpp:245-279`).
    pub fn read_from_reader<R: Read>(r: &mut R) -> io::Result<Self> {
        let tiles_x = read_u32(r)?;
        let tiles_y = read_u32(r)?;
        let corner = read_vec3(r)?;
        let liquid_type = read_u32(r)?;

        if tiles_x != 0 && tiles_y != 0 {
            let height_count = (tiles_x as usize + 1)
                .checked_mul(tiles_y as usize + 1)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "liquid size overflow")
                })?;
            let mut heights = vec![0.0_f32; height_count];
            for h in &mut heights {
                *h = read_f32(r)?;
            }
            let flag_count = (tiles_x as usize)
                .checked_mul(tiles_y as usize)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "liquid flag overflow")
                })?;
            let mut flags = vec![0u8; flag_count];
            r.read_exact(&mut flags)?;
            Ok(Self {
                tiles_x,
                tiles_y,
                corner,
                liquid_type,
                heights,
                flags: Some(flags),
            })
        } else {
            let height = read_f32(r)?;
            Ok(Self {
                tiles_x,
                tiles_y,
                corner,
                liquid_type,
                heights: vec![height],
                flags: None,
            })
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GroupModel {
    pub bound: AaBox,
    pub mogp_flags: u32,
    pub group_wmo_id: u32,
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<MeshTriangle>,
    pub mesh_tree: Bih,
    pub liquid: Option<WmoLiquid>,
}

impl GroupModel {
    /// Exact port of `GroupModel::readFromFile` (`WorldModel.cpp:352-393`).
    pub fn read_from_reader<R: Read>(r: &mut R) -> io::Result<Self> {
        let low = read_vec3(r)?;
        let high = read_vec3(r)?;
        let bound = AaBox::new(low, high);
        let mogp_flags = read_u32(r)?;
        let group_wmo_id = read_u32(r)?;

        if !read_chunk(r, b"VERT")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected VERT chunk in GroupModel",
            ));
        }
        let _vert_chunk_size = read_u32(r)?;
        let vert_count = read_u32(r)? as usize;
        if vert_count == 0 {
            return Ok(Self {
                bound,
                mogp_flags,
                group_wmo_id,
                vertices: Vec::new(),
                triangles: Vec::new(),
                mesh_tree: Bih::empty(),
                liquid: None,
            });
        }

        let mut vertices = Vec::with_capacity(vert_count);
        for _ in 0..vert_count {
            vertices.push(read_vec3(r)?);
        }

        if !read_chunk(r, b"TRIM")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected TRIM chunk in GroupModel",
            ));
        }
        let _tri_chunk_size = read_u32(r)?;
        let tri_count = read_u32(r)? as usize;
        let mut triangles = Vec::with_capacity(tri_count);
        for _ in 0..tri_count {
            triangles.push(MeshTriangle {
                idx0: read_u32(r)?,
                idx1: read_u32(r)?,
                idx2: read_u32(r)?,
            });
        }

        if !read_chunk(r, b"MBIH")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected MBIH chunk in GroupModel",
            ));
        }
        let mesh_tree = Bih::read_from_reader(r)?;

        if !read_chunk(r, b"LIQU")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected LIQU chunk in GroupModel",
            ));
        }
        let liqu_chunk_size = read_u32(r)?;
        let liquid = if liqu_chunk_size > 0 {
            Some(WmoLiquid::read_from_reader(r)?)
        } else {
            None
        };

        Ok(Self {
            bound,
            mogp_flags,
            group_wmo_id,
            vertices,
            triangles,
            mesh_tree,
            liquid,
        })
    }

    /// Exact port of `GroupModel::IntersectRay` (`WorldModel.cpp:409-417`).
    #[must_use]
    pub fn intersect_ray(&self, ray: &Ray, distance: &mut f32, stop_at_first_hit: bool) -> bool {
        if self.triangles.is_empty() {
            return false;
        }
        let mut hit = false;
        self.mesh_tree
            .intersect_ray(ray, distance, stop_at_first_hit, |r, entry, dist, _| {
                if let Some(tri) = self.triangles.get(entry as usize) {
                    let (Some(&v0), Some(&v1), Some(&v2)) = (
                        self.vertices.get(tri.idx0 as usize),
                        self.vertices.get(tri.idx1 as usize),
                        self.vertices.get(tri.idx2 as usize),
                    ) else {
                        return hit;
                    };
                    if intersect_triangle(v0, v1, v2, r, dist) {
                        hit = true;
                    }
                }
                hit
            });
        hit
    }
}

/// C++ `VMAP::WorldModel` (`WorldModel.h:106-128`, `WorldModel.cpp:455-641`).
#[derive(Debug, Clone, Default)]
pub struct WorldModel {
    pub flags: u32,
    pub root_wmo_id: u32,
    pub group_models: Vec<GroupModel>,
    pub group_tree: Bih,
    pub name: String,
}

impl WorldModel {
    /// Exact port of `WorldModel::readFile` (`WorldModel.cpp:601-635`).
    pub fn read_from_bytes(bytes: &[u8], name: String, flags: u32) -> io::Result<Self> {
        let mut cursor = Cursor::new(bytes);
        if !read_chunk(&mut cursor, VMAP_MAGIC)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid VMAP magic in .vmo",
            ));
        }
        if !read_chunk(&mut cursor, b"WMOD")? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected WMOD chunk in .vmo",
            ));
        }
        let _chunk_size = read_u32(&mut cursor)?;
        let root_wmo_id = read_u32(&mut cursor)?;

        let mut group_models = Vec::new();
        let mut group_tree = Bih::empty();

        if read_chunk(&mut cursor, b"GMOD")? {
            let count = read_u32(&mut cursor)? as usize;
            group_models.reserve(count);
            for _ in 0..count {
                group_models.push(GroupModel::read_from_reader(&mut cursor)?);
            }
            if !read_chunk(&mut cursor, b"GBIH")? {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected GBIH chunk in .vmo",
                ));
            }
            group_tree = Bih::read_from_reader(&mut cursor)?;
        }

        Ok(Self {
            flags,
            root_wmo_id,
            group_models,
            group_tree,
            name,
        })
    }

    pub fn read_from_file(path: &Path, name: String, flags: u32) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::read_from_bytes(&bytes, name, flags)
    }

    /// Exact port of `WorldModel::IntersectRay` (`WorldModel.cpp:475-493`).
    #[must_use]
    pub fn intersect_ray(
        &self,
        ray: &Ray,
        distance: &mut f32,
        stop_at_first_hit: bool,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        if ignore_flags == ModelIgnoreFlags::M2 && (self.flags & u32::from(MOD_M2)) != 0 {
            return false;
        }
        if self.group_models.is_empty() {
            return false;
        }
        if self.group_models.len() == 1 {
            return self.group_models[0].intersect_ray(ray, distance, stop_at_first_hit);
        }

        let mut hit = false;
        self.group_tree
            .intersect_ray(ray, distance, stop_at_first_hit, |r, entry, dist, stop| {
                if let Some(gm) = self.group_models.get(entry as usize)
                    && gm.intersect_ray(r, dist, stop)
                {
                    hit = true;
                }
                hit
            });
        hit
    }
}

/// C++ `VMAP::ModelSpawn` (`ModelInstance.h:59-68`, `ModelInstance.cpp:156-200`).
#[derive(Debug, Clone)]
pub struct ModelSpawn {
    pub flags: u8,
    pub adt_id: u8,
    pub id: u32,
    pub pos: Vec3,
    pub rot: Vec3,
    pub scale: f32,
    pub bound: AaBox,
    pub name: String,
}

impl ModelSpawn {
    /// Exact port of `ModelSpawn::readFromFile` (`ModelInstance.cpp:156-200`).
    pub fn read_from_reader<R: Read>(r: &mut R) -> io::Result<Self> {
        let flags = read_u8(r)?;
        let adt_id = read_u8(r)?;
        let id = read_u32(r)?;
        let pos = read_vec3(r)?;
        let rot = read_vec3(r)?;
        let scale = read_f32(r)?;

        let bound = if (flags & MOD_HAS_BOUND) != 0 {
            let low = read_vec3(r)?;
            let high = read_vec3(r)?;
            AaBox::new(low, high)
        } else {
            AaBox::default()
        };

        let name_len = read_u32(r)? as usize;
        if name_len > MAX_MODEL_NAME_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("ModelSpawn name too long: {name_len}"),
            ));
        }
        let mut name_buf = vec![0u8; name_len];
        r.read_exact(&mut name_buf)?;
        let name = String::from_utf8_lossy(&name_buf).into_owned();

        Ok(Self {
            flags,
            adt_id,
            id,
            pos,
            rot,
            scale,
            bound,
            name,
        })
    }
}

/// C++ `VMAP::ModelInstance` (`ModelInstance.h:70-86`, `ModelInstance.cpp:27-64`).
#[derive(Debug, Clone, Default)]
pub struct ModelInstance {
    pub flags: u8,
    pub adt_id: u8,
    pub id: u32,
    pub pos: Vec3,
    pub scale: f32,
    pub inv_scale: f32,
    pub bound: AaBox,
    pub inv_rot: Mat3,
    pub model: Option<Arc<WorldModel>>,
}

impl ModelInstance {
    #[must_use]
    pub fn from_spawn(spawn: &ModelSpawn, model: Option<Arc<WorldModel>>) -> Self {
        Self {
            flags: spawn.flags,
            adt_id: spawn.adt_id,
            id: spawn.id,
            pos: spawn.pos,
            scale: spawn.scale,
            inv_scale: if spawn.scale != 0.0 {
                1.0 / spawn.scale
            } else {
                0.0
            },
            bound: spawn.bound,
            inv_rot: Mat3::inverse_rotation_from_spawn_degrees_like_cpp(spawn.rot),
            model,
        }
    }

    pub fn set_unloaded(&mut self) {
        self.model = None;
    }

    /// Exact port of `ModelInstance::intersectRay` (`ModelInstance.cpp:33-64`).
    #[must_use]
    pub fn intersect_ray(
        &self,
        ray: &Ray,
        max_dist: &mut f32,
        stop_at_first_hit: bool,
        ignore_flags: ModelIgnoreFlags,
    ) -> bool {
        let Some(model) = &self.model else {
            return false;
        };

        let time = ray.intersection_time_aabox(&self.bound);
        if time.is_infinite() {
            return false;
        }

        let p = self.inv_rot.mul_vec(ray.origin - self.pos) * self.inv_scale;
        let mod_dir = self.inv_rot.mul_vec(ray.direction);
        let mod_ray = Ray::new(p, mod_dir);
        let mut distance = *max_dist * self.inv_scale;
        let hit = model.intersect_ray(&mod_ray, &mut distance, stop_at_first_hit, ignore_flags);
        if hit {
            *max_dist = distance * self.scale;
        }
        hit
    }
}
