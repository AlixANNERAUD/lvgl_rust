//! A custom class derives only from a `CustomBase`: the tile view's
//! creation does more than the two calls `CustomClass::create` makes.

use lvgl_rust::{ClassOptions, custom_class, widgets::TileView};

custom_class! {
    struct Pager: TileView = ClassOptions::new(c"pager");
}

fn main() {}
