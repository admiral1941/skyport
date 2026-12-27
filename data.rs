//! Формат вейпоинтов Skyblocker (WaypointGroup.CODEC / NamedWaypoint.CODEC).
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

pub const PREFIX: &str = "[Skyblocker-Waypoint-Data-V1]";
/// Предел распакованных данных: строка из буфера обмена чужая.
const LIMIT: u64 = 4 << 20;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Waypoint {
    pub pos: [i32; 3],
    /// Текстовый компонент Minecraft: строка, объект или список.
    pub name: serde_json::Value,
    pub color_components: [f32; 3],
    pub alpha: f32,
    pub should_render: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub name: String,
    pub island: String,
    pub waypoints: Vec<Waypoint>,
    #[serde(default)]
    pub ordered: bool,
    #[serde(default = "yes")]
    pub render_through_walls: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waypoint_type: Option<String>,
}

pub fn decode(text: &str) -> Result<Vec<Group>, String> {
    let body = text
        .trim()
        .strip_prefix(PREFIX)
        .ok_or("это не строка вейпоинтов Skyblocker V1")?;
    let packed = STANDARD.decode(body).map_err(|e| e.to_string())?;
    let mut json = Vec::new();
    GzDecoder::new(packed.as_slice())
        .take(LIMIT)
        .read_to_end(&mut json)
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

pub fn encode(groups: &[Group]) -> Result<String, String> {
    let json = serde_json::to_vec(groups).map_err(|e| e.to_string())?;
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&json).map_err(|e| e.to_string())?;
    let packed = gzip.finish().map_err(|e| e.to_string())?;
    Ok(format!("{PREFIX}{}", STANDARD.encode(packed)))
}

pub fn argb(color: [f32; 3]) -> u32 {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0) as u32;
    0xff00_0000 | byte(color[0]) << 16 | byte(color[1]) << 8 | byte(color[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let json = r#"[{"name":"g","island":"mining_3","waypoints":[{"pos":[1,2,3],"name":"a","colorComponents":[0,1,0],"alpha":0.5,"shouldRender":true}]}]"#;
        let groups: Vec<Group> = serde_json::from_str(json).unwrap();
        assert!(groups[0].render_through_walls && !groups[0].ordered);
        assert_eq!(decode(&encode(&groups).unwrap()).unwrap(), groups);
        assert!(decode("hello").is_err());
        assert_eq!(argb([0.0, 1.0, 0.0]), 0xff00ff00);
    }
}
