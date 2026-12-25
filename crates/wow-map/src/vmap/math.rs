//! 3D vector, AABox, Euler rotation matrix, ray, and triangle math matching
//! TrinityCore's G3D / VMAP collision conventions.
//!
//! C++ anchors:
//! - `dep/g3dlite/source/Matrix3.cpp` (`Matrix3::fromEulerAnglesZYX`)
//! - `dep/g3dlite/source/Ray.cpp` (`Ray::intersectionTime(const AABox&)`)
//! - `dep/g3dlite/source/CollisionDetection.cpp` (`collisionLocationForMovingPointFixedAABox`)
//! - `common/Collision/Models/WorldModel.cpp` (`VMAP::IntersectTriangle`)

use std::ops::{Add, Index, Mul, Sub};

/// 3D single-precision vector matching `G3D::Vector3`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[must_use]
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[must_use]
    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    #[must_use]
    pub fn magnitude(self) -> f32 {
        self.dot(self).sqrt()
    }
}

impl Index<usize> for Vec3 {
    type Output = f32;

    fn index(&self, idx: usize) -> &Self::Output {
        match idx {
            0 => &self.x,
            1 => &self.y,
            2 => &self.z,
            _ => panic!("Vec3 index out of bounds: {idx}"),
        }
    }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

/// Axis-aligned bounding box matching `G3D::AABox`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AaBox {
    pub low: Vec3,
    pub high: Vec3,
}

impl AaBox {
    pub const ZERO: Self = Self {
        low: Vec3::ZERO,
        high: Vec3::ZERO,
    };

    #[must_use]
    pub const fn new(low: Vec3, high: Vec3) -> Self {
        Self { low, high }
    }

    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.low == Vec3::ZERO && self.high == Vec3::ZERO
    }

    #[must_use]
    pub fn empty() -> Self {
        Self {
            low: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
            high: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
        }
    }

    /// Return the 8 axis-aligned box corners (`G3D::AABox::corner(0..8)`).
    #[must_use]
    pub fn corners(&self) -> [Vec3; 8] {
        [
            Vec3::new(self.low.x, self.low.y, self.low.z),
            Vec3::new(self.low.x, self.low.y, self.high.z),
            Vec3::new(self.low.x, self.high.y, self.low.z),
            Vec3::new(self.low.x, self.high.y, self.high.z),
            Vec3::new(self.high.x, self.low.y, self.low.z),
            Vec3::new(self.high.x, self.low.y, self.high.z),
            Vec3::new(self.high.x, self.high.y, self.low.z),
            Vec3::new(self.high.x, self.high.y, self.high.z),
        ]
    }

    pub fn merge_point(&mut self, p: Vec3) {
        self.low.x = self.low.x.min(p.x);
        self.low.y = self.low.y.min(p.y);
        self.low.z = self.low.z.min(p.z);
        self.high.x = self.high.x.max(p.x);
        self.high.y = self.high.y.max(p.y);
        self.high.z = self.high.z.max(p.z);
    }

    pub fn merge_box(&mut self, other: &Self) {
        self.merge_point(other.low);
        self.merge_point(other.high);
    }

    #[must_use]
    pub fn translate(self, offset: Vec3) -> Self {
        Self {
            low: self.low + offset,
            high: self.high + offset,
        }
    }

    #[must_use]
    pub fn center(&self) -> Vec3 {
        Vec3::new(
            0.5 * (self.low.x + self.high.x),
            0.5 * (self.low.y + self.high.y),
            0.5 * (self.low.z + self.high.z),
        )
    }

    #[must_use]
    pub fn contains(&self, p: Vec3) -> bool {
        p.x >= self.low.x
            && p.y >= self.low.y
            && p.z >= self.low.z
            && p.x <= self.high.x
            && p.y <= self.high.y
            && p.z <= self.high.z
    }
}

