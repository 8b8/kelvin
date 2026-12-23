// Port of KiCad 10.0.8 libs/kimath/include/math/box2.h.

use super::eda_angle::{ANGLE_0, ANGLE_90, ANGLE_180, ANGLE_270, ANGLE_360, EdaAngle};
use super::trigo::{rotate_point, rotate_point_around, segment_intersects_segment};
use super::util::ki_checked_cast;
use super::vector2d::{V2, V2D, V2L};

#[derive(Debug, Clone, Copy, Default)]
pub struct Box2I {
    pos: V2,
    size: V2L,
    init: bool,
}

impl PartialEq for Box2I {
    fn eq(&self, other: &Box2I) -> bool {
        let mut t1 = *self;
        let mut t2 = *other;
        t1.normalize();
        t2.normalize();
        t1.pos == t2.pos && t1.size == t2.size
    }
}

impl Box2I {
    pub fn new(pos: V2, size: V2L) -> Box2I {
        let mut b = Box2I { pos, size, init: true };
        b.normalize();
        b
    }

    pub fn from_size(pos: V2, size: V2) -> Box2I {
        Box2I::new(pos, size.to_v2l())
    }

    pub fn by_corners(corner1: V2, corner2: V2) -> Box2I {
        Box2I::new(corner1, (corner2 - corner1).to_v2l())
    }

    pub fn by_center(center: V2, size: V2L) -> Box2I {
        let half = size / 2.0;
        Box2I::new((center.to_v2l() - half).to_v2(), size)
    }

    pub fn set_maximum(&mut self) {
        self.pos = V2::new(-i32::MAX, -i32::MAX);
        let m = i32::MAX as i64 + i32::MAX as i64;
        self.size = V2L::new(m, m);
        self.init = true;
    }

    pub fn centre(&self) -> V2 {
        V2::new(
            ki_checked_cast(self.pos.x as i64 + self.size.x / 2),
            ki_checked_cast(self.pos.y as i64 + self.size.y / 2),
        )
    }

    pub fn compute(&mut self, points: &[V2]) {
        let Some(&first) = points.first() else {
            return;
        };
        let mut vmin = first;
        let mut vmax = first;
        for p in points {
            vmin.x = vmin.x.min(p.x);
            vmin.y = vmin.y.min(p.y);
            vmax.x = vmax.x.max(p.x);
            vmax.y = vmax.y.max(p.y);
        }
        self.set_origin(vmin);
        self.set_size((vmax - vmin).to_v2l());
    }

    pub fn move_by(&mut self, v: V2) {
        self.pos += v;
    }

    pub fn normalize(&mut self) -> &mut Box2I {
        if self.size.y < 0 {
            self.size.y = -self.size.y;
            self.pos.y = ki_checked_cast(self.pos.y as i64 - self.size.y);
        }
        if self.size.x < 0 {
            self.size.x = -self.size.x;
            self.pos.x = ki_checked_cast(self.pos.x as i64 - self.size.x);
        }
        self
    }

    pub fn contains(&self, p: V2) -> bool {
        let mut rel_pos = p - self.pos;
        let mut size = self.size.to_v2();
        if size.x < 0 {
            size.x = -size.x;
            rel_pos.x = rel_pos.x.wrapping_add(size.x);
        }
        if size.y < 0 {
            size.y = -size.y;
            rel_pos.y = rel_pos.y.wrapping_add(size.y);
        }
        rel_pos.x >= 0 && rel_pos.y >= 0 && rel_pos.y <= size.y && rel_pos.x <= size.x
    }

    pub fn contains_box(&self, rect: &Box2I) -> bool {
        self.contains(rect.origin()) && self.contains(rect.end())
    }

    pub fn size(&self) -> V2L {
        self.size
    }

    pub fn x(&self) -> i32 {
        self.pos.x
    }

    pub fn y(&self) -> i32 {
        self.pos.y
    }

    pub fn origin(&self) -> V2 {
        self.pos
    }

    pub fn position(&self) -> V2 {
        self.pos
    }

    pub fn end(&self) -> V2 {
        V2::new(self.right(), self.bottom())
    }

    pub fn width(&self) -> i64 {
        self.size.x
    }

    pub fn height(&self) -> i64 {
        self.size.y
    }

