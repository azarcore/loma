#![forbid(unsafe_code)]

mod app;
mod automations;
mod calendar;
mod canvas;
mod care;
mod catalog;
mod devices;
mod files;
mod floors;
mod garden;
mod hub;
mod icons;
mod inspector;
mod layers;
mod library;
mod list;
mod more_menu;
mod phone_bar;
mod photos;
mod plan_art;
mod print;
mod print_look;
mod pwa;
mod reminders;
mod size_box;
mod status_bar;
mod storage;
mod sunmap;
mod templates;
mod tips;
mod tool_panel;
mod top_bar;
mod trace;
mod view3d;
mod workspace;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
