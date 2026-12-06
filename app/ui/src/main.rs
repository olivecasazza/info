//! Dioxus web frontend for the info site.
//!
//! The workspace shell (floating/tiling panels, traffic lights, dock, layout
//! persistence) comes from `panel-kit`; this crate supplies a base dashboard
//! plus per-project resource panels ported from the old Nuxt components:
//!
//! - **Info** — `ExperienceList.vue`: the experience list.
//! - **Projects** — the site's history as a trace rail, each project a branch.
//! - **Featured** — workspace context; demos/pages open as separate panels.

use std::collections::HashSet;
use std::rc::Rc;

use dioxus::prelude::*;
use panel_kit::widgets::trace::{Trace, TraceRail};
use panel_kit::{
    bevy::{get_bevy_handle, BevyCanvas, BEVY_CSS},
    LayoutBuilder, PanelKind, PanelWin, WinState, CSS,
};
use panel_kit_core::frame::{Placement, TileFillOrder};
use panel_kit_core::widgets::trace::{
    facts::Expansion,
    query::GraphState,
    rails::{chip_text, vertical_for, vertical_with, LaneColumns, RailOptions, RailView, Stamp},
    sample, time, Edge, EdgeKind, Event as TraceEvent, EventKind, ItemRef, Lane, LaneKind, Micros,
    SessionTree, Source, Tone,
};
use panel_kit_core::{Mode, SurfaceClass};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

mod workspace;
fn main() {
    dioxus::launch(App);
}

// ─────────────────────────────────────────────────────────────────────────────
// JS Interop for Demo Controls
// ─────────────────────────────────────────────────────────────────────────────

/// Get a property from a JS object
fn js_get_f32(obj: &JsValue, prop: &str) -> Option<f32> {
    js_sys::Reflect::get(obj, &JsValue::from_str(prop))
        .ok()
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
}

fn js_get_bool(obj: &JsValue, prop: &str) -> Option<bool> {
    js_sys::Reflect::get(obj, &JsValue::from_str(prop))
        .ok()
        .and_then(|v| v.as_bool())
}

fn js_get_usize(obj: &JsValue, prop: &str) -> Option<usize> {
    js_sys::Reflect::get(obj, &JsValue::from_str(prop))
        .ok()
        .and_then(|v| v.as_f64())
        .map(|v| v as usize)
}

fn js_get_u32(obj: &JsValue, prop: &str) -> Option<u32> {
    js_sys::Reflect::get(obj, &JsValue::from_str(prop))
        .ok()
        .and_then(|v| v.as_f64())
        .map(|v| v as u32)
}

/// Set a property on a JS object
fn js_set(obj: &JsValue, prop: &str, val: &JsValue) {
    let _ = js_sys::Reflect::set(obj, &JsValue::from_str(prop), val);
}

/// Call a method on a JS object
fn js_call_method(obj: &JsValue, method: &str) {
    if let Ok(func) = js_sys::Reflect::get(obj, &JsValue::from_str(method)) {
        if let Ok(f) = func.dyn_into::<js_sys::Function>() {
            let _ = f.call0(obj);
        }
    }
}

fn apply_pipedream_pixelation(canvas_id: &str, factor: f32) {
    let factor = factor.clamp(1.0, 4.0);
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Some(element) = document.get_element_by_id(canvas_id) else {
        return;
    };
    let pct = 100.0 / factor;
    let style = format!(
        "width: {pct}% !important; height: {pct}% !important; display: block; transform: scale({factor}); transform-origin: top left; image-rendering: pixelated; image-rendering: crisp-edges;"
    );
    let _ = element.set_attribute("style", &style);
}

fn js_call_string(obj: &JsValue, method: &str) -> Option<String> {
    let func = js_sys::Reflect::get(obj, &JsValue::from_str(method)).ok()?;
    let f = func.dyn_into::<js_sys::Function>().ok()?;
    f.call0(obj).ok()?.as_string()
}

fn js_call_species_value(obj: &JsValue, id: &str, field: &str, value: f32) {
    if let Ok(func) = js_sys::Reflect::get(obj, &JsValue::from_str("set_species_value")) {
        if let Ok(f) = func.dyn_into::<js_sys::Function>() {
            let _ = f.call3(
                obj,
                &JsValue::from_str(id),
                &JsValue::from_str(field),
                &JsValue::from_f64(value as f64),
            );
        }
    }
}

#[derive(Clone, PartialEq)]
struct SpeciesConfigUi {
    id: String,
    probability: f32,
    neighbor_distance: f32,
    desired_separation: f32,
    separation_multiplier: f32,
    alignment_multiplier: f32,
    cohesion_multiplier: f32,
    max_speed: f32,
    max_force: f32,
    bird_size: f32,
    color_r: f32,
    color_g: f32,
    color_b: f32,
}

fn reflect_f32(obj: &JsValue, field: &str) -> f32 {
    js_sys::Reflect::get(obj, &JsValue::from_str(field))
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32
}