    pub fn right(&self) -> i32 {
        ki_checked_cast(self.pos.x as i64 + self.size.x)
    }

    pub fn bottom(&self) -> i32 {
        ki_checked_cast(self.pos.y as i64 + self.size.y)
    }

    pub fn left(&self) -> i32 {
        self.pos.x
    }

    pub fn top(&self) -> i32 {
        self.pos.y
    }

    pub fn center(&self) -> V2 {
        self.centre()
    }

    pub fn size_max(&self) -> i32 {
        (if self.size.x > self.size.y { self.size.x } else { self.size.y }) as i32
    }

    pub fn set_origin(&mut self, pos: V2) {
        self.pos = pos;
        self.init = true;
    }

    pub fn set_size(&mut self, size: V2L) {
        self.size = size;
        self.init = true;
    }

    pub fn offset(&mut self, offset: V2) {
        self.pos += offset;
    }

    pub fn with_offset(&self, v: V2) -> Box2I {
        let mut r = *self;
        r.move_by(v);
        r
    }

    pub fn set_x(&mut self, val: i32) {
        self.set_origin(V2::new(val, self.pos.y));
    }

    pub fn set_y(&mut self, val: i32) {
        self.set_origin(V2::new(self.pos.x, val));
    }

    pub fn set_width(&mut self, val: i64) {
        self.set_size(V2L::new(val, self.size.y));
    }

    pub fn set_height(&mut self, val: i64) {
        self.set_size(V2L::new(self.size.x, val));
    }

    pub fn set_end(&mut self, pos: V2) {
        self.set_size(pos.to_v2l() - self.pos.to_v2l());
    }

    pub fn intersects(&self, rect: &Box2I) -> bool {
        let mut me = *self;
        let mut rect = *rect;
        me.normalize();
        rect.normalize();
        let left = me.pos.x.max(rect.pos.x) as i64;
        let right = (me.pos.x as i64 + me.size.x).min(rect.pos.x as i64 + rect.size.x);
        let top = me.pos.y.max(rect.pos.y) as i64;
        let bottom = (me.pos.y as i64 + me.size.y).min(rect.pos.y as i64 + rect.size.y);
        left <= right && top <= bottom
    }

    pub fn intersect(&self, rect: &Box2I) -> Box2I {
        let mut me = *self;
        let mut rect = *rect;
        me.normalize();
        rect.normalize();
        let top_left = V2::new(me.pos.x.max(rect.pos.x), me.pos.y.max(rect.pos.y));
        let bottom_right = V2::new(
            (me.pos.x as i64 + me.size.x).min(rect.pos.x as i64 + rect.size.x) as i32,
            (me.pos.y as i64 + me.size.y).min(rect.pos.y as i64 + rect.size.y) as i32,
        );
        if top_left.x < bottom_right.x && top_left.y < bottom_right.y {
            Box2I::new(top_left, bottom_right.to_v2l() - top_left.to_v2l())
        } else {
            Box2I::new(V2::ZERO, V2L::new(0, 0))
        }
    }

    pub fn intersects_segment(&self, point1: V2, point2: V2) -> bool {
        if self.contains(point1) || self.contains(point2) {
            return true;
        }
        let point2_ = V2::new(self.end().x, self.origin().y);
        let point4 = V2::new(self.origin().x, self.end().y);
        segment_intersects_segment(point1, point2, self.origin(), point2_, None)
            || segment_intersects_segment(point1, point2, point2_, self.end(), None)
            || segment_intersects_segment(point1, point2, self.end(), point4, None)
    }

