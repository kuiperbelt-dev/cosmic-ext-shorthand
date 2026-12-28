//! Taking the keyboard from the desktop and giving it back without losing a key.
//!
//! A key that is pressed while the desktop has not read the `release` yet still comes to the object that is given back.
//! The Wayland library drops events for an object from the moment its destructor is sent, and `release` is one. So this
//! object is described to the library with a `release` like any other request, and ends when the desktop has read it.

use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::Arc;

use wayland_client::backend::protocol::{Interface, Message, MessageDesc};
use wayland_client::backend::{Backend, InvalidId, ObjectData, ObjectId};
use wayland_client::protocol::wl_display;
use wayland_client::{Connection, Proxy};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    __interfaces::ZWP_INPUT_METHOD_KEYBOARD_GRAB_V2_INTERFACE as GRAB,
    zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2,
    zwp_input_method_v2::{self as im, ZwpInputMethodV2},
};

static KEPT_GRAB: Interface = Interface {
    name: GRAB.name,
    version: GRAB.version,
    requests: &[MessageDesc {
        name: "release",
        signature: &[],
        since: 1,
        is_destructor: false,
        child_interface: None,
        arg_interfaces: &[],
    }],
    events: GRAB.events,
    c_ptr: GRAB.c_ptr,
};

/// Takes the keyboard. `data` gets the keys.
pub fn take(
    conn: &Connection,
    method: &ZwpInputMethodV2,
    data: Arc<dyn ObjectData>,
) -> Result<ZwpInputMethodKeyboardGrabV2, InvalidId> {
    let (request, _) = method.write_request(conn, im::Request::GrabKeyboard {})?;
    let kept = Some((&KEPT_GRAB, method.version()));
    let id = conn
        .backend()
        .send_request(request.map_fd(|fd| fd.as_raw_fd()), Some(data), kept)?;
    ZwpInputMethodKeyboardGrabV2::from_id(conn, id)
}

/// Gives the keyboard back. Keys may still come for a moment, and have to be passed on.
pub fn give_back(conn: &Connection, grab: &ZwpInputMethodKeyboardGrabV2) -> Result<(), InvalidId> {
    // The desktop reads both requests together. So no key comes after its answer to the first one, and the number of
    // the object is not free before the answer: the library frees it only if the object has ended here by then.
    let ends = Arc::new(Ends(grab.id()));
    conn.send_request(&conn.display(), wl_display::Request::Sync {}, Some(ends))?;
    grab.release();
    Ok(())
}

/// Has COSMIC pass keys of the virtual keyboard on although nobody holds the keyboard: `keys` sends them. Otherwise it
/// takes a key that is down on the real keyboard too for one key, and tells the program nothing.
pub fn lend(conn: &Connection, method: &ZwpInputMethodV2, keys: impl FnOnce()) -> Result<(), InvalidId> {
    // The desktop reads all this together, so no key of the user comes in between.
    let grab = take(conn, method, Arc::new(Silent))?;
    keys();
    give_back(conn, &grab)
}

struct Silent;

impl ObjectData for Silent {
    fn event(self: Arc<Self>, _: &Backend, _: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData>> {
        None
    }
    fn destroyed(&self, _: ObjectId) {}
}

/// Ends an object when the desktop answers.
struct Ends(ObjectId);

impl ObjectData for Ends {
    fn event(self: Arc<Self>, backend: &Backend, _: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData>> {
        let _ = backend.destroy_object(&self.0);
        None
    }
    fn destroyed(&self, _: ObjectId) {}
}
