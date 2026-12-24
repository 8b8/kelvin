// Port of KiCad 10.0.8 thirdparty/potrace/src/trace.cpp (stages 1 to 3: straight subpaths, optimal polygon, vertex adjustment) and include/auxiliary.h.

use super::{DPoint, Params, PrivCurve, PrivPath, Sign, Sums, curve_fit};

const INFTY: i32 = 10_000_000;

pub(super) fn mod_n(a: i32, n: i32) -> i32 {
    if a >= n {
        a % n
    } else if a >= 0 {
        a
    } else {
        n - 1 - (-1 - a) % n
    }
}

fn floordiv(a: i32, n: i32) -> i32 {
    if a >= 0 { a / n } else { -1 - (-1 - a) / n }
}

pub(super) fn sign_f(x: f64) -> i32 {
    if x > 0.0 {
        1
    } else if x < 0.0 {
        -1
    } else {
        0
    }
}

fn sign_i(x: i64) -> i64 {
    x.signum()
}

pub(super) fn interval(lambda: f64, a: DPoint, b: DPoint) -> DPoint {
    DPoint { x: a.x + lambda * (b.x - a.x), y: a.y + lambda * (b.y - a.y) }
}

pub(super) fn dpara(p0: DPoint, p1: DPoint, p2: DPoint) -> f64 {
    let (x1, y1, x2, y2) = (p1.x - p0.x, p1.y - p0.y, p2.x - p0.x, p2.y - p0.y);
    x1 * y2 - x2 * y1
}

pub(super) fn ddenom(p0: DPoint, p2: DPoint) -> f64 {
    let ry = f64::from(sign_f(p2.x - p0.x));
    let rx = -f64::from(sign_f(p2.y - p0.y));
    ry * (p2.x - p0.x) - rx * (p2.y - p0.y)
}

pub(super) fn cyclic(a: i32, b: i32, c: i32) -> bool {
    if a <= c { a <= b && b < c } else { a <= b || b < c }
}

fn pointslope(pp: &PrivPath, i: i32, j: i32) -> (DPoint, DPoint) {
    let n = pp.pt.len() as i32;
    let (mut i, mut j) = (i, j);
    let mut r = 0;
    while j >= n {
        j -= n;
        r += 1;
    }
    while i >= n {
        i -= n;
        r -= 1;
    }
    while j < 0 {
        j += n;
        r -= 1;
    }
    while i < 0 {
        i += n;
        r += 1;
    }
    let sums = &pp.sums;
    let (ju, iu, nu) = ((j + 1) as usize, i as usize, n as usize);
    let rf = f64::from(r);
    let x = sums[ju].x - sums[iu].x + rf * sums[nu].x;
    let y = sums[ju].y - sums[iu].y + rf * sums[nu].y;
    let x2 = sums[ju].x2 - sums[iu].x2 + rf * sums[nu].x2;
    let xy = sums[ju].xy - sums[iu].xy + rf * sums[nu].xy;
    let y2 = sums[ju].y2 - sums[iu].y2 + rf * sums[nu].y2;
    let k = f64::from(j + 1 - i + r * n);
    let ctr = DPoint { x: x / k, y: y / k };
    let mut a = (x2 - x * x / k) / k;
    let b = (xy - x * y / k) / k;
    let mut c = (y2 - y * y / k) / k;
    let lambda2 = (a + c + ((a - c) * (a - c) + 4.0 * b * b).sqrt()) / 2.0;
    a -= lambda2;
    c -= lambda2;
    let mut dir = DPoint::default();
    let l;
    if a.abs() >= c.abs() {
        l = (a * a + b * b).sqrt();
        if l != 0.0 {
            dir.x = -b / l;
            dir.y = a / l;
        }
    } else {
        l = (c * c + b * b).sqrt();
        if l != 0.0 {
            dir.x = -c / l;
            dir.y = b / l;
        }
    }
    if l == 0.0 {
        dir = DPoint::default();
    }
    (ctr, dir)
}

type QuadForm = [[f64; 3]; 3];

fn quadform(q: &QuadForm, w: DPoint) -> f64 {
    let v = [w.x, w.y, 1.0];
    let mut sum = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            sum += v[i] * q[i][j] * v[j];
        }
    }
    sum
}

fn xprod(p1: (i64, i64), p2: (i64, i64)) -> i64 {
    p1.0 * p2.1 - p1.1 * p2.0
}

