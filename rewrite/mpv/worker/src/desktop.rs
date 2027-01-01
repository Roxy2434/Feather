use std::{ffi::c_void,mem::size_of};
#[repr(C)] pub struct Wc {size:u32,style:u32,proc:usize,cls:i32,win:i32,instance:isize,icon:isize,cursor:isize,brush:isize,menu:*const u16,name:*const u16,small:isize}
#[repr(C)] #[derive(Default)] pub struct Msg {hwnd:isize,message:u32,wp:usize,lp:isize,time:u32,x:i32,y:i32,private:u32}
#[link(name="user32")] unsafe extern "system" {
 fn RegisterClassExW(c:*const Wc)->u16;fn CreateWindowExW(ex:u32,c:*const u16,t:*const u16,s:u32,x:i32,y:i32,w:i32,h:i32,p:isize,m:isize,i:isize,a:isize)->isize;
 fn DefWindowProcW(h:isize,m:u32,w:usize,l:isize)->isize;fn FindWindowW(c:*const u16,n:*const u16)->isize;fn FindWindowExW(p:isize,a:isize,c:*const u16,n:*const u16)->isize;
 fn SetWindowPos(h:isize,a:isize,x:i32,y:i32,w:i32,z:i32,f:u32)->i32;fn ShowWindow(h:isize,c:i32)->i32;fn DestroyWindow(h:isize)->i32;
 fn GetSystemMetrics(i:i32)->i32;fn SetParent(h:isize,p:isize)->isize;fn GetParent(h:isize)->isize;fn IsWindow(h:isize)->i32;
 fn PeekMessageW(m:*mut Msg,h:isize,l:u32,u:u32,r:u32)->i32;fn TranslateMessage(m:*const Msg)->i32;fn DispatchMessageW(m:*const Msg)->isize;
 fn SetProcessDpiAwarenessContext(c:isize)->i32;fn GetWindowThreadProcessId(h:isize,p:*mut u32)->u32;
 fn SendMessageTimeoutW(h:isize,m:u32,w:usize,l:isize,f:u32,t:u32,result:*mut usize)->isize;
}
#[link(name="kernel32")] unsafe extern "system" {fn GetModuleHandleW(p:*const u16)->isize;fn GetCurrentProcessId()->u32;}
pub fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
unsafe extern "system" fn proc(h:isize,m:u32,w:usize,l:isize)->isize{unsafe{DefWindowProcW(h,m,w,l)}}
fn locate()->Result<(isize,isize,isize),String>{unsafe{
 let prog=FindWindowW(wide("Progman").as_ptr(),std::ptr::null());if prog==0{return Err("Explorer Progman unavailable".into())}
 let defcls=wide("SHELLDLL_DefView");let worker=wide("WorkerW");let def=FindWindowExW(prog,0,defcls.as_ptr(),std::ptr::null());
 if def!=0{return Ok((prog,def,def))}
 let mut current=FindWindowExW(0,0,std::ptr::null(),std::ptr::null());
 for _ in 0..512{if current==0{break}let icon=FindWindowExW(current,0,defcls.as_ptr(),std::ptr::null());if icon!=0{let parent=FindWindowExW(0,current,worker.as_ptr(),std::ptr::null());if parent!=0{return Ok((parent,1,icon))}}current=FindWindowExW(0,current,std::ptr::null(),std::ptr::null());}
 Err("No verified desktop parent".into())
}}
pub struct Desktop {pub hwnd:isize,pub parent:isize,pub icon:isize,pub width:i32,pub height:i32,pub reattachments:u64}
impl Desktop {
 pub fn icon_owner(&self)->(u64,u64){unsafe{let mut pid=0;GetWindowThreadProcessId(self.icon,&mut pid);(GetParent(self.icon) as u64,pid as u64)}}
 pub fn create()->Result<Self,String>{unsafe{
  SetProcessDpiAwarenessContext(-4);
  let location=locate().or_else(|_|{let prog=FindWindowW(wide("Progman").as_ptr(),std::ptr::null());if prog!=0{let mut result=0;SendMessageTimeoutW(prog,0x52c,0xd,1,2,1000,&mut result);}locate()})?;
  let name=wide("FeatherNext.OptionalMpvWorker");let instance=GetModuleHandleW(std::ptr::null());
  let cls=Wc{size:size_of::<Wc>()as u32,style:0,proc:proc as *const ()as usize,cls:0,win:0,instance,icon:0,cursor:0,brush:0,menu:std::ptr::null(),name:name.as_ptr(),small:0};if RegisterClassExW(&cls)==0{return Err("RegisterClassExW".into())}
  let width=GetSystemMetrics(0);let height=GetSystemMetrics(1);if width<=0||height<=0{return Err("Invalid primary raster".into())}
  let hwnd=CreateWindowExW(0x08000000,name.as_ptr(),name.as_ptr(),0x46000000,0,0,width,height,location.0,0,instance,std::ptr::null_mut::<c_void>()as isize);
  if hwnd==0{return Err("CreateWindowExW".into())}
  let mut value=Self{hwnd,parent:location.0,icon:location.2,width,height,reattachments:0};value.attach(location)?;Ok(value)
 }}
 fn attach(&mut self,location:(isize,isize,isize))->Result<(),String>{unsafe{
  let mut owner=0;GetWindowThreadProcessId(self.hwnd,&mut owner);if owner!=GetCurrentProcessId()||IsWindow(self.hwnd)==0{return Err("desktop-integrity-76 lost own HWND".into())}
  SetParent(self.hwnd,location.0);self.width=GetSystemMetrics(0);self.height=GetSystemMetrics(1);
  if GetParent(self.hwnd)!=location.0||SetWindowPos(self.hwnd,location.1,0,0,self.width,self.height,0x10)==0{return Err("desktop-integrity-76 attach failed".into())}
  self.parent=location.0;self.icon=location.2;Ok(())
 }}
 pub fn pump(&self){unsafe{let mut msg=Msg::default();for _ in 0..64{if PeekMessageW(&mut msg,0,0,0,1)==0{break}TranslateMessage(&msg);DispatchMessageW(&msg);}}}
 pub fn verify(&mut self)->Result<(),String>{unsafe{
  let mut owner=0;GetWindowThreadProcessId(self.hwnd,&mut owner);
  if IsWindow(self.hwnd)==0||owner!=GetCurrentProcessId(){return Err("desktop-integrity-76 lost own HWND/owner".into())}
  if IsWindow(self.parent)==0||IsWindow(self.icon)==0||GetParent(self.hwnd)!=self.parent||GetSystemMetrics(0)!=self.width||GetSystemMetrics(1)!=self.height{let next=locate().map_err(|e|format!("desktop-integrity-76 {e}"))?;self.attach(next)?;self.reattachments+=1;}
  Ok(())
 }}
 pub fn show(&self){unsafe{ShowWindow(self.hwnd,4);}}
}
impl Drop for Desktop{fn drop(&mut self){unsafe{let mut owner=0;GetWindowThreadProcessId(self.hwnd,&mut owner);if IsWindow(self.hwnd)!=0&&owner==GetCurrentProcessId(){DestroyWindow(self.hwnd);}}}}
