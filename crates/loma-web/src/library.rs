//! Keeping designs: autosave to IndexedDB, restore on start, and the
//! "My designs" list.

use std::time::Duration;

use crate::plan_art::PlanStyle;
use leptos::prelude::*;
use leptos::task::spawn_local;
use loma_core::io;
use loma_core::model::{Document, ObjectKind};
use loma_core::units::format_length;
use loma_editor::library::{Autosave, DesignSummary, summarize, summary_for_error};
use loma_editor::state::EditorState;

use crate::app::now;
use crate::storage::{self, StorageError, Store, StoredDesign};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveStatus {
    Saved,
    Saving,
    /// The last save failed; it will be retried on the next change.
    Unsaved,
    /// Browser storage can't be used here.
    Unavailable,
}

#[derive(Clone, Copy)]
pub struct Library {
    pub store: StoredValue<Option<Store>, LocalStorage>,
    pub status: RwSignal<SaveStatus>,
    pub summaries: RwSignal<Vec<DesignSummary>>,
    /// Feedback shown in the My designs panel (import errors, refused switches).
    pub message: RwSignal<Option<&'static str>>,
    /// The person's own plants (empty when storage is unavailable).
    pub plants: RwSignal<Vec<loma_core::model::PlantDef>>,
    autosave: StoredValue<Autosave, LocalStorage>,
}

impl Library {
    /// Start counting changes from the editor's current state (after opening a design).
    pub fn reset_autosave(&self, change_count: u64) {
        self.autosave.set_value(Autosave::new(change_count));
        self.status.set(if self.store.with_value(Option::is_some) {
            SaveStatus::Saved
        } else {
            SaveStatus::Unavailable
        });
    }
}

/// Parse a stored record, or describe why it can't be opened.
pub fn parse(record: &StoredDesign) -> Result<Document, String> {
    io::from_json(&record.json).map_err(|e| e.to_string())
}

fn summaries_of(records: &[StoredDesign]) -> Vec<DesignSummary> {
    records
        .iter()
        .map(|r| match parse(r) {
            Ok(doc) => summarize(&doc),
            Err(e) => summary_for_error(&r.id, &r.name, r.modified, &e),
        })
        .collect()
}

/// Re-read the list of stored designs.
pub async fn refresh_summaries(lib: Library) {
    let Some(store) = lib.store.get_value() else {
        return;
    };
    if let Ok(records) = store.list().await {
        lib.summaries.set(summaries_of(&records));
        spawn_local(crate::reminders::write_summary(records));
    }
}

/// Make sure the open design is safely stored before switching away from it.
/// Returns false (and says why) when switching would lose work.
pub async fn leave_current(lib: Library, state: RwSignal<EditorState>) -> bool {
    use loma_editor::strings::EN;
    let Some(store) = lib.store.get_value() else {
        lib.message.set(Some(EN.storage_needed));
        return false;
    };
    let (doc, count) = state.with_untracked(|s| (s.doc().clone(), s.change_count()));
    lib.autosave.update_value(|a| a.observe(count, now()));
    if !lib.autosave.with_value(Autosave::is_dirty) {
        return true; // already stored (or a blank design with nothing to lose)
    }
    lib.autosave.update_value(|a| a.started());
    let result = store.put(&doc).await;
    lib.autosave
        .update_value(|a| a.finished_at(count, result.is_ok(), now()));
    if result.is_err() {
        lib.status.set(SaveStatus::Unsaved);
        lib.message.set(Some(EN.switch_blocked));
        return false;
    }
    true
}

fn tick(lib: Library, state: RwSignal<EditorState>) {
    let (count, busy) = state.with_untracked(|s| (s.change_count(), s.is_busy()));
    let t = now();
    lib.autosave.update_value(|a| a.observe(count, t));
    let Some(store) = lib.store.get_value() else {
        if lib.autosave.with_value(Autosave::is_dirty) {
            lib.status.set(SaveStatus::Unavailable);
        }
        return;
    };
    if !lib.autosave.with_value(|a| a.due(t, busy)) {
        return;
    }
    lib.autosave.update_value(|a| a.started());
    if lib.status.get_untracked() != SaveStatus::Unsaved {
        lib.status.set(SaveStatus::Saving); // keep "will retry" steady while retrying
    }
    let doc = state.with_untracked(|s| s.doc().clone());
    spawn_local(async move {
        let result = store.put(&doc).await;
        let ok = result.is_ok();
        lib.autosave
            .update_value(|a| a.finished_at(count, ok, now()));
        lib.status.set(match result {
            Ok(()) => SaveStatus::Saved,
            Err(StorageError::Unavailable(_)) => SaveStatus::Unavailable,
            Err(_) => SaveStatus::Unsaved,
        });
        if ok {
            refresh_summaries(lib).await;
        }
    });
}

