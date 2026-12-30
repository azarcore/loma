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
use loma_editor::strings::EN;

use crate::app::now;
use crate::storage::{self, StorageError, Store, StoredDesign};
use wasm_bindgen::JsCast;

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
    /// The open design's stamp when this tab last read or stored it.
    known: StoredValue<Option<String>, LocalStorage>,
    designs_open: RwSignal<bool>,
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

    /// True while the open design has changes that aren't stored.
    fn has_unsaved(&self, state: RwSignal<EditorState>) -> bool {
        let count = state.with_untracked(|s| s.change_count());
        self.autosave.update_value(|a| a.observe(count, now()));
        self.autosave.with_value(Autosave::is_dirty)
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

/// Store the open design as it is now. If another tab changed or deleted it
/// since, go on with a copy, so neither version is lost.
async fn save_open(
    lib: Library,
    state: RwSignal<EditorState>,
    store: &Store,
) -> Result<(), StorageError> {
    loop {
        let (doc, count) = state.with_untracked(|s| (s.doc().clone(), s.change_count()));
        lib.autosave.update_value(|a| a.started());
        let result = store.put(&doc, lib.known.get_value().as_deref()).await;
        let still_open = state.with_untracked(|s| s.doc().id == doc.id);
        let why = match result {
            Err(StorageError::Changed) => EN.changed_elsewhere,
            Err(StorageError::Deleted) => EN.deleted_elsewhere,
            // another design was opened meanwhile, with a count of its own
            _ if !still_open => return result.map(|_| ()),
            _ => {
                lib.autosave
                    .update_value(|a| a.finished_at(count, result.is_ok(), now()));
                return result.map(|stamp| lib.known.set_value(Some(stamp)));
            }
        };
        if still_open {
            let copy = uuid::Uuid::new_v4();
            crate::garden::copy_part(doc.id, copy);
            lib.known.set_value(None);
            state.update(|s| s.become_copy(copy));
            lib.message.set(Some(why));
            lib.designs_open.set(true);
        }
    }
}

/// Make sure the open design is safely stored before switching away from it.
/// Returns false (and says why) when switching would lose work.
pub async fn leave_current(lib: Library, state: RwSignal<EditorState>) -> bool {
    let Some(store) = lib.store.get_value() else {
        lib.message.set(Some(EN.storage_needed));
        return false;
    };
    // again if it changed while it was being stored
    while lib.has_unsaved(state) {
        if save_open(lib, state, &store).await.is_err() {
            lib.status.set(SaveStatus::Unsaved);
            lib.message.set(Some(EN.switch_blocked));
            return false;
        }
    }
    true
}

/// Start storing the open design now.
fn save_now(lib: Library, state: RwSignal<EditorState>, store: Store) {
    spawn_local(async move {
        let result = save_open(lib, state, &store).await;
        let ok = result.is_ok();
        lib.status.set(match result {
            // changed again while it was being stored
            Ok(()) if lib.has_unsaved(state) => SaveStatus::Saving,
            Ok(()) => SaveStatus::Saved,
            Err(StorageError::Unavailable(_)) => SaveStatus::Unavailable,
            Err(_) => SaveStatus::Unsaved,
        });
        if ok {
            refresh_summaries(lib).await;
        }
    });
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
    if lib.autosave.with_value(|a| a.due(t, busy)) {
        save_now(lib, state, store);
    }
}

/// Say "Saving…" from the moment something changes, and don't lose the last
/// change when the page is hidden or left.
fn keep_last_change(lib: Library, state: RwSignal<EditorState>) {
    let count = Memo::new(move |_| state.with(|s| s.change_count()));
    Effect::new(move |_| {
        count.get();
        // "will retry" and "unavailable" stay until a save works
        if lib.has_unsaved(state) && lib.status.get_untracked() == SaveStatus::Saved {
            lib.status.set(SaveStatus::Saving);
        }
    });
    let hurry = move || {
        let unsaved = lib.has_unsaved(state);
        if unsaved && let Some(store) = lib.store.get_value() {
            save_now(lib, state, store);
        }
        unsaved
    };
    let _ = window_event_listener(leptos::ev::visibilitychange, move |_| {
        if document().visibility_state() == web_sys::VisibilityState::Hidden {
            hurry();
        }
    });
    let _ = window_event_listener(leptos::ev::beforeunload, move |e| {
        // a value typed in a box counts once the box is left
        if let Some(el) = document().active_element()
            && let Ok(el) = el.dyn_into::<web_sys::HtmlElement>()
        {
            let _ = el.blur();
        }
        // a save started now may not finish, so the browser asks first
        if hurry() {
            e.prevent_default();
            e.set_return_value("unsaved"); // older browsers
        }
    });
}

/// Open storage, reopen the most recently edited design and start autosaving.
pub fn provide_library(state: RwSignal<EditorState>) -> Library {
    let designs_open = RwSignal::new(false);
    let lib = Library {
        store: StoredValue::new_local(None),
        status: RwSignal::new(SaveStatus::Saved),
        summaries: RwSignal::new(Vec::new()),
        message: RwSignal::new(None),
        plants: RwSignal::new(Vec::new()),
        autosave: StoredValue::new_local(Autosave::new(0)),
        known: StoredValue::new_local(None),
        designs_open,
    };
    provide_context(lib);
    provide_context(DesignsOpen(designs_open));
    provide_context(ImportMessage(lib.message));
    spawn_local(async move {
        let on_blocked = move || {
            lib.message.set(Some(EN.update_blocked));
            designs_open.set(true);
        };
        let on_newer = move || {
            lib.store.set_value(None);
            lib.status.set(SaveStatus::Unavailable);
            lib.message.set(Some(EN.newer_elsewhere));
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
        if lib.message.get_untracked() == Some(EN.update_blocked) {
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
        // Only replace the blank start-up design if nothing has been drawn yet,
        // or is being drawn.
        // Otherwise it goes on being saved like any other.
        if state.with_untracked(|s| s.change_count() == 0 && !s.is_busy()) {
            match newest(&records) {
                Some((doc, stamp)) => show(lib, state, doc, Some(stamp)),
                None => lib.reset_autosave(0),
            }
        }
    });
    keep_last_change(lib, state);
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

/// The most recently changed design that opens, and its stamp.
fn newest(records: &[StoredDesign]) -> Option<(Document, String)> {
    records
        .iter()
        .find_map(|r| Some((parse(r).ok()?, r.stamp.clone())))
}

/// Open `doc` in the editor and start autosaving it from a clean slate.
/// `known` is its stamp, None if it isn't stored.
fn show(lib: Library, state: RwSignal<EditorState>, doc: Document, known: Option<String>) {
    lib.known.set_value(known);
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
    lib.message.set(None);
    if !leave_current(lib, state).await {
        return false;
    }
    let (doc, stamp) = make_new(lib, template).await;
    // the current design may have changed while the new one was being stored
    if !leave_current(lib, state).await {
        return false;
    }
    show_new(lib, state, doc, stamp).await;
    true
}

/// Create and store a new design. No stamp: it couldn't be stored.
async fn make_new(
    lib: Library,
    template: Option<loma_editor::templates::TemplateId>,
) -> (Document, Option<String>) {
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
                .map_or(EN.new_design_name, |t| t.name);
            let name = loma_editor::library::next_name(base, &refs);
            loma_editor::templates::instantiate(id, &name, now())
        }
    };
    let stamp = match lib.store.get_value() {
        Some(store) => store.put_new(&doc).await.ok(),
        None => None,
    };
    (doc, stamp)
}

/// Open a design from `make_new`.
async fn show_new(
    lib: Library,
    state: RwSignal<EditorState>,
    doc: Document,
    stamp: Option<String>,
) {
    let stored = stamp.is_some();
    show(lib, state, doc, stamp);
    if !stored && lib.store.with_value(Option::is_some) {
        lib.autosave.update_value(Autosave::unstored);
        lib.status.set(SaveStatus::Unsaved);
    }
    refresh_summaries(lib).await;
}

/// Switch to a stored design (the current one is saved first).
/// Returns true when the design is open.
pub async fn open_design(lib: Library, state: RwSignal<EditorState>, id: String) -> bool {
    if id == current_id(state) {
        return true;
    }
    lib.message.set(None);
    if !leave_current(lib, state).await {
        return false;
    }
    let Some(store) = lib.store.get_value() else {
        return false;
    };
    let mut opened = false;
    if let Ok(Some(record)) = store.get(&id).await
        && let Ok(doc) = parse(&record)
        // the current design may have changed while this one was being read
        && leave_current(lib, state).await
    {
        show(lib, state, doc, Some(record.stamp));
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
    lib.message.set(None);
    let deleting_open = id == current_id(state);
    if deleting_open {
        // the open design is going away: stop autosave from writing it back
        lib.reset_autosave(state.with_untracked(|s| s.change_count()));
    }
    let _ = store.delete(&id).await;
    if deleting_open {
        let next = match store.list().await {
            Ok(records) => newest(&records),
            Err(_) => None,
        };
        match next {
            Some((doc, stamp)) => show(lib, state, doc, Some(stamp)),
            None => {
                let (doc, stamp) = make_new(lib, None).await;
                show_new(lib, state, doc, stamp).await;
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
    match crate::files::pick_file(".json,.loma.json,application/json").await {
        Ok(Some(text)) => import_text(lib, state, &text, message).await,
        Ok(None) => {}
        Err(_) => message.set(Some(EN.import_failed)),
    }
}

/// Import a design from file contents (picked or dropped on the plan).
pub async fn import_text(
    lib: Library,
    state: RwSignal<EditorState>,
    text: &str,
    message: RwSignal<Option<&'static str>>,
) {
    let doc = match io::from_json(text) {
        Ok(doc) => doc,
        Err(io::LoadError::TooNew(_)) => {
            message.set(Some(EN.too_new));
            return;
        }
        Err(io::LoadError::TooBig) => {
            message.set(Some(EN.too_big));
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
    let mut doc = loma_editor::library::prepare_import(doc, &[], now());
    // store any photos the file carries before opening the design
    if let Some(store) = lib.store.get_value() {
        let images = io::extract_images(text);
        for image in loma_editor::library::fresh_images(&mut doc, images, now()) {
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
    let mut stamp = None;
    if let Some(store) = lib.store.get_value() {
        let mut stored = store.put_new(&doc).await;
        if stored == Err(StorageError::Changed) {
            // it's here already: keep both
            doc = loma_editor::library::prepare_import(doc.clone(), &[doc.id], now());
            stored = store.put_new(&doc).await;
        }
        match stored {
            Ok(s) => stamp = Some(s),
            Err(_) => {
                message.set(Some(EN.switch_blocked));
                return;
            }
        }
    }
    // the current design may have changed while this one was being stored
    if leave_current(lib, state).await {
        show(lib, state, doc, stamp);
    }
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
            .view()
            .objects
            .iter()
            .map(|o| loma_editor::objects::object_bounds_in(s.doc(), o))
            .reduce(|a, b| a.union(b));
        (s.plan_title(), b, s.doc().north)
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
        (Some(_), _) => EN.cant_open.to_string(),
        (None, Some(size)) => size.clone(),
        (None, None) => EN.no_plot_yet.to_string(),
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
                        // stays open while there is something to say
                        if open_design(lib, state, id).await && lib.message.get_untracked().is_none() {
                            open.set(false);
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
                        <span>{EN.delete_confirm}</span>
                        <button class="danger" on:click=move |_| {
                            let id = id.clone();
                            spawn_local(async move { delete_design(lib, state, id).await });
                        }>{EN.delete_design}</button>
                        <button on:click=move |_| confirming.set(false)>{EN.keep}</button>
                    </div>
                }
            }>
                <button class="icon-btn design-delete" aria-label=EN.delete_design
                    data-tip=EN.delete_design on:click=move |_| confirming.set(true)>
                    {crate::icons::icon(crate::icons::Icon::Delete)}
                </button>
            </Show>
        </li>
    }
}

/// The "My designs" card, opened from the title card.
#[component]
pub fn MyDesigns() -> impl IntoView {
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
