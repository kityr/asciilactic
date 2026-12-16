use crate::vec::Vec2;
use rayon::prelude::*;

pub const G: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    StarA,
    StarB,
    HaloA,
    HaloB,
}

impl Species {
    pub fn is_star(self) -> bool {
        matches!(self, Self::StarA | Self::StarB)
    }

    pub fn origin(self) -> f32 {
        match self {
            Self::StarA | Self::HaloA => 0.0,
            Self::StarB | Self::HaloB => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub mass: f32,
    pub species: Species,
    /// Renderer palette coordinate, typically a galaxy origin with a radial core gradient.
    pub tint: f32,
}

const NONE: u32 = u32::MAX;
const LEAF_CAPACITY: usize = 4;
const MAX_DEPTH: u32 = 40;

#[derive(Clone, Copy)]
struct Node {
    half: f32,
    mass: f32,
    com: Vec2,
    children: [u32; 4],
    start: u32,
    count: u32,
}

impl Node {
    fn empty(center: Vec2, half: f32) -> Self {
        Self {
            half,
            mass: 0.0,
            com: center,
            children: [NONE; 4],
            start: 0,
            count: 0,
        }
    }
}

pub struct Tree {
    nodes: Vec<Node>,
    order: Vec<u32>,
}

impl Tree {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            order: Vec::new(),
        }
    }

