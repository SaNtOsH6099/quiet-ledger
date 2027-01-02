//! Raven Windows app v2 — design by Antigravity (Helium), implemented here.
//! No console (windows_subsystem), tray-only, layered ARGB island,
//! procedural animated eye (not realistic), smooth easing morph,
//! vector gear beside avatar, dark custom text field, thought blocks.
#![allow(non_snake_case, dead_code)]
use crate::brain::{self, Outcome, Settings};
use crate::core::Command;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

type HWND = isize; type HDC = isize; type WPARAM = usize; type LPARAM = isize;
type LRESULT = isize; type HINSTANCE = isize; type HMENU = isize;

#[repr(C)] struct WNDCLASSW { style: u32, lpfnWndProc: Option<extern "system" fn(HWND,u32,WPARAM,LPARAM)->LRESULT>,
    cbClsExtra: i32, cbWndExtra: i32, hInstance: HINSTANCE, hIcon: isize, hCursor: isize,
    hbrBackground: isize, lpszMenuName: *const u16, lpszClassName: *const u16 }
#[repr(C)] struct MSG { hwnd: HWND, message: u32, wParam: WPARAM, lParam: LPARAM, time: u32, pt: [i32;2] }
#[repr(C)] struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)] struct POINT { x: i32, y: i32 }
#[repr(C)] struct SIZE { cx: i32, cy: i32 }
#[repr(C)] struct BLENDFUNCTION { op: u8, flags: u8, alpha: u8, format: u8 }
#[repr(C)] struct BITMAPINFOHEADER { biSize: u32, biWidth: i32, biHeight: i32, biPlanes: u16,
    biBitCount: u16, biCompression: u32, biSizeImage: u32, biXPels: i32, biYPels: i32,
    biClrUsed: u32, biClrImportant: u32 }
#[repr(C)] struct BITMAPINFO { header: BITMAPINFOHEADER, colors: [u32;1] }
#[repr(C)] struct ICONINFO { fIcon:i32, xHotspot:u32, yHotspot:u32, hbmMask:isize, hbmColor:isize }
#[repr(C)] struct NOTIFYICONDATAW { cbSize: u32, hWnd: HWND, uID: u32, uFlags: u32,
    uCallbackMessage: u32, hIcon: isize, szTip: [u16;128], dwState: u32, dwStateMask: u32,
    szInfo: [u16;256], uTimeoutOrVersion: u32, szInfoTitle: [u16;64], dwInfoFlags: u32,
    guidItem: [u8;16], hBalloonIcon: isize }

#[link(name="user32")] extern "system" {
    fn RegisterClassW(c:*const WNDCLASSW)->u16;
    fn CreateWindowExW(ex:u32,class:*const u16,name:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:HWND,menu:HMENU,inst:HINSTANCE,p:*mut u8)->HWND;
    fn DefWindowProcW(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT;
    fn GetMessageW(m:*mut MSG,h:HWND,a:u32,b:u32)->i32;
    fn TranslateMessage(m:*const MSG)->i32;
    fn DispatchMessageW(m:*const MSG)->LRESULT;
    fn PostQuitMessage(code:i32);
    fn ShowWindow(h:HWND,cmd:i32)->i32;
    fn GetSystemMetrics(i:i32)->i32;
    fn SetWindowTextW(h:HWND,t:*const u16)->i32;
    fn GetWindowTextW(h:HWND,buf:*mut u16,max:i32)->i32;
    fn GetAsyncKeyState(vk:i32)->i16;
    fn SetCursorPos(x:i32,y:i32)->i32;
    fn mouse_event(flags:u32,dx:u32,dy:u32,data:u32,extra:usize);
    fn CreatePopupMenu()->HMENU;
    fn AppendMenuW(m:HMENU,flags:u32,id:usize,text:*const u16)->i32;
    fn TrackPopupMenu(m:HMENU,flags:u32,x:i32,y:i32,r:i32,h:HWND,rect:*const RECT)->i32;
    fn DestroyMenu(m:HMENU)->i32;
    fn GetCursorPos(p:*mut POINT)->i32;
    fn SetForegroundWindow(h:HWND)->i32;
    fn PostMessageW(h:HWND,m:u32,w:WPARAM,l:LPARAM)->i32;
    fn EnumWindows(cb:extern "system" fn(HWND,LPARAM)->i32,l:LPARAM)->i32;
    fn EnumChildWindows(h:HWND,cb:extern "system" fn(HWND,LPARAM)->i32,l:LPARAM)->i32;
    fn GetWindowRect(h:HWND,r:*mut RECT)->i32;
    fn IsWindowVisible(h:HWND)->i32;
    fn LoadCursorW(inst:HINSTANCE,name:usize)->isize;
    fn LoadIconW(inst:HINSTANCE,name:usize)->isize;
    fn GetModuleHandleW(name:*const u16)->HINSTANCE;
    fn GetDC(h:HWND)->HDC;
    fn ReleaseDC(h:HWND,dc:HDC)->i32;
    fn UpdateLayeredWindow(h:HWND,dc_dst:HDC,pt_dst:*const POINT,size:*const SIZE,
        dc_src:HDC,pt_src:*const POINT,key:u32,blend:*const BLENDFUNCTION,flags:u32)->i32;
    fn SetTimer(h:HWND,id:usize,ms:u32,func:Option<extern "system" fn()>)->usize;
    fn KillTimer(h:HWND,id:usize)->i32;
    fn SetProcessDpiAwarenessContext(v:isize)->i32;
    fn GetDlgItem(h:HWND,id:i32)->HWND;
    fn DestroyWindow(h:HWND)->i32;
    fn GetForegroundWindow()->HWND;
    fn RegisterWindowMessageW(s:*const u16)->u32;
}
#[link(name="user32")] extern "system" {
    fn CreateIconIndirect(info:*const ICONINFO)->isize;
}
#[link(name="gdi32")] extern "system" {
    fn CreateCompatibleDC(dc:HDC)->HDC;
    fn DeleteDC(dc:HDC)->i32;
    fn CreateDIBSection(dc:HDC,info:*const BITMAPINFO,usage:u32,bits:*mut *mut u8,sec:isize,off:u32)->isize;
    fn SelectObject(dc:HDC,obj:isize)->isize;
    fn DeleteObject(o:isize)->i32;
    fn CreateSolidBrush(color:u32)->isize;
    fn CreateFontW(h:i32,w:i32,e:i32,o:i32,weight:i32,it:u32,ul:u32,st:u32,cs:u32,
        op:u32,cp:u32,q:u32,pf:u32,face:*const u16)->isize;
    fn SetBkMode(dc:HDC,mode:i32)->i32;
    fn SetTextColor(dc:HDC,color:u32)->u32;
    fn SetBkColor(dc:HDC,color:u32)->u32;
    fn DrawTextW(dc:HDC,s:*const u16,n:i32,r:*mut RECT,fmt:u32)->i32;
    fn CreatePen(style:u32,width:i32,color:u32)->isize;
    fn MoveToEx(dc:HDC,x:i32,y:i32,p:*mut POINT)->i32;
    fn LineTo(dc:HDC,x:i32,y:i32)->i32;
}
#[link(name="shell32")] extern "system" {
    fn Shell_NotifyIconW(msg:u32,data:*mut NOTIFYICONDATAW)->i32;
    fn ShellExecuteW(h:HWND,op:*const u16,file:*const u16,params:*const u16,dir:*const u16,show:i32)->isize;
}
#[link(name="dwmapi")] extern "system" {
    fn DwmSetWindowAttribute(h:HWND,attr:u32,val:*const u8,size:u32)->i32;
}

