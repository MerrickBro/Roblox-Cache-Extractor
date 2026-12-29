use crate::config;
use egui::{Key, Ui};

const ACTIONS: [(&str, &str, &str); 8] = [
    ("find", "Find files", "Ctrl+F"),
    ("refresh", "Refresh", "F5"),
    ("rename", "Rename", "F2"),
    ("export", "Export selection", "Ctrl+E"),
    ("all", "Extract category", "F3"),
    ("select", "Select visible", "Ctrl+A"),
    ("star", "Toggle favorite", "Ctrl+B"),
    ("play", "Play / pause", "Space"),
];
const KEYS: [&str; 21] = [
    "Ctrl+F", "Ctrl+E", "Ctrl+A", "Ctrl+B", "Ctrl+G", "Ctrl+L", "Ctrl+M", "Ctrl+P", "Ctrl+R",
    "Ctrl+S", "Ctrl+T", "Ctrl+Y", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "Space",
];
pub fn label(id: &str) -> String {
    config::get_config_string(&format!("key_{id}"))
        .filter(|s| KEYS.contains(&s.as_str()))
        .unwrap_or_else(|| ACTIONS.iter().find(|a| a.0 == id).unwrap().2.to_string())
}
pub fn pressed(ui: &Ui, id: &str) -> bool {
    let binding = label(id);
    let Some(key) = Key::from_name(binding.trim_start_matches("Ctrl+")) else {
        return false;
    };
    ui.input(|i| {
        i.modifiers.ctrl == binding.starts_with("Ctrl+")
            && !i.modifiers.alt
            && !i.modifiers.shift
            && i.key_pressed(key)
    })
}
pub fn ui(ui: &mut Ui) {
    ui.collapsing("Keyboard shortcuts", |ui| {
        ui.label("Choosing an assigned key swaps the two shortcuts.");
        egui::Grid::new("keymap").num_columns(4).show(ui, |ui| {
            for (i, (id, name, _)) in ACTIONS.into_iter().enumerate() {
                let old = label(id);
                ui.label(name);
                egui::ComboBox::from_id_salt(id)
                    .selected_text(&old)
                    .width(111.)
                    .show_ui(ui, |ui| {
                        for key in KEYS {
                            if ui.selectable_label(old == key, key).clicked() && old != key {
                                for (other, _, _) in ACTIONS {
                                    if label(other) == key {
                                        config::set_config_value(
                                            &format!("key_{other}"),
                                            old.clone().into(),
                                        );
                                        break;
                                    }
                                }
                                config::set_config_value(&format!("key_{id}"), key.into());
                            }
                        }
                    });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if ui.button("Reset shortcuts").clicked() {
            for (id, _, _) in ACTIONS {
                config::remove_config_value(&format!("key_{id}"));
            }
        }
    });
}
