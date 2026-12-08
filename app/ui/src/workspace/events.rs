use dioxus::events::{KeyboardEvent, PointerEvent as DioxusPointerEvent, WheelEvent};
use dioxus::prelude::*;
use panel_kit::input::{
    clear_selection, keyboard_event, pointer_event, release_pointer, tile_drag_pointer_event,
    wheel_event,
};
use panel_kit_core::persist::apply_save_decision;
use panel_kit_core::reducer::{reduce, ChangePhase, HitTarget, ReduceContext, WorkspaceEvent};
use panel_kit_core::{
    Clamp, CommandStep, FocusContext, PanelKind, PointerButton, PointerEventKind, SnapPolicy,
    TileMetrics,
};

use super::state::{log_layout_error, project_workspace, PanelWorkspace};

pub(crate) fn workspace_event_handler<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
) -> EventHandler<WorkspaceEvent<K>> {
    let workspace = workspace.clone();
    EventHandler::new(move |event| {
        reduce_workspace_event(&workspace, event);
    })
}

pub(crate) fn handle_key<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: &KeyboardEvent,
) {
    let focus = if panel_kit::input::is_editing() {
        FocusContext::TextInput
    } else if let Some(key) = workspace.snapshot.read().focused {
        FocusContext::Panel(key)
    } else {
        FocusContext::Workspace
    };

    let Some(workspace_event) = keyboard_event(event, focus) else {
        return;
    };
    if reduce_workspace_event(workspace, workspace_event) {
        event.prevent_default();
    }
}

pub(crate) fn handle_pointer_move<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: &DioxusPointerEvent,
) {
    let workspace_event = {
        let snapshot = workspace.snapshot.read();
        if snapshot.tile_drag.is_some_and(|tile| tile.tracks_pointer()) {
            // A held or lifted tile targets resting slots, not drawn geometry.
            let mut scratch = workspace.scratch.borrow_mut();
            let frame = project_workspace(workspace, &snapshot, &mut scratch);
            tile_drag_pointer_event(&frame, event)
        } else {
            let kind = if snapshot.drag.is_some() {
                PointerEventKind::Drag(PointerButton::Primary)
            } else {
                PointerEventKind::Moved
            };
            pointer_event(HitTarget::Workspace, event, kind)
        }
    };
    reduce_workspace_event(workspace, workspace_event);
}

pub(crate) fn handle_pointer_up<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: &DioxusPointerEvent,
) {
    release_pointer(event);
    let changed = reduce_workspace_event(
        workspace,
        pointer_event(
            HitTarget::Workspace,
            event,
            PointerEventKind::Up(PointerButton::Primary),
        ),
    );
    if changed {
        clear_selection();
    }
}

/// A cancelled pointer flies a tile drag home instead of committing it.
pub(crate) fn handle_pointer_cancel<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: &DioxusPointerEvent,
) {
    release_pointer(event);
    if reduce_workspace_event(
        workspace,
        pointer_event(HitTarget::Workspace, event, PointerEventKind::Cancel),
    ) {
        clear_selection();
    }
}

pub(crate) fn handle_wheel<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: &WheelEvent,
) {
    if reduce_workspace_event(workspace, wheel_event(event)) {
        event.prevent_default();
    }
}

pub(crate) fn reduce_workspace_event<K: PanelKind>(
    workspace: &PanelWorkspace<K>,
    event: WorkspaceEvent<K>,
) -> bool {
    let mut snapshot_signal = workspace.snapshot;
    let mut snapshot = snapshot_signal.write();
    let context = ReduceContext {
        surface: panel_kit::surface::surface_profile(snapshot.viewport.width),
        clamp: &Clamp::WEB,
        command_step: CommandStep::WEB,
        tile: &TileMetrics::WEB,
        snap: SnapPolicy::default(),
    };
    let reduction = reduce(&mut snapshot, event, context);
    let changed = reduction.changed;
    let decision = workspace.save_policy.decide(&reduction);

    if let Err(error) =
        apply_save_decision(decision, &*workspace.store, &snapshot, &workspace.catalog)
    {
        log_layout_error("save layout", workspace.storage_key, &error);
    }
    // Release the borrow first: the viewport observer handles this resize
    // by reducing into the same workspace, and a held write guard panics
    // it (AlreadyBorrowed).
    drop(snapshot);
    // Gesture-only frames (lift, retarget, landing) move no panel's slot.
    if changed && reduction.phase != Some(ChangePhase::Transient) {
        if let Some(window) = web_sys::window() {
            let _ = window.dispatch_event(&web_sys::Event::new("resize").unwrap());
        }
    }

    changed
}
