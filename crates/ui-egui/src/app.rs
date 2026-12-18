//! Main RackCraft application shell and interaction logic.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Key, Modifiers, PointerButton, Pos2, Rect, RichText,
    Sense, Stroke, pos2, vec2,
};
use rackcraft_engine::{
    Connector, ConnectorEnd, ConnectorId, Document, DrawPath, History, Item, ItemId,
    MIN_ITEM_SIZE_MM, Point, ProjectFields, Rect as DocRect, ResizeHandle, Routing, Size, SnapKind,
    SnapResult, SnapSettings, snap_item,
};
use rackcraft_io::{RecentFiles, RecoverySnapshot, StencilLibrary};

use crate::browser::{self, BrowserState, StencilKey};
use crate::{canvas, inspector, inventory, theme};

/// Startup options.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// Open the built-in sample rack immediately.
    pub sample: bool,
    /// Open a `.json` project on startup.
    pub open: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info,
    Success,
    Error,
}

struct Status {
    text: String,
    tone: Tone,
}

impl Status {
    fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Info,
        }
    }

    fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Success,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Error,
        }
    }
}

struct ItemDrag {
    id: ItemId,
    start_pointer: Pos2,
    start_position: Point,
    current: Point,
    snap: Option<SnapResult>,
    moved: bool,
}

struct ResizeDrag {
    id: ItemId,
    handle: ResizeHandle,
    start_pointer: Pos2,
    start_bounds: DocRect,
    current_bounds: DocRect,
}

struct RecoveryPrompt {
    document: Document,
    project_path: Option<PathBuf>,
    saved_at_unix: u64,
}