const WM_DESTROY:u32=0x0002; const WM_COMMAND:u32=0x0111;
const WM_LBUTTONDOWN:u32=0x0201; const WM_RBUTTONUP:u32=0x0205;
const WM_MOUSEMOVE:u32=0x0200; const WM_KEYDOWN:u32=0x0100;
const WM_CHAR:u32=0x0102; const WM_TIMER:u32=0x0113;
const WM_CTLCOLOREDIT:u32=0x0133; const WM_CTLCOLORSTATIC:u32=0x0138;
const WM_CTLCOLORBTN:u32=0x0135;
const WM_TRAY:u32=0x8001; const WM_STATUS:u32=0x8002;
const WS_POPUP:u32=0x80000000; const WS_VISIBLE:u32=0x10000000;
const WS_CHILD:u32=0x40000000; const WS_BORDER:u32=0x00800000;
const WS_CAPTION:u32=0x00C00000; const WS_SYSMENU:u32=0x00080000;
const EX_TOPMOST:u32=0x8; const EX_TOOLWINDOW:u32=0x80;
const EX_LAYERED:u32=0x80000; const EX_TRANSPARENT:u32=0x20; const EX_NOACTIVATE:u32=0x08000000;
const MENU_ACTIVATE:usize=201; const MENU_SLEEP:usize=202;
const MENU_SETTINGS:usize=203; const MENU_KILL:usize=204;
const ID_SAVE:usize=103; const ID_VOICE:usize=104; const ID_THOUGHTS:usize=105;

// Canvas: fixed max size, island morphs inside it (zero realloc).
const CW:i32=520; const CH:i32=340;
struct Anim { cur:f32, target:f32 }
impl Anim { fn step(&mut self,dt:f32,speed:f32)->bool{
    let d=self.target-self.cur;
    if d.abs()<0.004 { self.cur=self.target; return false; }
    self.cur += d*(1.0-(-speed*dt).exp()); true } }