/// Open storage, reopen the most recently edited design and start autosaving.
pub fn provide_library(state: RwSignal<EditorState>) -> Library {
    let lib = Library {
        store: StoredValue::new_local(None),
        status: RwSignal::new(SaveStatus::Saved),
        summaries: RwSignal::new(Vec::new()),
        message: RwSignal::new(None),
        plants: RwSignal::new(Vec::new()),
        autosave: StoredValue::new_local(Autosave::new(0)),
    };
    provide_context(lib);
    let designs_open = RwSignal::new(false);
    provide_context(DesignsOpen(designs_open));
    provide_context(ImportMessage(lib.message));
    spawn_local(async move {
        let on_blocked = move || {
            lib.message
                .set(Some(loma_editor::strings::EN.update_blocked));
            designs_open.set(true);
        };
        let on_newer = move || {
            lib.store.set_value(None);
            lib.status.set(SaveStatus::Unavailable);
            lib.message
                .set(Some(loma_editor::strings::EN.newer_elsewhere));
            designs_open.set(true);
        };
        let store = match storage::open(on_blocked, on_newer).await {
            Ok(store) => store,
            Err(_) => {
                lib.status.set(SaveStatus::Unavailable);
                return;
            }
        };
        lib.store.set_value(Some(store.clone()));
        if lib.message.get_untracked() == Some(loma_editor::strings::EN.update_blocked) {
            lib.message.set(None); // the other tab let go; the update finished
        }
        if let Ok(plants) = store.list_plants().await {
            lib.plants.set(plants);
        }
        let Ok(records) = store.list().await else {
            lib.status.set(SaveStatus::Unavailable);
            return;
        };
        lib.summaries.set(summaries_of(&records));
        spawn_local(crate::reminders::write_summary(records.clone()));
        spawn_local(crate::photos::clean_up(
            store.clone(),
            records.clone(),
            state,
        ));
        // Only replace the blank start-up design if nothing has been drawn yet.
        let untouched = state.with_untracked(|s| s.change_count() == 0);
        if let Some(doc) = records.iter().find_map(|r| parse(r).ok())
            && untouched
        {
            state.update(|s| s.open_document(doc));
        }
        lib.reset_autosave(state.with_untracked(|s| s.change_count()));
    });
    let _ = set_interval_with_handle(move || tick(lib, state), Duration::from_millis(250));
    lib
}

