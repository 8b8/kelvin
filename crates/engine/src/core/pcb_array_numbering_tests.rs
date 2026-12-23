use std::collections::HashSet;

use crate::geom::V2;

use super::pcb_array::{ArrayNumbering, ArrayOptions};
use super::pcb_array_numbering::{ArrayAxis, ArrayPadNumberProvider, NumberingType};

const MM: i32 = 1_000_000;

fn mm(value: f64) -> i32 {
    (value * f64::from(MM)).round() as i32
}

#[derive(Clone, Copy)]
struct GridGeometry {
    nx: i32,
    ny: i32,
    delta: (f64, f64),
    offset: (f64, f64),
    stagger: i32,
    stagger_by_row: bool,
    alternate_numbers: bool,
    horizontal_then_vertical: bool,
}

fn grid_options(geometry: GridGeometry) -> ArrayOptions {
    ArrayOptions::Grid {
        nx: geometry.nx,
        ny: geometry.ny,
        horizontal_then_vertical: geometry.horizontal_then_vertical,
        reverse_numbering_alternate: geometry.alternate_numbers,
        delta: V2::new(mm(geometry.delta.0), mm(geometry.delta.1)),
        offset: V2::new(mm(geometry.offset.0), mm(geometry.offset.1)),
        stagger: geometry.stagger,
        stagger_rows: geometry.stagger_by_row,
        centred: false,
        two_d_numbering: false,
        pri_axis: ArrayAxis::default(),
        sec_axis: ArrayAxis::default(),
        numbering: ArrayNumbering::default(),
    }
}

fn naming_grid(nx: i32, ny: i32, horizontal_then_vertical: bool, two_d: bool, axes: [(NumberingType, &str); 2]) -> ArrayOptions {
    let mut options = grid_options(GridGeometry {
        nx,
        ny,
        delta: (0.0, 0.0),
        offset: (0.0, 0.0),
        stagger: 0,
        stagger_by_row: true,
        alternate_numbers: false,
        horizontal_then_vertical,
    });
    let ArrayOptions::Grid { pri_axis, sec_axis, two_d_numbering, .. } = &mut options else { unreachable!() };
    *two_d_numbering = two_d;
    for (axis, (numbering_type, start)) in [pri_axis, sec_axis].into_iter().zip(axes) {
        axis.numbering_type = numbering_type;
        axis.set_offset_name(start);
    }
    options
}

fn circular_options(n_pts: i32, angle: f64, rotate_items: bool) -> ArrayOptions {
    ArrayOptions::Circular {
        n_pts,
        angle,
        angle_offset: 0.0,
        clockwise: false,
        centre: V2::new(0, 0),
        rotate_items,
        axis: ArrayAxis::default(),
        numbering: ArrayNumbering::default(),
    }
}

fn check_transforms(options: &ArrayOptions, position: V2, expected: &[((f64, f64), f64)]) {
    assert_eq!(options.array_size() as usize, expected.len());
    for (index, ((x, y), rotation)) in expected.iter().enumerate() {
        let (offset, angle) = options.transform(index as i32, position).unwrap();
        assert!(
            (offset.x - mm(*x)).abs() <= 1 && (offset.y - mm(*y)).abs() <= 1 && (angle.0 - rotation).abs() <= 0.001,
            "index {index}: got ({}, {}) at {} degrees, expected ({}, {}) at {rotation} degrees",
            offset.x,
            offset.y,
            angle.0,
            mm(*x),
            mm(*y)
        );
    }
}

fn plain(points: &[(f64, f64)]) -> Vec<((f64, f64), f64)> {
    points.iter().map(|&point| (point, 0.0)).collect()
}

const BASE: GridGeometry = GridGeometry {
    nx: 2,
    ny: 3,
    delta: (2.0, 2.0),
    offset: (0.0, 0.0),
    stagger: 1,
    stagger_by_row: true,
    alternate_numbers: false,
    horizontal_then_vertical: true,
};