    pub fn rebuild(&mut self, particles: &[Particle]) {
        self.nodes.clear();
        self.order.clear();
        if particles.is_empty() {
            return;
        }

        self.order.extend(0..particles.len() as u32);

        let mut min = particles[0].pos;
        let mut max = particles[0].pos;
        for p in particles.iter().skip(1) {
            min.x = min.x.min(p.pos.x);
            min.y = min.y.min(p.pos.y);
            max.x = max.x.max(p.pos.x);
            max.y = max.y.max(p.pos.y);
        }

        let center = Vec2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
        let half = (0.5 * (max.x - min.x).max(max.y - min.y) + 1e-3).max(1e-3);
        let len = particles.len();
        build_node(
            &mut self.nodes,
            &mut self.order,
            0,
            len,
            center,
            half,
            0,
            particles,
        );
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

fn partition_by<F>(slice: &mut [u32], pred: F) -> usize
where
    F: Fn(u32) -> bool,
{
    let mut i = 0;
    let mut j = slice.len();
    while i < j {
        if pred(slice[i]) {
            i += 1;
        } else {
            j -= 1;
            slice.swap(i, j);
        }
    }
    i
}

// Splits into four contiguous quadrants: low-left, low-right, high-left, high-right.
fn partition4(slice: &mut [u32], center: Vec2, ps: &[Particle]) -> [usize; 5] {
    let n = slice.len();
    let low = partition_by(slice, |bi| ps[bi as usize].pos.y < center.y);
    let q0 = partition_by(&mut slice[..low], |bi| ps[bi as usize].pos.x < center.x);
    let q2 = partition_by(&mut slice[low..], |bi| ps[bi as usize].pos.x < center.x);
    [0, q0, low, low + q2, n]
}

#[allow(clippy::too_many_arguments)]
fn build_node(
    nodes: &mut Vec<Node>,
    order: &mut [u32],
    base: usize,
    len: usize,
    center: Vec2,
    half: f32,
    depth: u32,
    ps: &[Particle],
) -> u32 {
    let idx = nodes.len() as u32;
    nodes.push(Node::empty(center, half));

    let mut mass = 0.0f32;
    let mut mx = 0.0f32;
    let mut my = 0.0f32;
    for &bi in &order[base..base + len] {
        let p = &ps[bi as usize];
        mass += p.mass;
        mx += p.mass * p.pos.x;
        my += p.mass * p.pos.y;
    }
    nodes[idx as usize].mass = mass;
    nodes[idx as usize].com = if mass > 0.0 {
        Vec2::new(mx / mass, my / mass)
    } else {
        center
    };

    if len <= LEAF_CAPACITY || depth >= MAX_DEPTH {
        nodes[idx as usize].start = base as u32;
        nodes[idx as usize].count = len as u32;
        return idx;
    }

    let [_, s1, s2, s3, s4] = partition4(&mut order[base..base + len], center, ps);
    let ranges = [(0, s1), (s1, s2), (s2, s3), (s3, s4)];
    let h = half * 0.5;
    let centers = [
        Vec2::new(center.x - h, center.y - h),
        Vec2::new(center.x + h, center.y - h),
        Vec2::new(center.x - h, center.y + h),
        Vec2::new(center.x + h, center.y + h),
    ];

    for (q, &(lo, hi)) in ranges.iter().enumerate() {
        if lo < hi {
            let child = build_node(
                nodes,
                order,
                base + lo,
                hi - lo,
                centers[q],
                h,
                depth + 1,
                ps,
            );
            nodes[idx as usize].children[q] = child;
        }
    }

    idx
}

#[allow(clippy::too_many_arguments)]
fn accumulate_force(
    node_idx: u32,
    px: f32,
    py: f32,
    self_index: usize,
    nodes: &[Node],
    order: &[u32],
    ps: &[Particle],
    theta2: f32,
    eps2: f32,
) -> Vec2 {
    let node = &nodes[node_idx as usize];

    if node.count > 0 {
        let start = node.start as usize;
        let end = start + node.count as usize;
        let mut ax = 0.0f32;
        let mut ay = 0.0f32;
        for &bi in &order[start..end] {
            let j = bi as usize;
            if j == self_index {
                continue;
            }
            let p = &ps[j];
            let dx = p.pos.x - px;
            let dy = p.pos.y - py;
            let r2 = dx * dx + dy * dy + eps2;
            let inv = G * p.mass / (r2 * r2.sqrt());
            ax += dx * inv;
            ay += dy * inv;
        }
        return Vec2::new(ax, ay);
    }

    let dx = node.com.x - px;
    let dy = node.com.y - py;
    let r2_plain = dx * dx + dy * dy;
    let size = node.half * 2.0;
    if size * size < theta2 * r2_plain {
        let r2 = r2_plain + eps2;
        let inv = G * node.mass / (r2 * r2.sqrt());
        return Vec2::new(dx * inv, dy * inv);
    }

    let mut a = Vec2::ZERO;
    for &child in &node.children {
        if child != NONE {
            a += accumulate_force(child, px, py, self_index, nodes, order, ps, theta2, eps2);
        }
    }
    a
}

fn compute_force(
    particle_index: usize,
    ps: &[Particle],
    nodes: &[Node],
    order: &[u32],
    theta2: f32,
    eps2: f32,
) -> Vec2 {
    if nodes.is_empty() {
        return Vec2::ZERO;
    }
    let p = &ps[particle_index];
    accumulate_force(
        0,
        p.pos.x,
        p.pos.y,
        particle_index,
        nodes,
        order,
        ps,
        theta2,
        eps2,
    )
}

pub struct NBody {
    pub particles: Vec<Particle>,
    pub acc: Vec<Vec2>,
    pub eps: f32,
    pub theta: f32,
    tree: Tree,
}

impl NBody {
    pub fn new(particles: Vec<Particle>, eps: f32, theta: f32) -> Self {
        let mut body = Self {
            acc: vec![Vec2::ZERO; particles.len()],
            particles,
            eps,
            theta,
            tree: Tree::new(),
        };
        body.compute_accels();
        body
    }

    pub fn compute_accels(&mut self) {
        self.tree.rebuild(&self.particles);
        let nodes = &self.tree.nodes;
        let order = &self.tree.order;
        let ps = &self.particles;
        let theta2 = self.theta * self.theta;
        let eps2 = self.eps * self.eps;
        self.acc.par_iter_mut().enumerate().for_each(|(i, out)| {
            *out = compute_force(i, ps, nodes, order, theta2, eps2);
        });
    }

    pub fn step(&mut self, dt: f32) {
        let half = dt * 0.5;
        for (p, a) in self.particles.iter_mut().zip(self.acc.iter()) {
            p.vel += *a * half;
            p.pos += p.vel * dt;
        }
        self.compute_accels();
        for (p, a) in self.particles.iter_mut().zip(self.acc.iter()) {
            p.vel += *a * half;
        }
    }

    pub fn advance(&mut self, steps: u32, dt: f32) {
        for _ in 0..steps {
            self.step(dt);
        }
    }

    pub fn tree_node_count(&self) -> usize {
        self.tree.node_count()
    }
}

pub fn direct_accels(ps: &[Particle], eps: f32) -> Vec<Vec2> {
    let n = ps.len();
    let mut acc = vec![Vec2::ZERO; n];
    let eps2 = eps * eps;
    for i in 0..n {
        for j in (i + 1)..n {
            let dx = ps[j].pos.x - ps[i].pos.x;
            let dy = ps[j].pos.y - ps[i].pos.y;
            let r2 = dx * dx + dy * dy + eps2;
            let inv = G / (r2 * r2.sqrt());
            let fx = dx * inv;
            let fy = dy * inv;
            acc[i].x += ps[j].mass * fx;
            acc[i].y += ps[j].mass * fy;
            acc[j].x -= ps[i].mass * fx;
            acc[j].y -= ps[i].mass * fy;
        }
    }
    acc
}

pub fn kinetic_energy(ps: &[Particle]) -> f32 {
    ps.iter()
        .map(|p| 0.5 * p.mass * (p.vel.x * p.vel.x + p.vel.y * p.vel.y))
        .sum()
}

pub fn potential_energy_direct(ps: &[Particle], eps: f32) -> f32 {
    let n = ps.len();
    let eps2 = eps * eps;
    let mut sum = 0.0f32;
    for i in 0..n {
        for j in (i + 1)..n {
            let dx = ps[j].pos.x - ps[i].pos.x;
            let dy = ps[j].pos.y - ps[i].pos.y;
            sum -= G * ps[i].mass * ps[j].mass / (dx * dx + dy * dy + eps2).sqrt();
        }
    }
    sum
}

pub fn center_of_mass(ps: &[Particle]) -> (Vec2, f32) {
    let mut mass = 0.0f32;
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    for p in ps {
        mass += p.mass;
        x += p.mass * p.pos.x;
        y += p.mass * p.pos.y;
    }
    if mass > 0.0 {
        (Vec2::new(x / mass, y / mass), mass)
    } else {
        (Vec2::ZERO, 0.0)
    }
}

pub fn total_momentum(ps: &[Particle]) -> Vec2 {
    let mut px = 0.0f32;
    let mut py = 0.0f32;
    for p in ps {
        px += p.mass * p.vel.x;
        py += p.mass * p.vel.y;
    }
    Vec2::new(px, py)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    fn random_particles(n: usize, seed: u64) -> Vec<Particle> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        (0..n)
            .map(|i| Particle {
                pos: Vec2::new(rng.gen_range(-2.0..2.0), rng.gen_range(-2.0..2.0)),
                vel: Vec2::new(rng.gen_range(-0.3..0.3), rng.gen_range(-0.3..0.3)),
                mass: rng.gen_range(0.2..1.5),
                species: if i % 2 == 0 {
                    Species::StarA
                } else {
                    Species::HaloA
                },
                tint: if i % 2 == 0 { 0.0 } else { 0.5 },
            })
            .collect()
    }

    #[test]
    fn tree_force_approaches_direct_force() {
        let ps = random_particles(128, 9);
        let eps = 0.05;
        let exact = direct_accels(&ps, eps);

        let theta = 0.25;
        let mut tree = Tree::new();
        tree.rebuild(&ps);
        let approx: Vec<Vec2> = (0..ps.len())
            .map(|i| compute_force(i, &ps, &tree.nodes, &tree.order, theta * theta, eps * eps))
            .collect();

        let mut max_err = 0.0f32;
        let mut max_mag = 0.0f32;
        for (a, b) in exact.iter().zip(approx.iter()) {
            let err = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
            max_err = max_err.max(err);
            max_mag = max_mag.max(a.length());
        }
        assert!(
            max_err < max_mag * 0.02,
            "max error {max_err} vs force {max_mag}"
        );
    }

    #[test]
    fn exact_tree_matches_direct_force() {
        let ps = random_particles(60, 3);
        let eps = 0.08;
        let exact = direct_accels(&ps, eps);
        let mut tree = Tree::new();
        tree.rebuild(&ps);
        for (i, e) in exact.iter().enumerate() {
            let got = compute_force(i, &ps, &tree.nodes, &tree.order, 0.0, eps * eps);
            assert!(
                (got.x - e.x).abs() < 1e-3 && (got.y - e.y).abs() < 1e-3,
                "{got:?} != {e:?}"
            );
        }
    }

    #[test]
    fn leapfrog_conserves_energy_and_momentum() {
        let mut ps = random_particles(16, 11);
        let eps = 0.15;
        let dt = 0.002;
        let mut acc = direct_accels(&ps, eps);
        let e0 = kinetic_energy(&ps) + potential_energy_direct(&ps, eps);
        let p0 = total_momentum(&ps);
        let steps = 300;
        for _ in 0..steps {
            for (p, a) in ps.iter_mut().zip(acc.iter()) {
                p.vel += *a * (dt * 0.5);
                p.pos += p.vel * dt;
            }
            acc = direct_accels(&ps, eps);
            for (p, a) in ps.iter_mut().zip(acc.iter()) {
                p.vel += *a * (dt * 0.5);
            }
        }
        let e1 = kinetic_energy(&ps) + potential_energy_direct(&ps, eps);
        let p1 = total_momentum(&ps);
        assert!(
            (e1 - e0).abs() / e0.abs().max(1.0) < 2e-3,
            "energy drift {} -> {}",
            e0,
            e1
        );
        assert!((p1.x - p0.x).abs() < 1e-4 && (p1.y - p0.y).abs() < 1e-4);
    }

    #[test]
    fn two_body_orbit_is_stable_with_tree() {
        let m = 1.0f32;
        let r = 1.0f32;
        let eps = 0.002f32;
        let separation = r;
        let soft = separation * separation + eps * eps;
        let v_rel = (G * 2.0 * m * separation * separation / (soft * soft.sqrt())).sqrt();
        let v = v_rel * 0.5;
        let particles = vec![
            Particle {
                pos: Vec2::new(-0.5, 0.0),
                vel: Vec2::new(0.0, v),
                mass: m,
                species: Species::StarA,
                tint: 0.0,
            },
            Particle {
                pos: Vec2::new(0.5, 0.0),
                vel: Vec2::new(0.0, -v),
                mass: m,
                species: Species::StarB,
                tint: 1.0,
            },
        ];
        let mut body = NBody::new(particles, eps, 0.0);
        let period = 2.0 * std::f32::consts::PI * r.sqrt() / (G * 2.0 * m).sqrt();
        let steps = 4_000;
        let dt = period / steps as f32;
        body.advance(steps as u32, dt);
        let p = &body.particles;
        let d0 = (p[0].pos - Vec2::new(-0.5, 0.0)).length();
        let d1 = (p[1].pos - Vec2::new(0.5, 0.0)).length();
        assert!(d0 < 0.02, "particle 0 drifted {d0}");
        assert!(d1 < 0.02, "particle 1 drifted {d1}");
    }
}
