use spade::{AngleLimit, ConstrainedDelaunayTriangulation, Point2, RefinementParameters, Triangulation};

use crate::geom::shape_line_chain::ShapeLineChain;
use crate::geom::shape_poly_set::ShapePolySet;
use crate::geom::vector2d::V2;

use super::setup::MeshOptions;

const MM: f64 = 1e-6;
const MERGE_IU: i64 = 500;
const OFF_OUTLINE_IU: f64 = 20_000.0;
const MOST_SKIPPED: usize = 24;

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub points: Vec<(f64, f64)>,
    pub triangles: Vec<[u32; 3]>,
}

fn thinned(chain: &[V2]) -> Vec<V2> {
    let close = |a: V2, b: V2| (i64::from(a.x) - i64::from(b.x)).abs() <= MERGE_IU && (i64::from(a.y) - i64::from(b.y)).abs() <= MERGE_IU;
    let mut kept: Vec<V2> = Vec::with_capacity(chain.len());
    for &point in chain {
        if !kept.last().is_some_and(|&last| close(last, point)) {
            kept.push(point);
        }
    }
    while kept.len() > 1 && close(kept[0], kept[kept.len() - 1]) {
        kept.pop();
    }
    straightened(kept)
}

fn off_chord(point: V2, from: V2, to: V2) -> f64 {
    let (dx, dy) = (f64::from(to.x) - f64::from(from.x), f64::from(to.y) - f64::from(from.y));
    let (px, py) = (f64::from(point.x) - f64::from(from.x), f64::from(point.y) - f64::from(from.y));
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 { ((px * dx + py * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
    (px - along * dx).hypot(py - along * dy)
}

fn straightened(chain: Vec<V2>) -> Vec<V2> {
    if chain.len() <= 4 {
        return chain;
    }
    let mut kept = vec![chain[0]];
    let mut anchor = 0;
    for next in 2..=chain.len() {
        let to = chain[next % chain.len()];
        let too_far = next - anchor > MOST_SKIPPED || chain[anchor + 1..next].iter().any(|&point| off_chord(point, chain[anchor], to) > OFF_OUTLINE_IU);
        if too_far {
            anchor = next - 1;
            kept.push(chain[anchor]);
        }
    }
    if kept.len() < 3 { chain } else { kept }
}

struct Ring<'a> {
    chain: &'a ShapeLineChain,
    low: V2,
    high: V2,
}

impl<'a> Ring<'a> {
    fn new(chain: &'a ShapeLineChain) -> Ring<'a> {
        let (low, high) = chain.cpoints().iter().fold((V2::new(i32::MAX, i32::MAX), V2::new(i32::MIN, i32::MIN)), |(low, high), p| {
            (V2::new(low.x.min(p.x), low.y.min(p.y)), V2::new(high.x.max(p.x), high.y.max(p.y)))
        });
        Ring { chain, low, high }
    }

    fn holds(&self, at: V2) -> bool {
        at.x >= self.low.x && at.x <= self.high.x && at.y >= self.low.y && at.y <= self.high.y && self.chain.point_inside(at, 0, false)
    }
}

fn point(at: V2) -> Point2<f64> {
    Point2::new(f64::from(at.x) * MM, f64::from(at.y) * MM)
}

pub fn triangulate(copper: &ShapePolySet, seeds: &[V2], options: &MeshOptions) -> Result<Mesh, String> {
    let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    for outline in 0..copper.outline_count() {
        let holes = (0..copper.hole_count(outline)).map(|hole| copper.chole(outline, hole));
        for chain in std::iter::once(copper.coutline(outline)).chain(holes) {
            let points = thinned(chain.cpoints());
            if points.len() < 3 {
                continue;
            }
            let mut handles = Vec::with_capacity(points.len());
            for &at in &points {
                handles.push(cdt.insert(point(at)).map_err(|error| error.to_string())?);
            }
            for index in 0..handles.len() {
                let (from, to) = (handles[index], handles[(index + 1) % handles.len()]);
                if from != to {
                    cdt.add_constraint_and_split(from, to, |at| at);
                }
            }
        }
    }
    let rings: Vec<(Ring, Vec<Ring>)> = (0..copper.outline_count())
        .map(|outline| (Ring::new(copper.coutline(outline)), (0..copper.hole_count(outline)).map(|hole| Ring::new(copper.chole(outline, hole))).collect()))
        .collect();
    for &seed in seeds {
        if rings.iter().any(|(outline, holes)| outline.holds(seed) && !holes.iter().any(|hole| hole.holds(seed))) {
            cdt.insert(point(seed)).map_err(|error| error.to_string())?;
        }
    }
    if cdt.num_vertices() < 3 {
        return Ok(Mesh::default());
    }
    let max_area = options.max_edge_mm * options.max_edge_mm * 3f64.sqrt() / 4.0;
    let parameters = RefinementParameters::<f64>::new()
        .exclude_outer_faces(true)
        .with_angle_limit(AngleLimit::from_deg(options.min_angle_deg))
        .with_max_allowed_area(max_area)
        .with_min_required_area(1e-3)
        .with_max_additional_vertices(cdt.num_vertices() * 40 + 200_000);
    let result = cdt.refine(parameters);
    let mut outside = vec![false; cdt.num_all_faces()];
    for face in result.excluded_faces {
        outside[face.index()] = true;
    }
    let mut mesh = Mesh::default();
    let mut index = vec![u32::MAX; cdt.num_vertices()];
    for face in cdt.inner_faces() {
        if outside[face.fix().index()] {
            continue;
        }
        let corners = face.vertices().map(|vertex| {
            let slot = &mut index[vertex.fix().index()];
            if *slot == u32::MAX {
                *slot = mesh.points.len() as u32;
                let at = vertex.position();
                mesh.points.push((at.x / MM, at.y / MM));
            }
            *slot
        });
        mesh.triangles.push(corners);
    }
    Ok(mesh)
}