#[test]
fn grid_geometry_cases_of_the_kicad_qa_suite() {
    let origin = V2::new(0, 0);
    let rect = [(0.0, 0.0), (2.0, 0.0), (0.0, 2.0), (2.0, 2.0), (0.0, 4.0), (2.0, 4.0)];
    check_transforms(&grid_options(BASE), origin, &plain(&rect));
    check_transforms(
        &grid_options(GridGeometry { delta: (2.0, 2.0), offset: (0.1, 0.2), ..BASE }),
        origin,
        &plain(&[(0.0, 0.0), (2.0, 0.2), (0.1, 2.0), (2.1, 2.2), (0.2, 4.0), (2.2, 4.2)]),
    );
    check_transforms(
        &grid_options(GridGeometry { delta: (3.0, 2.0), stagger: 3, ..BASE }),
        origin,
        &plain(&[(0.0, 0.0), (3.0, 0.0), (1.0, 2.0), (4.0, 2.0), (2.0, 4.0), (5.0, 4.0)]),
    );
    check_transforms(
        &grid_options(GridGeometry { delta: (3.0, 2.0), stagger: 2, stagger_by_row: false, ..BASE }),
        origin,
        &plain(&[(0.0, 0.0), (3.0, 1.0), (0.0, 2.0), (3.0, 3.0), (0.0, 4.0), (3.0, 5.0)]),
    );
    check_transforms(
        &grid_options(GridGeometry { alternate_numbers: true, ..BASE }),
        origin,
        &plain(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0), (0.0, 4.0), (2.0, 4.0)]),
    );
    check_transforms(
        &grid_options(GridGeometry { horizontal_then_vertical: false, ..BASE }),
        origin,
        &plain(&[(0.0, 0.0), (0.0, 2.0), (0.0, 4.0), (2.0, 0.0), (2.0, 2.0), (2.0, 4.0)]),
    );
}

#[test]
fn circular_geometry_cases_of_the_kicad_qa_suite() {
    let item = V2::new(mm(10.0), 0);
    check_transforms(&circular_options(4, 0.0, false), item, &plain(&[(0.0, 0.0), (-10.0, -10.0), (-20.0, 0.0), (-10.0, 10.0)]));
    check_transforms(
        &circular_options(4, 0.0, true),
        item,
        &[((0.0, 0.0), 0.0), ((-10.0, -10.0), 90.0), ((-20.0, 0.0), 180.0), ((-10.0, 10.0), 270.0)],
    );
    check_transforms(
        &circular_options(3, 45.0, true),
        item,
        &[((0.0, 0.0), 0.0), ((-2.9289321881, -7.0710678118), 45.0), ((-10.0, -10.0), 90.0)],
    );
}

fn numbers(options: &ArrayOptions) -> Vec<String> {
    (0..options.array_size()).map(|index| options.item_number(index)).collect()
}

#[test]
fn grid_naming_cases_of_the_kicad_qa_suite() {
    use NumberingType::{AlphaFull, Numeric};
    assert_eq!(numbers(&naming_grid(2, 3, false, false, [(Numeric, "1"), (Numeric, "2")])), ["1", "2", "3", "4", "5", "6"]);
    assert_eq!(numbers(&naming_grid(2, 3, true, true, [(AlphaFull, "A"), (Numeric, "1")])), ["A1", "B1", "A2", "B2", "A3", "B3"]);
    assert_eq!(numbers(&naming_grid(2, 3, false, true, [(Numeric, "1"), (Numeric, "1")])), ["11", "21", "31", "12", "22", "32"]);
    assert_eq!(numbers(&naming_grid(2, 3, true, true, [(Numeric, "5"), (AlphaFull, "Z")])), ["5Z", "6Z", "5AA", "6AA", "5AB", "6AB"]);
}

fn linear_from_one() -> ArrayOptions {
    let mut options = naming_grid(5, 1, true, false, [(NumberingType::Numeric, "0"), (NumberingType::Numeric, "0")]);
    let ArrayOptions::Grid { pri_axis, .. } = &mut options else { unreachable!() };
    pri_axis.offset = 1;
    options
}

#[test]
fn the_pad_number_provider_skips_the_numbers_that_the_footprint_uses() {
    let existing: HashSet<String> = ["1", "3"].map(String::from).into();
    let options = linear_from_one();
    let mut provider = ArrayPadNumberProvider::new(&existing, &options);
    assert_eq!((0..5).map(|_| provider.next_pad_number()).collect::<Vec<_>>(), ["2", "4", "5", "6", "7"]);
}

#[test]
fn a_specified_start_ignores_the_numbers_that_the_footprint_uses() {
    let mut options = linear_from_one();
    let ArrayOptions::Grid { numbering, .. } = &mut options else { unreachable!() };
    *numbering = ArrayNumbering { should_number: true, start_is_specified: true };
    let existing: HashSet<String> = ["1", "3"].map(String::from).into();
    let mut provider = ArrayPadNumberProvider::new(&existing, &options);
    assert_eq!((0..3).map(|_| provider.next_pad_number()).collect::<Vec<_>>(), ["1", "2", "3"]);
}
