// Port of KiCad 10.0.8 libs/kimath/src/bezier_curves.cpp (BEZIER_POLY::GetPoly for double points).
use super::geometry::V2D;

fn sub(a: V2D, b: V2D) -> V2D {
    V2D::new(a.x - b.x, a.y - b.y)
}

fn add_scaled(a: V2D, t: f64, delta: V2D) -> V2D {
    V2D::new(a.x + t * delta.x, a.y + t * delta.y)
}

fn cross(a: V2D, b: V2D) -> f64 {
    a.x * b.y - a.y * b.x
}

fn dot(a: V2D, b: V2D) -> f64 {
    a.x * b.x + a.y * b.y
}

fn squared_norm(a: V2D) -> f64 {
    a.x * a.x + a.y * a.y
}

fn euclidean_norm(a: V2D) -> f64 {
    if a.x.abs() == a.y.abs() {
        a.x.abs() * std::f64::consts::SQRT_2
    } else if a.x == 0.0 {
        a.y.abs()
    } else if a.y == 0.0 {
        a.x.abs()
    } else {
        a.x.hypot(a.y)
    }
}

#[derive(Clone)]
struct Bezier {
    points: Vec<V2D>,
}

fn approx_int(x: f64) -> f64 {
    let d = 0.6744897501960817_f64;
    let d4 = d * d * d * d;
    x / (1.0 - d + (d4 + x * x * 0.25).powf(0.25))
}

fn approx_inv_int(x: f64) -> f64 {
    let p = 0.39538816_f64;
    x * (1.0 - p + (p * p + 0.25 * x * x).sqrt())
}

impl Bezier {
    fn is_nan(&self) -> bool {
        self.points.iter().any(|p| p.x.is_nan() || p.y.is_nan())
    }

    fn is_flat(&self, max_error: f64) -> bool {
        let p = &self.points;
        if p.len() == 3 {
            let d21 = sub(p[1], p[0]);
            let d31 = sub(p[2], p[0]);
            let t = dot(d21, d31) / squared_norm(d31);
            let u = t.max(0.0).min(1.0);
            let nearest = add_scaled(p[0], u, d31);
            let delta = sub(p[1], nearest);
            0.5 * euclidean_norm(delta) <= max_error
        } else {
            let delta = sub(p[3], p[0]);
            let d21 = sub(p[1], p[0]);
            let d31 = sub(p[2], p[0]);
            let cross1 = cross(delta, d21);
            let cross2 = cross(delta, d31);
            let inv_delta_sq = 1.0 / squared_norm(delta);
            let d1 = cross1 * cross1 * inv_delta_sq;
            let d2 = cross2 * cross2 * inv_delta_sq;
            let factor = if cross1 * cross2 > 0.0 { 3.0 / 4.0 } else { 4.0 / 9.0 };
            let f2 = factor * factor;
            let tol = max_error * max_error;
            d1 * f2 <= tol && d2 * f2 <= tol
        }
    }

    fn eval(&self, t: f64) -> V2D {
        let p = &self.points;
        let omt = 1.0 - t;
        let omt2 = omt * omt;
        if p.len() == 3 {
            V2D::new(
                omt2 * p[0].x + 2.0 * omt * t * p[1].x + t * t * p[2].x,
                omt2 * p[0].y + 2.0 * omt * t * p[1].y + t * t * p[2].y,
            )
        } else {
            let omt3 = omt * omt2;
            let t2 = t * t;
            let t3 = t * t2;
            V2D::new(
                omt3 * p[0].x + 3.0 * t * omt2 * p[1].x + 3.0 * t2 * omt * p[2].x + t3 * p[3].x,
                omt3 * p[0].y + 3.0 * t * omt2 * p[1].y + 3.0 * t2 * omt * p[2].y + t3 * p[3].y,
            )
        }
    }

    fn quad_poly(&self, output: &mut Vec<V2D>, max_error: f64) {
        let p = &self.points;
        let ddx = 2.0 * p[1].x - p[0].x - p[2].x;
        let ddy = 2.0 * p[1].y - p[0].y - p[2].y;
        let u0 = (p[1].x - p[0].x) * ddx + (p[1].y - p[0].y) * ddy;
        let u2 = (p[2].x - p[1].x) * ddx + (p[2].y - p[1].y) * ddy;
        let cross = (p[2].x - p[0].x) * ddy - (p[2].y - p[0].y) * ddx;
        let x0 = u0 / cross;
        let x2 = u2 / cross;
        let scale = cross.abs() / (ddx.hypot(ddy) * (x2 - x0).abs());
        let a0 = approx_int(x0);
        let a2 = approx_int(x2);
        let count = (0.5 * (a2 - a0).abs() * (scale / max_error).sqrt()).ceil();
        let n = if count.is_finite() && count < f64::from(i32::MAX) { count as i32 } else { 0 };
        let v0 = approx_inv_int(a0);
        let v2 = approx_inv_int(a2);
        output.push(p[0]);
        for ii in 0..n {
            let u = approx_inv_int(a0 + (a2 - a0) * f64::from(ii) / f64::from(n));
            let t = (u - v0) / (v2 - v0);
            output.push(self.eval(t));
        }
        output.push(p[2]);
    }

    fn number_of_inflection_points(&self) -> i32 {
        let p = &self.points;
        let d21 = sub(p[1], p[0]);
        let d32 = sub(p[2], p[1]);
        let d43 = sub(p[3], p[2]);
        let cross1 = cross(d21, d32) * cross(d32, d43);
        let cross2 = cross(d21, d32) * cross(d21, d43);
        if cross1 < 0.0 {
            return 1;
        } else if cross2 > 0.0 {
            return 0;
        }
        let b1 = dot(d21, d32) > 0.0;
        let b2 = dot(d32, d43) > 0.0;
        if b1 ^ b2 { 0 } else { -1 }
    }