/// Feedback from the last import (shown in the My designs panel).
#[derive(Clone, Copy)]
pub struct ImportMessage(pub RwSignal<Option<&'static str>>);

/// Whether the "My designs" panel is open.
#[derive(Clone, Copy)]
pub struct DesignsOpen(pub RwSignal<bool>);

fn current_id(state: RwSignal<EditorState>) -> String {
    state.with_untracked(|s| s.doc().id.to_string())
}

/// Open `doc` in the editor and start autosaving it from a clean slate.
fn show(lib: Library, state: RwSignal<EditorState>, doc: Document) {
    state.update(|s| s.open_document(doc));
    lib.reset_autosave(state.with_untracked(|s| s.change_count()));
}

/// Start a new design, blank or from a template (the current one is saved
/// first; nothing happens if it can't be).
/// Returns true when the new design is open.
pub async fn new_design_from(
    lib: Library,
    state: RwSignal<EditorState>,
    template: Option<loma_editor::templates::TemplateId>,
) -> bool {
    if !leave_current(lib, state).await {
        return false;
    }
    create_new(lib, state, template).await;
    true
}

/// Create, store and open a new design without touching the current one.
async fn create_new(
    lib: Library,
    state: RwSignal<EditorState>,
    template: Option<loma_editor::templates::TemplateId>,
) {
    lib.message.set(None);
    refresh_summaries(lib).await; // names must include a just-saved rename
    let names: Vec<String> = lib
        .summaries
        .with_untracked(|s| s.iter().map(|d| d.name.clone()).collect());
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let doc = match template {
        None => Document::new(loma_editor::library::next_design_name(&refs), now()),
        Some(id) => {
            let base = loma_editor::templates::templates()
                .into_iter()
                .find(|t| t.id == id)
                .map_or(loma_editor::strings::EN.new_design_name, |t| t.name);
            let name = loma_editor::library::next_name(base, &refs);
            loma_editor::templates::instantiate(id, &name, now())
        }
    };
    if let Some(store) = lib.store.get_value() {
        let _ = store.put(&doc).await;
    }
    show(lib, state, doc);
    refresh_summaries(lib).await;
}

/// Switch to a stored design (the current one is saved first).
/// Returns true when the design is open.
pub async fn open_design(lib: Library, state: RwSignal<EditorState>, id: String) -> bool {
    if id == current_id(state) {
        return true;
    }
    if !leave_current(lib, state).await {
        return false;
    }
    lib.message.set(None);
    let Some(store) = lib.store.get_value() else {
        return false;
    };
    let mut opened = false;
    if let Ok(Some(record)) = store.get(&id).await
        && let Ok(doc) = parse(&record)
    {
        show(lib, state, doc);
        opened = true;
    }
    refresh_summaries(lib).await;
    opened
}

/// Delete a stored design. Deleting the open one switches to the newest other
/// design, or a new one.
pub async fn delete_design(lib: Library, state: RwSignal<EditorState>, id: String) {
    let Some(store) = lib.store.get_value() else {
        return;
    };
    let deleting_open = id == current_id(state);
    if deleting_open {
        // the open design is going away: stop autosave from writing it back
        lib.reset_autosave(state.with_untracked(|s| s.change_count()));
    }
    let _ = store.delete(&id).await;
    if deleting_open {
        let next = match store.list().await {
            Ok(records) => records.iter().find_map(|r| parse(r).ok()),
            Err(_) => None,
        };
        match next {
            Some(doc) => show(lib, state, doc),
            None => {
                create_new(lib, state, None).await;
                return;
            }
        }
    }
    refresh_summaries(lib).await;
}

/// Import a `.loma.json` chosen by the person; never overwrites a stored design.
pub async fn import_file(
    lib: Library,
    state: RwSignal<EditorState>,
    message: RwSignal<Option<&'static str>>,
) {
    let Some(text) = crate::files::pick_file(".json,.loma.json,application/json").await else {
        return;
    };
    import_text(lib, state, &text, message).await;
}

/// Import a design from file contents (picked or dropped on the plan).
pub async fn import_text(
    lib: Library,
    state: RwSignal<EditorState>,
    text: &str,
    message: RwSignal<Option<&'static str>>,
) {
    use loma_editor::strings::EN;
    let doc = match io::from_json(text) {
        Ok(doc) => doc,
        Err(io::LoadError::TooNew(_)) => {
            message.set(Some(EN.too_new));
            return;
        }
        Err(_) => {
            message.set(Some(EN.import_failed));
            return;
        }
    };
    message.set(None);
    if !leave_current(lib, state).await {
        return;
    }
    let ids: Vec<uuid::Uuid> = lib.summaries.with_untracked(|s| {
        s.iter()
            .filter_map(|d| uuid::Uuid::parse_str(&d.id).ok())
            .collect()
    });
    let doc = loma_editor::library::prepare_import(doc, &ids, now());
    // store any photos the file carries before opening the design
    if let Some(store) = lib.store.get_value() {
        for image in io::extract_images(text) {
            let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(image.bytes.as_slice()));
            let options = web_sys::BlobPropertyBag::new();
            options.set_type(&image.mime);
            let stored =
                match web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options) {
                    Ok(blob) => store.put_image(&image.image_ref, &blob).await.is_ok(),
                    Err(_) => false,
                };
            if !stored {
                message.set(Some(EN.photo_not_saved));
            }
        }
    }
    // add the file's own plants the library doesn't have yet
    let incoming = loma_editor::custom_plants::new_from_import(
        &lib.plants.get_untracked(),
        &io::extract_plants(text),
    );
    if !incoming.is_empty() {
        // only plants that were really stored join the library
        let wanted = incoming.len();
        let mut kept = Vec::new();
        if let Some(store) = lib.store.get_value() {
            for p in incoming {
                if store.put_plant(&p).await.is_ok() {
                    kept.push(p);
                }
            }
        }
        if kept.len() < wanted {
            message.set(Some(EN.plants_not_saved));
        }
        lib.plants.update(|l| l.extend(kept));
    }
    if let Some(store) = lib.store.get_value()
        && store.put(&doc).await.is_err()
    {
        message.set(Some(EN.switch_blocked));
        return;
    }
    show(lib, state, doc);
    refresh_summaries(lib).await;
}