fn calc_sums(pp: &mut PrivPath) {
    let n = pp.pt.len();
    pp.x0 = pp.pt[0].0;
    pp.y0 = pp.pt[0].1;
    pp.sums = vec![Sums::default(); n + 1];
    for i in 0..n {
        let x = f64::from(pp.pt[i].0 - pp.x0);
        let y = f64::from(pp.pt[i].1 - pp.y0);
        let prev = pp.sums[i];
        pp.sums[i + 1] = Sums { x: prev.x + x, y: prev.y + y, x2: prev.x2 + x * x, xy: prev.xy + x * y, y2: prev.y2 + y * y };
    }
}

fn calc_lon(pp: &mut PrivPath) {
    let n = pp.pt.len() as i32;
    let pt: Vec<(i64, i64)> = pp.pt.iter().map(|&(x, y)| (i64::from(x), i64::from(y))).collect();
    let nu = n as usize;
    let mut pivk = vec![0i32; nu];
    let mut nc = vec![0i32; nu];
    let mut k: i32 = 0;
    for i in (0..n).rev() {
        if pt[i as usize].0 != pt[k as usize].0 && pt[i as usize].1 != pt[k as usize].1 {
            k = i + 1;
        }
        nc[i as usize] = k;
    }
    pp.lon = vec![0i32; nu];
    for i in (0..n).rev() {
        let mut ct = [0i32; 4];
        let next = mod_n(i + 1, n) as usize;
        let dir = (3 + 3 * (pt[next].0 - pt[i as usize].0) + (pt[next].1 - pt[i as usize].1)) / 2;
        ct[dir as usize] += 1;
        let mut constraint = [(0i64, 0i64); 2];
        let mut k = nc[i as usize];
        let mut k1 = i;
        let mut found = false;
        loop {
            let dir = (3 + 3 * sign_i(pt[k as usize].0 - pt[k1 as usize].0) + sign_i(pt[k as usize].1 - pt[k1 as usize].1)) / 2;
            ct[dir as usize] += 1;
            if ct[0] != 0 && ct[1] != 0 && ct[2] != 0 && ct[3] != 0 {
                pivk[i as usize] = k1;
                found = true;
                break;
            }
            let cur = (pt[k as usize].0 - pt[i as usize].0, pt[k as usize].1 - pt[i as usize].1);
            if xprod(constraint[0], cur) < 0 || xprod(constraint[1], cur) > 0 {
                break;
            }
            if cur.0.abs() <= 1 && cur.1.abs() <= 1 {
            } else {
                let off = (cur.0 + if cur.1 >= 0 && (cur.1 > 0 || cur.0 < 0) { 1 } else { -1 }, cur.1 + if cur.0 <= 0 && (cur.0 < 0 || cur.1 < 0) { 1 } else { -1 });
                if xprod(constraint[0], off) >= 0 {
                    constraint[0] = off;
                }
                let off = (cur.0 + if cur.1 <= 0 && (cur.1 < 0 || cur.0 < 0) { 1 } else { -1 }, cur.1 + if cur.0 >= 0 && (cur.0 > 0 || cur.1 < 0) { 1 } else { -1 });
                if xprod(constraint[1], off) <= 0 {
                    constraint[1] = off;
                }
            }
            k1 = k;
            k = nc[k1 as usize];
            if !cyclic(k, i, k1) {
                break;
            }
        }
        if found {
            continue;
        }
        let dk = (sign_i(pt[k as usize].0 - pt[k1 as usize].0), sign_i(pt[k as usize].1 - pt[k1 as usize].1));
        let cur = (pt[k1 as usize].0 - pt[i as usize].0, pt[k1 as usize].1 - pt[i as usize].1);
        let a = xprod(constraint[0], cur) as i32;
        let b = xprod(constraint[0], dk) as i32;
        let c = xprod(constraint[1], cur) as i32;
        let d = xprod(constraint[1], dk) as i32;
        let mut j = INFTY;
        if b < 0 {
            j = floordiv(a, -b);
        }
        if d > 0 {
            j = j.min(floordiv(-c, d));
        }
        pivk[i as usize] = mod_n(k1 + j, n);
    }
    let mut j = pivk[nu - 1];
    pp.lon[nu - 1] = j;
    for i in (0..nu - 1).rev() {
        if cyclic(i as i32 + 1, pivk[i], j) {
            j = pivk[i];
        }
        pp.lon[i] = j;
    }
    let mut i = n - 1;
    while cyclic(mod_n(i + 1, n), j, pp.lon[i as usize]) {
        pp.lon[i as usize] = j;
        i -= 1;
    }
}

