//! Sankasi OS: the whole menu goes to the desktop's top bar (craft_menu::sankasi); the window draws no menu row.
//! The rows are the CAD's own menu tree (`menus::tree`) and File > Open Recent. Every 300 ms the model is built again from
//! the app's state; it is written to the top bar when it changed. A chosen row comes back as a command id and runs
//! through `menus::activate_native`, as the macOS menu's rows do.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use cadcraft_ui_egui::CadApp;
use cadcraft_ui_egui::menus::{self, Entry};
use craft_menu::{Chord, CommandRef, Gate, LayoutOptions, MenuBar, NativeMenu, Row, Target, desktop_layout, from_items};
use serde_json::json;

#[derive(Default)]
pub struct Sankasi {
    menu: Option<NativeMenu>,
    last: f64,
    key: u64,
    bar: Option<MenuBar>,
    revision: u64,
    hidden: bool,
}

fn flatten(entries: &[Entry], path: &mut Vec<String>, rows: &mut Vec<Row>, hash: &mut DefaultHasher) {
    for e in entries {
        match e {
            Entry::Sub { label, children } => {
                path.push(label.clone());
                flatten(children, path, rows, hash);
                path.pop();
            }
            Entry::Item { label, id, shortcut, enabled } => {
                (path.clone(), label, id, shortcut, enabled).hash(hash);
                let dirs: Vec<&str> = path.iter().map(String::as_str).collect();
                let mut row = Row::new(&dirs, CommandRef::new(id.clone()), label.clone()).enabled(*enabled);
                if let Some(chord) = shortcut.as_deref().and_then(|s| Chord::parse(s).ok()) {
                    row.shortcut = Some(chord);
                }
                rows.push(row);
            }
        }
    }
}

impl Sankasi {
    /// Once per frame (cheap between the 300 ms refreshes).
    pub fn poll(&mut self, app: &mut CadApp, ctx: &egui::Context) {
        if !craft_menu::sankasi::in_sankasi_session() {
            return;
        }
        let now = cadcraft_ui_egui::now_ms();
        if self.menu.is_none() || now - self.last >= 300.0 {
            self.last = now;
            let tree = menus::tree(app);
            let mut rows = Vec::new();
            let mut hash = DefaultHasher::new();
            for (title, entries) in &tree {
                flatten(entries, &mut vec![title.clone()], &mut rows, &mut hash);
            }
            flatten(&menus::recent_entries(app), &mut vec!["File".to_owned(), menus::OPEN_RECENT.to_owned()], &mut rows, &mut hash);
            let key = hash.finish();
            if self.bar.is_none() || key != self.key {
                let titles: Vec<&str> = tree.iter().map(|(t, _)| t.as_str()).collect();
                self.bar = Some(from_items(&titles, &rows));
                self.key = key;
                self.revision += 1;
            }
        }
        let Some(bar) = self.bar.as_ref() else { return };
        if self.menu.is_none() {
            self.menu = craft_menu::sankasi::install(ctx, bar, cadcraft_ui_egui::os_window::app_id());
        }
        if self.menu.is_some() && !self.hidden {
            // The menus are in the top bar: the in-window row goes.
            let _ = app.run("ui.toggle.menubar", json!({"on": false}));
            self.hidden = true;
        }
        let mut clicks = Vec::new();
        if let Some(native) = self.menu.as_mut() {
            native.poll(ctx);
            native.set_gate(Gate::default());
            native.sync_with(&(self.revision, 0u64), || desktop_layout(bar, Target::Linux, &LayoutOptions::new("CAD")));
            clicks = native.take_clicks(ctx);
        }
        for command in clicks {
            // The journey and the top bar use two spellings for the same row: the app knows
            // `ui.quit` / `ui.saveas.pick`, the journey sends `app.quit` / `file.save_as`.
            // Accept both, and say so in the log when an id is neither a menu row nor known.
            let id = match command.id.as_str() {
                "app.quit" | "window.quit" => "ui.quit".to_owned(),
                "file.save_as" | "file.saveas" => "ui.saveas.pick".to_owned(),
                "file.save" => "qsave".to_owned(),
                "file.export" => "export".to_owned(),
                other => other.to_owned(),
            };
            if !menus::is_ui_command(&id) && cadcraft_engine::find_command(&id).is_none() {
                eprintln!("sankasi-menu: unknown command id {id:?} from the top bar");
            }
            menus::activate_native(app, ctx, &id);
            ctx.request_repaint();
        }
    }
}
