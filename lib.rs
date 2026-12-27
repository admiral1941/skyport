//! Порт настраиваемых вейпоинтов Skyblocker (LGPL-3.0) на Horizon.
pub mod data;

use data::{Group, Waypoint};
use mod_api::{
    ClientHost, Command, CommandEvent, ConfigPath, Flow, Hooks, RegisterClientCommandsEvent,
    RenderLevelStage, RenderLevelStageEvent, Text, WorldDepth, WorldLine,
};
use std::sync::Mutex;

#[derive(Default)]
struct State {
    loaded: bool,
    groups: Vec<Group>,
}

#[derive(Default)]
struct Skyport(Mutex<State>);

fn file() -> Option<ConfigPath> {
    ConfigPath::new("waypoints.json").ok()
}

fn say(host: &mut dyn ClientHost, line: String) {
    if let Err(error) = host.chat_line(Text::literal(line)) {
        log::warn!("skyport: {error:?}");
    }
}

impl State {
    fn load(&mut self, host: &dyn ClientHost) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(path) = file()
            && let Ok(bytes) = host.data_files().read(&path)
        {
            match serde_json::from_slice(&bytes) {
                Ok(groups) => self.groups = groups,
                Err(error) => log::warn!("skyport: waypoints.json: {error}"),
            }
        }
    }

    fn save(&self, host: &dyn ClientHost) -> Result<(), String> {
        let path = file().ok_or("неверный путь")?;
        let bytes = serde_json::to_vec_pretty(&self.groups).map_err(|e| e.to_string())?;
        host.data_files()
            .write(&path, &bytes)
            .map_err(|e| e.to_string())
    }

    fn run(&mut self, host: &mut dyn ClientHost, line: &str) -> Result<String, String> {
        let mut words = line.split_whitespace().skip(1);
        let action = words.next().unwrap_or("list");
        let rest = words.collect::<Vec<_>>().join(" ");
        let reply = match action {
            "add" => {
                let pos = host
                    .local_player()
                    .and_then(|p| p.entity().position(host))
                    .ok_or("нет игрока")?
                    .map(|a| a.floor() as i32);
                let group = match self.groups.iter().position(|g| g.name == "Мои") {
                    Some(index) => index,
                    None => {
                        self.groups.push(Group {
                            name: "Мои".into(),
                            island: "unknown".into(),
                            waypoints: Vec::new(),
                            ordered: false,
                            render_through_walls: true,
                            waypoint_type: None,
                        });
                        self.groups.len() - 1
                    }
                };
                let list = &mut self.groups[group].waypoints;
                let name = if rest.is_empty() {
                    format!("точка {}", list.len() + 1)
                } else {
                    rest
                };
                list.push(Waypoint {
                    pos,
                    name: name.clone().into(),
                    color_components: [0.0, 1.0, 0.0],
                    alpha: 0.5,
                    should_render: true,
                });
                format!("Добавлено: {name} {pos:?}")
            }
            "import" => {
                let path = ConfigPath::new("import.txt").map_err(|_| "неверный путь")?;
                let bytes = host
                    .data_files()
                    .read(&path)
                    .map_err(|e| format!("import.txt в папке данных мода: {e}"))?;
                let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
                let groups = data::decode(text.trim_start_matches('\u{feff}'))?;
                let count = groups.len();
                self.groups.extend(groups);
                format!("Импортировано групп: {count}")
            }
            "export" => {
                let path = ConfigPath::new("export.txt").map_err(|_| "неверный путь")?;
                host.data_files()
                    .write(&path, data::encode(&self.groups)?.as_bytes())
                    .map_err(|e| e.to_string())?;
                return Ok("Записано в export.txt в папке данных мода".into());
            }
            "toggle" | "remove" => {
                let number: usize = rest.parse().map_err(|_| "нужен номер группы")?;
                let index = number
                    .checked_sub(1)
                    .filter(|i| *i < self.groups.len())
                    .ok_or("нет такой группы")?;
                if action == "remove" {
                    format!("Удалена группа {}", self.groups.remove(index).name)
                } else {
                    let list = &mut self.groups[index].waypoints;
                    let on = !list.iter().any(|w| w.should_render);
                    list.iter_mut().for_each(|w| w.should_render = on);
                    format!("Группа {number}: {}", if on { "вкл" } else { "выкл" })
                }
            }
            "list" => {
                return Ok(self
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        format!("{}. {} [{}] ({})", i + 1, g.name, g.island, g.waypoints.len())
                    })
                    .collect::<Vec<_>>()
                    .join("\n"));
            }
            _ => return Err("команды: add, list, toggle N, remove N, import, export".into()),
        };
        self.save(host)?;
        Ok(reply)
    }
}

/// Двенадцать рёбер блока.
fn outline(pos: [i32; 3], color: u32, depth: WorldDepth) -> Vec<WorldLine> {
    let base = pos.map(f64::from);
    let corner = |bits: usize| {
        [0, 1, 2].map(|axis| base[axis] + ((bits >> axis) & 1) as f64)
    };
    let mut lines = Vec::with_capacity(12);
    for from in 0..8 {
        for axis in 0..3 {
            if from & (1 << axis) == 0 {
                let to = from | (1 << axis);
                lines.push(WorldLine::new(corner(from), corner(to), color, 2.0, depth));
            }
        }
    }
    lines
}

#[mod_api::horizon_mod]
impl Hooks for Skyport {
    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in [
            "sbw",
            "sbw add",
            "sbw add <name:text>",
            "sbw list",
            "sbw toggle <number:integer>",
            "sbw remove <number:integer>",
            "sbw import",
            "sbw export",
        ] {
            event.commands.push(Command::new(usage));
        }
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        if event.command.split_whitespace().next() != Some("sbw") {
            return Flow::Continue;
        }
        let Ok(mut state) = self.0.lock() else {
            return Flow::Cancel;
        };
        state.load(host);
        let reply = state.run(host, event.command).unwrap_or_else(|e| e);
        drop(state);
        say(host, reply);
        Flow::Cancel
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage != RenderLevelStage::AfterLevel {
            return;
        }
        let Ok(mut state) = self.0.lock() else { return };
        state.load(host);
        for group in &state.groups {
            let depth = if group.render_through_walls {
                WorldDepth::ThroughWalls
            } else {
                WorldDepth::Tested
            };
            for point in group.waypoints.iter().filter(|w| w.should_render) {
                let lines = outline(point.pos, data::argb(point.color_components), depth);
                if event.draw.lines(&lines).is_err() {
                    return;
                }
            }
        }
    }
}
