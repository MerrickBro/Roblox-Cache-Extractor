use super::{shortcuts, terminal};
use crate::{
    config,
    logic::{self, AssetInfo, Category},
};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

pub fn id(a: &AssetInfo) -> String {
    format!("{}:{}:{}", a.category, super::file_list::source(a), a.name)
}
const ORDERS: [&str; 8] = [
    "Newest",
    "Oldest",
    "Name A-Z",
    "Name Z-A",
    "Largest",
    "Smallest",
    "Source",
    "Favorites first",
];

fn order(files: &mut [AssetInfo], sort: &str, stars: &HashSet<String>) {
    files.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(super::file_list::source(a).cmp(super::file_list::source(b)))
    });
    match sort {
        "Name A-Z" => files.sort_by_cached_key(|a| config::get_asset_alias(&a.name).to_lowercase()),
        "Name Z-A" => files.sort_by_cached_key(|a| {
            std::cmp::Reverse(config::get_asset_alias(&a.name).to_lowercase())
        }),
        "Oldest" => files.sort_by_key(|a| (a.last_modified.is_none(), a.last_modified)),
        "Largest" => files.sort_by_key(|a| std::cmp::Reverse(a._size)),
        "Smallest" => files.sort_by_key(|a| a._size),
        "Source" => files.sort_by_key(super::file_list::source),
        "Favorites first" => files.sort_by_cached_key(|a| !stars.contains(&id(a))),
        _ => files.sort_by_key(|a| std::cmp::Reverse(a.last_modified)),
    }
}

