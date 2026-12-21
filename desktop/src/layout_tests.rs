//! Exercise actual GPUI layout in an isolated process with disposable app data.
use super::*;
#[test]
fn desktop_bounds() {
    if std::env::var_os("SHARECRAFT_LAYOUT_CHILD").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "layout_tests::desktop_bounds", "--nocapture"])
            .env("SHARECRAFT_LAYOUT_CHILD", dir.path())
            .env("SHARECRAFT_CONFIG_DIR", dir.path())
            .env("SHARECRAFT_IDENTITY", dir.path().join("sample.identity"))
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
    cx.simulate_resize(size(px(768.), px(600.)));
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
        assert!(action.bottom() <= px(600.));
    }
    let mut s = Settings::default();
    s.listen = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    s.download_dir = Some(dir.clone());
    s.avatar_style = 1;
    s.save(&dir.join("settings.json")).unwrap();
    let rt = Runtime::start(identity(), false).unwrap();
    cx.simulate_resize(size(px(1060.), px(720.)));
    let desktop = view.update(cx, |v, cx| {
        v.show_desktop(rt, None, cx);
        v.desktop.clone().unwrap()
    });
    cx.run_until_parked();
    desktop.update(cx, |d, cx| {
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
    let list = cx.debug_bounds("device-list").unwrap();
    let compose = cx.debug_bounds("composer").unwrap();
    let footer = cx.debug_bounds("profile-footer").unwrap();
    eprintln!("list {list:?} composer {compose:?} footer {footer:?}");
    assert_eq!(list.origin.y, compose.origin.y);
    assert!(list.right() < compose.origin.x && compose.right() <= px(1060.));
    for page in [Page::History, Page::Transfers, Page::Settings] {
        desktop.update(cx, |d, cx| {
            d.page = page;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(footer, cx.debug_bounds("profile-footer").unwrap());
    }
    let save = cx.debug_bounds("btn-save-profile").unwrap();
    eprintln!("Save changes {save:?}");
    assert!(save.size.width < px(200.) && save.origin.x > px(800.) && save.bottom() <= px(720.));
}