/// 3x3 matrix in row-major order matching `G3D::Matrix3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat3 {
    pub m: [[f32; 3]; 3],
}

impl Default for Mat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat3 {
    pub const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    #[must_use]
    pub fn mul_mat(self, rhs: Self) -> Self {
        let mut out = [[0.0_f32; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                out[r][c] = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c];
            }
        }
        Self { m: out }
    }

    #[must_use]
    pub fn transpose(self) -> Self {
        Self {
            m: [
                [self.m[0][0], self.m[1][0], self.m[2][0]],
                [self.m[0][1], self.m[1][1], self.m[2][1]],
                [self.m[0][2], self.m[1][2], self.m[2][2]],
            ],
        }
    }

    #[must_use]
    pub fn mul_vec(self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.m[0][0] * v.x + self.m[0][1] * v.y + self.m[0][2] * v.z,
            self.m[1][0] * v.x + self.m[1][1] * v.y + self.m[1][2] * v.z,
            self.m[2][0] * v.x + self.m[2][1] * v.y + self.m[2][2] * v.z,
        )
    }

    /// Row-vector multiplication `v * M`, equivalent to `M^T * v` (used by
    /// `ModelInstance::intersectPoint` / `GetLocationInfo` to map model space back
    /// to world space via `(model_ground * inv_rot)`).
    #[must_use]
    pub fn mul_row_vec(self, v: Vec3) -> Vec3 {
        self.transpose().mul_vec(v)
    }

    /// Exact port of `G3D::Matrix3::fromEulerAnglesZYX(y_angle, p_angle, r_angle)`
    /// (`dep/g3dlite/source/Matrix3.cpp:1664-1681`).
    #[must_use]
    pub fn from_euler_angles_zyx(y_angle: f32, p_angle: f32, r_angle: f32) -> Self {
        let (sy, cy) = y_angle.sin_cos();
        let kz = Self {
            m: [[cy, -sy, 0.0], [sy, cy, 0.0], [0.0, 0.0, 1.0]],
        };

        let (sp, cp) = p_angle.sin_cos();
        let ky = Self {
            m: [[cp, 0.0, sp], [0.0, 1.0, 0.0], [-sp, 0.0, cp]],
        };

        let (sr, cr) = r_angle.sin_cos();
        let kx = Self {
            m: [[1.0, 0.0, 0.0], [0.0, cr, -sr], [0.0, sr, cr]],
        };

        kz.mul_mat(ky.mul_mat(kx))
    }

    /// Exact port of `ModelInstance::ModelInstance` (`ModelInstance.cpp:29`):
    /// `Matrix3::fromEulerAnglesZYX(pi*rot.y/180, pi*rot.x/180, pi*rot.z/180).inverse()`.
    /// Because rotation matrices are orthogonal, `R.inverse() == R.transpose()`.
    #[must_use]
    pub fn inverse_rotation_from_spawn_degrees_like_cpp(rot_deg: Vec3) -> Self {
        let deg_to_rad = std::f32::consts::PI / 180.0;
        Self::from_euler_angles_zyx(
            rot_deg.y * deg_to_rad,
            rot_deg.x * deg_to_rad,
            rot_deg.z * deg_to_rad,
        )
        .transpose()
    }

    /// Exact port of `G3D::Matrix3::Matrix3(const Quat&)` (`dep/g3dlite/source/Matrix3.cpp:122-142`),
    /// used by `GameObjectModel::initialize` (`GameObjectModel.cpp:128`).
    ///
    /// Input quaternion layout is `[x, y, z, w]` matching `GameObject::local_rotation_like_cpp()`.
    /// Zero or non-finite quaternions fall back to `Mat3::IDENTITY`.
    #[must_use]
    pub fn from_unit_quaternion_like_cpp(q: [f32; 4]) -> Self {
        let norm_sq = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
        if !norm_sq.is_finite() || norm_sq <= 1e-12 {
            return Self::IDENTITY;
        }
        let inv_norm = 1.0 / norm_sq.sqrt();
        let x = q[0] * inv_norm;
        let y = q[1] * inv_norm;
        let z = q[2] * inv_norm;
        let w = q[3] * inv_norm;

        let xx = 2.0 * x * x;
        let xy = 2.0 * x * y;
        let xz = 2.0 * x * z;
        let xw = 2.0 * x * w;

        let yy = 2.0 * y * y;
        let yz = 2.0 * y * z;
        let yw = 2.0 * y * w;

        let zz = 2.0 * z * z;
        let zw = 2.0 * z * w;

        Self {
            m: [
                [1.0 - yy - zz, xy - zw, xz + yw],
                [xy + zw, 1.0 - xx - zz, yz - xw],
                [xz - yw, yz + xw, 1.0 - xx - yy],
            ],
        }
    }
}