pub struct Library {
    pub files: Arc<Vec<AssetInfo>>,
    pub marked: BTreeSet<usize>,
    anchor: Option<usize>,
    sort: String,
    favorites: HashSet<String>,
    recent: HashSet<String>,
    known: Option<HashSet<String>>,
    pub only_stars: bool,
    pub only_new: bool,
    live: bool,
    next: Instant,
    dirty: bool,
}
impl Default for Library {
    fn default() -> Self {
        let sort = config::get_config_string("sort")
            .filter(|v| ORDERS.contains(&v.as_str()))
            .unwrap_or_else(|| "Newest".into());
        Self {
            sort,
            files: Default::default(),
            marked: Default::default(),
            anchor: None,
            favorites: config::get_favorites(),
            recent: Default::default(),
            known: None,
            only_stars: false,
            only_new: false,
            live: config::get_config_bool("live_cache").unwrap_or(false),
            next: Instant::now() + Duration::from_secs(6),
            dirty: true,
        }
    }
}
impl Library {
    pub fn reset(&mut self) {
        self.files = Default::default();
        self.clear();
        self.recent.clear();
        self.known = None;
        self.only_new = false;
        self.only_stars = false;
        self.dirty = true;
        self.next = Instant::now() + Duration::from_secs(6);
    }
    pub fn clear(&mut self) {
        self.marked.clear();
        self.anchor = None;
    }
    pub fn select(&mut self, index: usize, ctrl: bool, shift: bool, focus: &mut Option<usize>) {
        if shift {
            let start = self.anchor.or(*focus).unwrap_or(index);
            if !ctrl {
                self.marked.clear();
            }
            self.marked.extend(start.min(index)..=start.max(index));
            self.anchor = Some(start);
        } else {
            if !ctrl {
                self.marked.clear();
            }
            if !self.marked.insert(index) {
                self.marked.remove(&index);
            }
            self.anchor = Some(index);
        }
        *focus = if self.marked.contains(&index) {
            Some(index)
        } else {
            self.marked.last().copied()
        };
    }
    fn selected_ids(&self) -> HashSet<String> {
        self.marked
            .iter()
            .filter_map(|i| self.files.get(*i))
            .map(id)
            .collect()
    }
    pub fn favorite(&mut self) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        if ids.is_subset(&self.favorites) {
            self.favorites.retain(|k| !ids.contains(k));
        } else {
            self.favorites.extend(ids);
        }
        config::set_config_value("favorites", serde_json::json!(&self.favorites));
        self.dirty = true;
    }
    pub fn caption(&self, a: &AssetInfo, alias: String) -> String {
        let key = id(a);
        let star = if self.favorites.contains(&key) {
            "* "
        } else {
            ""
        };
        let new = if self.recent.contains(&key) {
            "[NEW] "
        } else {
            ""
        };
        format!("{star}{new}{alias}")
    }
    fn observe(&mut self, all: &[AssetInfo]) {
        let ids: HashSet<_> = all.iter().map(id).collect();
        if let Some(previous) = self.known.replace(ids.clone()) {
            if self.live {
                self.recent.retain(|i| ids.contains(i));
                self.recent.extend(ids.difference(&previous).cloned());
            }
        }
    }
    pub fn rebuild(
        &mut self,
        all: &[AssetInfo],
        query: &str,
        revision_changed: bool,
        focus: &mut Option<usize>,
    ) -> bool {
        if !self.dirty && !revision_changed {
            return false;
        }
        self.dirty = false;
        if !logic::get_list_task_running() {
            self.observe(all);
        }
        let before = self.selected_ids();
        let focus_id = focus.and_then(|i| self.files.get(i)).map(id);
        let anchor_id = self.anchor.and_then(|i| self.files.get(i)).map(id);
        let query = query.trim().to_lowercase();
        let mut files: Vec<_> = all
            .iter()
            .filter(|a| {
                (!self.only_stars || self.favorites.contains(&id(a)))
                    && (!self.only_new || self.recent.contains(&id(a)))
                    && (query.is_empty()
                        || a.name.to_lowercase().contains(&query)
                        || config::get_asset_alias(&a.name)
                            .to_lowercase()
                            .contains(&query))
            })
            .cloned()
            .collect();
        order(&mut files, &self.sort, &self.favorites);
        self.clear();
        *focus = None;
        if !before.is_empty() {
            for (i, a) in files.iter().enumerate() {
                let key = id(a);
                if before.contains(&key) {
                    self.marked.insert(i);
                }
                if focus_id.as_ref() == Some(&key) {
                    *focus = Some(i);
                }
                if anchor_id.as_ref() == Some(&key) {
                    self.anchor = Some(i);
                }
            }
            if focus.is_none() {
                *focus = self.marked.first().copied();
            }
        }
        self.files = Arc::new(files);
        true
    }
    pub fn export(&self) {
        if self.marked.len() == 1 {
            if let Some(a) = self.marked.first().and_then(|i| self.files.get(*i)) {
                super::file_list::extract_file_button(a.clone());
            }
        } else if !self.marked.is_empty() {
            if let Some(folder) = config::choose_export_folder() {
                let files = self
                    .marked
                    .iter()
                    .filter_map(|i| self.files.get(*i))
                    .cloned()
                    .collect();
                logic::export_selection(folder, files);
            }
        }
    }
    pub fn order_is(&self, (a, b): (&str, &str)) -> bool {
        self.sort == a || self.sort == b
    }
    pub fn toggle_sort(&mut self, (a, b): (&str, &str)) {
        self.sort = if self.sort == a { b.into() } else { a.into() };
        config::set_config_value("sort", self.sort.clone().into());
        self.dirty = true;
    }
    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        category: Category,
        focus: &mut Option<usize>,
        can_watch: bool,
        keyboard: bool,
    ) {
        let ctx = ui.ctx();
        if self.live {
            if self.next <= Instant::now()
                && can_watch
                && !logic::get_list_task_running()
                && !logic::task_running()
            {
                self.next = Instant::now() + Duration::from_secs(6);
                logic::refresh_live(category);
            }
            ctx.request_repaint_after(
                self.next
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(450)),
            );
        }
        ui.horizontal_wrapped(|ui|{
            ui.colored_label(terminal::muted(ui),"SORT");
            egui::ComboBox::from_id_salt("order").selected_text(&self.sort).width(158.).show_ui(ui,|ui|{
                for label in ORDERS{
                    if ui.selectable_value(&mut self.sort,label.to_string(),label).changed(){
                        config::set_config_value("sort",self.sort.clone().into());
                        self.dirty=true;
                    }
                }
            });
            if ui.checkbox(&mut self.live,"LIVE").on_hover_text("Watch this category for new cache files every 6 seconds").changed(){
                self.recent.clear(); self.only_new=false;
                self.known=None; self.dirty=true;
                self.next=Instant::now()+Duration::from_secs(6);
                config::set_config_value("live_cache",self.live.into());
            }
            if self.live {
                if ui.selectable_label(self.only_new,format!("NEW {}",self.recent.len())).on_hover_text("Only show arrivals since monitoring began").clicked(){
                    self.only_new=!self.only_new;self.dirty=true;
                }
                if !self.recent.is_empty() && ui.small_button("Seen").on_hover_text("Clear new markers").clicked(){
                    self.recent.clear();self.only_new=false;self.dirty=true;
                }
            }
            if ui.selectable_label(self.only_stars,"FAVORITES").clicked() {
                self.only_stars=!self.only_stars; self.dirty=true;
            }
            let all=self.marked.len()==self.files.len() && !self.marked.is_empty();
            let label=if all {"DESELECT"} else {"SELECT ALL"};
            if ui.add_enabled(!self.files.is_empty(), egui::Button::new(label)).on_hover_text("Select visible results. Ctrl+click toggles a file, Shift+click selects a range.").clicked() || (keyboard && shortcuts::pressed(ui,"select")) {
                if all {self.clear();*focus=None;}
                else {self.marked=(0..self.files.len()).collect();*focus=self.marked.first().copied();self.anchor=*focus;}
            }
            if !self.marked.is_empty(){
                let active=self.marked.first().and_then(|i|self.files.get(*i)).is_some_and(|a|self.favorites.contains(&id(a)));
                if ui.button(if self.marked.len()>1 {"STAR +/-"} else if active {"UNSTAR"} else {"STAR"}).on_hover_text("Toggle favorites for the selection").clicked() || (keyboard && shortcuts::pressed(ui,"star")){
                    self.favorite();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, size: u64) -> AssetInfo {
        AssetInfo {
            name: name.into(),
            _size: size,
            category: Category::Sounds,
            from_file: true,
            from_sql: false,
            from_rbx_storage: false,
            last_modified: Some(std::time::UNIX_EPOCH + Duration::from_secs(size)),
        }
    }
    #[test]
    fn search_and_sort_on_name_or_size() {
        let rows = [item("apple", 1), item("banana", 4), item("apple-2", 3)];
        let mut list = Library {
            sort: "Largest".into(),
            ..Library::default()
        };
        let mut focus = None;
        list.rebuild(&rows, "APP", true, &mut focus);
        assert_eq!(list.files.len(), 2);
        assert_eq!(list.files[0].name, "apple-2");
        list.sort = "Name A-Z".into();
        list.rebuild(&rows, "", true, &mut focus);
        assert_eq!(list.files[0].name, "apple");
    }
    #[test]
    fn selection_survives_sort_and_new_arrivals() {
        let mut list = Library {
            live: true,
            sort: "Newest".into(),
            favorites: Default::default(),
            ..Library::default()
        };
        let mut focus = None;
        let mut rows = vec![item("a", 1), item("b", 3), item("c", 2)];
        list.rebuild(&rows, "", true, &mut focus);
        assert!(list.recent.is_empty());
        list.select(0, false, false, &mut focus);
        list.select(2, false, true, &mut focus);
        list.select(1, true, false, &mut focus);
        assert_eq!(list.marked.len(), 2);
        let keys = list.selected_ids();
        rows.push(item("d", 4));
        list.sort = "Smallest".into();
        list.rebuild(&rows, "", true, &mut focus);
        assert_eq!(list.files[0].name, "a");
        assert_eq!(list.selected_ids(), keys);
        assert_eq!(list.files[focus.unwrap()].name, "a");
        list.observe(&rows[..3]);
        list.observe(&rows);
        assert!(list.recent.contains(&id(&rows[3])));
        list.favorites.insert(id(&rows[0]));
        list.only_stars = true;
        list.rebuild(&rows, "", true, &mut focus);
        assert_eq!(list.files.len(), 1);
        assert_eq!(list.marked.len(), 1);
    }
}
