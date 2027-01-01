//! Native graphical shell. The same document and renderer back all operating
//! systems, the test harness and the command-line exports.
mod about;
mod admin;
#[cfg(target_os = "linux")]
mod appearance;
mod assistant;
mod autosave;
mod browser;
mod calendar;
mod canvas;
mod catalog;
mod charts;
mod checks;
mod clipboard;
mod companion;
mod compatibility;
mod console;
mod dates;
mod decompose;
mod exchange;
mod files;
mod find;
mod flow;
mod formulas;
mod guide;
mod h2;
mod hierarchy;
mod images;
mod input;
mod navigation;
mod navigator;
mod organize;
mod owners;
mod panels;
mod picker;
mod preview;
mod print;
mod processes;
mod project_options;
mod properties;
mod readers;
mod reports;
mod scripts;
mod settings;
mod sheets;
mod spool;
mod start;
mod streams;
mod style_copy;
mod table;
mod tabs;
mod team;
mod templates;
#[cfg(test)]
mod test_window;
mod theme;
mod transfer;
mod trees;
mod trial;
mod update;
mod versions;
mod window;

use anyhow::{Context as _, Result, ensure};
use canvas::Canvas;
use eframe::egui::{
    self, Color32 as Color, Context, FontId, Key, Pos2, RichText, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};
use files::{Dialog, FileTask, Preferences, Request};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tamus::{
    End, Id, Notation, Page, Point, Project, Rect, Side,
    editing::{Alignment, Fragment, PendingMove, Selection, Session},
    model::{self, Note},
    render, routing,
};
use theme::*;

