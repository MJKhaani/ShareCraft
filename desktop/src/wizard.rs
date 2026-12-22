//! First run and unlock share a responsive frame and the same settings draft.
use super::*;

impl Launch {
    fn profile(&self, s: &Settings, c: Colors, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut themes = widgets::segments(c);
        for (theme, label, icon, _, id) in Theme::OPTIONS {
            themes = themes.child(widgets::segment(
                id,
                icon,
                label,
                c,
                Theme::current(s) == theme,
                cx.listener(move |this, _, _, cx| {
                    if !this.busy()
                        && !this.picking
                        && let Some(s) = this.settings.as_mut()
                    {
                        theme.apply(s);
                        cx.notify();
                    }
                }),
            ));
        }
        let avatar = div()
            .id("setup-avatar")
            .relative()
            .cursor_pointer()
            .flex_none()
            .child(photo::avatar(
                &self.setup_photo,
                s,
                108.,
                widgets::initials(self.setup_name.text(), s.avatar_style, 108., c),
            ))
            .child(
                div()
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .rounded_full()
                    .bg(rgb(c.raised))
                    .p_1()
                    .child(Icon::Edit.draw(c.focus, 18.)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.avatar_menu = !this.avatar_menu;
                cx.notify();
            }));
        let avatar = div()
            .w(px(144.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(avatar);
        let mut body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(subtitle("Choose how you appear to nearby devices.", c))
            .child(
                div().flex().gap_5().items_center().child(avatar).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child("Device name")
                        .child(self.setup_field(false, c, window, cx))
                        .child("Appearance")
                        .child(themes),
                ),
            )
            .when(self.avatar_menu, |body| {
                body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "setup-account",
                            "Account photo",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.avatar_menu = false;
                                this.pick_photo(true, cx);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "avatar-photo",
                            "Choose photo",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.avatar_menu = false;
                                this.pick_photo(false, cx);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "avatar-cycle",
                            "Use initials",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                if !this.picking
                                    && let Some(s) = this.settings.as_mut()
                                {
                                    s.hide_account_photo = true;
                                    s.avatar_style = s.avatar_style % 6 + 1;
                                    let _ = s.set_avatar_pixels(None);
                                    this.setup_photo = None;
                                    this.avatar_menu = false;
                                    this.notice.clear();
                                    cx.notify();
                                }
                            }),
                        )),
                )
            })
            .child(
                div()
                    .id("setup-advanced")
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(c.border))
                    .cursor_pointer()
                    .child(heading(Icon::Sliders, "Advanced network settings", c))
                    .child(div().flex_1())
                    .child(if self.advanced { Icon::Up } else { Icon::Down }.draw(c.text, 18.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.advanced = !this.advanced;
                        cx.notify();
                    })),
            );
        if self.advanced {
            body = body
                .child("Listening address")
                .child(self.setup_field(true, c, window, cx))
                .child(subtitle(
                    "Use 0.0.0.0 with a port to allow local discovery.",
                    c,
                ));
        }
        body
    }
    fn receive(&self, s: &Settings, c: Colors, cx: &mut Context<Self>) -> Div {
        let path = s
            .download_dir
            .as_ref()
            .map(|p| display_path(p))
            .unwrap_or_else(|| "Choose a private folder".into());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .justify_center()
                    .child(Art::Download.draw(166.)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .border_1()
                    .border_color(rgb(c.border))
                    .rounded_md()
                    .child(crate::file_icons::folder(24.))
                    .child(div().flex_1().min_w_0().child(path))
                    .child(button(
                        "setup-dir",
                        if self.picking {
                            "Choosing…"
                        } else {
                            "Choose folder"
                        },
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.choose(cx);
                            cx.notify();
                        }),
                    )),
            )
            .child(subtitle("Files are saved here after you accept them.", c))
    }
    fn preferences(&self, s: &Settings, c: Colors, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap_2();
        type Flag = fn(&mut Settings) -> &mut bool;
        let flags: [(Icon, &str, bool, Flag); 5] = [
            (
                Icon::Network,
                "Visible on local network",
                s.discoverable,
                |s| &mut s.discoverable,
            ),
            (
                Icon::Person,
                "Share my profile picture",
                s.share_avatar,
                |s| &mut s.share_avatar,
            ),
            (
                Icon::Refresh,
                "Refresh devices automatically",
                s.auto_refresh_devices,
                |s| &mut s.auto_refresh_devices,
            ),
            (
                Icon::History,
                "Keep transfer history",
                s.retain_history,
                |s| &mut s.retain_history,
            ),
            (
                Icon::Bell,
                "Desktop notifications",
                s.native_notifications,
                |s| &mut s.native_notifications,
            ),
        ];
        for (icon, label, on, flag) in flags {
            rows = rows.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(rgb(c.border))
                    .child(icon.draw(c.text, 22.))
                    .child(div().flex_1().child(switch(
                        label,
                        label,
                        c,
                        on,
                        cx.listener(move |this, _, _, cx| {
                            if !this.busy()
                                && let Some(s) = this.settings.as_mut()
                            {
                                *flag(s) = !on;
                                cx.notify();
                            }
                        }),
                    ))),
            );
        }
        if s.share_avatar {
            rows = rows.child(subtitle("Nearby ShareCraft devices can cache your photo when you’re visible on the LAN.",c));
        }
        if s.discoverable && (!s.listen.is_ipv4() || !s.listen.ip().is_unspecified()) {
            rows=rows.child(div().text_color(rgb(c.error)).child("Turn off visibility or change the listening address to 0.0.0.0 in Advanced network settings."));
        }
        #[cfg(windows)]
        let rows = rows.child(subtitle(
            "Portable Windows uses a ShareCraft Start menu shortcut for alerts.",
            c,
        ));
        rows
    }
    fn identity_form(&self, c: Colors, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut id = div().flex().flex_col().gap_2();
        if matches!(self.mode, IdentityMode::Existing | IdentityMode::Create) {
            id = id
                .child(div().flex().items_center().child("Passphrase")
                    .when(self.mode==IdentityMode::Existing, |row|row.child(div().flex_1()).child(button(
                        "paste-passphrase","Paste passphrase",c,false,cx.listener(|this,_,window,cx|{
                            if this.busy(){return;}
                            let pasted=cx.read_from_clipboard().and_then(|item|item.text()).map(Zeroizing::new);
                            let end=unlock::end(&this.password);
                            if pasted.as_ref().is_some_and(|raw|!raw.is_empty() && unlock::replace(&mut this.password, Some(0..end),raw)){
                                this.notice.clear();
                            }else{
                                this.notice="Paste a single line of up to 1024 bytes. The field was left unchanged.".into();
                            }
                            window.focus(&this.password_focus);
                            cx.notify();
                        })
                    ))))
                .child(self.secret_field(false, c, window, cx));
            if self.mode == IdentityMode::Create {
                id = id
                    .child("Confirm passphrase")
                    .child(self.secret_field(true, c, window, cx))
                    .child(subtitle(
                        if self.restore_source.is_some() {
                            "Enter and confirm the original backup passphrase. Only the device identity is restored."
                        } else if self.replacement {
                            "A new key changes how other devices recognize you. Your current encrypted identity will be backed up beside identity.scid. Settings and history stay on this device."
                        } else {
                            "This protects your local identity key. Use at least 12 UTF-8 bytes and keep a backup."
                        },
                        c,
                    ));
            }
            id = id.child(widgets::checkbox(
                "remember-pass",
                "Save in system keychain and unlock automatically",
                c,
                self.remember,
                cx.listener(|this, _, _, cx| {
                    if !this.busy() {
                        this.remember = !this.remember;
                        cx.notify();
                    }
                }),
            ));
        }
        match self.mode {
            IdentityMode::Existing => {
                id = id.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "unlock-keychain",
                            "Unlock using system keychain",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.unlock_keychain(cx);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "forget-keychain",
                            "Remove saved credential",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                if !this.busy() {
                                    this.forget_confirm = true;
                                    cx.notify();
                                }
                            }),
                        )),
                );
                if !self.forget_confirm
                    && self.original_slot.is_some()
                    && std::env::var_os("SHARECRAFT_IDENTITY").is_none()
                {
                    id = id.child(div().flex().child(button(
                        "new-identity",
                        "Forgot passphrase? Create a new identity",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.select_replacement(true);
                            cx.notify();
                        }),
                    )));
                }
                if self.forget_confirm {
                    id = id
                        .child(subtitle(
                            "Remove the saved credential? You’ll need your passphrase next time.",
                            c,
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(button(
                                    "cancel-setup-forget",
                                    "Cancel",
                                    c,
                                    false,
                                    cx.listener(|this, _, _, cx| {
                                        this.forget_confirm = false;
                                        cx.notify();
                                    }),
                                ))
                                .child(button(
                                    "confirm-setup-forget",
                                    "Remove credential",
                                    c,
                                    true,
                                    cx.listener(|this, _, _, cx| {
                                        this.forget_keychain(cx);
                                        cx.notify();
                                    }),
                                )),
                        );
                }
            }
            IdentityMode::Create
                if !self.replacement && std::env::var_os("SHARECRAFT_IDENTITY").is_none() =>
            {
                let restoring=self.restore_source.is_some();
                id = id.child(div().flex().flex_wrap().gap_2()
                    .child(button("restore-identity",if restoring{"Cancel restore"}else{"Restore from backup"},c,false,cx.listener(|this,_,_,cx|this.choose_backup(cx))))
                    .when(!restoring,|row|row.child(button(
                    "temporary",
                    "Use a temporary identity",
                    c,
                    false,
                    cx.listener(|this, _, window, cx| {
                        if !this.busy() {
                            this.clear_secrets();
                            this.mode = IdentityMode::Temporary;
                            this.remember = false;
                            window.blur();
                            cx.notify();
                        }
                    }),
                ))));
            }
            IdentityMode::Temporary => {
                id=id.child(subtitle("A temporary identity changes each launch. Other devices won’t recognize you next time.",c))
          .child(button("persistent","Create a persistent identity",c,false,cx.listener(|this,_,window,cx|{
             if !this.busy(){this.mode=IdentityMode::Create;window.focus(&this.password_focus);cx.notify();}
          })));
            }
            IdentityMode::Unavailable => {
                id = id.child(subtitle(
                    "Identity path unavailable. Resolve it before continuing.",
                    c,
                ))
            }
            IdentityMode::Create => {}
        }
        id
    }
    fn actions(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let mut actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .pt_4()
            .border_t_1()
            .border_color(rgb(c.border));
        if self.busy() || self.picking {
            return actions.child(subtitle(
                if self.picking {
                    "Loading…"
                } else {
                    "Working…"
                },
                c,
            ));
        }
        if self.step.previous().is_some() {
            actions = actions.child(button(
                "setup-back",
                if self.replacement { "Cancel" } else { "Back" },
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.back_setup();
                    cx.notify();
                }),
            ));
        }
        if self.step == SetupStep::Identity {
            actions = actions
                .when(self.mode == IdentityMode::Existing, |row| {
                    row.child(button(
                        "setup-review",
                        "Review setup",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.clear_secrets();
                            this.forget_confirm = false;
                            this.step = SetupStep::Profile;
                            this.notice.clear();
                            cx.notify();
                        }),
                    ))
                })
                .child(div().flex_1());
            if self.mode != IdentityMode::Unavailable {
                actions = actions.child(button(
                    "setup-start",
                    if self.replacement {
                        "Back up and create new identity"
                    } else if self.mode == IdentityMode::Existing {
                        "Unlock ShareCraft"
                    } else {
                        "Start ShareCraft"
                    },
                    c,
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.begin();
                        cx.notify();
                    }),
                ));
            }
        } else {
            actions = actions.child(div().flex_1()).child(button(
                "setup-next",
                "Continue",
                c,
                true,
                cx.listener(|this, _, _, cx| {
                    this.advance_setup();
                    cx.notify();
                }),
            ));
        }
        actions
    }
}
impl Render for Launch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.ime.has_stale_owner(self.input_owner_for_render(window)){self.ime.cancel();}
        if self.last_step.is_none() && self.desktop.is_none() {
            file_icons::warm(window, cx);
        }
        if let Some(view) = &self.desktop {
            let auto = std::mem::take(&mut self.checked_keychain);
            if (self.last_step.take().is_some() || auto)
                && window.viewport_size().width <= px(800.)
                && !window.is_fullscreen()
                && !window.is_maximized()
            {
                window.on_next_frame(|window, _| window.resize(size(px(1060.), px(720.))));
            }
            return div().size_full().child(view.clone()).into_any_element();
        }
        let c = self
            .settings
            .as_ref()
            .map(Theme::current)
            .unwrap_or(Theme::Light)
            .colors();
        if self.step == SetupStep::Identity && self.mode == IdentityMode::Existing {
            if !self.checked_keychain {
                self.unlock_keychain(cx);
            }
            if self.busy() {
                // Keep the startup frame free of editable fields until lookup and
                // identity verification finish. Restore focus on manual fallback.
                self.last_step = None;
                window.blur();
                return div()
                    .size_full()
                    .bg(rgb(c.panel))
                    .text_color(rgb(c.text))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(widgets::logo())
                    .child(title("ShareCraft"))
                    .child(subtitle(self.notice.clone(), c))
                    .into_any_element();
            }
        }
        if self.last_step != Some(self.step) {
            self.last_step = Some(self.step);
            match self.step {
                SetupStep::Identity
                    if matches!(self.mode, IdentityMode::Existing | IdentityMode::Create) =>
                {
                    window.focus(&self.password_focus)
                }
                SetupStep::Profile => window.focus(&self.setup_name_focus),
                _ => window.blur(),
            }
        }
        let mut steps = div().flex().items_center().gap_1();
        for i in 1..=4 {
            steps = steps.child(div().rounded_full().w(px(48.)).h(px(7.)).bg(rgb(
                if i <= self.step.index() {
                    c.accent
                } else {
                    c.raised
                },
            )));
        }
        let label = match (self.step, self.mode) {
            (SetupStep::Identity, IdentityMode::Create) if self.restore_source.is_some() => "Restore your identity",
            (SetupStep::Identity, IdentityMode::Create) if self.replacement => {
                "Create a new identity"
            }
            (SetupStep::Identity, IdentityMode::Existing) => "Unlock your identity",
            (SetupStep::Identity, IdentityMode::Temporary) => "Temporary identity",
            _ => self.step.label(),
        };
        let mut body = div()
            .debug_selector(|| "setup-frame".into())
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(780.))
            .min_h(window.viewport_size().height)
            .px_6()
            .py_3()
            .gap_3()
            .flex_none()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(widgets::logo())
                    .child(title("ShareCraft"))
                    .child(div().flex_1())
                    .child(steps),
            );
        if let Some(s) = &self.settings {
            let content = match self.step {
                SetupStep::Profile => self.profile(s, c, window, cx),
                SetupStep::Receive => self.receive(s, c, cx),
                SetupStep::Privacy => self.preferences(s, c, cx),
                SetupStep::Identity => self.identity_form(c, window, cx),
            };
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_8()
                    .child(widgets::page_heading(label))
                    .child(content),
            );
        }
        if !self.initial_paths.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(subtitle(
                        format!(
                            "{} items staged for review after unlock.",
                            self.initial_paths.len()
                        ),
                        c,
                    ))
                    .child(button(
                        "clear-setup-files",
                        "Clear",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.initial_paths.clear();
                            this.notice.clear();
                            cx.notify();
                        }),
                    )),
            );
        }
        if !self.notice.is_empty() {
            body = body.child(subtitle(self.notice.clone(), c));
        }
        if self.settings.is_some() {
            body = body.child(div().flex_1()).child(self.actions(c, cx));
        }
        div()
            .id(("wizard", self.step.index()))
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(c.panel))
            .text_color(rgb(c.text))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.stage_launch(paths.paths().to_vec(), window, cx);
            }))
            .child(div().w_full().flex().flex_col().items_center().child(body))
            .into_any_element()
    }
}
