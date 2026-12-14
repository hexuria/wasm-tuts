wit_bindgen::generate!({ world: "shapes", path: "wit" });

use exports::demo::shapes::geometry::{Guest, GuestTally, Point, Shape};
use std::cell::Cell;

struct Component;

fn shoelace(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..points.len() {
        let a = &points[i];
        let b = &points[(i + 1) % points.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    sum.abs() / 2.0
}

fn number(s: Option<&&str>) -> Result<f64, ()> {
    s.ok_or(())?.parse().map_err(|_| ())
}

impl Guest for Component {
    type Tally = Tally;

    fn area(s: Shape) -> f64 {
        match s {
            Shape::Circle(r) => std::f64::consts::PI * r * r,
            Shape::Rect((w, h)) => w * h,
            Shape::Polygon(pts) => shoelace(&pts),
        }
    }

    fn parse_shape(text: String) -> Result<Shape, String> {
        let fail = || Err(format!("can't read a shape from {text:?}"));
        let parts: Vec<&str> = text.split_whitespace().collect();
        match parts.as_slice() {
            ["circle", r] => match number(Some(r)) {
                Ok(r) => Ok(Shape::Circle(r)),
                Err(()) => fail(),
            },
            ["rect", w, h] => match (number(Some(w)), number(Some(h))) {
                (Ok(w), Ok(h)) => Ok(Shape::Rect((w, h))),
                _ => fail(),
            },
            ["polygon", rest @ ..] if rest.len() >= 6 && rest.len() % 2 == 0 => {
                let mut pts = Vec::new();
                for xy in rest.chunks_exact(2) {
                    match (number(Some(&xy[0])), number(Some(&xy[1]))) {
                        (Ok(x), Ok(y)) => pts.push(Point { x, y }),
                        _ => return fail(),
                    }
                }
                Ok(Shape::Polygon(pts))
            }
            _ => fail(),
        }
    }
}

pub struct Tally {
    label: String,
    total: Cell<f64>,
    count: Cell<u32>,
}

impl GuestTally for Tally {
    fn new(label: String) -> Self {
        Tally {
            label,
            total: Cell::new(0.0),
            count: Cell::new(0),
        }
    }

    fn add(&self, s: Shape) -> f64 {
        let a = Component::area(s);
        self.total.set(self.total.get() + a);
        self.count.set(self.count.get() + 1);
        a
    }

    fn report(&self) -> String {
        format!("{}: {} shapes, total area {}", self.label, self.count.get(), self.total.get())
    }
}

export!(Component);
