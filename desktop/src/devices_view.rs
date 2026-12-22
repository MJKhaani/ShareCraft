use super::*;

impl Desktop {
    fn device_row(
        &self,
        p: &Peer,
        label: String,
        c: Colors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = p.key.clone();
        let selected = self.selected.as_ref() == Some(&key);
        let previews = !self.rt.settings.hide_avatar_previews
            && self
                .preview_after
                .get()
                .is_none_or(|until| Instant::now() >= until);
        let drop_key = key.clone();
        let photo = self.pictures.image(p);
        let avatar = div()
            .size(px(46.))
            .flex_none()
            .debug_selector(|| format!("peer-avatar-{}", p.key))
            .child(Art::hardware(&p.kind, photo.clone()));
        let avatar = if previews {
            let (kind, name) = (p.kind.clone(), label.clone());
            avatar
                .id("device-avatar")
                .tooltip(move |_, cx| {
                    cx.new(|_| artwork::PeerPreview::new(&kind, photo.clone(), name.clone(), c))
                        .into()
                })
                .into_any_element()
        } else {
            avatar.into_any_element()
        };
        div()
            .id(SharedString::from(format!("peer-drop-{}", p.key)))
            .debug_selector(|| format!("peer-row-{}", p.key))
            .w_full()
            .flex_none()
            .h(px(58.))
            .rounded_lg()
            .border_1()
            .border_color(rgb(if selected { c.focus } else { c.border }))
            .bg(rgb(if selected { c.raised } else { c.panel }))
            .px_2()
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.bg(rgb(c.raised)).border_color(rgb(c.focus))
            })
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .child(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .when(!p.manual, |d| d.child(widgets::status_dot(c)))
                            .child(div().min_w_0().flex_1().truncate().child(label)),
                    )
                    .child(
                        subtitle(
                            format!("{} · {}", Art::platform_label(&p.kind), p.address.ip()),
                            c,
                        )
                        .truncate(),
                    ),
            )
            .when(selected, |row| {
                row.child(
                    div()
                        .flex_none()
                        .size(px(20.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(c.accent))
                        .child(Icon::Check.draw(c.on_accent, 14.)),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.selected.as_ref() == Some(&key) {
                    this.clear_recipient();
                } else {
                    this.select_peer_key(key.clone());
                }
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                this.handle_drop(Some(&drop_key), paths.paths().to_vec());
                cx.notify();
            }))
    }
    pub(super) fn clear_recipient(&mut self) {
        self.selected = None;
        self.text_mode = false;
        self.label_draft.clear();
        self.notice = "Recipient cleared. Staged files and queued jobs are unchanged.".into();
    }
    pub(super) fn devices(&self, c: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(widgets::page_heading("Nearby devices"))
            .child(div().flex_1())
            .when(
                !self.rt.settings.discoverable || !self.rt.receiver_running(),
                |row| {
                    row.child(button(
                        "lan-state",
                        self.rt.sidebar_status().0,
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.navigate(Page::Settings);
                            this.settings_section = SettingsSection::Network;
                            cx.notify();
                        }),
                    ))
                },
            )
            .when(self.scan.is_some(), |row| row.child(subtitle("Scanning…", c)))
            .child(widgets::icon_button(
                "scan",
                Icon::Refresh,
                c,
                true,
                cx.listener(|this, _, _, cx| {
                    this.refresh();
                    cx.notify();
                }),
            ))
            .child(button(
                if self.show_direct {
                    "close-direct"
                } else {
                    "toggle-direct"
                },
                if self.show_direct { "Close" } else { "Add device" },
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.show_direct = !this.show_direct;
                    cx.notify();
                }),
            ));
        #[cfg(target_os = "macos")]
        let header = header.child(widgets::icon_button(
            "toggle-inbox",
            Icon::Inbox,
            c,
            true,
            cx.listener(|this, _, _, cx| {
                this.show_inbox = !this.show_inbox;
                if this.show_inbox && !this.share_inbox.busy() {
                    let _ = this.share_inbox.refresh();
                }
                cx.notify();
            }),
        ));
        let search = div().flex_none().debug_selector(|| "device-search".into()).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().child(self.field(14, c, window, cx)))
                .when(!self.search.is_empty(), |d| {
                    d.child(button(
                        "clear-search",
                        "Clear",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.search.clear();
                            cx.notify();
                        }),
                    ))
                }),
        );
        let mut list = div().w_full().flex().flex_col().gap_2();
        if self.show_direct {
            list=list.child(panel(c).child("Direct connection")
                .child(button("manual","Paste address + key",c,false,cx.listener(|this,_,_,cx|{this.paste_peer(cx);cx.notify();})))
            .child(subtitle("Enter a numeric IP:PORT and public key, including brackets for IPv6. Adding an endpoint does not connect.",c))
            .child(self.field(3,c,window,cx))
            .child(button("add-direct","Add direct peer",c,false,cx.listener(|this,_,_,cx|{
                let text=this.direct_draft.text().to_owned();this.add_direct_peer(&text);cx.notify();
            }))));
        }
        if !self.rt.settings.saved_endpoints.is_empty() {
            let mut saved = panel(c).child("Saved endpoints").child(subtitle(
                "Saved addresses are routing hints, not online status or identity verification.",
                c,
            ));
            for (key, address) in &self.rt.settings.saved_endpoints {
                let k = key.clone();
                let label = self
                    .rt
                    .settings
                    .trusted_devices
                    .get(key)
                    .map(String::as_str)
                    .unwrap_or("Remembered peer");
                saved = saved.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(label.to_owned())
                                .child(subtitle(address.to_string(), c)),
                        )
                        .child(button(
                            format!("saved-select-{key}"),
                            "Use saved endpoint",
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.select_saved_peer(&k);
                                cx.notify();
                            }),
                        )),
                );
            }
            list = list.child(saved);
        }
        if self.peers.is_empty() {
            list = list.child(widgets::empty(
                Art::Laptop,
                "No nearby devices",
                "Check LAN visibility and refresh.",
                c,
            ));
        }
        let query = self.search.text().trim().to_lowercase();
        // Only build visible rows in long uniform lists. Keep mixed-height panels scrollable.
        let mut matches = Vec::new();
        for (index, p) in self.peers.iter().enumerate() {
            let trusted = self
                .rt
                .settings
                .trusted_devices
                .get(&p.key)
                .or_else(|| self.rt.settings.lan_contacts.get(&p.key));
            let label = if let Some(label) = trusted {
                format!("{label} · remembered key")
            } else {
                p.name
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(80)
                    .collect::<String>()
            };
            if !query.is_empty()
                && ![&label, &p.name, &p.kind, &p.address.to_string()]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&query))
            {
                continue;
            }
            matches.push((index, label));
        }
        let uniform = matches.len() > 10
            && !self.show_direct
            && self.rt.settings.saved_endpoints.is_empty()
            && (self.selected.is_none() || self.selected_peer().is_some())
            && !cfg!(feature = "remote-connectivity");
        if !uniform {
            for (index, label) in &matches {
                list = list.child(self.device_row(&self.peers[*index], label.clone(), c, cx));
            }
        }
        if matches.is_empty() && !self.peers.is_empty() {
            list = list.child(subtitle("No matching devices.", c));
        }
        if self.selected.is_some() && self.selected_peer().is_none() {
            list = list.child(button(
                "clear-missing",
                "Clear unavailable recipient",
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.clear_recipient();
                    cx.notify();
                }),
            ));
        }
        let compose = self.composer(c, window, cx);
        #[cfg(feature = "remote-connectivity")]
        {
            list = list.child(self.remote_devices(c, window, cx));
        }
        let wide = window.viewport_size().width >= px(950.);
        let preview_after = self.preview_after.clone();
        let scrolling = move |_: &gpui::ScrollWheelEvent, _: &mut Window, _: &mut App| {
            preview_after.set(Some(Instant::now() + Duration::from_millis(250)))
        };
        let viewport = if uniform {
            gpui::uniform_list(
                "nearby-rows",
                matches.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| {
                            let (index, label) = matches.get(i)?;
                            let peer = this.peers.get(*index)?;
                            Some(
                                div()
                                    .w_full()
                                    .h(px(66.))
                                    .child(this.device_row(peer, label.clone(), c, cx)),
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full()
            .on_scroll_wheel(scrolling)
            .into_any_element()
        } else {
            div()
                .id("nearby-content")
                .size_full()
                .overflow_y_scroll()
                .on_scroll_wheel(scrolling)
                .child(list)
                .into_any_element()
        };
        let devices = div()
            .debug_selector(|| "device-list".into())
            .flex_none()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_2()
            .when(wide, |d| d.w(gpui::relative(0.42)).h_full())
            .when(!wide, |d| d.w_full().h(gpui::relative(0.44)))
            .child(search)
            .child(
                div()
                    .debug_selector(|| "nearby-scroll".into())
                    .min_h_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(viewport),
            );
        let send = div()
            .id("composer-scroll")
            .min_w_0()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .when(wide, |d| d.h_full())
            .when(!wide, |d| d.w_full())
            .child(compose);
        let panes = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .when(!wide, |d| d.flex_col())
            .child(devices)
            .child(send);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(header.flex_none())
            .child(panes)
    }
}