    pub fn intersects_rotated(&self, rect: &Box2I, rotation: EdaAngle) -> bool {
        if !self.init {
            return false;
        }
        let rotation = rotation.normalized();
        let rot_epsilon = EdaAngle::degrees(0.000000001);
        for ii in [ANGLE_0, ANGLE_180, ANGLE_360] {
            if (rotation - ii).abs() < rot_epsilon {
                return self.intersects(rect);
            }
        }
        for jj in [ANGLE_0, ANGLE_90, ANGLE_270] {
            if (rotation - jj).abs() < rot_epsilon {
                let mut rot_rect = Box2I::default();
                rot_rect.set_origin(rect.centre());
                rot_rect.inflate(rect.height() as i32, rect.width() as i32);
                return self.intersects(&rot_rect);
            }
        }
        let mut corners = [
            V2::new(self.left(), self.top()),
            V2::new(self.right(), self.top()),
            V2::new(self.right(), self.bottom()),
            V2::new(self.left(), self.bottom()),
        ];
        let r_centre = rect.centre();
        for c in corners {
            let mut delta = c - r_centre;
            rotate_point(&mut delta, -rotation);
            delta += r_centre;
            if rect.contains(delta) {
                return true;
            }
        }
        let w = ki_checked_cast(rect.width() / 2);
        let h = ki_checked_cast(rect.height() / 2);
        corners = [V2::new(-w, -h), V2::new(w, -h), V2::new(w, h), V2::new(-w, h)];
        for c in corners.iter_mut() {
            rotate_point(c, rotation);
            *c += r_centre;
            if self.contains(*c) {
                return true;
            }
        }
        self.intersects_segment(corners[0], corners[1])
            || self.intersects_segment(corners[1], corners[2])
            || self.intersects_segment(corners[2], corners[3])
            || self.intersects_segment(corners[3], corners[0])
    }

    pub fn intersects_circle(&self, center: V2, radius: i32) -> bool {
        if !self.init {
            return false;
        }
        let closest = self.nearest_point(center);
        let dx = center.x as f64 - closest.x as f64;
        let dy = center.y as f64 - closest.y as f64;
        let r = radius as f64;
        (dx * dx + dy * dy) <= (r * r)
    }

    pub fn intersects_circle_edge(&self, center: V2, radius: i32, width: i32) -> bool {
        if !self.init {
            return false;
        }
        if !self.intersects_circle(center, radius + width / 2) {
            return false;
        }
        let farpt = self.farthest_point_to(center);
        let fx = farpt.x as f64 - center.x as f64;
        let fy = farpt.y as f64 - center.y as f64;
        let r = radius as f64 - width as f64 / 2.0;
        (fx * fx + fy * fy) > (r * r)
    }

    pub fn format(&self) -> String {
        format!("( box corner {} w {} h {} )", self.pos.format(), self.size.x, self.size.y)
    }

    pub fn inflate(&mut self, dx: i32, dy: i32) -> &mut Box2I {
        if self.size.x >= 0 {
            if self.size.x < dx.wrapping_mul(-2) as i64 {
                self.pos.x = ki_checked_cast(self.pos.x as i64 + self.size.x / 2);
                self.size.x = 0;
            } else {
                self.pos.x = self.pos.x.wrapping_sub(dx);
                self.size.x += dx.wrapping_mul(2) as i64;
            }
        } else if self.size.x > dx.wrapping_mul(2) as i64 {
            self.pos.x = ki_checked_cast(self.pos.x as i64 - self.size.x / 2);
            self.size.x = 0;
        } else {
            self.pos.x = self.pos.x.wrapping_add(dx);
            self.size.x -= dx.wrapping_mul(2) as i64;
        }
        if self.size.y >= 0 {
            if self.size.y < dy.wrapping_mul(-2) as i64 {
                self.pos.y = ki_checked_cast(self.pos.y as i64 + self.size.y / 2);
                self.size.y = 0;
            } else {
                self.pos.y = self.pos.y.wrapping_sub(dy);
                self.size.y += dy.wrapping_mul(2) as i64;
            }
        } else if self.size.y > dy.wrapping_mul(2) as i64 {
            self.pos.y = ki_checked_cast(self.pos.y as i64 - self.size.y / 2);
            self.size.y = 0;
        } else {
            self.pos.y = self.pos.y.wrapping_add(dy);
            self.size.y -= dy.wrapping_mul(2) as i64;
        }
        self
    }

    pub fn inflate_by(&mut self, delta: i32) -> &mut Box2I {
        self.inflate(delta, delta)
    }

    pub fn inflated(&self, dx: i32, dy: i32) -> Box2I {
        let mut r = *self;
        r.inflate(dx, dy);
        r
    }

    pub fn inflated_by(&self, delta: i32) -> Box2I {
        self.inflated(delta, delta)
    }

