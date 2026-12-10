//! A nested module, so the generated visualizers must use the full path.

use dbgviz::Visualize;

/// Lives at `dbgviz_demo::shop::Order` in the debug info.
#[derive(Visualize)]
#[dbgviz(summary = "order {id}: {status}, \"{note}\"")]
pub struct Order {
    pub id: u64,
    pub status: super::Light,
    pub note: &'static str,
}
