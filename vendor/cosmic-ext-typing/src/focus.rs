//! Which window has the focus. COSMIC says so in `zcosmic_toplevel_info_v1`; without that protocol none is known. It
//! runs over the connection of the input method, so a round trip brings news of both in the order they happened.

use cosmic_protocols::toplevel_info::v1::client::{
    zcosmic_toplevel_handle_v1::{self, ZcosmicToplevelHandleV1},
    zcosmic_toplevel_info_v1::{self, ZcosmicToplevelInfoV1},
};
use wayland_client::{Connection, Dispatch, QueueHandle, event_created_child};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};

use crate::wl::Wl;

/// Whether the app is known to be made with COSMIC's toolkit, whose text fields never report what is in them.
pub fn is_cosmic(app: &str) -> bool {
    ["com.system76.", "dev.kuiperbelt.", "io.github.cosmic_utils."]
        .iter()
        .any(|p| app.starts_with(p))
}

struct Window {
    handle: ExtForeignToplevelHandleV1,
    cosmic: ZcosmicToplevelHandleV1,
    /// Never used twice, unlike the ids of the protocol.
    number: u32,
    app: String,
    active: bool,
}

#[derive(Default)]
pub struct Windows {
    pub info: Option<ZcosmicToplevelInfoV1>,
    list: Vec<Window>,
    count: u32,
}

impl Windows {
    /// The number and the app of the window with the focus. 0 when there is none, as while a launcher has it.
    pub fn focused(&self) -> (u32, &str) {
        let w = self.list.iter().find(|w| w.active);
        w.map_or((0, ""), |w| (w.number, &w.app))
    }
    fn by_handle(&mut self, handle: &ExtForeignToplevelHandleV1) -> Option<&mut Window> {
        self.list.iter_mut().find(|w| w.handle == *handle)
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Wl {
    fn event(
        s: &mut Self,
        _: &ExtForeignToplevelListV1,
        e: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = e {
            s.windows.count += 1;
            let Some(info) = &s.windows.info else { return };
            s.windows.list.push(Window {
                cosmic: info.get_cosmic_toplevel(&toplevel, q, toplevel.clone()),
                handle: toplevel,
                number: s.windows.count,
                app: String::new(),
                active: false,
            });
        }
    }
    event_created_child!(Wl, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}
impl Dispatch<ExtForeignToplevelHandleV1, ()> for Wl {
    fn event(
        s: &mut Self,
        h: &ExtForeignToplevelHandleV1,
        e: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                if let Some(w) = s.windows.by_handle(h) {
                    w.app = app_id;
                }
            }
            ext_foreign_toplevel_handle_v1::Event::Closed => {
                if let Some(i) = s.windows.list.iter().position(|w| w.handle == *h) {
                    s.windows.list.remove(i).cosmic.destroy();
                }
                h.destroy();
            }
            _ => {}
        }
    }
}
impl Dispatch<ZcosmicToplevelInfoV1, ()> for Wl {
    fn event(
        _: &mut Self,
        _: &ZcosmicToplevelInfoV1,
        _: zcosmic_toplevel_info_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZcosmicToplevelHandleV1, ExtForeignToplevelHandleV1> for Wl {
    fn event(
        s: &mut Self,
        _: &ZcosmicToplevelHandleV1,
        e: zcosmic_toplevel_handle_v1::Event,
        of: &ExtForeignToplevelHandleV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let zcosmic_toplevel_handle_v1::Event::State { state } = e else {
            return;
        };
        // An array of native-endian u32.
        let active = state.chunks_exact(4).any(|b| {
            u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) == zcosmic_toplevel_handle_v1::State::Activated as u32
        });
        if let Some(w) = s.windows.by_handle(of) {
            w.active = active;
        }
        // Keys that come right after are for the new window.
        s.update_engine();
    }
}
