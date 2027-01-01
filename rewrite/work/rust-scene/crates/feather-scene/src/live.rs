use frame_render::LiveImageProperty;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Field {
    Visibility,
    Opacity,
    Color,
}

impl Field {
    fn decode(self, value: &Value) -> Option<LiveImageProperty> {
        Some(match self {
            Self::Visibility => LiveImageProperty::Visible(value.as_bool()?),
            Self::Opacity => LiveImageProperty::Opacity(value.as_f64()? as f32),
            Self::Color => {
                let mut parts = value.as_str()?.split_whitespace();
                let color = [
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                ];
                if parts.next().is_some() {
                    return None;
                }
                LiveImageProperty::Color(color)
            }
        })
    }
}

#[derive(Default)]
pub struct Bindings {
    fields: BTreeMap<String, Vec<(u64, Field)>>,
}

impl Bindings {
    pub fn from_scene(scene: &Value, materials: &[Value]) -> Self {
        let Some(objects) = scene["objects"].as_array() else {
            return Self::default();
        };
        if objects.iter().any(|object| {
            object.get("image").and_then(Value::as_str).is_none()
                || object.get("parent").is_some()
                || object.get("instance").is_some()
                || object.get("animation").is_some()
                || object["effects"]
                    .as_array()
                    .is_some_and(|effects| !effects.is_empty())
        }) || materials.iter().any(|material| {
            material["passes"].as_array().is_none_or(|passes| {
                passes.len() != 1
                    || !matches!(
                        passes[0]["shader"].as_str(),
                        Some("genericimage" | "genericimage2" | "genericimage3" | "genericimage4")
                    )
            })
        }) {
            return Self::default();
        }

        let mut fields: BTreeMap<String, Vec<(u64, Field)>> = BTreeMap::new();
        for object in objects {
            let Some(id) = object["id"].as_u64() else {
                return Self::default();
            };
            for (name, field) in [
                ("visible", Field::Visibility),
                ("alpha", Field::Opacity),
                ("color", Field::Color),
            ] {
                let binding = &object[name];
                if let Some(key) = binding["user"].as_str()
                    && binding.get("script").is_none()
                    && binding.get("animation").is_none()
                {
                    fields.entry(key.to_owned()).or_default().push((id, field));
                }
            }
        }
        fields.retain(|key, bindings| {
            occurrences(scene, key) == bindings.len()
                && materials.iter().all(|doc| occurrences(doc, key) == 0)
        });
        Self { fields }
    }

    pub fn layers(&self) -> impl Iterator<Item = u64> + '_ {
        self.fields.values().flatten().map(|(id, _)| *id)
    }

    pub fn changes(
        &self,
        previous: &BTreeMap<String, Value>,
        next: &BTreeMap<String, Value>,
    ) -> Option<Vec<(u64, LiveImageProperty)>> {
        if previous.keys().ne(next.keys()) {
            return None;
        }
        let mut changes = Vec::new();
        for (key, value) in next {
            if previous.get(key) == Some(value) {
                continue;
            }
            for (id, field) in self.fields.get(key)? {
                changes.push((*id, field.decode(value)?));
            }
        }
        Some(changes)
    }
}

fn occurrences(doc: &Value, key: &str) -> usize {
    match doc {
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| usize::from(name == key) + occurrences(value, key))
            .sum(),
        Value::Array(items) => items.iter().map(|item| occurrences(item, key)).sum(),
        Value::String(text) => usize::from(text == key),
        _ => 0,
    }
}