    pub fn merge(&mut self, rect: &Box2I) -> &mut Box2I {
        if !self.init {
            if rect.init {
                self.pos = rect.pos;
                self.size = rect.size;
                self.init = true;
            }
            return self;
        }
        self.normalize();
        let mut rect = *rect;
        rect.normalize();
        let mut end = self.end();
        let rect_end = rect.end();
        self.pos.x = self.pos.x.min(rect.pos.x);
        self.pos.y = self.pos.y.min(rect.pos.y);
        end.x = end.x.max(rect_end.x);
        end.y = end.y.max(rect_end.y);
        self.set_end(end);
        self
    }

    pub fn merge_point(&mut self, p: V2) -> &mut Box2I {
        if !self.init {
            self.pos = p;
            self.size = V2L::new(0, 0);
            self.init = true;
            return self;
        }
        self.normalize();
        let mut end = self.end();
        self.pos.x = self.pos.x.min(p.x);
        self.pos.y = self.pos.y.min(p.y);
        end.x = end.x.max(p.x);
        end.y = end.y.max(p.y);
        self.set_end(end);
        self
    }

    pub fn bounding_box_rotated(&self, rot_center: V2, angle: EdaAngle) -> Box2I {
        let mut corners = [V2::ZERO; 4];
        corners[0] = self.origin();
        corners[2] = self.end();
        corners[1] = V2::new(corners[0].x, corners[2].y);
        corners[3] = V2::new(corners[2].x, corners[0].y);
        for c in corners.iter_mut() {
            rotate_point_around(c, rot_center, angle);
        }
        let mut start = corners[0];
        let mut end = corners[0];
        for c in &corners[1..] {
            start.x = start.x.min(c.x);
            start.y = start.y.min(c.y);
            end.x = end.x.max(c.x);
            end.y = end.y.max(c.y);
        }
        let mut bbox = Box2I::default();
        bbox.set_origin(start);
        bbox.set_end(end);
        bbox
    }

    pub fn area(&self) -> i64 {
        self.width().wrapping_mul(self.height())
    }

    pub fn diagonal(&self) -> i64 {
        self.size.euclidean_norm()
    }

    pub fn squared_diagonal(&self) -> i64 {
        self.size.squared_euclidean_norm()
    }

    pub fn squared_distance(&self, p: V2) -> i64 {
        let x2 = self.pos.x as i64 + self.size.x;
        let y2 = self.pos.y as i64 + self.size.y;
        let xdiff = if p.x < self.pos.x {
            self.pos.x.wrapping_sub(p.x) as i64
        } else {
            self.pos.x as i64 - x2
        }
        .max(0);
        let ydiff = if p.y < self.pos.y {
            self.pos.y.wrapping_sub(p.y) as i64
        } else {
            self.pos.y as i64 - y2
        }
        .max(0);
        xdiff * xdiff + ydiff * ydiff
    }

    pub fn distance(&self, p: V2) -> i64 {
        (self.squared_distance(p) as f64).sqrt() as i64
    }

    pub fn squared_distance_box(&self, b: &Box2I) -> i64 {
        let mut s = 0;
        let (bx, by) = (b.pos.x as i64, b.pos.y as i64);
        let (mx, my) = (self.pos.x as i64, self.pos.y as i64);
        if bx + b.size.x < mx {
            let d = bx + b.size.x - mx;
            s += d * d;
        } else if bx > mx + self.size.x {
            let d = bx - self.size.x - mx;
            s += d * d;
        }
        if by + b.size.y < my {
            let d = by + b.size.y - my;
            s += d * d;
        } else if by > my + self.size.y {
            let d = by - self.size.y - my;
            s += d * d;
        }
        s
    }

    pub fn distance_box(&self, b: &Box2I) -> i64 {
        (self.squared_distance_box(b) as f64).sqrt() as i64
    }

    pub fn nearest_point(&self, p: V2) -> V2 {
        let mut me = *self;
        me.normalize();
        V2::new(p.x.clamp(me.left(), me.right()), p.y.clamp(me.top(), me.bottom()))
    }

    pub fn farthest_point_to(&self, p: V2) -> V2 {
        let mut me = *self;
        me.normalize();
        let center = me.center();
        let fx = if p.x < center.x { me.right() } else { me.left() };
        let fy = if p.y < center.y { me.bottom() } else { me.top() };
        V2::new(fx, fy)
    }

