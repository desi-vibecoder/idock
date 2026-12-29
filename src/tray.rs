use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Image;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_OBJECT_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";
const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
const DBUSMENU_INTERFACE: &str = "com.canonical.dbusmenu";
const DEFAULT_SNI_PATH: &str = "/StatusNotifierItem";

const WATCHER_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem">
      <arg name="service" type="s" direction="in"/>
    </method>
    <method name="RegisterStatusNotifierHost">
      <arg name="service" type="s" direction="in"/>
    </method>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <property name="ProtocolVersion" type="i" access="read"/>
    <signal name="StatusNotifierItemRegistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierItemUnregistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierHostRegistered"/>
  </interface>
</node>
"#;

#[derive(Debug, Clone)]
pub struct TrayItem {
    pub bus_name: String,
    pub object_path: String,
    pub id: String,
    pub title: String,
    pub status: String,
    pub icon_name: Option<String>,
    pub icon_pixmap: Option<(i32, i32, Vec<u8>)>, // RGBA8 bytes
    pub tooltip: Option<String>,
    pub menu_path: Option<String>,
    pub item_is_menu: bool,
}

impl TrayItem {
    pub fn display_name(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        if let Some(ref tip) = self.tooltip {
            if !tip.trim().is_empty() {
                return tip.clone();
            }
        }
        if !self.id.trim().is_empty() {
            return self.id.clone();
        }
        self.bus_name.clone()
    }

    pub fn needs_attention(&self) -> bool {
        self.status.eq_ignore_ascii_case("NeedsAttention")
    }

    pub fn has_menu(&self) -> bool {
        self.menu_path
            .as_deref()
            .map(|p| {
                let trimmed = p.trim();
                !trimmed.is_empty() && trimmed != "/NO_DBUSMENU"
            })
            .unwrap_or(false)
    }

    pub fn make_icon_image(&self, size: i32) -> Image {
        if let Some((w, h, ref rgba)) = self.icon_pixmap {
            if w > 0 && h > 0 && rgba.len() == (w as usize) * (h as usize) * 4 {
                let bytes = glib::Bytes::from(rgba);
                let texture = gdk::MemoryTexture::new(
                    w,
                    h,
                    gdk::MemoryFormat::R8g8b8a8,
                    &bytes,
                    (w as usize) * 4,
                );
                let img = Image::from_paintable(Some(&texture));
                img.set_pixel_size(size);
                return img;
            }
        }
        if let Some(ref name) = self.icon_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                let img = if std::path::Path::new(trimmed).is_absolute()
                    && std::path::Path::new(trimmed).is_file()
                {
                    Image::from_file(trimmed)
                } else {
                    Image::from_icon_name(trimmed)
                };
                img.set_pixel_size(size);
                return img;
            }
        }
        let img = Image::from_icon_name("application-x-executable");
        img.set_pixel_size(size);
        img
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub has_submenu: bool,
    pub toggle_type: Option<String>,
    pub toggle_state: i32,
    pub icon_name: Option<String>,
}

#[derive(Default)]
struct TrayInner {
    conn: Option<gio::DBusConnection>,
    items: BTreeMap<String, TrayItem>,
    item_subs: HashMap<String, Vec<gio::SignalSubscription>>,
    registered_keys: Vec<String>,
    hosts: Vec<String>,
    listeners: Vec<Rc<dyn Fn()>>,
    _watcher_reg: Option<gio::RegistrationId>,
    _name_owner_id: Option<gio::OwnerId>,
    _watcher_subs: Vec<gio::SignalSubscription>,
    _dbus_sub: Option<gio::SignalSubscription>,
    host_name: String,
    is_watcher_owner: bool,
}

#[derive(Clone)]
pub struct TrayManager {
    inner: Rc<RefCell<TrayInner>>,
}

impl Default for TrayManager {
    fn default() -> Self {
        Self {
            inner: Rc::new(RefCell::new(TrayInner {
                host_name: format!(
                    "org.kde.StatusNotifierHost-{}-{}",
                    std::process::id(),
                    glib::monotonic_time()
                ),
                ..Default::default()
            })),
        }
    }
}