/// Download the open design as a `.loma.json` file.
pub async fn download_design(lib: Library, state: RwSignal<EditorState>) {
    let doc = state.with_untracked(|s| s.doc().clone());
    // carry the traced photo inside the file, if we have it
    let mut images = Vec::new();
    if let (Some(bg), Some(store)) = (doc.background.as_ref(), lib.store.get_value())
        && let Ok(Some(blob)) = store.get_image(&bg.image_ref).await
        && let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(blob.array_buffer()).await
    {
        images.push(io::EmbeddedImage {
            image_ref: bg.image_ref.clone(),
            mime: bg.mime.clone(),
            bytes: js_sys::Uint8Array::new(&buffer).to_vec(),
        });
    }
    // and the person's own plants the design uses
    let plants = lib
        .plants
        .with_untracked(|l| loma_editor::custom_plants::plants_used(&doc, l));
    if let Ok(json) = io::to_json_with_extras(&doc, &images, &plants) {
        let name = loma_editor::library::export_file_name(&doc.name, "loma.json");
        crate::files::download(
            &name,
            "application/json",
            crate::files::Download::Text(json),
        );
    }
}

/// Export the plan as SVG, or PNG (2400 px wide) when `png` is set.
pub async fn export_image(state: RwSignal<EditorState>, png: bool, style: PlanStyle) {
    let (name, bounds, north) = state.with_untracked(|s| {
        let b = s
            .doc()
            .objects
            .iter()
            .map(|o| loma_editor::objects::object_bounds_in(s.doc(), &o.kind))
            .reduce(|a, b| a.union(b));
        (s.doc().name.clone(), b, s.doc().north)
    });
    let Some(bounds) = bounds else { return };
    let framed = bounds.inflate(1000.0, 1000.0);
    let Some((svg, w, h)) = crate::files::plan_svg(state, framed, None, style) else {
        return;
    };
    let svg = loma_editor::compass::with_compass_in_corner(&svg, framed, bounds, north);
    if png {
        if let Some(blob) = crate::files::svg_to_png(&svg, 2400.0, h / w).await {
            let file = loma_editor::library::export_file_name(&name, "png");
            crate::files::download(&file, "image/png", crate::files::Download::Blob(blob));
        }
    } else {
        let file = loma_editor::library::export_file_name(&name, "svg");
        crate::files::download(&file, "image/svg+xml", crate::files::Download::Text(svg));
    }
}

#[component]
fn DesignRow(summary: DesignSummary) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let lib = expect_context::<Library>();
    let DesignsOpen(open) = expect_context::<DesignsOpen>();
    let confirming = RwSignal::new(false);
    let id = summary.id.clone();
    let is_current = {
        let id = id.clone();
        Memo::new(move |_| state.with(|s| s.doc().id.to_string() == id))
    };
    let can_open = summary.error.is_none();
    let detail = match (&summary.error, &summary.size) {
        (Some(_), _) => loma_editor::strings::EN.cant_open.to_string(),
        (None, Some(size)) => size.clone(),
        (None, None) => loma_editor::strings::EN.no_plot_yet.to_string(),
    };
    let when = loma_editor::library::relative_time(now(), summary.modified);
    let open_id = id.clone();
    let delete_id = id.clone();
    view! {
        <li class="design-row" class:current=move || is_current.get() class:broken=!can_open>
            <button class="design-open" disabled=!can_open aria-current=move || is_current.get().then_some("true")
                on:click=move |_| {
                    let id = open_id.clone();
                    spawn_local(async move {
                        if open_design(lib, state, id).await {
                            open.set(false); // stays open to show why if it didn't switch
                        }
                    });
                }>
                <span class="design-name">{summary.name.clone()}</span>
                <span class="design-meta">{detail}</span>
                <span class="design-when">{when}</span>
            </button>
            <Show when=move || !confirming.get() fallback=move || {
                let id = delete_id.clone();
                view! {
                    <div class="confirm">
                        <span>{loma_editor::strings::EN.delete_confirm}</span>
                        <button class="danger" on:click=move |_| {
                            let id = id.clone();
                            spawn_local(async move { delete_design(lib, state, id).await });
                        }>{loma_editor::strings::EN.delete_design}</button>
                        <button on:click=move |_| confirming.set(false)>{loma_editor::strings::EN.keep}</button>
                    </div>
                }
            }>
                <button class="icon-btn design-delete" aria-label=loma_editor::strings::EN.delete_design
                    data-tip=loma_editor::strings::EN.delete_design on:click=move |_| confirming.set(true)>
                    {crate::icons::icon(crate::icons::Icon::Delete)}
                </button>
            </Show>
        </li>
    }
}