struct State {
    w:Anim, h:Anim, lid:Anim, expand:Anim, look_x:Anim, look_y:Anim,
    expanded:bool, awake:bool, input:String, status:String,
    blink_at:f32, time:f32, caret_on:bool, gear_hover:f32, expanded_at:f32,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
static ISLAND: AtomicIsize = AtomicIsize::new(0);
static SETTINGS_WIN: AtomicIsize = AtomicIsize::new(0);
static PENDING: Mutex<Option<String>> = Mutex::new(None);
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static TIMER_ON: AtomicBool = AtomicBool::new(false);

fn wide(s:&str)->Vec<u16>{ OsStr::new(s).encode_wide().chain(Some(0)).collect() }
fn settings()->Settings{
    let mut g=SETTINGS.lock().unwrap();
    if g.is_none(){ *g=Some(brain::load_settings()); }
    let s=g.as_ref().unwrap();
    Settings{foreground_key:s.foreground_key.clone(),backup_key:s.backup_key.clone(),
        voice:s.voice,thoughts:s.thoughts,confirm_risky:s.confirm_risky,live_model:s.live_model.clone()}
}
pub fn set_status(text:&str){
    if settings().thoughts { crate::thoughts::push(text); }
    if let Some(st)=STATE.lock().unwrap().as_mut(){ st.status=text.to_string(); }
    let h=ISLAND.load(Ordering::SeqCst);
    if h!=0{ unsafe{ PostMessageW(h,WM_STATUS,0,0); } }
}
fn ensure_timer(){
    if !TIMER_ON.swap(true,Ordering::SeqCst){
        let h=ISLAND.load(Ordering::SeqCst);
        if h!=0{ unsafe{ SetTimer(h,1,16,None); } }
    }
}
fn set_targets(expanded:bool,awake:bool){
    if let Some(st)=STATE.lock().unwrap().as_mut(){
        st.expanded=expanded; st.awake=awake;
        if expanded { st.w.target=420.0; st.h.target=196.0; st.expand.target=1.0; }
        else { st.w.target=118.0; st.h.target=34.0; st.expand.target=0.0; }
        st.lid.target=if awake{1.0}else{0.04};
    }
    ensure_timer();
}
fn expand(){
    if let Some(st)=STATE.lock().unwrap().as_mut(){ st.expanded_at=st.time; }
    set_targets(true,true);
    unsafe{ ShowWindow(ISLAND.load(Ordering::SeqCst),5);
            SetForegroundWindow(ISLAND.load(Ordering::SeqCst)); }
    set_status("Listening — type a command, Enter to send. Gear = settings.");
}
fn collapse(){ set_targets(false,false); }
fn activate(){ unsafe{ ShowWindow(ISLAND.load(Ordering::SeqCst),5); } expand(); }
fn sleep(){ collapse(); }

// ---------- layered surface + SDF drawing (Antigravity design) ----------
struct Surface { dc:HDC, bmp:isize, old:isize, px:*mut u32, w:i32, h:i32 }
impl Surface {
    unsafe fn new(w:i32,h:i32)->Self{
        let screen=GetDC(0); let dc=CreateCompatibleDC(screen); ReleaseDC(0,screen);
        let info=BITMAPINFO{header:BITMAPINFOHEADER{biSize:40,biWidth:w,biHeight:-h,
            biPlanes:1,biBitCount:32,biCompression:0,biSizeImage:0,biXPels:0,biYPels:0,
            biClrUsed:0,biClrImportant:0},colors:[0]};
        let mut bits:*mut u8=null_mut();
        let bmp=CreateDIBSection(dc,&info,0,&mut bits,0,0);
        let old=SelectObject(dc,bmp);
        Surface{dc,bmp,old,px:bits as *mut u32,w,h}
    }
    fn clear(&mut self){ unsafe{ std::ptr::write_bytes(self.px,0,(self.w*self.h) as usize); } }
    unsafe fn present(&self,hwnd:HWND,x:i32,y:i32){
        let screen=GetDC(0);
        let dst=POINT{x,y}; let size=SIZE{cx:self.w,cy:self.h}; let src=POINT{x:0,y:0};
        let blend=BLENDFUNCTION{op:0,flags:0,alpha:255,format:1};
        UpdateLayeredWindow(hwnd,screen,&dst,&size,self.dc,&src,0,&blend,2);
        ReleaseDC(0,screen);
    }
}
fn blend_over(dst:&mut u32,r:f32,g:f32,b:f32,a:f32){
    let a=a.clamp(0.0,1.0); if a<=0.001{return;}
    let inv=1.0-a;
    let db=(*dst&0xFF) as f32/255.0; let dg=((*dst>>8)&0xFF) as f32/255.0;
    let dr=((*dst>>16)&0xFF) as f32/255.0; let da=((*dst>>24)&0xFF) as f32/255.0;
    let oa=a+da*inv;
    let or=(r*a+dr*inv).min(oa); let og=(g*a+dg*inv).min(oa); let ob=(b*a+db*inv).min(oa);
    *dst=(((oa*255.0)as u32)<<24)|(((or*255.0)as u32)<<16)|(((og*255.0)as u32)<<8)|((ob*255.0)as u32);
}
fn smoothstep(e0:f32,e1:f32,x:f32)->f32{
    let t=((x-e0)/(e1-e0)).clamp(0.0,1.0); t*t*(3.0-2.0*t) }
fn sd_round_box(px:f32,py:f32,hx:f32,hy:f32,r:f32)->f32{
    let qx=px.abs()-hx+r; let qy=py.abs()-hy+r;
    let ox=qx.max(0.0); let oy=qy.max(0.0);
    (ox*ox+oy*oy).sqrt()+qx.max(qy).min(0.0)-r }

fn draw_text(surf:&mut Surface,text:&str,x:i32,y:i32,w:i32,h:i32,
             r:f32,g:f32,b:f32,size:i32,center:bool,alpha:f32){
    // Hybrid GDI mask (Antigravity): white text on scratch, luminance=coverage.
    unsafe{
        let mut scratch=Surface::new(w,h);
        scratch.clear();
        let face=wide("Segoe UI");
        let font=CreateFontW(-size,0,0,0,500,0,0,0,0,0,0,5,0,face.as_ptr());
        let old=SelectObject(scratch.dc,font);
        SetBkMode(scratch.dc,1); SetTextColor(scratch.dc,0x00FFFFFF);
        let t=wide(text);
        let mut rect=RECT{left:2,top:0,right:w-2,bottom:h};
        DrawTextW(scratch.dc,t.as_ptr(),-1,&mut rect,
                  0x0010|if center{0x0001}else{0x0000});
        for yy in 0..h{ for xx in 0..w{
            let v=*scratch.px.add((yy*w+xx)as usize);
            let cov=((v&0xFF).max((v>>8)&0xFF).max((v>>16)&0xFF)) as f32/255.0;
            if cov>0.01{
                let dx=x+xx; let dy=y+yy;
                if dx>=0&&dy>=0&&dx<surf.w&&dy<surf.h{
                    blend_over(&mut *surf.px.add((dy*surf.w+dx)as usize),r,g,b,cov*alpha);
                }
            }
        }}
        SelectObject(scratch.dc,old); DeleteObject(font);
        SelectObject(scratch.dc,scratch.old); DeleteObject(scratch.bmp); DeleteDC(scratch.dc);
    }
}

fn render(){
    let hwnd=ISLAND.load(Ordering::SeqCst); if hwnd==0{return;}
    let (w,h,lid,expand,look_x,look_y,input,status,gear_hover,caret,time) = {
        let g=STATE.lock().unwrap();
        match g.as_ref(){ None=>return, Some(st)=>
            (st.w.cur,st.h.cur,st.lid.cur,st.expand.cur,st.look_x.cur,st.look_y.cur,
             st.input.clone(),st.status.clone(),st.gear_hover,st.caret_on,st.time) }
    };
    unsafe{
        let mut surf=Surface::new(CW,CH);
        surf.clear();
        let cx=CW as f32/2.0; let top=8.0f32;
        let hx=w/2.0; let hy=h/2.0; let cy=top+hy;
        // Dynamic Island: pure black sleek pill, soft shadow, hairline.
        let radius=(h/2.0).min(30.0);
        for y in 0..CH{ for x in 0..CW{
            let d=sd_round_box(x as f32-cx,y as f32-cy,hx,hy,radius);
            let idx=(y*CW+x)as usize;
            if d>0.0{
                let shadow=(-d*0.16).exp()*0.42;
                if shadow>0.004{ blend_over(&mut *surf.px.add(idx),0.0,0.0,0.0,shadow); }
            } else {
                blend_over(&mut *surf.px.add(idx),0.0,0.0,0.0,0.985);
                if d>-1.2{ blend_over(&mut *surf.px.add(idx),1.0,1.0,1.0,
                    smoothstep(0.7,-0.7,d)*0.13); }
            }
        }}
        if expand<0.45{
            // Idle: amber dot + Raven micro-label, fades out on expand.
            let a=1.0-smoothstep(0.0,0.45,expand);
            for y in 0..CH{ for x in 0..CW{
                let dd=((x as f32-(cx-34.0)).powi(2)+(y as f32-cy).powi(2)).sqrt();
                if dd<7.0{
                    blend_over(&mut *surf.px.add((y*CW+x)as usize),0.96,0.62,0.04,
                        smoothstep(4.5,2.5,dd)*a + smoothstep(7.0,4.5,dd)*0.25*a);
                }
            }}
            draw_text(&mut surf,"Raven",(cx-22.0)as i32,(cy-10.0)as i32,64,20,
                      0.90,0.90,0.92,15,false,a);
        }
        if expand>0.55{
            let a=smoothstep(0.55,0.95,expand);
            // Title beside avatar
            draw_text(&mut surf,"Raven",(cx-hx+24.0)as i32,(top+18.0)as i32,150,28,
                      0.96,0.93,0.88,24,false,a);
            draw_text(&mut surf,"hold Ctrl+Alt+Space",(cx-hx+24.0)as i32,(top+46.0)as i32,200,20,
                      0.62,0.68,0.78,15,false,a);
            // Vector gear beside avatar, top-right
            draw_gear(&mut surf,cx+hx-34.0,top+32.0,13.0,gear_hover,a);
            // Status line
            draw_text(&mut surf,&status,(cx-hx+22.0)as i32,(top+h-108.0)as i32,
                      (w-44.0)as i32,44,0.78,0.82,0.90,16,false,a);
            // Dark text field (rounded SDF)
            let fx=cx-hx+22.0; let fy=top+h-58.0; let fw=w-128.0; let fh=42.0;
            for y in 0..CH{ for x in 0..CW{
                let d=sd_round_box(x as f32-(fx+fw/2.0),y as f32-(fy+fh/2.0),fw/2.0,fh/2.0,14.0);
                if d<1.0{
                    let idx=(y*CW+x)as usize;
                    blend_over(&mut *surf.px.add(idx),0.078,0.078,0.086,
                        smoothstep(1.0,-1.0,d)*0.95*a);
                    if d>-1.4{ blend_over(&mut *surf.px.add(idx),0.95,0.65,0.18,
                        smoothstep(0.7,-0.7,d)*0.45*a); }
                }
            }}
            let shown=if input.is_empty(){"Type a command…".to_string()}else{input.clone()};
            let (tr,tg,tb)=if input.is_empty(){(0.45,0.50,0.60)}else{(0.95,0.96,0.98)};
            draw_text(&mut surf,&shown,(fx+14.0)as i32,(fy+9.0)as i32,(fw-24.0)as i32,26,
                      tr,tg,tb,18,false,a);
            if caret{
                let caret_x=if input.is_empty(){fx+14.0}else{(fx+16.0+(input.chars().count() as f32)*9.5).min(fx+fw-12.0)};
                for yy in (fy+10.0)as i32..(fy+32.0)as i32{
                    blend_over(&mut *surf.px.add((yy*CW+caret_x as i32)as usize),
                               1.0,0.80,0.40,a);
                }
            }
            // Send pill with arrow
            let sx=fx+fw+12.0; let sw2=72.0;
            for y in 0..CH{ for x in 0..CW{
                let d=sd_round_box(x as f32-(sx+sw2/2.0),y as f32-(fy+fh/2.0),sw2/2.0,fh/2.0,16.0);
                if d<1.0{
                    blend_over(&mut *surf.px.add((y*CW+x)as usize),0.96,0.96,0.97,
                        smoothstep(1.0,-1.0,d)*a);
                }
            }}
            draw_text(&mut surf,"Send",(sx+8.0)as i32,(fy+9.0)as i32,58,26,
                      0.10,0.06,0.02,17,true,a);
        }
        let sw=GetSystemMetrics(0);
        surf.present(hwnd,sw/2-CW/2,0);
        SelectObject(surf.dc,surf.old); DeleteObject(surf.bmp); DeleteDC(surf.dc);
    }
}
fn draw_gear(surf:&mut Surface,gx:f32,gy:f32,outer:f32,hover:f32,alpha:f32){
    let teeth=8.0f32; let inner=outer*0.72; let hole=outer*0.34;
    let pad=outer+3.0;
    for y in (gy-pad).max(0.0)as i32..=(gy+pad).min(surf.h as f32-1.0)as i32{
        for x in (gx-pad).max(0.0)as i32..=(gx+pad).min(surf.w as f32-1.0)as i32{
            let dx=x as f32-gx; let dy=y as f32-gy;
            let r=(dx*dx+dy*dy).sqrt(); let ang=dy.atan2(dx);
            let tooth=((ang*teeth).cos()*2.5).clamp(-1.0,1.0)*0.5+0.5;
            let edge=inner+tooth*(outer-inner);
            let a=smoothstep(0.7,-0.7,r-edge)*smoothstep(-0.7,0.7,r-hole)
                 *(0.70+0.30*hover)*alpha;
            if a>0.004{
                unsafe{ blend_over(&mut *surf.px.add((y*surf.w+x)as usize),
                    0.72+0.28*hover,0.76+0.10*hover,0.84-0.45*hover,a); }
            }
        }
    }
}
fn gear_rect()->(f32,f32,f32){
    let g=STATE.lock().unwrap();
    let (w,_h)=g.as_ref().map(|s|(s.w.cur,s.h.cur)).unwrap_or((460.0,272.0));
    (CW as f32/2.0+w/2.0-34.0,40.0,22.0)
}
fn send_rect()->(f32,f32,f32,f32){
    let g=STATE.lock().unwrap();
    let (w,h)=g.as_ref().map(|s|(s.w.cur,s.h.cur)).unwrap_or((460.0,272.0));
    let fx=CW as f32/2.0-w/2.0+22.0; let fy=8.0+h-58.0; let fw=w-128.0;
    (fx+fw+12.0,fy,72.0,42.0)
}

// ---------- settings (dark) ----------
fn open_settings(){
    let existing=SETTINGS_WIN.load(Ordering::SeqCst);
    if existing!=0{ unsafe{ ShowWindow(existing,5); SetForegroundWindow(existing); } return; }
    unsafe{
        let class=wide("RavenSettings");
        let wc=WNDCLASSW{style:0,lpfnWndProc:Some(settings_proc),cbClsExtra:0,cbWndExtra:0,
            hInstance:GetModuleHandleW(null_mut()),hIcon:0,hCursor:LoadCursorW(0,32512),
            hbrBackground:CreateSolidBrush(0x00000000),lpszMenuName:null_mut(),
            lpszClassName:class.as_ptr()};
        RegisterClassW(&wc);
        let h=CreateWindowExW(EX_TOPMOST,class.as_ptr(),wide("Raven Settings").as_ptr(),
            WS_POPUP|WS_VISIBLE|WS_CAPTION|WS_SYSMENU,200,140,540,500,0,0,
            GetModuleHandleW(null_mut()),null_mut());
        SETTINGS_WIN.store(h,Ordering::SeqCst);
        let dark:u32=1;
        DwmSetWindowAttribute(h,20,&dark as *const u32 as *const u8,4);
        let s=settings();
        let fields=[("Foreground Gemini key (Live + Decision 2):",s.foreground_key.clone()),
                    ("Backup Gemini key (background at 95/100):",s.backup_key.clone()),
                    ("Live model:",s.live_model.clone())];
        for (i,(label,value)) in fields.iter().enumerate(){
            CreateWindowExW(0,wide("STATIC").as_ptr(),wide(label).as_ptr(),
                WS_CHILD|WS_VISIBLE,18,16+i as i32*74,500,20,h,0,GetModuleHandleW(null_mut()),null_mut());
            CreateWindowExW(0,wide("EDIT").as_ptr(),wide(value).as_ptr(),
                WS_CHILD|WS_VISIBLE|WS_BORDER|0x0080,18,40+i as i32*74,500,28,h,
                (300+i)as HMENU,GetModuleHandleW(null_mut()),null_mut());
        }
        let bc=wide("BUTTON");
        CreateWindowExW(0,bc.as_ptr(),wide("Save settings").as_ptr(),WS_CHILD|WS_VISIBLE,
            18,250,180,36,h,ID_SAVE as HMENU,GetModuleHandleW(null_mut()),null_mut());
        CreateWindowExW(0,bc.as_ptr(),wide("Kill Raven (quit app)").as_ptr(),WS_CHILD|WS_VISIBLE,
            220,250,220,36,h,MENU_KILL as HMENU,GetModuleHandleW(null_mut()),null_mut());
        CreateWindowExW(0,bc.as_ptr(),
            wide(if s.voice{"Voice: ON (tap to mute)"}else{"Voice: MUTED (tap to unmute)"}).as_ptr(),
            WS_CHILD|WS_VISIBLE,18,300,240,36,h,ID_VOICE as HMENU,GetModuleHandleW(null_mut()),null_mut());
        CreateWindowExW(0,bc.as_ptr(),
            wide(if s.thoughts{"Thoughts text: ON"}else{"Thoughts text: OFF"}).as_ptr(),
            WS_CHILD|WS_VISIBLE,278,300,240,36,h,ID_THOUGHTS as HMENU,GetModuleHandleW(null_mut()),null_mut());
        CreateWindowExW(0,wide("STATIC").as_ptr(),
            wide("Keys stay on this laptop. Muted = she writes fading thought blocks instead of speaking.").as_ptr(),
            WS_CHILD|WS_VISIBLE,18,352,500,44,h,0,GetModuleHandleW(null_mut()),null_mut());
    }
}
extern "system" fn settings_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
    unsafe{
        match m{
            WM_CTLCOLOREDIT=>{
                SetBkColor(w as HDC,0x00161414);
                SetTextColor(w as HDC,0x00F5F5F7);
                CreateSolidBrush(0x00161414) as LRESULT
            }
            WM_CTLCOLORSTATIC|WM_CTLCOLORBTN=>{
                SetBkColor(w as HDC,0x00000000);
                SetTextColor(w as HDC,0x00938E8E);
                CreateSolidBrush(0x00000000) as LRESULT
            }
            WM_COMMAND if w==ID_SAVE=>{
                let mut s=settings();
                for i in 0..3{
                    let child=GetDlgItem(h,300+i);
                    let mut buf=[0u16;512];
                    GetWindowTextW(child,buf.as_mut_ptr(),512);
                    let val=String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string();
                    match i{0=>s.foreground_key=val,1=>s.backup_key=val,_=>s.live_model=val}
                }
                brain::save_settings(&s);
                *SETTINGS.lock().unwrap()=Some(s);
                set_status("Settings saved.");
                0
            }
            WM_COMMAND if w==ID_VOICE=>{
                let mut s=settings(); s.voice=!s.voice;
                brain::save_settings(&s); let muted=!s.voice;
                *SETTINGS.lock().unwrap()=Some(s);
                set_status(if muted{"Muted. I will write my thoughts instead."}
                           else{"Voice on. I will talk back."});
                0
            }
            WM_COMMAND if w==ID_THOUGHTS=>{
                let mut s=settings(); s.thoughts=!s.thoughts;
                brain::save_settings(&s);
                *SETTINGS.lock().unwrap()=Some(s);
                set_status("Thoughts text toggled in Settings.");
                0
            }
            WM_COMMAND if w==MENU_KILL=>{ kill_app(); 0 }
            WM_DESTROY=>{ SETTINGS_WIN.store(0,Ordering::SeqCst); 0 }
            _=>DefWindowProcW(h,m,w,l),
        }
    }
}
fn kill_app(){
    unsafe{
        let mut nid:NOTIFYICONDATAW=std::mem::zeroed();
        nid.cbSize=std::mem::size_of::<NOTIFYICONDATAW>()as u32;
        nid.hWnd=ISLAND.load(Ordering::SeqCst); nid.uID=1;
        Shell_NotifyIconW(2,&mut nid);
        PostQuitMessage(0);
    }
}
fn tray_menu(){
    unsafe{
        let menu=CreatePopupMenu();
        for (id,text) in [(MENU_ACTIVATE,"Activate Raven"),(MENU_SLEEP,"Sleep"),
                          (MENU_SETTINGS,"Settings"),(MENU_KILL,"Kill Raven")]{
            AppendMenuW(menu,0,id,wide(text).as_ptr());
        }
        let mut pt=POINT{x:0,y:0}; GetCursorPos(&mut pt);
        SetForegroundWindow(ISLAND.load(Ordering::SeqCst));
        TrackPopupMenu(menu,0x0002,pt.x,pt.y,0,ISLAND.load(Ordering::SeqCst),null_mut());
        DestroyMenu(menu);
    }
}

