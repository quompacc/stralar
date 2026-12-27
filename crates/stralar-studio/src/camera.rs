//! Blick auf die Druckplatte.

pub type Vec3 = [f32; 3];

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn add(a: Vec3, b: Vec3, k: f32) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt().max(1e-9);
    a.map(|v| v / l)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
}

/// Halber Öffnungswinkel, senkrecht.
const HALF: f32 = 0.24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Free,
    Top,
    Front,
    Right,
}

impl Camera {
    /// Zeigt einen Quader vollständig.
    pub fn fit(side: Side, min: Vec3, max: Vec3, aspect: f32) -> Self {
        let (yaw, pitch) = match side {
            Side::Free => (-1.02, 0.46),
            Side::Top => (
                -std::f32::consts::FRAC_PI_2,
                std::f32::consts::FRAC_PI_2 - 0.001,
            ),
            Side::Front => (-std::f32::consts::FRAC_PI_2, 0.0),
            Side::Right => (0.0, 0.0),
        };
        let target = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
        let mut c = Camera {
            yaw,
            pitch,
            distance: 1.0,
            target,
        };
        let (f, r, u) = c.axes();
        let mut far = 1.0f32;
        for i in 0..8 {
            let p: Vec3 = std::array::from_fn(|a| if i >> a & 1 == 1 { max[a] } else { min[a] });
            let d = sub(p, target);
            let need = (dot(d, u).abs() / HALF.tan()).max(dot(d, r).abs() / (HALF.tan() * aspect));
            far = far.max(need - dot(d, f));
        }
        c.distance = far * 1.10;
        c
    }

    /// Vorwärts, rechts, oben.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let forward = [-cy * cp, -sy * cp, -sp];
        let right = [-sy, cy, 0.0];
        (forward, right, cross(right, forward))
    }

    pub fn eye(&self) -> Vec3 {
        add(self.target, self.axes().0, -self.distance)
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-0.6, 1.5698);
    }

    /// Verschiebt um Bildpunkte bei gegebener Höhe der Ansicht.
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let (_, r, u) = self.axes();
        let k = 2.0 * self.distance * HALF.tan() / height.max(1.0);
        self.target = add(add(self.target, r, -dx * k), u, dy * k);
    }

    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.88f32.powf(steps)).clamp(8.0, 4000.0);
    }

    /// Strahl durch einen Punkt der Ansicht, x und y von −1 bis 1.
    pub fn ray(&self, x: f32, y: f32, aspect: f32) -> (Vec3, Vec3) {
        let (f, r, u) = self.axes();
        let t = HALF.tan();
        (self.eye(), unit(add(add(f, r, x * t * aspect), u, y * t)))
    }

    /// Wo ein Punkt der Ansicht die Ebene in Höhe `z` trifft.
    pub fn on_plane(&self, x: f32, y: f32, aspect: f32, z: f32) -> Option<[f32; 2]> {
        let (o, d) = self.ray(x, y, aspect);
        let t = (z - o[2]) / d[2];
        (t.is_finite() && t > 0.0).then(|| [o[0] + d[0] * t, o[1] + d[1] * t])
    }

    /// Wo ein Punkt in der Ansicht erscheint, −1 bis 1. `None` hinter der Kamera.
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<[f32; 2]> {
        let m = self.matrix(aspect);
        let v: [f32; 4] =
            std::array::from_fn(|i| m[0][i] * p[0] + m[1][i] * p[1] + m[2][i] * p[2] + m[3][i]);
        (v[3] > 0.0).then(|| [v[0] / v[3], v[1] / v[3]])
    }

    pub fn matrix(&self, aspect: f32) -> [[f32; 4]; 4] {
        let (f, r, u) = self.axes();
        let e = self.eye();
        let (near, far) = ((self.distance * 0.02).max(0.5), self.distance + 2500.0);
        let k = 1.0 / HALF.tan();
        let a = far / (far - near);
        // Spaltenweise: Projektion mal Ansicht
        let row = |v: Vec3, s: f32| [v[0] * s, v[1] * s, v[2] * s, -dot(v, e) * s];
        let (x, y, z) = (row(r, k / aspect), row(u, k), row(f, 1.0));
        std::array::from_fn(|c| {
            let depth = z[c] * a - if c == 3 { near * a } else { 0.0 };
            [x[c], y[c], depth, z[c]]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(c: &Camera, p: Vec3, aspect: f32) -> [f32; 3] {
        let m = c.matrix(aspect);
        let v: [f32; 4] =
            std::array::from_fn(|i| m[0][i] * p[0] + m[1][i] * p[1] + m[2][i] * p[2] + m[3][i]);
        [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
    }

    #[test]
    fn a_fitted_box_is_fully_visible_from_every_side() {
        for side in [Side::Free, Side::Top, Side::Front, Side::Right] {
            let c = Camera::fit(side, [0.0, 0.0, 0.0], [256.0, 200.0, 90.0], 1.4);
            for i in 0..8 {
                let p = [
                    if i & 1 == 0 { 0.0 } else { 256.0 },
                    if i & 2 == 0 { 0.0 } else { 200.0 },
                    if i & 4 == 0 { 0.0 } else { 90.0 },
                ];
                let q = project(&c, p, 1.4);
                assert!(
                    q[0].abs() <= 1.0 && q[1].abs() <= 1.0 && (0.0..1.0).contains(&q[2]),
                    "{side:?} {q:?}"
                );
            }
        }
    }

    #[test]
    fn a_ray_hits_the_point_it_shows() {
        let c = Camera::fit(Side::Free, [0.0; 3], [256.0, 256.0, 100.0], 1.5);
        let q = c.project([60.0, 90.0, 0.0], 1.5).unwrap();
        let hit = c.on_plane(q[0], q[1], 1.5, 0.0).unwrap();
        assert!(
            (hit[0] - 60.0).abs() < 0.05 && (hit[1] - 90.0).abs() < 0.05,
            "{hit:?}"
        );
    }
}
