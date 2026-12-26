import re,sys
root=sys.argv[1]
def sub(f,pairs):
    s=open(root+f,newline='').read().replace('\r\n','\n')
    for a,b in pairs:
        assert s.count(a)==1,(f,s.count(a),a); s=s.replace(a,b)
    open(root+f,'w',newline='\n').write(s)
sub('/src/main.rs',[("#[cfg(windows)]\nmod dark;","#[cfg(windows)]\nmod trace;\n#[cfg(windows)]\nmod dark;")])
sub('/src/app.rs',[
("            DispatchMessageW(&message);","            {\n                let _t = crate::trace::scope(\"loop\", message.message);\n                DispatchMessageW(&message);\n            }"),
("        temp::wait_until_removed();","        temp::wait_until_removed();\n        crate::trace::write();"),
('extern "system" fn canvas_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {\n','extern "system" fn canvas_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {\n    let _t = crate::trace::scope("canvas", msg);\n'),
])
sub('/src/panel.rs',[
('extern "system" fn panel_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {\n','extern "system" fn panel_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {\n    let _t = crate::trace::scope("panel", msg);\n'),
])
open(root+'/src/trace.rs','w').write('''#![allow(dead_code)]
use std::cell::RefCell;
use std::time::Instant;
use windows::Win32::System::SystemInformation::GetTickCount64;
thread_local! { static LOG: RefCell<Vec<(u64, &'static str, u32, f32)>> = const { RefCell::new(Vec::new()) }; }
pub struct Scope(&'static str, u32, Instant, u64);
pub fn scope(name: &'static str, msg: u32) -> Scope {
    Scope(name, msg, Instant::now(), unsafe { GetTickCount64() })
}
impl Drop for Scope {
    fn drop(&mut self) {
        let ms = self.2.elapsed().as_secs_f32() * 1000.0;
        LOG.with(|l| l.borrow_mut().push((self.3, self.0, self.1, ms)));
    }
}
pub fn write() {
    let text: String = LOG.with(|l| {
        l.borrow().iter().map(|(t, n, m, ms)| format!("{t} {n} {m:#x} {ms:.2}\\n")).collect()
    });
    let _ = std::fs::write(std::env::var("SEAVIEW_TRACE").unwrap_or_default(), text);
}
''')
