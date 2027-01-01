use std::{collections::HashMap, sync::Arc};

use crate::DiagnosticGpuSync;
use servo::{
    Key, NamedKey,
    accesskit::{Action, Node, NodeId, Rect, Role, Tree, TreeId, TreeUpdate, Uuid},
};

use super::{
    delegate::Delegate,
    keys::logical_key,
    types::{A11yFocusPolicy, ServoKeyEvent, ServoModifiers, parse_gpu_sync},
};

fn accessibility_delegate() -> Delegate {
    Delegate::new(String::new(), Default::default(), Arc::new(|| {}))
}

fn accessibility_update(tree: TreeId, grafted: Option<TreeId>) -> TreeUpdate {
    let mut node = Node::new(Role::GenericContainer);
    if let Some(grafted) = grafted {
        node.set_tree_id(grafted);
    }
    TreeUpdate {
        nodes: vec![(NodeId(0), node)],
        tree: Some(Tree::new(NodeId(0))),
        tree_id: tree,
        focus: NodeId(0),
    }
}

#[test]
fn servo_updates_survive_the_serde_boundary_unchanged() {
    let mut root = Node::new(Role::RootWebArea);
    root.set_children(vec![NodeId(2)]);
    root.set_tree_id(TreeId(Uuid::from_u64_pair(0, 110)));
    let mut child = Node::new(Role::Button);
    child.set_label("supplier node");
    child.add_action(Action::Click);
    child.set_bounds(Rect::new(1.0, 2.0, 30.0, 40.0));
    let update = TreeUpdate {
        nodes: vec![(NodeId(1), root), (NodeId(2), child)],
        tree: Some(Tree::new(NodeId(1))),
        tree_id: TreeId(Uuid::from_u64_pair(0, 109)),
        focus: NodeId(2),
    };
    let value = serde_json::to_value(&update).unwrap();
    assert_eq!(serde_json::from_value::<TreeUpdate>(value).unwrap(), update);
}

#[test]
fn accessibility_callbacks_preserve_order_and_nested_supplier_ids() {
    let delegate = accessibility_delegate();
    let wrapper = TreeId(Uuid::from_u64_pair(0, 101));
    let document = TreeId(Uuid::from_u64_pair(0, 102));
    let iframe = TreeId(Uuid::from_u64_pair(0, 103));
    delegate.accessibility_active.set(true);
    delegate
        .push_accessibility_update(Some(wrapper), accessibility_update(wrapper, Some(document)));
    delegate.push_accessibility_update(Some(wrapper), accessibility_update(document, Some(iframe)));
    delegate.push_accessibility_update(Some(wrapper), accessibility_update(iframe, None));
    let mut updates = delegate.accessibility_updates.borrow_mut();
    for (tree, grafted) in [
        (wrapper, Some(document)),
        (document, Some(iframe)),
        (iframe, None),
    ] {
        let (update, _) = updates.pop_front().unwrap();
        assert_eq!(update.tree_id, tree);
        assert_eq!(update.nodes[0].0, NodeId(0));
        assert_eq!(update.nodes[0].1.tree_id(), grafted);
    }
    assert!(updates.is_empty());
}