/// The "My designs" card, opened from the title card.
#[component]
pub fn MyDesigns() -> impl IntoView {
    use loma_editor::strings::EN;
    let state = expect_context::<RwSignal<EditorState>>();
    let lib = expect_context::<Library>();
    let DesignsOpen(open) = expect_context::<DesignsOpen>();
    let install = expect_context::<crate::pwa::InstallPrompt>();
    let crate::templates::ChooserOpen(chooser) = expect_context::<crate::templates::ChooserOpen>();
    let name = Memo::new(move |_| state.with(|s| s.doc().name.clone()));
    let plot = Memo::new(move |_| {
        state.with(|s| {
            let units = s.doc().units;
            s.doc().objects.iter().find_map(|o| match &o.kind {
                ObjectKind::PlotBoundary { shape } => {
                    let b = shape.bounding_box();
                    Some(format!(
                        "{} × {}",
                        format_length(b.width(), units),
                        format_length(b.height(), units)
                    ))
                }
                _ => None,
            })
        })
    });
    let ImportMessage(message) = expect_context::<ImportMessage>();
    let close_on_escape = window_event_listener(leptos::ev::keydown, move |e| {
        if e.key() == "Escape" && open.get_untracked() {
            open.set(false);
        }
    });
    on_cleanup(move || close_on_escape.remove());
    let rows = move || {
        lib.summaries
            .get()
            .into_iter()
            .map(|summary| view! { <DesignRow summary=summary /> })
            .collect_view()
    };
    let look = expect_context::<crate::print_look::PrintLook>();
    let picture = move |png: bool| {
        let style = state.with_untracked(|s| look.now(s));
        spawn_local(export_image(state, png, style));
    };
    view! {
        <Show when=move || open.get()>
            <section class="card designs" aria-label=EN.my_designs>
                <div class="field design-title">
                    <label for="design-name">{EN.rename}</label>
                    <input id="design-name" type="text" prop:value=move || name.get()
                        on:change=move |e| {
                            let value = event_target_value(&e);
                            state.update(|s| s.rename(&value, now()));
                        } />
                    <small>{move || plot.get().unwrap_or_else(|| EN.no_plot_yet.to_string())}</small>
                </div>
                <button class="new-design" on:click=move |_| {
                    open.set(false);
                    chooser.set(true);
                }>{crate::icons::icon(crate::icons::Icon::Leaf)}{EN.new_design}</button>
                {move || install.0.get().is_some().then(|| view! {
                    <button class="install-app" on:click=move |_| crate::pwa::install(install)>
                        {crate::icons::icon(crate::icons::Icon::Plus)}{EN.install_app}
                    </button>
                })}
                <h3>{EN.my_designs}</h3>
                <ul class="design-list">{rows}</ul>
                <div class="file-actions">
                    <button on:click=move |_| spawn_local(async move { import_file(lib, state, message).await })>
                        {EN.import_file}
                    </button>
                    <button on:click=move |_| spawn_local(download_design(lib, state))>{EN.export_file}</button>
                </div>
                <div class="picture-actions">
                    <h3>{EN.pictures}</h3>
                    <crate::print_look::LookControls />
                    <div class="file-actions">
                    <button on:click=move |_| picture(false)>
                        {EN.export_svg}
                    </button>
                    <button on:click=move |_| picture(true)>
                        {EN.export_png}
                    </button>
                    </div>
                </div>
                {move || message.get().map(|m| view! { <p class="file-message" role="alert">{m}</p> })}
            </section>
        </Show>
    }
}