    pub fn is_valid(&self) -> bool {
        self.init
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Box2D {
    pos: V2D,
    size: V2D,
    init: bool,
}

impl Box2D {
    pub fn new(pos: V2D, size: V2D) -> Box2D {
        let mut b = Box2D { pos, size, init: true };
        b.normalize();
        b
    }

    pub fn normalize(&mut self) -> &mut Box2D {
        if self.size.y < 0.0 {
            self.size.y = -self.size.y;
            self.pos.y -= self.size.y;
        }
        if self.size.x < 0.0 {
            self.size.x = -self.size.x;
            self.pos.x -= self.size.x;
        }
        self
    }

    pub fn position(&self) -> V2D {
        self.pos
    }

    pub fn size(&self) -> V2D {
        self.size
    }

    pub fn left(&self) -> f64 {
        self.pos.x
    }

    pub fn top(&self) -> f64 {
        self.pos.y
    }

    pub fn right(&self) -> f64 {
        self.pos.x + self.size.x
    }

    pub fn bottom(&self) -> f64 {
        self.pos.y + self.size.y
    }

    pub fn centre(&self) -> V2D {
        V2D::new(self.pos.x + self.size.x / 2.0, self.pos.y + self.size.y / 2.0)
    }

    pub fn is_valid(&self) -> bool {
        self.init
    }

    pub fn end(&self) -> V2D {
        V2D::new(self.pos.x + self.size.x, self.pos.y + self.size.y)
    }

    pub fn set_origin(&mut self, pos: V2D) {
        self.pos = pos;
        self.init = true;
    }

    pub fn set_size(&mut self, size: V2D) {
        self.size = size;
        self.init = true;
    }

    pub fn set_end(&mut self, pos: V2D) {
        self.set_size(V2D::new(pos.x - self.pos.x, pos.y - self.pos.y));
    }

    pub fn merge(&mut self, rect: &Box2D) -> &mut Box2D {
        if !self.init {
            if rect.init {
                self.pos = rect.pos;
                self.size = rect.size;
                self.init = true;
            }
            return self;
        }
        self.normalize();
        let mut rect = *rect;
        rect.normalize();
        let mut end = self.end();
        let rect_end = rect.end();
        self.pos.x = self.pos.x.min(rect.pos.x);
        self.pos.y = self.pos.y.min(rect.pos.y);
        end.x = end.x.max(rect_end.x);
        end.y = end.y.max(rect_end.y);
        self.set_end(end);
        self
    }

    pub fn merge_point(&mut self, p: V2D) -> &mut Box2D {
        if !self.init {
            self.pos = p;
            self.size = V2D::new(0.0, 0.0);
            self.init = true;
            return self;
        }
        self.normalize();
        let mut end = self.end();
        self.pos.x = self.pos.x.min(p.x);
        self.pos.y = self.pos.y.min(p.y);
        end.x = end.x.max(p.x);
        end.y = end.y.max(p.y);
        self.set_end(end);
        self
    }

    pub fn inflate(&mut self, delta: f64) -> &mut Box2D {
        let (dx, dy) = (delta, delta);
        if self.size.x >= 0.0 {
            if self.size.x < -2.0 * dx {
                self.pos.x += self.size.x / 2.0;
                self.size.x = 0.0;
            } else {
                self.pos.x -= dx;
                self.size.x += 2.0 * dx;
            }
        } else if self.size.x > 2.0 * dx {
            self.pos.x -= self.size.x / 2.0;
            self.size.x = 0.0;
        } else {
            self.pos.x += dx;
            self.size.x -= 2.0 * dx;
        }
        if self.size.y >= 0.0 {
            if self.size.y < -2.0 * dy {
                self.pos.y += self.size.y / 2.0;
                self.size.y = 0.0;
            } else {
                self.pos.y -= dy;
                self.size.y += 2.0 * dy;
            }
        } else if self.size.y > 2.0 * dy {
            self.pos.y -= self.size.y / 2.0;
            self.size.y = 0.0;
        } else {
            self.pos.y += dy;
            self.size.y -= 2.0 * dy;
        }
        self
    }

    pub fn nearest_point(&self, p: V2D) -> V2D {
        let mut me = *self;
        me.normalize();
        V2D::new(p.x.clamp(me.left(), me.right()), p.y.clamp(me.top(), me.bottom()))
    }

    pub fn farthest_point_to(&self, p: V2D) -> V2D {
        let mut me = *self;
        me.normalize();
        let center = me.centre();
        let fx = if p.x < center.x { me.right() } else { me.left() };
        let fy = if p.y < center.y { me.bottom() } else { me.top() };
        V2D::new(fx, fy)
    }

    pub fn intersects_circle(&self, center: V2D, radius: i32) -> bool {
        if !self.init {
            return false;
        }
        let closest = self.nearest_point(center);
        let dx = center.x - closest.x;
        let dy = center.y - closest.y;
        let r = radius as f64;
        (dx * dx + dy * dy) <= (r * r)
    }

    pub fn intersects_circle_edge(&self, center: V2D, radius: i32, width: i32) -> bool {
        if !self.init {
            return false;
        }
        if !self.intersects_circle(center, radius + width / 2) {
            return false;
        }
        let farpt = self.farthest_point_to(center);
        let fx = farpt.x - center.x;
        let fy = farpt.y - center.y;
        let r = radius as f64 - width as f64 / 2.0;
        (fx * fx + fy * fy) > (r * r)
    }
}

pub fn box2i_safe_pos_size(pos: V2, size: V2L) -> Box2I {
    let high = i32::MAX as i64;
    let low = -i32::MAX as i64;
    let right = (pos.x as i64 + size.x).clamp(low, high);
    let bottom = (pos.y as i64 + size.y).clamp(low, high);
    Box2I::new(pos, V2L::new(right - pos.x as i64, bottom - pos.y as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_closest_point_to() {
        let b = Box2D::new(V2D::new(1.0, 2.0), V2D::new(3.0, 4.0));
        let cases = [
            ((0, 0), (1, 2)),
            ((2, 0), (2, 2)),
            ((6, 0), (4, 2)),
            ((6, 5), (4, 5)),
            ((6, 7), (4, 6)),
            ((3, 7), (3, 6)),
            ((0, 7), (1, 6)),
            ((0, 3), (1, 3)),
            ((2, 4), (2, 4)),
        ];
        for ((px, py), (ex, ey)) in cases {
            let r = b.nearest_point(V2D::new(px as f64, py as f64));
            assert_eq!(r, V2D::new(ex as f64, ey as f64));
        }
    }

    #[test]
    fn test_farthest_point_to() {
        let b = Box2D::new(V2D::new(1.0, 2.0), V2D::new(3.0, 4.0));
        let cases = [
            ((0, 0), (4, 6)),
            ((6, 0), (1, 6)),
            ((6, 7), (1, 2)),
            ((0, 7), (4, 2)),
            ((2, 3), (4, 6)),
            ((3, 3), (1, 6)),
            ((3, 5), (1, 2)),
            ((2, 5), (4, 2)),
        ];
        for ((px, py), (ex, ey)) in cases {
            let r = b.farthest_point_to(V2D::new(px as f64, py as f64));
            assert_eq!(r, V2D::new(ex as f64, ey as f64));
        }
    }

        #[test]
    fn box2_circle() {
        let cases: &[(&str, fn())] = &[
            ("test_intersects_circle", || {
        let b = Box2D::new(V2D::new(1.0, 2.0), V2D::new(6.0, 8.0));
        assert!(b.intersects_circle(V2D::new(4.0, 6.0), 5));
        assert!(b.intersects_circle(V2D::new(4.0, 6.0), 6));
        assert!(b.intersects_circle(V2D::new(4.0, 6.0), 2));
        assert!(!b.intersects_circle(V2D::new(14.0, 6.0), 5));
    }),
            ("test_intersects_circle_edge", || {
        let b = Box2D::new(V2D::new(1.0, 2.0), V2D::new(6.0, 8.0));
        assert!(b.intersects_circle_edge(V2D::new(4.0, 6.0), 5, 1));
        assert!(!b.intersects_circle_edge(V2D::new(4.0, 6.0), 6, 1));
        assert!(b.intersects_circle_edge(V2D::new(4.0, 6.0), 2, 1));
        assert!(!b.intersects_circle_edge(V2D::new(14.0, 6.0), 5, 1));
    }),
        ];
        for &(label, case) in cases {
            if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case)) {
                let message = payload.downcast_ref::<String>().map(String::as_str).or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or("panic");
                panic!("{label}: {message}");
            }
        }
    }

}
