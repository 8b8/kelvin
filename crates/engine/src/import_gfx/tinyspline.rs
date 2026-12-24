// Port of KiCad 10.0.8 thirdparty/tinyspline_lib/tinyspline.c (ts_bspline_new, ts_bspline_set_knots, the de Boor evaluation,
// ts_int_bspline_insert_knot, ts_bspline_split, ts_int_bspline_resize, ts_bspline_to_beziers, ts_bspline_elevate_degree) and
// tinysplinecxx.cxx (the BSpline wrapper that the DXF plugin uses).

const TS_MAX_NUM_KNOTS: usize = 10000;
const TS_KNOT_EPSILON: f64 = 1e-4_f32 as f64;
pub const TS_POINT_EPSILON: f64 = 1e-5_f32 as f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplineError;

type Res<T> = Result<T, SplineError>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BSplineType {
    Opened,
    Clamped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BSpline {
    pub deg: usize,
    pub dim: usize,
    pub ctrlp: Vec<f64>,
    pub knots: Vec<f64>,
}

struct DeBoorNet {
    u: f64,
    k: usize,
    s: usize,
    h: usize,
    points: Vec<f64>,
}

fn knots_equal(x: f64, y: f64) -> bool {
    (x - y).abs() < TS_KNOT_EPSILON
}

fn distance(x: &[f64], y: &[f64], dim: usize) -> f64 {
    let mut sum = 0.0;
    for i in 0..dim {
        sum += (x[i] - y[i]) * (x[i] - y[i]);
    }
    sum.sqrt()
}

impl BSpline {
    pub fn new(num_control_points: usize, dim: usize, degree: usize, kind: BSplineType) -> Res<BSpline> {
        let order = degree.wrapping_add(1);
        let num_knots = num_control_points.wrapping_add(order);
        if dim < 1 || num_knots > TS_MAX_NUM_KNOTS || degree >= num_control_points {
            return Err(SplineError);
        }
        let mut spline = BSpline { deg: degree, dim, ctrlp: vec![0.0; num_control_points * dim], knots: vec![0.0; num_knots] };
        spline.generate_knots(kind);
        Ok(spline)
    }

    fn generate_knots(&mut self, kind: BSplineType) {
        let n_knots = self.knots.len();
        let deg = self.deg;
        let order = deg + 1;
        match kind {
            BSplineType::Opened => {
                self.knots[0] = 0.0;
                let fac = 1.0 / (n_knots - 1) as f64;
                for i in 1..n_knots - 1 {
                    self.knots[i] = i as f64 * fac;
                }
                self.knots[n_knots - 1] = 1.0;
            }
            BSplineType::Clamped => {
                let fac = 1.0 / (n_knots - 2 * deg - 1) as f64;
                for knot in &mut self.knots[..order] {
                    *knot = 0.0;
                }
                let mut i = order;
                while i < n_knots - order {
                    self.knots[i] = (i - deg) as f64 * fac;
                    i += 1;
                }
                for knot in &mut self.knots[i..i + order] {
                    *knot = 1.0;
                }
            }
        }
    }

    pub fn order(&self) -> usize {
        self.deg + 1
    }

    pub fn num_control_points(&self) -> usize {
        self.ctrlp.len() / self.dim
    }

    pub fn set_control_points(&mut self, ctrlp: &[f64]) -> Res<()> {
        if ctrlp.len() != self.ctrlp.len() {
            return Err(SplineError);
        }
        self.ctrlp.copy_from_slice(ctrlp);
        Ok(())
    }

    pub fn set_knots(&mut self, knots: &[f64]) -> Res<()> {
        if knots.len() != self.knots.len() {
            return Err(SplineError);
        }
        let order = self.order();
        let mut last = knots[0];
        let mut mult = 1;
        for &knot in &knots[1..] {
            if knots_equal(last, knot) {
                mult += 1;
            } else if last > knot {
                return Err(SplineError);
            } else {
                mult = 0;
            }
            if mult > order {
                return Err(SplineError);
            }
            last = knot;
        }
        self.knots.copy_from_slice(knots);
        Ok(())
    }

    fn domain(&self) -> (f64, f64) {
        (self.knots[self.deg], self.knots[self.knots.len() - self.order()])
    }

    fn find_knot(&self, knot: f64) -> Res<(f64, usize, usize)> {
        let deg = self.deg;
        let num_knots = self.knots.len();
        let knots = &self.knots;
        let mut knot = knot;
        let (min, max) = self.domain();
        if knot < min {
            if knots_equal(knot, min) {
                knot = min;
            } else {
                return Err(SplineError);
            }
        } else if knot > max && !knots_equal(knot, max) {
            return Err(SplineError);
        }
        let mut idx;
        if knots_equal(knot, knots[num_knots - 1]) {
            idx = num_knots - 1;
        } else {
            let mut low = 0;
            let mut high = num_knots - 1;
            idx = (low + high) / 2;
            while knot < knots[idx] || knot >= knots[idx + 1] {
                if knot < knots[idx] {
                    high = idx;
                } else {
                    low = idx;
                }
                idx = (low + high) / 2;
            }
        }
        while idx < num_knots - 1 && knots_equal(knot, knots[idx + 1]) {
            idx += 1;
        }
        if knots_equal(knot, knots[idx]) {
            knot = knots[idx];
        }
        let mut mult = deg + 1;
        while mult > 0 {
            if knots_equal(knot, knots[idx - (mult - 1)]) {
                break;
            }
            mult -= 1;
        }
        Ok((knot, idx, mult))
    }

    fn eval(&self, u: f64) -> Res<DeBoorNet> {
        let deg = self.deg;
        let order = self.order();
        let dim = self.dim;
        let num_knots = self.knots.len();
        let num_points = ((order * (order + 1)) as f32 * 0.5_f32) as usize;
        let fixed_num_points = num_points.max(2);
        let mut points = vec![0.0; fixed_num_points * dim];
        let (u, k, s) = self.find_knot(u)?;
        let h = deg.saturating_sub(s);
        let net_u = u;
        if s == order {
            if k == deg || k == num_knots - 1 {
                let from = if k == deg { 0 } else { (k - s) * dim };
                points[..dim].copy_from_slice(&self.ctrlp[from..from + dim]);
            } else {
                let from = (k - s) * dim;
                points[..2 * dim].copy_from_slice(&self.ctrlp[from..from + 2 * dim]);
            }
        } else {
            let fst = k - deg;
            let lst = k - s;
            let n = lst - fst + 1;
            points[..n * dim].copy_from_slice(&self.ctrlp[fst * dim..(fst + n) * dim]);
            let mut lidx = 0;
            let mut ridx = dim;
            let mut tidx = n * dim;
            let mut r = 1;
            while r <= h {
                let mut i = fst + r;
                while i <= lst {
                    let ui = self.knots[i];
                    let a = (net_u - ui) / (self.knots[i + deg - r + 1] - ui);
                    let a_hat = 1.0 - a;
                    for _ in 0..dim {
                        points[tidx] = a_hat * points[lidx] + a * points[ridx];
                        tidx += 1;
                        lidx += 1;
                        ridx += 1;
                    }
                    i += 1;
                }
                lidx += dim;
                ridx += dim;
                r += 1;
            }
        }
        Ok(DeBoorNet { u: net_u, k, s, h, points })
    }

    fn resize(&self, n: i32, back: bool) -> Res<BSpline> {
        if n == 0 {
            return Ok(self.clone());
        }
        let dim = self.dim;
        let num_ctrlp = self.num_control_points();
        let num_knots = self.knots.len();
        let nnum_ctrlp = (num_ctrlp as i64 + i64::from(n)) as usize;
        let mut tmp = BSpline::new(nnum_ctrlp, dim, self.deg, BSplineType::Opened)?;
        let nnum_knots = (num_knots as i64 + i64::from(n)) as usize;
        let min_ctrlp = if n < 0 { nnum_ctrlp } else { num_ctrlp };
        let min_knots = if n < 0 { nnum_knots } else { num_knots };
        let shift = n.unsigned_abs() as usize;
        if !back && n < 0 {
            tmp.ctrlp[..min_ctrlp * dim].copy_from_slice(&self.ctrlp[shift * dim..shift * dim + min_ctrlp * dim]);
            tmp.knots[..min_knots].copy_from_slice(&self.knots[shift..shift + min_knots]);
        } else if !back && n > 0 {
            tmp.ctrlp[shift * dim..shift * dim + min_ctrlp * dim].copy_from_slice(&self.ctrlp[..min_ctrlp * dim]);
            tmp.knots[shift..shift + min_knots].copy_from_slice(&self.knots[..min_knots]);
        } else {
            tmp.ctrlp[..min_ctrlp * dim].copy_from_slice(&self.ctrlp[..min_ctrlp * dim]);
            tmp.knots[..min_knots].copy_from_slice(&self.knots[..min_knots]);
        }
        Ok(tmp)
    }

    fn insert_knot(&self, net: &DeBoorNet, n: usize) -> Res<BSpline> {
        let deg = self.deg;
        let order = self.order();
        let dim = self.dim;
        let knot = net.u;
        let k = net.k;
        let mult = net.s;
        if n == 0 {
            return Ok(self.clone());
        }
        if mult + n > order {
            return Err(SplineError);
        }
        let mut result = self.resize(n as i32, true)?;
        let num_ctrlp_result = result.num_control_points();
        let num_knots_result = result.knots.len();
        let big_n = net.h + 1;
        result.ctrlp[..(k - deg) * dim].copy_from_slice(&self.ctrlp[..(k - deg) * dim]);
        let tail = (num_ctrlp_result - n - (k - deg + big_n)) * dim;
        let from = dim * (k - deg + big_n);
        let to = dim * (k - deg + big_n + n);
        result.ctrlp[to..to + tail].copy_from_slice(&self.ctrlp[from..from + tail]);
        result.knots[..k + 1].copy_from_slice(&self.knots[..k + 1]);
        let knot_tail = num_knots_result - n - (k + 1);
        result.knots[k + 1 + n..k + 1 + n + knot_tail].copy_from_slice(&self.knots[k + 1..k + 1 + knot_tail]);

        let points = &net.points;
        let mut from: isize = 0;
        let mut to = (k - deg) * dim;
        let mut stride = (big_n * dim) as isize;
        for _ in 0..n {
            result.ctrlp[to..to + dim].copy_from_slice(&points[from as usize..from as usize + dim]);
            from += stride;
            to += dim;
            stride -= dim as isize;
        }
        let middle = (big_n - n) * dim;
        result.ctrlp[to..to + middle].copy_from_slice(&points[from as usize..from as usize + middle]);
        from -= dim as isize;
        to += middle;
        stride = -((big_n - n + 1) as isize) * dim as isize;
        for _ in 0..n {
            result.ctrlp[to..to + dim].copy_from_slice(&points[from as usize..from as usize + dim]);
            from += stride;
            stride -= dim as isize;
            to += dim;
        }
        for knot_slot in &mut result.knots[k + 1..k + 1 + n] {
            *knot_slot = knot;
        }
        Ok(result)
    }

    fn split(&self, knot: f64) -> Res<(BSpline, usize)> {
        let net = self.eval(knot)?;
        if net.s == self.order() {
            Ok((self.clone(), net.k))
        } else {
            let split = self.insert_knot(&net, net.h + 1)?;
            Ok((split, net.k + net.h + 1))
        }
    }

    pub fn to_beziers(&self) -> Res<BSpline> {
        let deg = self.deg;
        let order = self.order();
        let mut tmp = self.clone();
        let u_min = tmp.knots[deg];
        if !knots_equal(tmp.knots[0], u_min) {
            let (split, k) = tmp.split(u_min)?;
            tmp = split;
            let resize = -(deg as i64) + (deg as i64 * 2 - k as i64);
            tmp = tmp.resize(resize as i32, false)?;
        }
        let mut num_knots = tmp.knots.len();
        let u_max = tmp.knots[num_knots - order];
        if !knots_equal(tmp.knots[num_knots - 1], u_max) {
            let (split, k) = tmp.split(u_max)?;
            tmp = split;
            num_knots = tmp.knots.len();
            let resize = -(deg as i64) + (k as i64 - (num_knots - order) as i64);
            tmp = tmp.resize(resize as i32, true)?;
            num_knots = tmp.knots.len();
        }
        let mut k = order;
        while k < num_knots - order {
            let knot = tmp.knots[k];
            let (split, index) = tmp.split(knot)?;
            tmp = split;
            k = index;
            num_knots = tmp.knots.len();
            k += 1;
        }
        Ok(tmp)
    }

    pub fn elevate_degree(&self, amount: usize, epsilon: f64) -> Res<BSpline> {
        if amount == 0 {
            return Ok(self.clone());
        }
        let mut worker = self.to_beziers()?;
        let num_beziers = worker.num_control_points() / worker.order();
        worker = worker.resize(((num_beziers + 1) * amount) as i32, true)?;
        let dim = worker.dim;
        let mut order = worker.order();
        let ctrlp = &mut worker.ctrlp;
        let knots = &mut worker.knots;

        let mut i = num_beziers - 1;
        while i > 0 {
            let offset = i * order * dim;
            ctrlp.copy_within(offset..offset + dim * order, offset + i * amount * dim);
            i -= 1;
        }
        let mut i = num_beziers;
        while i > 0 {
            let offset = i * order;
            knots.copy_within(offset..offset + order, offset + i * amount);
            i -= 1;
        }
        for a in 0..amount {
            for i in 0..num_beziers {
                let offset = (i * order + i * (amount - a)) * dim;
                ctrlp.copy_within(offset + (order - 1) * dim..offset + order * dim, offset + order * dim);
                let mut c = order - 1;
                while c > 0 {
                    let idx = offset + c * dim;
                    let f = c as f64 / order as f64;
                    let f_hat = 1.0 - f;
                    for d in 0..dim {
                        ctrlp[idx + d] = f * ctrlp[idx + d - dim] + f_hat * ctrlp[idx + d];
                    }
                    c -= 1;
                }
                let offset = i * order + i * (amount - a);
                knots[offset + order] = knots[offset];
            }
            let offset = num_beziers * order + num_beziers * (amount - a);
            knots[offset + order] = knots[offset];
            order += 1;
        }
        let mut removed = 0;
        for i in 0..num_beziers.saturating_sub(1) {
            let last = (i * order - removed + (order - 1)) * dim;
            let first = last + dim;
            if distance(&ctrlp[last..], &ctrlp[first..], dim) <= epsilon {
                let count = (num_beziers - 1 - i) * order * dim;
                ctrlp.copy_within(first..first + count, last);
                let last = i * order - removed + (2 * order - 1);
                let first = last + 1;
                let count = (num_beziers - 1 - i) * order;
                knots.copy_within(first..first + count, last);
                removed += 1;
            }
        }
        worker.deg = order - 1;
        let n_knots = worker.knots.len() - removed;
        worker.knots.truncate(n_knots);
        let n_ctrlp = n_knots - order;
        worker.ctrlp.truncate(n_ctrlp * dim);
        Ok(worker)
    }
}