#[test]
fn accessibility_click_belongs_to_the_visible_document_not_the_shared_process() {
    let delegate = accessibility_delegate();
    let wrapper = TreeId(Uuid::from_u128(10));
    let document = TreeId(Uuid::from_u128(20));
    let other = TreeId(Uuid::from_u128(30));
    let node = NodeId(u64::MAX - 1);
    let click = |tree| delegate.accessibility_click(tree, node);
    let mount = |tree| {
        delegate
            .push_accessibility_update(Some(wrapper), accessibility_update(wrapper, Some(tree)));
    };
    mount(document);
    assert!(click(document).is_err());
    delegate.accessibility_active.set(true);
    mount(document);
    let mut focus_only = accessibility_update(wrapper, None);
    focus_only.nodes.clear();
    delegate.push_accessibility_update(Some(wrapper), focus_only);
    delegate.push_accessibility_update(Some(wrapper), accessibility_update(document, None));
    let request = click(document).unwrap();
    assert_eq!(request.target_tree, document);
    assert_eq!(request.target_node, node);
    assert_eq!(request.action, Action::Click);
    assert!(request.data.is_none());
    assert!(click(wrapper).is_err());
    assert!(click(other).is_err());
    delegate.visible.set(false);
    assert!(click(document).is_err());
    delegate.visible.set(true);
    mount(other);
    assert!(click(document).is_err());
    assert!(click(other).is_ok());
    delegate.deactivate_accessibility();
    delegate.accessibility_active.set(true);
    assert!(click(other).is_err());
}

#[test]
fn accessibility_deactivation_retires_queued_and_late_callbacks() {
    let delegate = accessibility_delegate();
    let old = TreeId(Uuid::from_u64_pair(0, 104));
    let replacement = TreeId(Uuid::from_u64_pair(0, 105));
    delegate.accessibility_active.set(true);
    delegate.push_accessibility_update(Some(old), accessibility_update(old, None));
    delegate.deactivate_accessibility();
    delegate.push_accessibility_update(Some(old), accessibility_update(old, None));
    assert!(delegate.accessibility_updates.borrow().is_empty());
    delegate.accessibility_active.set(true);
    delegate.push_accessibility_update(Some(replacement), accessibility_update(replacement, None));
    let mut updates = delegate.accessibility_updates.borrow_mut();
    assert_eq!(updates.pop_front().unwrap().0.tree_id, replacement);
    assert!(updates.is_empty());
}

#[test]
fn accessibility_focus_policy_projects_only_focus_after_raw_fifo_admission() {
    for policy in [A11yFocusPolicy::Upstream, A11yFocusPolicy::DocumentRoot] {
        let delegate = accessibility_delegate();
        delegate.accessibility_active.set(true);
        let raw = [(106, 76), (107, 92)].map(|(id, root_id)| {
            let mut root = Node::new(Role::RootWebArea);
            root.set_children(vec![NodeId(root_id + 1)]);
            let mut child = Node::new(Role::Button);
            child.set_label("supplier node");
            child.add_action(Action::Click);
            TreeUpdate {
                nodes: vec![(NodeId(root_id), root), (NodeId(root_id + 1), child)],
                tree: Some(Tree::new(NodeId(root_id))),
                tree_id: TreeId(Uuid::from_u64_pair(0, id)),
                focus: NodeId(1),
            }
        });
        for update in &raw {
            delegate.push_accessibility_update(None, update.clone());
        }
        assert_eq!(delegate.accessibility_updates.borrow()[0].0, raw[0]);
        assert_eq!(delegate.accessibility_updates.borrow()[1].0, raw[1]);
        for original in raw {
            let mut projected = delegate
                .poll_projected_accessibility_update(policy)
                .unwrap();
            assert_eq!(
                projected.focus,
                match policy {
                    A11yFocusPolicy::Upstream => original.focus,
                    A11yFocusPolicy::DocumentRoot => original.tree.as_ref().unwrap().root,
                }
            );
            projected.focus = original.focus;
            assert_eq!(projected, original);
        }
        assert!(
            delegate
                .poll_projected_accessibility_update(policy)
                .is_none()
        );
    }
}

