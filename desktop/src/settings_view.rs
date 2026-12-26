use super::*;

impl Desktop {
    pub(super) fn system_integration(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let mut section = panel(c)
            .child("System integration")
            .child(subtitle(integration::platform_note(), c))
            .child(subtitle(self.integration.message.clone(), c));
        for row in &self.integration.rows {
            let kind = row.kind;
            let state = row.state;
            let mut item = div()
                .flex()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(rgb(c.border))
                .pt_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(kind.label())
                        .child(subtitle(state.label(), c)),
                );
            #[cfg(windows)]
            if kind == integration::Kind::Login {
                item = item.child(button(
                    "open-startup-apps",
                    "Open Windows Startup Apps",
                    c,
                    false,
                    cx.listener(|this, _, _, cx| {
                        cx.open_url("ms-settings:startupapps");
                        this.notice = "Review Startup Apps, then refresh registration status.".into();
                        cx.notify();
                    }),
                ));
            }
            #[cfg(target_os = "macos")]
            if kind == integration::Kind::Login && state != integration::State::Unavailable {
                item = item.child(button(
                    "open-login-items",
                    "Open macOS Login Items",
                    c,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.notice = if integration::open_login_settings() {
                            "Review Login Items, then refresh registration status.".into()
                        } else {
                            "Login Items management requires macOS 13 or later.".into()
                        };
                        cx.notify();
                    }),
                ));
            }
            if !self.integration.busy() {
                if matches!(state, integration::State::Disabled | integration::State::Enabled) {
                    let enabled = state == integration::State::Enabled;
                    item = item.child(switch(
                        format!("registration-{}", kind.id()),
                        if enabled { "Enabled" } else { "Disabled" },
                        c,
                        enabled,
                        cx.listener(move |this, _, _, cx| {
                            this.integration.request(Some((
                                kind,
                                if enabled {
                                    integration::Change::Disable
                                } else {
                                    integration::Change::Enable
                                },
                            )));
                            cx.notify();
                        }),
                    ));
                } else if matches!(
                    state,
                    integration::State::Repair | integration::State::XdgSuppressed
                ) {
                    item = item.child(button(
                        format!("integration-enable-{}", kind.id()),
                        if state == integration::State::Repair {
                            "Repair"
                        } else {
                            "Enable"
                        },
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.integration
                                .request(Some((kind, integration::Change::Enable)));
                            cx.notify();
                        }),
                    ));
                }
                if matches!(
                    state,
                    integration::State::Repair
                        | integration::State::ApprovalRequired
                        | integration::State::LoginSuppressed
                        | integration::State::LoginPolicyUnknown
                        | integration::State::AssociationPending
                        | integration::State::XdgSystemDefault
                        | integration::State::PackageOverride
                ) {
                    item = item.child(button(
                        format!("integration-disable-{}", kind.id()),
                        "Disable",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.integration
                                .request(Some((kind, integration::Change::Disable)));
                            cx.notify();
                        }),
                    ));
                }
            }
            section = section.child(item);
        }
        let mut actions = div().flex().gap_2();
        if !self.integration.busy() {
            actions = actions.child(button(
                "integration-refresh",
                "Refresh status",
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.integration.request(None);
                    cx.notify();
                }),
            ));
        }
        section.child(actions.child(button(
            "integration-copy",
            "Copy status",
            c,
            false,
            cx.listener(|this, _, _, cx| {
                let mut report = String::from(integration::platform_note());
                report.push('\n');
                for row in &this.integration.rows {
                    report.push_str(&format!("{}: {}\n", row.kind.label(), row.state.label()));
                }
                cx.write_to_clipboard(ClipboardItem::new_string(report));
                this.notice = "Registration status copied (no paths or credentials).".into();
                cx.notify();
            }),
        )))
    }
    pub(super) fn clear_unlock_enrollment(&mut self) {
        self.unlock_enroll = false;
        self.unlock_password.zeroize();
        self.unlock_password.clear();
    }
    pub(super) fn backup_identity(&mut self, cx: &mut Context<Self>) {
        if self.opening_picker || !self.rt.persistent_identity {
            return;
        }
        let Some(slot) = self.rt.unlock_credential_slot.clone() else {
            return;
        };
        self.opening_picker = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a private folder for ShareCraft-identity.scid".into()),
        });
        let background = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = match picker.await {
                Ok(Ok(Some(paths))) if paths.len() == 1 => Some(
                    background
                        .spawn(async move {
                            identity_store::export_encrypted(
                                &identity_store::default_path()?,
                                &slot,
                                &paths[0],
                            )
                        })
                        .await,
                ),
                Ok(Ok(_)) => None,
                _ => Some(Err(std::io::Error::other("Directory picker unavailable"))),
            };
            let _ = view.update(cx, |this, cx| {
                this.opening_picker = false;
                if let Some(result) = result {
                    this.report(
                        result,
                        "Saved ShareCraft-identity.scid. Keep your passphrase to restore it.",
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn enroll_unlock_credential(&mut self, cx: &mut Context<Self>) {
        if self.unlock_credential_busy || !self.unlock_enroll || !self.rt.persistent_identity {
            return;
        }
        let Some(slot) = self.rt.unlock_credential_slot.clone() else {
            return;
        };
        let Ok(path) = identity_store::default_path() else {
            self.notice = "Encrypted identity path unavailable.".into();
            return;
        };
        let expected = self.rt.manager.public_id();
        let secret = std::mem::replace(
            &mut self.unlock_password,
            Zeroizing::new(Vec::with_capacity(1024)),
        );
        self.clear_unlock_enrollment();
        self.unlock_credential_busy = true;
        self.notice = "Verifying identity passphrase before saving…".into();
        let background = cx.background_executor().clone();
        let check_slot = slot.clone();
        cx.spawn(async move |view, cx| {
            let verified = background
                .spawn(async move {
                    identity_store::verify_unlock_credential(&path, &check_slot, &expected, &secret)
                        .map(|()| secret)
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                match verified {
                    Ok(secret) => {
                        let task = cx.write_credentials(&slot, "ShareCraft identity", &secret);
                        cx.spawn(async move |view, cx| {
                            let result = task.await;
                            drop(secret);
                            let _ = view.update(cx, |this, cx| {
                                this.unlock_credential_busy = false;
                                this.credential_status = None;
                                this.notice = if result.is_ok() {
                                    "Verified unlock credential saved to OS keychain.".into()
                                } else {
                                    "OS keychain rejected the credential; encrypted identity unchanged."
                                        .into()
                                };
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    Err(_) => {
                        this.unlock_credential_busy = false;
                        this.notice = "Wrong passphrase or identity changed; no credential saved.".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn check_unlock_credential(&mut self, cx: &mut Context<Self>) {
        if self.unlock_credential_busy || !self.rt.persistent_identity {
            return;
        }
        let Some(slot) = self.rt.unlock_credential_slot.clone() else {
            return;
        };
        let Ok(path) = identity_store::default_path() else {
            return;
        };
        let expected = self.rt.manager.public_id();
        self.unlock_credential_busy = true;
        let task = cx.read_credentials(&slot);
        let background = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let message = match task.await {
                Ok(Some((account, secret))) => {
                    let secret = Zeroizing::new(secret);
                    if account != "ShareCraft identity" {
                        "Unexpected saved credential account."
                    } else if background
                        .spawn(async move {
                            identity_store::verify_unlock_credential(&path, &slot, &expected, &secret).is_ok()
                        })
                        .await
                    {
                        "Saved unlock credential verified against the encrypted identity."
                    } else {
                        "Saved unlock credential is invalid; replace or remove it."
                    }
                }
                Ok(None) => "No saved unlock credential.",
                Err(_) => "OS keychain unavailable or locked.",
            };
            let _ = view.update(cx, |this, cx| {
                this.unlock_credential_busy = false;
                this.credential_status = Some(message);
                this.notice = message.into();
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn unlock_enroll_field(
        &self,
        c: Colors,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus = self.unlock_focus.clone();
        let focused = focus.is_focused(window);
        let input = Input {
            colors: c,
            focused,
            empty: self.unlock_password.is_empty(),
            placeholder: "Enter passphrase",
            error: None,
        };
        input
            .frame("unlock-enroll-password", &focus)
            .child(input.secret(masked(&self.unlock_password)))
            .on_click(move |_, window, _| window.focus(&focus))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.unlock_enroll && !this.unlock_credential_busy {
                    secret_edit(&mut this.unlock_password, event);
                    cx.notify();
                }
            }))
    }
    pub(super) fn remove_unlock_credential(&mut self, cx: &mut Context<Self>) {
        if self.unlock_credential_busy || !self.rt.persistent_identity || !self.unlock_credential_confirm {
            return;
        }
        self.unlock_credential_confirm = false;
        let Some(slot) = self.rt.unlock_credential_slot.clone() else {
            self.notice = "Unlock credential slot unavailable; no credential removed.".into();
            return;
        };
        self.unlock_credential_busy = true;
        let task = cx.delete_credentials(&slot);
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.unlock_credential_busy = false;
                this.credential_status = None;
                this.notice = if result.is_ok() {
                    "Saved unlock credential removed; encrypted identity preserved.".into()
                } else {
                    "Could not remove saved unlock credential.".into()
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn settings(&self, c: Colors, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(widgets::page_heading("Settings"));
        let mut tabs = div().flex().flex_wrap().border_b_1().border_color(rgb(c.border));
        for section in [
            SettingsSection::Profile,
            SettingsSection::Transfers,
            SettingsSection::Network,
            SettingsSection::System,
            SettingsSection::Diagnostics,
            SettingsSection::About,
        ] {
            tabs = tabs.child(tab(
                format!("setting-section-{}", section.label()),
                section.label(),
                c,
                self.settings_section == section,
                cx.listener(move |this, _, _, cx| {
                    this.settings_section = section;
                    this.ime.cancel();
                    this.clear_unlock_enrollment();
                    this.unlock_credential_confirm = false;
                    cx.notify();
                }),
            ));
        }
        body = body.child(tabs);
        match self.settings_section {
            SettingsSection::Diagnostics=>body.child(self.diagnostics(c,cx)),
            SettingsSection::Profile=>self.profile_settings(body,c,window,cx),
            SettingsSection::Network=>self.network_settings(body,c,window,cx),
            SettingsSection::System=>self.system_settings(body,c,cx),
            SettingsSection::Transfers=>self.transfer_settings(body,c,cx),
            SettingsSection::About=>body.child(panel(c).child(div().flex().gap_2().items_center().child(widgets::logo()).child(title("ShareCraft")))
                .child(subtitle(format!("Desktop {} · Build {}",updates::VERSION,env!("SHARECRAFT_REVISION")),c))
                .child("Developed by Mohamad Javad Khaani")
                .child(div().flex().flex_wrap().gap_2()
                    .child(button("about-source","GitHub repository",c,false,cx.listener(|_,_,_,cx|cx.open_url("https://github.com/MJKhaani/ShareCraft"))))
                    .child(button("about-site","sharecraft.github.io",c,false,cx.listener(|_,_,_,cx|cx.open_url("https://sharecraft.github.io")))))
                .child(subtitle(if cfg!(target_os="macos"){"⌘1 Devices   ⌘2 Transfers   ⌘3 History   ⌘, Settings   ⌘F Find a device   ⌘Q Quit"}else{"Ctrl+1 Devices   Ctrl+2 Transfers   Ctrl+3 History   Ctrl+4 Settings   Ctrl+F Find a device"},c))).child(self.update_panel(c,cx))
        }
    }
    fn profile_settings(&self, mut body: Div, c: Colors, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &self.rt.settings;
        let profile = panel(c)
            .p_3()
            .debug_selector(|| "profile-card".into())
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .w(px(305.))
                    .flex_none()
                    .child(
                        div()
                            .id("edit-photo")
                            .relative()
                            .cursor_pointer()
                            .child(self.profile_avatar(c, 90.))
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .right_0()
                                    .bg(rgb(c.panel))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(c.border))
                                    .p_1()
                                    .child(Icon::Camera.draw(c.text, 18.)),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_photo(false, cx);
                                cx.notify();
                            })),
                    )
                    .child(button(
                        "change-picture",
                        "Change photo",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.photo_menu = !this.photo_menu;
                            cx.notify();
                        }),
                    )),
            )
            .when(window.viewport_size().width >= px(950.), |row| {
                row.child(div().h(px(86.)).w(px(1.)).bg(rgb(c.border)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(242.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Device name"))
                    .child(self.field(1, c, window, cx))
                    .child(subtitle("Shown to nearby devices.", c)),
            )
            .when(self.photo_menu, |row| {
                row.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "avatar-photo",
                            "Choose image",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.photo_menu = false;
                                this.choose_photo(false, cx);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "account-photo",
                            "Account photo",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.photo_menu = false;
                                this.choose_photo(true, cx);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "avatar-cycle",
                            "Initials",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.photo_menu = false;
                                let mut next = this.rt.settings.clone();
                                next.avatar_style = next.avatar_style % 6 + 1;
                                next.hide_account_photo = true;
                                let _ = next.set_avatar_pixels(None);
                                this.save(next);
                                this.photo = photo::preview(&this.rt.settings);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "avatar-reset",
                            "Pattern",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.photo_menu = false;
                                let mut next = this.rt.settings.clone();
                                next.avatar_style = 0;
                                next.hide_account_photo = true;
                                let _ = next.set_avatar_pixels(None);
                                this.save(next);
                                this.photo = photo::preview(&this.rt.settings);
                                cx.notify();
                            }),
                        )),
                )
            });
        body=body.child(widgets::section(Icon::Person,"Your device",c)).child(profile.child(div().w_full().flex().flex_wrap().gap_3().child(div().flex_1().min_w(px(265.)).child(switch("share-avatar","Share my profile picture",c,s.share_avatar,cx.listener(|this,_,_,cx|{
                let mut next=this.rt.settings.clone();next.share_avatar=!next.share_avatar;this.save(next);cx.notify();
            }))).child(subtitle("Nearby ShareCraft devices can cache your photo while you’re visible on the LAN.",c)))
                .child(div().flex_1().min_w(px(265.)).child(switch("avatar-previews","Preview avatars on hover",c,!s.hide_avatar_previews,cx.listener(|this,_,_,cx|{
                    let mut next=this.rt.settings.clone();next.hide_avatar_previews=!next.hide_avatar_previews;this.save(next);cx.notify();
                }))))));
        body=body.child(widgets::section(Icon::Shield,"Identity & security",c)).child({
                let mut credential=panel(c).p_3().gap_1()
                    .child(heading(Icon::Key,if self.rt.persistent_identity{"Saved identity"}else{"Temporary identity"},c))
                    .child(subtitle(if self.rt.persistent_identity{"Encrypted on this device."}else{"This identity changes after restart."},c));
                if self.unlock_credential_busy{credential=credential.child(subtitle("Keychain operation in progress…",c));}
                else if self.rt.unlock_credential_slot.is_some(){
                    if self.unlock_credential_confirm{
                        credential=credential.child(subtitle("Remove the saved unlock credential? You will need your passphrase to unlock next time.",c))
                            .child(div().flex().gap_2()
                                .child(button("cancel-unlock-credential","Cancel",c,false,cx.listener(|this,_,_,cx|{this.unlock_credential_confirm=false;cx.notify();})))
                                .child(button("confirm-unlock-credential","Remove saved credential",c,true,cx.listener(|this,_,_,cx|{this.remove_unlock_credential(cx);cx.notify();}))));
                    }else if self.unlock_enroll{
                        credential=credential.child(subtitle("Enter your existing identity passphrase. It will be verified before the OS keychain is updated.",c))
                            .child(self.unlock_enroll_field(c,window,cx))
                            .child(div().flex().gap_2()
                                .child(button("cancel-enroll","Cancel",c,false,cx.listener(|this,_,_,cx|{this.clear_unlock_enrollment();cx.notify();})))
                                .child(button("save-unlock","Verify and save",c,true,cx.listener(|this,_,_,cx|{this.enroll_unlock_credential(cx);cx.notify();}))));
                    }else{
                        credential=credential.child(div().flex().flex_wrap().gap_2()
                            .child(button("backup-identity","Back up identity",c,false,cx.listener(|this,_,_,cx|this.backup_identity(cx))))
                            .child(button("enroll-unlock","Save in keychain",c,false,cx.listener(|this,_,_,cx|{this.unlock_enroll=true;cx.notify();})))
                            .child(button("check-unlock","Check credential",c,false,cx.listener(|this,_,_,cx|{this.check_unlock_credential(cx);cx.notify();})))
                            .child(button("remove-unlock-credential","Remove credential",c,false,cx.listener(|this,_,_,cx|{this.unlock_credential_confirm=true;cx.notify();}))));
                    }
                }
                credential.child(switch("history-setting","Keep history after restart",c,s.retain_history,cx.listener(|this,_,_,cx|{let mut next=this.rt.settings.clone();if this.history_busy{this.notice="Wait for the history update to finish.".into();cx.notify();return;}next.retain_history=!next.retain_history;this.save(next);cx.notify();})))
            });
        let mut themes = widgets::segments(c);
        for (theme, label, icon, id, _) in Theme::OPTIONS {
            themes = themes.child(widgets::segment(
                id,
                icon,
                label,
                c,
                Theme::current(s) == theme,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    theme.apply(&mut next);
                    this.save(next);
                    cx.notify();
                }),
            ));
        }
        body = body
            .child(widgets::section(Icon::Palette, "Appearance", c))
            .child(
                panel(c)
                    .p_2()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .child("Theme")
                    .child(themes.w(px(402.))),
            );
        body
    }
    fn network_settings(&self, mut body: Div, c: Colors, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &self.rt.settings;
        let mut interval = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .child("Refresh interval");
        for (seconds, label) in [(10, "10s"), (20, "20s"), (60, "60s")] {
            interval = interval.child(tab(
                label,
                label,
                c,
                s.scan_seconds == seconds,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.scan_seconds = seconds;
                    this.save(next);
                    this.next_scan = Instant::now() + Duration::from_secs(this.rt.settings.scan_seconds);
                    cx.notify();
                }),
            ));
        }
        body = body
            .child(
                panel(c)
                    .child("Local discovery")
                    .child(switch(
                        "visible",
                        "Visible to nearby devices",
                        c,
                        s.discoverable,
                        cx.listener(|this, _, _, cx| {
                            let r = this.rt.set_visibility(!this.rt.settings.discoverable);
                            this.report(r, "LAN visibility updated.");
                            cx.notify();
                        }),
                    ))
                    .child(switch(
                        "settings-auto-refresh",
                        "Auto-refresh devices",
                        c,
                        self.auto_scan,
                        cx.listener(|this, _, _, cx| {
                            this.set_auto_refresh();
                            cx.notify();
                        }),
                    ))
                    .when(self.auto_scan, |d| d.child(interval))
                    .child(
                        subtitle(
                            if self.rt.discovery_status == "Hidden; direct IP works" {
                                "Hidden on LAN".into()
                            } else {
                                self.rt.discovery_status.clone()
                            },
                            c,
                        )
                        .truncate(),
                    )
                    .child(subtitle("Listening address", c))
                    .child(self.field(2, c, window, cx))
                    .child(subtitle(
                        "Press Enter or leave the field to apply the address.",
                        c,
                    )),
            )
            .child(
                panel(c)
                    .child(heading(Icon::Network, "Routed LAN discovery", c))
                    .child(subtitle("Paste IP:port and TLS name, optionally followed by the CA SHA-256 fingerprint.", c))
                    .child(subtitle("Visible devices share their name, key, address and optional avatar checksum across allowed subnets.", c))
                    .child(button("directory-paste", "Paste server settings", c, false,
                        cx.listener(|this, _, _, cx| {
                            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                            match sharecraft::lan_server::LanServer::parse(&text) {
                                Ok(config) => {
                                    let mut next = this.rt.settings.clone();
                                    next.lan_server = Some(config);
                                    this.save(next);
                                }
                                Err(e) => this.notice = e.to_string(),
                            }
                            cx.notify();
                        })))
                    .when_some(s.lan_server.as_ref(), |card, config| {
                        let status = if !config.enabled { "Disabled" }
                            else if !s.discoverable || !self.rt.receiver_running() { "Paused · enable LAN visibility and receiving" }
                            else { self.rt.directory.status.as_str() };
                        card.child(subtitle(format!("{} · {}", config.endpoint, config.server_name), c))
                            .child(switch("directory-enable", "Discover devices across VLANs", c, config.enabled,
                                cx.listener(|this, _, _, cx| {
                                    let mut next = this.rt.settings.clone();
                                    if let Some(server) = &mut next.lan_server { server.enabled = !server.enabled; }
                                    this.save(next);
                                    cx.notify();
                                })))
                            .child(subtitle(status.to_owned(), c))
                            .child(button("directory-clear", "Remove server", c, false,
                                cx.listener(|this, _, _, cx| {
                                    let mut next = this.rt.settings.clone();
                                    next.lan_server = None;
                                    this.save(next);
                                    cx.notify();
                                })))
                    }),
            )
            .child(
                panel(c)
                    .child(heading(Icon::Network, "Connection status", c))
                    .child(subtitle(format!("Local listener • {}", self.rt.listen), c))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(button(
                                "network-rescan",
                                "Rescan",
                                c,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.refresh();
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                "network-manual",
                                "Add device by address",
                                c,
                                false,
                                cx.listener(|this, _, window, cx| {
                                    this.page = Page::Devices;
                                    this.show_direct = true;
                                    window.focus(&this.direct_focus);
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(self.remote_settings(c, window, cx));
        body
    }
    fn system_settings(&self, mut body: Div, c: Colors, cx: &mut Context<Self>) -> Div {
        let s = &self.rt.settings;
        body = body.child(self.system_integration(c, cx)).child(
            panel(c)
                .p_3()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child("Background and system tray")
                        .child(button(
                            "quit",
                            "Quit and cancel transfers",
                            c,
                            false,
                            cx.listener(|this, _, window, cx| this.request_quit(window, cx)),
                        )),
                )
                .child(switch(
                    "background-close",
                    "Keep running on close",
                    c,
                    s.background_on_close,
                    cx.listener(|this, _, _, cx| {
                        let mut next = this.rt.settings.clone();
                        next.background_on_close = !next.background_on_close;
                        let result = this.rt.save_settings(next);
                        if result.is_ok() {
                            this.close_policy.set(tray::minimize_on_close(
                                this.rt.settings.background_on_close,
                                this.tray_ready,
                                true,
                            ));
                        }
                        this.report(result, "Background preference saved.");
                        cx.notify();
                    }),
                ))
                .child(subtitle(
                    if self.tray_ready {
                        if cfg!(any(windows, target_os = "macos")) {
                            "Closing hides the window and keeps the receiver unlocked."
                        } else {
                            "Closing minimizes the window and keeps the receiver unlocked."
                        }
                    } else {
                        "Tray unavailable. Closing exits ShareCraft."
                    },
                    c,
                )),
        );
        let notifications_panel=panel(c).child(heading(Icon::Bell,"Native notifications",c))
                .child(subtitle(self.notifier.label(),c))
                .child(switch("native-notifications","Native notifications",c,s.native_notifications,cx.listener(|this,_,_,cx|{
                    let mut next=this.rt.settings.clone();next.native_notifications=!next.native_notifications;
                    let result=this.rt.save_settings(next);
                    if result.is_ok(){
                        this.notifier.set_enabled(this.rt.settings.native_notifications);
                        #[cfg(windows)]
                        if this.rt.settings.native_notifications&&this.integration.rows.iter().any(|r|r.kind==integration::Kind::Launcher&&matches!(r.state,integration::State::Disabled|integration::State::Repair)){
                            this.integration.request(Some((integration::Kind::Launcher,integration::Change::Enable)));
                        }
                    }
                    this.report(result,"Notification preference saved.");cx.notify();
                })))
                .when(s.native_notifications,|group|group
                    .child(switch("alert-requests","Incoming requests and verification",c,s.notify_requests,cx.listener(|this,_,_,cx|{
                        let mut next=this.rt.settings.clone();next.notify_requests=!next.notify_requests;this.save(next);cx.notify();
                    })))
                    .child(switch("alert-results","Transfer results",c,s.notify_results,cx.listener(|this,_,_,cx|{
                        let mut next=this.rt.settings.clone();next.notify_results=!next.notify_results;this.save(next);cx.notify();
                    }))))
                .child(button("test-notification","Send test notification",c,false,cx.listener(|this,_,_,cx|{
                    this.notice=if this.notifier.test(){"Test queued; check OS notifications.".into()}else{"Enable notifications and allow five seconds between requests.".into()};cx.notify();
                })))
                .child(subtitle("Alerts hide file names and message content. Enabling alerts on portable Windows also sets up the ShareCraft Start menu shortcut.",c));
        #[cfg(windows)]
        let mut notifications_panel = notifications_panel;
        #[cfg(windows)]
        if let Some(row) = self
            .integration
            .rows
            .iter()
            .find(|row| row.kind == integration::Kind::Launcher)
        {
            notifications_panel = notifications_panel.child(subtitle(
                format!("Portable notification identity: {}", row.state.label()),
                c,
            ));
            if !self.integration.busy()
                && matches!(
                    row.state,
                    integration::State::Disabled | integration::State::Repair
                )
            {
                notifications_panel = notifications_panel.child(button(
                    "notification-launcher",
                    "Enable or repair notification launcher",
                    c,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.integration
                            .request(Some((integration::Kind::Launcher, integration::Change::Enable)));
                        cx.notify();
                    }),
                ));
            }
        }
        #[cfg(target_os = "macos")]
        let notifications_panel = notifications_panel.child(button(
            "notification-settings",
            "Open macOS notification settings",
            c,
            false,
            cx.listener(|_, _, _, cx| {
                cx.open_url("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
            }),
        ));
        #[cfg(windows)]
        let notifications_panel = notifications_panel.child(button(
            "notification-settings",
            "Open Windows notification settings",
            c,
            false,
            cx.listener(|_, _, _, cx| cx.open_url("ms-settings:notifications")),
        ));
        body = body.child(notifications_panel);
        body
    }
    fn transfer_settings(&self, mut body: Div, c: Colors, cx: &mut Context<Self>) -> Div {
        let s = &self.rt.settings;
        body = body.child(
            panel(c)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(file_icons::folder(32.))
                        .child("Receive directory"),
                )
                .child(subtitle(
                    s.download_dir
                        .as_ref()
                        .map(|p| display_path(p))
                        .unwrap_or_else(|| "Not configured".into()),
                    c,
                ))
                .child(button(
                    "root",
                    "Choose receive directory",
                    c,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.choose_root(cx);
                        cx.notify();
                    }),
                )),
        );
        body=body.child(panel(c).child("File staging")
                .child(subtitle(format!("Active receive directory: {}",display_path(&self.rt.root)),c))
                .child(subtitle("Dropping files only stages them. A device-targeted drop locks the recipient until explicitly changed.",c)));
        body = body
            .child(panel(c).child(heading(Icon::Key, "Approval", c)).child(subtitle(
                "Every incoming request needs approval, including requests from remembered devices.",
                c,
            )))
            .child(title("Remembered devices"));
        for key in s.lan_contacts.keys() {
            let key = key.clone();
            body = body.child(button(
                format!("forget-lan-{key}"),
                format!("Forget LAN device {}", key.chars().take(8).collect::<String>()),
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.lan_contacts.remove(&key);
                    this.save(next);
                    cx.notify();
                }),
            ));
        }

        if s.trusted_devices.is_empty() && s.lan_contacts.is_empty() {
            body = body.child(panel(c).child("No remembered devices."));
        }
        for (k, label) in &s.trusted_devices {
            let key = k.clone();
            let mut remembered = panel(c).child(label.clone()).child(subtitle(k.clone(), c));
            #[cfg(feature = "remote-connectivity")]
            {
                let viewer = k.clone();
                let allowed = s.presence_viewers.contains(k);
                remembered = remembered.child(button(
                    format!("presence-viewer-{k}"),
                    if allowed {
                        "Share my remote presence: On"
                    } else {
                        "Share my remote presence: Off"
                    },
                    c,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        let mut next = this.rt.settings.clone();
                        let allow = !next.presence_viewers.contains(&viewer);
                        let result = next
                            .set_presence_viewer(&viewer, allow)
                            .and_then(|_| this.rt.save_settings(next));
                        this.report(
                            result,
                            if allow {
                                "Presence permission saved; global advertisement must also be enabled."
                            } else {
                                "Presence permission revoked locally; server update pending."
                            },
                        );
                        cx.notify();
                    }),
                ));
            }
            if let Some(address) = s.saved_endpoints.get(k) {
                let remove = k.clone();
                let use_key = k.clone();
                remembered = remembered
                    .child(subtitle(format!("Saved endpoint: {address}"), c))
                    .child(button(
                        format!("use-endpoint-{k}"),
                        "Use saved endpoint",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.select_saved_peer(&use_key);
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        format!("remove-endpoint-{k}"),
                        "Remove saved endpoint",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            let mut next = this.rt.settings.clone();
                            next.remove_endpoint(&remove);
                            let result = this.rt.save_settings(next);
                            this.report(result, "Saved endpoint removed; current session peer unchanged.");
                            cx.notify();
                        }),
                    ));
            }
            body = body.child(remembered.child(button(
                format!("forget-{k}"),
                "Forget device and saved endpoint",
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.forget(&key);
                    let result = this.rt.save_settings(next);
                    this.report(result, "Remembered device and endpoint removed.");
                    cx.notify();
                }),
            )));
        }
        body = body.child(self.recovery_panel(c, cx));
        body
    }
}