// ---------- desktop actions ----------
static SEARCH:Mutex<Option<(String,Option<(i32,i32)>)>>=Mutex::new(None);
extern "system" fn enum_cb(h:HWND,_l:LPARAM)->i32{
    unsafe{
        if IsWindowVisible(h)!=0{
            let mut buf=[0u16;256];
            GetWindowTextW(h,buf.as_mut_ptr(),256);
            let title=String::from_utf16_lossy(&buf).trim_end_matches('\0').to_lowercase();
            let mut g=SEARCH.lock().unwrap();
            if let Some((want,found))=g.as_mut(){
                if found.is_none()&&!title.is_empty()&&title.contains(want.as_str()){
                    let mut r=RECT{left:0,top:0,right:0,bottom:0};
                    GetWindowRect(h,&mut r);
                    *found=Some(((r.left+r.right)/2,(r.top+r.bottom)/2));
                    return 0;
                }
            }
        }
        EnumChildWindows(h,enum_cb,0);
        1
    }
}
fn bolt(x:i32,y:i32){
    std::thread::spawn(move||unsafe{
        let class=wide("RavenBolt");
        let wc=WNDCLASSW{style:0,lpfnWndProc:Some(bolt_proc),cbClsExtra:0,cbWndExtra:0,
            hInstance:GetModuleHandleW(null_mut()),hIcon:0,hCursor:0,
            hbrBackground:CreateSolidBrush(0),lpszMenuName:null_mut(),lpszClassName:class.as_ptr()};
        RegisterClassW(&wc);
        let (sw,sh)=(GetSystemMetrics(0),GetSystemMetrics(1));
        let h=CreateWindowExW(EX_TOPMOST|EX_TOOLWINDOW|EX_LAYERED|EX_TRANSPARENT|EX_NOACTIVATE,
            class.as_ptr(),wide("").as_ptr(),WS_POPUP|WS_VISIBLE,0,0,sw,sh,0,0,
            GetModuleHandleW(null_mut()),null_mut());
        #[link(name="user32")] extern "system"{
            fn SetLayeredWindowAttributes(h:HWND,key:u32,alpha:u8,flags:u32)->i32;
        }
        SetLayeredWindowAttributes(h,0,0,1);
        let dc=GetDC(h);
        let pen=CreatePen(0,3,0x0089E357);
        SelectObject(dc,pen);
        let (x1,y1)=(sw/2,60);
        MoveToEx(dc,x1,y1,null_mut());
        for i in 1..7{
            let t=i as f32/7.0; let j=((i*37)%36)as i32-18;
            LineTo(dc,x1+((x-x1)as f32*t)as i32+j,y1+((y-y1)as f32*t)as i32+j/2);
        }
        LineTo(dc,x,y);
        std::thread::sleep(std::time::Duration::from_millis(420));
        DeleteObject(pen); ReleaseDC(h,dc); DestroyWindow(h);
    });
}
extern "system" fn bolt_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
    unsafe{ DefWindowProcW(h,m,w,l) }
}
fn click_named(name:&str)->String{
    *SEARCH.lock().unwrap()=Some((name.to_lowercase(),None));
    unsafe{ EnumWindows(enum_cb,0); }
    let found=SEARCH.lock().unwrap().as_ref().and_then(|(_,f)|*f);
    match found{
        Some((x,y))=>{
            if let Some(st)=STATE.lock().unwrap().as_mut(){
                st.look_x.target=((x-unsafe{GetSystemMetrics(0)}/2)as f32/600.0).clamp(-1.0,1.0);
                st.look_y.target=0.6;
            }
            ensure_timer();
            bolt(x,y);
            unsafe{
                SetCursorPos(x,y);
                std::thread::sleep(std::time::Duration::from_millis(200));
                mouse_event(0x0002,0,0,0,0); mouse_event(0x0004,0,0,0,0);
            }
            format!("Clicked {}",name)
        }
        None=>format!("I cannot see '{}' on screen. Parked, not stuck.",name),
    }
}
fn speak(text:&str){
    if !settings().voice{return;}
    let t=text.replace('"',"'");
    std::thread::spawn(move||{
        let _=std::process::Command::new("powershell").creation_flags(0x08000000)
            .args(["-NoProfile","-WindowStyle","Hidden","-Command",
                &format!("Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak(\"{}\")",t)])
            .output();
    });
}
fn execute(command:String,confirmed:bool){
    set_targets(true,true);
    set_status("Thinking…");
    std::thread::spawn(move||{
        let s=settings();
        match brain::handle(&s,&command,confirmed){
            Outcome::Reply(r)=>{ set_status(&r); speak(&r); }
            Outcome::Confirm(cmd)=>{
                *PENDING.lock().unwrap()=Some(cmd);
                let r="That needs your confirmation first. Type: yes, do it";
                set_status(r); speak(r);
            }
            Outcome::Desktop(cmd,_)=>{
                let r=match cmd{
                    Command::Click(name)=>click_named(&name),
                    Command::Open(target)=>unsafe{
                        ShellExecuteW(0,wide("open").as_ptr(),wide(&target).as_ptr(),
                                      null_mut(),null_mut(),5);
                        format!("Opening {}",target)
                    },
                    Command::Delete(_)=>"Confirmed. Use Recycle Bin — never permanent.".into(),
                    _=>"Done.".into(),
                };
                set_status(&r); speak(&r);
            }
            Outcome::Background(task)=>{
                set_status("On it in the background. I will tell you when done.");
                for _ in 0..120{
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let cp=brain::read_checkpoint(&task);
                    if cp.starts_with("state=done")||cp.starts_with("state=parked"){
                        let msg:String=cp.lines().skip(1).collect::<Vec<_>>().join("\n");
                        set_status(&msg.chars().take(300).collect::<String>());
                        speak(&msg.chars().take(300).collect::<String>());
                        return;
                    }
                }
                set_status("Background task still running — ask me its status.");
            }
        }
    });
}
fn submit(){
    let text={
        let mut g=STATE.lock().unwrap();
        match g.as_mut(){ None=>return, Some(st)=>{
            let t=st.input.trim().to_string(); st.input.clear(); t } }
    };
    if text.is_empty(){return;}
    let pending=PENDING.lock().unwrap().take();
    if let Some(cmd)=pending{
        if text.to_lowercase().contains("yes"){ execute(cmd,true); return; }
    }
    execute(text,false);
}

