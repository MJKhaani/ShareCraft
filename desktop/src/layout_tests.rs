//! Exercise actual GPUI layout in an isolated process with disposable app data.
use super::*;

/// GPUI's test platform always reports missing credentials. Supply just the
/// identity-specific read, keeping the real encryption and startup worker.
pub(super) struct TestKeychain(String, Cell<u8>);
impl gpui::Global for TestKeychain {}
impl TestKeychain {
    pub(super) fn read(&self, slot: &str) -> gpui::Task<gpui::Result<Option<(String, Vec<u8>)>>> {
        assert_eq!(slot, self.0);
        self.1.set(self.1.get() + 1);
        gpui::Task::ready(Ok(Some((
            "ShareCraft identity".into(),
            b"layout test identity".to_vec(),
        ))))
    }
}
#[test]
fn desktop_bounds() {
    if std::env::var_os("SHARECRAFT_LAYOUT_CHILD").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "layout_tests::desktop_bounds", "--nocapture"])
            .env("SHARECRAFT_LAYOUT_CHILD", dir.path())
            .env("SHARECRAFT_CONFIG_DIR", dir.path())
            .env_remove("SHARECRAFT_IDENTITY")
            .env("XDG_CONFIG_HOME", dir.path())
            .env("HOME", dir.path())
            .env("APPDATA", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = sharecraft::state::config_root().unwrap();
    assert_eq!(
        dir,
        std::path::PathBuf::from(std::env::var_os("SHARECRAFT_LAYOUT_CHILD").unwrap())
    );
    assert!(dir.read_dir().unwrap().next().is_none());
    let instance::Start::Primary(instance) = instance::start(&dir, &[]).unwrap() else {
        panic!()
    };
    let mut app = gpui::TestAppContext::single();
    let (view, cx) = app.add_window_view(|w, cx| {
        let handle = gpui::WindowHandle::<Launch>::new(w.window_handle().window_id());
        Launch::new(
            vec![],
            instance,
            mpsc::sync_channel(1).1,
            handle,
            Rc::new(Cell::new(false)),
            cx,
        )
    });
    cx.simulate_resize(size(px(768.), px(530.)));
    cx.run_until_parked();
    for step in [
        SetupStep::Profile,
        SetupStep::Receive,
        SetupStep::Privacy,
        SetupStep::Identity,
    ] {
        view.update(cx, |v, cx| {
            v.step = step;
            cx.notify();
        });
        cx.run_until_parked();
        let frame = cx.debug_bounds("setup-frame").unwrap();
        let action = cx
            .debug_bounds(if step == SetupStep::Identity {
                "btn-setup-start"
            } else {
                "btn-setup-next"
            })
            .unwrap();
        eprintln!("{}: {frame:?}, {action:?}", step.label());
        assert!(action.right() <= px(768.) && action.origin.x > px(480.));
        assert!(action.bottom() <= px(530.));
    }
    let mut s = Settings::default();
    s.listen = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    s.download_dir = Some(dir.clone());
    s.avatar_style = 1;
    s.save(&dir.join("settings.json")).unwrap();
    let key = identity();
    let path = identity_store::default_path().unwrap();
    assert!(path.starts_with(&dir));
    let slot = identity_store::save_new_with_slot(&path, &key, b"layout test identity").unwrap();
    // A missing item falls back once. Rendering again must not loop.
    view.update(cx, |v, cx| {
        v.settings = Some(s.clone());
        v.mode = IdentityMode::Existing;
        v.last_step = None;
        cx.notify();
    });
    cx.run_until_parked();
    view.update(cx, |v, _| {
        assert!(v.checked_keychain && !v.busy() && v.desktop.is_none());
        assert!(v.notice.contains("No saved keychain"));
    });
    // Exercise the real native field, not a direct assignment to the password.
    let original = std::fs::read(&path).unwrap();
    let recovery = cx.debug_bounds("btn-new-identity").unwrap();
    cx.simulate_click(recovery.center(), Default::default());
    cx.run_until_parked();
    view.update(cx, |v, _| {
        assert!(v.replacement && v.mode == IdentityMode::Create)
    });
    cx.simulate_input("discardedpassphrase");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("discardedpassphrase");
    cx.simulate_keystrokes("enter");
    view.update(cx, |v, cx| {
        assert!(!v.busy() && v.desktop.is_none());
        v.back_setup();
        assert!(
            v.mode == IdentityMode::Existing
                && !v.replacement
                && v.password.is_empty()
                && v.confirmation.is_empty()
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    cx.simulate_input("incorrectphrase");
    cx.simulate_keystrokes("enter");
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if view.update(cx, |v, cx| {
            v.poll(cx);
            !v.busy()
        }) {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(15));
        cx.run_until_parked();
    }
    cx.run_until_parked();
    view.update(cx, |v, _| {
        assert!(v.desktop.is_none() && v.password.is_empty());
        assert!(v.notice.contains("original ShareCraft"), "{}", v.notice);
        v.settings.as_mut().unwrap().listen = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
    });
    assert_eq!(std::fs::read(&path).unwrap(), original);
    cx.simulate_input("layout");
    cx.simulate_keystrokes("space");
    cx.simulate_input("test");
    cx.simulate_keystrokes("space");
    cx.simulate_input("identity");
    view.update(cx, |v, _| {
        assert!(v.password.as_slice() == b"layout test identity")
    });
    cx.simulate_keystrokes("enter");
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if view.update(cx, |v, cx| {
            v.poll(cx);
            !v.busy()
        }) {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(15));
        cx.run_until_parked();
    }
    view.update(cx, |v, cx| {
        assert!(v.desktop.is_some(), "{}", v.notice);
        v.desktop.as_ref().unwrap().update(cx, |d, _| {
            assert_eq!(
                sharecraft::public_id(&d.rt.key),
                sharecraft::public_id(&key)
            );
            d.rt.pause_receiver();
            assert_eq!(d.rt.sidebar_status(), ("LAN paused", false));
        });
    });
    assert_eq!(std::fs::read(&path).unwrap(), original);
    s.save(&dir.join("settings.json")).unwrap();
    // Use a fresh window. GPUI retains old debug bounds on reused frames.
    let second = tempfile::tempdir().unwrap();
    let instance::Start::Primary(instance) = instance::start(second.path(), &[]).unwrap() else {
        panic!()
    };
    let mut app = gpui::TestAppContext::single();
    let (view, cx) = app.add_window_view(|w, cx| {
        cx.set_global(TestKeychain(slot, Cell::new(0)));
        let handle = gpui::WindowHandle::<Launch>::new(w.window_handle().window_id());
        Launch::new(
            vec![],
            instance,
            mpsc::sync_channel(1).1,
            handle,
            Rc::new(Cell::new(false)),
            cx,
        )
    });
    cx.run_until_parked();
    let deadline = Instant::now() + Duration::from_secs(45);
    let desktop = loop {
        assert!(
            cx.debug_bounds("btn-setup-start").is_none(),
            "passphrase prompt flashed during automatic unlock"
        );
        if let Some(desktop) = view.update(cx, |v, cx| {
            v.poll(cx);
            assert!(v.desktop.is_some() || v.busy(), "{}", v.notice);
            assert_eq!(cx.global::<TestKeychain>().1.get(), 1);
            v.desktop.clone()
        }) {
            break desktop;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(15));
        cx.run_until_parked();
    };
    desktop.update(cx, |d, _| {
        assert_eq!(
            sharecraft::public_id(&d.rt.key),
            sharecraft::public_id(&key)
        )
    });
    cx.simulate_resize(size(px(1060.), px(720.)));
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
        assert_eq!(d.rt.sidebar_status(), ("Hidden on LAN", false));
        d.rt.simulate_discovery_failure();
        assert_eq!(d.rt.sidebar_status(), ("Direct IP only", false));
        d.rt.settings.dark_theme = true;
        d.peers = ["windows", "macos", "android", "linux"]
            .iter()
            .enumerate()
            .map(|(i, kind)| Peer {
                key: format!("peer-{i}"),
                name: format!("Device {i}"),
                address: "127.0.0.1:52638".parse().unwrap(),
                kind: kind.to_string(),
                manual: false,
            })
            .collect();
        cx.notify();
    });
    cx.run_until_parked();
    let rail = cx.debug_bounds("sidebar").unwrap();
    assert_eq!(rail.size.width, px(69.));
    assert!(cx.debug_bounds("profile-status").is_none());
    for page in [
        Page::Devices,
        Page::Transfers,
        Page::History,
        Page::Settings,
    ] {
        let icon = cx.debug_bounds(page.label()).unwrap();
        assert!(icon.right() <= rail.right() && icon.size.width >= px(43.));
    }
    let toggle = cx.debug_bounds("toggle-sidebar").unwrap();
    cx.simulate_click(toggle.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("sidebar").unwrap().size.width, px(208.));
    assert!(
        Settings::load(&dir.join("settings.json"))
            .unwrap()
            .sidebar_expanded
    );
    let list = cx.debug_bounds("device-list").unwrap();
    let compose = cx.debug_bounds("composer").unwrap();
    let footer = cx.debug_bounds("profile-footer").unwrap();
    let status = cx.debug_bounds("profile-status").unwrap();
    assert!(status.right() <= footer.right() && status.bottom() <= footer.bottom());
    eprintln!("list {list:?} composer {compose:?} footer {footer:?}");
    assert_eq!(list.origin.y, compose.origin.y);
    assert!(list.right() < compose.origin.x && compose.right() <= px(1060.));
    let first = dir.join("sample.pdf");
    let second = dir.join("cover.png");
    std::fs::write(&first, b"test").unwrap();
    std::fs::write(&second, b"test").unwrap();
    desktop.update(cx, |d, cx| {
        d.select_peer_key("peer-0".into());
        assert!(d.stage_files(vec![first, second]));
        cx.notify();
    });
    cx.run_until_parked();
    let send = cx.debug_bounds("btn-send-staged").unwrap();
    assert!(
        send.bottom() <= px(720.) && send.right() <= px(1060.),
        "{send:?}"
    );
    for page in [Page::History, Page::Transfers, Page::Settings] {
        let item = cx.debug_bounds(page.label()).unwrap();
        cx.simulate_click(item.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(footer, cx.debug_bounds("profile-footer").unwrap());
        let path = dir.join(format!("{}.txt", page.label()));
        std::fs::write(&path, b"window drop").unwrap();
        desktop.update(cx, |d, cx| {
            assert!(d.page == page);
            let before = d.pending_files.len();
            d.text_mode = true;
            d.stage_window_drop(vec![path]);
            assert!(d.page == Page::Devices && !d.text_mode);
            assert_eq!(d.pending_files.len(), before + 1);
            assert_eq!(d.pending_files.recipient(), Some("peer-0"));
            assert!(d.rt.manager.snapshots().is_empty());
            cx.notify();
        });
        cx.run_until_parked();
    }
    let settings = cx.debug_bounds("Settings").unwrap();
    cx.simulate_click(settings.center(), Default::default());
    cx.run_until_parked();
    let save = cx.debug_bounds("btn-save-profile").unwrap();
    eprintln!("Save changes {save:?}");
    assert!(save.size.width < px(200.) && save.origin.x > px(800.) && save.bottom() <= px(720.));
    cx.simulate_click(toggle.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("sidebar").unwrap().size.width,
        rail.size.width
    );
    assert!(
        !Settings::load(&dir.join("settings.json"))
            .unwrap()
            .sidebar_expanded
    );
}
