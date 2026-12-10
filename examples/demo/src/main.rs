//! A small program whose types are annotated for `cargo dbgviz`.
//!
//! The snapshot tests run this binary under GDB and LLDB, stop in
//! [`checkpoint`] and print every local, so keep the values deterministic.

#![debugger_visualizer(gdb_script_file = "../dbgviz/dbgviz_demo_gdb.py")]
#![debugger_visualizer(natvis_file = "../dbgviz/dbgviz_demo.natvis")]

use dbgviz::Visualize;

mod shop;

/// A line in a shopping cart.
#[derive(Visualize)]
#[dbgviz(summary = "#{sku} x{qty}")]
pub struct Item {
    pub sku: u32,
    pub qty: u16,
}

/// A struct with a summary, a collection and a hidden field.
#[derive(Visualize)]
#[dbgviz(summary = "{name} ({items.len} items, {total_cents} cents)")]
pub struct Cart {
    pub name: String,
    pub items: Vec<Item>,
    #[dbgviz(skip)]
    pub cache: Vec<u64>,
    pub total_cents: u64,
}

/// A tuple struct.
#[derive(Visualize)]
#[dbgviz(summary = "{0} m")]
pub struct Meters(pub f64);

/// A generic struct: one visualizer covers every instantiation.
#[derive(Visualize)]
#[dbgviz(summary = "({left}, {right})")]
pub struct Pair<T> {
    pub left: T,
    pub right: T,
}

/// A data-carrying enum with per-variant summaries.
#[derive(Visualize)]
pub enum Shape {
    #[dbgviz(summary = "circle r={radius}")]
    Circle {
        radius: f64,
    },
    #[dbgviz(summary = "rect {w}x{h}")]
    Rect {
        w: f64,
        h: f64,
        #[dbgviz(skip)]
        id: u32,
    },
    #[dbgviz(summary = "point ({0}, {1})")]
    Point(i32, i32),
    Empty,
}

/// A field-less enum, used inside another summary.
#[derive(Visualize)]
pub enum Light {
    Red,
    Green,
}

/// The debugger tests stop here. Every argument is visible as a local.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn checkpoint(
    cart: &Cart,
    meters: &Meters,
    pair: &Pair<i32>,
    shapes: &[Shape; 4],
    light: &Light,
    order: &shop::Order,
) {
    std::hint::black_box((cart, meters, pair, shapes, light, order));
}

fn main() {
    let cart = Cart {
        name: "groceries".to_string(),
        items: vec![Item { sku: 1, qty: 2 }, Item { sku: 7, qty: 1 }],
        cache: vec![1, 2, 3],
        total_cents: 1299,
    };
    let meters = Meters(2.5);
    let pair = Pair { left: 3, right: 4 };
    let shapes = [
        Shape::Circle { radius: 1.5 },
        Shape::Rect {
            w: 2.0,
            h: 3.0,
            id: 9,
        },
        Shape::Point(4, 5),
        Shape::Empty,
    ];
    let light = Light::Green;
    let order = shop::Order {
        id: 42,
        status: Light::Red,
        note: "leave at door",
    };
    checkpoint(&cart, &meters, &pair, &shapes, &light, &order);
    println!("{} {}", cart.items.len(), order.id);
}