fn penalty3(pp: &PrivPath, i: i32, j: i32) -> f64 {
    let n = pp.pt.len() as i32;
    let pt = &pp.pt;
    let sums = &pp.sums;
    let mut j = j;
    let mut r = 0;
    if j >= n {
        j -= n;
        r = 1;
    }
    let (ju, iu, nu) = ((j + 1) as usize, i as usize, n as usize);
    let (x, y, x2, xy, y2, k);
    if r == 0 {
        x = sums[ju].x - sums[iu].x;
        y = sums[ju].y - sums[iu].y;
        x2 = sums[ju].x2 - sums[iu].x2;
        xy = sums[ju].xy - sums[iu].xy;
        y2 = sums[ju].y2 - sums[iu].y2;
        k = f64::from(j + 1 - i);
    } else {
        x = sums[ju].x - sums[iu].x + sums[nu].x;
        y = sums[ju].y - sums[iu].y + sums[nu].y;
        x2 = sums[ju].x2 - sums[iu].x2 + sums[nu].x2;
        xy = sums[ju].xy - sums[iu].xy + sums[nu].xy;
        y2 = sums[ju].y2 - sums[iu].y2 + sums[nu].y2;
        k = f64::from(j + 1 - i + n);
    }
    let ju = j as usize;
    let px = f64::from(pt[iu].0 + pt[ju].0) / 2.0 - f64::from(pt[0].0);
    let py = f64::from(pt[iu].1 + pt[ju].1) / 2.0 - f64::from(pt[0].1);
    let ey = f64::from(pt[ju].0 - pt[iu].0);
    let ex = -f64::from(pt[ju].1 - pt[iu].1);
    let a = (x2 - 2.0 * x * px) / k + px * px;
    let b = (xy - x * py - y * px) / k + px * py;
    let c = (y2 - 2.0 * y * py) / k + py * py;
    let s = ex * ex * a + 2.0 * ex * ey * b + ey * ey * c;
    s.sqrt()
}

fn bestpolygon(pp: &mut PrivPath) {
    let n = pp.pt.len() as i32;
    let nu = n as usize;
    let mut pen = vec![0.0f64; nu + 1];
    let mut prev = vec![0i32; nu + 1];
    let mut clip0 = vec![0i32; nu];
    let mut clip1 = vec![0i32; nu + 1];
    let mut seg0 = vec![0i32; nu + 1];
    let mut seg1 = vec![0i32; nu + 1];
    for i in 0..n {
        let mut c = mod_n(pp.lon[mod_n(i - 1, n) as usize] - 1, n);
        if c == i {
            c = mod_n(i + 1, n);
        }
        clip0[i as usize] = if c < i { n } else { c };
    }
    let mut j = 1;
    for i in 0..n {
        while j <= clip0[i as usize] {
            clip1[j as usize] = i;
            j += 1;
        }
    }
    let mut i = 0;
    let mut j = 0;
    while i < n {
        seg0[j as usize] = i;
        i = clip0[i as usize];
        j += 1;
    }
    seg0[j as usize] = n;
    let m = j;
    let mut i = n;
    let mut j = m;
    while j > 0 {
        seg1[j as usize] = i;
        i = clip1[i as usize];
        j -= 1;
    }
    seg1[0] = 0;
    pen[0] = 0.0;
    for j in 1..=m {
        for i in seg1[j as usize]..=seg0[j as usize] {
            let mut best = -1.0;
            let mut k = seg0[(j - 1) as usize];
            while k >= clip1[i as usize] {
                let thispen = penalty3(pp, k, i) + pen[k as usize];
                if best < 0.0 || thispen < best {
                    prev[i as usize] = k;
                    best = thispen;
                }
                k -= 1;
            }
            pen[i as usize] = best;
        }
    }
    pp.po = vec![0; m as usize];
    let mut i = n;
    let mut j = m - 1;
    while i > 0 {
        i = prev[i as usize];
        pp.po[j as usize] = i;
        j -= 1;
    }
}