const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingAction {
    New,
    Open,
    OpenPath(PathBuf),
    Sample,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolMode {
    Select,
    Connector,
}

#[derive(Debug, Clone, PartialEq)]
enum UiAction {
    New,
    Open,
    OpenRecent(PathBuf),
    Save,
    SaveAs,
    Import,
    Sample,
    ToolSelect,
    ToolConnector,
    Undo,
    Redo,
    Inventory,
    ExportExcel,
    ExportPdf,
    Fit,
    Help,
    DeleteSelected,
    DuplicateSelected,
    Copy,
    Paste,
    Nudge(f64, f64),
    ToggleGrid,
    ToggleSnap,
    ToggleLabels,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Escape,
}

/// The eframe application.
pub struct RackCraftApp {
    history: History,
    libraries: Vec<StencilLibrary>,
    library_dir: Option<PathBuf>,
    browser: BrowserState,
    emf_cache: HashMap<StencilKey, Vec<DrawPath>>,
    view: canvas::View,
    tool_mode: ToolMode,
    selection: Option<ItemId>,
    selected_connector: Option<ConnectorId>,
    hovered: Option<ItemId>,
    hovered_connector: Option<ConnectorId>,
    pending_connection: Option<ConnectorEnd>,
    item_drag: Option<ItemDrag>,
    resize_drag: Option<ResizeDrag>,
    clipboard: Option<Item>,
    paste_count: u32,
    show_labels: bool,
    snap_enabled: bool,
    form: Option<inspector::InspectorForm>,
    connector_form: Option<inspector::ConnectorForm>,
    project_path: Option<PathBuf>,
    status: Status,
    show_inventory: bool,
    show_help: bool,
    error_dialog: Option<String>,
    confirm: Option<PendingAction>,
    canvas_rect: Option<Rect>,
    drop_queue: Option<(StencilKey, Pos2)>,
    last_title: String,
    config_dir: Option<PathBuf>,
    recent: RecentFiles,
    recovery_prompt: Option<RecoveryPrompt>,
    last_autosave: Instant,
    last_autosaved_revision: Option<u64>,
    quit_confirmed: bool,
}

impl RackCraftApp {
    /// Build the app from an eframe creation context.
    #[must_use]
    pub fn new(cc: &eframe::CreationContext<'_>, options: RunOptions) -> Self {
        theme::apply(&cc.egui_ctx);
        let bundled = rackcraft_io::load_bundled_stencils();
        let mut startup_error = bundled.errors.first().cloned();
        let library_dir = rackcraft_io::user_library_dir();
        let config_dir = rackcraft_io::user_data_dir();
        let mut libraries = bundled.libraries;
        let mut saved_count = 0;
        if let Some(dir) = &library_dir {
            let (count, errors) = merge_saved_libraries(&mut libraries, dir);
            saved_count = count;
            if !errors.is_empty() {
                let message = format!(
                    "Some saved stencil libraries could not be loaded:\n\n{}",
                    errors.join("\n\n")
                );
                startup_error = Some(match startup_error {
                    Some(existing) => format!("{existing}\n\n{message}"),
                    None => message,
                });
            }
        }

        let mut recent = config_dir
            .as_deref()
            .map(RecentFiles::load)
            .unwrap_or_default();
        let mut recent_changed = false;
        let mut recovery_prompt = None;
        if let Some(dir) = &config_dir {
            match rackcraft_io::load_recovery(dir) {
                Ok(Some(snapshot)) => match snapshot.document() {
                    Ok(document) => {
                        recovery_prompt = Some(RecoveryPrompt {
                            document,
                            project_path: snapshot.project_path,
                            saved_at_unix: snapshot.saved_at_unix,
                        });
                    }
                    Err(err) => {
                        append_startup_error(
                            &mut startup_error,
                            format!("A recovery copy could not be restored:\n\n{err}"),
                        );
                    }
                },
                Ok(None) => {}
                Err(err) => {
                    append_startup_error(
                        &mut startup_error,
                        format!("A recovery copy could not be read:\n\n{err}"),
                    );
                }
            }
        }

        let mut project_path = None;
        let document = if let Some(path) = &options.open {
            match rackcraft_io::load_project(path) {
                Ok(document) => {
                    project_path = Some(path.clone());
                    recent_changed = recent.record(path);
                    document
                }
                Err(err) => {
                    append_startup_error(
                        &mut startup_error,
                        format!("Could not open {} on startup:\n\n{err}", path.display()),
                    );
                    Document::new("Untitled rack")
                }
            }
        } else if options.sample {
            rackcraft_engine::sample::document()
        } else {
            Document::new("Untitled rack")
        };
        if recent_changed && let Some(dir) = &config_dir {
            let _ = recent.save(dir);
        }
        let master_count: usize = libraries.iter().map(|library| library.masters.len()).sum();
        let library_count = libraries.len();
        let status = if project_path.is_some() {
            Status::success(format!(
                "Opened {} · {} items",
                project_path
                    .as_ref()
                    .map_or_else(String::new, |path| display_path(path)),
                document.items.len()
            ))
        } else if options.sample {
            Status::success(format!(
                "Sample loaded · {} items · {} stencils ready",
                document.items.len(),
                master_count
            ))
        } else if saved_count > 0 {
            Status::info(format!(
                "Ready · {master_count} stencils in {library_count} libraries ({saved_count} saved)"
            ))
        } else {
            Status::info(format!(
                "Ready · {master_count} stencils in {library_count} libraries"
            ))
        };
        let error_dialog = startup_error;
        Self {
            history: History::new(document),
            libraries,
            library_dir,
            browser: BrowserState::default(),
            emf_cache: HashMap::new(),
            view: canvas::View::default(),
            tool_mode: ToolMode::Select,
            selection: None,
            selected_connector: None,
            hovered: None,
            hovered_connector: None,
            pending_connection: None,
            item_drag: None,
            resize_drag: None,
            clipboard: None,
            paste_count: 0,
            show_labels: false,
            snap_enabled: true,
            form: None,
            connector_form: None,
            project_path,
            status,
            show_inventory: false,
            show_help: false,
            error_dialog,
            confirm: None,
            canvas_rect: None,
            drop_queue: None,
            last_title: String::new(),
            config_dir,
            recent,
            recovery_prompt,
            last_autosave: Instant::now(),
            last_autosaved_revision: None,
            quit_confirmed: false,
        }
    }

    fn select(&mut self, id: Option<ItemId>) {
        if self.selection != id || self.selected_connector.is_some() {
            self.form = None;
            self.connector_form = None;
        }
        self.selection = id;
        self.selected_connector = None;
    }

    fn select_connector(&mut self, id: Option<ConnectorId>) {
        if self.selected_connector != id || self.selection.is_some() {
            self.form = None;
            self.connector_form = None;
        }
        self.selected_connector = id;
        self.selection = None;
        self.pending_connection = None;
    }

    fn set_tool_mode(&mut self, mode: ToolMode) {
        if self.tool_mode != mode {
            self.pending_connection = None;
        }
        self.tool_mode = mode;
        self.item_drag = None;
        self.resize_drag = None;
        self.hovered_connector = None;
        if mode == ToolMode::Connector {
            self.browser.armed = None;
            self.browser.dragging = None;
            self.hovered = None;
        }
    }

    fn reset_session(&mut self) {
        self.selection = None;
        self.selected_connector = None;
        self.hovered = None;
        self.hovered_connector = None;
        self.pending_connection = None;
        self.form = None;
        self.connector_form = None;
        self.item_drag = None;
        self.resize_drag = None;
        self.tool_mode = ToolMode::Select;
        self.browser.armed = None;
        self.browser.dragging = None;
        self.drop_queue = None;
        self.show_inventory = false;
        self.view.initialized = false;
    }

    fn perform(&mut self, action: PendingAction) {
        match action {
            PendingAction::New => {
                self.history.replace(Document::new("Untitled rack"));
                self.project_path = None;
                self.clear_recovery_file();
                self.reset_session();
                self.status = Status::info("New document");
            }
            PendingAction::Open => self.open_project(),
            PendingAction::OpenPath(path) => self.open_project_path(&path),
            PendingAction::Sample => {
                self.history.replace(rackcraft_engine::sample::document());
                self.project_path = None;
                self.clear_recovery_file();
                self.reset_session();
                self.status = Status::success(format!(
                    "Sample loaded · {} items · ready to edit",
                    self.history.document().items.len()
                ));
            }
            PendingAction::Quit => {}
        }
    }

    fn request(&mut self, action: PendingAction) {
        if self.history.is_dirty() {
            self.confirm = Some(action);
        } else {
            self.perform(action);
        }
    }

    fn handle_ui_action(&mut self, action: UiAction) {
        match action {
            UiAction::New => self.request(PendingAction::New),
            UiAction::Open => self.request(PendingAction::Open),
            UiAction::OpenRecent(path) => self.request(PendingAction::OpenPath(path)),
            UiAction::Save => {
                self.save_project(false);
            }
            UiAction::SaveAs => {
                self.save_project(true);
            }
            UiAction::Import => self.import_stencil(),
            UiAction::Sample => self.request(PendingAction::Sample),
            UiAction::ToolSelect => self.set_tool_mode(ToolMode::Select),
            UiAction::ToolConnector => self.set_tool_mode(ToolMode::Connector),
            UiAction::Undo => {
                if self.history.undo() {
                    self.after_history_change();
                    self.status = Status::info("Undo");
                }
            }
            UiAction::Redo => {
                if self.history.redo() {
                    self.after_history_change();
                    self.status = Status::info("Redo");
                }
            }
            UiAction::Inventory => {
                self.show_inventory = !self.show_inventory;
            }
            UiAction::ExportExcel => self.export_inventory(false),
            UiAction::ExportPdf => self.export_pdf(),
            UiAction::Fit => {
                self.view.initialized = false;
                self.status = Status::info("Content fitted to window");
            }
            UiAction::Help => {
                self.show_help = !self.show_help;
            }
            UiAction::DeleteSelected => self.delete_selected(),
            UiAction::DuplicateSelected => self.duplicate_selected(),
            UiAction::Copy => self.copy_selected(),
            UiAction::Paste => self.paste_clipboard(),
            UiAction::Nudge(dx, dy) => self.nudge_selected(dx, dy),
            UiAction::ToggleGrid => {
                let mut shown = false;
                self.history.apply(|doc| {
                    doc.canvas.show_grid = !doc.canvas.show_grid;
                    shown = doc.canvas.show_grid;
                });
                self.status = Status::info(if shown { "Grid shown" } else { "Grid hidden" });
            }
            UiAction::ToggleSnap => {
                self.snap_enabled = !self.snap_enabled;
                self.status = Status::info(if self.snap_enabled {
                    "Magnetic snapping enabled"
                } else {
                    "Magnetic snapping disabled"
                });
            }
            UiAction::ToggleLabels => {
                self.show_labels = !self.show_labels;
                self.status = Status::info(if self.show_labels {
                    "All item labels shown"
                } else {
                    "Labels shown for selected items and racks"
                });
            }
            UiAction::ZoomIn => self.zoom_canvas(1.25),
            UiAction::ZoomOut => self.zoom_canvas(0.8),
            UiAction::ZoomReset => {
                if let Some(rect) = self.canvas_rect {
                    self.view.reset_zoom(rect);
                    self.status = Status::info("Zoom 100%");
                }
            }
            UiAction::Escape => {
                if self.pending_connection.take().is_some() {
                    self.status = Status::info("Connector cancelled");
                } else if self.browser.armed.is_some() || self.browser.dragging.is_some() {
                    self.browser.armed = None;
                    self.browser.dragging = None;
                    self.status = Status::info("Placement cancelled");
                } else if self.resize_drag.take().is_some() {
                    self.status = Status::info("Resize cancelled");
                } else if self.item_drag.take().is_some() {
                    self.status = Status::info("Move cancelled");
                } else if self.drop_queue.take().is_some() {
                    self.status = Status::info("Drop cancelled");
                } else if self.selection.is_some() {
                    self.select(None);
                } else if self.show_inventory {
                    self.show_inventory = false;
                } else if self.show_help {
                    self.show_help = false;
                }
            }
        }
    }

    fn after_history_change(&mut self) {
        self.form = None;
        self.connector_form = None;
        self.item_drag = None;
        self.resize_drag = None;
        self.pending_connection = None;
        if self
            .selection
            .is_some_and(|id| self.history.document().item(id).is_none())
        {
            self.selection = None;
        }
        if self
            .selected_connector
            .is_some_and(|id| self.history.document().connector(id).is_none())
        {
            self.selected_connector = None;
        }
    }

    fn clear_recovery_file(&mut self) {
        if let Some(dir) = &self.config_dir
            && let Err(err) = rackcraft_io::clear_recovery(dir)
        {
            self.status = Status::error(format!("Could not clear recovery journal: {err}"));
        }
        self.recovery_prompt = None;
        self.last_autosaved_revision = None;
        self.last_autosave = Instant::now();
    }

    fn remember_recent(&mut self, path: &Path) {
        if self.recent.record(path)
            && let Some(dir) = &self.config_dir
            && let Err(err) = self.recent.save(dir)
        {
            self.status = Status::error(format!("Could not update recent files: {err}"));
        }
    }

    fn autosave(&mut self) {
        if self.recovery_prompt.is_some() || !self.history.is_dirty() {
            return;
        }
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let revision = self.history.revision();
        if self.last_autosaved_revision == Some(revision) {
            return;
        }
        if self.last_autosave.elapsed() < AUTOSAVE_INTERVAL {
            return;
        }
        self.last_autosave = Instant::now();
        let snapshot = match RecoverySnapshot::capture(
            self.history.document(),
            self.project_path.as_deref(),
            rackcraft_io::unix_timestamp(),
        ) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                self.status = Status::error(format!("Recovery autosave failed: {err}"));
                return;
            }
        };
        match rackcraft_io::write_recovery(&dir, &snapshot) {
            Ok(()) => {
                self.last_autosaved_revision = Some(revision);
            }
            Err(err) => {
                self.status = Status::error(format!("Recovery autosave failed: {err}"));
            }
        }
    }

    fn zoom_canvas(&mut self, factor: f32) {
        if let Some(rect) = self.canvas_rect {
            self.view.zoom_at_center(rect, factor);
            self.status = Status::info(format!("Zoom {}%", self.view.zoom_percent()));
        }
    }

    fn copy_selected(&mut self) {
        let Some(id) = self.selection else {
            return;
        };
        let Some(item) = self.history.document().item(id).cloned() else {
            return;
        };
        let name = item.name.clone();
        self.clipboard = Some(item);
        self.paste_count = 0;
        self.status = Status::success(format!("Copied {name}"));
    }

    fn paste_clipboard(&mut self) {
        let Some(source) = self.clipboard.clone() else {
            self.status = Status::info("Clipboard is empty");
            return;
        };
        let mut item = source;
        let offset = 20.0 * f64::from(self.paste_count.saturating_add(1).min(20));
        item.id = 0;
        item.position = item.position.translated(offset, offset);
        item.locked = false;
        item.z_index = 0;
        let name = item.name.clone();
        let mut new_id = None;
        self.history.apply(|doc| {
            new_id = Some(doc.add_item(item));
        });
        if let Some(id) = new_id {
            self.paste_count = self.paste_count.saturating_add(1).min(20);
            self.select(Some(id));
            self.status = Status::success(format!("Pasted {name}"));
        }
    }

    fn nudge_selected(&mut self, dx: f64, dy: f64) {
        let Some(id) = self.selection else {
            return;
        };
        if self
            .history
            .document()
            .item(id)
            .is_some_and(|item| item.locked)
        {
            self.status = Status::info("Item is locked · unlock it in the inspector");
            return;
        }
        let mut changed = false;
        self.history.apply(|doc| {
            changed = doc.move_item(id, dx, dy);
        });
        if changed {
            self.form = None;
            let step = dx.abs().max(dy.abs());
            self.status = Status::info(format!("Nudged {step:.0} mm"));
        }
    }

    fn save_project(&mut self, force_dialog: bool) -> bool {
        let document = self.history.document().clone();
        let path = if !force_dialog {
            self.project_path.clone()
        } else {
            None
        };
        let path = path.or_else(|| {
            let default_name = format!("{}.json", sanitize_file_stem(&document.name));
            rfd::FileDialog::new()
                .add_filter("RackCraft project", &["json"])
                .set_file_name(default_name)
                .save_file()
                .map(|path| with_extension(path, "json"))
        });
        let Some(path) = path else {
            return false;
        };
        match rackcraft_io::save_project(&path, &document) {
            Ok(()) => {
                self.project_path = Some(path.clone());
                self.history.mark_saved();
                self.clear_recovery_file();
                self.status = Status::success(format!("Saved {}", display_path(&path)));
                self.remember_recent(&path);
                true
            }
            Err(err) => {
                self.status = Status::error("Could not save project");
                self.error_dialog = Some(format!("Could not write {}:\n\n{err}", path.display()));
                false
            }
        }
    }

    fn open_project(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("RackCraft project", &["json"])
            .pick_file()
        else {
            return;
        };
        self.open_project_path(&path);
    }

    fn open_project_path(&mut self, path: &Path) {
        match rackcraft_io::load_project(path) {
            Ok(document) => {
                let item_count = document.items.len();
                self.history.replace(document);
                self.project_path = Some(path.to_path_buf());
                self.clear_recovery_file();
                self.reset_session();
                self.status = Status::success(format!(
                    "Opened {} · {item_count} items",
                    display_path(path)
                ));
                self.remember_recent(path);
            }
            Err(err) => {
                self.status = Status::error("Could not open project");
                self.error_dialog = Some(format!("Could not open {}:\n\n{err}", path.display()));
                if !path.exists()
                    && self.recent.remove(path)
                    && let Some(dir) = &self.config_dir
                    && let Err(save_err) = self.recent.save(dir)
                {
                    self.error_dialog = Some(format!(
                        "Could not open {}.\n\n{err}\n\nCould not update recent files: {save_err}",
                        path.display()
                    ));
                }
            }
        }
    }

    fn import_stencil(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Visio stencil or ZIP archive", &["vssx", "vss", "zip"])
            .pick_file()
        else {
            return;
        };
        match rackcraft_io::load_stencil_file(&path) {
            Ok(mut library) => {
                let mut notices = library.warnings.clone();
                let mut saved = false;
                if let Some(dir) = &self.library_dir {
                    match rackcraft_io::persist_stencil(&path, dir) {
                        Ok(persisted) => {
                            let stored_source = persisted.path.display().to_string();
                            if self.libraries.iter().any(|existing| {
                                existing.source.as_deref() == Some(stored_source.as_str())
                            }) {
                                self.status = Status::info(format!(
                                    "{} is already in your stencil library",
                                    library.name
                                ));
                                return;
                            }
                            library.source = Some(stored_source);
                            if let Some(stem) = persisted
                                .path
                                .file_stem()
                                .and_then(std::ffi::OsStr::to_str)
                                .filter(|stem| !stem.is_empty())
                            {
                                library.name = stem.to_owned();
                            }
                            saved = true;
                        }
                        Err(err) => notices.push(format!(
                            "The stencil works for this session but could not be saved to your library folder:\n{err}"
                        )),
                    }
                } else {
                    notices.push(
                        "The stencil works for this session but no user library folder is available to save it."
                            .to_owned(),
                    );
                }
                let base_name = library.name.clone();
                let unique = rackcraft_io::unique_library_name(&self.libraries, &base_name);
                library.name = unique.clone();
                let master_count = library.masters.len();
                self.libraries.push(library);
                self.browser.clear_textures();
                self.emf_cache.clear();
                self.browser.armed = None;
                self.browser.search.clear();
                self.status = if saved && notices.is_empty() {
                    Status::success(format!(
                        "Imported {unique} · {master_count} masters · saved to your library"
                    ))
                } else {
                    Status::info(format!(
                        "Imported {unique} · {master_count} masters{}",
                        if saved {
                            " (with notices)"
                        } else {
                            " · not saved"
                        }
                    ))
                };
                if !notices.is_empty() {
                    self.error_dialog = Some(format!(
                        "Imported {unique} with the following notices:\n\n{}",
                        notices.join("\n\n")
                    ));
                }
            }
            Err(err) => {
                self.status = Status::error("Stencil import failed");
                self.error_dialog = Some(format!("Could not import {}.\n\n{err}", path.display()));
            }
        }
    }

    fn remove_library(&mut self, index: usize) {
        let Some(dir) = self.library_dir.clone() else {
            return;
        };
        let Some(source) = self
            .libraries
            .get(index)
            .and_then(|library| library.source.clone())
        else {
            return;
        };
        let path = PathBuf::from(source);
        match rackcraft_io::remove_persisted_stencil(&path, &dir) {
            Ok(true) => {
                let removed = self.libraries.remove(index);
                self.browser.clear_textures();
                self.emf_cache.clear();
                self.browser.armed = None;
                self.browser.dragging = None;
                self.drop_queue = None;
                self.status = Status::success(format!(
                    "Removed {} from your stencil library",
                    removed.name
                ));
            }
            Ok(false) => {
                self.status =
                    Status::info("This library is not stored in your user library folder");
            }
            Err(err) => {
                self.status = Status::error("Could not remove stencil library");
                self.error_dialog = Some(format!(
                    "Could not remove {} from your stencil library:\n\n{err}",
                    path.display()
                ));
            }
        }
    }

    fn export_inventory(&mut self, csv: bool) {
        let document = self.history.document();
        let bom = document.bom();
        let title = format!("{} — inventory", document.name);
        let extension = if csv { "csv" } else { "xlsx" };
        let filter_name = if csv {
            "CSV inventory"
        } else {
            "Excel inventory"
        };
        let default_name = format!(
            "{}-inventory.{extension}",
            sanitize_file_stem(&document.name)
        );
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, &[extension])
            .set_file_name(default_name)
            .save_file()
            .map(|path| with_extension(path, extension))
        else {
            return;
        };
        let result = if csv {
            rackcraft_io::export_bom_csv(&bom, &path)
        } else {
            rackcraft_io::export_bom_xlsx(&bom, &path, &title)
        };
        match result {
            Ok(()) => {
                self.status = Status::success(format!(
                    "Exported {} · {} items",
                    display_path(&path),
                    bom.total_quantity
                ));
            }
            Err(err) => {
                self.status = Status::error("Inventory export failed");
                self.error_dialog = Some(format!("Could not write {}:\n\n{err}", path.display()));
            }
        }
    }

    fn export_pdf(&mut self) {
        let document = self.history.document().clone();
        let default_name = format!("{}.pdf", sanitize_file_stem(&document.name));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF document", &["pdf"])
            .set_file_name(default_name)
            .save_file()
            .map(|path| with_extension(path, "pdf"))
        else {
            return;
        };
        match rackcraft_io::export_pdf(&document, &path) {
            Ok(()) => {
                self.status = Status::success(format!("Exported {}", display_path(&path)));
            }
            Err(err) => {
                self.status = Status::error("PDF export failed");
                self.error_dialog = Some(format!("Could not write {}:\n\n{err}", path.display()));
            }
        }
    }

    fn delete_selected(&mut self) {
        if let Some(id) = self.selected_connector {
            let label = self
                .history
                .document()
                .connector(id)
                .map(|connector| {
                    if connector.label.is_empty() {
                        "connector".to_owned()
                    } else {
                        connector.label.clone()
                    }
                })
                .unwrap_or_else(|| "connector".into());
            let mut removed = false;
            self.history.apply(|doc| {
                removed = doc.remove_connector(id).is_some();
            });
            if removed {
                self.select_connector(None);
                self.status = Status::success(format!("Removed {label}"));
            }
            return;
        }
        let Some(id) = self.selection else {
            return;
        };
        if self
            .history
            .document()
            .item(id)
            .is_some_and(|item| item.locked)
        {
            self.status = Status::info("Item is locked · unlock it in the inspector");
            return;
        }
        let name = self
            .history
            .document()
            .item(id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| "Item".into());
        let mut removed = false;
        self.history.apply(|doc| {
            removed = doc.remove_item(id).is_some();
        });
        if removed {
            self.select(None);
            self.status = Status::success(format!("Removed {name}"));
        }
    }

    fn duplicate_selected(&mut self) {
        let Some(id) = self.selection else {
            return;
        };
        let mut new_id = None;
        self.history.apply(|doc| {
            new_id = doc.duplicate_item(id, 20.0);
        });
        if let Some(new_id) = new_id {
            self.select(Some(new_id));
            self.status = Status::success("Item duplicated");
        }
    }

    fn apply_form(&mut self, form: inspector::InspectorForm) {
        let id = form.item_id;
        let changed = self.history.apply(|doc| {
            let Some(item) = doc.item(id) else {
                return;
            };
            let geometry_changed = !item.locked
                && (form.x != item.position.x
                    || form.y != item.position.y
                    || form.width != item.size.width
                    || form.height != item.size.height);
            if let Some(item) = doc.item_mut(id) {
                let name = form.name.trim();
                if !name.is_empty() {
                    item.name = name.to_owned();
                }
                item.set_shape_value("Manufacturer", form.manufacturer.trim());
                item.set_shape_value("Part Number", form.part_number.trim());
                item.set_shape_value("Product Description", form.description.trim());
                item.project = ProjectFields {
                    installed_date: form.installed_date.trim().to_owned(),
                    warranty_exp: form.warranty_exp.trim().to_owned(),
                    location: form.location.trim().to_owned(),
                    building: form.building.trim().to_owned(),
                    notes: form.notes.clone(),
                };
            }
            if geometry_changed {
                doc.set_item_bounds(
                    id,
                    Point::new(form.x, form.y),
                    Size::new(form.width, form.height),
                );
            }
        });
        self.form = None;
        self.status = if changed {
            Status::success("Item updated")
        } else {
            Status::info("No changes to apply")
        };
    }

    fn apply_connector_form(&mut self, form: inspector::ConnectorForm) {
        let id = form.connector_id;
        self.history.apply(|doc| {
            if let Some(connector) = doc.connector_mut(id) {
                connector.label = form.label.trim().to_owned();
                connector.color = form.color;
                connector.routing = form.routing;
                connector.line_style = form.line_style;
                connector.arrow = form.arrow;
            }
        });
        self.connector_form = None;
        self.status = Status::success("Connector applied");
    }

    fn ensure_materialized(&mut self, key: &StencilKey) {
        if self.emf_cache.contains_key(key) {
            return;
        }
        let Some(library) = self.libraries.get(key.library) else {
            return;
        };
        let Some(master) = library.master(&key.master) else {
            return;
        };
        if master.foreign_vector_entries.is_empty() {
            self.emf_cache.insert(key.clone(), Vec::new());
            return;
        }
        match library.materialize_vector_graphics(master) {
            Ok(graphics) => {
                let count = graphics.len();
                self.emf_cache.insert(key.clone(), graphics);
                if count > 0 {
                    self.status =
                        Status::success(format!("Loaded embedded vector artwork · {count} paths"));
                } else {
                    self.status = Status::info("No vector artwork found in this master");
                }
            }
            Err(err) => {
                self.emf_cache.insert(key.clone(), Vec::new());
                self.status = Status::error(format!("Could not render embedded artwork: {err}"));
            }
        }
    }

    fn append_materialized(&self, key: &StencilKey, item: &mut rackcraft_engine::Item) {
        if let Some(graphics) = self.emf_cache.get(key) {
            item.graphics.extend(graphics.iter().cloned());
        }
    }

    fn place_stencil_at(&mut self, key: &StencilKey, screen: Pos2) {
        let Some(rect) = self.canvas_rect else {
            return;
        };
        let Some(library) = self.libraries.get(key.library) else {
            return;
        };
        let Some(master) = library.master(&key.master).cloned() else {
            return;
        };
        let library_name = library.name.clone();
        let cursor = self.view.screen_to_doc(rect.min, screen);
        let mut item = master.to_item(&library_name, Point::default());
        self.append_materialized(key, &mut item);
        let desired = Point::new(
            cursor.x - item.size.width * 0.5,
            cursor.y - item.size.height * 0.5,
        );
        let settings = self.snap_settings();
        let snap = snap_item(self.history.document(), &item, desired, &settings);
        item.position = snap.position;
        let grows_canvas = item.bounds().right() > self.history.document().canvas.width_mm
            || item.bounds().bottom() > self.history.document().canvas.height_mm;
        let item_name = item.name.clone();
        let was_empty = self.history.document().items.is_empty();
        let mut new_id = None;
        self.history.apply(|doc| {
            new_id = Some(doc.add_item(item));
        });
        if let Some(id) = new_id {
            if grows_canvas || was_empty {
                self.view.initialized = false;
            }
            self.select(Some(id));
            self.tool_mode = ToolMode::Select;
            self.browser.armed = None;
            self.browser.dragging = None;
            self.drop_queue = None;
            let snap_text = match snap.kind {
                Some(SnapKind::RackUnit) => " · snapped to rack U",
                Some(SnapKind::ConnectionPoint) => " · snapped to port",
                _ => "",
            };
            self.status = Status::success(format!("Placed {item_name}{snap_text}"));
        }
    }

    fn snap_settings(&self) -> SnapSettings {
        SnapSettings {
            threshold_mm: f64::from(14.0 / self.view.zoom.max(0.08)),
            rack_units: self.snap_enabled,
            connection_points: self.snap_enabled,
            grid_mm: None,
        }
    }

    fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        if self.recovery_prompt.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let mut action = None;
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || input.consume_key(Modifiers::COMMAND, Key::Y)
            {
                action = Some(UiAction::Redo);
            } else if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
                action = Some(UiAction::SaveAs);
            } else if input.consume_key(Modifiers::COMMAND, Key::Z) {
                action = Some(UiAction::Undo);
            } else if input.consume_key(Modifiers::COMMAND, Key::S) {
                action = Some(UiAction::Save);
            } else if input.consume_key(Modifiers::COMMAND, Key::O) {
                action = Some(UiAction::Open);
            } else if input.consume_key(Modifiers::COMMAND, Key::N) {
                action = Some(UiAction::New);
            } else if input.consume_key(Modifiers::COMMAND, Key::D) {
                action = Some(UiAction::DuplicateSelected);
            } else if input.consume_key(Modifiers::COMMAND, Key::C) {
                action = Some(UiAction::Copy);
            } else if input.consume_key(Modifiers::COMMAND, Key::V) {
                action = Some(UiAction::Paste);
            } else if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
                action = Some(UiAction::ExportExcel);
            } else if input.consume_key(Modifiers::COMMAND, Key::E) {
                action = Some(UiAction::ExportPdf);
            } else if input.consume_key(Modifiers::COMMAND, Key::I) {
                action = Some(UiAction::Import);
            } else if input.consume_key(Modifiers::SHIFT, Key::ArrowLeft) {
                action = Some(UiAction::Nudge(-10.0, 0.0));
            } else if input.consume_key(Modifiers::SHIFT, Key::ArrowRight) {
                action = Some(UiAction::Nudge(10.0, 0.0));
            } else if input.consume_key(Modifiers::SHIFT, Key::ArrowUp) {
                action = Some(UiAction::Nudge(0.0, -10.0));
            } else if input.consume_key(Modifiers::SHIFT, Key::ArrowDown) {
                action = Some(UiAction::Nudge(0.0, 10.0));
            } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                action = Some(UiAction::Nudge(-1.0, 0.0));
            } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                action = Some(UiAction::Nudge(1.0, 0.0));
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                action = Some(UiAction::Nudge(0.0, -1.0));
            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                action = Some(UiAction::Nudge(0.0, 1.0));
            } else if input.consume_key(Modifiers::COMMAND, Key::Equals)
                || input.consume_key(Modifiers::COMMAND, Key::Plus)
                || input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Plus)
            {
                action = Some(UiAction::ZoomIn);
            } else if input.consume_key(Modifiers::COMMAND, Key::Minus) {
                action = Some(UiAction::ZoomOut);
            } else if input.consume_key(Modifiers::COMMAND, Key::Num0) {
                action = Some(UiAction::ZoomReset);
            } else if input.consume_key(Modifiers::NONE, Key::V) {
                action = Some(UiAction::ToolSelect);
            } else if input.consume_key(Modifiers::NONE, Key::C) {
                action = Some(UiAction::ToolConnector);
            } else if input.consume_key(Modifiers::NONE, Key::F) {
                action = Some(UiAction::Fit);
            } else if input.consume_key(Modifiers::NONE, Key::G) {
                action = Some(UiAction::ToggleGrid);
            } else if input.consume_key(Modifiers::NONE, Key::S) {
                action = Some(UiAction::ToggleSnap);
            } else if input.consume_key(Modifiers::NONE, Key::L) {
                action = Some(UiAction::ToggleLabels);
            } else if input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace)
            {
                action = Some(UiAction::DeleteSelected);
            } else if input.consume_key(Modifiers::NONE, Key::F1) {
                action = Some(UiAction::Help);
            } else if input.consume_key(Modifiers::NONE, Key::Escape) {
                action = Some(UiAction::Escape);
            }
        });
        if let Some(action) = action {
            self.handle_ui_action(action);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) -> Option<UiAction> {
        let mut action = None;
        let can_undo = self.history.can_undo();
        let can_redo = self.history.can_redo();
        let dirty = self.history.is_dirty();
        let document = self.history.document();
        let doc_name = document.name.clone();
        let item_count = document.items.len();
        let part_count = document.bom().distinct_parts();
        let connector_count = document.connectors.len();
        let tool_mode = self.tool_mode;
        let path_label = self
            .project_path
            .as_ref()
            .map(|path| display_path(path))
            .unwrap_or_else(|| "Not saved yet".to_owned());
        let recent_paths: Vec<PathBuf> = self.recent.paths.clone();

        egui::Panel::top("top-bar")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(17, 19, 24))
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    paint_logo(ui);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("RACKCRAFT")
                                    .size(16.0)
                                    .strong()
                                    .color(theme::TEXT),
                            );
                            theme::badge(ui, env!("CARGO_PKG_VERSION"), theme::ACCENT);
                        });
                        ui.label(
                            RichText::new("VISIO STENCIL RACK DESIGNER")
                                .size(8.0)
                                .color(theme::FAINT),
                        );
                    });
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if dirty {
                                ui.label(
                                    RichText::new("*").size(12.0).strong().color(theme::ACCENT),
                                );
                            }
                            ui.label(
                                RichText::new(truncate(&doc_name, 48))
                                    .size(13.0)
                                    .strong()
                                    .color(theme::TEXT),
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "{path_label} · {item_count} items · {part_count} part numbers"
                            ))
                            .size(9.0)
                            .color(theme::FAINT),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("?").size(13.0))
                                    .fill(theme::PANEL)
                                    .corner_radius(CornerRadius::same(5))
                                    .min_size(vec2(26.0, 26.0)),
                            )
                            .on_hover_text("Help and keyboard shortcuts (F1)")
                            .clicked()
                        {
                            action = Some(UiAction::Help);
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Fit").size(10.5))
                                    .fill(theme::PANEL)
                                    .corner_radius(CornerRadius::same(5)),
                            )
                            .on_hover_text("Fit all content in the window")
                            .clicked()
                        {
                            action = Some(UiAction::Fit);
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                can_redo,
                                egui::Button::new(RichText::new("Redo").size(10.5))
                                    .fill(theme::PANEL)
                                    .corner_radius(CornerRadius::same(5)),
                            )
                            .on_hover_text("Redo (Ctrl+Shift+Z)")
                            .clicked()
                        {
                            action = Some(UiAction::Redo);
                        }
                        if ui
                            .add_enabled(
                                can_undo,
                                egui::Button::new(RichText::new("Undo").size(10.5))
                                    .fill(theme::PANEL)
                                    .corner_radius(CornerRadius::same(5)),
                            )
                            .on_hover_text("Undo (Ctrl+Z)")
                            .clicked()
                        {
                            action = Some(UiAction::Undo);
                        }
                    });
                });
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if toolbar_button(ui, "New", "New document (Ctrl+N)").clicked() {
                        action = Some(UiAction::New);
                    }
                    if toolbar_button(ui, "Open", "Open a RackCraft project (Ctrl+O)").clicked() {
                        action = Some(UiAction::Open);
                    }
                    ui.menu_button(
                        RichText::new("Recent").size(11.0).color(theme::TEXT),
                        |ui| {
                            ui.set_min_width(280.0);
                            if recent_paths.is_empty() {
                                ui.label(
                                    RichText::new("No recent projects yet")
                                        .size(10.5)
                                        .color(theme::MUTED),
                                );
                            }
                            for path in &recent_paths {
                                let label = path
                                    .file_name()
                                    .and_then(std::ffi::OsStr::to_str)
                                    .map_or_else(|| path.display().to_string(), str::to_owned);
                                let response = ui
                                    .button(RichText::new(label).size(11.0))
                                    .on_hover_text(path.display().to_string());
                                if response.clicked() {
                                    action = Some(UiAction::OpenRecent(path.clone()));
                                    ui.close();
                                }
                            }
                        },
                    )
                    .response
                    .on_hover_text("Open a recently used project");
                    if toolbar_button(ui, "Save", "Save the project (Ctrl+S)").clicked() {
                        action = Some(UiAction::Save);
                    }
                    if toolbar_button(ui, "Import .vssx", "Import a Visio stencil (Ctrl+I)")
                        .clicked()
                    {
                        action = Some(UiAction::Import);
                    }
                    if toolbar_button(ui, "Load sample", "Open the offline sample rack").clicked() {
                        action = Some(UiAction::Sample);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if toolbar_mode_button(
                        ui,
                        "Select  V",
                        "Selection and editing tool (V)",
                        tool_mode == ToolMode::Select,
                    )
                    .clicked()
                    {
                        action = Some(UiAction::ToolSelect);
                    }
                    if toolbar_mode_button(
                        ui,
                        "Connect  C",
                        "Draw cables between connection points (C)",
                        tool_mode == ToolMode::Connector,
                    )
                    .clicked()
                    {
                        action = Some(UiAction::ToolConnector);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if toolbar_button(ui, "Fit", "Fit all content").clicked() {
                        action = Some(UiAction::Fit);
                    }
                    let inventory_label = format!("Inventory  {item_count}");
                    if toolbar_button(ui, &inventory_label, "Preview the bill of materials")
                        .clicked()
                    {
                        action = Some(UiAction::Inventory);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Export Excel")
                                        .size(11.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(theme::ACCENT)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(vec2(112.0, 27.0)),
                            )
                            .on_hover_text("Export the inventory to .xlsx (Ctrl+Shift+E)")
                            .clicked()
                        {
                            action = Some(UiAction::ExportExcel);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Export PDF")
                                        .size(11.0)
                                        .strong()
                                        .color(theme::TEXT),
                                )
                                .fill(theme::RAISED)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(vec2(104.0, 27.0)),
                            )
                            .on_hover_text("Export the schematic and inventory to PDF (Ctrl+E)")
                            .clicked()
                        {
                            action = Some(UiAction::ExportPdf);
                        }
                        ui.label(
                            RichText::new(format!(
                                "{part_count} parts · {item_count} items · {connector_count} links"
                            ))
                            .size(9.0)
                            .color(theme::FAINT),
                        );
                    });
                });
            });
        action
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let path = self
            .project_path
            .as_ref()
            .map(|path| display_path(path))
            .unwrap_or_else(|| "Untitled".to_owned());
        let dirty = self.history.is_dirty();
        let tone_colour = match self.status.tone {
            Tone::Info => theme::MUTED,
            Tone::Success => theme::SNAP,
            Tone::Error => theme::ERROR,
        };
        let zoom_percent = self.view.zoom_percent();
        let show_grid = self.history.document().canvas.show_grid;
        let snap_enabled = self.snap_enabled;
        let show_labels = self.show_labels;
        let mut action = None;
        egui::Panel::bottom("status-bar")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(16, 18, 23))
                    .inner_margin(egui::Margin::symmetric(12, 4))
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, tone_colour);
                    ui.label(
                        RichText::new(truncate(&self.status.text, 100))
                            .size(10.0)
                            .color(tone_colour),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("·").size(9.0).color(theme::FAINT));
                    ui.label(
                        RichText::new(format!("{path}{}", if dirty { "  (unsaved)" } else { "" }))
                            .size(9.5)
                            .color(if dirty {
                                theme::ACCENT_LIGHT
                            } else {
                                theme::FAINT
                            }),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("MIT OR Apache-2.0 · community project")
                                .size(8.5)
                                .color(theme::FAINT),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("Zoom {zoom_percent}%"))
                                .size(9.0)
                                .color(theme::FAINT),
                        );
                        if status_button(ui, "+", "Zoom in").clicked() {
                            action = Some(UiAction::ZoomIn);
                        }
                        if status_button(ui, "100%", "Reset zoom to 100%").clicked() {
                            action = Some(UiAction::ZoomReset);
                        }
                        if status_button(ui, "−", "Zoom out").clicked() {
                            action = Some(UiAction::ZoomOut);
                        }
                        ui.separator();
                        if status_toggle(
                            ui,
                            "Labels",
                            show_labels,
                            "Show labels for every item (L)",
                        )
                        .clicked()
                        {
                            action = Some(UiAction::ToggleLabels);
                        }
                        if status_toggle(
                            ui,
                            "Snap",
                            snap_enabled,
                            "Magnetic rack-unit and port snapping (S)",
                        )
                        .clicked()
                        {
                            action = Some(UiAction::ToggleSnap);
                        }
                        if status_toggle(ui, "Grid", show_grid, "Show engineering grid (G)")
                            .clicked()
                        {
                            action = Some(UiAction::ToggleGrid);
                        }
                    });
                });
            });
        if let Some(action) = action {
            self.handle_ui_action(action);
        }
    }

    fn inspector_panel(&mut self, ui: &mut egui::Ui) {
        let mut item_action = None;
        let mut connector_action = None;
        egui::Panel::right("inspector-panel")
            .resizable(true)
            .default_size(342.0)
            .min_size(290.0)
            .max_size(470.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(11, 8))
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(id) = self.selected_connector {
                            connector_action = Some(inspector::show_connector(
                                ui,
                                self.history.document(),
                                id,
                                &mut self.connector_form,
                            ));
                        } else {
                            item_action = Some(inspector::show(
                                ui,
                                self.history.document(),
                                self.selection,
                                &mut self.form,
                            ));
                        }
                    });
            });
        if let Some(action) = item_action {
            match action {
                inspector::InspectorAction::None => {}
                inspector::InspectorAction::Apply(form) => self.apply_form(*form),
                inspector::InspectorAction::Delete => self.delete_selected(),
                inspector::InspectorAction::Duplicate => self.duplicate_selected(),
                inspector::InspectorAction::Lock(locked) => self.set_selected_locked(locked),
                inspector::InspectorAction::BringToFront => self.reorder_selected(true),
                inspector::InspectorAction::SendToBack => self.reorder_selected(false),
            }
        }
        if let Some(action) = connector_action {
            match action {
                inspector::ConnectorAction::None => {}
                inspector::ConnectorAction::Apply(form) => self.apply_connector_form(form),
                inspector::ConnectorAction::Delete => self.delete_selected(),
            }
        }
    }

    fn set_selected_locked(&mut self, locked: bool) {
        let Some(id) = self.selection else {
            return;
        };
        let changed = self.history.apply(|doc| {
            doc.set_item_locked(id, locked);
        });
        if changed {
            self.form = None;
            self.status = Status::success(if locked {
                "Item locked"
            } else {
                "Item unlocked"
            });
        }
    }

    fn reorder_selected(&mut self, front: bool) {
        let Some(id) = self.selection else {
            return;
        };
        let changed = self.history.apply(|doc| {
            if front {
                doc.bring_to_front(id);
            } else {
                doc.send_to_back(id);
            }
        });
        if changed {
            self.status = Status::success(if front {
                "Item brought to front"
            } else {
                "Item sent to back"
            });
        }
    }

    fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(0))
            .show(ui, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                self.canvas_rect = Some(rect);
                {
                    let bounds = self.history.document().workspace_bounds();
                    if let Some(bounds) = bounds {
                        self.view.ensure_fit_bounds(rect, bounds, 48.0);
                    } else if !self.view.initialized {
                        self.view.reset_default();
                    }
                }

                let space_down = !ui.ctx().egui_wants_keyboard_input()
                    && ui.input(|input| input.key_down(Key::Space));
                let pointer_over = response
                    .hover_pos()
                    .or_else(|| ui.ctx().pointer_latest_pos())
                    .filter(|pointer| rect.contains(*pointer));
                let pointer_doc =
                    pointer_over.map(|pointer| self.view.screen_to_doc(rect.min, pointer));
                let stencil_active =
                    self.browser.armed.is_some() || self.browser.dragging.is_some();
                let connector_mode = self.tool_mode == ToolMode::Connector && !stencil_active;
                let hovered_connection = if connector_mode {
                    pointer_doc.and_then(|point| {
                        canvas::nearest_connection(
                            self.history.document(),
                            point,
                            f64::from(12.0 / self.view.zoom.max(0.08)),
                        )
                    })
                } else {
                    None
                };

                // Wheel / pinch zoom under the pointer.
                if let Some(pointer) = pointer_over {
                    let (zoom_delta, scroll) =
                        ui.input(|input| (input.zoom_delta(), input.smooth_scroll_delta.y));
                    if (zoom_delta - 1.0).abs() > 0.001 {
                        self.view.zoom_around(rect, pointer, zoom_delta);
                    } else if scroll.abs() > 0.05 {
                        let factor = (scroll * 0.0025).exp();
                        self.view.zoom_around(rect, pointer, factor);
                    }
                }

                // Middle-drag or space+left-drag pans.
                let (middle_down, primary_down, pointer_delta) = ui.input(|input| {
                    (
                        input.pointer.button_down(PointerButton::Middle),
                        input.pointer.button_down(PointerButton::Primary),
                        input.pointer.delta(),
                    )
                });
                let panning =
                    pointer_over.is_some() && (middle_down || (space_down && primary_down));
                if panning {
                    self.view.pan += pointer_delta;
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }

                // Resize handle under the pointer on the selected item.
                let hovered_handle = if !panning
                    && self.tool_mode == ToolMode::Select
                    && self.browser.armed.is_none()
                    && self.resize_drag.is_none()
                    && self.item_drag.is_none()
                {
                    pointer_over.and_then(|pointer| {
                        let id = self.selection?;
                        let item = self.history.document().item(id)?;
                        if item.locked {
                            return None;
                        }
                        let bounds =
                            canvas::item_screen_rect(rect, &self.view, item.position, item.size);
                        canvas::hit_test_handle(bounds, pointer, 10.0)
                    })
                } else {
                    None
                };

                // Begin resizing with a selection handle, or moving an item.
                if response.drag_started_by(PointerButton::Primary)
                    && !panning
                    && self.tool_mode == ToolMode::Select
                    && self.browser.armed.is_none()
                    && let Some(pointer) = response.interact_pointer_pos()
                {
                    let doc_point = self.view.screen_to_doc(rect.min, pointer);
                    let handle_hit = self.selection.and_then(|id| {
                        let item = self.history.document().item(id)?;
                        if item.locked {
                            return None;
                        }
                        let screen_bounds =
                            canvas::item_screen_rect(rect, &self.view, item.position, item.size);
                        canvas::hit_test_handle(screen_bounds, pointer, 10.0)
                            .map(|handle| (id, handle, item.bounds()))
                    });
                    if let Some((id, handle, start_bounds)) = handle_hit {
                        self.item_drag = None;
                        self.resize_drag = Some(ResizeDrag {
                            id,
                            handle,
                            start_pointer: pointer,
                            start_bounds,
                            current_bounds: start_bounds,
                        });
                    } else {
                        let hit = self
                            .history
                            .document()
                            .hit_test(doc_point, true)
                            .or_else(|| self.history.document().hit_test(doc_point, false))
                            .map(|item| (item.id, item.position, item.locked));
                        if let Some((id, start_position, locked)) = hit {
                            self.select(Some(id));
                            self.resize_drag = None;
                            if locked {
                                self.status =
                                    Status::info("Item is locked · unlock it in the inspector");
                            } else {
                                self.item_drag = Some(ItemDrag {
                                    id,
                                    start_pointer: pointer,
                                    start_position,
                                    current: start_position,
                                    snap: None,
                                    moved: false,
                                });
                            }
                        }
                    }
                }

                // Update resize preview.
                let resize_info = self
                    .resize_drag
                    .as_ref()
                    .map(|drag| (drag.handle, drag.start_pointer, drag.start_bounds));
                if let Some((handle, start_pointer, start_bounds)) = resize_info
                    && let Some(pointer) = response
                        .interact_pointer_pos()
                        .or_else(|| ui.ctx().pointer_latest_pos())
                {
                    let delta = (pointer - start_pointer).length();
                    if delta > 2.0 {
                        let doc_point = self.view.screen_to_doc(rect.min, pointer);
                        let keep_aspect = ui.input(|input| input.modifiers.shift);
                        let bounds = handle.resize_rect(
                            start_bounds,
                            doc_point,
                            MIN_ITEM_SIZE_MM,
                            keep_aspect,
                        );
                        if let Some(drag) = &mut self.resize_drag {
                            drag.current_bounds = bounds;
                        }
                    }
                }

                // Update drag position and snapping.
                let drag_info = self
                    .item_drag
                    .as_ref()
                    .map(|drag| (drag.id, drag.start_pointer, drag.start_position));
                if let Some((id, start_pointer, start_position)) = drag_info
                    && let Some(pointer) = response
                        .interact_pointer_pos()
                        .or_else(|| ui.ctx().pointer_latest_pos())
                {
                    let updated = {
                        let document = self.history.document();
                        document.item(id).map(|item| {
                            let delta_x = f64::from((pointer.x - start_pointer.x) / self.view.zoom);
                            let delta_y = f64::from((pointer.y - start_pointer.y) / self.view.zoom);
                            let desired =
                                Point::new(start_position.x + delta_x, start_position.y + delta_y);
                            let snap = snap_item(document, item, desired, &self.snap_settings());
                            (snap, (pointer - start_pointer).length() > 3.0)
                        })
                    };
                    if let Some((snap, moved)) = updated
                        && let Some(drag) = &mut self.item_drag
                    {
                        drag.current = snap.position;
                        drag.snap = snap.is_snapped().then_some(snap);
                        drag.moved |= moved;
                    }
                }

                // Selection on click (drag selection is handled above).
                if response.clicked_by(PointerButton::Primary)
                    && !panning
                    && self.item_drag.is_none()
                    && self.resize_drag.is_none()
                    && self.browser.armed.is_none()
                    && self.tool_mode == ToolMode::Select
                    && let Some(point) = pointer_doc
                {
                    let hit = self
                        .history
                        .document()
                        .hit_test(point, true)
                        .or_else(|| self.history.document().hit_test(point, false))
                        .map(|item| item.id);
                    if let Some(id) = hit {
                        self.select(Some(id));
                    } else {
                        let connector = self
                            .history
                            .document()
                            .hit_test_connector(point, f64::from(8.0 / self.view.zoom.max(0.08)));
                        if connector.is_some() {
                            self.select_connector(connector);
                        } else {
                            self.select(None);
                        }
                    }
                }

                // Hover items and connectors (selection tool only).
                if self.item_drag.is_none() && self.resize_drag.is_none() {
                    if self.tool_mode == ToolMode::Select {
                        let hovered_item = pointer_doc.and_then(|point| {
                            self.history
                                .document()
                                .hit_test(point, true)
                                .or_else(|| self.history.document().hit_test(point, false))
                                .map(|item| item.id)
                        });
                        self.hovered = hovered_item;
                        self.hovered_connector = if hovered_item.is_none() {
                            pointer_doc.and_then(|point| {
                                self.history.document().hit_test_connector(
                                    point,
                                    f64::from(8.0 / self.view.zoom.max(0.08)),
                                )
                            })
                        } else {
                            None
                        };
                    } else {
                        self.hovered = None;
                        self.hovered_connector = None;
                    }
                }

                // Connector tool: click A then click B (port or free canvas point).
                if connector_mode
                    && response.clicked_by(PointerButton::Primary)
                    && !panning
                    && let Some(point) = pointer_doc
                {
                    let endpoint = hovered_connection.map_or_else(
                        || ConnectorEnd::Free { point },
                        |(item_id, connection_point, _)| ConnectorEnd::ConnectionPoint {
                            item_id,
                            connection_point,
                        },
                    );
                    if let Some(start) = self.pending_connection.take() {
                        let start_point = self.history.document().resolve_connector_end(&start);
                        let end_point = self.history.document().resolve_connector_end(&endpoint);
                        if start == endpoint
                            || start_point
                                .zip(end_point)
                                .is_some_and(|(a, b)| a.distance(b) < 0.2)
                        {
                            self.status = Status::info("Connector start and end are identical");
                        } else {
                            let mut new_id = None;
                            self.history.apply(|doc| {
                                new_id = Some(doc.add_connector(Connector::new(start, endpoint)));
                            });
                            if let Some(id) = new_id {
                                self.select_connector(Some(id));
                                self.status = Status::success(
                                    "Connector created · edit its label and style on the right",
                                );
                            }
                        }
                    } else {
                        self.pending_connection = Some(endpoint);
                        self.status =
                            Status::info("Connector started · click a second port or canvas point");
                    }
                }

                // Build placement ghost from the browser's armed/dragging stencil.
                let active_key = self
                    .browser
                    .dragging
                    .clone()
                    .or_else(|| self.browser.armed.clone());
                let ghost = pointer_over.and_then(|pointer| {
                    let key = active_key.as_ref()?;
                    let library = self.libraries.get(key.library)?;
                    let master = library.master(&key.master)?;
                    let document = self.history.document();
                    let mut item = master.to_item(&library.name, Point::default());
                    if let Some(graphics) = self.emf_cache.get(key) {
                        item.graphics.extend(graphics.iter().cloned());
                    }
                    let cursor = self.view.screen_to_doc(rect.min, pointer);
                    let desired = Point::new(
                        cursor.x - item.size.width * 0.5,
                        cursor.y - item.size.height * 0.5,
                    );
                    let snap = snap_item(document, &item, desired, &self.snap_settings());
                    item.position = snap.position;
                    Some((item, snap.position, snap))
                });

                // Paint.
                let document = self.history.document();
                let painter = ui.painter_at(rect);
                canvas::paint_background(&painter, rect, &self.view, &document.canvas);
                let preview = self
                    .resize_drag
                    .as_ref()
                    .map(|drag| {
                        (
                            drag.id,
                            Point::new(drag.current_bounds.x, drag.current_bounds.y),
                            Size::new(drag.current_bounds.width, drag.current_bounds.height),
                        )
                    })
                    .or_else(|| {
                        self.item_drag.as_ref().and_then(|drag| {
                            document
                                .item(drag.id)
                                .map(|item| (drag.id, drag.current, item.size))
                        })
                    });
                canvas::paint_document(
                    &painter,
                    rect,
                    &self.view,
                    document,
                    canvas::PaintOptions {
                        selected: self.selection,
                        hovered: self.hovered,
                        preview,
                        show_labels: self.show_labels,
                    },
                );
                canvas::paint_connectors(
                    &painter,
                    rect,
                    &self.view,
                    document,
                    self.selected_connector,
                    self.hovered_connector,
                );
                if connector_mode {
                    canvas::paint_connector_ports(
                        &painter,
                        rect,
                        &self.view,
                        document,
                        hovered_connection.map(|(item_id, index, _)| (item_id, index)),
                        self.pending_connection.as_ref(),
                    );
                    if let Some(start) = &self.pending_connection
                        && let (Some(start_point), Some(end_point)) = (
                            document.resolve_connector_end(start),
                            pointer_doc.map(|point| {
                                hovered_connection.map_or_else(
                                    || point,
                                    |(_, _, connection_point)| connection_point,
                                )
                            }),
                        )
                    {
                        canvas::paint_connector_preview(
                            &painter,
                            rect,
                            &self.view,
                            start_point,
                            end_point,
                            hovered_connection.is_some(),
                            Routing::Straight,
                        );
                    }
                }
                if let Some((item, position, snap)) = &ghost {
                    canvas::paint_ghost(&painter, rect, &self.view, item, *position);
                    if snap.is_snapped() {
                        canvas::paint_snap(&painter, rect, &self.view, snap);
                    }
                }
                if let Some(drag) = &self.item_drag
                    && let Some(snap) = &drag.snap
                {
                    canvas::paint_snap(&painter, rect, &self.view, snap);
                }
                canvas::paint_hud(&painter, rect, &self.view, document);

                // Cursor feedback.
                let resize_cursor = self
                    .resize_drag
                    .as_ref()
                    .map(|drag| drag.handle)
                    .or(hovered_handle);
                if let Some(handle) = resize_cursor
                    && (self.resize_drag.is_some() || pointer_over.is_some())
                    && !panning
                {
                    ui.ctx().set_cursor_icon(canvas::cursor_for_handle(handle));
                } else if self.item_drag.is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                } else if (self.browser.armed.is_some() || connector_mode)
                    && pointer_over.is_some()
                    && !panning
                {
                    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                } else if self.tool_mode == ToolMode::Select
                    && pointer_over.is_some()
                    && !panning
                    && self
                        .hovered
                        .and_then(|id| self.history.document().item(id))
                        .is_some_and(|item| !item.locked)
                {
                    ui.ctx().set_cursor_icon(CursorIcon::Move);
                }

                // Commit a finished resize.
                if response.drag_stopped_by(PointerButton::Primary)
                    && let Some(drag) = self.resize_drag.take()
                    && drag.current_bounds != drag.start_bounds
                {
                    let id = drag.id;
                    let bounds = drag.current_bounds;
                    let changed = self.history.apply(|doc| {
                        doc.set_item_bounds(
                            id,
                            Point::new(bounds.x, bounds.y),
                            Size::new(bounds.width, bounds.height),
                        );
                    });
                    if changed {
                        self.form = None;
                        self.status = Status::success(format!(
                            "Resized to {:.1} × {:.1} mm",
                            bounds.width, bounds.height
                        ));
                    }
                }

                // Commit a finished item drag.
                if response.drag_stopped_by(PointerButton::Primary)
                    && let Some(drag) = self.item_drag.take()
                    && drag.moved
                {
                    let id = drag.id;
                    let position = drag.current;
                    let changed = self.history.apply(|doc| {
                        if let Some(size) = doc.item(id).map(|item| item.size) {
                            doc.set_item_bounds(id, position, size);
                        }
                    });
                    if changed {
                        self.form = None;
                        self.status = Status::success("Item moved");
                    }
                }

                // Place an armed stencil on click.
                let placement_click = response.clicked_by(PointerButton::Primary)
                    && !panning
                    && self.browser.armed.is_some();
                if placement_click
                    && let (Some(pointer), Some(key)) =
                        (response.interact_pointer_pos(), self.browser.armed.clone())
                {
                    self.place_stencil_at(&key, pointer);
                }

                // A browser drag released over the canvas.
                if let Some((key, screen)) = self.drop_queue.take() {
                    if rect.contains(screen) {
                        self.place_stencil_at(&key, screen);
                    } else {
                        self.status = Status::info("Drop a stencil on the canvas to place it");
                    }
                }
            });
    }

    fn windows(&mut self, ctx: &egui::Context) {
        if self.recovery_prompt.is_some() {
            let mut decision = 0_u8;
            if let Some(prompt) = &self.recovery_prompt {
                let age =
                    format_age(rackcraft_io::unix_timestamp().saturating_sub(prompt.saved_at_unix));
                let source = prompt.project_path.as_ref().map_or_else(
                    || "an unsaved document".to_owned(),
                    |path| path.display().to_string(),
                );
                egui::Modal::new(egui::Id::unique("recover-unsaved-work")).show(ctx, |ui| {
                        ui.set_width(430.0);
                        ui.label(
                            RichText::new("Recover unsaved work")
                                .size(14.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("A recovery copy of unsaved work was found.")
                                .size(12.0)
                                .color(theme::TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Autosaved {age} from {source} ({} items). Restore it to continue editing, or discard it.",
                                prompt.document.items.len()
                            ))
                            .size(10.5)
                            .color(theme::MUTED),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Restore recovered work")
                                            .color(Color32::WHITE),
                                    )
                                    .fill(theme::ACCENT),
                                )
                                .clicked()
                            {
                                decision = 1;
                            }
                            if ui.button("Discard recovery").clicked() {
                                decision = 2;
                            }
                        });
                    });
            }
            match decision {
                1 => {
                    if let Some(prompt) = self.recovery_prompt.take() {
                        self.history.replace(prompt.document);
                        self.history.mark_unsaved();
                        self.project_path = prompt.project_path;
                        self.reset_session();
                        self.status = Status::success("Recovered unsaved work");
                        self.last_autosave = Instant::now();
                        self.last_autosaved_revision = Some(self.history.revision());
                    }
                }
                2 => {
                    self.recovery_prompt = None;
                    if let Some(dir) = &self.config_dir
                        && let Err(err) = rackcraft_io::clear_recovery(dir)
                    {
                        self.status = Status::error(format!("Could not discard recovery: {err}"));
                    } else {
                        self.status = Status::info("Recovery copy discarded");
                    }
                    self.last_autosave = Instant::now();
                    self.last_autosaved_revision = None;
                }
                _ => {}
            }
        }

        if self.show_inventory {
            let document = self.history.document();
            let bom = document.bom();
            let action = inventory::show(ctx, &mut self.show_inventory, &bom, &document.name);
            match action {
                inventory::InventoryAction::None | inventory::InventoryAction::Close => {}
                inventory::InventoryAction::Excel => self.export_inventory(false),
                inventory::InventoryAction::Csv => self.export_inventory(true),
            }
        }

        if self.show_help {
            let library_dir = self.library_dir.clone();
            let config_dir = self.config_dir.clone();
            let mut open = true;
            egui::Window::new("RackCraft help")
                .open(&mut open)
                .default_width(480.0)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Rack & cabling, without the Visio licensing.")
                            .size(14.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new(
                            "RackCraft is an independent community project compatible with ArtCraft conventions. It is not an official Storytold / ArtCraft product.",
                        )
                        .size(10.0)
                        .color(theme::MUTED),
                    );
                    ui.add_space(8.0);
                    theme::section_label(ui, "Keyboard");
                    egui::Grid::new("shortcuts")
                        .num_columns(2)
                        .spacing([24.0, 5.0])
                        .show(ui, |ui| {
                            for (keys, label) in [
                                ("Ctrl+N / Ctrl+O", "New / open project"),
                                ("Ctrl+S / Ctrl+Shift+S", "Save / save as"),
                                ("V / C", "Select tool / connector tool"),
                                ("Ctrl+C / Ctrl+V", "Copy / paste the selected item"),
                                ("Ctrl+D / Del", "Duplicate / delete"),
                                ("Arrow keys / Shift+Arrows", "Nudge 1 mm / 10 mm"),
                                ("Drag handles / Shift", "Resize item / keep aspect ratio"),
                                ("F / G / S / L", "Fit / grid / snapping / labels"),
                                ("Ctrl+I", "Import a .vssx or .vss stencil"),
                                ("Ctrl+E", "Export the schematic + inventory to PDF"),
                                ("Ctrl+Shift+E", "Export inventory to Excel"),
                                ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
                                ("Wheel / Ctrl+- / Ctrl++", "Zoom under cursor / zoom controls"),
                                ("Middle-drag / Space+drag", "Pan the canvas"),
                                ("F1", "This help"),
                            ] {
                                ui.label(RichText::new(keys).monospace().size(9.5).color(theme::ACCENT_LIGHT));
                                ui.label(RichText::new(label).size(10.5).color(theme::MUTED));
                                ui.end_row();
                            }
                        });
                    ui.add_space(8.0);
                    theme::section_label(ui, "Stencils");
                    ui.label(
                        RichText::new(
                            "RackCraft reads Visio 2013+ .vssx stencils, including vector geometry, connection points, shape data and embedded previews. Bundled libraries cover racks, structured cabling and basic network diagrams. Imported .vssx/.vss/ZIP libraries are copied to your user stencil folder and reloaded automatically on the next launch; use \"Remove imported library\" to delete a saved copy. Legacy .vss files use bundled vss2xhtml in the AppImage, LibreOffice if installed, or a native metadata fallback.",
                        )
                        .size(10.5)
                        .color(theme::MUTED),
                    );
                    if let Some(dir) = &library_dir {
                        ui.label(
                            RichText::new(format!("User stencil folder: {}", dir.display()))
                                .size(9.5)
                                .color(theme::FAINT),
                        );
                    }
                    ui.add_space(8.0);
                    theme::section_label(ui, "Documents");
                    ui.label(
                        RichText::new(
                            "Projects are saved atomically as .json (temporary file, flush, rename) and the last ten appear under Recent. Unsaved work is autosaved to a crash-recovery journal in your user data folder; on the next launch RackCraft offers to restore it. Closing the window with unsaved changes asks to save, discard or cancel.",
                        )
                        .size(10.5)
                        .color(theme::MUTED),
                    );
                    if let Some(dir) = &config_dir {
                        ui.label(
                            RichText::new(format!("User data folder: {}", dir.display()))
                                .size(9.0)
                                .color(theme::FAINT),
                        );
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("MIT OR Apache-2.0 · RackCraft contributors")
                            .size(9.0)
                            .color(theme::FAINT),
                    );
                });
            if !open {
                self.show_help = false;
            }
        }

        if let Some(message) = self.error_dialog.clone() {
            let mut open = true;
            egui::Window::new("RackCraft notice")
                .open(&mut open)
                .default_width(540.0)
                .resizable(true)
                .show(ctx, |ui| {
                    ui.label(RichText::new(message).size(11.0).color(theme::TEXT));
                });
            if !open {
                self.error_dialog = None;
            }
        }

        if let Some(pending) = self.confirm.clone() {
            let is_quit = pending == PendingAction::Quit;
            let mut decision = 0_u8;
            let mut open = true;
            egui::Window::new("Unsaved changes")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("The current document has unsaved changes.")
                            .size(12.0)
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new(if is_quit {
                            "Save before closing, discard the changes, or cancel."
                        } else {
                            "Save before continuing, discard the changes, or cancel."
                        })
                        .size(10.5)
                        .color(theme::MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Save").color(Color32::WHITE))
                                    .fill(theme::ACCENT),
                            )
                            .clicked()
                        {
                            decision = 1;
                        }
                        if ui.button("Discard").clicked() {
                            decision = 2;
                        }
                        if ui.button("Cancel").clicked() {
                            decision = 3;
                        }
                    });
                });
            match decision {
                1 => {
                    if self.save_project(false) {
                        self.confirm = None;
                        if is_quit {
                            self.quit_confirmed = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.perform(pending);
                        }
                    }
                }
                2 => {
                    self.confirm = None;
                    if is_quit {
                        self.clear_recovery_file();
                        self.quit_confirmed = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.perform(pending);
                    }
                }
                3 => self.confirm = None,
                _ => {
                    if !open {
                        self.confirm = None;
                    }
                }
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let dirty = self.history.is_dirty();
        let title = format!(
            "{}{} — RackCraft",
            if dirty { "* " } else { "" },
            self.history.document().name
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

impl eframe::App for RackCraftApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let close_requested = ui.ctx().input(|input| input.viewport().close_requested());
        if close_requested && !self.quit_confirmed && self.history.is_dirty() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.confirm = Some(PendingAction::Quit);
            }
        }
        self.handle_shortcuts(ui);

        let top_action = self.top_bar(ui);
        if let Some(action) = top_action {
            self.handle_ui_action(action);
        }
        self.status_bar(ui);

        let left = egui::Panel::left("stencil-panel")
            .resizable(true)
            .default_size(310.0)
            .min_size(250.0)
            .max_size(430.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .stroke(Stroke::new(1.0, theme::BORDER)),
            )
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                browser::show(
                    ui,
                    &self.libraries,
                    &mut self.browser,
                    self.canvas_rect,
                    self.history.is_dirty(),
                    self.library_dir.as_deref(),
                )
            });
        match left.inner {
            browser::BrowserAction::None => {}
            browser::BrowserAction::Import => self.import_stencil(),
            browser::BrowserAction::RemoveLibrary(index) => self.remove_library(index),
            browser::BrowserAction::Dropped { key, screen } => {
                self.drop_queue = Some((key, screen));
            }
        }

        self.inspector_panel(ui);
        if let Some(key) = self
            .browser
            .dragging
            .clone()
            .or_else(|| self.browser.armed.clone())
        {
            self.ensure_materialized(&key);
        }
        if (self.browser.armed.is_some() || self.browser.dragging.is_some())
            && self.tool_mode != ToolMode::Select
        {
            self.tool_mode = ToolMode::Select;
            self.pending_connection = None;
        }
        self.canvas_panel(ui);
        self.windows(ui.ctx());
        self.autosave();
        self.update_title(ui.ctx());
    }
}

