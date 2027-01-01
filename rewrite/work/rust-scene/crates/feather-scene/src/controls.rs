use std::io;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Memory::{
    FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
};
use windows_sys::Win32::System::Threading::{
    EVENT_MODIFY_STATE, MUTEX_MODIFY_STATE, OpenEventW, OpenMutexW, ResetEvent, SetEvent,
    WaitForSingleObject,
};

const SYNCHRONIZE: u32 = 0x0010_0000;
const PROPERTIES_START: usize = 4096;
const MAPPING_SIZE: usize = PROPERTIES_START + 32768;

struct Handle(HANDLE);

impl Handle {
    fn new(raw: HANDLE) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }

    fn event(base: &str, suffix: &str) -> io::Result<Self> {
        let name = name(base, suffix);
        // SAFETY: name is NUL-terminated and borrowed for the call.
        Self::new(unsafe { OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, 0, name.as_ptr()) })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Handle owns the non-null open handle.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn name(base: &str, suffix: &str) -> Vec<u16> {
    base.encode_utf16()
        .chain(suffix.encode_utf16())
        .chain([0])
        .collect()
}

pub struct Controls {
    stop: Handle,
    pause: Handle,
    ready: Handle,
    paused: Handle,
    mutex: Handle,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    _mapping: Handle,
}

impl Controls {
    pub fn open(base: &str) -> io::Result<Self> {
        let stop = Handle::event(base, ".stop")?;
        let pause = Handle::event(base, ".pause")?;
        let ready = Handle::event(base, ".ready")?;
        let paused = Handle::event(base, ".paused")?;
        let mutex_name = name(base, ".frame");
        let mapping_name = name(base, ".status");
        // SAFETY: Names are NUL-terminated; handles are checked and owned below.
        let mutex = Handle::new(unsafe {
            OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, 0, mutex_name.as_ptr())
        })?;
        let mapping =
            Handle::new(unsafe { OpenFileMappingW(FILE_MAP_WRITE, 0, mapping_name.as_ptr()) })?;
        // SAFETY: mapping is open and the requested view is checked for failure.
        let view = unsafe { MapViewOfFile(mapping.0, FILE_MAP_WRITE, 0, 0, MAPPING_SIZE) };
        if view.Value == null_mut() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            stop,
            pause,
            ready,
            paused,
            mutex,
            view,
            _mapping: mapping,
        })
    }

    fn slot(&self, index: usize) -> &AtomicU64 {
        assert!(index < PROPERTIES_START / 8);
        // SAFETY: Page-aligned live shared view; slots are aligned and bounded.
        unsafe { &*self.view.Value.cast::<AtomicU64>().add(index) }
    }

    pub fn write(&self, index: usize, value: u64) {
        self.slot(index).store(value, Ordering::Release);
    }

    pub fn wait_stop(&self, millis: u32) -> bool {
        // SAFETY: stop is a live event handle.
        unsafe { WaitForSingleObject(self.stop.0, millis) == WAIT_OBJECT_0 }
    }

    pub fn requested_pause(&self) -> bool {
        // SAFETY: pause is a live event handle.
        unsafe { WaitForSingleObject(self.pause.0, 0) == WAIT_OBJECT_0 }
    }

    pub fn paused(&self, hold: bool) {
        // SAFETY: paused is a live event handle.
        unsafe {
            if hold {
                SetEvent(self.paused.0);
            } else {
                ResetEvent(self.paused.0);
            }
        }
    }

    pub fn ready(&self) {
        // SAFETY: ready is a live event handle.
        unsafe {
            SetEvent(self.ready.0);
        }
    }

    pub fn properties(&self, last: u64) -> io::Result<Option<(u64, Vec<u8>)>> {
        // SAFETY: mutex is a live mutex handle.
        let wait = unsafe { WaitForSingleObject(self.mutex.0, 0) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            return Ok(None);
        }
        let _lock = PropertyLock(self.mutex.0);
        if wait == WAIT_ABANDONED {
            return Err(io::Error::other("abandoned property mapping"));
        }
        let revision = self.slot(61).load(Ordering::Acquire);
        if revision == last {
            return Ok(None);
        }
        let size = self.slot(63).load(Ordering::Acquire) as usize;
        if size == 0 || size >= MAPPING_SIZE - PROPERTIES_START {
            return Err(io::Error::other("invalid property mapping size"));
        }
        // SAFETY: View and size are valid and the shared mutex excludes controller writes.
        let bytes = unsafe {
            std::slice::from_raw_parts(self.view.Value.cast::<u8>().add(PROPERTIES_START), size)
        };
        Ok(Some((revision, bytes.to_vec())))
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        // SAFETY: This object owns the mapped view.
        unsafe {
            UnmapViewOfFile(self.view);
        }
    }
}

struct PropertyLock(HANDLE);

impl Drop for PropertyLock {
    fn drop(&mut self) {
        // SAFETY: PropertyLock is created only when the current thread acquired the mutex.
        unsafe {
            windows_sys::Win32::System::Threading::ReleaseMutex(self.0);
        }
    }
}