fn adjust_vertices(pp: &mut PrivPath) {
    let m = pp.po.len() as i32;
    let n = pp.pt.len() as i32;
    let (x0, y0) = (pp.x0, pp.y0);
    let mut ctr = vec![DPoint::default(); m as usize];
    let mut dir = vec![DPoint::default(); m as usize];
    let mut q = vec![[[0.0f64; 3]; 3]; m as usize];
    pp.curve = PrivCurve::new(m as usize);
    for i in 0..m {
        let mut j = pp.po[mod_n(i + 1, m) as usize];
        j = mod_n(j - pp.po[i as usize], n) + pp.po[i as usize];
        let (c, d) = pointslope(pp, pp.po[i as usize], j);
        ctr[i as usize] = c;
        dir[i as usize] = d;
    }
    for i in 0..m as usize {
        let d = dir[i].x * dir[i].x + dir[i].y * dir[i].y;
        if d == 0.0 {
            q[i] = [[0.0; 3]; 3];
        } else {
            let mut v = [0.0f64; 3];
            v[0] = dir[i].y;
            v[1] = -dir[i].x;
            v[2] = -v[1] * ctr[i].y - v[0] * ctr[i].x;
            for l in 0..3 {
                for k in 0..3 {
                    q[i][l][k] = v[l] * v[k] / d;
                }
            }
        }
    }
    for i in 0..m {
        let s = DPoint { x: f64::from(pp.pt[pp.po[i as usize] as usize].0 - x0), y: f64::from(pp.pt[pp.po[i as usize] as usize].1 - y0) };
        let j = mod_n(i - 1, m) as usize;
        let mut qq: QuadForm = [[0.0; 3]; 3];
        for l in 0..3 {
            for k in 0..3 {
                qq[l][k] = q[j][l][k] + q[i as usize][l][k];
            }
        }
        let mut w = DPoint::default();
        loop {
            let det = qq[0][0] * qq[1][1] - qq[0][1] * qq[1][0];
            if det != 0.0 {
                w.x = (-qq[0][2] * qq[1][1] + qq[1][2] * qq[0][1]) / det;
                w.y = (qq[0][2] * qq[1][0] - qq[1][2] * qq[0][0]) / det;
                break;
            }
            let mut v = [0.0f64; 3];
            if qq[0][0] > qq[1][1] {
                v[0] = -qq[0][1];
                v[1] = qq[0][0];
            } else if qq[1][1] != 0.0 {
                v[0] = -qq[1][1];
                v[1] = qq[1][0];
            } else {
                v[0] = 1.0;
                v[1] = 0.0;
            }
            let d = v[0] * v[0] + v[1] * v[1];
            v[2] = -v[1] * s.y - v[0] * s.x;
            for l in 0..3 {
                for k in 0..3 {
                    qq[l][k] += v[l] * v[k] / d;
                }
            }
        }
        let dx = (w.x - s.x).abs();
        let dy = (w.y - s.y).abs();
        if dx <= 0.5 && dy <= 0.5 {
            pp.curve.vertex[i as usize] = DPoint { x: w.x + f64::from(x0), y: w.y + f64::from(y0) };
            continue;
        }
        let mut min = quadform(&qq, s);
        let mut xmin = s.x;
        let mut ymin = s.y;
        if qq[0][0] != 0.0 {
            for z in 0..2 {
                w.y = s.y - 0.5 + f64::from(z);
                w.x = -(qq[0][1] * w.y + qq[0][2]) / qq[0][0];
                let dx = (w.x - s.x).abs();
                let cand = quadform(&qq, w);
                if dx <= 0.5 && cand < min {
                    min = cand;
                    xmin = w.x;
                    ymin = w.y;
                }
            }
        }
        if qq[1][1] != 0.0 {
            for z in 0..2 {
                w.x = s.x - 0.5 + f64::from(z);
                w.y = -(qq[1][0] * w.x + qq[1][2]) / qq[1][1];
                let dy = (w.y - s.y).abs();
                let cand = quadform(&qq, w);
                if dy <= 0.5 && cand < min {
                    min = cand;
                    xmin = w.x;
                    ymin = w.y;
                }
            }
        }
        for l in 0..2 {
            for k in 0..2 {
                w.x = s.x - 0.5 + f64::from(l);
                w.y = s.y - 0.5 + f64::from(k);
                let cand = quadform(&qq, w);
                if cand < min {
                    min = cand;
                    xmin = w.x;
                    ymin = w.y;
                }
            }
        }
        pp.curve.vertex[i as usize] = DPoint { x: xmin + f64::from(x0), y: ymin + f64::from(y0) };
    }
}

pub(super) fn process_path(p: &mut PrivPath, params: &Params) {
    calc_sums(p);
    calc_lon(p);
    bestpolygon(p);
    adjust_vertices(p);
    if p.sign == Sign::Minus {
        curve_fit::reverse(&mut p.curve);
    }
    curve_fit::smooth(&mut p.curve, params.alphamax);
    if params.opticurve {
        curve_fit::opticurve(p, params.opttolerance);
    }
}
