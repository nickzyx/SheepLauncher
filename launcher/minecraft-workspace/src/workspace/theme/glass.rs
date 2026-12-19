use std::collections::BTreeMap;

use crate::client::setting;

#[derive(Clone, Copy)]
pub(in crate::workspace) struct Control {
    pub key: &'static str,
    pub label: &'static str,
    pub min: i32,
    pub max: i32,
    default: i32,
}

impl Control {
    pub fn value(self, value: &str) -> i32 {
        value
            .parse::<i32>()
            .unwrap_or(self.default)
            .clamp(self.min, self.max)
    }
}

pub const TRANSPARENCY: Control = Control {
    key: "GlassTransparency",
    label: "Transparency",
    min: 0,
    max: 100,
    default: 40,
};
pub const BLUR: Control = Control {
    key: "GlassBlur",
    label: "Blur",
    min: 0,
    max: 200,
    default: 100,
};
pub const SATURATION: Control = Control {
    key: "GlassSaturation",
    label: "Saturation",
    min: 0,
    max: 200,
    default: 100,
};
pub const BRIGHTNESS: Control = Control {
    key: "GlassBrightness",
    label: "Brightness",
    min: -50,
    max: 50,
    default: 0,
};
pub const FULL_WORKSPACE: &str = "GlassFullWorkspace";
pub const CONTROLS: [Control; 4] = [TRANSPARENCY, BLUR, SATURATION, BRIGHTNESS];

pub fn preferences(config: &str) -> impl Iterator<Item = (&'static str, String)> + '_ {
    let full_workspace = setting(config, FULL_WORKSPACE).as_deref() == Some("true");
    CONTROLS
        .into_iter()
        .map(|control| {
            let value = setting(config, control.key).unwrap_or_default();
            (control.key, control.value(&value).to_string())
        })
        .chain([(FULL_WORKSPACE, full_workspace.to_string())])
}

pub fn is_key(key: &str) -> bool {
    key == FULL_WORKSPACE || CONTROLS.iter().any(|control| control.key == key)
}

#[derive(Clone, Copy)]
pub(in crate::workspace) struct Glass {
    pub full_workspace: bool,
    pub transparency: f32,
    pub blur: f32,
    pub saturation: f32,
    pub brightness: f32,
}

impl Glass {
    pub fn from_preferences(values: &BTreeMap<&'static str, String>) -> Self {
        let percentage = |control: Control| {
            control.value(values.get(control.key).map_or("", String::as_str)) as f32 / 100.
        };
        Self {
            full_workspace: values
                .get(FULL_WORKSPACE)
                .is_some_and(|value| value == "true"),
            transparency: percentage(TRANSPARENCY),
            blur: percentage(BLUR),
            saturation: percentage(SATURATION),
            brightness: percentage(BRIGHTNESS),
        }
    }
}