// ---------- thought overlay (layered, fading) ----------
fn thought_overlay(){
    std::thread::spawn(||unsafe{
        let class=wide("RavenThoughts");
        let wc=WNDCLASSW{style:0,lpfnWndProc:Some(bolt_proc),cbClsExtra:0,cbWndExtra:0,
            hInstance:GetModuleHandleW(null_mut()),hIcon:0,hCursor:0,
            hbrBackground:CreateSolidBrush(0),lpszMenuName:null_mut(),lpszClassName:class.as_ptr()};
        RegisterClassW(&wc);
        let sw=GetSystemMetrics(0);
        let h=CreateWindowExW(EX_TOPMOST|EX_TOOLWINDOW|EX_LAYERED|EX_TRANSPARENT|EX_NOACTIVATE,
            class.as_ptr(),wide("").as_ptr(),WS_POPUP,sw/2-280,300,560,110,0,0,
            GetModuleHandleW(null_mut()),null_mut());
        loop{
            let block=match crate::thoughts::next_block(){
                Some(b)=>b,
                None=>{ std::thread::sleep(std::time::Duration::from_millis(120)); continue; }
            };
            let timing=crate::thoughts::timing(&block);
            ShowWindow(h,8);
            let chars:Vec<char>=block.chars().collect();
            let step=(timing.write_ms/(chars.len().max(1)as u64)).max(8);
            let mut shown=String::new();
            for ch in &chars{
                shown.push(*ch);
                draw_thought(h,&shown,235);
                std::thread::sleep(std::time::Duration::from_millis(step));
            }
            std::thread::sleep(std::time::Duration::from_millis(timing.hold_ms));
            for i in 0..16{
                let alpha=(235-(235*(i+1)/16))as u8;
                draw_thought(h,&shown,alpha);
                std::thread::sleep(std::time::Duration::from_millis(timing.fade_ms/16));
            }
            ShowWindow(h,0);
        }
    });
}
fn draw_thought(hwnd:HWND,text:&str,alpha:u8){
    unsafe{
        let mut surf=Surface::new(560,110);
        surf.clear();
        for y in 0..110{ for x in 0..560{
            let d=sd_round_box(x as f32-280.0,y as f32-55.0,272.0,47.0,26.0);
            if d<1.0{
                blend_over(&mut *surf.px.add((y*560+x)as usize),0.05,0.06,0.08,
                    smoothstep(1.0,-1.0,d)*0.88);
                if d>-1.4{ blend_over(&mut *surf.px.add((y*560+x)as usize),
                    0.95,0.65,0.18,smoothstep(0.7,-0.7,d)*0.22); }
            }
        }}
        draw_text(&mut surf,text,26,22,508,70,0.93,0.94,0.97,19,true,1.0);
        // scale alpha for fade
        if alpha<235{
            for i in 0..(560*110)as usize{
                let v=*surf.px.add(i);
                let a=((v>>24)&0xFF)as u32*alpha as u32/235;
                let r=((v>>16)&0xFF)*alpha as u32/235;
                let g=((v>>8)&0xFF)*alpha as u32/235;
                let b=(v&0xFF)*alpha as u32/235;
                *surf.px.add(i)=(a<<24)|(r<<16)|(g<<8)|b;
            }
        }
        let sw=GetSystemMetrics(0);
        surf.present(hwnd,sw/2-280,300);
        SelectObject(surf.dc,surf.old); DeleteObject(surf.bmp); DeleteDC(surf.dc);
    }
}