/// Ray with cached component-wise inverse direction matching `G3D::Ray`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
    pub inv_direction: Vec3,
}

impl Ray {
    #[must_use]
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction,
            inv_direction: Vec3::new(1.0 / direction.x, 1.0 / direction.y, 1.0 / direction.z),
        }
    }

    /// Exact port of `G3D::Ray::intersectionTime(const AABox&)`
    /// (`Ray.cpp:206-217` + `CollisionDetection.cpp:1210-1305`):
    /// returns `0.0` when `origin` is inside `box`, intersection distance `>= 0.0`
    /// on hit, or `f32::INFINITY` on miss.
    #[must_use]
    pub fn intersection_time_aabox(&self, aabox: &AaBox) -> f32 {
        let mut inside = true;
        let mut max_t = [-1.0_f32; 3];
        let mut coord = [0.0_f32; 3];

        for i in 0..3 {
            let o = self.origin[i];
            let d = self.direction[i];
            if o < aabox.low[i] {
                coord[i] = aabox.low[i];
                inside = false;
                if d.to_bits() != 0 {
                    max_t[i] = (aabox.low[i] - o) / d;
                }
            } else if o > aabox.high[i] {
                coord[i] = aabox.high[i];
                inside = false;
                if d.to_bits() != 0 {
                    max_t[i] = (aabox.high[i] - o) / d;
                }
            }
        }

        if inside {
            return 0.0;
        }

        let mut which_plane = 0usize;
        if max_t[1] > max_t[which_plane] {
            which_plane = 1;
        }
        if max_t[2] > max_t[which_plane] {
            which_plane = 2;
        }

        if max_t[which_plane] < 0.0 {
            return f32::INFINITY;
        }

        for i in 0..3 {
            if i != which_plane {
                coord[i] = self.origin[i] + max_t[which_plane] * self.direction[i];
                if coord[i] < aabox.low[i] || coord[i] > aabox.high[i] {
                    return f32::INFINITY;
                }
            }
        }

        let hit = Vec3::new(coord[0], coord[1], coord[2]);
        (hit - self.origin).magnitude()
    }
}

/// Exact port of `VMAP::IntersectTriangle` (`WorldModel.cpp:34-82`,
/// Möller–Trumbore ray-triangle intersection).
#[must_use]
pub fn intersect_triangle(v0: Vec3, v1: Vec3, v2: Vec3, ray: &Ray, distance: &mut f32) -> bool {
    const EPS: f32 = 1e-5;

    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let p = ray.direction.cross(e2);
    let a = e1.dot(p);

    if a.abs() < EPS {
        return false;
    }

    let f = 1.0 / a;
    let s = ray.origin - v0;
    let u = f * s.dot(p);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }

    let q = s.cross(e1);
    let v = f * ray.direction.dot(q);
    if v < 0.0 || (u + v) > 1.0 {
        return false;
    }

    let t = f * e2.dot(q);
    if t > 0.0 && t < *distance {
        *distance = t;
        true
    } else {
        false
    }
}
