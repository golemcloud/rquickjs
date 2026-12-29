use rquickjs_sys as qjs;
use std::collections::BTreeMap;
use std::ffi::{c_void, CString};

#[derive(Default)]
struct State {
    owner: u64,
    reactions: BTreeMap<u64, usize>,
}

unsafe extern "C" fn tag(_: *mut qjs::JSRuntime, opaque: *mut c_void) -> u64 {
    unsafe { &*(opaque as *const State) }.owner
}

unsafe extern "C" fn reaction(
    _: *mut qjs::JSRuntime,
    owner: u64,
    retained: bool,
    opaque: *mut c_void,
) {
    let state = unsafe { &mut *(opaque as *mut State) };
    let count = state.reactions.entry(owner).or_default();
    if retained {
        *count += 1;
    } else {
        *count = count
            .checked_sub(1)
            .expect("released an unretained reaction");
    }
}

unsafe fn eval(ctx: *mut qjs::JSContext, source: &str) {
    let source = CString::new(source).unwrap();
    let result = unsafe {
        qjs::JS_Eval(
            ctx,
            source.as_ptr(),
            source.as_bytes().len() as _,
            c"reaction-test.js".as_ptr(),
            qjs::JS_EVAL_TYPE_GLOBAL as _,
        )
    };
    assert!(!unsafe { qjs::JS_IsException(result) });
    unsafe { qjs::JS_FreeValue(ctx, result) };
}

#[test]
fn reactions_release_their_registering_owner_on_settlement_collection_and_teardown() {
    let mut state = State::default();
    let opaque = &mut state as *mut State as *mut c_void;
    unsafe {
        let rt = qjs::JS_NewRuntime();
        let ctx = qjs::JS_NewContext(rt);
        qjs::JS_SetJobHooks(rt, Some(tag), None, opaque);
        qjs::JS_SetPromiseReactionHook(rt, Some(reaction), opaque);

        state.owner = 17;
        eval(ctx, "globalThis.release = undefined; globalThis.p = new Promise(r => release = r); p.then(() => 42)");
        assert_eq!(state.reactions.get(&17), Some(&2));
        state.owner = 29;
        eval(ctx, "release()");
        assert_eq!(state.reactions.get(&17), Some(&0));
        let mut job_ctx = std::ptr::null_mut();
        while qjs::JS_IsJobPending(rt) {
            assert!(qjs::JS_ExecutePendingJob(rt, &mut job_ctx) >= 0);
        }

        state.owner = 41;
        eval(
            ctx,
            "(() => { const p = new Promise(() => {}); p.then(() => p); })()",
        );
        qjs::JS_RunGC(rt);
        assert_eq!(state.reactions.get(&41), Some(&0));

        state.owner = 53;
        eval(
            ctx,
            "globalThis.forever = new Promise(() => {}); forever.then(() => 1)",
        );
        assert_eq!(state.reactions.get(&53), Some(&2));
        qjs::JS_FreeContext(ctx);
        qjs::JS_FreeRuntime(rt);
        assert!(state.reactions.values().all(|count| *count == 0));
    }
}
