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
        if step == SetupStep::Privacy {
            let toggle=cx.debug_bounds("switch-Share my profile picture").unwrap();
            assert!(toggle.bottom()<px(480.));
            view.update(cx,|v,_|assert!(v.settings.as_ref().unwrap().share_avatar));
            cx.simulate_click(toggle.center(),Default::default());
            cx.run_until_parked();
            view.update(cx,|v,_|assert!(!v.settings.as_ref().unwrap().share_avatar));
        }
        if step == SetupStep::Profile {
            cx.update(|window,cx|view.update(cx,|v,cx|{
                use gpui::EntityInputHandler;
                window.focus(&v.setup_name_focus);
                let original=v.setup_name.text().to_owned();
                v.setup_name.select_all();
                v.replace_and_mark_text_in_range(None,"東京",Some(2..2),window,cx);
                assert_eq!(v.marked_text_range(window,cx),Some(0..2));
                assert_eq!(v.setup_name.text(),original);
                v.replace_text_in_range(None,"東京🦀",window,cx);
                assert_eq!(v.setup_name.text(),"東京🦀");
                v.setup_name.undo();
                assert_eq!(v.setup_name.text(),original);
            }));
            cx.run_until_parked();
        }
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
        mac_menu::install(gpui::WindowHandle::new(w.window_handle().window_id()),cx);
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
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    desktop.update(cx,|d,_|assert!(d.page==Page::Settings));
    cx.dispatch_action(mac_menu::About);
    cx.run_until_parked();
    assert!(cx.debug_bounds("btn-check-update").is_some());
    for (id,url) in [("btn-about-source","https://github.com/MJKhaani/ShareCraft"),("btn-about-site","https://sharecraft.github.io")] {
        let link=cx.debug_bounds(id).unwrap();
        cx.simulate_click(link.center(),Default::default());
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(),Some(url));
    }
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    desktop.update(cx,|d,_|assert!(d.settings_section==SettingsSection::Profile));
    for enabled in [false,true]{
        let toggle=cx.debug_bounds("switch-share-avatar").unwrap();
        cx.simulate_click(toggle.center(),Default::default());
        cx.run_until_parked();
        desktop.update(cx,|d,_|assert_eq!(Settings::load(&d.rt.settings_path).unwrap().share_avatar,enabled));
    }
    for enabled in [false,true]{
        let toggle=cx.debug_bounds("switch-avatar-previews").unwrap();
        cx.simulate_click(toggle.center(),Default::default());
        cx.run_until_parked();
        desktop.update(cx,|d,_|assert_eq!(!Settings::load(&d.rt.settings_path).unwrap().hide_avatar_previews,enabled));
    }
    for (shortcut,page) in [("ctrl-2",Page::Transfers),("ctrl-3",Page::History),("ctrl-4",Page::Settings),("ctrl-f",Page::Devices)] {
        cx.simulate_keystrokes(shortcut);
        cx.run_until_parked();
        desktop.update(cx,|d,_|assert!(d.page==page,"shortcut {shortcut}"));
    }
    desktop.update(cx, |d, cx| {
        assert_eq!(d.rt.sidebar_status(), ("Hidden on LAN", false));
        assert!(d.rt.discovery_check().starts_with("Hidden"));
        d.rt.simulate_discovery_failure();
        assert!(d.rt.discovery_check().starts_with("Failed"));
        // Deliver a scan result twice, then let it expire with auto-refresh off.
        let key = sharecraft::identity();
        let scan=||{
            let mut packet=sharecraft::Discovery::probe(&key);
            packet.request=false;
            packet.port=52638;
            packet.discoverable=true;
            packet.device_info.name="Scan peer".into();
            let mut cache=discovery::PeerCache::default();
            cache.observe(packet,"127.0.0.1:52637".parse().unwrap(),"self",Instant::now());
            let (tx,rx)=mpsc::sync_channel(1);
            tx.send(Ok(cache.into_peers())).unwrap();
            rx
        };
        d.auto_scan=false;
        d.scan=Some(scan());
        d.poll_scan();
        let mut manual=d.peers[0].clone();
        manual.key="manual".into();
        manual.manual=true;
        manual.expires=None;
        d.peers.push(manual);
        d.peers[0].expires=Some(Instant::now()+Duration::from_secs(1));
        d.scan=Some(scan());
        d.poll_scan();
        let deadline=d.peers[0].expires.unwrap();
        d.expire_devices(Instant::now()+Duration::from_secs(2));
        assert_eq!(d.peers.len(),2);
        d.expire_devices(deadline);
        assert_eq!(d.peers.len(),1);
        assert!(d.peers[0].manual);
        assert_eq!(d.rt.sidebar_status(), ("Direct IP only", false));
        d.rt.settings.dark_theme = true;
        d.peers = ["windows", "macos", "android", "linux"]
            .iter()
            .enumerate()
            .map(|(i, kind)| Peer {
                checksum:None,
                key: format!("peer-{i}"),
                name: format!("Device {i}"),
                address: "127.0.0.1:52638".parse().unwrap(),
                kind: kind.to_string(),
                manual: false,
                expires: Some(Instant::now()+Duration::from_secs(120)),
            })
            .collect();
        d.pictures.seed(&mut d.peers[0]);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("peer-photo").unwrap().size,size(px(40.),px(40.)));
    desktop.update(cx,|d,cx|{d.peers[0].checksum=None;cx.notify();});
    cx.run_until_parked();
    assert!(cx.debug_bounds("peer-photo").is_none());
    desktop.update(cx, |d, cx| {
        d.pictures.seed(&mut d.peers[0]);
        cx.notify();
    });
    cx.run_until_parked();
    let first_row = cx.debug_bounds("peer-row-peer-0").unwrap();
    assert_eq!(first_row.size.height, px(58.));
    cx.simulate_mouse_move(first_row.center(), None, Default::default());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(650));
    cx.run_until_parked();
    assert!(cx.debug_bounds("peer-preview").is_none());
    let avatar = cx.debug_bounds("peer-avatar-peer-0").unwrap();
    desktop.update(cx, |d, cx| {
        d.rt.settings.hide_avatar_previews = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(avatar.center(), None, Default::default());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(650));
    cx.run_until_parked();
    assert!(cx.debug_bounds("peer-preview").is_none());
    desktop.update(cx, |d, cx| {
        d.rt.settings.hide_avatar_previews = false;
        cx.notify();
    });
    cx.simulate_mouse_move(first_row.center(), None, Default::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(avatar.center(), None, Default::default());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(650));
    cx.run_until_parked();
    let preview = cx.debug_bounds("peer-preview").expect("hover shows a preview");
    assert!(preview.size.width >= px(144.) && preview.size.height >= px(144.));
    cx.simulate_mouse_move(gpui::point(px(3.), px(3.)), None, Default::default());
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(650));
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
        for i in 4..40 {
            let mut peer = d.peers[1].clone();
            peer.key = format!("peer-{i}");
            peer.name = format!("Very long device name {} {i}", "sample".repeat(12));
            d.peers.push(peer);
        }
        cx.notify();
    });
    for (width,height) in [(1060.,720.),(768.,530.)] {
        cx.simulate_resize(size(px(width),px(height)));
        cx.run_until_parked();
        let viewport = cx.debug_bounds("nearby-scroll").unwrap();
        #[cfg(not(feature="remote-connectivity"))]
        assert!(cx.debug_bounds("peer-row-peer-20").is_none(),"offscreen rows should not be built");
        let search = cx.debug_bounds("device-search").unwrap();
        let composer = cx.debug_bounds("composer").unwrap();
        assert!(viewport.size.height >= px(58.) && viewport.bottom() <= px(height));
        assert!(search.bottom() <= viewport.origin.y);
        for delta in [-4000.,4000.] {
            cx.simulate_mouse_move(viewport.center(),None,Default::default());
            cx.simulate_event(gpui::ScrollWheelEvent {
                position:viewport.center(),
                delta:gpui::ScrollDelta::Pixels(gpui::point(px(0.),px(delta))),
                ..Default::default()
            });
            cx.run_until_parked();
            let id=if delta<0. {"peer-row-peer-39"}else{"peer-row-peer-0"};
            let row=cx.debug_bounds(id).unwrap();
            assert!(row.origin.y>=viewport.origin.y-px(1.) && row.bottom()<=viewport.bottom()+px(1.),"{row:?} {viewport:?}");
            assert_eq!(cx.debug_bounds("device-search").unwrap(),search);
            assert_eq!(cx.debug_bounds("composer").unwrap(),composer);
        }
    }
    desktop.update(cx, |d, cx| {
        d.peers.truncate(4);
        d.peers[0].checksum = None;
        cx.notify();
    });
    cx.simulate_resize(size(px(1060.),px(720.)));
    cx.run_until_parked();
    let rail = cx.debug_bounds("sidebar").unwrap();
    assert_eq!(rail.size.width, px(69.));
    let avatar=cx.debug_bounds("listener-avatar").unwrap();
    assert_eq!(avatar.size, size(px(44.),px(44.)));
    assert!(avatar.right()<=rail.right() && avatar.bottom()<=rail.bottom());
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
    cx.simulate_resize(size(px(768.),px(530.)));
    cx.run_until_parked();
    let avatar=cx.debug_bounds("listener-avatar").unwrap();
    assert!(avatar.bottom()<=px(530.) && avatar.origin.y>=px(0.));
    cx.simulate_click(avatar.center(),Default::default());
    cx.run_until_parked();
    desktop.update(cx,|d,cx|{
        assert!(d.page==Page::Settings && d.settings_section==SettingsSection::Network);
        d.settings_section=SettingsSection::Profile;
        d.navigate(Page::Devices);
        cx.notify();
    });
    cx.simulate_resize(size(px(1060.), px(720.)));
    cx.run_until_parked();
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
            assert_eq!(d.pending_files.drop_count(),1);
            d.undo_drop();
            assert_eq!(d.pending_files.len(),before);
            assert_eq!(d.pending_files.recipient(), Some("peer-0"));
            assert!(d.rt.manager.snapshots().is_empty());
            cx.notify();
        });
        cx.run_until_parked();
    }
    let settings = cx.debug_bounds("Settings").unwrap();
    cx.simulate_click(settings.center(), Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("btn-save-profile").is_none());
    let name = cx.debug_bounds("field-1").unwrap();
    cx.simulate_click(name.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-a");
    cx.update(|window, cx| {
        desktop.update(cx, |d, cx| {
            gpui::EntityInputHandler::replace_text_in_range(d, None, "دستگاه", window, cx);
            assert_eq!(d.rt.settings.device_name, "دستگاه");
            gpui::EntityInputHandler::replace_text_in_range(d, None, "\n", window, cx);
            assert_eq!(d.rt.settings.device_name, "دستگاه");
        });
    });
    cx.run_until_parked();
    let dark = cx.debug_bounds("theme-dark").unwrap();
    let midnight = cx.debug_bounds("theme-midnight").unwrap();
    assert!(dark.right() <= midnight.origin.x && midnight.right() <= px(1060.));
    cx.simulate_click(dark.center(), Default::default());
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
        let old = d.rt.settings.device_name.clone();
        d.name_draft = Editor::new(" ".into());
        d.apply_device_name();
        assert_eq!(old, d.rt.settings.device_name);
        d.name_draft = Editor::new("New desktop".into());
        d.apply_device_name();
        assert_eq!(d.rt.settings.device_name,"New desktop");
        d.rt.flush_profile().unwrap();
        assert_eq!(
            Settings::load(&d.rt.settings_path).unwrap().device_name,
            "New desktop"
        );
        let mut next = d.rt.settings.clone();
        assert_eq!(Theme::current(&next), Theme::Dark);
        let folder = dir.join("new-receive-root");
        std::fs::create_dir(&folder).unwrap();
        next.download_dir = Some(folder.clone());
        next.retain_history = true;
        d.rt.save_settings(next.clone()).unwrap();
        assert!(d.rt.history.is_some());
        assert_eq!(d.rt.root, folder);
        assert_eq!(
            Theme::current(&Settings::load(&d.rt.settings_path).unwrap()),
            Theme::Dark
        );
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        next.listen = occupied.local_addr().unwrap();
        assert!(d.rt.save_settings(next.clone()).is_err());
        assert_ne!(
            Settings::load(&d.rt.settings_path).unwrap().listen,
            next.listen
        );
        drop(occupied);
        next.retain_history = false;
        d.rt.save_settings(next.clone()).unwrap();
        assert!(d.rt.history.is_none());
        assert_eq!(d.rt.listen, next.listen);
        assert!(std::net::TcpListener::bind(next.listen).is_err());
        cx.notify();
    });
    desktop.update(cx, |d, cx| {
        d.settings_section = SettingsSection::Diagnostics;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("btn-run-checks").is_some());
    assert!(cx.debug_bounds("btn-log-test").is_some());
    assert!(cx.debug_bounds("btn-probe-picker").is_some());
    assert!(cx.debug_bounds("btn-freeze-events").is_none());
    assert!(cx.debug_bounds("btn-expand-events").is_none());
    cx.simulate_resize(size(px(1060.),px(1500.)));
    cx.run_until_parked();
    for (level,id) in diagnostics::Level::ALL.into_iter().zip(["log-Off","log-Error","log-Warn","log-Info","log-Debug","log-Trace"]) {
        let control=cx.debug_bounds(id).unwrap();
        assert!(control.right()<=px(1060.));
        cx.simulate_click(control.center(),Default::default());
        cx.run_until_parked();
        desktop.update(cx,|d,_| assert_eq!(Settings::load(&d.rt.settings_path).unwrap().log_level,level));
    }
    cx.simulate_resize(size(px(1060.),px(720.)));
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
        d.send_queue.set_paused(true);
        for _ in 0..2 {
            let target = send_queue::Recipient {
                address: "127.0.0.1:52638".parse().unwrap(),
                key: "A".repeat(44),
                label: "Test peer".into(),
            };
            d.send_queue.enqueue(target, send_queue::Payload::Text("fixture".into())).unwrap();
        }
        d.navigate(Page::Transfers);
        d.transfer_filter = TransferFilter::Queued;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-q");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    desktop.update(cx,|d,_|{
        assert!(!d.quit_prompt);
        assert_eq!(d.send_queue.len(),2);
    });
    let hold = cx.debug_bounds("btn-queue-hold-1").unwrap();
    assert!(cx.debug_bounds("btn-queue-first-2").is_some());
    cx.simulate_click(hold.center(), Default::default());
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
        assert_eq!(d.send_queue.held_count(), 1);
        assert!(d.rt.manager.snapshots().is_empty());
        d.send_queue.cancel_all();
        d.send_queue.set_paused(false);
        d.navigate(Page::Settings);
        cx.notify();
    });
    desktop.update(cx, |d, cx| {
        d.settings_section = SettingsSection::System;
        d.integration.poll();
        d.integration.rows = vec![integration::Row {
            kind: integration::Kind::NotificationActivation,
            state: integration::State::Repair,
        }];
        cx.notify();
    });
    cx.run_until_parked();
    for (first, second) in [
        ("btn-integration-refresh", "btn-integration-copy"),
        (
            "btn-integration-enable-notification-activation",
            "btn-integration-disable-notification-activation",
        ),
    ] {
        let a = cx.debug_bounds(first).unwrap();
        let b = cx.debug_bounds(second).unwrap();
        assert_eq!(a.origin.y, b.origin.y);
        assert!(a.right() <= b.origin.x && b.right() <= px(1060.));
    }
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