impl TrayManager {
    pub fn start(&self) {
        let manager = self.clone();
        gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |res| {
            let Ok(conn) = res else {
                // No session bus (e.g. headless test); stay silently inactive.
                return;
            };
            manager.inner.borrow_mut().conn = Some(conn.clone());
            manager.subscribe_name_owner_changed(&conn);
            manager.acquire_or_follow_watcher(&conn);
        });
    }

    pub fn add_listener<F>(&self, cb: F)
    where
        F: Fn() + 'static,
    {
        self.inner.borrow_mut().listeners.push(Rc::new(cb));
    }

    pub fn items(&self) -> Vec<TrayItem> {
        self.inner
            .borrow()
            .items
            .values()
            .filter(|item| !item.status.eq_ignore_ascii_case("Passive"))
            .cloned()
            .collect()
    }

    pub fn has_attention(&self) -> bool {
        self.inner
            .borrow()
            .items
            .values()
            .any(|i| i.needs_attention())
    }

    pub fn activate(&self, item: &TrayItem, x: i32, y: i32) {
        self.call_item_void(item, "Activate", Some(&(x, y).to_variant()));
    }

    pub fn context_menu(&self, item: &TrayItem, x: i32, y: i32) {
        self.call_item_void(item, "ContextMenu", Some(&(x, y).to_variant()));
    }

    #[allow(dead_code)]
    pub fn fetch_menu<F>(&self, item: &TrayItem, on_done: F)
    where
        F: FnOnce(Vec<TrayMenuEntry>) + 'static,
    {
        self.fetch_menu_subtree(item, 0, on_done);
    }

    /// Calls `Event(opened)` and `AboutToShow` before `GetLayout` so apps like
    /// `nm-applet` populate dynamic submenus (e.g. Available Networks) on demand.
    pub fn fetch_menu_subtree<F>(&self, item: &TrayItem, parent_id: i32, on_done: F)
    where
        F: FnOnce(Vec<TrayMenuEntry>) + 'static,
    {
        let (conn, menu_path) = {
            let inner = self.inner.borrow();
            (inner.conn.clone(), item.menu_path.clone())
        };
        let (Some(conn), Some(menu_path)) = (conn, menu_path) else {
            on_done(Vec::new());
            return;
        };
        if menu_path.trim().is_empty() || menu_path == "/NO_DBUSMENU" {
            on_done(Vec::new());
            return;
        }

        let bus_name = item.bus_name.clone();
        self.send_menu_event(item, parent_id, "opened");

        let conn_layout = conn.clone();
        let bus_layout = bus_name.clone();
        let path_layout = menu_path.clone();
        let about_params = (parent_id,).to_variant();
        conn.call(
            Some(bus_name.as_str()),
            &menu_path,
            DBUSMENU_INTERFACE,
            "AboutToShow",
            Some(&about_params),
            Some(glib::VariantTy::new("(b)").unwrap()),
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            move |_| {
                // Proceed to GetLayout even if AboutToShow is unsupported or timed out.
                let props: Vec<&str> = vec![
                    "label",
                    "enabled",
                    "visible",
                    "type",
                    "children-display",
                    "toggle-type",
                    "toggle-state",
                    "icon-name",
                ];
                let params = (parent_id, 2i32, props).to_variant();
                conn_layout.call(
                    Some(bus_layout.as_str()),
                    &path_layout,
                    DBUSMENU_INTERFACE,
                    "GetLayout",
                    Some(&params),
                    Some(glib::VariantTy::new("(u(ia{sv}av))").unwrap()),
                    gio::DBusCallFlags::NONE,
                    1500,
                    gio::Cancellable::NONE,
                    move |res| {
                        let entries = res
                            .ok()
                            .map(|v| parse_dbusmenu_layout(&v))
                            .unwrap_or_default();
                        on_done(entries);
                    },
                );
            },
        );
    }

    pub fn activate_menu_item(&self, item: &TrayItem, menu_id: i32) {
        self.send_menu_event(item, menu_id, "clicked");
    }

    pub fn close_menu_item(&self, item: &TrayItem, menu_id: i32) {
        self.send_menu_event(item, menu_id, "closed");
    }

    fn send_menu_event(&self, item: &TrayItem, menu_id: i32, event_id: &str) {
        let (conn, menu_path) = {
            let inner = self.inner.borrow();
            (inner.conn.clone(), item.menu_path.clone())
        };
        let (Some(conn), Some(menu_path)) = (conn, menu_path) else {
            return;
        };
        let data = "".to_variant();
        let params = (menu_id, event_id, data, 0u32).to_variant();
        conn.call(
            Some(item.bus_name.as_str()),
            &menu_path,
            DBUSMENU_INTERFACE,
            "Event",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            |_| {},
        );
    }

    fn call_item_void(&self, item: &TrayItem, method: &str, params: Option<&glib::Variant>) {
        let Some(conn) = self.inner.borrow().conn.clone() else {
            return;
        };
        conn.call(
            Some(item.bus_name.as_str()),
            &item.object_path,
            SNI_INTERFACE,
            method,
            params,
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            |_| {},
        );
    }

    fn notify_listeners(&self) {
        let listeners = self.inner.borrow().listeners.clone();
        for cb in listeners {
            cb();
        }
    }

    fn subscribe_name_owner_changed(&self, conn: &gio::DBusConnection) {
        let manager = self.clone();
        let sub = conn.subscribe_to_signal(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let Some(name) = signal.parameters.child_value(0).str().map(str::to_string) else {
                    return;
                };
                let new_owner = signal
                    .parameters
                    .child_value(2)
                    .str()
                    .unwrap_or("")
                    .to_string();
                if new_owner.is_empty() {
                    manager.remove_by_bus_name(&name);
                }
            },
        );
        self.inner.borrow_mut()._dbus_sub = Some(sub);
    }

    fn acquire_or_follow_watcher(&self, conn: &gio::DBusConnection) {
        let Ok(node_info) = gio::DBusNodeInfo::for_xml(WATCHER_INTROSPECTION_XML) else {
            return;
        };
        let Some(iface_info) = node_info.lookup_interface(WATCHER_INTERFACE) else {
            return;
        };

        let mgr_call = self.clone();
        let mgr_prop = self.clone();
        let reg_id = conn
            .register_object(WATCHER_OBJECT_PATH, &iface_info)
            .method_call(
                move |c, sender, _, _, method, params, invocation| match method {
                    "RegisterStatusNotifierItem" => {
                        let arg = params.child_value(0).str().unwrap_or("").to_string();
                        let service_key = normalize_sni_service(&arg, sender);
                        mgr_call.register_item_as_watcher(&c, service_key);
                        invocation.return_value(None);
                    }
                    "RegisterStatusNotifierHost" => {
                        let host = params.child_value(0).str().unwrap_or("").to_string();
                        {
                            let mut inner = mgr_call.inner.borrow_mut();
                            if !host.is_empty() && !inner.hosts.contains(&host) {
                                inner.hosts.push(host);
                            }
                        }
                        let _ = c.emit_signal(
                            None,
                            WATCHER_OBJECT_PATH,
                            WATCHER_INTERFACE,
                            "StatusNotifierHostRegistered",
                            None,
                        );
                        invocation.return_value(None);
                    }
                    _ => invocation.return_error(
                        gio::DBusError::UnknownMethod,
                        &format!("unknown method {method}"),
                    ),
                },
            )
            .property(move |_, _, _, _, prop| match prop {
                "RegisteredStatusNotifierItems" => {
                    mgr_prop.inner.borrow().registered_keys.to_variant()
                }
                "IsStatusNotifierHostRegistered" => true.to_variant(),
                "ProtocolVersion" => 0i32.to_variant(),
                _ => "".to_variant(),
            })
            .build();

        if let Ok(id) = reg_id {
            self.inner.borrow_mut()._watcher_reg = Some(id);
        }

        let mgr_acquired = self.clone();
        let mgr_lost = self.clone();
        let conn_lost = conn.clone();
        let owner_id = gio::bus_own_name_on_connection(
            conn,
            WATCHER_BUS_NAME,
            gio::BusNameOwnerFlags::NONE,
            move |_, _| {
                mgr_acquired.inner.borrow_mut().is_watcher_owner = true;
            },
            move |_, _| {
                mgr_lost.inner.borrow_mut().is_watcher_owner = false;
                mgr_lost.follow_existing_watcher(&conn_lost);
            },
        );
        self.inner.borrow_mut()._name_owner_id = Some(owner_id);
    }

    fn register_item_as_watcher(&self, conn: &gio::DBusConnection, service_key: String) {
        let added = {
            let mut inner = self.inner.borrow_mut();
            if inner.registered_keys.contains(&service_key) {
                false
            } else {
                inner.registered_keys.push(service_key.clone());
                true
            }
        };
        if added {
            let _ = conn.emit_signal(
                None,
                WATCHER_OBJECT_PATH,
                WATCHER_INTERFACE,
                "StatusNotifierItemRegistered",
                Some(&(service_key.as_str(),).to_variant()),
            );
        }
        self.fetch_and_track_item(conn, &service_key);
    }

    fn follow_existing_watcher(&self, conn: &gio::DBusConnection) {
        let host_name = self.inner.borrow().host_name.clone();
        conn.call(
            Some(WATCHER_BUS_NAME),
            WATCHER_OBJECT_PATH,
            WATCHER_INTERFACE,
            "RegisterStatusNotifierHost",
            Some(&(host_name.as_str(),).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            |_| {},
        );

        let mgr_reg = self.clone();
        let conn_reg = conn.clone();
        let sub_reg = conn.subscribe_to_signal(
            Some(WATCHER_BUS_NAME),
            Some(WATCHER_INTERFACE),
            Some("StatusNotifierItemRegistered"),
            Some(WATCHER_OBJECT_PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                if let Some(service_key) = signal.parameters.child_value(0).str() {
                    mgr_reg.fetch_and_track_item(&conn_reg, service_key);
                }
            },
        );

        let mgr_unreg = self.clone();
        let sub_unreg = conn.subscribe_to_signal(
            Some(WATCHER_BUS_NAME),
            Some(WATCHER_INTERFACE),
            Some("StatusNotifierItemUnregistered"),
            Some(WATCHER_OBJECT_PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                if let Some(service_key) = signal.parameters.child_value(0).str() {
                    mgr_unreg.remove_item(service_key);
                }
            },
        );

        self.inner.borrow_mut()._watcher_subs = vec![sub_reg, sub_unreg];

        let mgr_init = self.clone();
        let conn_init = conn.clone();
        conn.call(
            Some(WATCHER_BUS_NAME),
            WATCHER_OBJECT_PATH,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(WATCHER_INTERFACE, "RegisteredStatusNotifierItems").to_variant()),
            Some(glib::VariantTy::new("(v)").unwrap()),
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            move |res| {
                let Ok(val) = res else {
                    return;
                };
                let inner_val = val.child_value(0).child_value(0);
                for idx in 0..inner_val.n_children() {
                    if let Some(service_key) = inner_val.child_value(idx).str() {
                        mgr_init.fetch_and_track_item(&conn_init, service_key);
                    }
                }
            },
        );
    }

    fn fetch_and_track_item(&self, conn: &gio::DBusConnection, service_key: &str) {
        let (bus_name, object_path) = parse_sni_service(service_key);
        if bus_name.is_empty() {
            return;
        }
        let key_owned = service_key.to_string();

        // Subscribe once to property-change signals for this SNI item.
        if !self.inner.borrow().item_subs.contains_key(&key_owned) {
            let mut subs = Vec::new();
            for member in ["NewTitle", "NewIcon", "NewToolTip", "NewStatus"] {
                let mgr = self.clone();
                let conn_s = conn.clone();
                let k = key_owned.clone();
                let sub = conn.subscribe_to_signal(
                    Some(bus_name.as_str()),
                    Some(SNI_INTERFACE),
                    Some(member),
                    Some(object_path.as_str()),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |_| {
                        mgr.refresh_item_properties(&conn_s, &k);
                    },
                );
                subs.push(sub);
            }
            self.inner
                .borrow_mut()
                .item_subs
                .insert(key_owned.clone(), subs);
        }

        self.refresh_item_properties(conn, &key_owned);
    }

    fn refresh_item_properties(&self, conn: &gio::DBusConnection, service_key: &str) {
        let (bus_name, object_path) = parse_sni_service(service_key);
        let key_owned = service_key.to_string();
        let bus_for_cb = bus_name.clone();
        let path_for_cb = object_path.clone();
        let mgr = self.clone();
        conn.call(
            Some(bus_name.as_str()),
            &object_path,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&(SNI_INTERFACE,).to_variant()),
            Some(glib::VariantTy::new("(a{sv})").unwrap()),
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
            move |res| {
                let Ok(val) = res else {
                    return;
                };
                let item = parse_sni_properties(&bus_for_cb, &path_for_cb, &val);
                mgr.inner.borrow_mut().items.insert(key_owned, item);
                mgr.notify_listeners();
            },
        );
    }

    fn remove_item(&self, service_key: &str) {
        let (changed, conn, is_owner) = {
            let mut inner = self.inner.borrow_mut();
            let removed = inner.items.remove(service_key).is_some();
            // Dropping SignalSubscription values unsubscribes automatically.
            inner.item_subs.remove(service_key);
            inner.registered_keys.retain(|k| k != service_key);
            (removed, inner.conn.clone(), inner.is_watcher_owner)
        };
        if changed {
            if is_owner {
                if let Some(c) = conn {
                    let _ = c.emit_signal(
                        None,
                        WATCHER_OBJECT_PATH,
                        WATCHER_INTERFACE,
                        "StatusNotifierItemUnregistered",
                        Some(&(service_key,).to_variant()),
                    );
                }
            }
            self.notify_listeners();
        }
    }

    fn remove_by_bus_name(&self, bus_name: &str) {
        let matching: Vec<String> = self
            .inner
            .borrow()
            .items
            .iter()
            .filter(|(_, item)| item.bus_name == bus_name)
            .map(|(k, _)| k.clone())
            .collect();
        for key in matching {
            self.remove_item(&key);
        }
    }
}