    fn third_control_point_deviation(&self) -> f64 {
        let p = &self.points;
        let delta = sub(p[1], p[0]);
        let len_sq = squared_norm(delta);
        if len_sq < 1e-6 {
            return 0.0;
        }
        let len = len_sq.sqrt();
        let r = (p[1].y - p[0].y) / len;
        let s = (p[0].x - p[1].x) / len;
        let u = (p[1].x * p[0].y - p[0].x * p[1].y) / len;
        (r * p[2].x + s * p[2].y + u).abs()
    }

    fn subdivide(&self, t: f64) -> (Bezier, Bezier) {
        let p = &self.points;
        let left_ctrl1 = add_scaled(p[0], t, sub(p[1], p[0]));
        let tmp = add_scaled(p[1], t, sub(p[2], p[1]));
        let left_ctrl2 = add_scaled(left_ctrl1, t, sub(tmp, left_ctrl1));
        let right_ctrl2 = add_scaled(p[2], t, sub(p[3], p[2]));
        let right_ctrl1 = add_scaled(tmp, t, sub(right_ctrl2, tmp));
        let shared = add_scaled(left_ctrl2, t, sub(right_ctrl1, left_ctrl2));
        (Bezier { points: vec![p[0], left_ctrl1, left_ctrl2, shared] }, Bezier { points: vec![shared, right_ctrl1, right_ctrl2, p[3]] })
    }

    fn recursive_segmentation(&self, output: &mut Vec<V2D>, threshold: f64) {
        let mut stack = vec![self.clone()];
        while let Some(bezier) = stack.last() {
            if bezier.points[3] == bezier.points[0] {
                stack.pop();
            } else if bezier.is_flat(threshold) {
                output.push(bezier.points[3]);
                stack.pop();
            } else {
                let (left, right) = bezier.subdivide(0.5);
                *stack.last_mut().expect("stack is not empty") = right;
                stack.push(left);
            }
        }
    }

    fn find_inflection_points(&self) -> (i32, f64, f64) {
        let p = &self.points;
        let a = V2D::new(-p[0].x + 3.0 * p[1].x - 3.0 * p[2].x + p[3].x, -p[0].y + 3.0 * p[1].y - 3.0 * p[2].y + p[3].y);
        let b = V2D::new(3.0 * p[0].x - 6.0 * p[1].x + 3.0 * p[2].x, 3.0 * p[0].y - 6.0 * p[1].y + 3.0 * p[2].y);
        let c = V2D::new(-3.0 * p[0].x + 3.0 * p[1].x, -3.0 * p[0].y + 3.0 * p[1].y);
        let qa = 3.0 * cross(a, b);
        let qb = 3.0 * cross(a, c);
        let qc = cross(b, c);
        let r2 = qb * qb - 4.0 * qa * qc;
        if r2 >= 0.0 && qa != 0.0 {
            let r = r2.sqrt();
            let mut t1 = (-qb + r) / (2.0 * qa);
            let mut t2 = (-qb - r) / (2.0 * qa);
            let in_range = |t: f64| t > 0.0 && t < 1.0;
            if in_range(t1) && in_range(t2) {
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                return (if t2 - t1 > 0.00001 { 2 } else { 1 }, t1, t2);
            } else if in_range(t1) {
                return (1, t1, 0.0);
            } else if in_range(t2) {
                return (1, t2, 0.0);
            }
        }
        (0, 0.0, 0.0)
    }

    fn cubic_parabolic_approx(&self, output: &mut Vec<V2D>, max_error: f64) {
        let mut current = self.clone();
        loop {
            if current.is_nan() {
                break;
            }
            if current.is_flat(max_error) {
                output.push(current.points[3]);
                break;
            }
            let d = current.third_control_point_deviation();
            let t = 2.0 * (max_error / (3.0 * d)).sqrt();
            if t > 1.0 {
                current.recursive_segmentation(output, max_error);
                break;
            }
            let (first, rest) = current.subdivide(t);
            if first.is_flat(max_error) {
                output.push(first.points[3]);
            } else {
                first.recursive_segmentation(output, max_error);
            }
            current = rest;
        }
    }

    fn cubic_poly(&self, output: &mut Vec<V2D>, max_error: f64) {
        output.push(self.points[0]);
        if self.number_of_inflection_points() == 0 {
            self.cubic_parabolic_approx(output, max_error);
            return;
        }
        let (count, t1, _) = self.find_inflection_points();
        if count == 2 {
            let (sub1, tmp1) = self.subdivide(t1);
            sub1.cubic_parabolic_approx(output, max_error);
            let (found, t1, _) = tmp1.find_inflection_points();
            if found == 0 {
                output.push(tmp1.points[3]);
                return;
            }
            let (sub2, sub3) = tmp1.subdivide(t1);
            sub2.recursive_segmentation(output, max_error);
            sub3.cubic_parabolic_approx(output, max_error);
        } else if count == 1 {
            let (sub1, sub2) = self.subdivide(t1);
            sub1.cubic_parabolic_approx(output, max_error);
            sub2.cubic_parabolic_approx(output, max_error);
        } else {
            self.cubic_parabolic_approx(output, max_error);
        }
    }
}

pub fn flatten(control_points: Vec<V2D>, max_error: f64) -> Vec<V2D> {
    let max_error = if max_error <= 0.0 { 10.0 } else { max_error };
    let bezier = Bezier { points: control_points };
    let mut output = Vec::new();
    if bezier.points.len() == 3 {
        bezier.quad_poly(&mut output, max_error);
    } else {
        bezier.cubic_poly(&mut output, max_error);
    }
    output
}