// ---------- island window proc ----------
extern "system" fn island_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
    unsafe{
        match m{
            WM_TIMER=>{
                // Click outside -> back to idle pill.
                {
                    let expanded=STATE.lock().unwrap().as_ref()
                        .map(|s|s.expanded&&s.expand.cur>0.9&&(s.time-s.expanded_at)>1.2).unwrap_or(false);
                    if expanded{
                        let fg=GetForegroundWindow();
                        let settings_open=SETTINGS_WIN.load(Ordering::SeqCst);
                        if fg!=0&&fg!=h&&fg!=settings_open{
                            collapse();
                        }
                    }
                }
                let mut active=false;
                {
                    let mut g=STATE.lock().unwrap();
                    if let Some(st)=g.as_mut(){
                        st.time+=0.016;
                        active|=st.w.step(0.016,9.0);
                        active|=st.h.step(0.016,9.0);
                        active|=st.expand.step(0.016,8.0);
                        // blink
                        if st.awake{
                            st.blink_at-=0.016;
                            if st.blink_at<0.0{
                                st.blink_at=2.8+((st.time*7.0)%3.5);
                                st.lid.cur=0.05;
                            }
                            active=true; // breathing/blink while awake
                        }
                        active|=st.lid.step(0.016,14.0);
                        // pupil follows cursor
                        let mut pt=POINT{x:0,y:0}; GetCursorPos(&mut pt);
                        let sw=GetSystemMetrics(0);
                        st.look_x.target=((pt.x-sw/2)as f32/700.0).clamp(-1.0,1.0);
                        st.look_y.target=((pt.y-120)as f32/500.0).clamp(-0.6,1.0);
                        active|=st.look_x.step(0.016,10.0);
                        active|=st.look_y.step(0.016,10.0);
                        st.caret_on=((st.time*1.9)as i32)%2==0;
                    }
                }
                render();
                let expanded=STATE.lock().unwrap().as_ref().map(|s|s.expanded).unwrap_or(false);
                if !active&&!expanded{
                    KillTimer(h,1);
                    TIMER_ON.store(false,Ordering::SeqCst);
                }
                0
            }
            WM_MOUSEMOVE=>{
                let x=(l&0xFFFF)as i16 as f32; let y=((l>>16)&0xFFFF)as i16 as f32;
                let (gx,gy,gr)=gear_rect();
                let hover=if (x-gx).powi(2)+(y-gy).powi(2)<gr*gr{1.0}else{0.0};
                if let Some(st)=STATE.lock().unwrap().as_mut(){ st.gear_hover=hover; }
                if hover>0.0{ ensure_timer(); }
                0
            }
            WM_LBUTTONDOWN=>{
                let x=(l&0xFFFF)as i16 as f32; let y=((l>>16)&0xFFFF)as i16 as f32;
                let expanded=STATE.lock().unwrap().as_ref().map(|s|s.expanded).unwrap_or(false);
                if !expanded{ expand(); return 0; }
                let (gx,gy,gr)=gear_rect();
                if (x-gx).powi(2)+(y-gy).powi(2)<gr*gr{ open_settings(); return 0; }
                let (sx,sy,sw2,sh2)=send_rect();
                if x>=sx&&x<=sx+sw2&&y>=sy&&y<=sy+sh2{ submit(); return 0; }
                SetForegroundWindow(h);
                0
            }
            WM_RBUTTONUP=>{ tray_menu(); 0 }
            WM_TRAY=>{
                if l as u32==WM_LBUTTONDOWN{ activate(); }
                else if l as u32==WM_RBUTTONUP{ tray_menu(); }
                0
            }
            WM_CHAR=>{
                if let Some(ch)=char::from_u32(w as u32){
                    if ch=='\u{8}'{
                        if let Some(st)=STATE.lock().unwrap().as_mut(){ st.input.pop(); }
                    } else if !ch.is_control(){
                        if let Some(st)=STATE.lock().unwrap().as_mut(){
                            if st.input.chars().count()<300{ st.input.push(ch); }
                        }
                    }
                }
                ensure_timer(); render();
                0
            }
            WM_KEYDOWN=>{
                match w{
                    0x0D=>submit(),
                    0x1B=>collapse(),
                    _=>{}
                }
                0
            }
            WM_COMMAND=>{
                match w{
                    MENU_ACTIVATE=>activate(),
                    MENU_SLEEP=>sleep(),
                    MENU_SETTINGS=>open_settings(),
                    MENU_KILL=>kill_app(),
                    _=>{}
                }
                0
            }
            WM_STATUS=>{ ensure_timer(); render(); 0 }
            WM_DESTROY=>{ PostQuitMessage(0); 0 }
            _=>DefWindowProcW(h,m,w,l),
        }
    }
}