#[test]
fn document_focus_follows_attachment_and_survives_viewport_refresh() {
    let wrapper = TreeId(Uuid::from_u128(14));
    let viewport = NodeId(7);
    let attachment = NodeId(12);
    for policy in [A11yFocusPolicy::DocumentRoot, A11yFocusPolicy::Upstream] {
        let delegate = accessibility_delegate();
        delegate.accessibility_active.set(true);
        for document in [TreeId(Uuid::from_u128(15)), TreeId(Uuid::from_u128(16))] {
            let mut root = Node::new(Role::ScrollView);
            root.set_children(vec![attachment]);
            let mut graft = Node::new(Role::GenericContainer);
            graft.set_tree_id(document);
            let bounds = TreeUpdate {
                tree_id: wrapper,
                tree: Some(Tree::new(viewport)),
                nodes: vec![(viewport, root), (attachment, graft)],
                focus: viewport,
            };
            let attach = TreeUpdate {
                nodes: vec![],
                focus: attachment,
                ..bounds.clone()
            };
            let page = accessibility_update(document, None);
            for update in [bounds.clone(), page.clone(), attach.clone(), bounds.clone()] {
                delegate.push_accessibility_update(Some(wrapper), update);
            }
            let next = || {
                delegate
                    .poll_projected_accessibility_update(policy)
                    .unwrap()
            };
            assert_eq!(next(), bounds);
            assert_eq!(next(), page);
            assert_eq!(next(), attach);
            let mut refreshed = bounds;
            if policy == A11yFocusPolicy::DocumentRoot {
                refreshed.focus = attachment;
            }
            assert_eq!(next(), refreshed);
        }
    }
}

#[test]
fn accessibility_focus_projection_does_not_invent_missing_metadata() {
    let delegate = accessibility_delegate();
    delegate.accessibility_active.set(true);
    let mut raw = accessibility_update(TreeId(Uuid::from_u64_pair(0, 108)), None);
    raw.tree = None;
    raw.focus = NodeId(999);
    delegate.push_accessibility_update(None, raw.clone());
    assert_eq!(
        delegate
            .poll_projected_accessibility_update(A11yFocusPolicy::DocumentRoot)
            .unwrap(),
        raw
    );
}

#[test]
fn accessibility_focus_setting_is_explicit_and_rejects_unknown_values() {
    assert_eq!(
        A11yFocusPolicy::parse(None).unwrap(),
        A11yFocusPolicy::DocumentRoot
    );
    assert_eq!(
        A11yFocusPolicy::parse(Some("document-root")).unwrap(),
        A11yFocusPolicy::DocumentRoot
    );
    assert_eq!(
        A11yFocusPolicy::parse(Some("upstream")).unwrap(),
        A11yFocusPolicy::Upstream
    );
    for invalid in ["", "root", "Document-Root", "document-root ", "1"] {
        assert!(A11yFocusPolicy::parse(Some(invalid)).is_err());
    }
}

#[test]
fn gpu_diagnostics_select_the_requested_wait_and_refuse_unknown_modes() {
    let timeout = std::time::Duration::from_millis(137);
    assert_eq!(
        parse_gpu_sync("existing", timeout).unwrap(),
        DiagnosticGpuSync::Existing
    );
    assert_eq!(
        parse_gpu_sync("producer", timeout).unwrap(),
        DiagnosticGpuSync::ProducerCompletion
    );
    assert_eq!(
        parse_gpu_sync("normalization", timeout).unwrap(),
        DiagnosticGpuSync::NormalizationCompletion { timeout }
    );
    assert_eq!(
        parse_gpu_sync("both", timeout).unwrap(),
        DiagnosticGpuSync::Both { timeout }
    );
    assert!(parse_gpu_sync("unknown", timeout).is_err());
}

fn event(key_code: u32, pressed: bool, text: Option<&str>) -> ServoKeyEvent {
    ServoKeyEvent {
        key_code,
        modifiers: ServoModifiers::default(),
        pressed,
        text: text.map(str::to_owned),
    }
}

