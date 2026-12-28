//! Count heap activity on the callback thread only. Worker threads and
//! concurrently running tests have their own counters.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    static COUNT: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(crate) fn assert_none<T>(call: impl FnOnce() -> T) -> T {
    COUNT.set(Some(0));
    let result = call();
    assert_eq!(COUNT.replace(None), Some(0), "callback allocated");
    result
}

fn record() {
    if let Some(count) = COUNT.get() {
        COUNT.set(Some(count + 1));
    }
}

struct TestAllocator;
#[global_allocator]
static ALLOCATOR: TestAllocator = TestAllocator;

// SAFETY: All operations forward the original pointers, sizes and layouts
// to System. Updating the thread-local counter does not allocate.
unsafe impl GlobalAlloc for TestAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(ptr, layout, size) }
    }
}
