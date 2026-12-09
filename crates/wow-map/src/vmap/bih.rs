//! Bounding Interval Hierarchy (`BIH`) deserialization and traversal.
//!
//! C++ anchors:
//! - `common/Collision/BoundingIntervalHierarchy.h` (`BIH::intersectRay`, `BIH::intersectPoint`)
//! - `common/Collision/BoundingIntervalHierarchy.cpp` (`BIH::readFromFile`)

use std::io::{self, Read};

use super::math::{AaBox, Ray, Vec3};

const MAX_STACK_SIZE: usize = 64;
/// Matches `G3D::fuzzyNe(a, b)` default epsilon (`1e-5`).
const G3D_FUZZY_EPSILON: f32 = 1e-5;

#[derive(Debug, Clone, Default)]
pub struct Bih {
    pub bounds: AaBox,
    pub tree: Vec<u32>,
    pub objects: Vec<u32>,
}

#[derive(Clone, Copy, Default)]
struct StackNode {
    node: usize,
    tnear: f32,
    tfar: f32,
}

impl Bih {
    /// Create an empty BIH matching `BIH::init_empty()`.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            bounds: AaBox::default(),
            tree: vec![3u32 << 30, 0, 0],
            objects: Vec::new(),
        }
    }

    #[must_use]
    pub fn prim_count(&self) -> usize {
        self.objects.len()
    }

    /// Exact port of `BIH::readFromFile` (`BoundingIntervalHierarchy.cpp:260-275`).
    pub fn read_from_reader<R: Read>(r: &mut R) -> io::Result<Self> {
        let low = read_vec3(r)?;
        let high = read_vec3(r)?;
        let bounds = AaBox::new(low, high);

        let tree_size = read_u32(r)? as usize;
        let mut tree = vec![0u32; tree_size];
        for slot in &mut tree {
            *slot = read_u32(r)?;
        }

        let obj_count = read_u32(r)? as usize;
        let mut objects = vec![0u32; obj_count];
        for slot in &mut objects {
            *slot = read_u32(r)?;
        }

        Ok(Self {
            bounds,
            tree,
            objects,
        })
    }

    /// Exact port of `BIH::intersectRay` (`BoundingIntervalHierarchy.h:116-251`)
    /// with explicit slice/stack bounds guards against corrupted inputs.
    pub fn intersect_ray<F>(
        &self,
        ray: &Ray,
        max_dist: &mut f32,
        stop_at_first: bool,
        mut intersect_callback: F,
    ) where
        F: FnMut(&Ray, u32, &mut f32, bool) -> bool,
    {
        if self.tree.len() < 3 {
            return;
        }

        let mut interval_min = -1.0_f32;
        let mut interval_max = -1.0_f32;
        let org = ray.origin;
        let dir = ray.direction;
        let inv_dir = ray.inv_direction;

        for i in 0..3 {
            if dir[i].abs() > G3D_FUZZY_EPSILON {
                let mut t1 = (self.bounds.low[i] - org[i]) * inv_dir[i];
                let mut t2 = (self.bounds.high[i] - org[i]) * inv_dir[i];
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                if t1 > interval_min {
                    interval_min = t1;
                }
                if t2 < interval_max || interval_max < 0.0 {
                    interval_max = t2;
                }
                if interval_max <= 0.0 || interval_min >= *max_dist {
                    return;
                }
            }
        }

        if interval_min > interval_max {
            return;
        }
        interval_min = interval_min.max(0.0);
        interval_max = interval_max.min(*max_dist);

        let mut offset_front = [0usize; 3];
        let mut offset_back = [0usize; 3];
        let mut offset_front3 = [0usize; 3];
        let mut offset_back3 = [0usize; 3];

        for i in 0..3 {
            let sign = (dir[i].to_bits() >> 31) as usize;
            let back_sign = sign ^ 1;
            offset_front3[i] = sign * 3;
            offset_back3[i] = back_sign * 3;
            offset_front[i] = sign + 1;
            offset_back[i] = back_sign + 1;
        }

        let mut stack = [StackNode::default(); MAX_STACK_SIZE];
        let mut stack_pos = 0usize;
        let mut node = 0usize;

        loop {
            loop {
                if node + 2 >= self.tree.len() {
                    break;
                }
                let tn = self.tree[node];
                let axis = ((tn & (3u32 << 30)) >> 30) as usize;
                let bvh2 = (tn & (1u32 << 29)) != 0;
                let offset = (tn & !(7u32 << 29)) as usize;

                if !bvh2 {
                    if axis < 3 {
                        let tf = (f32::from_bits(self.tree[node + offset_front[axis]]) - org[axis])
                            * inv_dir[axis];
                        let tb = (f32::from_bits(self.tree[node + offset_back[axis]]) - org[axis])
                            * inv_dir[axis];

                        if tf < interval_min && tb > interval_max {
                            break;
                        }
                        let back = offset + offset_back3[axis];
                        if tf < interval_min {
                            node = back;
                            interval_min = if tb >= interval_min { tb } else { interval_min };
                            continue;
                        }
                        node = offset + offset_front3[axis];
                        if tb > interval_max {
                            interval_max = if tf <= interval_max { tf } else { interval_max };
                            continue;
                        }
                        if stack_pos < MAX_STACK_SIZE {
                            stack[stack_pos] = StackNode {
                                node: back,
                                tnear: if tb >= interval_min { tb } else { interval_min },
                                tfar: interval_max,
                            };
                            stack_pos += 1;
                        }
                        interval_max = if tf <= interval_max { tf } else { interval_max };
                        continue;
                    } else {
                        let n = self.tree[node + 1] as usize;
                        let end = offset.saturating_add(n).min(self.objects.len());
                        for &entry in &self.objects[offset.min(end)..end] {
                            let hit = intersect_callback(ray, entry, max_dist, stop_at_first);
                            if stop_at_first && hit {
                                return;
                            }
                        }
                        break;
                    }
                } else {
                    if axis > 2 {
                        return;
                    }
                    let tf = (f32::from_bits(self.tree[node + offset_front[axis]]) - org[axis])
                        * inv_dir[axis];
                    let tb = (f32::from_bits(self.tree[node + offset_back[axis]]) - org[axis])
                        * inv_dir[axis];
                    node = offset;
                    interval_min = if tf >= interval_min { tf } else { interval_min };
                    interval_max = if tb <= interval_max { tb } else { interval_max };
                    if interval_min > interval_max {
                        break;
                    }
                    continue;
                }
            }

            loop {
                if stack_pos == 0 {
                    return;
                }
                stack_pos -= 1;
                interval_min = stack[stack_pos].tnear;
                if *max_dist < interval_min {
                    continue;
                }
                node = stack[stack_pos].node;
                interval_max = stack[stack_pos].tfar;
                break;
            }
        }
    }

    /// Exact port of `BIH::intersectPoint` (`BoundingIntervalHierarchy.h:254-329`).
    pub fn intersect_point<F>(&self, p: Vec3, mut intersect_callback: F)
    where
        F: FnMut(Vec3, u32),
    {
        if self.tree.len() < 3 || !self.bounds.contains(p) {
            return;
        }

        let mut stack = [0usize; MAX_STACK_SIZE];
        let mut stack_pos = 0usize;
        let mut node = 0usize;

        loop {
            loop {
                if node + 2 >= self.tree.len() {
                    break;
                }
                let tn = self.tree[node];
                let axis = ((tn & (3u32 << 30)) >> 30) as usize;
                let bvh2 = (tn & (1u32 << 29)) != 0;
                let offset = (tn & !(7u32 << 29)) as usize;

                if !bvh2 {
                    if axis < 3 {
                        let tl = f32::from_bits(self.tree[node + 1]);
                        let tr = f32::from_bits(self.tree[node + 2]);
                        if tl < p[axis] && tr > p[axis] {
                            break;
                        }
                        let right = offset + 3;
                        if tl < p[axis] {
                            node = right;
                            continue;
                        }
                        node = offset;
                        if tr > p[axis] {
                            continue;
                        }
                        if stack_pos < MAX_STACK_SIZE {
                            stack[stack_pos] = right;
                            stack_pos += 1;
                        }
                        continue;
                    } else {
                        let n = self.tree[node + 1] as usize;
                        let end = offset.saturating_add(n).min(self.objects.len());
                        for &entry in &self.objects[offset.min(end)..end] {
                            intersect_callback(p, entry);
                        }
                        break;
                    }
                } else {
                    if axis > 2 {
                        return;
                    }
                    let tl = f32::from_bits(self.tree[node + 1]);
                    let tr = f32::from_bits(self.tree[node + 2]);
                    node = offset;
                    if tl > p[axis] || tr < p[axis] {
                        break;
                    }
                    continue;
                }
            }

            if stack_pos == 0 {
                return;
            }
            stack_pos -= 1;
            node = stack[stack_pos];
        }
    }
}

pub(crate) fn read_u8<R: Read>(r: &mut R) -> io::Result<u8> {
    let mut buf = [0u8; 1];
    r.read_exact(&mut buf)?;
    Ok(buf[0])
}

pub(crate) fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

pub(crate) fn read_f32<R: Read>(r: &mut R) -> io::Result<f32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(f32::from_le_bytes(buf))
}

pub(crate) fn read_vec3<R: Read>(r: &mut R) -> io::Result<Vec3> {
    Ok(Vec3::new(read_f32(r)?, read_f32(r)?, read_f32(r)?))
}

pub(crate) fn read_chunk<R: Read>(r: &mut R, expected: &[u8]) -> io::Result<bool> {
    let mut buf = vec![0u8; expected.len()];
    if r.read_exact(&mut buf).is_err() {
        return Ok(false);
    }
    Ok(buf.as_slice() == expected)
}