#[test]
fn empty_and_control_text_preserve_named_keys_and_matching_release() {
    for (code, named) in [
        (8, NamedKey::Backspace),
        (9, NamedKey::Tab),
        (13, NamedKey::Enter),
        (37, NamedKey::ArrowLeft),
        (39, NamedKey::ArrowRight),
    ] {
        let mut pressed = HashMap::new();
        assert_eq!(
            logical_key(&event(code, true, Some("")), &mut pressed),
            Key::Named(named)
        );
        assert_eq!(
            logical_key(&event(code, false, None), &mut pressed),
            Key::Named(named)
        );
        assert!(pressed.is_empty());
    }
    let mut pressed = HashMap::new();
    assert_eq!(
        logical_key(&event(13, true, Some("\r")), &mut pressed),
        Key::Named(NamedKey::Enter)
    );
}

#[test]
fn unicode_text_is_preserved_on_release_without_text() {
    let mut pressed = HashMap::new();
    let expected = Key::Character("é中".into());
    assert_eq!(
        logical_key(&event(0, true, Some("é中")), &mut pressed),
        expected
    );
    assert_eq!(logical_key(&event(0, false, None), &mut pressed), expected);
    assert!(pressed.is_empty());
}

#[test]
fn wheel_keeps_units_and_position_and_servo_rotates_only_vertical_shift_scroll() {
    use super::{ServoMouseEvent, ServoMouseKind, ServoSurface};
    use servo::{DevicePoint, InputEvent, WebViewPoint, WheelMode};

    for (kind, shift, expected, lines) in [
        (
            ServoMouseKind::ScrollPixels { dx: 0., dy: -8.5 },
            false,
            (0., -8.5),
            false,
        ),
        (
            ServoMouseKind::ScrollPixels { dx: 0., dy: -8.5 },
            true,
            (-8.5, 0.),
            false,
        ),
        (
            ServoMouseKind::ScrollLines { dx: 0., dy: 2. },
            true,
            (2., 0.),
            true,
        ),
        (
            ServoMouseKind::ScrollLines { dx: 2., dy: 0. },
            true,
            (2., 0.),
            true,
        ),
        (
            ServoMouseKind::ScrollPixels { dx: 4., dy: 6. },
            true,
            (4., 6.),
            false,
        ),
    ] {
        let input = ServoSurface::mouse_input(
            ServoMouseEvent {
                x: 7.5,
                y: 11.,
                kind,
            },
            ServoModifiers {
                shift,
                ..Default::default()
            },
        );
        let InputEvent::Wheel(wheel) = input else {
            panic!("expected wheel")
        };
        assert_eq!((wheel.delta.x, wheel.delta.y), expected);
        assert_eq!(
            wheel.point,
            WebViewPoint::Device(DevicePoint::new(7.5, 11.))
        );
        assert_eq!(matches!(wheel.delta.mode, WheelMode::DeltaLine), lines);
    }
}

#[test]
fn committed_text_is_one_ime_event_not_synthetic_keys() {
    let text = "東京👨‍👧e\u{301}";
    let input = super::surface::ime_commit(text.into());
    assert!(matches!(input, servo::InputEvent::Ime(servo::ImeEvent::Commit(s)) if s == text));
}

#[test]
fn hidden_views_do_not_wake_for_paints_but_continue_delivering_navigation() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let wakes = Arc::new(AtomicUsize::new(0));
    let observed = wakes.clone();
    let delegate = Delegate::new(
        String::new(),
        Default::default(),
        Arc::new(move || {
            observed.fetch_add(1, Ordering::Relaxed);
        }),
    );
    delegate.visible.set(false);
    delegate.frame_ready();
    assert_eq!(wakes.load(Ordering::Relaxed), 0);
    delegate.push(super::ServoEvent::NavigationStopped {
        url: "about:blank".into(),
    });
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    delegate.visible.set(true);
    delegate.frame_ready();
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
}

#[test]
fn display_density_preserves_fractional_scales_and_rejects_invalid_input() {
    use super::surface::checked_scale;
    for factor in [0.75, 1., 1.5, 2.] {
        assert_eq!(checked_scale(factor), Ok(factor));
    }
    for invalid in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(checked_scale(invalid).is_err());
    }
}