fn status_button(ui: &mut egui::Ui, label: &str, hover: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(9.5).color(theme::MUTED))
            .fill(theme::PANEL)
            .corner_radius(CornerRadius::same(4))
            .min_size(vec2(22.0, 18.0)),
    )
    .on_hover_text(hover)
}

fn status_toggle(ui: &mut egui::Ui, label: &str, active: bool, hover: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(9.5).color(if active {
            Color32::WHITE
        } else {
            theme::MUTED
        }))
        .fill(if active { theme::ACCENT } else { theme::PANEL })
        .corner_radius(CornerRadius::same(4))
        .min_size(vec2(0.0, 18.0)),
    )
    .on_hover_text(hover)
}

fn toolbar_button(ui: &mut egui::Ui, label: &str, hover: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0))
            .fill(theme::PANEL)
            .corner_radius(CornerRadius::same(5))
            .min_size(vec2(0.0, 27.0)),
    )
    .on_hover_text(hover)
}

fn toolbar_mode_button(
    ui: &mut egui::Ui,
    label: &str,
    hover: &str,
    active: bool,
) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(10.5).color(if active {
            Color32::WHITE
        } else {
            theme::TEXT
        }))
        .fill(if active { theme::ACCENT } else { theme::PANEL })
        .corner_radius(CornerRadius::same(5))
        .min_size(vec2(0.0, 27.0)),
    )
    .on_hover_text(hover)
}

