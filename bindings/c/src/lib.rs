//! margay for programs in C and C++, as `margay.h` declares it. all unsafe code is here

mod caller;
mod network;

use caller::{Call, Command, Desk, Received, Shared};
use margay::kernel::Duration;
use network::Running;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt::Display;

/// what a `margay *` points to. calls from a run come back to it while the run goes on, so it
/// is only ever borrowed
pub struct Margay {
    /// taken for the length of `margay_run`
    run: RefCell<Box<dyn Running>>,
    desk: Shared,
    hosts: u32,
    /// what failed last
    error: RefCell<Option<CString>>,
}

impl Margay {
    fn failed(&self, error: impl Display) {
        let error = error.to_string().replace('\0', " ");
        *self.error.borrow_mut() = CString::new(error).ok();
    }

    /// in a call the host does it once the call returns. else it is an input event
    fn act(&self, host: u32, command: Command) -> bool {
        let done = match self.run.try_borrow_mut() {
            Ok(mut run) => run.input(host, command),
            Err(_) => Desk::push(&self.desk, host, command),
        };
        done.map_err(|error| self.failed(error)).is_ok()
    }
}

/// # Safety
/// both are C strings
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_new(
    topology: *const c_char,
    transport: *const c_char,
    seed: u64,
) -> *mut Margay {
    let text = |chars| unsafe { CStr::from_ptr(chars) }.to_string_lossy();
    let made = network::new(&text(topology), &text(transport), seed);
    let error = made.as_ref().err().map(ToString::to_string);
    let (run, desk, hosts) = made.unwrap_or_else(|error| network::none(&error));
    let margay = Margay {
        run: RefCell::new(run),
        desk,
        hosts,
        error: RefCell::new(None),
    };
    if let Some(error) = error {
        margay.failed(error);
    }
    Box::into_raw(Box::new(margay))
}

/// # Safety
/// `margay` is null or from `margay_new`, not freed yet, and no run of it goes on
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_free(margay: *mut Margay) {
    if !margay.is_null() {
        drop(unsafe { Box::from_raw(margay) });
    }
}

/// # Safety
/// here and below: `margay` is from `margay_new` and not freed
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_error(margay: *const Margay) -> *const c_char {
    let error = unsafe { &*margay }.error.borrow();
    error
        .as_ref()
        .map_or(std::ptr::null(), |error| error.as_ptr())
}

/// # Safety
/// see `margay_error`
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_hosts(margay: *const Margay) -> u32 {
    unsafe { &*margay }.hosts
}

/// # Safety
/// see `margay_error`
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_now(margay: *const Margay) -> u64 {
    let margay = unsafe { &*margay };
    let now = match margay.run.try_borrow() {
        Ok(run) => run.now(),
        Err(_) => caller::lock(&margay.desk).now,
    };
    now.as_ps()
}

/// # Safety
/// see `margay_error`. `received` may be called in every later `margay_run`, with `context`
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_on_receive(
    margay: *mut Margay,
    received: extern "C" fn(*mut c_void, u32, u32, u32),
    context: *mut c_void,
) {
    let desk = &unsafe { &*margay }.desk;
    caller::lock(desk).received = Some(Received { received, context });
}

/// # Safety
/// see `margay_error`. `sent` is called once, in this run or a later one, with `context`
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_send(
    margay: *mut Margay,
    src: u32,
    dst: u32,
    bytes: u64,
    sent: extern "C" fn(*mut c_void),
    context: *mut c_void,
) -> i64 {
    let margay = unsafe { &*margay };
    if dst >= margay.hosts || bytes == 0 {
        margay.failed(format!("a flow of {bytes} bytes to host {dst}"));
        return -1;
    }
    let Some(id) = caller::lock(&margay.desk).next_flow(src) else {
        margay.failed(format!("no host {src}"));
        return -1;
    };
    let call = Call::new(sent, context);
    let sent = margay.act(
        src,
        Command::Send {
            dst,
            id,
            bytes,
            call,
        },
    );
    if sent { id.into() } else { -1 }
}

/// # Safety
/// see `margay_error`. `then` is called once, in this run or a later one, with `context`
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_schedule(
    margay: *mut Margay,
    host: u32,
    ps: u64,
    then: extern "C" fn(*mut c_void),
    context: *mut c_void,
) -> c_int {
    let margay = unsafe { &*margay };
    let command = Command::After(Duration::from_ps(ps), Call::new(then, context));
    if margay.act(host, command) { 0 } else { -1 }
}

/// # Safety
/// see `margay_error`. not in a call from a run
#[unsafe(no_mangle)]
pub unsafe extern "C" fn margay_run(margay: *mut Margay) -> c_int {
    let margay = unsafe { &*margay };
    let Ok(mut run) = margay.run.try_borrow_mut() else {
        margay.failed("a run goes on already");
        return -1;
    };
    let ran = run
        .run()
        .and_then(|()| match caller::lock(&margay.desk).open {
            0 => Ok(()),
            open => {
                Err(format!("nothing is left to happen, and {open} flows have not ended").into())
            }
        });
    match ran {
        Ok(()) => 0,
        Err(error) => {
            margay.failed(error);
            -1
        }
    }
}