fn make_tray_icon()->isize{
    unsafe{
        let mut surf=Surface::new(32,32);
        surf.clear();
        for y in 0..32{ for x in 0..32{
            let d=sd_round_box(x as f32-16.0,y as f32-16.0,15.0,15.0,9.0);
            let idx=(y*32+x)as usize;
            if d<0.0{ blend_over(&mut *surf.px.add(idx),0.02,0.02,0.03,1.0); }
            let dd=((x as f32-16.0).powi(2)+(y as f32-16.0).powi(2)).sqrt();
            if dd<7.0{ blend_over(&mut *surf.px.add(idx),0.96,0.62,0.04,
                smoothstep(6.0,4.0,dd)); }
        }}
        let mask_info=BITMAPINFO{header:BITMAPINFOHEADER{biSize:40,biWidth:32,biHeight:-32,
            biPlanes:1,biBitCount:1,biCompression:0,biSizeImage:0,biXPels:0,biYPels:0,
            biClrUsed:0,biClrImportant:0},colors:[0]};
        let mut mask_bits:*mut u8=null_mut();
        let mask=CreateDIBSection(surf.dc,&mask_info,0,&mut mask_bits,0,0);
        let info=ICONINFO{fIcon:1,xHotspot:0,yHotspot:0,hbmMask:mask,hbmColor:surf.bmp};
        let icon=CreateIconIndirect(&info);
        if icon==0{ LoadIconW(0,32512) } else { icon }
    }
}
fn add_tray(){
    unsafe{
        let mut nid:NOTIFYICONDATAW=std::mem::zeroed();
        nid.cbSize=std::mem::size_of::<NOTIFYICONDATAW>()as u32;
        nid.hWnd=ISLAND.load(Ordering::SeqCst); nid.uID=1; nid.uFlags=0x1|0x2|0x4;
        nid.uCallbackMessage=WM_TRAY; nid.hIcon=LoadIconW(0,32512);
        let tip=wide("Raven — click to activate, right-click to kill");
        nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        Shell_NotifyIconW(0,&mut nid);
    }
}
pub fn run(){
    unsafe{
        SetProcessDpiAwarenessContext(-4);
        *STATE.lock().unwrap()=Some(State{
            w:Anim{cur:118.0,target:118.0},h:Anim{cur:34.0,target:34.0},
            lid:Anim{cur:0.04,target:0.04},expand:Anim{cur:0.0,target:0.0},
            look_x:Anim{cur:0.0,target:0.0},look_y:Anim{cur:0.0,target:0.0},
            expanded:false,awake:false,input:String::new(),
            status:"Sleeping".into(),blink_at:3.0,time:0.0,caret_on:true,gear_hover:0.0,expanded_at:-10.0,
        });
        let inst=GetModuleHandleW(null_mut());
        let class=wide("RavenIsland");
        let wc=WNDCLASSW{style:0,lpfnWndProc:Some(island_proc),cbClsExtra:0,cbWndExtra:0,
            hInstance:inst,hIcon:LoadIconW(0,32512),hCursor:LoadCursorW(0,32512),
            hbrBackground:0,lpszMenuName:null_mut(),lpszClassName:class.as_ptr()};
        RegisterClassW(&wc);
        let sw=GetSystemMetrics(0);
        let island=CreateWindowExW(EX_TOPMOST|EX_TOOLWINDOW|EX_LAYERED,
            class.as_ptr(),wide("Raven").as_ptr(),WS_POPUP|WS_VISIBLE,
            sw/2-CW/2,0,CW,CH,0,0,inst,null_mut());
        ISLAND.store(island,Ordering::SeqCst);
        render();
        add_tray();
        thought_overlay();
        std::thread::spawn(||{
            let mut holding=false;
            loop{
                let down=[0x11,0x12,0x20].iter()
                    .all(|vk|GetAsyncKeyState(*vk)&0x8000u16 as i16!=0);
                if down&&!holding{
                    holding=true;
                    let h=ISLAND.load(Ordering::SeqCst);
                    if h!=0{ PostMessageW(h,WM_COMMAND,MENU_ACTIVATE,0); }
                }
                if !down{holding=false;}
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
        set_status("Sleeping — hold Ctrl+Alt+Space or click me");
        let mut msg:MSG=std::mem::zeroed();
        while GetMessageW(&mut msg,0,0,0)>0{
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
