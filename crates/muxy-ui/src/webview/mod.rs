use gpui::{Bounds, Pixels};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cover {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub shadows: Vec<gpui::BoxShadow>,
    pub pointer_only: bool,
}

impl From<Bounds<Pixels>> for Cover {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }
}
