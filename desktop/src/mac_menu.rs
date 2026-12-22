//! App-wide commands stay available when focus moves between editors and views.
use super::{foreground, Launch, Page, SettingsSection};
use gpui::{actions, App, KeyBinding, Menu, MenuItem, SystemMenuType, WindowHandle};

actions!(sharecraft, [Preferences, About, Quit, Hide, HideOthers, ShowAll, Minimize]);

pub(super) fn install(handle: WindowHandle<Launch>, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-,", Preferences, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.on_action(move |_: &Preferences, cx| settings(handle, false, cx));
    cx.on_action(move |_: &About, cx| settings(handle, true, cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(move |_: &Minimize, cx| cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, _| window.minimize_window());
    }));
    // Key actions can be dispatched while GPUI already owns the window.
    cx.on_action(move |_: &Quit, cx| cx.defer(move |cx| {
        let _ = handle.update(cx, |launch, window, cx| {
            if let Some(desktop) = &launch.desktop {
                foreground(window, cx);
                desktop.update(cx, |view, cx| view.request_quit(window, cx));
            } else {
                cx.quit();
            }
        });
    }));
    cx.set_menus(vec![
        Menu {
            name: "ShareCraft".into(),
            items: vec![
                MenuItem::action("About ShareCraft", About),
                MenuItem::separator(),
                MenuItem::action("Settings…", Preferences),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide ShareCraft", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit ShareCraft", Quit),
            ],
        },
        Menu {
            name: "Window".into(),
            items: vec![MenuItem::action("Minimize", Minimize)],
        },
    ]);
}

fn settings(handle: WindowHandle<Launch>, about: bool, cx: &mut App) {
    cx.defer(move |cx| {
        let _ = handle.update(cx, |launch, window, cx| {
            foreground(window, cx);
            if let Some(desktop) = &launch.desktop {
                desktop.update(cx, |view, cx| {
                    if view.quit_prompt || view.review_focus.is_focused(window) {
                        return;
                    }
                    view.ime.cancel();
                    view.navigate(Page::Settings);
                    if about {
                        view.settings_section = SettingsSection::About;
                    } else if view.settings_section == SettingsSection::About {
                        view.settings_section = SettingsSection::Profile;
                    }
                    window.focus(&view.root_focus);
                    cx.notify();
                });
            } else {
                launch.notice = "Finish setup or unlock ShareCraft to open Settings.".into();
                cx.notify();
            }
        });
    });
}