fn normalize_sni_service(service: &str, sender: Option<&str>) -> String {
    let trimmed = service.trim();
    if trimmed.starts_with('/') {
        let bus = sender.unwrap_or("").trim();
        return format!("{bus}{trimmed}");
    }
    if trimmed.is_empty() {
        let bus = sender.unwrap_or("").trim();
        return format!("{bus}{DEFAULT_SNI_PATH}");
    }
    trimmed.to_string()
}

pub fn parse_sni_service(service_key: &str) -> (String, String) {
    if let Some(idx) = service_key.find('/') {
        let bus = service_key[..idx].to_string();
        let path = service_key[idx..].to_string();
        (bus, path)
    } else {
        (service_key.to_string(), DEFAULT_SNI_PATH.to_string())
    }
}

fn parse_sni_properties(bus_name: &str, object_path: &str, reply: &glib::Variant) -> TrayItem {
    let dict = reply.child_value(0);
    let mut id = String::new();
    let mut title = String::new();
    let mut status = "Active".to_string();
    let mut icon_name = None;
    let mut icon_pixmap = None;
    let mut tooltip = None;
    let mut menu_path = None;
    let mut item_is_menu = false;

    for i in 0..dict.n_children() {
        let entry = dict.child_value(i);
        let key_var = entry.child_value(0);
        let Some(k) = key_var.str() else {
            continue;
        };
        let v = entry.child_value(1).child_value(0);
        match k {
            "Id" => id = v.str().unwrap_or("").to_string(),
            "Title" => title = v.str().unwrap_or("").to_string(),
            "Status" => status = v.str().unwrap_or("Active").to_string(),
            "IconName" => {
                icon_name = v
                    .str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            "IconPixmap" => {
                icon_pixmap = pick_best_pixmap(&v);
            }
            "ToolTip" => {
                // (sa(iiay)ss) -> index 2 is tooltip title
                if v.n_children() >= 4 {
                    let tip_title = v.child_value(2).str().unwrap_or("").trim().to_string();
                    if !tip_title.is_empty() {
                        tooltip = Some(tip_title);
                    }
                }
            }
            "Menu" => {
                menu_path = v
                    .str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            "ItemIsMenu" => {
                item_is_menu = v.get::<bool>().unwrap_or(false);
            }
            _ => {}
        }
    }

    TrayItem {
        bus_name: bus_name.to_string(),
        object_path: object_path.to_string(),
        id,
        title,
        status,
        icon_name,
        icon_pixmap,
        tooltip,
        menu_path,
        item_is_menu,
    }
}

fn pick_best_pixmap(arr: &glib::Variant) -> Option<(i32, i32, Vec<u8>)> {
    let mut best: Option<(i32, i32, Vec<u8>)> = None;
    for i in 0..arr.n_children() {
        let item = arr.child_value(i);
        if item.n_children() < 3 {
            continue;
        }
        let w = item.child_value(0).get::<i32>().unwrap_or(0);
        let h = item.child_value(1).get::<i32>().unwrap_or(0);
        if w <= 0 || h <= 0 || w > 512 || h > 512 {
            continue;
        }
        let bytes_var = item.child_value(2);
        let Ok(raw) = bytes_var.fixed_array::<u8>() else {
            continue;
        };
        let expected = (w as usize) * (h as usize) * 4;
        if raw.len() != expected {
            continue;
        }
        let replace = best
            .as_ref()
            .map(|(bw, bh, _)| w * h > bw * bh)
            .unwrap_or(true);
        if replace {
            best = Some((w, h, argb_to_rgba(raw)));
        }
    }
    best
}

pub fn argb_to_rgba(argb: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(argb.len());
    for px in argb.as_chunks::<4>().0 {
        rgba.push(px[1]); // R
        rgba.push(px[2]); // G
        rgba.push(px[3]); // B
        rgba.push(px[0]); // A
    }
    rgba
}

fn strip_mnemonic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn parse_dbusmenu_layout(reply: &glib::Variant) -> Vec<TrayMenuEntry> {
    let mut out = Vec::new();
    if reply.n_children() < 2 {
        return out;
    }
    let root = reply.child_value(1);
    if root.n_children() < 3 {
        return out;
    }
    let children = root.child_value(2);
    for i in 0..children.n_children() {
        let node = children.child_value(i).child_value(0);
        if node.n_children() < 2 {
            continue;
        }
        let id = node.child_value(0).get::<i32>().unwrap_or(-1);
        let props = node.child_value(1);
        let mut label = String::new();
        let mut enabled = true;
        let mut visible = true;
        let mut is_separator = false;
        let mut has_submenu = node.n_children() >= 3 && node.child_value(2).n_children() > 0;
        let mut toggle_type: Option<String> = None;
        let mut toggle_state: i32 = -1;
        let mut icon_name: Option<String> = None;

        for p in 0..props.n_children() {
            let entry = props.child_value(p);
            let key_var = entry.child_value(0);
            let Some(k) = key_var.str() else {
                continue;
            };
            let v = entry.child_value(1).child_value(0);
            match k {
                "label" => label = strip_mnemonic(v.str().unwrap_or("")),
                "enabled" => enabled = v.get::<bool>().unwrap_or(true),
                "visible" => visible = v.get::<bool>().unwrap_or(true),
                "type" => is_separator = v.str() == Some("separator"),
                "children-display" => {
                    if v.str() == Some("submenu") {
                        has_submenu = true;
                    }
                }
                "toggle-type" => {
                    toggle_type = v
                        .str()
                        .map(str::trim)
                        .filter(|s| matches!(*s, "checkmark" | "radio"))
                        .map(str::to_string);
                }
                "toggle-state" => toggle_state = v.get::<i32>().unwrap_or(-1),
                "icon-name" => {
                    icon_name = v
                        .str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
                _ => {}
            }
        }
        if !visible {
            continue;
        }
        if !is_separator && label.trim().is_empty() {
            continue;
        }
        out.push(TrayMenuEntry {
            id,
            label,
            enabled,
            is_separator,
            has_submenu,
            toggle_type,
            toggle_state,
            icon_name,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sni_service_and_normalizes_path_only() {
        assert_eq!(
            parse_sni_service(":1.42/org/ayatana/NotificationItem/nm_applet"),
            (
                ":1.42".to_string(),
                "/org/ayatana/NotificationItem/nm_applet".to_string()
            )
        );
        assert_eq!(
            parse_sni_service("org.kde.StatusNotifierItem-123-1"),
            (
                "org.kde.StatusNotifierItem-123-1".to_string(),
                "/StatusNotifierItem".to_string()
            )
        );
        assert_eq!(
            normalize_sni_service("/StatusNotifierItem", Some(":1.77")),
            ":1.77/StatusNotifierItem"
        );
    }

    #[test]
    fn converts_argb_big_endian_to_rgba() {
        let argb = [0xFF, 0x12, 0x34, 0x56, 0x80, 0xAA, 0xBB, 0xCC];
        assert_eq!(
            argb_to_rgba(&argb),
            vec![0x12, 0x34, 0x56, 0xFF, 0xAA, 0xBB, 0xCC, 0x80]
        );
    }

    #[test]
    fn strips_mnemonic_preserving_escaped_underscores() {
        assert_eq!(strip_mnemonic("_Available Networks"), "Available Networks");
        assert_eq!(strip_mnemonic("Home__5G"), "Home_5G");
        assert_eq!(strip_mnemonic("_My__WiFi"), "My_WiFi");
    }

    #[test]
    fn parses_dbusmenu_submenus_toggles_and_icons() {
        let sub_props: Vec<(&str, glib::Variant)> = vec![
            ("label", "_Available __Networks".to_variant()),
            ("children-display", "submenu".to_variant()),
            ("enabled", true.to_variant()),
            ("visible", true.to_variant()),
        ];
        let sub_node = (10i32, sub_props, Vec::<glib::Variant>::new()).to_variant();

        let toggle_props: Vec<(&str, glib::Variant)> = vec![
            ("label", "Enable Wi-Fi".to_variant()),
            ("toggle-type", "checkmark".to_variant()),
            ("toggle-state", 1i32.to_variant()),
            ("icon-name", "network-wireless".to_variant()),
        ];
        let toggle_node = (11i32, toggle_props, Vec::<glib::Variant>::new()).to_variant();

        let hidden_props: Vec<(&str, glib::Variant)> = vec![
            ("label", "Hidden".to_variant()),
            ("visible", false.to_variant()),
        ];
        let hidden_node = (12i32, hidden_props, Vec::<glib::Variant>::new()).to_variant();

        let sep_props: Vec<(&str, glib::Variant)> = vec![("type", "separator".to_variant())];
        let sep_node = (13i32, sep_props, Vec::<glib::Variant>::new()).to_variant();

        let root_node = (
            0i32,
            Vec::<(&str, glib::Variant)>::new(),
            vec![sub_node, toggle_node, hidden_node, sep_node],
        );
        let reply = (1u32, root_node).to_variant();

        let entries = parse_dbusmenu_layout(&reply);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id, 10);
        assert_eq!(entries[0].label, "Available _Networks");
        assert!(entries[0].has_submenu);
        assert_eq!(entries[1].id, 11);
        assert_eq!(entries[1].toggle_type.as_deref(), Some("checkmark"));
        assert_eq!(entries[1].toggle_state, 1);
        assert_eq!(entries[1].icon_name.as_deref(), Some("network-wireless"));
        assert!(!entries[1].has_submenu);
        assert!(entries[2].is_separator);
    }

    #[test]
    fn tray_item_has_menu_ignores_empty_and_sentinel() {
        let base = TrayItem {
            bus_name: ":1.1".into(),
            object_path: "/StatusNotifierItem".into(),
            id: "nm-applet".into(),
            title: "Network".into(),
            status: "Active".into(),
            icon_name: None,
            icon_pixmap: None,
            tooltip: None,
            menu_path: Some("/org/ayatana/NotificationItem/nm_applet/Menu".into()),
            item_is_menu: false,
        };
        assert!(base.has_menu());
        let no_menu = TrayItem {
            menu_path: Some("/NO_DBUSMENU".into()),
            ..base.clone()
        };
        assert!(!no_menu.has_menu());
        let empty_menu = TrayItem {
            menu_path: Some("   ".into()),
            ..base
        };
        assert!(!empty_menu.has_menu());
    }
}