fn reflect_string(obj: &JsValue, field: &str) -> String {
    js_sys::Reflect::get(obj, &JsValue::from_str(field))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

fn parse_species_json(json: &str) -> Vec<SpeciesConfigUi> {
    let Ok(parsed) = js_sys::JSON::parse(json) else {
        return Vec::new();
    };
    let array = js_sys::Array::from(&parsed);
    array
        .iter()
        .map(|item| SpeciesConfigUi {
            id: reflect_string(&item, "id"),
            probability: reflect_f32(&item, "probability"),
            neighbor_distance: reflect_f32(&item, "neighbor_distance"),
            desired_separation: reflect_f32(&item, "desired_separation"),
            separation_multiplier: reflect_f32(&item, "separation_multiplier"),
            alignment_multiplier: reflect_f32(&item, "alignment_multiplier"),
            cohesion_multiplier: reflect_f32(&item, "cohesion_multiplier"),
            max_speed: reflect_f32(&item, "max_speed"),
            max_force: reflect_f32(&item, "max_force"),
            bird_size: reflect_f32(&item, "bird_size"),
            color_r: reflect_f32(&item, "color_r"),
            color_g: reflect_f32(&item, "color_g"),
            color_b: reflect_f32(&item, "color_b"),
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Panels
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Panel {
    Info,
    Projects,
    Featured,
    BirdNix,
    Consortium,
    Hephaestus,
    FlockDemo,
    PipedreamDemo,
    Spot,
    NotebookKinematics,
    NotebookInverseKinematics,
    NotebookWigglystuff,
    PanelKitPage,
    PanelKitWebDemo,
    PanelKitTuiDemo,
}

impl PanelKind for Panel {
    fn title(self) -> &'static str {
        match self {
            Panel::Info => "info",
            Panel::Projects => "projects",
            Panel::Featured => "featured",
            Panel::BirdNix => "bird-nix",
            Panel::Consortium => "consortium",
            Panel::Hephaestus => "hephaestus",
            Panel::FlockDemo => "flocking demo",
            Panel::PipedreamDemo => "conduit demo",
            Panel::Spot => "spot gym",
            Panel::NotebookKinematics => "kinematics notebook",
            Panel::NotebookInverseKinematics => "inverse kinematics notebook",
            Panel::NotebookWigglystuff => "wigglystuff notebook",
            Panel::PanelKitPage => "panel-kit page",
            Panel::PanelKitWebDemo => "panel-kit web demo",
            Panel::PanelKitTuiDemo => "panel-kit terminal demo",
        }
    }
}

const BIRD_NIX_RESOURCES: &[Panel] = &[Panel::BirdNix];
const CONSORTIUM_RESOURCES: &[Panel] = &[Panel::Consortium];
const HEPHAESTUS_RESOURCES: &[Panel] = &[Panel::Hephaestus];
const FLOCK_RESOURCES: &[Panel] = &[Panel::FlockDemo];
const PIPEDREAM_RESOURCES: &[Panel] = &[Panel::PipedreamDemo];
const SPOT_RESOURCES: &[Panel] = &[Panel::Spot];
const KINEMATICS_RESOURCES: &[Panel] = &[Panel::NotebookKinematics];
const INVERSE_KINEMATICS_RESOURCES: &[Panel] = &[Panel::NotebookInverseKinematics];
const WIGGLYSTUFF_RESOURCES: &[Panel] = &[Panel::NotebookWigglystuff];
const PANEL_KIT_RESOURCES: &[Panel] = &[Panel::PanelKitPage];
const ALL_PROJECT_RESOURCES: &[Panel] = &[
    Panel::BirdNix,
    Panel::Consortium,
    Panel::Hephaestus,
    Panel::FlockDemo,
    Panel::PipedreamDemo,
    Panel::Spot,
    Panel::NotebookKinematics,
    Panel::NotebookInverseKinematics,
    Panel::NotebookWigglystuff,
    Panel::PanelKitPage,
    Panel::PanelKitWebDemo,
    Panel::PanelKitTuiDemo,
];

/// Panels with stateful DOM/WASM runtimes (WebGL contexts, Pyodide WASM runtimes,
/// or iframe embeddings) that must stay mounted under `display: none` when minimized.
fn is_keep_mounted(kind: Panel) -> bool {
    matches!(
        kind,
        Panel::Projects
            | Panel::Featured
            | Panel::FlockDemo
            | Panel::PipedreamDemo
            | Panel::Spot
            | Panel::NotebookKinematics
            | Panel::NotebookInverseKinematics
            | Panel::NotebookWigglystuff
            | Panel::PanelKitWebDemo
            | Panel::PanelKitTuiDemo
    )
}

fn default_layout() -> Vec<PanelWin<Panel>> {
    let mut b = LayoutBuilder::new();
    vec![
        b.at(Panel::Info, 16.0, 16.0, 360.0, 360.0)
            .with_tile(2, 1),
        b.at(Panel::Projects, 16.0, 392.0, 360.0, 260.0)
            .with_tile(2, 1),
    ]
}

const LAYOUT_KEY: &str = "info_layout_v12";

// ─────────────────────────────────────────────────────────────────────────────
// App
// ─────────────────────────────────────────────────────────────────────────────

#[component]
fn App() -> Element {
    let workspace = workspace::state::use_panel_workspace(
        LAYOUT_KEY,
        default_layout,
        Mode::Tiling,
        workspace::catalog::app_catalog,
        TileFillOrder::ColumnMajor,
    );
    workspace::state::mount_viewport_observer(&workspace);
    workspace::state::drive_tile_drag(&workspace);

    use_hook({
        let workspace = workspace.clone();
        move || {
            let route_resources = current_path_resources();
            if !route_resources.is_empty() {
                open_project_resources(&workspace, route_resources);
            } else if let Some((_, project)) = random_project() {
                open_project_resources(&workspace, resources_for_project(project.link));
            }
        }
    });

    let emit = workspace::events::workspace_event_handler(&workspace);
    let snapshot = workspace.snapshot.read();
    let mut scratch = workspace.scratch.borrow_mut();
    let frame = workspace::state::project_workspace(&workspace, &snapshot, &mut scratch);
    let root_class = panel_kit::widgets::root::root_class(&frame);
    let workspace_class = workspace::state::workspace_area_class(&frame);
    let workspace_style = frame
        .tile_grid
        .map(panel_kit::widgets::root::tile_grid_style)
        .unwrap_or_default();

    let pointer_move_workspace = workspace.clone();
    let pointer_up_workspace = workspace.clone();
    let pointer_cancel_workspace = workspace.clone();
    let key_workspace = workspace.clone();
    let wheel_workspace = workspace.clone();
    let visible = frame.panels.iter().copied().map(|p| (p, false));
    let hidden = snapshot.panels.iter().copied().enumerate()
        .filter(|(idx, p)| {
            is_keep_mounted(p.kind)
                && frame.panels.iter().all(|vis| vis.source_index != *idx)
        })
        .map(|(idx, p)| {
            let region = panel_kit_core::Region::new(p.x, p.y, p.w, p.h);
            (
                panel_kit_core::frame::PanelProjection {
                    source_index: idx,
                    key: p.kind,
                    region,
                    placement: panel_kit_core::frame::Placement::Floating,
                    z: p.z,
                    state: p.state,
                    focused: snapshot.focused == Some(p.kind),
                    pointer_dragging: snapshot.drag.map(|d| d.idx) == Some(idx),
                    slot: region,
                    tile_role: panel_kit_core::tile_drag::TileRole::Resting,
                    lift: 0.0,
                    chrome: panel_kit_core::frame::PanelChromeProjection {
                        outer: region,
                        body: region,
                        header_hit: panel_kit_core::Region::default(),
                        mode_hit: None,
                        minimize_hit: None,
                        maximize_hit: None,
                        resize_hit: None,
                    },
                },
                true,
            )
        });

    let all_panels: Vec<_> = visible
        .chain(hidden)
        .filter_map(|(panel, hidden)| {
            workspace.catalog.get(panel.key).map(|meta| (panel, meta, hidden))
        })
        .collect();

    rsx! {
        style { {CSS} }
        style { {BEVY_CSS} }
        style { {APP_CSS} }
        div {
            class: "{root_class}",
            tabindex: "0",
            onpointermove: move |event: PointerEvent| {
                workspace::events::handle_pointer_move(&pointer_move_workspace, &event)
            },
            onpointerup: move |event: PointerEvent| {
                workspace::events::handle_pointer_up(&pointer_up_workspace, &event)
            },
            onpointercancel: move |event: PointerEvent| {
                workspace::events::handle_pointer_cancel(&pointer_cancel_workspace, &event)
            },
            onkeydown: move |event: KeyboardEvent| {
                workspace::events::handle_key(&key_workspace, &event)
            },
            div {
                class: "{workspace_class}",
                style: "{workspace_style}",
                onwheel: move |event: WheelEvent| {
                    workspace::events::handle_wheel(&wheel_workspace, &event)
                },
                for (panel, meta, hidden) in all_panels {
                    div {
                        key: "{meta.slug}",
                        class: if hidden { "pk-keepalive-slot pk-keepalive-hidden" } else { "pk-keepalive-slot" },
                        style: if hidden { "display: none;" } else { "" },
                        {
                            let panel_class = format!("panel-{}", meta.slug);
                            panel_kit::widgets::panel::panel_shell_with_events(
                                panel,
                                Some(&panel_class),
                                rsx! {
                                    {panel_kit::widgets::panel::panel_chrome_with_events(
                                        panel,
                                        meta,
                                        emit,
                                        Some(panel_kit::widgets::panel::traffic_lights(panel, emit)),
                                        None,
                                    )}
                                    {panel_kit::widgets::panel::panel_body(render_panel_body(
                                        panel.key,
                                        &workspace,
                                    ))}
                                    {panel_kit::widgets::panel::resize_grip(panel, emit)}
                                },
                                emit,
                            )
                        }
                    }
                }
            }
            {panel_kit::widgets::dock::dock(frame.dock, &workspace.catalog, emit, None)}
        }
    }
}

fn render_panel_body(
    kind: Panel,
    workspace: &workspace::state::PanelWorkspace<Panel>,
) -> Element {
    match kind {
        Panel::Info => info_body(),
        Panel::Projects => projects_panel(workspace),
        Panel::Featured => featured_body(),
        Panel::BirdNix => bird_nix(),
        Panel::Consortium => consortium(),
        Panel::Hephaestus => hephaestus(),
        Panel::FlockDemo => flock_demo(),
        Panel::PipedreamDemo => pipedream_demo(),
        Panel::Spot => spot(),
        Panel::NotebookKinematics => notebook_panel("kinematics", "Kinematics"),
        Panel::NotebookInverseKinematics => notebook_panel(
            "inverse-kinematic-approximations",
            "Inverse Kinematics Approximation",
        ),
        Panel::NotebookWigglystuff => notebook_panel("wigglystuff", "Wigglystuff Demos"),
        Panel::PanelKitPage => panel_kit_page(workspace),
        Panel::PanelKitWebDemo => panel_kit_web_demo(),
        Panel::PanelKitTuiDemo => panel_kit_tui_demo(),
    }
}

fn resources_for_project(link: &str) -> &'static [Panel] {
    match link {
        "/lib/bird-nix" => BIRD_NIX_RESOURCES,
        "/lib/consortium" => CONSORTIUM_RESOURCES,
        "/src/hephaestus" => HEPHAESTUS_RESOURCES,
        "/src/flock" => FLOCK_RESOURCES,
        "/src/pipedream" => PIPEDREAM_RESOURCES,
        "/src/spot" | "/src/spot/" => SPOT_RESOURCES,
        "/src/panel-kit" => PANEL_KIT_RESOURCES,
        "/projects/notebooks/kinematics" => KINEMATICS_RESOURCES,
        "/projects/notebooks/inverse-kinematic-approximations" => INVERSE_KINEMATICS_RESOURCES,
        "/projects/notebooks/wigglystuff"
        | "/projects/notebooks/parallelcoords"
        | "/projects/notebooks/treemap"
        | "/projects/notebooks/polynomials" => WIGGLYSTUFF_RESOURCES,
        _ => &[],
    }
}

fn random_project() -> Option<(&'static str, &'static info_core::Project)> {
    let total = info_core::project_count();
    if total == 0 {
        return None;
    }

    let idx = (js_sys::Math::random() * total as f64).floor() as usize;
    info_core::project_at(idx)
}

fn current_path_resources() -> &'static [Panel] {
    web_sys::window()
        .and_then(|w: web_sys::Window| w.location().pathname().ok())
        .map(|path| resources_for_project(&path))
        .unwrap_or(&[])
}

fn resource_panel_default(kind: Panel, index: usize, total: usize, z: i32) -> PanelWin<Panel> {
    let total = total.max(1);
    let primary = index == 0;
    // Keep the right-hand project column's row heights aligned with the
    // left-hand info/projects column: the left column is info (2 rows) over
    // projects (1 row), so project resources stack into the same 3-row band
    // one column over. A lone random project takes the full column height;
    // the featured resource takes the top two rows and any additional
    // resources share the bottom row.
    let (tile_w, tile_h) = if total == 1 {
        (2, 2)
    } else if primary {
        (2, 1)
    } else {
        (2, 1)
    };

    PanelWin {
        kind,
        x: 16.0,
        y: 16.0,
        w: 760.0,
        h: 560.0,
        state: WinState::Floating,
        z,
        tile_w: 1,
        tile_h: 2,
    }
    .with_tile(tile_w, tile_h)
}

fn open_project_resources(
    workspace: &workspace::state::PanelWorkspace<Panel>,
    resources: &'static [Panel],
) {
    if resources.is_empty() {
        return;
    }

    workspace::state::mutate_snapshot(workspace, |snapshot| {
        snapshot.preferred_mode = Mode::Tiling;
        snapshot
            .panels
            .retain(|panel| !ALL_PROJECT_RESOURCES.contains(&panel.kind));

        let mut z = snapshot.panels.iter().map(|panel| panel.z).max().unwrap_or(0) + 1;
        for (index, kind) in resources.iter().copied().enumerate() {
            snapshot
                .panels
                .push(resource_panel_default(kind, index, resources.len(), z));
            z += 1;
        }
    });
}

/// Bring one panel forward without disturbing the others: open it if the
/// layout has never held it, otherwise restore and raise it.
fn reveal_panel(workspace: &workspace::state::PanelWorkspace<Panel>, kind: Panel) {
    workspace::state::mutate_snapshot(workspace, |snapshot| {
        snapshot.preferred_mode = Mode::Tiling;
        let z = snapshot.panels.iter().map(|panel| panel.z).max().unwrap_or(0) + 1;
        match snapshot.panels.iter_mut().find(|panel| panel.kind == kind) {
            Some(panel) => {
                panel.state = WinState::Floating;
                panel.z = z;
            }
            None => {
                let mut win = resource_panel_default(kind, 0, 1, z);
                win.state = WinState::Floating;
                snapshot.panels.push(win);
            }
        }
    });
}

/// Brings a panel forward in `workspace`; see [`reveal_panel`].
fn panel_revealer(workspace: &workspace::state::PanelWorkspace<Panel>) -> EventHandler<Panel> {
    let workspace = workspace.clone();
    EventHandler::new(move |kind| reveal_panel(&workspace, kind))
}

/// The two ways to run panel-kit's own demo, offered wherever it is described.
fn demo_actions(reveal: EventHandler<Panel>, class: &'static str) -> Element {
    rsx! {
        div { class: "{class}",
            button {
                class: "proj-act",
                onclick: move |_| reveal.call(Panel::PanelKitWebDemo),
                "↳ web demo"
            }
            button {
                class: "proj-act",
                onclick: move |_| reveal.call(Panel::PanelKitTuiDemo),
                "↳ terminal demo"
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Projects Panel — the site's history as a trunk, each project a branch
// ─────────────────────────────────────────────────────────────────────────────

/// Trace item of the projects rail: the site itself, whose history is the
/// trunk every project branches from.
const SITE_ITEM: &str = "info";

/// One trace for a rail: its events, the item they belong to, and the
/// branches they sit on.
struct TraceData {
    events: Vec<TraceEvent>,
    item: ItemRef,
    tree: SessionTree,
}

/// Lay `data` out as a closed rail under `options`.
fn rail_view(data: &TraceData, options: &RailOptions) -> RailView {
    vertical_for(&data.events, &data.item, &data.tree, &Expansion::new(), options)
        .view(options)
}

fn milestone_at(date: info_core::Date) -> Micros {
    time::from_utc(date.year.into(), date.month.into(), date.day.into(), 12, 0, 0)
}

fn milestone_event(id: String, milestone: &info_core::Milestone, agent: &str) -> TraceEvent {
    let kind = match milestone.kind {
        info_core::MilestoneKind::Start => EventKind::BranchHead,
        info_core::MilestoneKind::Change => EventKind::Commit,
        info_core::MilestoneKind::Release => EventKind::RunFinished,
    };
    TraceEvent::new(id, milestone_at(milestone.date), kind)
        .source(Source::Git)
        .agent(agent)
        .item(SITE_ITEM)
        .summary(milestone.text)
}

/// Every milestone as one vertical trace: the site's own on the trunk, each
/// project's on a branch forked at its first milestone and merged back at
/// its last unless the project is still active.
fn project_rail() -> TraceData {
    let mut events: Vec<TraceEvent> = info_core::site_milestones()
        .iter()
        .enumerate()
        .map(|(n, milestone)| milestone_event(format!("{SITE_ITEM}:{n}"), milestone, SITE_ITEM))
        .collect();
    let mut tree = SessionTree {
        agent: Some(SITE_ITEM.to_owned()),
        ..SessionTree::default()
    };
    for index in 0..info_core::project_count() {
        let Some((_, project)) = info_core::project_at(index) else {
            continue;
        };
        let (Some(first), Some(last)) = (project.milestones.first(), project.milestones.last())
        else {
            continue;
        };
        let from = milestone_at(first.date);
        let to = milestone_at(last.date);
        events.extend(project.milestones.iter().enumerate().map(|(n, milestone)| {
            milestone_event(format!("p{index}:{n}"), milestone, project.heading)
        }));
        push_branch(
            &mut tree,
            SITE_ITEM,
            Branch {
                id: format!("project:{index}"),
                label: project.heading,
                agent: project.heading.to_owned(),
                parent: None,
                from,
                to,
                merge: (!project.active).then_some(to),
            },
        );
    }
    TraceData {
        events,
        item: ItemRef {
            id: SITE_ITEM.to_owned(),
            status: Some("in_progress".to_owned()),
        },
        tree,
    }
}

/// Flattened project index of a project milestone's row id (`p<index>:<n>`);
/// `None` for the site's own rows.
fn project_index(row_id: &str) -> Option<usize> {
    row_id.strip_prefix('p')?.split_once(':')?.0.parse().ok()
}

/// The list beside the rail names the projects, so only the site's own
/// trunk rows carry a chip.
fn label_project_rows(view: &mut RailView) {
    let Some(canvas) = view.canvas.as_mut() else {
        return;
    };
    for row in &mut canvas.rows {
        let project = project_index(&row.row_id).and_then(info_core::project_at);
        let owner = project.map_or(SITE_ITEM, |(_, project)| project.heading);
        row.title = format!("{} · {owner} · {}", &row.iso[..10], row.label);
        row.chip = project.is_none().then(|| chip_text(SITE_ITEM));
    }
}

fn projects_panel(workspace: &workspace::state::PanelWorkspace<Panel>) -> Element {
    let open = workspace.clone();
    rsx! {
        ProjectsPanel {
            on_open: move |link: &'static str| {
                open_project_resources(&open, resources_for_project(link))
            },
            on_reveal: panel_revealer(workspace),
        }
    }
}

/// Keeps the projects list and its rail in step. Scrolling the list sends
/// the index of the project crossing a focus line and centers that project's
/// rows on the rail; a `project-focus` event on the list (a rail click)
/// centers that project in the list instead.
///
/// The focus line rests at the list's vertical middle. Within half a screen
/// of either end it travels with the scroll to that edge, so the first
/// project is focused at the top without empty headroom and the last
/// screenful of projects still each take a turn.
const PROJECTS_SYNC_JS: &str = r#"
const ready = () => document.getElementById("projects-list") && document.getElementById("projects-rail-col");
while (!ready()) await new Promise(requestAnimationFrame);
const list = document.getElementById("projects-list");
const rail = document.getElementById("projects-rail-col");
let active = -1;
let steering = false;
const top = (el, box) => el.getBoundingClientRect().top - box.getBoundingClientRect().top;
const INSET = 24;
const middle = (box) => box.clientHeight / 2;
const line = () => {
  const half = middle(list);
  const remaining = list.scrollHeight - list.clientHeight - list.scrollTop;
  if (list.scrollTop < half - INSET) return INSET + list.scrollTop;
  if (remaining < half - INSET) return list.clientHeight - INSET - remaining;
  return half;
};
const follow = (index) => {
  const rows = rail.querySelectorAll(`li[id^="projects-rail-row-p${index}:"]`);
  if (!rows.length) return;
  const first = top(rows[0], rail);
  const last = top(rows[rows.length - 1], rail) + rows[rows.length - 1].offsetHeight;
  rail.scrollTo({ top: rail.scrollTop + (first + last) / 2 - middle(rail), behavior: "smooth" });
};
const pick = () => {
  if (steering) return;
  const entries = list.querySelectorAll("[data-project]");
  if (!entries.length) return;
  const at = line();
  let current = entries[0];
  for (const entry of entries) {
    if (top(entry, list) > at) break;
    current = entry;
  }
  const index = Number(current.dataset.project);
  if (index === active) return;
  active = index;
  dioxus.send(index);
  follow(index);
};
list.addEventListener("scroll", pick, { passive: true });
list.addEventListener("scrollend", () => { steering = false; });
pick();
list.addEventListener("project-focus", ({ detail: index }) => {
  const entry = list.querySelector(`[data-project="${index}"]`);
  if (!entry) return;
  active = index;
  follow(index);
  const delta = top(entry, list) + entry.offsetHeight / 2 - middle(list);
  if (Math.abs(delta) < 1) return;
  steering = true;
  list.scrollTo({ top: list.scrollTop + delta, behavior: "smooth" });
});
// Stay alive: dioxus.send needs a running eval.
await new Promise(() => {});
"#;

/// The grouped project list beside the projects rail, scrolled together: the
/// project at the top of the list lights its branch on the rail, and a rail
/// row opens its project and scrolls the list to it.
#[component]
fn ProjectsPanel(on_open: EventHandler<&'static str>, on_reveal: EventHandler<Panel>) -> Element {
    let rail = use_hook(|| Rc::new(project_rail()));
    let mut active = use_signal(|| None::<usize>);
    use_future(move || async move {
        let mut sync = document::eval(PROJECTS_SYNC_JS);
        while let Ok(index) = sync.recv::<usize>().await {
            active.set(Some(index));
        }
    });

    let mut view = rail_view(
        &rail,
        &RailOptions {
            title: "projects timeline".to_owned(),
            heading: false,
            dom_id: "projects-rail".to_owned(),
            on_select: true,
            separators: true,
            stamp: Some(Stamp::Month),
            ..RailOptions::default()
        },
    );
    label_project_rows(&mut view);
    let focus = active().map(|index| {
        let rows = format!("#projects-rail li[id^=\"projects-rail-row-p{index}:\"]");
        format!(
            "#projects-rail .pk-tr-rail-row {{ opacity: 0.4; }}\n\
             {rows} {{ opacity: 1; }}\n\
             {rows} .pk-tr-rail-label {{ color: var(--color-primary); }}"
        )
    });
    let mut next = 0;
    let groups: Vec<_> = info_core::projects()
        .iter()
        .map(|category| {
            let items: Vec<_> = category
                .items
                .iter()
                .map(|item| {
                    next += 1;
                    (next - 1, item)
                })
                .collect();
            (category.subject, items)
        })
        .collect();

    rsx! {
        div { class: "info-projects",
            if let Some(css) = focus {
                style { "{css}" }
            }
            div { class: "proj-split",
                div { class: "proj-list", id: "projects-list",
                    for (subject, items) in groups {
                        div { key: "{subject}", class: "cat",
                            div { class: "cat-subject", "{subject}" }
                            for (index, item) in items {
                                div {
                                    key: "{item.heading}",
                                    class: if active() == Some(index) { "proj on" } else { "proj" },
                                    "data-project": "{index}",
                                    a {
                                        class: "proj-link",
                                        href: "#",
                                        onclick: move |event: Event<MouseData>| {
                                            event.prevent_default();
                                            on_open.call(item.link);
                                        },
                                        "{item.heading}"
                                    }
                                    div { class: "proj-text", "{item.text}" }
                                    if item.link == "/src/panel-kit" {
                                        {demo_actions(on_reveal, "proj-links")}
                                    }
                                    if !item.links.is_empty() {
                                        div { class: "proj-links",
                                            for l in item.links {
                                                a {
                                                    key: "{l.label}",
                                                    class: "ext",
                                                    href: "{l.url}",
                                                    target: "_blank",
                                                    "↳ {l.label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "proj-rail-col", id: "projects-rail-col",
                    TraceRail {
                        view,
                        on_select: move |id: String| {
                            let Some(index) = project_index(&id) else {
                                return;
                            };
                            if let Some((_, project)) = info_core::project_at(index) {
                                on_open.call(project.link);
                            }
                            active.set(Some(index));
                            document::eval(&format!(
                                "document.getElementById('projects-list')\
                                 ?.dispatchEvent(new CustomEvent('project-focus', {{ detail: {index} }}))"
                            ));
                        },
                    }
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Info Panel
// ─────────────────────────────────────────────────────────────────────────────

/// Trace item of the experience rail: the career every company branches from.
const CAREER_ITEM: &str = "career";

/// Experience as one vertical trace: each company a branch off the career,
/// merged back at its end year unless it runs to the present. A role's start
/// sits on its company's branch; a role with highlights forks its own
/// sub-branch there, carries the highlights, and merges back into the
/// company when the role ends.
///
/// The data is year-granular, so instants are January 1 of the year plus an
/// hour that orders one year's rows: starts of stints that also end that year
/// first, then ends, then the remaining starts. A one-year stint thus closes
/// before its successor opens. A role's highlights are spread evenly, in
/// order, between its start and its end (January 1 of the end year, or now
/// for a role that runs to the present). Only roles in `open`, as
/// `(company, role)` indexes, show their highlights.
fn experience_rail(open: &HashSet<(usize, usize)>) -> TraceData {
    fn year(text: &str) -> Option<i64> {
        text.parse().ok()
    }
    let at = |year: i64, phase: u32| time::from_utc(year, 1, 1, phase, 0, 0);
    let mut events = Vec::new();
    let mut tree = SessionTree {
        agent: Some(CAREER_ITEM.to_owned()),
        ..SessionTree::default()
    };
    for (index, experience) in info_core::experiences().iter().enumerate() {
        let Some(first) = experience.roles.iter().filter_map(|role| year(role.start)).min() else {
            continue;
        };
        // Any role running to the present keeps the branch open.
        let end = experience
            .roles
            .iter()
            .map(|role| year(role.end))
            .collect::<Option<Vec<_>>>()
            .and_then(|ends| ends.into_iter().max());
        let start_phase = |y: i64| if end == Some(y) { 0 } else { 2 };
        let event = |id: String, when: Micros, kind: EventKind, agent: &str, summary: &str| {
            TraceEvent::new(id, when, kind)
                .agent(agent)
                .item(CAREER_ITEM)
                .summary(summary)
        };
        let company = format!("company:{index}");
        let from = at(first, start_phase(first));
        let mut to = from;
        let now = (js_sys::Date::now() * 1000.0) as Micros;
        for (n, role) in experience.roles.iter().enumerate() {
            let Some(y) = year(role.start) else {
                continue;
            };
            let when = at(y, start_phase(y));
            to = to.max(when);
            events.push(event(
                format!("e{index}:{n}"),
                when,
                EventKind::ItemClaimed,
                experience.company,
                role.description,
            ));
            if role.highlights.is_empty() || !open.contains(&(index, n)) {
                continue;
            }
            let until = match year(role.end) {
                Some(e) if e == y => at(e, 1),
                Some(e) => at(e, 0),
                None => now,
            };
            let agent = format!("{} / {}", experience.company, role.description);
            let slots = role.highlights.len() as i64 + 1;
            let mut last = when;
            for (k, highlight) in role.highlights.iter().enumerate() {
                last = when + (until - when) * (k as i64 + 1) / slots;
                events.push(event(format!("e{index}:{n}.{k}"), last, EventKind::Note, &agent, highlight.text));
            }
            push_branch(
                &mut tree,
                CAREER_ITEM,
                Branch {
                    id: format!("role:{index}:{n}"),
                    label: role.description,
                    agent,
                    parent: Some(company.clone()),
                    from: when,
                    to: last,
                    merge: year(role.end).map(|_| until),
                },
            );
        }
        let merge = end.map(|end| {
            to = at(end, 1);
            events.push(event(format!("e{index}:end"), to, EventKind::Commit, experience.company, "ended"));
            to
        });
        push_branch(
            &mut tree,
            CAREER_ITEM,
            Branch {
                id: company,
                label: experience.company,
                agent: experience.company.to_owned(),
                parent: None,
                from,
                to,
                merge,
            },
        );
    }
    TraceData {
        events,
        item: ItemRef {
            id: CAREER_ITEM.to_owned(),
            status: Some("in_progress".to_owned()),
        },
        tree,
    }
}

/// One lane of a [`SessionTree`] with its fork, and its merge when `merge` is
/// set.
struct Branch {
    id: String,
    label: &'static str,
    agent: String,
    parent: Option<String>,
    from: Micros,
    to: Micros,
    merge: Option<Micros>,
}

fn push_branch(tree: &mut SessionTree, item: &str, branch: Branch) {
    let item_id = item.to_owned();
    tree.edges.push(Edge {
        kind: EdgeKind::Fork,
        lane: branch.id.clone(),
        item_id: item_id.clone(),
        at: branch.from,
    });
    if let Some(at) = branch.merge {
        tree.edges.push(Edge {
            kind: EdgeKind::Merge,
            lane: branch.id.clone(),
            item_id: item_id.clone(),
            at,
        });
    }
    tree.lanes.push(Lane {
        id: branch.id,
        item_id,
        kind: LaneKind::Branch,
        label: branch.label.to_owned(),
        from: branch.from,
        to: branch.to,
        chosen: None,
        parent: branch.parent,
        agent: Some(branch.agent),
    });
}

/// Company colours, in company order: the site palette's teal, yellow, red.
const COMPANY_TONES: [Tone; 3] = [Tone::Blue, Tone::Yellow, Tone::Red];

/// The experience rail: stamped by year, consecutive companies in different
/// columns, every row naming its company in that company's colour, a `↗` on
/// highlights with a public link, and a caret on roles whose highlights fold,
/// their dot numbering the highlights while folded.
fn experience_view(open: &HashSet<(usize, usize)>) -> RailView {
    let mut view = rail_view(
        &experience_rail(open),
        &RailOptions {
            title: "experience".to_owned(),
            heading: false,
            dom_id: "experience-rail".to_owned(),
            on_select: true,
            separators: true,
            stamp: Some(Stamp::Year),
            columns: LaneColumns::Staggered,
            ..RailOptions::default()
        },
    );
    if let Some(canvas) = view.canvas.as_mut() {
        for row in &mut canvas.rows {
            let company = row
                .row_id
                .strip_prefix('e')
                .and_then(|rest| rest.split_once(':'))
                .and_then(|(index, _)| index.parse::<usize>().ok());
            let name = company
                .and_then(|index| info_core::experiences().get(index))
                .map_or("", |experience| experience.company);
            let tone = COMPANY_TONES[company.unwrap_or(0) % COMPANY_TONES.len()];
            row.chip = Some(chip_text(name));
            row.chip_tone = Some(tone);
            if row.tone != Tone::Hollow {
                row.tone = tone;
            }
            if highlight_link(&row.row_id).is_some() {
                row.label.push_str(" ↗");
            }
            row.title = format!("{} · {name} · {}", row.stamp, row.label);
            row.caret = None;
            if let Some((company, role)) = foldable_role(&row.row_id) {
                let folded = !open.contains(&(company, role));
                row.caret = Some(!folded);
                if folded {
                    let hidden = info_core::experiences()[company].roles[role]
                        .highlights
                        .len();
                    row.count = hidden as u32;
                }
            }
        }
    }
    view
}

/// `(company, role)` of a role's start row (`e<company>:<role>`) when that
/// role has highlights to fold.
fn foldable_role(row_id: &str) -> Option<(usize, usize)> {
    let (company, role) = row_id.strip_prefix('e')?.split_once(':')?;
    let key: (usize, usize) = (company.parse().ok()?, role.parse().ok()?);
    let has_highlights = !info_core::experiences()
        .get(key.0)?
        .roles
        .get(key.1)?
        .highlights
        .is_empty();
    has_highlights.then_some(key)
}

/// Public link of the highlight a row id (`e<company>:<role>.<highlight>`)
/// names, if it has one.
fn highlight_link(row_id: &str) -> Option<&'static str> {
    let (company, rest) = row_id.strip_prefix('e')?.split_once(':')?;
    let (role, highlight) = rest.split_once('.')?;
    info_core::experiences()
        .get(company.parse::<usize>().ok()?)?
        .roles
        .get(role.parse::<usize>().ok()?)?
        .highlights
        .get(highlight.parse::<usize>().ok()?)?
        .link
}

fn info_body() -> Element {
    rsx! {
        div { class: "info-panel",
            h1 { class: "name", "Olive Casazza" }

            section { class: "contact",
                h2 { class: "section-title", "Contact" }
                div {
                    span { "email: " }
                    a { class: "link", href: "mailto:olive@casazza.info", "olive@casazza.info" }
                }
                div {
                    span { "git: " }
                    a { class: "link", href: "https://github.com/olivecasazza", target: "_blank", "github.com/olivecasazza" }
                }
            }

            section { class: "experience",
                h2 { class: "section-title", "Experience" }
                ExperienceTimeline {}
            }
        }
    }
}

/// The experience rail with every role folded at first: clicking a role row
/// opens or folds its highlights; clicking a linked highlight opens its page.
#[component]
fn ExperienceTimeline() -> Element {
    let mut open = use_signal(HashSet::<(usize, usize)>::new);
    let view = experience_view(&open.read());
    rsx! {
        TraceRail {
            view,
            on_select: move |id: String| {
                if let Some(key) = foldable_role(&id) {
                    let mut open = open.write();
                    if !open.remove(&key) {
                        open.insert(key);
                    }
                } else if let Some(url) = highlight_link(&id) {
                    if let Some(window) = web_sys::window() {
                        let _ = window.open_with_url_and_target(url, "_blank");
                    }
                }
            },
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Demo Control Panels
// ─────────────────────────────────────────────────────────────────────────────

/// Flock demo controls - overlayed on the canvas
#[component]
fn FlockControls(canvas_id: String) -> Element {
    let mut controls_visible = use_signal(|| false);
    let mut timestep = use_signal(|| 1.0_f32);
    let mut max_flock_size = use_signal(|| 2000_u32);
    let mut enable_randomization = use_signal(|| true);
    let mut current_flock_size = use_signal(|| 0_usize);
    let mut species = use_signal(Vec::<SpeciesConfigUi>::new);

    let mut refresh_species = {
        let canvas_id = canvas_id.clone();
        move || {
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                if let Some(json) = js_call_string(&handle, "species_json") {
                    species.set(parse_species_json(&json));
                }
            }
        }
    };

    use_effect({
        let canvas_id = canvas_id.clone();
        move || {
            let canvas_id = canvas_id.clone();
            wasm_bindgen_futures::spawn_local(async move {
                // Retry loop - WASM may take time to initialize
                for _ in 0..10 {
                    gloo_timers::future::TimeoutFuture::new(300).await;
                    if let Some(handle) = get_bevy_handle(&canvas_id) {
                        if let Some(v) = js_get_f32(&handle, "timestep") {
                            timestep.set(v);
                        }
                        if let Some(v) = js_get_u32(&handle, "max_flock_size") {
                            max_flock_size.set(v);
                        }
                        if let Some(v) = js_get_bool(&handle, "enable_randomization") {
                            enable_randomization.set(v);
                        }
                        if let Some(v) = js_get_usize(&handle, "current_flock_size") {
                            current_flock_size.set(v);
                        }
                        if let Some(json) = js_call_string(&handle, "species_json") {
                            let parsed = parse_species_json(&json);
                            if !parsed.is_empty() {
                                species.set(parsed);
                                break;
                            }
                        }
                    }
                }
            });
        }
    });

    let on_timestep_change = {
        let canvas_id = canvas_id.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<f32>() {
                timestep.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "timestep", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_flock_size_change = {
        let canvas_id = canvas_id.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<u32>() {
                max_flock_size.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "max_flock_size", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_randomization_change = {
        let canvas_id = canvas_id.clone();
        move |e: Event<FormData>| {
            let checked = e.value() == "true";
            enable_randomization.set(checked);
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                js_set(
                    &handle,
                    "enable_randomization",
                    &JsValue::from_bool(checked),
                );
            }
        }
    };

    let on_generate_species = {
        let canvas_id = canvas_id.clone();
        move |_| {
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                js_call_method(&handle, "generate_random_species");
            }
            refresh_species();
        }
    };

    rsx! {
        div { class: "demo-controls",
            button { class: "controls-toggle", onclick: move |_| controls_visible.set(!controls_visible()),
                if controls_visible() { "▼ hide" } else { "▶ settings" }
            }
            if controls_visible() {
                div { class: "controls-panel controls-panel-scroll",
                    div { class: "control-row",
                        label { "timestep" }
                        input { r#type: "range", min: "0", max: "5", step: "0.1", value: "{timestep}", oninput: on_timestep_change }
                        span { class: "control-value", "{timestep:.1}" }
                    }
                    div { class: "control-row",
                        label { "max flock" }
                        input { r#type: "range", min: "0", max: "2000", step: "50", value: "{max_flock_size}", oninput: on_flock_size_change }
                        span { class: "control-value", "{max_flock_size}" }
                    }
                    div { class: "control-row",
                        label { "current" }
                        span { class: "control-value", "{current_flock_size}" }
                    }
                    div { class: "control-row",
                        label {
                            input { r#type: "checkbox", checked: enable_randomization(), onchange: on_randomization_change }
                            " auto-randomize"
                        }
                    }
                    div { class: "control-row",
                        button { class: "reset-btn", onclick: on_generate_species, "generate random species" }
                    }
                    div { class: "species-list",
                        for cfg in species().iter().cloned() {
                            FlockSpeciesControls { key: "{cfg.id}", canvas_id: canvas_id.clone(), cfg: cfg.clone(), species }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn FlockSpeciesControls(
    canvas_id: String,
    cfg: SpeciesConfigUi,
    species: Signal<Vec<SpeciesConfigUi>>,
) -> Element {
    let core_species = matches!(
        cfg.id.as_str(),
        "primary" | "secondary" | "tertiary" | "highlight"
    );
    let remove_id = cfg.id.clone();
    let on_remove = {
        let canvas_id = canvas_id.clone();
        move |_| {
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                if let Ok(func) =
                    js_sys::Reflect::get(&handle, &JsValue::from_str("remove_species"))
                {
                    if let Ok(f) = func.dyn_into::<js_sys::Function>() {
                        let _ = f.call1(&handle, &JsValue::from_str(&remove_id));
                    }
                }
            }
            species.with_mut(|items| items.retain(|item| item.id != remove_id));
        }
    };

    rsx! {
        details { class: "species-controls", open: core_species,
            summary { "{cfg.id}" }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "probability", label: "spawn probability multiplier", min: "0", max: "100", step: "1", value: cfg.probability, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "neighbor_distance", label: "neighbor distance", min: "0", max: "250", step: "1", value: cfg.neighbor_distance, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "desired_separation", label: "desired separation", min: "0", max: "250", step: "1", value: cfg.desired_separation, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "separation_multiplier", label: "separation", min: "0", max: "10", step: "0.1", value: cfg.separation_multiplier, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "alignment_multiplier", label: "alignment", min: "0", max: "10", step: "0.1", value: cfg.alignment_multiplier, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "cohesion_multiplier", label: "cohesion", min: "0", max: "10", step: "0.1", value: cfg.cohesion_multiplier, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "max_speed", label: "max speed", min: "0", max: "10", step: "0.1", value: cfg.max_speed, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "max_force", label: "max force", min: "0", max: "10", step: "0.1", value: cfg.max_force, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "bird_size", label: "bird size", min: "0.1", max: "5", step: "0.1", value: cfg.bird_size, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "color_r", label: "red", min: "0", max: "1", step: "0.01", value: cfg.color_r, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "color_g", label: "green", min: "0", max: "1", step: "0.01", value: cfg.color_g, species }
            SpeciesSlider { canvas_id: canvas_id.clone(), species_id: cfg.id.clone(), field: "color_b", label: "blue", min: "0", max: "1", step: "0.01", value: cfg.color_b, species }
            if !core_species {
                div { class: "control-row", button { class: "reset-btn", onclick: on_remove, "remove species" } }
            }
        }
    }
}

#[component]
fn SpeciesSlider(
    canvas_id: String,
    species_id: String,
    field: &'static str,
    label: &'static str,
    min: &'static str,
    max: &'static str,
    step: &'static str,
    value: f32,
    species: Signal<Vec<SpeciesConfigUi>>,
) -> Element {
    let oninput = move |e: Event<FormData>| {
        if let Ok(v) = e.value().parse::<f32>() {
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                js_call_species_value(&handle, &species_id, field, v);
            }
            species.with_mut(|items| {
                if let Some(item) = items.iter_mut().find(|item| item.id == species_id) {
                    match field {
                        "probability" => item.probability = v,
                        "neighbor_distance" => item.neighbor_distance = v,
                        "desired_separation" => item.desired_separation = v,
                        "separation_multiplier" => item.separation_multiplier = v,
                        "alignment_multiplier" => item.alignment_multiplier = v,
                        "cohesion_multiplier" => item.cohesion_multiplier = v,
                        "max_speed" => item.max_speed = v,
                        "max_force" => item.max_force = v,
                        "bird_size" => item.bird_size = v,
                        "color_r" => item.color_r = v,
                        "color_g" => item.color_g = v,
                        "color_b" => item.color_b = v,
                        _ => {}
                    }
                }
            });
        }
    };

    rsx! {
        div { class: "control-row species-row",
            label { "{label}" }
            input { r#type: "range", min, max, step, value: "{value}", oninput }
            span { class: "control-value", "{value:.2}" }
        }
    }
}

/// Pipedream demo controls - overlayed on the canvas
#[component]
fn PipedreamControls(canvas_id: String) -> Element {
    let mut controls_visible = use_signal(|| false);
    let mut speed = use_signal(|| 24.0_f32);
    let mut scale = use_signal(|| 1.0_f32);
    let mut pixel = use_signal(|| 2.5_f32);
    let mut flows = use_signal(|| 12_usize);
    let mut sites = use_signal(|| 4_usize);
    let mut aisles = use_signal(|| 3_usize);
    let mut racks = use_signal(|| 5_usize);
    let mut trail = use_signal(|| 320_usize);
    let mut site_spacing = use_signal(|| 1.0_f32);

    // Clone canvas_id for all closures
    let canvas_id_effect = canvas_id.clone();
    let canvas_id_speed = canvas_id.clone();
    let canvas_id_scale = canvas_id.clone();
    let canvas_id_pixel = canvas_id.clone();
    let canvas_id_flows = canvas_id.clone();
    let canvas_id_sites = canvas_id.clone();
    let canvas_id_aisles = canvas_id.clone();
    let canvas_id_racks = canvas_id.clone();
    let canvas_id_trail = canvas_id.clone();
    let canvas_id_site_spacing = canvas_id.clone();
    let canvas_id_reset = canvas_id.clone();

    // Sync from handle on mount
    use_effect(move || {
        let canvas_id = canvas_id_effect.clone();
        wasm_bindgen_futures::spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(500).await;
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                if let Some(v) = js_get_f32(&handle, "speed") {
                    speed.set(v);
                }
                if let Some(v) = js_get_f32(&handle, "scale") {
                    scale.set(v);
                }
                if let Some(v) = js_get_f32(&handle, "pixel") {
                    pixel.set(v);
                    apply_pipedream_pixelation(&canvas_id, v);
                }
                if let Some(v) = js_get_usize(&handle, "flows") {
                    flows.set(v);
                }
                if let Some(v) = js_get_usize(&handle, "sites") {
                    sites.set(v);
                }
                if let Some(v) = js_get_usize(&handle, "aisles") {
                    aisles.set(v);
                }
                if let Some(v) = js_get_usize(&handle, "racks") {
                    racks.set(v);
                }
                if let Some(v) = js_get_usize(&handle, "trail") {
                    trail.set(v);
                }
                if let Some(v) = js_get_f32(&handle, "site_spacing") {
                    site_spacing.set(v);
                }
            }
        });
    });

    let toggle_controls = move |_| {
        controls_visible.set(!controls_visible());
    };

    let on_speed_change = {
        let canvas_id = canvas_id_speed.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<f32>() {
                speed.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "speed", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_scale_change = {
        let canvas_id = canvas_id_scale.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<f32>() {
                scale.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "scale", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_pixel_change = {
        let canvas_id = canvas_id_pixel.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<f32>() {
                pixel.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "pixel", &JsValue::from_f64(v as f64));
                }
                apply_pipedream_pixelation(&canvas_id, v);
            }
        }
    };

    let on_flows_change = {
        let canvas_id = canvas_id_flows.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<usize>() {
                flows.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "flows", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_sites_change = {
        let canvas_id = canvas_id_sites.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<usize>() {
                sites.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "sites", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_aisles_change = {
        let canvas_id = canvas_id_aisles.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<usize>() {
                aisles.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "aisles", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_racks_change = {
        let canvas_id = canvas_id_racks.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<usize>() {
                racks.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "racks", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_trail_change = {
        let canvas_id = canvas_id_trail.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<usize>() {
                trail.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "trail", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_site_spacing_change = {
        let canvas_id = canvas_id_site_spacing.clone();
        move |e: Event<FormData>| {
            if let Ok(v) = e.value().parse::<f32>() {
                site_spacing.set(v);
                if let Some(handle) = get_bevy_handle(&canvas_id) {
                    js_set(&handle, "site_spacing", &JsValue::from_f64(v as f64));
                }
            }
        }
    };

    let on_reset = {
        let canvas_id = canvas_id_reset.clone();
        move |_| {
            if let Some(handle) = get_bevy_handle(&canvas_id) {
                js_call_method(&handle, "reset_pipes");
            }
        }
    };

    rsx! {
        div { class: "demo-controls",
            button {
                class: "controls-toggle",
                onclick: toggle_controls,
                if controls_visible() { "▼ hide" } else { "▶ settings" }
            }
            if controls_visible() {
                div { class: "controls-panel",
                    ThroughputGraph { canvas_id: canvas_id.clone() }
                    div { class: "control-row",
                        label { "speed" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "480",
                            step: "5",
                            value: "{speed}",
                            oninput: on_speed_change,
                        }
                        span { class: "control-value", "{speed:.0}" }
                    }
                    div { class: "control-row",
                        label { "zoom" }
                        input {
                            r#type: "range",
                            min: "0.25",
                            max: "4",
                            step: "0.05",
                            value: "{scale}",
                            oninput: on_scale_change,
                        }
                        span { class: "control-value", "{scale:.2}" }
                    }
                    div { class: "control-row",
                        label { "pixel snap" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "4",
                            step: "0.5",
                            value: "{pixel}",
                            oninput: on_pixel_change,
                        }
                        span { class: "control-value", "{pixel:.1}" }
                    }
                    div { class: "control-row",
                        label { "flows" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "40",
                            step: "1",
                            value: "{flows}",
                            oninput: on_flows_change,
                        }
                        span { class: "control-value", "{flows}" }
                    }
                    div { class: "control-row",
                        label { "sites" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "9",
                            step: "1",
                            value: "{sites}",
                            oninput: on_sites_change,
                        }
                        span { class: "control-value", "{sites}" }
                    }
                    div { class: "control-row",
                        label { "aisles" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "6",
                            step: "1",
                            value: "{aisles}",
                            oninput: on_aisles_change,
                        }
                        span { class: "control-value", "{aisles}" }
                    }
                    div { class: "control-row",
                        label { "racks/aisle" }
                        input {
                            r#type: "range",
                            min: "1",
                            max: "8",
                            step: "1",
                            value: "{racks}",
                            oninput: on_racks_change,
                        }
                        span { class: "control-value", "{racks}" }
                    }
                    div { class: "control-row",
                        label { "site spacing" }
                        input {
                            r#type: "range",
                            min: "0.5",
                            max: "3.0",
                            step: "0.05",
                            value: "{site_spacing}",
                            oninput: on_site_spacing_change,
                        }
                        span { class: "control-value", "{site_spacing:.2}" }
                    }
                    div { class: "control-row",
                        label { "trail" }
                        input {
                            r#type: "range",
                            min: "50",
                            max: "2000",
                            step: "10",
                            value: "{trail}",
                            oninput: on_trail_change,
                        }
                        span { class: "control-value", "{trail}" }
                    }
                    div { class: "control-row",
                        button {
                            class: "reset-btn",
                            onclick: on_reset,
                            "reset pipes"
                        }
                    }
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Throughput Graph for Pipedream
// ─────────────────────────────────────────────────────────────────────────────

/// Throughput data parsed from the Bevy handle
#[derive(Clone, Default)]
struct ThroughputData {
    servers: f32,
    aisle_aggs: f32,
    site_cores: f32,
    backbone: f32,
    max: f32,
}

impl ThroughputData {
    fn from_json(json: &str) -> Self {
        let Ok(parsed) = js_sys::JSON::parse(json) else {
            return Self::default();
        };
        Self {
            servers: reflect_f32(&parsed, "servers"),
            aisle_aggs: reflect_f32(&parsed, "aisle_aggs"),
            site_cores: reflect_f32(&parsed, "site_cores"),
            backbone: reflect_f32(&parsed, "backbone"),
            max: reflect_f32(&parsed, "max").max(1.0),
        }
    }

    fn bar_pct(&self, val: f32) -> f32 {
        if self.max <= 0.0 {
            0.0
        } else {
            (val / self.max * 100.0).min(100.0)
        }
    }
}

/// Real-time throughput visualization showing packets/sec per junction type
#[component]
fn ThroughputGraph(canvas_id: String) -> Element {
    let mut data = use_signal(ThroughputData::default);

    // Poll throughput data from the Bevy handle
    use_effect({
        let canvas_id = canvas_id.clone();
        move || {
            let canvas_id = canvas_id.clone();
            wasm_bindgen_futures::spawn_local(async move {
                loop {
                    gloo_timers::future::TimeoutFuture::new(100).await;
                    if let Some(handle) = get_bevy_handle(&canvas_id) {
                        if let Some(json) = js_call_string(&handle, "throughput_json") {
                            data.set(ThroughputData::from_json(&json));
                        }
                    }
                }
            });
        }
    });

    let d = data();
    let servers_pct = d.bar_pct(d.servers);
    let aisle_pct = d.bar_pct(d.aisle_aggs);
    let core_pct = d.bar_pct(d.site_cores);
    let backbone_pct = d.bar_pct(d.backbone);

    rsx! {
        div { class: "throughput-graph",
            div { class: "throughput-title", "throughput (packets/tick)" }
            div { class: "throughput-bar-row",
                span { class: "throughput-label", "servers" }
                div { class: "throughput-bar-track",
                    div {
                        class: "throughput-bar-fill throughput-servers",
                        style: "width: {servers_pct}%",
                    }
                }
                span { class: "throughput-value", "{d.servers:.1}" }
            }
            div { class: "throughput-bar-row",
                span { class: "throughput-label", "aisle agg" }
                div { class: "throughput-bar-track",
                    div {
                        class: "throughput-bar-fill throughput-aisle",
                        style: "width: {aisle_pct}%",
                    }
                }
                span { class: "throughput-value", "{d.aisle_aggs:.1}" }
            }
            div { class: "throughput-bar-row",
                span { class: "throughput-label", "site core" }
                div { class: "throughput-bar-track",
                    div {
                        class: "throughput-bar-fill throughput-core",
                        style: "width: {core_pct}%",
                    }
                }
                span { class: "throughput-value", "{d.site_cores:.1}" }
            }
            div { class: "throughput-bar-row",
                span { class: "throughput-label", "backbone" }
                div { class: "throughput-bar-track",
                    div {
                        class: "throughput-bar-fill throughput-backbone",
                        style: "width: {backbone_pct}%",
                    }
                }
                span { class: "throughput-value", "{d.backbone:.1}" }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Featured Panel
// ─────────────────────────────────────────────────────────────────────────────

fn featured_body() -> Element {
    rsx! {
        div { class: "featured-info",
            h1 { "project workspace" }
            p { "Choose a project from the projects panel. Detail pages, demos, notebooks, and recordings open as separate panels." }
            p { "The featured panel stays available as workspace context instead of hosting embedded demos." }
        }
    }
}

fn flock_demo() -> Element {
    rsx! {
        div {
            key: "flock-demo-container",
            class: "featured-demo",
            BevyCanvas {
                key: "flock-canvas-element",
                module_path: "/wasm/flock/flock.js".to_string(),
                canvas_id: "flock-canvas".to_string(),
                loading_text: "loading flock...".to_string(),
            }
            FlockControls {
                key: "flock-controls-element",
                canvas_id: "flock-canvas".to_string(),
            }
        }
    }
}

fn pipedream_demo() -> Element {
    rsx! {
        div {
            key: "pipedream-demo-container",
            class: "featured-demo",
            BevyCanvas {
                key: "pipedream-canvas-element",
                module_path: "/wasm/pipedream/pipedream.js".to_string(),
                canvas_id: "pipedream-canvas".to_string(),
                loading_text: "loading conduit...".to_string(),
            }
            PipedreamControls {
                key: "pipedream-controls-element",
                canvas_id: "pipedream-canvas".to_string(),
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Spot Gym — policy catalog, demo panel, and development-log page
// ─────────────────────────────────────────────────────────────────────────────

/// Public GCS bucket serving curated milestone policies. This is the training
/// bucket `nixlab-spot-reruns` (public read + CORS via terranix in nixlab,
/// `nix/tofu/gcp/default.nix`); its `policies/` prefix holds the milestones
/// directly — there is no separate `nixlab-spot-public` bucket (that name was
/// aspirational and never provisioned). Objects: `policies/<id>/<id>.onnx` +
/// sibling `.obs_mean.npy` / `.obs_std.npy` normalization stats.
const SPOT_POLICY_BUCKET: &str = "https://storage.googleapis.com/nixlab-spot-reruns/policies";

/// One curated milestone policy for the dropdown.
///
/// `params` carries the physics query params the gym needs for parity with
/// how that policy was trained:
/// - v54+ (actuator envelope era): `&tau=6&wfree=7`
/// - v59+ (seeded-gait era):       `&gaitref=0.25&ema=0.3&tau=6&wfree=7`
/// - earlier policies:             none (legacy flat-torque physics)
#[derive(Clone, Copy, PartialEq)]
struct SpotPolicy {
    /// GCS folder + file stem, e.g. `walk_v58_3m`.
    id: &'static str,
    /// Human-readable dropdown label.
    label: &'static str,
    /// Extra query params appended to the gym URL (may be empty).
    params: &'static str,
}

const SPOT_POLICIES: &[SpotPolicy] = &[
    SpotPolicy {
        id: "walk_v44",
        label: "v44 — the bounce-twitch exploit",
        params: "",
    },
    SpotPolicy {
        id: "walk_v49_6m",
        label: "v49 @6M — noise-gait (press N to sample)",
        params: "",
    },
    SpotPolicy {
        id: "walk_v50_3m",
        label: "v50 @3M — first true deterministic walker",
        params: "",
    },
    SpotPolicy {
        id: "walk_v52_3m",
        label: "v52 @3M — first goal-gate pass (tripod creep)",
        params: "",
    },
    SpotPolicy {
        id: "walk_v58_3m",
        label: "v58 @3M — honest-physics walker",
        params: "&tau=6&wfree=7",
    },
    SpotPolicy {
        id: "walk_v59_3m",
        label: "v59 @3M — seeded trot, latest",
        params: "&gaitref=0.25&ema=0.3&tau=6&wfree=7",
    },
];

// Indices into SPOT_POLICIES, used by inline links in the writeup.
const SPOT_P_V44: usize = 0;
const SPOT_P_V49: usize = 1;
const SPOT_P_V50: usize = 2;
const SPOT_P_V52: usize = 3;
const SPOT_P_V58: usize = 4;
const SPOT_P_V59: usize = 5;
const SPOT_DEFAULT_POLICY: usize = SPOT_P_V59;

/// Live Rerun training dashboard (RerunDashboard CR `spot-walk`, exposed via
/// the nixlab Cloudflare tunnel). NOTE: behind Cloudflare Zero Trust Access —
/// viewable by the owner, not anonymously public.
// The live per-behavior dashboards (spot-walk.casazza.io) have 0 loggers when
// no training is streaming, so they render empty. Point at a recorded .rrd in
// the public bucket loaded by the hosted Rerun viewer instead — that always
// shows the walk replay. Bucket CORS allows app.rerun.io.
const SPOT_RERUN_URL: &str =
    "https://app.rerun.io/?url=https://storage.googleapis.com/nixlab-spot-reruns/demos/spot-walk-current.rrd";

fn spot_gym_url(p: &SpotPolicy) -> String {
    // The gym is served standalone at spot.casazza.io (in-cluster nginx, engine
    // wasm same-origin). Point the demo iframe there rather than the Pages
    // /spot-gym bundle, which loaded the engine cross-origin from GCS and broke
    // when viewed from an origin outside the bucket's CORS list. The engine
    // reads ?policy from its own URL; the policy itself is fetched from the
    // bucket, which allows the spot.casazza.io origin.
    format!(
        "https://spot.casazza.io/?embed=1&policy={bucket}/{id}/{id}.onnx{params}",
        bucket = SPOT_POLICY_BUCKET,
        id = p.id,
        params = p.params,
    )
}

/// Inline link in the writeup that opens a specific policy in the full gym.
#[component]
fn SpotPolicyLink(idx: usize, label: &'static str) -> Element {
    let policy = &SPOT_POLICIES[idx];
    let href = spot_gym_url(policy);
    rsx! {
        a {
            class: "policy-link",
            href: "{href}",
            target: "_blank",
            title: "open this policy in the full gym",
            "▶ {label}"
        }
    }
}

fn spot() -> Element {
    let default_policy = &SPOT_POLICIES[SPOT_DEFAULT_POLICY];
    let sample_src = spot_gym_url(default_policy);

    rsx! {
        article { class: "project-article",
            header {
                h1 { "spot gym" }
                p {
                    "Teaching a 3 kg quadruped to walk with reinforcement learning — and replaying every wrong turn. "
                    "The same Rust "
                    code { "spot-physics" }
                    " crate (Rapier) that the cluster trains against, compiled to WASM with in-browser ONNX inference (tract). "
                    "What you see is what the policy was graded on."
                }
            }
            section { class: "article-section",
                h2 { "gym" }
                figure { class: "project-figure spot-embed",
                    iframe {
                        src: "{sample_src}",
                        class: "featured-iframe spot-gym-frame",
                        title: "spot gym - latest policy",
                    }
                    figcaption { "v59, the latest policy, loaded in-article. Click the sim first, then drive it with WASD/QE." }
                }
                div { class: "demo-cta",
                    a { class: "link demo-cta-link", href: "https://spot.casazza.io/", target: "_blank",
                        "open the full gym →"
                    }
                    p { class: "muted demo-cta-note",
                        "spot.casazza.io · full-screen · every policy in the dropdown"
                    }
                }
            }
            section { class: "article-section",
                h2 { "controls" }
                ul {
                    li { b { "W/S" } " — command forward/backward velocity, " b { "A/D" } " — yaw, " b { "Q/E" } " — strafe. The policy tracks your command; it does not replay a recording." }
                    li { b { "digits 1–6" } " — slow motion (1 = slowest), " b { "0" } " — pause. Added specifically to expose the bounce-twitch exploit, which looks like walking at full speed." }
                    li { b { "N" } " — toggle stochastic action sampling. Early policies hid their gait in the noise: deterministic (mean) actions stand still, sampled actions walk. Try it on v49." }
                    li { b { "right-drag" } " — god-hand: grab and yank the robot to test recovery." }
                }
                p { class: "muted",
                    "Physics parity params ride along per policy: v54+ policies were trained under a torque-speed "
                    "actuator envelope (τ=6 N·m, ω_free=7 rad/s ⇒ " code { "&tau=6&wfree=7" } "); v59+ additionally "
                    "use a scripted trot reference and action filter (" code { "&gaitref=0.25&ema=0.3" } "). The "
                    "dropdown encodes the right parameters for each checkpoint — mismatched physics makes a policy "
                    "look broken when it isn't."
                }
            }
            section { class: "article-section",
                h2 { "broken foundations" }
                p {
                    "The first weeks of \"the policy doesn't walk\" turned out to be mostly not about the policy. "
                    "Two foundation bugs poisoned everything downstream:"
                }
                ul {
                    li {
                        b { "The checkpoint-restore phantom. " }
                        "RLlib's " code { "config-rebuild + restore_from_path" } " silently returned a fresh-init "
                        "network — every evaluation and every ONNX export was measuring an " i { "untrained" }
                        " net. Multiple \"fixes\" (log-std floors, entropy schedules) were chasing this ghost. The "
                        "trained policy had walked all along; loading via "
                        code { "Policy.from_checkpoint" } " ended the saga in one line."
                    }
                    li {
                        b { "Fictional feet. " }
                        "The URDF's foot colliders sat at a CAD offset that never reached the ground — the robot "
                        "was standing on its lower-leg boxes while the reward code counted foot contacts on links "
                        "that never touched anything. Real spheres at the foot origins fixed contacts, standing "
                        "height, and the contact observations in one shot."
                    }
                }
                p {
                    "Lesson that held for the rest of the project: before blaming learning, prove the measurement. "
                    "Every subsequent iteration got a diagnostic script first, a reward change second."
                }
            }
            section { class: "article-section",
                h2 { "the exploit museum" }
                p {
                    "With honest measurements, training \"worked\" — and PPO proceeded to find every way to farm "
                    "the reward without walking. Each exploit below was defeated by a structural change to the "
                    "objective or the physics, not by patching its symptom. All of them are loadable:"
                }
                div { class: "table-wrap",
                    table { class: "bird-table spot-timeline",
                        thead {
                            tr {
                                th { "exploit" }
                                th { "what it did" }
                                th { "structural fix" }
                            }
                        }
                        tbody {
                            tr {
                                td { SpotPolicyLink { idx: SPOT_P_V44, label: "v44 bounce-twitch" } }
                                td { "All four feet planted, body vibrating to skid forward; +2.3 m without one step. Watch it in slow motion (press 2)." }
                                td { "Non-shaping foot-slip penalty on contact-phase foot velocity; air-time reward retargeted to real swings." }
                            }
                            tr {
                                td { SpotPolicyLink { idx: SPOT_P_V49, label: "v49 noise-gait" } }
                                td { "Policy mean ≈ 0, σ driven to the ceiling — the \"gait\" was exploration noise. Deterministic mode stands still; press N and it walks." }
                                td { "Cap log-σ so the noise cannot be the gait: the mean must carry it from step 0." }
                            }
                            tr {
                                td { SpotPolicyLink { idx: SPOT_P_V50, label: "v50 first walker" } }
                                td { "The σ-cap worked: first true deterministic walker (+1.64 m). Then more training eroded it — gaits peak early and churn." }
                                td { "Fast lr decay to lock gaits in once found; export ONNX at every milestone (checkpoints get garbage-collected; the ONNX is the durable artifact)." }
                            }
                            tr {
                                td { SpotPolicyLink { idx: SPOT_P_V52, label: "v52 goal-gate pass" } }
                                td { "First 10 s upright + ≥1 m — but as a tripod: one foot parked in the air, three legs creeping." }
                                td { "Flight penalty killed bounding; a held-foot penalty (any foot airborne >0.5 s) killed the tripod." }
                            }
                            tr {
                                td { span { class: "policy-inline-note", "v56–v57 stand-farm" } }
                                td { "Under realistic motors, walking got expensive — standing still collected ~70% of tracking income plus survival bonuses. Not exported; it just stands there." }
                                td { "Gate all auxiliary rewards on realized base speed, raise the command floor: standing pays ~nothing." }
                            }
                        }
                    }
                }
            }
            section { class: "article-section",
                h2 { "honest physics" }
                p {
                    "Half the exploits were only physically possible because the simulated motors were absurd: a "
                    "flat 200 N·m torque limit on a robot whose thighs statically need ~1. The "
                    SpotPolicyLink { idx: SPOT_P_V58, label: "v58 honest-physics walker" }
                    " is the first policy trained under a real actuator model:"
                }
                ul {
                    li {
                        code { "τ(ω) = τ_stall · max(0, 1 − |ω|/ω_free)" }
                        " — a torque-speed envelope (τ_stall = 6 N·m, ω_free = 7 rad/s, hobby-servo class), "
                        "re-clamped every 200 Hz physics substep. The browser gym applies the same envelope via "
                        code { "?tau=6&wfree=7" } "."
                    }
                    li {
                        "A friction-surrogate " i { "action noise" } " in domain randomization turned out to be a "
                        "hidden fall-generator: it ratcheted standing robots onto their bellies, producing phantom "
                        "falls in every run to date — and it also masked the stand-farm exploit. Removed; the "
                        "browser never had it, so parity improved too."
                    }
                    li {
                        "The envelope initially cut torque to zero past free speed — including motor damping — so "
                        "unpowered joints overspeed, squared-velocity rewards exploded, and one run diverged to NaN "
                        "weights. Fix: back-EMF braking floor plus source-clamped joint velocities."
                    }
                }
            }
            section { class: "article-section",
                h2 { "seeding the gait" }
                p {
                    "Even honest walkers were stance-heavy shufflers. The research consensus: jitter and gait "
                    "collapse are universal in reward-shaped PPO, and from-scratch smooth gaits have taken ~300 M "
                    "samples on comparable robots — 30× this project's budget. So "
                    SpotPolicyLink { idx: SPOT_P_V59, label: "v59, the latest policy" }
                    ", stops asking PPO to invent locomotion:"
                }
                ul {
                    li { "A scripted trot reference (diagonal pairs, half-period phase offset) drives the legs open-loop; it walks ~0.5 m in 10 s with zero learning." }
                    li { "The policy learns a " i { "residual" } " on that reference — the reference is invisible in the observations, so the net learns corrections, not the clock." }
                    li { "Phase-indexed imitation reward plus a second-order (jerk) action penalty; per-episode terrain mixture (flat / random heightfield) replaces a curriculum callback that never actually reached the workers." }
                }
                p { class: "muted",
                    "Open-loop sanity check before training: the bare reference at amplitude 0.25 rad walks forward "
                    "upright for the full 10 s. If your prior can't walk, your residual won't either."
                }
            }
            section { class: "article-section",
                h2 { "watch it train" }
                p {
                    "Training streams live to Rerun dashboards on the cluster (one per behavior: walk, terrain, "
                    "climb, balance, sprint). The runs are orchestrated by KubeRay with PBT, on bare-metal GPU "
                    "nodes that "
                    a { class: "link", href: "/src/hephaestus", "hephaestus" }
                    " powers on and off as trials queue — the training fleet literally reboots itself to scale."
                }
                ul {
                    li {
                        a { class: "link", href: "{SPOT_RERUN_URL}", target: "_blank", "walk replay (Rerun)" }
                        " — a recorded training rollout in the hosted Rerun viewer."
                    }
                    li {
                        "Milestone policies: "
                        a { class: "link", href: "https://storage.googleapis.com/nixlab-spot-reruns/policies/walk_v59_3m/walk_v59_3m.onnx", target: "_blank", "public GCS bucket" }
                        " — each ONNX ships with its observation-normalization stats; the full gym fetches them at load."
                    }
                }
            }
            section { class: "article-section",
                h2 { "links" }
                ul {
                    li {
                        a { class: "link", href: "https://github.com/olivecasazza/skypilot-env", target: "_blank", "source" }
                        " — spot-physics, the wasm gym, and the training stack."
                    }
                    li {
                        a { class: "link", href: "https://spot.casazza.io/", target: "_blank", "full-screen gym" }
                        " — the demo in its own tab (add " code { "?policy=<url>" } " to bring your own)."
                    }
                }
            }
        }
    }
}

// FIXME(perf): The iframe loads immediately when the panel component is created, not on
// first view. For wigglystuff this fires pyodide.asm.wasm (~7MB) and python_stdlib.zip
// (~6MB) downloads the moment the user opens any project that lists the wigglystuff panel
// in its resource set — before they've clicked into it. Two options:
//   1. Quick: add `loading: "lazy"` to the iframe so the browser defers until visible.
//   2. Better: gate the entire rsx! on a signal that only becomes true when
//      Panel::NotebookWigglystuff is actually activated in the layout, so the iframe
//      element is never created until the user opens that panel. The Dioxus WASM runtime
//      and the pyodide WASM runtime compete for the main thread at startup; deferring
//      pyodide until the panel is opened would eliminate the concurrent contention that
//      produces the 1622ms and 1079ms long tasks shortly after navigation.
fn notebook_panel(slug: &'static str, title: &'static str) -> Element {
    let url = if slug == "wigglystuff" {
        "/notebooks/wigglystuff-export/?v=20260619".to_string()
    } else {
        format!("/notebooks/{}.html", slug)
    };
    rsx! {
        // The export is a megabyte-scale pyodide app, so the frame is only asked
        // for once it is near the viewport; a hairline placeholder holds the
        // panel's shape and names what is loading meanwhile.
        div { class: "notebook-shell",
            div { class: "notebook-placeholder",
                span { class: "notebook-placeholder-label", "notebook" }
                span { "pyodide and the widgets load when this panel is opened" }
            }
            iframe {
                src: "{url}",
                class: "featured-iframe notebook-iframe",
                title: "{title}",
                "loading": "lazy",
            }
        }
    }
}

fn bird_nix() -> Element {
    const INSTALL: &str = r#"inputs.bird-nix.url = "github:olivecasazza/bird-nix";

# As a full library:
let bn = inputs.bird-nix.lib {}; in bn.I "hello"

# Or just the combinators:
inherit (inputs.bird-nix.lib {}) I M K KI B C L W S V Y;"#;
    const SAMPLE: &str = r#"let bn = inputs.bird-nix.lib {}; in
  bn.S bn.K bn.K
# S K K = I — the starling/kestrel identity, evaluated live in the playground."#;

    rsx! {
        article { class: "project-article",
            header {
                h1 { "bird-nix" }
                p {
                    a { class: "link", href: "https://en.wikipedia.org/wiki/Raymond_Smullyan", target: "_blank", "Raymond Smullyan" }
                    "'s "
                    a { class: "link", href: "https://en.wikipedia.org/wiki/To_Mock_a_Mockingbird", target: "_blank", "To Mock a Mockingbird" }
                    ", expressed as a pure Nix combinator library."
                }
            }
            section { class: "article-section",
                p {
                    "The project implements the birds of "
                    a { class: "link", href: "https://en.wikipedia.org/wiki/Combinatory_logic", target: "_blank", "combinatory logic" }
                    " — I, M, K, KI, B, C, L, W, S, V, and Y — as ordinary Nix lambdas. There are no builtins tricks or evaluator extensions; the combinators are one-line functions, and the rest of the library is built on top of them."
                }
                p { "Around those primitives is a small language layer: a DSL, AST compiler, pretty-printer, property-based tests, and a tvix-eval WASM playground. The goal is to make the reduction rules inspectable while still proving that the Nix expressions behave like their combinatory logic counterparts." }
            }
            section { class: "article-section",
                h2 { "the birds" }
                div { class: "table-wrap",
                    table { class: "bird-table",
                        thead {
                            tr {
                                th { "name" }
                                th { "aka" }
                                th { "rule" }
                                th { "role" }
                            }
                        }
                        tbody {
                            tr { td { "I" } td { "idiot" } td { code { "I x = x" } } td { "identity" } }
                            tr { td { "M" } td { "mockingbird" } td { code { "M x = x x" } } td { "self application" } }
                            tr { td { "K" } td { "kestrel" } td { code { "K x y = x" } } td { "constant / first selector" } }
                            tr { td { "KI" } td { "kite" } td { code { "KI x y = y" } } td { "second selector" } }
                            tr { td { "B" } td { "bluebird" } td { code { "B x y z = x (y z)" } } td { "composition" } }
                            tr { td { "C" } td { "cardinal" } td { code { "C x y z = x z y" } } td { "argument swap" } }
                            tr { td { "L" } td { "lark" } td { code { "L x y = x (y y)" } } td { "apply to self-application" } }
                            tr { td { "W" } td { "warbler" } td { code { "W x y = x y y" } } td { "argument duplication" } }
                            tr { td { "S" } td { "starling" } td { code { "S x y z = x z (y z)" } } td { "substitution / distribution" } }
                            tr { td { "V" } td { "vireo" } td { code { "V x y z = z x y" } } td { "church pair" } }
                            tr { td { "Y" } td { "sage bird" } td { code { "Y x = x (Y x)" } } td { "fixed point" } }
                        }
                    }
                }
                ul {
                    li { "I returns its argument unchanged." }
                    li { "K and KI select the first or second value from a pair-like call." }
                    li { "B, C, W, and S are enough to express composition, reordering, duplication, and substitution." }
                    li { "V encodes a pair by accepting a selector, which makes K and KI useful as projections." }
                    li { "Y gives recursion without naming a recursive function." }
                }
            }
            section { class: "article-section",
                h2 { "a few laws" }
                p { "Once the rules are in scope, several identities fall out by ordinary beta reduction. S K K = I: Starling distributes the final argument to two Kestrels, and each Kestrel keeps only its first argument, so the original value comes back unchanged." }
                p { "W K = I takes a different path to the same result. Warbler duplicates its input into Kestrel, then Kestrel discards the duplicate. V x y K = x and V x y KI = y show how Vireo acts as a church-encoded pair: the selector you hand it decides which side of the pair is observed." }
                p { "The Nix implementation keeps those laws testable. Property tests reduce generated expressions through the compiler and compare the result against the expected combinator behavior, which catches accidental changes in the DSL and pretty-printer." }
            }
            section { class: "article-section",
                h2 { "play" }
                p {
                    "The full playground runs real Nix in your browser: tvix-eval compiled to WASM, wired into a REPL with the bird-nix library preloaded, a step-by-step reducer, and the pretty-printer for the resulting AST. It's hosted on GitHub Pages and updated on every push to main."
                }
                figure { class: "project-figure bird-nix-repl",
                    iframe {
                        src: "https://olivecasazza.github.io/bird-nix/",
                        class: "featured-iframe bird-nix-repl-frame",
                        title: "bird-nix REPL",
                    }
                    figcaption { "Live REPL embedded in-article. Open the playground below for the full reducer and pretty-printer." }
                }
                pre { class: "code-block", code { "{SAMPLE}" } }
                div { class: "demo-cta",
                    a { class: "link demo-cta-link", href: "https://olivecasazza.github.io/bird-nix/", target: "_blank",
                        "open the playground →"
                    }
                    p { class: "muted demo-cta-note",
                        "github-pages deployment · tvix-eval WASM · live REPL"
                    }
                }
            }
            section { class: "article-section",
                h2 { "install" }
                pre { class: "code-block", code { "{INSTALL}" } }
            }
            section { class: "article-section",
                h2 { "links" }
                ul {
                    li { a { class: "link", href: "https://github.com/olivecasazza/bird-nix", target: "_blank", "source" } " - github.com/olivecasazza/bird-nix" }
                    li { a { class: "link", href: "https://olivecasazza.github.io/bird-nix/", target: "_blank", "playground" } " - full REPL on GitHub Pages" }
                    li { a { class: "link", href: "https://hydra.casazza.io/jobset/bird-nix/main", target: "_blank", "Hydra" } " - CI builds" }
                }
            }
        }
    }
}

fn consortium() -> Element {
    const FANOUT_WASM_BUILD: &str = r#"# in a consortium-tests checkout
export PATH=$(nix build --no-link --print-out-paths --inputs-from . consortium#consortium-cli)/bin:$PATH
nix run .#fanout-wasm-build-fleet -- --count 8 --out-dir /tmp/fw &
source /tmp/fw/env
cast -c /tmp/fw/fleet.json health
nix-build nix/fanout-wasm/build-demo -A root --arg leaves 8 --argstr salt hub \
  --no-out-link --max-jobs 0 --builders @/tmp/fw/machines        # hub
src=$(nix-store --add nix/fanout-wasm/build-demo)                  # scatter:
cascade-copy $src -i /tmp/fw/inventory.toml
claw -w 'wasm[1-8]'   -- sh $src/step.sh 0 8
claw -w 'wasm[1-8/2]' -- sh $src/step.sh 1 8
claw -w 'wasm[1-8/4]' -- sh $src/step.sh 2 8
claw -w wasm1         -- sh $src/step.sh 3 8
out=$(nix eval --raw -f nix/fanout-wasm/build-demo --arg leaves 8 root.outPath)
nix copy --no-check-sigs --from ssh-ng://root@wasm1 $out && molt -b < $NIX_REMOTE$out/trace

nix run github:olivecasazza/consortium-tests#fanout-wasm-build -- --count 16   # the same, timed and checked: JSON"#;
    const INSTALL: &str = r#"nix run github:olivecasazza/consortium#claw -- -w 'node[01-16]' uptime
cargo install consortium-cli
pip install consortium"#;
    const USAGE: &str = r#"# Node-set algebra (no network)
pinch -e 'node[01-05,07]'        # node01 node02 node03 node04 node05 node07
pinch -f node1 node2 node3       # node[1-3]
pinch -i 'node[1-5]' 'node[3-7]' # node[3-5]   (intersection)

# Fan-out a command
claw -w 'node[01-16]' -- uptime
claw -w 'node[01-16]' -b -- 'uname -r'

# Drive a Slurm allocation
claw slurm --partition gpu --nodes 4 -- nvidia-smi

# Coalesce piped output
some_command | molt -b

# Deploy a fleet of NixOS hosts
cast deploy --on 'hp[01-03]' switch

# Python - ClusterShell-compatible
import consortium
task = consortium.Task("hostname")
task.run("node[01-16]")"#;

    rsx! {
        article { class: "project-article",
            header {
                h1 { "consortium" }
                p { "A Rust reimplementation of the ClusterShell toolchain. Tokio dispatch core, persistent SSH multiplexers, workspace crates, user-facing binaries, and PyO3 bindings for existing ClusterShell scripts." }
            }
            section { class: "article-section",
                h2 { "recording - nixlab Mac Mini fan-out" }
                figure { class: "project-figure recording-figure",
                    div {
                        id: "asciinema-consortium-container",
                        class: "asciinema-container",
                        onmounted: move |_| {
                            let _ = web_sys::window().and_then(|w: web_sys::Window| {
                                let doc = w.document()?;
                                let js = concat!(
                                    "AsciinemaPlayer.create('/projects-media/cascade-demo.cast',",
                                    " document.getElementById('asciinema-consortium-container'), {",
                                    "  cols: 95, rows: 30, autoPlay: true, loop: true, speed: 0.7,",
                                    "  theme: 'monokai', fontSize: '11px', fit: false,",
                                    "  idleTimeLimit: 2, controls: false",
                                    "});"
                                ).to_string();
                                if doc.query_selector("script[src*='asciinema-player']").ok().flatten().is_none() {
                                    let script = doc.create_element("script").ok()?;
                                    script.set_attribute("src", "/projects-media/asciinema-player.min.js").ok()?;
                                    let link = doc.create_element("link").ok()?;
                                    link.set_attribute("rel", "stylesheet").ok()?;
                                    link.set_attribute("href", "/projects-media/asciinema-player.css").ok()?;
                                    doc.head()?.append_child(&link).ok()?;
                                    doc.head()?.append_child(&script).ok()?;
                                    let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                                        let _ = js_sys::eval(&js);
                                    }).into_js_value();
                                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                                        cb.as_ref().unchecked_ref(), 500,
                                    );
                                    std::mem::forget(cb);
                                } else {
                                    let _ = js_sys::eval(&js);
                                }
                                Some(())
                            });
                        },
                    }
                    figcaption { "Live cascade deploy: cast deploy --on mm[01-05] --cascade --cascade-fanout 2 against the nixlab Mac Mini fleet. pinch exercises the parser, claw fans out uptime across mm01-mm05, molt -b coalesces a kernel-version sweep, cast health probes the NixOS build hosts, and cast eval prints the deployment plan without applying it." }
                }
            }
            section { class: "article-section",
                h2 { "recording - consortium drives a distributed nix build on a wasm fleet" }
                figure { class: "project-figure",
                    img {
                        src: "/projects-media/fanout-wasm-build.gif",
                        alt: "Terminal recording: consortium's cast, cascade-copy, claw and molt driving a 15-derivation Nix merge sort across 8 wasm microVMs, after Nix's own remote builders build the same graph.",
                        loading: "lazy",
                    }
                    figcaption { "One command per step on 8 wasm microVMs, recorded live on a 24-core workstation with the consortium rev consortium-tests pins. First cast health checks the builders. Hub: Nix's own builders, dispatched one at a time. Scatter: cascade-copy relays the graph's source to every guest, then one claw per level builds, each guest pulling its missing child from a peer. molt groups the gathered trace by guest." }
                }
            }
            section { class: "article-section",
                h2 { "build notes - fanout-wasm" }
                p {
                    "A test fleet with no virtualization: N aarch64 Linux guests, each an "
                    a { class: "link", href: "https://github.com/pithings/unkernel", target: "_blank", "unkernel" }
                    " instance (Linux compiled to WebAssembly, aarch64 user space under an emulator) inside one Node process, sharded across worker threads. Every guest has sshd, a Nix store on its own ext4 disk, and real TCP in both directions. Lives in "
                    a { class: "link", href: "https://github.com/olivecasazza/consortium-tests/blob/master/doc/fanout-wasm.md", target: "_blank", "consortium-tests: doc/fanout-wasm.md" }
                    "."
                }
                ul {
                    li { "Inbound TCP without forking unkernel: its NetStack is public API, so the harness registers a flow in the stack's connection table and sends the first SYN itself. The guest's kernel tracks it as a normal ESTABLISHED socket. Guest-to-guest connections are two such flows bridged in-process, or over a MessagePort when the guests are on different workers." }
                    li { "Bring-up on hp02 (40 threads), 64 guests: 1.00 s to sshd-ready, against 2.93 s for fanout64's KVM microVMs on the same host." }
                    li { "Shipping one store path to all 64 with fanout64's own per-hop nix copy: 20.4 s, against fanout64's 4.33 s. Every hop starts ssh and nix-daemon in emulated user space." }
                }
                p {
                    "On that fleet, consortium runs P0 of its own "
                    a { class: "link", href: "https://github.com/olivecasazza/consortium/blob/master/doc/scatter-gather-build.md", target: "_blank", "scatter-gather build spec" }
                    " against Nix's own remote builders. The Node process only hosts the guests. Every step is a consortium command (cast, claw, pinch, cascade-copy, molt) or plain Nix, over real SSH."
                }
                ul {
                    li { "Fleet: the guests are named wasm1 to wasmN and reach each other by name. An ssh wrapper on PATH lets claw, cascade-copy and Nix's ssh-ng reach them by name too. The fleet also writes a Nix machines file, a cascade inventory, and a fleet.json for cast health." }
                    li { "Graph: a merge sort. L leaf derivations each sort 2000 numbers, and a binary tree of merges combines them: 2L-1 derivations, log2(L)+1 levels deep. The builder is the guest's busybox /bin/sh with the Nix sandbox off. Each output records which guest built every derivation under it, as lines molt can read." }
                    li { "Hub: nix-build with every guest listed in builders and max-jobs = 0. Every input goes out from the host and every output comes back." }
                    li { "Scatter: cascade-copy relays the graph's source to every guest, peer to peer. Then one claw per level runs on a pinch stride set (wasm[1-8/2] is wasm1 wasm3 wasm5 wasm7). Each guest evaluates the graph itself, pulls the child it lacks from the guest that built it (nix copy --from ssh-ng://peer), and builds. The host gathers only the root." }
                    li { "Every run checks: cast health finds every builder; cast cascade verify confirms the source really relayed; the root's bytes match an answer the host computes natively; every derivation was built exactly once; and scatter built each one where its plan said." }
                }
                div { class: "table-wrap",
                    table { class: "bird-table",
                        thead {
                            tr { th { "guests" } th { "hub makespan" } th { "scatter makespan" } th { "hub: guests used" } th { "outputs that land on the host (hub / scatter)" } }
                        }
                        tbody {
                            tr { td { "16" } td { "46.0 s" } td { "49.2 s" } td { "4" } td { "31 / 1" } }
                            tr { td { "32" } td { "91.2 s" } td { "78.6 s" } td { "4-5" } td { "63 / 1" } }
                            tr { td { "64" } td { "184.6 s" } td { "151.9 s" } td { "7" } td { "127 / 1" } }
                        }
                    }
                }
                p { class: "muted", "hp02, 3 runs per size, median. Scatter wins by 1.16x at 32 guests and 1.22x at 64, and loses at 16. On slower guests (Alpine's Nix and OpenSSH packages instead of static builds) the hub took 74.1, 147.3 and 285.7 s and the ratios were 1.04x, 1.31x and 1.29x: how much scatter wins depends on what one remote action costs." }
                ul {
                    li {
                        "Nix starts remote builds one at a time. "
                        a { class: "link", href: "https://github.com/NixOS/nix/blob/master/src/libstore/build/derivation-building-goal.cc", target: "_blank", "tryBuildHook" }
                        " blocks the requester until the build hook replies, and the "
                        a { class: "link", href: "https://github.com/NixOS/nix/blob/master/src/nix/build-remote/build-remote.cc", target: "_blank", "hook" }
                        " finishes its SSH connect() before it sends # accept. Here one dispatch takes 0.92 to 0.94 s (1.56 to 1.59 s on the slower guests), so hub mode keeps only 4 to 7 guests busy, however many builders are listed."
                    }
                    li { "A relay is the wrong tool for a few kilobytes. cascade-copy moves the 5.6 KB graph source in log2 rounds, and every hop pays ssh and nix-daemon startup on an emulated guest: 12.1 s at 16 guests, 20.8 s at 64. That's why scatter loses at 16." }
                    li { "Each level waits for its slowest guest. One claw per level is a static plan with a barrier between levels; the spec adds work stealing on top." }
                    li { "Testing consortium found a stale pin. consortium-tests pinned 0.3.0, whose claw -b printed a blank line after every line of SSH output. Master had already fixed it in #46, so the pin moved to ff291e7, and fanout64 re-ran green." }
                    li { "Busybox sort accepts -m but has no merge mode, so it re-sorts everything: 24.2 s against 5.8 s for a two-way merge in awk, on 128k lines in one guest. The merges run in awk." }
                }
                pre { class: "code-block", code { "{FANOUT_WASM_BUILD}" } }
            }
            section { class: "article-section",
                h2 { "scope" }
                p { "Replaces clush, clubak, cluset/nodeset plus the Python library, and adds cast for NixOS fleet deployment. Adapter crates resolve node sets from Slurm, Ray, Ansible, SkyPilot, or Nix flakes while the dispatcher stays scheduler-agnostic." }
            }
            section { class: "article-section",
                h2 { "workspace" }
                ul {
                    li { code { "consortium" } " - node-set parser, async dispatcher, SSH transport." }
                    li { code { "consortium-py" } " - PyO3 ClusterShell-compatible API." }
                    li { code { "consortium-cli" } " - claw, molt, pinch, cast." }
                    li { code { "consortium-nix" } ", " code { "consortium-ansible" } ", " code { "consortium-slurm" } ", " code { "consortium-ray" } ", " code { "consortium-skypilot" } " - fleet and scheduler adapters." }
                    li { code { "consortium-test-harness" } " - upstream ClusterShell parity suite." }
                }
            }
            section { class: "article-section",
                h2 { "binaries" }
                ul {
                    li { code { "claw -w 'node[01-16]' -- uptime" } " - fan-out command execution. Replaces clush. Flags include -b for coalescing identical output, --copy for file transfer, and -l for remote user selection." }
                    li { code { "some_command | molt -b" } " - aggregates node:line stdin into grouped output. Replaces clubak." }
                    li { code { "pinch -e 'node[1-5]'" } " - node-set algebra. Replaces cluset/nodeset with expand, fold, count, intersection, and difference operations." }
                    li { code { "cast deploy --on 'hp[01-03]' switch" } " - NixOS deployment orchestration. Reads fleet.json, builds closures, copies them to host groups, and activates them. Subcommands include build, eval, health, and status." }
                }
            }
            section { class: "article-section",
                h2 { "test-harness contract" }
                p { "ClusterShell's upstream Python suite covers the node-set parser, the event loop, SSH transports, and the CLIs. consortium-test-harness runs that suite against both the original Python implementation and the consortium-py binding, asserting identical results." }
                p { "That test harness is the compatibility contract. The Rust core can be refactored freely, but changes that break parser behavior, grouped output, or Python API parity are blocked at CI." }
            }
            section { class: "article-section",
                h2 { "install" }
                pre { class: "code-block", code { "{INSTALL}" } }
            }
            section { class: "article-section",
                h2 { "usage" }
                pre { class: "code-block", code { "{USAGE}" } }
            }
            section { class: "article-section",
                h2 { "links" }
                ul {
                    li { a { class: "link", href: "https://github.com/olivecasazza/consortium", target: "_blank", "github.com/olivecasazza/consortium" } }
                    li { a { class: "link", href: "https://hydra.casazza.io/jobset/consortium/main", target: "_blank", "hydra.casazza.io/jobset/consortium/main" } " - CI" }
                    li { a { class: "link", href: "https://consortium.cachix.org", target: "_blank", "consortium.cachix.org" } " - binary cache" }
                    li { a { class: "link", href: "https://pypi.org/project/consortium", target: "_blank", "pypi.org/project/consortium" } " - PyO3 bindings" }
                }
            }
        }
    }
}

fn hephaestus() -> Element {
    const CRD: &str = r#"apiVersion: heph.nixlab.io/v1alpha1
kind: MetalMachinePool
metadata: { name: ml-training, namespace: heph-system }
spec:
  replicas: 3
  selector: { role: ml-worker }
  scalingStrategy: PowerCycle
  scaleDownPolicy: LeastUtilized
  cooldownSeconds: 300
---
apiVersion: heph.nixlab.io/v1alpha1
kind: MetalMachine
metadata: { name: hp01, namespace: heph-system, labels: { role: ml-worker } }
spec:
  bmc:
    address: ipmi://192.168.1.221
    protocol: Ipmi
    credentialsSecretRef: hp01-bmc
  networkConfig:
    address: 192.168.1.121/24
    interface: bond0
  hardware:
    cpuCores: 16
    memoryMib: 65536
    gpu: { product: "NVIDIA RTX 5000", count: 1, vramMib: 16384 }
  poolRef: ml-training
    online: true"#;
    const INSTALL: &str = r#"nix run github:casazza-info/hephaestus -- export-crds | kubectl apply -f -

helm install hephaestus ./charts/hephaestus -n heph-system --create-namespace

# Or as a Kubenix module
imports = [ flake.inputs.hephaestus.kubenixModules.hephaestus ];"#;

    rsx! {
        article { class: "project-article",
            header {
                h1 { "hephaestus" }
                p { "A bare-metal lifecycle and autoscaling operator for Kubernetes, written in Rust against kube-rs. Treats physical hosts as first-class K8s objects and reconciles power + pool size through their BMCs." }
            }
            section { class: "article-section",
                h2 { "recording - nixlab IPMI scale-up/down" }
                figure { class: "project-figure recording-figure",
                    div {
                        id: "asciinema-heph-container",
                        class: "asciinema-container",
                        onmounted: move |_| {
                            let _ = web_sys::window().and_then(|w: web_sys::Window| {
                                let doc = w.document()?;
                                let js = concat!(
                                    "AsciinemaPlayer.create('/projects-media/hephaestus-demo.cast',",
                                    " document.getElementById('asciinema-heph-container'), {",
                                    "  cols: 95, rows: 30, autoPlay: true, loop: true, speed: 0.7,",
                                    "  theme: 'monokai', fontSize: '11px', fit: false,",
                                    "  idleTimeLimit: 3, controls: false",
                                    "});"
                                ).to_string();
                                if doc.query_selector("script[src*='asciinema-player']").ok().flatten().is_none() {
                                    let script = doc.create_element("script").ok()?;
                                    script.set_attribute("src", "/projects-media/asciinema-player.min.js").ok()?;
                                    let link = doc.create_element("link").ok()?;
                                    link.set_attribute("rel", "stylesheet").ok()?;
                                    link.set_attribute("href", "/projects-media/asciinema-player.css").ok()?;
                                    doc.head()?.append_child(&link).ok()?;
                                    doc.head()?.append_child(&script).ok()?;
                                    let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                                        let _ = js_sys::eval(&js);
                                    }).into_js_value();
                                    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                                        cb.as_ref().unchecked_ref(), 500,
                                    );
                                    std::mem::forget(cb);
                                } else {
                                    let _ = js_sys::eval(&js);
                                }
                                Some(())
                            });
                        },
                    }
                    figcaption { "Real 3 → 0 → 3 power cycle: kubectl patch metalmachinepool hpc-workers against nixlab ProLiant hosts. The operator sends IPMI power-off to all three simultaneously, waits for them to reach Available, then powers them back on. Firmware POST dominates — the controller's reconcile loop runs in milliseconds." }
                }
            }
            section { class: "article-section",
                h2 { "why" }
                p { "Kubernetes scales pods. Cluster-autoscaler scales cloud instances. Neither does anything for the bare-metal host: a saturated on-prem pool means someone in the rack or clicking a vendor BMC web UI. Existing tools (Metal3, Tinkerbell) target hyperscale provisioning pipelines and pull in their own CRD ecosystems. Hephaestus is intentionally smaller: it keeps a labelled host pool at a target replica count by power-cycling the underlying BMCs." }
                p { "The operator sits between Kubernetes scheduling intent and the physical machines in a lab or HPC fleet. Instead of treating bare-metal nodes as static inventory, it allows a pool to scale up for queued work and drain back down when the pool is no longer needed." }
            }
            section { class: "article-section",
                h2 { "CRDs" }
                p { "MetalMachine describes one host: BMC address + protocol (IPMI / Redfish / WakeOnLAN), credentials secret, network config, hardware profile (CPU/memory/GPU), and a pool reference. Status tracks phase (Registering | Inspecting | Available | Provisioning | JoiningCluster | Ready | Deprovisioning | PoweringOff | Error), BMC reachability, current power state, and the K8s node name once the host has joined." }
                p { "MetalMachinePool is a label-selected group of MetalMachines with desired replicas, a scalingStrategy (PowerCycle for warm hosts, PxeProvision for clean re-installs), and a scaleDownPolicy (LeastUtilized | Newest). The pool controller diffs Ready vs desired and instructs the per-machine controller to power on or off, with a configurable cooldown to avoid thrash." }
                pre { class: "code-block", code { "{CRD}" } }
            }
            section { class: "article-section",
                h2 { "workspace shape" }
                ul {
                    li { code { "hephaestus-api" } " - CRD types, schemars-generated OpenAPI." }
                    li { code { "hephaestus" } " - controller binary; kube reconciler, IPMI/Redfish/WoL transports, and Prometheus metrics on :8080/metrics." }
                    li { code { "hephaestus-grpc" } " - gRPC service for external schedulers to query pool state." }
                    li { code { "hephaestus-operator-lib" } " - shared telemetry and export-crds CLI scaffolding, reused by sibling operators." }
                }
            }
            section { class: "article-section",
                h2 { "case study - nixlab fleet" }
                p { "Live in production on the nixlab cluster. Manages three ProLiant workers (hp01-03) plus a multi-GPU node (8× GPU) for heavier training jobs, alongside five Mac Mini agents (mm01-05) that handle CI dispatch. Power events flow through IPMI for the ProLiants and the GPU node, and Wake-on-LAN for the Macs (no BMC). The hpc-workers pool scales 0 → 3 ProLiants when SkyPilot tasks queue up, and the gpu-pool brings the 8× GPU node online only when training jobs actually need it — both drain back to zero when idle. End-to-end from kubectl patch metalmachinepool to a Ready node sits around 90 s, dominated by firmware POST + PXE — the controller itself reconciles in tens of milliseconds." }
            }
            section { class: "article-section",
                h2 { "install" }
                pre { class: "code-block", code { "{INSTALL}" } }
            }
            section { class: "article-section",
                h2 { "links" }
                ul {
                    li { a { class: "link", href: "https://hydra.casazza.io/jobset/hephaestus/main", target: "_blank", "hydra.casazza.io/jobset/hephaestus/main" } " - CI" }
                    li { a { class: "link", href: "https://hephaestus.cachix.org", target: "_blank", "hephaestus.cachix.org" } " - binary cache" }
                    li { code { "ghcr.io/casazza-info/hephaestus" } " - container image" }
                }
                p { class: "muted", "Source repository is private. Contact for access." }
            }
        }
    }
}

fn panel_kit_page(workspace: &workspace::state::PanelWorkspace<Panel>) -> Element {
    const INSTALL: &str = r#"[dependencies]
panel-kit = { git = "https://github.com/ocasazza/panel-kit" }"#;

    rsx! {
        article { class: "project-article",
            header {
                h1 { "panel-kit" }
                p { "A generic window tiling layout manager library for Rust and WebAssembly, powering desktop-like workspace environments in Dioxus web apps and Ratatui terminal interfaces." }
            }
            section { class: "article-section",
                h2 { "overview" }
                p { "panel-kit implements a full windowing state machine with support for both floating (free placement) and tiling (auto-grid) workspace modes. It provides macOS-style traffic light window controls, drag-to-reorder tiling, a minimized-panel dock, and layout persistence to localStorage or file-based stores. On top of the windowing layer it ships reusable content widgets: typed data tables, Grafana and lightweight IDE panels, session-tree/timeline/swimlane trace views, a semantic role-named theme system, and a Monaco-based code editor with a `.pest` grammar language." }
                p { "Originally designed for desktop dashboards and terminal interfaces, the project is structured as a cargo workspace separating the platform-agnostic layout mathematics from the rendering engines." }
            }
            section { class: "article-section",
                h2 { "architecture" }
                ul {
                    li { b { "panel-kit-core" } ": The core renderer-agnostic state machine. It manages panel geometry, window states (floating, minimized, maximized), drag-and-resize mathematics, viewport clamping, and serialized layouts. It does not use any web or platform-specific APIs and is purely mathematical (units are pixels on web or cells in terminal)." }
                    li { b { "panel-kit" } ": The Dioxus web renderer implementation. Translates browser DOM events into layout updates, integrates localStorage persistence, and supplies the CSS chrome styling." }
                    li { b { "panel-kit-tui" } ": The Ratatui terminal renderer. Uses Crossterm for terminal mouse inputs and renders panels inside terminal cells, with persistence to JSON files." }
                    li { b { "panel-kit-grammar" } ": Declarative grammars and toposes. A grammar (a `pest` runtime grammar with a capture map, or JSON pointers) turns raw input into a renderer-neutral `Site`; a topos is one UI/UX regime over that site — a `WorkspaceSpec` plus per-binding panel content models. A `pest` grammar that declares `line_records` parses appended lines apart, so a live feed extends its `Site` without reparsing." }
                }
            }
            section { class: "article-section",
                h2 { "key features" }
                ul {
                    li { b { "Tiling & Floating" } " — Smooth switching between free-floating desktop windows and a structured grid layout." }
                    li { b { "Layout Persistence" } " — Restores window geometries, maximized/minimized state, and workspace mode on reload." }
                    li { b { "Viewport Clamping" } " — Shrinking the window clamps panels within bounds without overwriting their original size, allowing them to spring back when resized." }
                    li { b { "Multi-Frontend" } " — The core is shared between WebAssembly browser applications and native TUI terminal applications." }
                    li { b { "Typed Data Tables" } " — A semantic table model (typed columns, rows, query) rendered by one memoized interactive component; declared alignment is never overridden, and tables are named by their owner so ids cannot collide." }
                    li { b { "Semantic Theming" } " — Role-named `--color-*` tokens (primary, highlight, text-muted, …) shared between the web CSS and the TUI styles, with dark and paper presets and JSON theme specs (`spec-json`)." }
                    li { b { "Trace" } " — Agent and session activity as a session-tree rail, a timeline, a swimlane graph and a sequence-diagram lane view, filtering by window, agent, item, kind and tone; any node opens its full set of facts in place." }
                }
            }
            section { class: "article-section",
                h2 { "demos" }
                p { "Both frontends run this one core: the browser workspace that hosts "
                    "this site, and the terminal workspace compiled to WebAssembly so it "
                    "can run in the page." }
                {demo_actions(panel_revealer(workspace), "proj-links")}
            }
            section { class: "article-section",
                h2 { "install" }
                pre { class: "code-block", code { "{INSTALL}" } }
            }
            section { class: "article-section",
                h2 { "links" }
                ul {
                    li { a { class: "link", href: "https://github.com/ocasazza/panel-kit", target: "_blank", "source" } " - github.com/ocasazza/panel-kit" }
                }
            }
        }
    }
}

const DEMO_CSS: &str = r#"
.ws.tiling .panel-status { flex: 1 1 100%; }
.tip-target { border-bottom: 1px dashed var(--color-text-muted); cursor: help; }
.topbar button { background: var(--color-background); color: var(--color-text); border: 1px solid var(--color-border);
  border-radius: 3px; padding: .15rem .5rem; font-size: .72rem; cursor: pointer; }
.topbar button:hover { border-color: var(--color-text); }
.status-list { margin: .25rem 0; padding-left: 1.1rem; }
.status-list li { color: var(--color-text-muted); }
textarea.notes { width: 100%; height: 70%; background: var(--color-background); color: var(--color-text);
  border: 1px solid var(--color-border); border-radius: 3px; font-family: var(--mono);
  font-size: .78rem; padding: .4rem; resize: none; }
.demo-trace { display: flex; flex-direction: column; min-height: 0; height: 100%; }
.demo-trace > .pk-tr { flex: 1 1 auto; min-height: 0; }
"#;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum DemoPanel {
    Notes,
    Preview,
    Status,
    Help,
    Trace,
    Timeline,
}

impl PanelKind for DemoPanel {
    fn title(self) -> &'static str {
        match self {
            DemoPanel::Notes => "Notes",
            DemoPanel::Preview => "Preview",
            DemoPanel::Status => "Status",
            DemoPanel::Help => "Help",
            DemoPanel::Trace => "trace",
            DemoPanel::Timeline => "timeline",
        }
    }
}

fn demo_default_layout() -> Vec<PanelWin<DemoPanel>> {
    let mut b = LayoutBuilder::new();
    // The trace graph leads: it needs the full width for its lanes and rows.
    // Help starts minimized, so its slot overlaps the row below it (as it did
    // when it sat inside the Status row).
    let mut help = b.at(DemoPanel::Help, 660.0, 340.0, 380.0, 240.0);
    help.state = WinState::Minimized;
    vec![
        b.at(DemoPanel::Trace, 16.0, 16.0, 1024.0, 400.0),
        b.at(DemoPanel::Notes, 16.0, 432.0, 420.0, 250.0),
        b.at(DemoPanel::Preview, 452.0, 432.0, 420.0, 250.0),
        b.at(DemoPanel::Status, 16.0, 698.0, 560.0, 200.0),
        b.at(DemoPanel::Timeline, 592.0, 698.0, 448.0, 200.0),
        help,
    ]
}

fn panel_kit_web_demo() -> Element {
    let workspace = workspace::state::use_panel_workspace(
        "panel_kit_web_demo_workspace",
        demo_default_layout,
        Mode::Floating,
        workspace::catalog::demo_catalog,
        TileFillOrder::RowMajor,
    );
    workspace::state::mount_viewport_observer(&workspace);
    workspace::state::drive_tile_drag(&workspace);
    let tip = use_signal(|| Option::<(f64, f64)>::None);
    let emit = workspace::events::workspace_event_handler(&workspace);

    let snapshot = workspace.snapshot.read();
    let mut scratch = workspace.scratch.borrow_mut();
    let frame = workspace::state::project_workspace(&workspace, &snapshot, &mut scratch);
    let root_class = panel_kit::widgets::root::root_class(&frame);
    let workspace_class = workspace::state::workspace_area_class(&frame);
    let workspace_style = frame
        .tile_grid
        .map(panel_kit::widgets::root::tile_grid_style)
        .unwrap_or_default();
    let mode_label = match frame.mode {
        Mode::Floating => "floating",
        Mode::Tiling => "tiling",
    };
    let is_mobile = frame.surface.class == SurfaceClass::Compact;

    let pointer_move_workspace = workspace.clone();
    let pointer_up_workspace = workspace.clone();
    let pointer_cancel_workspace = workspace.clone();
    let key_workspace = workspace.clone();
    let wheel_workspace = workspace.clone();
    let reset_workspace = workspace.clone();

    rsx! {
        div {
            style: "width: 100%; height: 100%; position: relative; overflow: hidden;",
            onpointerdown: move |event: PointerEvent| event.stop_propagation(),
            onpointermove: move |event: PointerEvent| event.stop_propagation(),
            onpointerup: move |event: PointerEvent| event.stop_propagation(),
            onpointercancel: move |event: PointerEvent| event.stop_propagation(),
            style { {DEMO_CSS} }
            div {
                class: "{root_class}",
                tabindex: "0",
                onpointermove: move |event: PointerEvent| {
                    workspace::events::handle_pointer_move(&pointer_move_workspace, &event)
                },
                onpointerup: move |event: PointerEvent| {
                    workspace::events::handle_pointer_up(&pointer_up_workspace, &event)
                },
                onpointercancel: move |event: PointerEvent| {
                    workspace::events::handle_pointer_cancel(&pointer_cancel_workspace, &event)
                },
                onkeydown: move |event: KeyboardEvent| {
                    event.stop_propagation();
                    workspace::events::handle_key(&key_workspace, &event);
                },
                header { class: "topbar",
                    h1 { "panel-kit workspace demo" }
                    span { class: "hint", "mode: {mode_label} · press t to toggle · drag, resize, traffic lights" }
                    button {
                        onclick: move |_| workspace::state::reset_workspace(&reset_workspace),
                        "reset layout"
                    }
                }
                div {
                    class: "{workspace_class}",
                    style: "{workspace_style}",
                    onwheel: move |event: WheelEvent| {
                        event.stop_propagation();
                        workspace::events::handle_wheel(&wheel_workspace, &event);
                    },
                    for panel in frame.panels.iter().copied() {
                        if let Some(meta) = workspace.catalog.get(panel.key) {
                            {
                                let panel_class = format!("panel-{}", meta.slug);
                                let maximized = matches!(panel.placement, Placement::Maximized);
                                panel_kit::widgets::panel::panel_shell_with_events(
                                    panel,
                                    Some(&panel_class),
                                    rsx! {
                                        {panel_kit::widgets::panel::panel_chrome_with_events(
                                            panel,
                                            meta,
                                            emit,
                                            Some(panel_kit::widgets::panel::traffic_lights(panel, emit)),
                                            None,
                                        )}
                                        {panel_kit::widgets::panel::panel_body(demo_panel_body(
                                            panel.key,
                                            maximized,
                                            &snapshot,
                                            mode_label,
                                            is_mobile,
                                            tip,
                                        ))}
                                        {panel_kit::widgets::panel::resize_grip(panel, emit)}
                                    },
                                    emit,
                                )
                            }
                        }
                    }
                }
                {panel_kit::widgets::dock::dock(frame.dock, &workspace.catalog, emit, None)}
                if let Some((x, y)) = tip() {
                    div { class: "tip-overlay", style: "left:{x}px; top:{y}px;",
                        b { "tip_pos in action" }
                        p { "Placed left of the cursor, flipped right when there's "
                            "no room, and clamped inside the viewport." }
                    }
                }
            }
        }
    }
}

fn demo_panel_body(
    kind: DemoPanel,
    maximized: bool,
    snapshot: &panel_kit_core::reducer::Snapshot<DemoPanel>,
    mode_label: &'static str,
    is_mobile: bool,
    mut tip: Signal<Option<(f64, f64)>>,
) -> Element {
    match kind {
        DemoPanel::Notes => rsx! {
            p { "Type below, then press " b { "t" } " — the mode shortcut is "
                "suppressed by the " code { "is_editing()" } " gate while this "
                "textarea has focus. Click elsewhere and " b { "t" } " toggles "
                "tiling⇄floating." }
            textarea { class: "notes", placeholder: "type here…" }
        },
        DemoPanel::Preview => rsx! {
            p { "The body renderer receives " code { "(kind, maximized)" } "." }
            p { "This panel is currently "
                b { if maximized { "maximized" } else { "not maximized" } }
                " — press the green light to flip it." }
        },
        DemoPanel::Status => {
            let viewport = snapshot.viewport;
            let drag_txt = match snapshot.drag {
                Some(drag) => format!(
                    "{} panel #{}",
                    match drag.kind {
                        panel_kit_core::DragKind::Move => "moving",
                        panel_kit_core::DragKind::Resize => "resizing",
                    },
                    drag.idx
                ),
                None => "none".to_string(),
            };
            let tile_drag_txt = match snapshot.tile_drag {
                Some(drag) => format!("reordering “{}”", drag.key.title()),
                None => "none".to_string(),
            };
            let rows = snapshot
                .panels
                .iter()
                .map(|panel| {
                    let state = match panel.state {
                        WinState::Floating => "floating",
                        WinState::Minimized => "minimized",
                        WinState::Maximized => "maximized",
                    };
                    format!(
                        "{}: x={:.0} y={:.0} w={:.0} h={:.0} z={} ({})",
                        panel.kind.title(),
                        panel.x,
                        panel.y,
                        panel.w,
                        panel.h,
                        panel.z,
                        state
                    )
                })
                .collect::<Vec<_>>();
            rsx! {
                p {
                    "mode: " b { "{mode_label}" }
                    " · viewport: " b { "{viewport.width:.0}×{viewport.height:.0}" }
                    " · compact surface: " b { "{is_mobile}" }
                }
                p { "drag: " b { "{drag_txt}" } " · tile drag: " b { "{tile_drag_txt}" } }
                p { "stored geometry (clamping never rewrites it — shrink the "
                    "window and these numbers hold; grow it back and panels "
                    "spring back):" }
                ul { class: "status-list",
                    for row in rows {
                        li { "{row}" }
                    }
                }
                p {
                    span {
                        class: "tip-target",
                        onmousemove: move |event: MouseEvent| {
                            let coordinates = event.client_coordinates();
                            tip.set(Some(panel_kit::tip_pos(
                                coordinates.x,
                                coordinates.y,
                                228.0,
                                96.0,
                            )));
                        },
                        onmouseleave: move |_| tip.set(None),
                        "ⓘ hover me for a tip_pos tooltip"
                    }
                    " — try it with the window scrolled so the cursor is "
                    "near the left or bottom edge."
                }
                p { "layout persists to localStorage under "
                    code { "panel_kit_web_demo_workspace" } " — reload to verify." }
            }
        }
        DemoPanel::Trace => rsx! { div { class: "demo-trace", TraceDemo {} } },
        DemoPanel::Timeline => rsx! { TimelineDemo {} },
        DemoPanel::Help => rsx! {
            p { b { "This panel started minimized" } " (a dock chip) via "
                code { "WinState::Minimized" } " in the default layout." }
            ul { class: "status-list",
                li { "red light: toggle floating⇄tiling" }
                li { "yellow light: minimize to the dock" }
                li { "green light: maximize / restore" }
                li { "floating: drag the header to move, the corner to resize, "
                     "mousedown to raise (z-order)" }
                li { "tiling: drag a header over another panel to reorder" }
                li { "narrow the window under 760px for the mobile stack" }
            }
        },
    }
}

/// The trace graph over the deterministic sample: modes, query, legend and the
/// inspector all live in `GraphState`.
#[component]
fn TraceDemo() -> Element {
    let activity = use_hook(|| {
        let a = sample::activity();
        (Rc::new(a.events), Rc::new(a.tree), a.now)
    });
    let mut state = use_signal(|| GraphState {
        window: "30d".to_owned(),
        tree: true,
        ..GraphState::default()
    });
    rsx! {
        Trace {
            id: "demo-trace",
            state: state.read().clone(),
            events: activity.0.clone(),
            tree: activity.1.clone(),
            now: activity.2,
            on_action: move |action| {
                let _ = state.write().reduce(action);
            },
        }
    }
}

/// The same component as a rail: a row opens its facts under itself.
#[component]
fn TimelineDemo() -> Element {
    let data = use_hook(|| Rc::new(sample::session_tree()));
    let mut open = use_signal(Expansion::new);
    let mut selected = use_signal(|| None::<String>);
    let options = RailOptions {
        title: "timeline".to_owned(),
        dom_id: "demo-timeline".to_owned(),
        separators: true,
        ..RailOptions::default()
    };
    let view = vertical_with(
        &data.events,
        &data.item,
        &data.tree,
        &open.read(),
        options.wrap,
    )
    .view(&RailOptions {
        selected: selected.read().clone(),
        on_select: true,
        ..options
    });
    rsx! {
        TraceRail {
            view,
            expanded: open.read().clone(),
            on_toggle: move |id: String| {
                open.write().toggle(&id);
                selected.set(Some(id));
            },
            on_open_all: move |ids: Vec<String>| open.write().open_all(ids.iter().map(String::as_str)),
            on_close_all: move |_| open.write().close_all(),
        }
    }
}

fn panel_kit_tui_demo() -> Element {
    rsx! {
        div { class: "panel-kit-demo-wrapper",
            div { class: "panel-kit-info-overlay",
                h2 { "panel-kit" }
                p { "A window tiling layout manager for Rust and WASM. Supports floating/tiling workspaces, drag-to-reorder, minimize dock, and layout persistence. Works in browsers (Dioxus) and terminals (Ratatui)." }
                p { class: "dim", "Try dragging and resizing panels below. State persists across reloads." }
            }
            iframe {
                src: "/wasm/panel-kit-tui/browser_tui.html",
                class: "featured-iframe panel-kit-tui-frame",
                title: "panel-kit terminal demo",
                onload: |_| {
                    let _ = web_sys::window().and_then(|w| w.dispatch_event(&web_sys::Event::new("resize").unwrap()).ok());
                },
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Styles
// ─────────────────────────────────────────────────────────────────────────────

const APP_CSS: &str = r#"
/* The site's palette, stated once: graphite surfaces, teal for what is live or
   selected, yellow for a warning, red for a failure. Every panel-kit role is
   named so none falls back to the library's blueprint-and-CMY defaults. This
   block loads after panel-kit's stylesheet and wins at equal specificity. */
:root {
  --color-background: #0a0a0a;
  --color-surface: #0a0a0a;
  --color-text: #ededed;
  --color-text-muted: #7a7a7a;
  --color-divider: #262626;
  --color-border: #3a3a3a;
  /* teal: live, selected, links, the mode light */
  --color-primary: #5dcdbe;
  --color-success: #5dcdbe;
  --color-focus-ring: #5dcdbe;
  /* yellow: a warning, the minimize light */
  --color-warning: #f0dd7d;
  --color-tertiary: #f0dd7d;
  /* red: a failure, an error, the maximize light */
  --color-failure: #d45547;
  --color-error: #d45547;
  --color-secondary: #d45547;
  /* slate teal: neutral metadata */
  --color-info: #579db4;
  --color-inverse-background: #ededed;
  --color-inverse-text: #0a0a0a;
  --color-contrast: #0a0a0a;
}

/* The name is the page's heading, not a light: emphasis comes from weight and
   size, so it is the one bright text colour and the hue stays on what means
   something (teal live, yellow warning, red failure). */
.name {
  color: var(--color-text);
  font-weight: 700;
}

/* The notebook's frame sits over a placeholder that names the load, so the
   panel is never an empty hole while pyodide arrives. */
.notebook-shell { position: relative; width: 100%; height: 100%; min-height: 240px; }
.notebook-placeholder {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  align-items: flex-start;
  justify-content: flex-start;
  padding: 4px 0;
  color: var(--color-text-muted);
  font-size: 11px;
  letter-spacing: 0.06em;
}
.notebook-placeholder-label {
  color: var(--color-text);
  font-weight: 700;
  text-transform: uppercase;
}
/* The frame fills the shell it was given. Without both declarations an iframe
   falls back to its 300x150 default and the notebook renders in a strip. */
.notebook-iframe {
  position: relative;
  z-index: 1;
  display: block;
  width: 100%;
  height: 100%;
  border: 0;
  background: transparent;
}

/* Inline actions that raise a panel, styled as the same "↳ label" links the
   project list uses; a button so it can carry a click. */
.proj-act {
  margin: 0;
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  color: var(--color-primary);
  cursor: pointer;
}
.proj-act:hover { text-decoration: underline; }
.proj-act:focus-visible { outline: 1px solid var(--color-focus-ring); outline-offset: 2px; }

.ws-root {
  height: 100dvh;
  max-height: 100dvh;
  overflow: hidden;
}

/* Embedded TUI demos need a real flex sizing context. Without one the
   percentage-height wrapper is content-sized by .panel-body, so its iframe
   can collapse or overflow when the panel is resized. */
.panel-panel-kit-terminal-demo .panel-body {
  display: flex;
  flex-direction: column;
  overflow: hidden !important;
}

.ws-root:not(.compact) .panel-featured .panel-body {
  display: flex;
  overflow: hidden;
  padding: 1.55rem .4rem .4rem;
}

.panel-flocking-demo .panel-body,
.panel-pipedream-demo .panel-body,
.panel-panel-kit-tui-demo .panel-body,
.panel-kinematics-notebook .panel-body,
.panel-inverse-kinematics-notebook .panel-body,
.panel-wigglystuff-notebook .panel-body {
  display: flex;
  overflow: hidden;
  padding: 1.55rem .4rem .4rem;
}

/* Mobile: let notebook/demo panels expand */
.compact .panel-kinematics-notebook .panel-body,
.compact .panel-inverse-kinematics-notebook .panel-body,
.compact .panel-wigglystuff-notebook .panel-body,
.compact .panel-flocking-demo .panel-body,
.compact .panel-pipedream-demo .panel-body {
  max-height: none;
  min-height: 60vh;
}

/* Info panel */
.info-panel { font-size: 13px; line-height: 1.5; padding: 4px 2px; }
.info-panel .name { font-size: 1.5rem; margin: 0 0 12px 0; }
.info-panel .section-title { font-size: 1rem; color: var(--color-success); margin: 12px 0 6px 0; font-weight: 400; }
.info-panel .contact { margin-bottom: 8px; }
.info-panel .contact div { margin: 2px 0; }
.link { color: var(--color-primary); text-decoration: underline; text-underline-offset: 2px; }

/* Links shimmer under the pointer: `rainbow-text-animated` on hover. The
   underline keeps its colour while the text is clipped to the gradient. */
.rainbow-text-animated,
.link:hover,
.proj-link:hover,
.ext:hover,
.info-panel button.pk-tr-rail-hit[title$="↗"]:hover .pk-tr-rail-label {
  background: linear-gradient(to right, #6666ff, #0099ff, #00ff00, #ff3399, #6666ff);
  background-size: 400% 100%;
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
  animation: rainbow_animation 6s ease-in-out infinite;
}
.link:hover,
.proj-link:hover,
.info-panel button.pk-tr-rail-hit[title$="↗"]:hover .pk-tr-rail-label {
  text-decoration-color: var(--color-primary);
}
@keyframes rainbow_animation {
  0%, 100% { background-position: 0 0; }
  50% { background-position: 100% 0; }
}
@media (prefers-reduced-motion: reduce) {
  .rainbow-text-animated,
  .link:hover,
  .proj-link:hover,
  .ext:hover,
  .info-panel button.pk-tr-rail-hit[title$="↗"]:hover .pk-tr-rail-label {
    animation: none;
  }
}

/* Projects: the grouped list beside its timeline rail, scrolled together.
   Each column scrolls on its own, so the panel body only frames them. */
.panel-projects .panel-body { display: flex; overflow: hidden; }
.info-projects {
  flex: 1;
  min-width: 0;
  min-height: 0;
  container-type: inline-size;
  font-size: 13px;
  line-height: 1.5;
}
.proj-split {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  height: 100%;
}
.proj-list { min-height: 0; overflow-y: auto; padding: 4px 8px 4px 2px; }
.proj-rail-col {
  min-height: 0;
  overflow-y: auto;
  border-left: 1px solid var(--color-divider);
}
.proj-rail-col .pk-tr-rail-row { transition: opacity 160ms ease; }
/* Rows select rather than expand: no carets. */
.proj-rail-col .pk-tr-rail-caret { display: none; }
/* Too narrow for two columns: the list alone. */
@container (max-width: 560px) {
  .proj-split { grid-template-columns: minmax(0, 1fr); }
  .proj-rail-col { display: none; }
}

/* Projects list */
.cat { margin-bottom: 14px; }
.cat-subject { color: var(--color-text-muted); text-transform: uppercase; letter-spacing: 0.1em; font-size: 10px; margin-bottom: 6px; }
.proj {
  margin-bottom: 10px;
  padding-left: 8px;
  border-left: 2px solid transparent;
  transition: border-color 160ms ease;
}
.proj.on { border-left-color: var(--color-primary); }
.proj-link { color: var(--color-primary); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
.proj-text { color: var(--color-text); margin-top: 2px; }
.proj-links { display: flex; flex-wrap: wrap; gap: 4px 14px; margin-top: 4px; }
.ext { color: var(--color-text-muted); font-size: 11px; text-decoration: none; }

/* Experience: one branch per company. Rows are buttons only so roles can
   fold and linked highlights can open: those two read as clickable (a role
   carries `aria-expanded`, a linked highlight's title ends in `↗`); the rest
   stay inert. */
.info-panel .pk-tr-rail { padding: 0; }
.info-panel button.pk-tr-rail-hit { cursor: default; }
.info-panel button.pk-tr-rail-hit:hover { background: transparent; }
.info-panel button.pk-tr-rail-hit[aria-expanded],
.info-panel button.pk-tr-rail-hit[title$="↗"] { cursor: pointer; }
.info-panel button.pk-tr-rail-hit[aria-expanded]:hover,
.info-panel button.pk-tr-rail-hit[title$="↗"]:hover { background: var(--color-surface); }
.info-panel button.pk-tr-rail-hit[title$="↗"] .pk-tr-rail-label {
  text-decoration: underline dotted;
  text-underline-offset: 3px;
}

/* Featured panel content */
.featured-iframe {
  width: 100%;
  height: 100%;
  flex: 1;
  min-height: 0;
  border: none;
  background: var(--color-background);
  color-scheme: dark;
}
.notebook-iframe {
  background: #0a0a0a;
}

.panel-kit-demo-wrapper {
  display: flex;
  flex-direction: column;
  position: absolute;
  inset: 0;
  padding-top: var(--panel-head-h, 22px);
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}
.panel-kit-info-overlay {
  padding: 0.75rem 1rem;
  background: var(--color-background);
  border-bottom: 1px solid var(--color-divider);
}
.panel-kit-info-overlay h2 {
  margin: 0 0 0.25rem 0;
  font-size: 1.1rem;
  color: var(--color-success);
  font-weight: 400;
}
.panel-kit-info-overlay p {
  margin: 0 0 0.25rem 0;
  font-size: 0.85rem;
  line-height: 1.4;
}
.panel-kit-info-overlay .dim { color: var(--color-text-muted); margin: 0; }
.panel-kit-tui-frame {
  display: block;
  flex: 1;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  border: none;
}

.featured-info {
  padding: 1rem;
  height: 100%;
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: center;
  text-align: center;
}
.featured-info h1 {
  color: var(--color-success);
  font-size: 1.5rem;
  margin: 0 0 0.5rem 0;
  font-weight: 400;
}
.featured-info p {
  color: var(--color-text);
  margin: 0.25rem 0;
}
.featured-links {
  margin-top: 1rem;
  display: flex;
  gap: 1rem;
}

/* Featured demo container */
.featured-demo {
  width: 100%;
  height: 100%;
  flex: 1;
  min-height: 0;
  position: relative;
}
.featured-demo canvas {
  width: 100% !important;
  height: 100% !important;
  display: block;
  image-rendering: pixelated;
  image-rendering: crisp-edges;
  -ms-interpolation-mode: nearest-neighbor;
}
.featured-demo canvas#pipedream-canvas {
  width: 40% !important;
  height: 40% !important;
  transform: scale(2.5);
  transform-origin: top left;
}

/* Project detail pages */
.project-article {
  width: 100%;
  max-width: 100%;
  margin: 0;
  padding: 4px 12px 18px;
  font-size: 13px;
  line-height: 1.58;
}
.project-article header {
  margin-bottom: 18px;
}
.project-article h1 {
  color: var(--color-success);
  font-size: 1.4rem;
  margin: 0 0 4px;
  font-weight: 400;
}
.project-article h2 {
  color: var(--color-success);
  font-size: .95rem;
  margin: 0;
  font-weight: 400;
}
.project-article p {
  margin: 0;
}
.project-article ul {
  margin: 0;
  padding-left: 1.2rem;
}
.article-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 0 0 18px;
}
.muted {
  color: var(--color-text-muted);
  font-size: 12px;
}
.code-block {
  margin: 0;
  padding: 10px 12px;
  overflow: auto;
  background: color-mix(in srgb, var(--color-divider) 38%, var(--color-background));
  border: 1px solid var(--color-divider);
  border-radius: 4px;
  color: var(--color-text);
  font-size: 12px;
  line-height: 1.45;
}
.table-wrap {
  overflow-x: auto;
}
.bird-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.bird-table th,
.bird-table td {
  padding: 4px 12px 4px 0;
  text-align: left;
  vertical-align: top;
}
.bird-table th {
  color: var(--color-text-muted);
  font-weight: 400;
}
.project-figure {
  height: 100%;
  margin: 0;
  padding: 1.55rem .4rem .4rem;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.asciinema-container {
  flex: 1;
  min-width: 0;
  min-height: 120px;
  overflow-y: auto;
  overflow-x: hidden;
}
/* Override asciinema-player's internal overflow:hidden so the full
   terminal is scrollable within the panel instead of clipped. */
.asciinema-container .ap-player {
  overflow: visible !important;
}
.asciinema-container .ap-terminal {
  overflow: visible !important;
}
.cascade-split {
  display: flex;
  gap: 8px;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
.cascade-tree {
  flex: 0 0 260px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-start;
  gap: 4px;
  padding: 12px 8px;
  overflow-y: auto;
  background: rgba(0,0,0,0.3);
  border: 1px solid var(--color-divider);
  border-radius: 4px;
}
.tree-title {
  color: var(--color-text-muted);
  font-size: 10px;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  margin-bottom: 8px;
}
.tree-round {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  width: 100%;
}
.round-label {
  color: var(--color-text-muted);
  font-size: 9px;
  width: 20px;
  padding-top: 4px;
  text-align: right;
  flex-shrink: 0;
}
.tree-col {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0;
  flex: 1;
}
.tree-row {
  display: flex;
  gap: 6px;
  justify-content: center;
}
.tree-branch {
  display: flex;
  gap: 40px;
  height: 14px;
}
.tree-line {
  display: block;
  width: 1px;
  height: 100%;
  background: var(--color-border);
}
.tree-node {
  padding: 3px 10px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: bold;
  border: 1px solid var(--color-border);
  background: var(--color-surface);
  color: var(--color-text-muted);
  white-space: nowrap;
  animation: node-pop 0.3s ease-out;
}
@keyframes node-pop {
  from { opacity: 0; transform: scale(0.7); }
  to { opacity: 1; transform: scale(1); }
}
.tree-source {
  border-color: var(--color-warning);
  color: var(--color-warning);
  background: rgba(240,221,125,0.08);
}
.tree-active {
  border-color: var(--color-primary);
  color: var(--color-primary);
  background: rgba(217,185,76,0.08);
  animation: node-pop 0.3s ease-out, pulse-border 1.5s ease-in-out infinite 0.3s;
}
@keyframes pulse-border {
  50% { box-shadow: 0 0 8px rgba(217,185,76,0.4); }
}
.tree-done {
  border-color: var(--color-success);
  color: var(--color-success);
  background: rgba(93,205,190,0.05);
}
.tree-summary {
  margin-top: auto;
  color: var(--color-text-muted);
  font-size: 10px;
  text-align: center;
  padding-top: 12px;
}
.heph-panel {
  flex: 0 0 220px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px 10px;
  background: rgba(0,0,0,0.3);
  border: 1px solid var(--color-divider);
  border-radius: 4px;
}
.heph-replicas {
  display: flex;
  align-items: baseline;
  gap: 4px;
  justify-content: center;
}
.heph-replica-num {
  font-size: 28px;
  font-weight: bold;
  color: var(--color-primary);
}
.heph-replica-label {
  font-size: 11px;
  color: var(--color-text-muted);
}
.heph-phase {
  text-align: center;
  font-size: 10px;
  color: var(--color-text-muted);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.heph-hosts {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 4px;
}
.heph-host {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 6px 10px;
  border-radius: 3px;
  border: 1px solid var(--color-border);
  background: var(--color-surface);
  font-size: 11px;
  animation: node-pop 0.3s ease-out;
}
.heph-host-name { font-weight: bold; }
.heph-host-meta { display: flex; flex-direction: column; align-items: flex-end; gap: 1px; }
.heph-host-state { font-size: 9px; text-transform: uppercase; letter-spacing: 0.04em; }
.heph-host-uptime { font-size: 8px; opacity: 0.7; }
.heph-ready { border-color: var(--color-success); }
.heph-ready .heph-host-name { color: var(--color-success); }
.heph-ready .heph-host-state { color: var(--color-success); }
.heph-off { border-color: var(--color-border); opacity: 0.5; }
.heph-off .heph-host-name, .heph-off .heph-host-state { color: var(--color-text-muted); }
.heph-powering-off { border-color: var(--color-failure); animation: node-pop 0.3s ease-out, pulse-border 1s ease-in-out infinite 0.3s; }
.heph-powering-off .heph-host-name, .heph-powering-off .heph-host-state { color: var(--color-failure); }
.heph-provisioning { border-color: var(--color-warning); animation: node-pop 0.3s ease-out, pulse-border 1.5s ease-in-out infinite 0.3s; }
.heph-provisioning .heph-host-name, .heph-provisioning .heph-host-state { color: var(--color-warning); }
.heph-joining { border-color: var(--color-info); animation: node-pop 0.3s ease-out, pulse-border 1.5s ease-in-out infinite 0.3s; }
.heph-joining .heph-host-name, .heph-joining .heph-host-state { color: var(--color-info); }
.heph-info {
  margin-top: auto;
  text-align: center;
  font-size: 9px;
  color: var(--color-text-muted);
  line-height: 1.5;
}
.project-figure img {
  flex: 1;
  min-height: 0;
  width: min(100%, 1100px);
  max-width: 100%;
  align-self: center;
  object-fit: contain;
  background: #000;
  border: 1px solid var(--color-divider);
}
.project-figure figcaption {
  color: var(--color-text-muted);
  font-size: 12px;
}

/* Spot gym in-article embed */
.spot-embed {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 0;
}
.spot-gym-frame {
  width: 100%;
  aspect-ratio: 16 / 9;
  max-height: 70vh;
  border: 1px solid var(--color-divider);
  border-radius: 4px;
}
/* Bird-nix REPL in-article embed */
.bird-nix-repl-frame {
  width: 100%;
  /* ponytail: panel-kit tiling needs vertical room; vh scales, min-height stops the squish */
  height: 85vh;
  min-height: 720px;
  border: 1px solid var(--color-divider);
  border-radius: 4px;
}
.demo-cta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 12px;
  border: 1px solid var(--color-divider);
  border-radius: 4px;
  background: var(--color-surface);
}
.demo-cta-link {
  font-size: 13px;
  font-weight: 500;
}
.demo-cta-note {
  font-size: 11px;
  margin: 0;
}
.policy-link {
  color: var(--color-success);
  text-decoration: underline;
  text-underline-offset: 2px;
  cursor: pointer;
  white-space: nowrap;
}
.policy-link:hover {
  color: var(--color-primary);
}
.policy-inline-note {
  color: var(--color-text-muted);
  white-space: nowrap;
}
.spot-timeline td {
  vertical-align: top;
}

/* Demo controls overlay */
.demo-controls {
  position: absolute;
  top: 8px;
  right: 8px;
  z-index: 10;
}

.controls-toggle {
  background: rgba(10, 10, 10, 0.85);
  border: 1px solid var(--color-border);
  color: var(--color-text-muted);
  padding: 4px 10px;
  font-size: 11px;
  cursor: pointer;
  border-radius: 3px;
}
.controls-toggle:hover {
  color: var(--color-text);
  border-color: var(--color-primary);
}

.controls-panel {
  background: rgba(10, 10, 10, 0.92);
  border: 1px solid var(--color-border);
  border-radius: 4px;
  padding: 10px 12px;
  margin-top: 4px;
  min-width: 180px;
}
.controls-panel-scroll {
  width: min(420px, calc(100vw - 32px));
  max-height: min(72vh, 640px);
  overflow-y: auto;
}
.species-list {
  border-top: 1px solid var(--color-divider);
  margin-top: 8px;
  padding-top: 8px;
}
.species-controls {
  border: 1px solid var(--color-divider);
  padding: 6px 8px;
  margin-top: 6px;
}
.species-controls summary {
  color: var(--color-primary);
  cursor: pointer;
  font-size: 11px;
  margin-bottom: 6px;
}
.species-row label {
  min-width: 150px;
}

.control-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
  font-size: 11px;
}
.control-row:last-child {
  margin-bottom: 0;
}
.control-row label {
  color: var(--color-text-muted);
  min-width: 70px;
}
.control-row input[type="range"] {
  flex: 1;
  height: 4px;
  accent-color: var(--color-primary);
}
.control-row input[type="checkbox"] {
  accent-color: var(--color-primary);
}
.control-value {
  color: var(--color-text);
  min-width: 36px;
  text-align: right;
  font-family: monospace;
}

.reset-btn {
  background: transparent;
  border: 1px solid var(--color-border);
  color: var(--color-text-muted);
  padding: 4px 8px;
  font-size: 10px;
  cursor: pointer;
  border-radius: 3px;
  width: 100%;
}
.reset-btn:hover {
  color: var(--color-primary);
  border-color: var(--color-primary);
}

/* Throughput graph */
.throughput-graph {
  border-bottom: 1px solid var(--color-divider);
  padding-bottom: 8px;
  margin-bottom: 8px;
}
.throughput-title {
  font-size: 10px;
  color: var(--color-text-muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  margin-bottom: 6px;
}
.throughput-bar-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 4px;
  font-size: 10px;
}
.throughput-bar-row:last-child {
  margin-bottom: 0;
}
.throughput-label {
  color: var(--color-text-muted);
  min-width: 54px;
  text-align: right;
}
.throughput-bar-track {
  flex: 1;
  height: 8px;
  background: var(--color-divider);
  border-radius: 2px;
  overflow: hidden;
}
.throughput-bar-fill {
  height: 100%;
  border-radius: 2px;
  transition: width 0.1s ease-out;
}
.throughput-servers { background: var(--color-success); }
.throughput-aisle { background: var(--color-warning); }
.throughput-core { background: var(--color-info); }
.throughput-backbone { background: var(--color-secondary); }
.throughput-value {
  color: var(--color-text);
  min-width: 28px;
  text-align: right;
  font-family: monospace;
}

/* Cascade fan-out demo */
.cascade-demo {
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 1.55rem .4rem .4rem;
  overflow: auto;
}
.cascade-term {
  background: #050505;
  border: 1px solid var(--color-divider);
  border-radius: 4px;
  overflow: hidden;
  flex-shrink: 0;
}
.term-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  background: #111;
  border-bottom: 1px solid var(--color-divider);
}
.term-dot {
  width: 8px; height: 8px; border-radius: 50%;
  background: var(--color-primary);
  flex-shrink: 0;
}
.term-title {
  color: var(--color-text-muted);
  font-size: 11px;
}
.term-body {
  padding: 8px 10px;
  font-size: 11px;
  line-height: 1.7;
  max-height: 220px;
  overflow-y: auto;
}
.term-line { white-space: pre-wrap; }
.term-cmd { color: var(--color-primary); }
.term-info { color: var(--color-text-muted); }
.term-r0 { color: var(--color-warning); }
.term-r1 { color: var(--color-success); }
.term-r2 { color: var(--color-info); }
.term-done { color: var(--color-primary); font-weight: bold; }
.term-cursor { color: var(--color-primary); animation: blink 1s step-end infinite; }
@keyframes blink { 50% { opacity: 0; } }
.cascade-tree {
  flex: 1;
  min-height: 180px;
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: center;
  gap: 10px;
  padding: 12px;
}
.tree-round {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  justify-content: center;
}
.round-label {
  color: var(--color-text-muted);
  font-size: 10px;
  width: 50px;
  text-align: right;
  flex-shrink: 0;
}
.tree-node {
  padding: 4px 12px;
  border-radius: 3px;
  font-size: 11px;
  font-weight: bold;
  border: 1px solid var(--color-border);
  background: var(--color-surface);
  color: var(--color-text-muted);
  white-space: nowrap;
  animation: node-pop 0.3s ease-out;
}
@keyframes node-pop {
  from { opacity: 0; transform: scale(0.7); }
  to { opacity: 1; transform: scale(1); }
}
.tree-source {
  border-color: var(--color-warning);
  color: var(--color-warning);
  background: rgba(240,221,125,0.08);
}
.tree-active {
  border-color: var(--color-primary);
  color: var(--color-primary);
  background: rgba(217,185,76,0.08);
  animation: node-pop 0.3s ease-out, pulse-border 1.5s ease-in-out infinite 0.3s;
}
@keyframes pulse-border {
  50% { box-shadow: 0 0 8px rgba(217,185,76,0.4); }
}
.tree-done {
  border-color: var(--color-success);
  color: var(--color-success);
  background: rgba(93,205,190,0.05);
}
.tree-edges {
  display: flex;
  gap: 24px;
}
.tree-edges .edge {
  display: block;
  width: 1px;
  height: 20px;
  background: var(--color-border);
}
.tree-nodes {
  display: flex;
  gap: 8px;
}
.tree-nodes-r2 {
  display: flex;
  align-items: center;
  gap: 16px;
}
.tree-group {
  display: flex;
  gap: 8px;
}
.cascade-demo figcaption {
  color: var(--color-text-muted);
  font-size: 11px;
  text-align: center;
  padding: 4px 12px;
}
"#;
