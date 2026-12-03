//! Every system without a see-and-act layer yet. Windows (UI Automation)
//! comes later; until then each call says so.

use super::{AppRef, Chord, Info, Node, Platform, UiaError, WindowRef};

const NOTE: &str = "Reading and acting on other apps needs FlowShip for macOS for now.";

#[derive(Default)]
pub struct Unsupported;

impl Platform for Unsupported {
    type Handle = ();

    fn trusted(&self) -> bool {
        false
    }
    fn front_app(&self) -> Result<AppRef, UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn find_app(&self, _query: &str) -> Result<AppRef, UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn prepare(&self, _app: &AppRef) {}
    fn front_window(&self, _app: &AppRef) -> Option<((), WindowRef)> {
        None
    }
    fn same(&self, _a: &(), _b: &()) -> bool {
        false
    }
    fn hash(&self, _h: &()) -> u64 {
        0
    }
    fn walk(&self, _root: &(), _max_nodes: usize) -> Vec<Node<()>> {
        Vec::new()
    }
    fn read(&self, _h: &()) -> Option<Info> {
        None
    }
    fn context(&self, _h: &()) -> String {
        String::new()
    }
    fn focused(&self, _app: &AppRef) -> Option<()> {
        None
    }
    fn perform(&self, _h: &(), _ax_action: &str) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn set_value(&self, _h: &(), _info: &Info, _value: &str) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn pick(&self, _h: &(), _title: &str) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn focus(&self, _h: &()) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn menu_item(&self, _app: &AppRef, _path: &[String]) -> Result<((), Info), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn insert(&self, _app: &AppRef, _target: &(), _text: &str, _front: bool, _stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn key(&self, _pid: i32, _chord: &Chord) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn scroll(&self, _pid: i32, _at: (f64, f64), _lines_x: i32, _lines_y: i32) -> Result<(), UiaError> {
        Err(UiaError::Unsupported(NOTE.into()))
    }
    fn secure_input(&self) -> bool {
        false
    }
    fn is_front(&self, _app: &AppRef) -> bool {
        false
    }
    fn activate(&self, _app: &AppRef) -> bool {
        false
    }
    fn visible_at(&self, _x: f64, _y: f64, _pid: i32) -> bool {
        false
    }
}