#[cfg(windows)]
fn windows_renderer() -> eframe::Renderer {
    // The OpenGL driver included with some Windows installations only
    // provides GL 1.1. DX12 also enumerates the system software adapter.
    if std::env::var("TAMUS_RENDERER").is_ok_and(|s| s.eq_ignore_ascii_case("glow")) {
        return eframe::Renderer::Glow;
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    if instance.enumerate_adapters(wgpu::Backends::DX12).is_empty() {
        eframe::Renderer::Glow
    } else {
        eframe::Renderer::Wgpu
    }
}

pub fn run(file: Option<PathBuf>) -> Result<()> {
    let opts = eframe::NativeOptions {
        #[cfg(windows)]
        renderer: windows_renderer(),
        viewport: egui::ViewportBuilder::default()
            .with_title("Tamus")
            .with_decorations(!window::custom())
            .with_resizable(true)
            .with_inner_size([1390., 872.])
            .with_min_inner_size([820., 560.])
            .with_app_id("org.tamus.Tamus")
            .with_icon(icon_data()),
        ..Default::default()
    };
    eframe::run_native(
        "Tamus",
        opts,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let mut app = Editor::new(Preferences::load());
            if !cfg!(test) && !(cfg!(feature="screenshot") && std::env::var_os("TAMUS_SCREENSHOT_TO").is_some()) {
                app.updater.check(&cc.egui_ctx);
            }
            #[cfg(target_os = "linux")]
            app.appearance.listen(&cc.egui_ctx);
            #[cfg(feature = "screenshot")]
            if std::env::var_os("TAMUS_SCREENSHOT_TO").is_some() {
                app.prefs = Preferences::default();
                app.prefs.follow_system = false;
                app.prefs.dark = std::env::var("TAMUS_TEST_DARK").as_deref() == Ok("1");
            }
            if let Some(path) = app.launch_path(file) {
                app.request(Request::Open(path));
                app.start_preview_if_requested();
                #[cfg(feature = "screenshot")]
                if let Ok(view) = std::env::var("TAMUS_TEST_VIEW") {
                    match view.as_str() {
                        "new-model"=>app.dialog=Some(Dialog::Model{create:true,name:String::new(),notation:Notation::Idef0,parent:-1}),
                        "block-properties" | "grid-block" => {
                            if view=="grid-block"{app.prefs.grid=true;}
                            if let Some(id) = app.doc.page().and_then(|p| p.blocks.first()).map(|b| b.id) {
                                app.doc.select(Some(Selection::Block(id)));
                                app.open_properties();
                            }
                        }
                        "chat-side" => app.chat.docked=true,
                        "chat-demo"=>{app.test_assistant("assistant");app.switch(View::Diagram);app.chat.docked=true;},
                        "console" =>app.test_console(),
                        "debugger" | "debug-stack" | "debug-start" =>app.test_debugger(&view),
                        "about" => app.dialog=Some(Dialog::About),
                        "updates" => app.review_update(),
                        "assistant" | "assistant-review" | "assistant-mcp" | "assistant-settings" | "assistant-empty" => app.test_assistant(&view),
                        "report-table" =>app.test_table_picker(),
                        "report-rename" | "report-delete" =>app.test_report_links(&view),
                        "report-links"=>{app.switch(View::Reports);app.check_report_links();}
                        "report" | "report-form" | "report-html" => {
                            app.switch(View::Reports);
                            app.report.open_form(&view);
                        }
                        "chart" | "chart-data" | "chart-set" | "chart-edit" => {
                            app.switch(View::Charts);
                            app.open_test_chart(&view);
                        }
                        "admin" | "admin-member" | "admin-group" | "admin-key" | "admin-confirm" =>app.test_admin(&view),
                        "personal-key"=>{app.test_team("team");app.test_key_form();}
                        "join" | "team" | "team-publish" | "team-conflict" | "team-merge"
                        | "team-review" | "team-branches" | "team-branch-create" | "team-groups" | "team-order" | "team-add" => app.test_team(&view),
                        "print" | "print-grid" | "print-column" | "print-column-pair" | "print-portrait" | "print-printer" | "print-split" | "print-pair" | "print-pair-grid" => {
                            app.test_print(&view)
                        }
                        "passport" => {
                            let q = app.doc.model().unwrap().qualifier;
                            app.switch(View::Reports);
                            app.open_passport(q);
                        }
                        "style-arrow" | "style-role" => {
                            use tamus::{appearance::Appearance, hierarchy::BlockStyle};
                            let d = app.doc.page().unwrap();
                            let source = if view == "style-role" {
                                let b=d.blocks.iter().find(|b| b.dfds_role()).unwrap();
                                Appearance::Role{id:b.id,fields:BlockStyle::ALL,size:false}
                            } else {
                                Appearance::Arrow(d.arrows[0].id)
                            };
                            app.open_appearance(source);
                        }
                        "role" | "role-members" => {
                            if let Some(id) = app.doc.page().and_then(|d| d.blocks.iter().find(|b| b.dfds_role())).map(|b| b.id) {
                                app.doc.select(Some(Selection::Block(id)));
                                app.prefs.inspector = true;
                                app.prefs.tree = false;
                                if view == "role-members" {
                                    app.open_role_stream(id);
                                }
                            }
                        }
                        "dfds" => {
                            if let Some(b) = app
                                .doc
                                .page()
                                .and_then(|d| d.blocks.iter().find(|b| b.process()))
                            {
                                app.doc.select(Some(Selection::Block(b.id)));
                                app.prefs.inspector = true;
                                app.prefs.tree = false;
                            }
                        }
                        "help" => app.dialog=Some(Dialog::Help(guide::Guide::new(View::Diagram))),
                        "h2" => app.open_h2(),
                        "ramus-copy" => app.open_ramus_copy(),
                        "owners" => app.open_owners(),
                        "readers" => app.test_readers(),
                        "dates" => app.open_dates(Some(2)),
                        "decompose" => app.test_decompose(),
                        "process-list" => app.open_processes("Код\tПроцесс\n1\tПринять заказ\n2\tПроверить наличие\n3\tСобрать заказ\n4\tВыдать заказ".into()),
                        "module" => app.open_module(None),
                        "jssp" => app.open_jssp(None, false),
                        "pair" => app.test_pair(),
                        "issues" => app.checks.open = true,
                        "issues-sample" | "issues-all" => {
                            // Make two local mistakes in the demo without saving it.
                            app.edit_page("Проверка замечаний", |p| {
                                p.arrows
                                    .retain(|a| !matches!(a.b, End::Block(_, Side::Top, _)));
                                p.arrows[0].name.clear();
                            });
                            app.checks.open = true;
                            if view == "issues-all" {
                                app.switch(View::Issues);
                            }
                        }
                        "home-recent" => app.request(Request::Home),
                        "quick" => app.quick_open("план"),
                        "commands" => app.quick_open("> "),
                        "search" => app.test_search(),
                        "first-child" => {
                            let child = app.doc.model().and_then(|m| {
                                m.tree().into_iter().skip(1)
                                    .find(|n| m.pages.get(&n.id).is_some_and(Page::has_content))
                                    .map(|n| n.id)
                            }).expect("Для снимка нужен заполненный дочерний лист");
                            app.go(child, None);
                        }
                        "tabs" | "inner-tabs" => app.test_tabs(view=="inner-tabs"),
                        "trace" => app.test_trace(),
                        "join-arrows" => {
                            if let Some(page)=app.doc.page(){
                                app.doc.select_many(page.arrows.iter().take(3).map(|a|Selection::Arrow(a.id)).collect());
                                app.open_join();
                            }
                        }
                        "wrap-sheet" => app.open_wrap(),
                        "dock-tab"|"dock-float"|"dock-swapped"=>app.test_panel_mode(&view),
                        "project" | "paper" | "project-readers" => app.test_project_options(&view),
                        "settings" | "settings-block" | "settings-tables" | "settings-screen" | "settings-start" =>app.test_settings(&view),
                        "browser" | "browser-sheet" | "browser-index" =>app.test_browser(&view),
                        "preview-web" => app.open_preview(),
                        "images" => app.open_images(),
                        "templates" | "save-sheet" => app.test_templates(&view),
                        "stream-index" => app.open_register(),
                        "stream" => {
                            if let Some(id) = app.doc.page().and_then(|d| d.arrows.iter().find(|a| a.stream >= 0)).map(|a|a.id){
                                app.open_stream(id);
                            }
                        }
                        "versions" | "diff" => app.test_versions(view == "diff"),
                        "map" | "path" | "map-tree" => {
                            app.prefs.tree = view == "map-tree";
                            app.map_test(view == "path");
                        }
                        "stroke" => {
                            if let Some(a) = app.doc.page().and_then(|d| d.arrows.first()) {
                                app.doc.select(Some(Selection::Arrow(a.id)));
                                app.prefs.inspector = true;
                                app.prefs.tree = false;
                            }
                        }
                        "branch" => app.copy_dialog(app.doc.page_id()),
                        view@("catalog-exchange"|"catalog-incoming"|"catalog-preview")=>app.test_exchange(view),
                        "paste" => {
                            app.import_dialog(app.file.clone().unwrap(), None);
                        }
                        "model-table" => app.open_model_table(app.doc.page_id(), -1),
                        view@("matrices"|"matrix-delete")=>app.test_matrices(view=="matrix-delete"),
                        "matrix-labels"=>{app.switch(View::Matrix);app.open_matrix_labels(app.catalog.projection);}
                        view@("matrix-paste"|"matrix-headers")=>app.test_matrix_paste(view=="matrix-headers"),
                        "raci"=>{app.switch(View::Matrix);app.open_raci(app.catalog.projection);}
                        view@("matrix-axes"|"pair-axes")=>app.test_matrix_axes(view=="pair-axes"),
                        "matrix" => app.switch(View::Matrix),
                        "table-transfer"=>app.test_table_transfer(),
                        "catalog" => app.switch(View::Catalog),
                        "unlinked"=>app.test_unlinked(),
                        "cell-history"=>app.test_cell_history(false),
                        "cell-restore"=>app.test_cell_history(true),
                        "brush"=>{
                            let first=app.doc.page().and_then(|d|d.blocks.first()).map(|b|Selection::Block(b.id));
                            app.doc.select(first);
                            app.toggle_brush();
                        },
                        "catalog-names"=>app.test_names(),
                        "catalog-options"=>app.test_catalog_options(false),
                        "catalog-list"=>app.test_catalog_options(true),
                        view@("split-catalog"|"keep-catalog"|"join-catalog")=>app.test_catalog_transform(view=="keep-catalog"),
                        view@("empty-tables"|"empty-confirm")=>app.test_catalog_removal(view=="empty-confirm"),
                        view@("attributes"|"attribute-sharing")=>app.test_attribute_library(view),
                        view@("grouping"|"grouping-settings") => app.test_grouping(view),
                        view@("record"|"record-empty")=>app.test_record(view),
                        view@("description"|"description-source"|"description-preview"|"description-editor"|"description-compare")=>app.test_description(view),
                        "prices" => app.test_prices(),
                        "price-list" => app.test_price_list(false),
                        "price-periods" => app.test_price_list(true),
                        "import-workbook" | "workbook-selection" => app.test_import_workbook(&view),
                        "groups"|"group-move" =>app.test_groups(&view),
                        "icons"|"icons-default" =>app.test_icons(&view),
                        "combine" | "combine-preview" => app.test_combine(&view),
                        "relocate" | "relocate-preview" | "relocate-shared" => app.test_relocate(&view),
                        _ => {}
                    }
                }
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Не удалось открыть окно Tamus: {e}"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum View {
    Home,
    Diagram,
    Catalog,
    Matrix,
    Reports,
    Charts,
    Navigator,
    Versions,
    Issues,
    Chat,
    Search,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Tool {
    #[default]
    Select,
    Block(Id),
    Arrow,
    Leader,
    Note,
    Pan,
    Brush,
}

struct Editor {
    doc: Session,
    updater: update::Updater,
    chat: assistant::Chat,
    windows: companion::Windows,
    file: Option<PathBuf>,
    working: Option<tamus::working::WorkingCopy>,
    versions: versions::Browser,
    team: team::Desk,
    printing: print::Panel,
    preview: Option<preview::Active>,
    copy_worker: Option<std::thread::JoinHandle<()>>,
    view: View,
    canvas: Canvas,
    checks: checks::Sheet,
    owners: owners::Cache,
    tabs: tabs::Tabs,
    visited: navigation::History,
    map: navigator::State,
    clip: Option<(Fragment, String)>,
    pending_move: Option<PendingMove>,
    paste_offset: u32,
    prefs: Preferences,
    compact: bool,
    small_side: Option<bool>,
    dialog: Option<Dialog>,
    catalog: catalog::CatalogUi,
    report: reports::ReportUi,
    charts: charts::ChartUi,
    home_filter: String,
    tree_filter: String,
    tree_focus: Option<Id>,
    finder: find::Finder,
    flow: Option<flow::Flow>,
    folded: std::collections::BTreeSet<Id>,
    ordered: input::OrderedInput,
    last_save: Instant,
    saved_at: Option<(Instant, String)>,
    recovery: autosave::Recovery,
    quitting: bool,
    focus_name: bool,
    status: Option<(String, Instant)>,
    title: String,
    custom_frame: bool,
    #[cfg(target_os = "linux")]
    appearance: appearance::Monitor,
    after_save: Option<Request>,
}

impl Editor {
    fn new(prefs: Preferences) -> Self {
        Self {
            doc: Session::new(Project::empty(), true),
            updater: Default::default(),
            chat: assistant::Chat::restore(&prefs),
            windows: Default::default(),
            file: None,
            working: None,
            versions: Default::default(),
            team: Default::default(),
            printing: Default::default(),
            preview: None,
            copy_worker: None,
            view: View::Home,
            canvas: Canvas::default(),
            checks: Default::default(),
            owners: Default::default(),
            tabs: Default::default(),
            visited: Default::default(),
            map: Default::default(),
            clip: None,
            pending_move: None,
            paste_offset: 0,
            prefs,
            compact: false,
            small_side: None,
            dialog: None,
            catalog: Default::default(),
            report: Default::default(),
            charts: Default::default(),
            home_filter: String::new(),
            tree_filter: String::new(),
            tree_focus: None,
            finder: Default::default(),
            flow: None,
            folded: Default::default(),
            ordered: Default::default(),
            last_save: Instant::now(),
            saved_at: None,
            recovery: Default::default(),
            quitting: false,
            focus_name: false,
            status: None,
            title: String::new(),
            custom_frame: window::custom(),
            #[cfg(target_os = "linux")]
            appearance: Default::default(),
            after_save: None,
        }
    }
    fn notify(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), Instant::now()));
    }
    fn result<T>(&mut self, result: Result<T>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.dialog = Some(Dialog::Error(format!("{e:#}")));
                None
            }
        }
    }
    fn project(&self) -> &Project {
        self.doc.project()
    }
    fn edit<T>(
        &mut self,
        name: &'static str,
        action: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Option<T> {
        let r = self.doc.edit(name, action);
        self.result(r)
    }
    fn edit_page(&mut self, name: &'static str, action: impl FnOnce(&mut Page)) {
        let id = self.doc.page_id();
        self.edit(name, |p| {
            action(p.page_mut(id).context("Нет листа")?);
            Ok(())
        });
    }
    fn switch(&mut self, view: View) {
        if self.view != view {
            self.remember_location();
            if view == View::Navigator {
                self.begin_map();
            }
            self.tree_filter.clear();
            self.tree_focus = None;
        }
        self.canvas.stop();
        self.view = view;
        self.doc.end_group();
        if view == View::Catalog || view == View::Matrix {
            let r = self.doc.materialize();
            self.result(r);
            self.sync_catalog();
        }
    }
    fn go(&mut self, page: Id, sel: Option<Selection>) {
        self.go_tab(page, sel, false);
    }
    fn go_tab(&mut self, page: Id, sel: Option<Selection>, keep: bool) {
        if self.view == View::Diagram && self.doc.page_id() == page && self.doc.selected() != sel {
            self.remember_location();
        }
        if self.show_sheet(page, keep) {
            self.doc.select(sel);
            if let Some(target) = sel {
                self.canvas.locate(target);
            }
        }
    }
    fn reveal(&mut self, page: Id) {
        if let Some(root) = self.doc.model().map(|m| m.root) {
            self.reveal_folder(root);
        }
        if let Some(m) = self.doc.model() {
            let nodes = m.tree();
            let mut id = page;
            while let Some(node) = nodes.iter().find(|r| r.id == id) {
                self.folded.remove(&node.parent);
                if node.id == m.root {
                    break;
                }
                id = node.parent;
            }
        }
    }
    fn up(&mut self) {
        let page = self.doc.page_id();
        if let Some(node) = self
            .doc
            .model()
            .and_then(|m| m.tree().into_iter().find(|n| n.id == page))
            && node.parent >= 0
        {
            self.go(node.parent, Some(Selection::Block(page)));
        }
    }
    fn activate(&mut self) {
        if let Some(page) = self.doc.page()
            && let Some(Selection::Block(id)) = self.doc.selected()
            && page.block(id).is_some_and(|b| b.process())
        {
            self.descend(id, page.notation);
        } else {
            self.focus_name = true;
            self.open_properties();
        }
    }
    fn delete(&mut self) {
        if self.doc.selection().is_empty() {
            return;
        }
        if self.doc.selection().iter().any(|s|matches!(s,Selection::Block(id) if self.project().page(*id).is_some_and(Page::has_content))){
            self.dialog=Some(Dialog::DeleteTree);
        }else {let result=self.doc.remove();self.result(result);}
    }
    fn history(&mut self, redo: bool) {
        let label = if redo {
            self.doc.can_redo()
        } else {
            self.doc.can_undo()
        };
        if let Some(name) = label {
            let prev = self.doc.page_id();
            if redo {
                self.doc.redo();
            } else {
                self.doc.undo();
            }
            if self.doc.page_id() != prev {
                self.canvas.fit();
            }
            self.canvas.stop();
            if self.doc.page().is_none() && self.view == View::Diagram {
                self.switch(View::Catalog);
            }
            if matches!(self.view, View::Catalog | View::Matrix) {
                let r = self.doc.materialize();
                self.result(r);
            }
            // Keep the selected record in sight when a move changes its
            // classifier, including undo of creating the destination.
            if self.view == View::Catalog && self.catalog.nested.is_none() {
                let item = self.catalog.item;
                if let Some(q) = self.project().db.element(item).map(|row| row.qualifier())
                    && q != self.catalog.q
                    && self.project().catalogs().iter().any(|r| r.qualifier() == q)
                {
                    self.select_data_source(q);
                    self.catalog.item = item;
                    self.catalog.reveal_item = true;
                }
            }
            self.sync_catalog();
            self.notify(format!(
                "{} · {name}",
                if redo { "Повтор" } else { "Отмена" }
            ));
        }
    }
    fn keys(&mut self, ctx: &Context) {
        let empty_paste = self.ordered.released_paste(ctx);
        if self.dialog.is_some() {
            return;
        }
        let (mods, focused) = ctx.input(|i| {
            // A whole chord may land between two frames (e.g. while the
            // diagram is being re-rasterised). Use modifiers at key-down,
            // not the later state after Ctrl or Command was released.
            let mods = i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    pressed: true,
                    modifiers,
                    ..
                } => Some(*modifiers),
                egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => {
                    Some(egui::Modifiers::COMMAND)
                }
                _ => None,
            });
            (mods.unwrap_or(i.modifiers), i.focused)
        });
        if !focused {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Comma) && mods.command && !mods.shift && !mods.alt {
            self.open_settings();
            return;
        }
        if pressed(Key::F1) && mods.is_none() {
            self.dialog = Some(Dialog::Help(guide::Guide::new(self.view)));
            return;
        }
        if empty_paste && self.view == View::Diagram && !ctx.wants_keyboard_input() {
            self.paste();
            return;
        }
        if self.view != View::Home {
            for (forward, key, button) in [
                (false, Key::ArrowLeft, egui::PointerButton::Extra1),
                (true, Key::ArrowRight, egui::PointerButton::Extra2),
            ] {
                if (mods.alt && !ctx.wants_keyboard_input() && pressed(key))
                    || ctx.input(|i| i.pointer.button_pressed(button))
                {
                    self.navigate_history(forward);
                    return;
                }
            }
        }
        if mods.command {
            if mods.shift && pressed(Key::R) && !mods.alt && self.team.connected() {
                self.reload_shared(ctx);
                return;
            }
            if mods.shift && pressed(Key::J) {
                self.open_team();
                return;
            }
            if pressed(Key::O) {
                self.file_task(FileTask::Open);
                return;
            }
            if pressed(Key::N) {
                if mods.shift && self.view != View::Home {
                    self.open_table_window();
                } else {
                    self.dialog = Some(Dialog::model(true));
                }
                return;
            }
            if pressed(Key::L) {
                self.path_dialog(FileTask::Open);
                return;
            }
            if self.view == View::Home {
                return;
            }
            if self.view == View::Diagram {
                if pressed(Key::W) && self.tabs.len() > 1 {
                    self.close_tab(self.doc.page_id());
                    return;
                }
                if pressed(Key::Enter) && !ctx.wants_keyboard_input() {
                    if mods.shift {
                        self.open_as(tabs::Destination::Inner);
                    } else {
                        self.open_child_tab();
                    }
                    return;
                }
            }
            if pressed(Key::S) {
                self.save(mods.shift);
                return;
            }
            if mods.shift && pressed(Key::H) {
                self.open_versions();
                return;
            }
            if pressed(Key::K) {
                self.quick_open("");
                return;
            }
            if pressed(Key::F) {
                if self.handle_card_find() {
                    return;
                }
                if self.view == View::Reports && self.report.find_source() {
                    return;
                }
                self.open_search();
                return;
            }
            if pressed(Key::P) {
                if mods.shift
                    && self.view == View::Catalog
                    && self.catalog.nested.is_none()
                    && self
                        .project()
                        .catalogs()
                        .iter()
                        .any(|r| r.qualifier() == self.catalog.q)
                {
                    self.open_catalog_options(false);
                    return;
                }
                if self.view == View::Charts {
                    if self.charts.id > 0 {
                        self.export_chart("pdf", mods.shift);
                    }
                    return;
                }
                if self.view == View::Reports && self.report.id > 0 {
                    self.export_report("pdf", mods.shift);
                    return;
                }
                self.open_print();
                return;
            }
        }
        if ctx.wants_keyboard_input() || self.view == View::Home {
            return;
        }
        if mods.command && (pressed(Key::Z) || pressed(Key::Y)) {
            self.history(mods.shift || pressed(Key::Y));
            return;
        }
        if mods.is_none()
            && pressed(Key::F3)
            && self.view == View::Diagram
            && let Some(Selection::Block(id)) = self.doc.selected()
        {
            self.open_block_card(self.doc.page_id(), id);
            return;
        }
        if mods.is_none() && pressed(Key::F4) {
            if self.view == View::Navigator {
                if let Some(target) = self.map.place.object {
                    self.open_target(target, false);
                }
            } else {
                self.switch(View::Navigator);
            }
            return;
        }
        if matches!(self.view, View::Navigator | View::Versions) && pressed(Key::Escape) {
            self.navigate_history(false);
            return;
        }
        if self.view == View::Matrix {
            self.matrix_keys(ctx);
            return;
        }
        if self.view == View::Catalog {
            self.catalog_keys(ctx);
            return;
        }
        if self.view != View::Diagram {
            return;
        }
        if mods.command {
            if pressed(Key::A)
                && let Some(p) = self.doc.page()
            {
                self.doc.select_many(Selection::all(p));
            }
            if pressed(Key::C)
                || pressed(Key::X)
                || ctx.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))
                })
            {
                if pressed(Key::X)
                    || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Cut)))
                {
                    self.cut(ctx);
                } else {
                    self.copy(ctx);
                }
            }
            if let Some(text) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                })
            }) {
                if self.pending_move.is_some()
                    || self.clip.as_ref().is_some_and(|(_, label)| *label == text)
                {
                    self.paste();
                } else if !text.trim().is_empty() {
                    self.open_processes(text);
                }
            } else if pressed(Key::V) {
                self.paste();
            }
            if pressed(Key::D) {
                self.duplicate();
            }
            if pressed(Key::Num0) {
                self.canvas.fit();
            }
            if pressed(Key::Plus) || pressed(Key::Equals) {
                self.canvas.zoom(1.2);
            }
            if pressed(Key::Minus) {
                self.canvas.zoom(1. / 1.2);
            }
            return;
        }
        if mods.alt && !mods.shift && (pressed(Key::Num1) || pressed(Key::Num2)) {
            self.prefs.options.paper[0] = if pressed(Key::Num1) {
                0xffffeb
            } else {
                0xffffff
            };
            ctx.request_repaint();
            return;
        }
        if mods.alt && !mods.shift && pressed(Key::C) {
            self.center_connections(None);
            return;
        }
        if !mods.alt && !mods.shift && pressed(Key::F5) {
            self.reload_sheet();
            return;
        }
        if !mods.alt && pressed(Key::F8) {
            self.step_issue(mods.shift);
            return;
        }
        if pressed(Key::F6) {
            self.trace_selected();
            return;
        }
        if pressed(Key::Escape) {
            if self.canvas.tool == Tool::Brush {
                self.canvas.select_tool(Tool::Select);
                self.status = None;
                return;
            }
            if self.cancel_move() {
                return;
            }
            if self.flow.take().is_some() {
                return;
            }
            self.canvas.select_tool(Tool::Select);
            self.doc.select(None);
        }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.delete();
        }
        if pressed(Key::Enter) && self.doc.selected().is_some() {
            self.activate();
        }
        if pressed(Key::F2) {
            if self.doc.selected().is_none() {
                if let Some(m) = self.doc.model() {
                    self.dialog = Some(Dialog::Organize(organize::Form::Rename {
                        key: m.root,
                        name: m.name.clone(),
                    }));
                }
            } else {
                self.focus_name = true;
                self.open_properties();
            }
        }
        if pressed(Key::PageUp) || mods.alt && pressed(Key::ArrowUp) {
            self.up();
            return;
        }
        if !mods.alt {
            if pressed(self.prefs.grid_key()) {
                self.prefs.grid = !self.prefs.grid;
            }
            if pressed(Key::I) && !mods.shift {
                self.toggle_brush();
                return;
            }
            for (key, t, _, _) in self.prefs.tool_keys() {
                if pressed(key) {
                    self.canvas.select_tool(t);
                }
            }
        }
        let step = if mods.shift { 10. } else { 1. };
        if !self.doc.selection().is_empty() {
            for (k, x, y) in [
                (Key::ArrowUp, 0., -step),
                (Key::ArrowDown, 0., step),
                (Key::ArrowLeft, -step, 0.),
                (Key::ArrowRight, step, 0.),
            ] {
                if pressed(k) {
                    let result = self.doc.shift(Point::new(x, y), Some(1));
                    self.result(result);
                }
            }
        }
    }

    fn visible_sides(&self) -> (bool, bool) {
        if self.chat.docked && self.view == View::Diagram {
            return (!self.compact && self.prefs.tree, false);
        }
        if self.view == View::Versions {
            return (!self.versions.hidden, false);
        }
        if self.flow.is_some() && self.view == View::Diagram {
            return (!self.compact && self.prefs.tree, true);
        }
        if self.compact && self.view == View::Diagram {
            return match self.small_side {
                Some(false) => (true, false),
                Some(true) => (false, true),
                None => (false, false),
            };
        }
        (
            self.prefs.tree,
            self.prefs.inspector && self.view == View::Diagram,
        )
    }

    fn set_side(&mut self, properties: bool, show: bool) {
        if show && (properties || self.compact) {
            self.chat.docked = false;
        }
        if show {
            self.prefs.panels.bring_to_front(properties);
        }
        if self.view == View::Versions {
            if !properties {
                self.versions.hidden = !show;
            }
            return;
        }
        if properties || self.compact {
            self.flow = None;
        }
        if self.compact && self.view == View::Diagram {
            self.small_side = show.then_some(properties);
        } else if properties {
            self.prefs.inspector = show;
        } else {
            self.prefs.tree = show;
        }
    }

    /// Like IDEFPanel.RELOAD_SAVE, redraw the active function from the
    /// working project. File saves are a separate operation. Re-reading
    /// from disk here would silently drop edits and invalidate undo IDs.
    fn reload_sheet(&mut self) {
        if self.view != View::Diagram || self.doc.page().is_none() {
            return;
        }
        let result = self.doc.materialize();
        if self.result(result).is_none() {
            return;
        }
        self.doc.select(None);
        let camera = self.canvas.camera();
        self.canvas = Canvas::default();
        self.canvas.restore(camera);
        self.focus_name = false;
        self.flow = None;
        let open = self.checks.open;
        self.checks = Default::default();
        self.checks.open = open;
        self.checks.refresh(&self.doc);
        self.notify("Лист обновлён из текущего проекта");
    }

    fn open_properties(&mut self) {
        self.set_side(true, true);
    }
    fn frame(&mut self, ctx: &Context) {
        theme::activate(ctx, self.effective_dark(ctx));
        theme::screen_options(&self.prefs.options);
        let compact = ctx.screen_rect().width() < 1170.;
        if compact && !self.compact {
            self.small_side = if self.prefs.tree {
                Some(false)
            } else {
                self.prefs.inspector.then_some(true)
            };
        }
        self.compact = compact;
        self.poll_updates();
        self.poll_chat(ctx);
        self.check_team(ctx);
        if self
            .pending_move
            .as_ref()
            .is_some_and(|p| !p.current(&self.doc))
        {
            self.cancel_move();
        }
        let close = ctx.input(|i| i.viewport().close_requested()) && !self.quitting;
        let editing_elsewhere = self.windows.busy();
        if close && let Some(id) = editing_elsewhere {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
        } else if close && self.defer_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if close && self.doc.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request(Request::Quit);
        }
        if self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.dialog.is_none()
            && editing_elsewhere.is_none()
            && let Some(file) =
                ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()))
        {
            self.request(Request::Open(file));
        }
        if ctx.input(|i| {
            i.pointer.any_pressed()
                || i.keys_down.is_empty()
                    && i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key {
                                key: Key::ArrowDown
                                    | Key::ArrowUp
                                    | Key::ArrowLeft
                                    | Key::ArrowRight,
                                pressed: false,
                                ..
                            }
                        )
                    })
        }) {
            self.doc.end_group();
        }
        if editing_elsewhere.is_none() {
            self.keys(ctx);
        }
        self.refresh_flow();
        let title = if self.view == View::Home {
            "Tamus".to_owned()
        } else {
            format!(
                "{}{}  —  Tamus",
                if self.doc.dirty() { "• " } else { "" },
                self.display_name()
            )
        };
        if self.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        ctx.layer_painter(egui::LayerId::background()).rect_filled(
            ctx.screen_rect(),
            0.,
            palette().board,
        );
        if self.custom_frame {
            self.window_bar(ctx);
        }
        if self.view == View::Home {
            self.home(ctx);
        } else {
            self.workspace(ctx);
        }
        if let Some(owner) = editing_elsewhere {
            self.window_notice(ctx, owner);
        } else {
            self.show_dialog(ctx);
        }
        if self.custom_frame {
            self.window_edges(ctx);
        }
        self.other_windows(ctx);
        self.autosave(ctx);
        if self.view != View::Home && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                "file-target".into(),
            ));
            p.rect_filled(ctx.screen_rect(), 0., Color::from_black_alpha(150));
            p.text(
                ctx.screen_rect().center(),
                egui::Align2::CENTER_CENTER,
                "Отпустите файл, чтобы открыть проект",
                bold_font(23.),
                Color::WHITE,
            );
        }
    }
}
impl eframe::App for Editor {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        self.ordered.prepare(ctx, input);
        self.tab_shortcuts(ctx, input);
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.frame(ctx);
        if self.ordered.has_pending() {
            ctx.request_repaint();
        }
        #[cfg(feature = "screenshot")]
        if !self.quitting
            && let Some(path) = std::env::var_os("TAMUS_SCREENSHOT_TO")
        {
            let n = ctx.cumulative_frame_nr();
            if n == 3 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            if let Some(frame) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) {
                assert!(
                    frame.width() > 400
                        && frame.height() > 300
                        && frame.pixels.iter().any(|c| *c != frame.pixels[0]),
                    "Пустой кадр"
                );
                if std::env::var("TAMUS_TEST_DARK").as_deref() == Ok("1") {
                    assert!(ctx.style().visuals.dark_mode && palette().dark);
                }
                if cfg!(windows) {
                    assert!(self.custom_frame);
                }
                if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("issues-sample") {
                    assert!(
                        self.checks.open
                            && self
                                .doc
                                .model()
                                .unwrap()
                                .page_issues(self.doc.page_id())
                                .len()
                                >= 2
                    );
                }
                if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("join"
                        | "personal-key"
                        | "team-branches"
                        | "team-branch-create"
                        | "team"
                        | "team-publish"
                        | "team-groups"
                        | "team-conflict"
                        | "team-merge"
                        | "team-review"
                        | "team-order"
                        | "team-add")
                ) {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Team)),
                        "Не открылось окно совместной работы"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("admin" | "admin-member" | "admin-group" | "admin-key" | "admin-confirm")
                ) {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Admin(_))),
                        "Не открылась панель участников"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("print"
                        | "print-grid"
                        | "print-column"
                        | "print-column-pair"
                        | "print-portrait"
                        | "print-printer"
                        | "print-split"
                        | "print-pair"
                        | "print-pair-grid")
                ) {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Print)) && self.printing.has_preview(),
                        "Не открылся предпросмотр"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("module" | "jssp" | "passport")
                ) {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Script(_))),
                        "Не открылся редактор кода"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("matrices" | "matrix-delete")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::MatrixManager(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("catalog-exchange" | "catalog-incoming" | "catalog-preview")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Exchange(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("table-transfer") {
                    assert!(matches!(self.dialog, Some(Dialog::TableRows(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("brush") {
                    assert_eq!(self.canvas.tool, Tool::Brush);
                    assert!(self.doc.selected().is_some() && self.dialog.is_none());
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("cell-history" | "cell-restore")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::CellHistory(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("unlinked") {
                    assert!(matches!(self.dialog, Some(Dialog::Unlinked(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("matrix-labels") {
                    assert!(matches!(self.dialog, Some(Dialog::MatrixLabels(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("matrix-paste" | "matrix-headers")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::MatrixPaste(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("raci") {
                    assert!(matches!(self.dialog, Some(Dialog::Raci(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("pair") {
                    assert!(matches!(
                        self.dialog,
                        Some(Dialog::Levels(hierarchy::Action::Pair(_)))
                    ));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("help") {
                    assert!(matches!(self.dialog, Some(Dialog::Help(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("h2") {
                    assert!(matches!(self.dialog, Some(Dialog::H2(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("ramus-copy") {
                    assert!(matches!(self.dialog, Some(Dialog::RamusCopy(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("owners") {
                    assert!(matches!(self.dialog, Some(Dialog::Owners(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("readers") {
                    assert!(matches!(self.dialog, Some(Dialog::Readers(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("stream" | "role-members")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Stream(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("style-role" | "style-arrow")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Appearance(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("wrap-sheet") {
                    assert!(matches!(
                        self.dialog,
                        Some(Dialog::Levels(hierarchy::Action::Wrap { .. }))
                    ));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("join-arrows") {
                    assert!(matches!(self.dialog, Some(Dialog::JoinArrows(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("templates") {
                    assert!(matches!(self.dialog, Some(Dialog::Templates(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("save-sheet") {
                    assert!(matches!(self.dialog, Some(Dialog::SaveSheet(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("project" | "paper" | "project-readers")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::ProjectOptions(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("settings"
                        | "settings-block"
                        | "settings-tables"
                        | "settings-screen"
                        | "settings-start")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Settings(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("browser" | "browser-sheet" | "browser-index")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Browser(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("preview-web") {
                    assert!(matches!(self.dialog, Some(Dialog::Preview(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("images") {
                    assert!(matches!(self.dialog, Some(Dialog::Images(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("stream-index") {
                    assert!(matches!(self.dialog, Some(Dialog::StreamRegister(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("dates") {
                    assert!(matches!(self.dialog, Some(Dialog::Dates(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("decompose") {
                    assert!(matches!(self.dialog, Some(Dialog::Decompose(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("process-list") {
                    assert!(matches!(self.dialog, Some(Dialog::Processes(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("combine" | "combine-preview")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::CombineItems(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("relocate" | "relocate-preview" | "relocate-shared")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::RelocateItems(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("icons" | "icons-default")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::CatalogIcons(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("import-workbook" | "workbook-selection")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::ImportWorkbook(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("description"
                        | "description-source"
                        | "description-preview"
                        | "description-editor"
                        | "description-compare")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Description(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("record" | "record-empty")
                ) {
                    assert!(self.catalog.record_place().is_some());
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("prices") {
                    assert!(matches!(self.dialog, Some(Dialog::Prices(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("price-list" | "price-periods")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::PriceList(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("attributes" | "attribute-sharing")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Attributes(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("empty-tables" | "empty-confirm")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::RemoveCatalogs(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("split-catalog" | "keep-catalog" | "join-catalog")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::TransformCatalog(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("catalog-options" | "catalog-list")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::CatalogOptions(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("catalog-names") {
                    assert!(matches!(self.dialog, Some(Dialog::Names(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("grouping-settings") {
                    assert!(matches!(self.dialog, Some(Dialog::Grouping(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("group-move") {
                    assert!(matches!(self.dialog, Some(Dialog::CatalogGroup(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("chart-edit") {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Chart(_))),
                        "Не открылись параметры графика"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("branch" | "paste")
                ) {
                    assert!(
                        matches!(self.dialog, Some(Dialog::Transfer(_))),
                        "Не открылись параметры переноса"
                    );
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("report-rename" | "report-delete")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Report(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("console" | "debugger" | "debug-stack" | "debug-start")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Console(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("assistant"
                        | "assistant-review"
                        | "assistant-mcp"
                        | "assistant-settings"
                        | "assistant-empty")
                ) {
                    assert_eq!(self.view, View::Chat);
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("updates") {
                    assert!(matches!(self.dialog, Some(Dialog::Update)));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("new-model") {
                    assert!(matches!(
                        self.dialog,
                        Some(Dialog::Model { create: true, .. })
                    ));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("about") {
                    assert!(matches!(self.dialog, Some(Dialog::About)));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("report-table") {
                    assert!(matches!(self.dialog, Some(Dialog::ReportTable(_))));
                } else if std::env::var("TAMUS_TEST_VIEW").as_deref() == Ok("report-links") {
                    assert!(matches!(self.dialog, Some(Dialog::ReportLinks(_))));
                } else if matches!(
                    std::env::var("TAMUS_TEST_VIEW").as_deref(),
                    Ok("quick" | "commands")
                ) {
                    assert!(matches!(self.dialog, Some(Dialog::Quick)));
                } else {
                    assert!(self.dialog.is_none(), "Вместо проекта открыт диалог");
                }
                image::save_buffer(
                    path,
                    frame.as_raw(),
                    frame.width() as u32,
                    frame.height() as u32,
                    image::ColorType::Rgba8,
                )
                .expect("Не удалось сохранить снимок");
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                assert!(n < 240, "Нет ответа от графической подсистемы");
                ctx.request_repaint_after(Duration::from_millis(32));
            }
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.prefs.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    fn run(ctx: &Context, app: &mut Editor, events: Vec<Event>, mods: Modifiers) {
        let mut input = RawInput {
            predicted_dt: 0.11,
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1250., 780.))),
            events,
            modifiers: mods,
            focused: true,
            ..Default::default()
        };
        eframe::App::raw_input_hook(app, ctx, &mut input);
        let output = ctx.run(input, |ctx| app.frame(ctx));
        assert!(!output.shapes.is_empty());
    }
    fn key(ctx: &Context, app: &mut Editor, key: Key, mods: Modifiers) {
        for pressed in [true, false] {
            run(
                ctx,
                app,
                vec![Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: mods,
                }],
                mods,
            );
        }
    }
    #[test]
    fn calendar_keys_confirm_day_then_apply_one_undoable_change_to_the_project() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        let mut p = Project::demo();
        let q = p.add_catalog("Заявки").unwrap();
        let attr = p.add_column(q, "Срок", "Date", -1).unwrap();
        let item = p.add_item(q, -1, "Монтаж").unwrap();
        p.db.set_cell(item, attr, "2024-01-31").unwrap();
        let start = p.rsf().unwrap();
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.edit_cell(item, attr);
        let draft = |app: &Editor| match &app.dialog {
            Some(Dialog::Data(catalog::Form::Cell { text, .. })) => text.clone(),
            _ => panic!("Ожидается редактирование даты"),
        };
        let plain = Modifiers::NONE;
        for _ in 0..3 {
            run(&ctx, &mut app, vec![], plain);
        }
        assert_eq!(draft(&app), "31.01.2024");
        key(&ctx, &mut app, Key::ArrowDown, Modifiers::ALT);
        assert!(egui::Popup::is_any_open(&ctx));
        key(&ctx, &mut app, Key::PageDown, plain);
        key(&ctx, &mut app, Key::Escape, plain);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(draft(&app), "31.01.2024");
        key(&ctx, &mut app, Key::ArrowDown, Modifiers::ALT);
        assert!(egui::Popup::is_any_open(&ctx));
        key(&ctx, &mut app, Key::PageDown, plain);
        key(&ctx, &mut app, Key::Enter, plain);
        assert_eq!(draft(&app), "29.02.2024");
        assert_eq!(app.project().rsf().unwrap(), start);
        key(&ctx, &mut app, Key::Enter, plain);
        assert!(app.dialog.is_none());
        assert_eq!(app.project().db.cell(item, attr), "2024-02-29");
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), start);
        assert!(app.doc.redo());
        app.edit_cell(item, attr);
        if let Some(Dialog::Data(catalog::Form::Cell { text, .. })) = &mut app.dialog {
            *text = "29.02.2025".into();
        }
        key(&ctx, &mut app, Key::Enter, plain);
        assert_eq!(draft(&app), "29.02.2025");
        assert_eq!(app.project().db.cell(item, attr), "2024-02-29");
    }
    fn click(ctx: &Context, app: &mut Editor, pos: Pos2) {
        let modifiers = Modifiers::default();
        for pressed in [true, false] {
            run(
                ctx,
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers,
                    },
                ],
                modifiers,
            );
        }
    }

    #[test]
    fn ramus_keys_round_trip_without_replacing_shortcuts_or_touching_the_project() {
        let ctx = Context::default();
        theme::install(&ctx);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("preferences.json"), br#"{"grid":true}"#).unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        assert!(!app.prefs.ramus_keys);
        app.request(Request::Demo);
        let source = app.project().rsf().unwrap();
        for (ramus, keys, grid) in [
            (true, [Key::Z, Key::X, Key::C, Key::V, Key::B], Key::N),
            (false, [Key::V, Key::B, Key::A, Key::L, Key::T], Key::G),
        ] {
            app.set_ramus_keys(ramus);
            assert_eq!(Preferences::from_dir(dir.path().into()).ramus_keys, ramus);
            for (shortcut, paper) in [(Key::Num2, 0xffffff), (Key::Num1, 0xffffeb)] {
                key(&ctx, &mut app, shortcut, Modifiers::ALT);
                assert_eq!(app.prefs.options.paper[0], paper);
            }
            let before = app.prefs.grid;
            key(&ctx, &mut app, grid, Modifiers::NONE);
            assert_ne!(before, app.prefs.grid);
            for (k, t) in keys.into_iter().zip([
                Tool::Select,
                Tool::Block(3),
                Tool::Arrow,
                Tool::Leader,
                Tool::Note,
            ]) {
                key(&ctx, &mut app, k, Modifiers::NONE);
                assert_eq!(app.canvas.tool, t);
            }
            key(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
            assert_eq!(app.canvas.tool, Tool::Note);
            key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
            assert_eq!(app.canvas.tool, Tool::Select);
            key(&ctx, &mut app, Key::C, Modifiers::COMMAND);
            assert_eq!(app.canvas.tool, Tool::Select);
        }
        assert_eq!(source, app.project().rsf().unwrap());
        assert!(!app.doc.undo());
    }

    #[test]
    fn f1_guide_can_be_filtered_and_closed_without_touching_the_project() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        key(&ctx, &mut app, Key::F1, Modifiers::NONE);
        assert!(matches!(app.dialog, Some(Dialog::Help(_))));
        key(&ctx, &mut app, Key::F1, Modifiers::NONE);
        assert!(app.dialog.is_none());
        app.request(Request::Demo);
        let snapshot = app.doc.project().rsf().unwrap();
        key(&ctx, &mut app, Key::F1, Modifiers::NONE);
        run(
            &ctx,
            &mut app,
            vec![Event::Text("Ctrl+X".into())],
            Modifiers::NONE,
        );
        assert!(matches!(app.dialog, Some(Dialog::Help(_))));
        key(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
        key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.project().rsf().unwrap(), snapshot);
    }

    #[test]
    fn external_text_opens_a_list_preview_and_accepting_is_a_single_undo() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let page = app.doc.page().unwrap().blocks[0].id;
        app.go(page, None);
        let before = app.doc.page().unwrap().clone();
        app.doc.select(Some(Selection::Block(before.blocks[0].id)));
        app.copy(&ctx);
        run(
            &ctx,
            &mut app,
            vec![Event::Paste(
                "Номер\tПроцесс\r\n1\tСтарт\r\n2\tФиниш".into(),
            )],
            Modifiers::NONE,
        );
        assert!(matches!(app.dialog, Some(Dialog::Processes(_))));
        assert_eq!(app.doc.page(), Some(&before));
        key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.page(), Some(&before));
        run(
            &ctx,
            &mut app,
            vec![Event::Paste(
                "Номер\tПроцесс\r\n1\tСтарт\r\n2\tФиниш".into(),
            )],
            Modifiers::NONE,
        );
        key(&ctx, &mut app, Key::Enter, Modifiers::COMMAND);
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.selection().len(), 2);
        let page = app.doc.page().unwrap();
        assert_eq!(page.blocks.len(), 5);
        assert_eq!(page.blocks[3].name, "Старт");
        assert_eq!(page.blocks[4].name, "Финиш");
        assert!(app.doc.undo());
        assert_eq!(app.doc.page(), Some(&before));
    }

    #[test]
    fn paste_without_system_text_works_and_a_real_paste_is_not_doubled_on_key_release() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let page = app.doc.page().unwrap().blocks[0].id;
        app.go(page, None);
        let first = app.doc.page().unwrap().blocks[0].id;
        app.doc.select(Some(Selection::Block(first)));
        run(&ctx, &mut app, vec![Event::Copy], Modifiers::NONE);
        let release = Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        run(&ctx, &mut app, vec![release.clone()], Modifiers::NONE);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 4);
        run(
            &ctx,
            &mut app,
            vec![Event::Paste("Принять заказ".into())],
            Modifiers::NONE,
        );
        run(&ctx, &mut app, vec![release], Modifiers::NONE);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 5);
        key(&ctx, &mut app, Key::V, Modifiers::COMMAND);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 6);
    }

    #[test]
    fn cancel_cut_preserves_the_original_process_and_its_child_sheet() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let before = app.doc.project().rsf().unwrap();
        let process = app.doc.page().unwrap().blocks[0].id;
        app.doc.select(Some(Selection::Block(process)));
        run(&ctx, &mut app, vec![Event::Cut], Modifiers::NONE);
        assert!(app.pending_move.is_some() && app.dialog.is_none());
        assert_eq!(app.doc.project().rsf().unwrap(), before);
        key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(app.pending_move.is_none());
        assert_eq!(app.doc.project().rsf().unwrap(), before);
        assert!(app.doc.can_undo().is_none());
    }

    #[test]
    fn duplicate_without_a_selection_is_idle_and_does_not_replace_the_clipboard() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let page = app.doc.page().unwrap().blocks[0].id;
        app.go(page, None);
        let original = app.doc.page().unwrap().clone();
        let select = |i: usize| Some(Selection::Block(original.blocks[i].id));
        app.doc
            .select_many(vec![select(1).unwrap(), select(0).unwrap()]);
        assert_eq!(
            app.selection_text(),
            format!("{}\n{}", original.blocks[1].name, original.blocks[0].name)
        );
        app.doc.select(select(0));
        app.copy(&ctx);
        app.doc.select(None);
        let before = app.doc.revision();
        key(&ctx, &mut app, Key::D, Modifiers::COMMAND);
        assert_eq!(app.doc.revision(), before);
        app.doc.select(select(1));
        key(&ctx, &mut app, Key::D, Modifiers::COMMAND);
        assert_eq!(
            app.doc.page().unwrap().blocks.last().unwrap().name,
            original.blocks[1].name
        );
        app.paste();
        assert_eq!(
            app.doc.page().unwrap().blocks.last().unwrap().name,
            original.blocks[0].name
        );
        assert!(app.doc.undo() && app.doc.undo());
        assert_eq!(app.doc.page().unwrap(), &original);
    }

    #[test]
    fn a_short_undo_or_redo_chord_uses_the_modifiers_from_its_own_event() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.edit_page("Перемещение", |d| d.status = 2);
        for shift in [false, true] {
            let mods = Modifiers {
                command: true,
                shift,
                ..Modifiers::default()
            };
            let events = [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key: Key::Z,
                    physical_key: Some(Key::Z),
                    repeat: false,
                    pressed,
                    modifiers: mods,
                })
                .collect();
            run(&ctx, &mut app, events, Modifiers::default());
            assert_eq!(app.doc.dirty(), shift);
        }
    }

    #[test]
    fn cycle_findings_forward_and_back_and_cancel_an_assisted_connection() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.edit_page("Ошибки", |d| {
            d.arrows
                .retain(|a| !matches!(a.b, End::Block(_, Side::Top, _)));
            d.arrows[0].name.clear();
        });
        let original = app.doc.page().unwrap().clone();
        let block = Some(Selection::Block(original.blocks[0].id));
        let arrow = Some(Selection::Arrow(original.arrows[0].id));
        let before = app.doc.revision();
        let mods = Modifiers::default();
        for _ in 0..3 {
            run(&ctx, &mut app, vec![], mods);
        }
        for (shift, expected) in [
            (false, block),
            (false, arrow),
            (false, block),
            (true, arrow),
        ] {
            key(&ctx, &mut app, Key::F8, Modifiers { shift, ..mods });
            assert!(app.checks.open);
            assert_eq!(app.doc.selected(), expected);
        }
        let y = ctx.available_rect().bottom();
        click(&ctx, &mut app, pos2(1158., y + 61.));
        assert_eq!(app.canvas.tool, Tool::Arrow);
        assert_eq!(app.doc.selected(), block);
        key(&ctx, &mut app, Key::Escape, mods);
        assert_eq!(app.canvas.tool, Tool::Select);
        assert_eq!(app.doc.revision(), before);
        assert_eq!(app.doc.page(), Some(&original));
        click(&ctx, &mut app, pos2(1158., y + 90.));
        assert_eq!(app.doc.selected(), arrow);
        run(&ctx, &mut app, vec![Event::Text("Накладная".into())], mods);
        assert_eq!(app.doc.page().unwrap().arrows[0].name, "Накладная");
        assert!(app.doc.undo());
        assert_eq!(app.doc.page(), Some(&original));
    }

    #[test]
    fn bottom_check_badge_stays_visible_during_notifications_and_follows_objects() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let d = app.doc.page().unwrap();
        let (block, arrow) = (d.blocks[0].id, d.arrows[0].id);
        app.edit_page("Очистить названия", |p| {
            p.blocks[0].name.clear();
            p.arrows[0].name.clear();
        });
        app.notify("Промежуточное уведомление");
        let advance = |app: &mut Editor| {
            for _ in 0..3 {
                run(&ctx, app, vec![], Modifiers::default());
            }
        };
        advance(&mut app);
        let button = pos2(68., 764.);
        click(&ctx, &mut app, button);
        advance(&mut app);
        assert!(app.checks.open);
        let y = ctx.available_rect().bottom();
        click(&ctx, &mut app, pos2(197., y + 61.));
        assert_eq!(app.doc.selected(), Some(Selection::Block(block)));
        click(&ctx, &mut app, pos2(197., y + 90.));
        assert_eq!(app.doc.selected(), Some(Selection::Arrow(arrow)));
        click(&ctx, &mut app, button);
        assert!(!app.checks.open);
        assert!(app.doc.undo() && !app.doc.dirty());
    }

    #[test]
    fn small_home_shows_examples_without_navigation() {
        let mut app = Editor::new(Preferences::default());
        let mut window = test_window::Window::new(&mut app, vec2(820., 560.));
        for label in [
            "Создать проект",
            "Открыть файл",
            "Обработка заказа",
            "Служба поддержки",
            "Матрица ролей",
            "Стоимость тиража",
        ] {
            assert!(window.shows(label), "{label}");
        }
        window.accessible_button(&mut app, "Обработка заказа");
        assert_eq!(app.view, View::Diagram);
    }

    #[test]
    fn home_search_filters_files_but_keeps_examples_and_can_reset() {
        let mut app = Editor::new(Preferences::default());
        app.prefs.pinned.push("plan.tamus".into());
        app.prefs.recent.push("sample.rsf".into());
        app.home_filter = "SAMPLE".into();
        let mut window = test_window::Window::new(&mut app, vec2(820., 560.));
        assert!(window.shows("sample.rsf") && !window.shows("plan.tamus"));
        assert!(window.shows("Обработка заказа"));
        app.home_filter = "unknown".into();
        window.redraw(&mut app);
        assert!(window.shows("Проекты не найдены"));
        window.click(&mut app, "Сбросить поиск");
        window.redraw(&mut app);
        assert!(window.shows("Закреплённые") && window.shows("Недавние"));
        assert!(window.shows("plan.tamus") && window.shows("sample.rsf"));
    }

    #[test]
    fn starter_cards_open_editable_copies_in_the_right_view() {
        use tamus::templates::Example;
        for (ex, view) in [
            (Example::Order, View::Diagram),
            (Example::Helpdesk, View::Diagram),
            (Example::Team, View::Matrix),
            (Example::Cost, View::Charts),
        ] {
            let mut app = Editor::new(Preferences::default());
            let mut window = test_window::Window::new(&mut app, vec2(1280., 800.));
            window.accessible_button(&mut app, ex.title());
            assert_eq!(app.view, view, "{ex:?}");
            assert!(app.file.is_none() && !app.doc.dirty());
            match ex {
                Example::Order => {
                    assert_eq!(app.tabs.len(), 2);
                    assert_eq!(app.doc.page().unwrap().blocks.len(), 3);
                }
                Example::Helpdesk => assert_eq!(app.doc.page().unwrap().blocks.len(), 5),
                Example::Cost => assert!(app.charts.id > 0),
                Example::Team => assert_eq!(app.projections().len(), 1),
            }
            app.edit_page("Черновик", |d| d.status = 2);
            app.request(Request::Home);
            assert!(matches!(app.dialog, Some(Dialog::Confirm(Request::Home))));
        }
    }

    #[test]
    fn follow_order_to_receiver_exit_and_refresh_on_undo() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let root = app.doc.page().unwrap();
        let initial = root.id;
        let arrow = root.arrows.iter().find(|a| a.name == "Заказ").unwrap().id;
        let child = root.blocks[0].id;
        let receiver = app.project().page(child).unwrap().blocks[0].id;
        app.doc.select(Some(Selection::Arrow(arrow)));
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        let original = app.doc.revision();
        key(&ctx, &mut app, Key::F6, mods);
        let data = &app.flow.as_ref().unwrap().data;
        assert_eq!(data.sources[0].code, "A-0");
        assert_eq!(data.destinations[0].block, Some(receiver));
        assert_eq!(app.visible_sides(), (true, true));
        // First receiver in the fixed-size test viewport.
        click(&ctx, &mut app, pos2(1096., 348.));
        assert_eq!(app.doc.page_id(), child);
        assert_eq!(app.doc.selected(), Some(Selection::Block(receiver)));
        run(&ctx, &mut app, vec![], mods);
        assert!(
            app.flow
                .as_ref()
                .unwrap()
                .marks(child)
                .unwrap()
                .blocks
                .contains_key(&receiver)
        );
        assert_eq!(app.doc.revision(), original);
        app.edit_page("Исправить название", |d| {
            d.blocks[0].name = "Согласовать заказ".into()
        });
        run(&ctx, &mut app, vec![], mods);
        assert_eq!(
            app.flow.as_ref().unwrap().data.destinations[0].name,
            "Согласовать заказ"
        );
        assert!(app.doc.undo());
        run(&ctx, &mut app, vec![], mods);
        assert_eq!(
            app.flow.as_ref().unwrap().data.destinations[0].name,
            "Принять заказ"
        );
        app.navigate_history(false);
        assert_eq!(app.doc.page_id(), initial);
        key(&ctx, &mut app, Key::Escape, mods);
        assert!(app.flow.is_none());
        assert_eq!(app.doc.selected(), Some(Selection::Arrow(arrow)));
        key(&ctx, &mut app, Key::F6, mods);
        assert!(app.flow.is_some());
        app.doc.remove().unwrap();
        run(&ctx, &mut app, vec![], mods);
        assert!(app.flow.is_none());
    }
    #[test]
    fn history_shortcut_returns_to_the_same_sheet_without_saving() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Заказ.rsf");
        tamus::working::WorkingCopy::save_as_rsf(&file, &Project::demo()).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences {
            dir: Some(dir.path().into()),
            ..Default::default()
        });
        app.request(Request::Open(file.clone()));
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        let first = app.doc.page().unwrap().blocks[0].id;
        app.go(first, None);
        app.edit_page("Исправить", |d| {
            d.blocks[0].name = "Новая версия".into()
        });
        key(
            &ctx,
            &mut app,
            Key::H,
            Modifiers::COMMAND | Modifiers::SHIFT,
        );
        assert!(app.view == View::Versions);
        key(&ctx, &mut app, Key::Escape, mods);
        assert!(app.view == View::Diagram);
        assert_eq!(app.doc.page_id(), first);
        assert!(app.doc.dirty());
        assert_ne!(
            Project::open(&file).unwrap().page(first).unwrap().blocks[0].name,
            "Новая версия"
        );
        assert_eq!(app.doc.page().unwrap().blocks[0].name, "Новая версия");
    }

    #[test]
    fn print_shortcut_previews_without_modifying_or_submitting() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Example(tamus::templates::Example::Order));
        let page = app.doc.page_id();
        let before = app.doc.revision();
        run(&ctx, &mut app, vec![], Modifiers::default());
        key(&ctx, &mut app, Key::P, Modifiers::COMMAND);
        assert!(matches!(app.dialog, Some(Dialog::Print)));
        assert!(app.printing.has_preview() && !app.printing.busy());
        key(&ctx, &mut app, Key::Escape, Modifiers::default());
        assert!(app.dialog.is_none());
        assert_eq!((app.doc.page_id(), app.doc.revision()), (page, before));
    }

    #[test]
    fn quick_jump_keyboard_layout_commands_and_back() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Example(tamus::templates::Example::Order));
        let page = app.doc.page_id();
        let first = app.doc.page().unwrap().blocks[0].id;
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        let search = |app: &mut Editor, phrase: &str| {
            key(&ctx, app, Key::K, Modifiers::COMMAND);
            assert!(matches!(app.dialog, Some(Dialog::Quick)));
            run(&ctx, app, vec![Event::Text(phrase.into())], mods);
            key(&ctx, app, Key::Enter, mods);
            assert!(app.dialog.is_none(), "Не выполнен запрос {phrase}");
        };
        search(&mut app, "А1");
        assert_eq!(app.doc.selected(), Some(Selection::Block(first)));
        search(&mut app, "оператор");
        assert_eq!(app.view, View::Catalog);
        assert_eq!(app.project().db.label(app.catalog.item), "Оператор");
        key(&ctx, &mut app, Key::ArrowLeft, Modifiers::ALT);
        assert_eq!(app.doc.selected(), Some(Selection::Block(first)));
        assert_eq!(app.doc.page_id(), page);
        assert_eq!(app.view, View::Diagram);
        search(&mut app, "> отчеты");
        assert_eq!(app.view, View::Reports);
        assert!(!app.visited.can(true));
        search(&mut app, "pfrfp");
        assert!(matches!(app.doc.selected(), Some(Selection::Arrow(_))));
        key(&ctx, &mut app, Key::K, Modifiers::COMMAND);
        key(&ctx, &mut app, Key::Escape, mods);
        assert!(app.dialog.is_none());
        assert!(!app.doc.dirty());
    }

    #[test]
    fn reload_active_sheet_uses_current_work_keeps_camera_revision_undo_and_redo() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        run(&ctx, &mut app, vec![], Modifiers::NONE);
        let root = app.doc.page_id();
        let id = app.doc.page().unwrap().blocks[0].id;
        let original = app.doc.page().unwrap().blocks[0].name.clone();
        app.doc.select(Some(Selection::Block(id)));
        app.edit_page("Название", |d| {
            d.blocks[0].name = "Текущая правка".into()
        });
        app.canvas.zoom(1.35);
        app.checks.open = true;
        let scale = app.canvas.scale;
        let revision = app.doc.revision();
        let rsf = app.project().rsf().unwrap();
        key(&ctx, &mut app, Key::F5, Modifiers::NONE);
        assert!(app.dialog.is_none() && app.doc.selected().is_none());
        assert_eq!(app.canvas.scale, scale);
        assert!(app.checks.open && app.doc.dirty());
        assert_eq!(app.doc.page_id(), root);
        assert_eq!(app.doc.revision(), revision);
        assert_eq!(app.project().db.label(id), "Текущая правка");
        assert_eq!(rsf, app.project().rsf().unwrap());
        assert!(app.doc.undo() && !app.doc.dirty());
        app.reload_sheet();
        assert_eq!(app.doc.page().unwrap().blocks[0].name, original);
        assert!(app.doc.redo());
        assert_eq!(app.project().db.label(id), "Текущая правка");
    }

    #[test]
    fn diagram_names_enter_accepts_a_selected_title_and_shift_enter_wraps_it() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let page = app.doc.page().unwrap();
        let root = page.id;
        let block = page.blocks[0].id;
        let arrow = page.arrows[0].id;
        let plain = Modifiers::NONE;
        run(&ctx, &mut app, vec![], plain);
        for object in [Selection::Block(block), Selection::Arrow(arrow)] {
            app.doc.select(Some(object));
            key(&ctx, &mut app, Key::F2, plain);
            assert!(ctx.wants_keyboard_input());
            key(&ctx, &mut app, Key::Enter, plain);
            assert!(!ctx.wants_keyboard_input());
            assert!(!app.doc.dirty());
            assert_eq!(app.doc.page_id(), root);
            assert_eq!(app.doc.selected(), Some(object));
            key(&ctx, &mut app, Key::F2, plain);
            run(&ctx, &mut app, vec![Event::Text("Первый".into())], plain);
            key(&ctx, &mut app, Key::Enter, Modifiers::SHIFT);
            assert!(ctx.wants_keyboard_input());
            run(&ctx, &mut app, vec![Event::Text("Второй".into())], plain);
            key(&ctx, &mut app, Key::Enter, plain);
            assert!(!ctx.wants_keyboard_input());
            let p = app.doc.page().unwrap();
            let name = match object {
                Selection::Block(id) => &p.block(id).unwrap().name,
                Selection::Arrow(id) => &p.arrow(id).unwrap().name,
                _ => unreachable!(),
            };
            assert_eq!(name, "Первый\nВторой");
            key(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
            assert!(!app.doc.dirty());
        }
    }

    #[test]
    fn tab_arrows_shortcuts_return_focus_to_the_diagram() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let parent = app.doc.page_id();
        let child = app.doc.page().unwrap().blocks[0].id;
        assert!(app.show_sheet(child, true));
        run(&ctx, &mut app, vec![], Modifiers::NONE);
        for (page, mods) in [
            (parent, Modifiers::COMMAND),
            (child, Modifiers::COMMAND | Modifiers::SHIFT),
        ] {
            key(&ctx, &mut app, Key::Tab, mods);
            assert_eq!(app.doc.page_id(), page);
            assert!(!ctx.wants_keyboard_input());
            key(&ctx, &mut app, Key::A, Modifiers::NONE);
            assert_eq!(app.canvas.tool, Tool::Arrow);
        }
        key(&ctx, &mut app, Key::Tab, Modifiers::NONE);
        assert!(ctx.wants_keyboard_input());
        assert_eq!(app.doc.page_id(), child);
    }
    #[test]
    fn navigator_follows_a_card_and_restores_the_selected_process() {
        use tamus::search::Target;
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences {
            tree: false,
            ..Default::default()
        });
        app.request(Request::Example(tamus::templates::Example::Order));
        let page = app.doc.page_id();
        let process = &app.doc.page().unwrap().blocks[0];
        let block = process.id;
        let owner = process.owner;
        let object = Target::Block { page, block };
        app.doc.select(Some(Selection::Block(block)));
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        key(&ctx, &mut app, Key::F4, mods);
        assert_eq!(app.map.place.object, Some(object));
        assert_eq!(app.view, View::Navigator);
        // «Ответственный» is the top card to the right of the process.
        click(&ctx, &mut app, pos2(970., 391.));
        let selected = app.map.place.object;
        assert!(
            matches!(selected, Some(Target::Item{item,..}) if item==owner),
            "{selected:?}"
        );
        key(&ctx, &mut app, Key::F4, mods);
        assert_eq!(app.view, View::Catalog);
        assert_eq!(app.catalog.item, owner);
        key(&ctx, &mut app, Key::ArrowLeft, Modifiers::ALT);
        assert_eq!(app.view, View::Navigator);
        assert_eq!(app.map.place.object, selected);
        key(&ctx, &mut app, Key::ArrowLeft, Modifiers::ALT);
        assert_eq!(app.map.place.object, Some(object));
        key(&ctx, &mut app, Key::ArrowRight, Modifiers::ALT);
        assert_eq!(app.map.place.object, selected);
        key(&ctx, &mut app, Key::Escape, mods);
        key(&ctx, &mut app, Key::Escape, mods);
        assert_eq!(app.view, View::Diagram);
        assert_eq!(app.doc.selected(), Some(Selection::Block(block)));
        assert!(!app.doc.dirty());
    }

    #[test]
    fn full_search_refreshes_after_undo_and_navigates_results() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        app.edit_page("Исправление", |page| {
            page.blocks[0].name = "Уникальный объект".into()
        });
        key(&ctx, &mut app, Key::F, Modifiers::COMMAND);
        run(&ctx, &mut app, vec![Event::Text("уникальный".into())], mods);
        key(&ctx, &mut app, Key::Enter, mods);
        assert_ne!(app.view, View::Search);
        assert!(app.doc.undo());
        key(&ctx, &mut app, Key::F, Modifiers::COMMAND);
        key(&ctx, &mut app, Key::Enter, mods);
        assert_eq!(app.view, View::Search);
    }
    #[test]
    fn compact_diagram_keeps_large_window_preferences() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.prefs.tree = true;
        app.prefs.inspector = true;
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        assert_eq!(app.visible_sides(), (true, true));
        let compact = |app: &mut Editor| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1024., 768.))),
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.frame(ctx),
            );
        };
        compact(&mut app);
        assert_eq!(app.visible_sides(), (true, false));
        app.open_properties();
        compact(&mut app);
        assert_eq!(app.visible_sides(), (false, true));
        app.set_side(true, false);
        compact(&mut app);
        assert_eq!(app.visible_sides(), (false, false));
        run(&ctx, &mut app, vec![], mods);
        assert_eq!(app.visible_sides(), (true, true));
    }

    #[test]
    fn paste_into_decomposition_expands_the_preview_and_enter_stays_in_the_form() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        let mods = Modifiers::default();
        app.request(Request::Demo);
        let slice = app.doc.page().unwrap().blocks[0].id;
        let child = app.project().page(slice).unwrap().blocks[0].id;
        app.go(slice, Some(Selection::Block(child)));
        let dirty = app.doc.dirty();
        app.activate();
        run(&ctx, &mut app, vec![], mods);
        run(
            &ctx,
            &mut app,
            vec![Event::Paste(
                "Заказ\tСборка\r\nПроверка\tУпаковка\r\nДоставка\tОплата\n".into(),
            )],
            mods,
        );
        assert!(matches!(&app.dialog,Some(Dialog::Decompose(f)) if f.count==6));
        assert!(ctx.wants_keyboard_input());
        key(&ctx, &mut app, Key::Enter, mods);
        assert!(matches!(&app.dialog, Some(Dialog::Decompose(f)) if f.count==6));
        assert_eq!(app.doc.page_id(), slice);
        key(&ctx, &mut app, Key::Escape, mods);
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.dirty(), dirty);
        assert!(app.project().page(child).is_none_or(|d| !d.has_content()));
    }

    #[test]
    fn center_all_is_one_undo_retains_selection_and_skips_a_repeat() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let sheet = app.doc.page_id();
        let id = app.doc.page().unwrap().blocks[0].id;
        app.edit("Добавить стрелки", |p| {
            for n in [0.09, 0.12] {
                p.connect(
                    sheet,
                    End::Border(Side::Left, n),
                    End::Block(id, Side::Left, n),
                    "Заказ",
                )?;
            }
            Ok(())
        });
        app.doc.select(Some(Selection::Block(id)));
        let original = app.project().rsf().unwrap();
        run(&ctx, &mut app, vec![], Modifiers::NONE);
        key(&ctx, &mut app, Key::C, Modifiers::ALT);
        let centered = app.project().rsf().unwrap();
        assert_ne!(original, centered);
        assert_eq!(app.doc.selected(), Some(Selection::Block(id)));
        let rev = app.doc.revision();
        key(&ctx, &mut app, Key::C, Modifiers::ALT);
        assert_eq!(rev, app.doc.revision());
        key(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
        assert_eq!(app.project().rsf().unwrap(), original);
        key(&ctx, &mut app, Key::Y, Modifiers::COMMAND);
        assert_eq!(app.project().rsf().unwrap(), centered);
    }

    #[test]
    fn editor_keyboard_pointer_and_navigation() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::New("Демо".into(), Notation::Idef0));
        let root = app.doc.page_id();
        let mods = Modifiers::default();
        run(&ctx, &mut app, vec![], mods);
        key(&ctx, &mut app, Key::B, mods);
        assert_eq!(app.canvas.tool, Tool::Block(3));
        click(&ctx, &mut app, pos2(600., 405.));
        assert_eq!(app.doc.page().unwrap().blocks.len(), 1);
        run(&ctx, &mut app, vec![], mods);
        run(
            &ctx,
            &mut app,
            vec![Event::Text("Собрать заказ".into())],
            mods,
        );
        let block = &app.doc.page().unwrap().blocks[0];
        let id = block.id;
        assert_eq!(block.name, "Собрать заказ");
        click(&ctx, &mut app, pos2(600., 405.));
        assert_eq!(app.doc.page_id(), root);
        key(&ctx, &mut app, Key::Enter, mods);
        assert!(matches!(app.dialog, Some(Dialog::Decompose(_))));
        assert_eq!(app.doc.page_id(), root);
        key(&ctx, &mut app, Key::Enter, mods);
        assert_eq!(app.doc.page_id(), id);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 4);
        key(&ctx, &mut app, Key::PageUp, mods);
        assert_eq!(app.doc.page_id(), root);
        key(&ctx, &mut app, Key::A, mods);
        click(&ctx, &mut app, pos2(387., 405.));
        click(&ctx, &mut app, pos2(541., 405.));
        assert_eq!(app.doc.page().unwrap().arrows.len(), 1);
        assert_eq!(app.doc.page().unwrap().arrows[0].b.block(), Some(id));
        click(&ctx, &mut app, pos2(680., 550.));
        assert!(
            !ctx.wants_keyboard_input(),
            "Фокус остался после щелчка по холсту"
        );
        assert_eq!(app.doc.can_undo(), Some("Новая стрелка"));
        key(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
        assert!(
            app.doc.page().unwrap().arrows.is_empty(),
            "Последняя операция {:?}, возврат {:?}",
            app.doc.can_undo(),
            app.doc.can_redo()
        );
        key(&ctx, &mut app, Key::Y, Modifiers::COMMAND);
        assert_eq!(app.doc.page().unwrap().arrows.len(), 1);
        for view in [
            View::Catalog,
            View::Matrix,
            View::Reports,
            View::Charts,
            View::Search,
            View::Chat,
            View::Issues,
            View::Diagram,
        ] {
            app.switch(view);
            run(&ctx, &mut app, vec![], mods);
        }
    }
}
