//! Typed view of FreeCAD properties, for `object.properties`: inspection
//! only (nothing sets them through it). The kernel converts
//! `App::Property*` instances into `PropertyValue`s; anything without a
//! variant arrives as `Unsupported` with its string form, never hidden.

use crate::ids::{ElementName, ObjectName};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PropertyValue {
    Bool {
        value: bool,
    },
    Integer {
        value: i64,
    },
    Float {
        value: f64,
    },
    /// `App::PropertyLength` and friends. Millimetres.
    Length {
        mm: f64,
    },
    /// `App::PropertyAngle`. Degrees.
    Angle {
        deg: f64,
    },
    /// Any other `App::PropertyQuantity`; `unit` is FreeCAD's unit string.
    Quantity {
        value: f64,
        unit: String,
    },
    String {
        value: String,
    },
    Enumeration {
        value: String,
        options: Vec<String>,
    },
    Vector {
        xyz: [f64; 3],
    },
    Placement {
        position: [f64; 3],
        axis: [f64; 3],
        angle_deg: f64,
    },
    Link {
        object: Option<ObjectName>,
    },
    LinkSub {
        object: Option<ObjectName>,
        elements: Vec<ElementName>,
    },
    LinkList {
        objects: Vec<ObjectName>,
    },
    Color {
        rgba: [f32; 4],
    },
    Unsupported {
        type_id: String,
        repr: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyInfo {
    pub name: String,
    /// FreeCAD property group (`Base`, `Pad`, `Sketch`, ...). Used only as a
    /// fallback grouping; hand-designed panels decide their own layout.
    pub group: String,
    pub type_id: String,
    pub doc: String,
    pub value: PropertyValue,
    /// Expression bound to this property, if any (FreeCAD expression engine).
    pub expression: Option<String>,
    pub read_only: bool,
    pub hidden: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_json_shape() {
        let v = PropertyValue::Length { mm: 10.0 };
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"kind":"length","mm":10.0}"#
        );
        let e: PropertyValue = serde_json::from_str(
            r#"{"kind":"enumeration","value":"Dimension","options":["Dimension","UpToFace"]}"#,
        )
        .unwrap();
        assert!(matches!(e, PropertyValue::Enumeration { .. }));
    }
}