fn paint_logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), theme::ACCENT);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(8.0);
    for index in 0..3 {
        let y = inner.top() + index as f32 * inner.height() * 0.34;
        ui.painter().line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.5, Color32::WHITE),
        );
    }
    ui.painter().line_segment(
        [
            pos2(inner.left(), inner.top()),
            pos2(inner.left(), inner.bottom()),
        ],
        Stroke::new(1.5, Color32::WHITE),
    );
    ui.painter().line_segment(
        [
            pos2(inner.right(), inner.top()),
            pos2(inner.right(), inner.bottom()),
        ],
        Stroke::new(1.5, Color32::WHITE),
    );
}

fn format_age(seconds: u64) -> String {
    if seconds < 60 {
        "just now".to_owned()
    } else if seconds < 3_600 {
        format!("{} min ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{} h ago", seconds / 3_600)
    } else {
        let days = seconds / 86_400;
        if days == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{days} days ago")
        }
    }
}

fn append_startup_error(existing: &mut Option<String>, message: String) {
    *existing = Some(match existing.take() {
        Some(current) => format!("{current}\n\n{message}"),
        None => message,
    });
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!(
            "{}…",
            text.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    } else {
        text.to_owned()
    }
}

fn display_path(path: &Path) -> String {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_owned)
        .unwrap_or_else(|| path.display().to_string())
}

fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    if path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|existing| existing.eq_ignore_ascii_case(extension))
    {
        path
    } else {
        path.with_extension(extension)
    }
}

fn merge_saved_libraries(
    libraries: &mut Vec<StencilLibrary>,
    library_dir: &Path,
) -> (usize, Vec<String>) {
    let saved = rackcraft_io::load_user_stencils(library_dir);
    let count = saved.libraries.len();
    for mut library in saved.libraries {
        library.name = rackcraft_io::unique_library_name(libraries, &library.name);
        libraries.push(library);
    }
    (count, saved.errors)
}

fn sanitize_file_stem(name: &str) -> String {
    let mut stem: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while stem.contains("--") {
        stem = stem.replace("--", "-");
    }
    let stem = stem.trim_matches('-').to_owned();
    if stem.is_empty() {
        "rackcraft".to_owned()
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_stem_is_safe() {
        assert_eq!(
            sanitize_file_stem("Demo — Server Room A"),
            "demo-server-room-a"
        );
        assert_eq!(sanitize_file_stem("///"), "rackcraft");
        assert_eq!(sanitize_file_stem("A  B"), "a-b");
    }

    #[test]
    fn saved_libraries_merge_with_unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Network Topology.vssx");
        std::fs::write(&source, rackcraft_io::BUNDLED_STENCILS[2].1).unwrap();
        let mut libraries = rackcraft_io::load_bundled_stencils().libraries;
        let before = libraries.len();
        let (count, errors) = merge_saved_libraries(&mut libraries, dir.path());
        assert_eq!(count, 1);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(libraries.len(), before + 1);
        let loaded = libraries.last().unwrap();
        assert_eq!(loaded.masters.len(), 6);
        assert!(
            loaded.name.starts_with("Network Topology") && loaded.name.ends_with("(2)"),
            "unexpected name {}",
            loaded.name
        );
    }

    #[test]
    fn recovery_age_is_human_readable() {
        assert_eq!(format_age(0), "just now");
        assert_eq!(format_age(59), "just now");
        assert_eq!(format_age(60), "1 min ago");
        assert_eq!(format_age(3_599), "59 min ago");
        assert_eq!(format_age(3_600), "1 h ago");
        assert_eq!(format_age(86_400), "1 day ago");
        assert_eq!(format_age(2 * 86_400 + 5), "2 days ago");
    }

    #[test]
    fn extension_is_only_added_once() {
        let path = PathBuf::from("inventory.xlsx");
        assert_eq!(
            with_extension(path, "xlsx"),
            PathBuf::from("inventory.xlsx")
        );
        assert_eq!(
            with_extension(PathBuf::from("inventory"), "xlsx"),
            PathBuf::from("inventory.xlsx")
        );
    }
}
