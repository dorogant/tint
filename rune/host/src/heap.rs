//! Large blocks of memory come straight from the system on a Mac, so what is freed of them is the
//! system's again. The Mac's own allocator keeps it and has it counted to the program for as long
//! as that runs: `malloc_zone_pressure_relief`, which Rune calls when a window has come to rest,
//! gives nothing back on macOS 27. A cover in a tile is 0.4 MB, and ten times that for the 6 ms it
//! is being decoded: after fourteen pages 87 MB were held for 50 MB of covers, and the same 87 MB
//! once the last of them had been let go. This way it is 64 MB, and then 22.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;

/// The least that counts as large. What Rune draws with hardly ever is: in 750 pictures of pages
/// that were opened and scrolled there were 39 such blocks. Levels down to 32 KB gave no more back.
const LARGE: usize = 256 * 1024;

const PAGE: usize = 16 * 1024;

/// Of the tags that are left to programs, which `footprint` and `vmmap` list memory by.
const TAG: i32 = 240 << 24;

pub struct Heap;

/// A block is freed with the layout it was made with, so this tells whose it is as well.
fn large(layout: Layout) -> bool {
    layout.size() >= LARGE && layout.align() <= PAGE
}

/// New pages of the system are zero.
fn map(size: usize) -> *mut u8 {
    let (access, kind) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANON | libc::MAP_PRIVATE);
    // SAFETY: new memory at a place of the system's own choosing touches none that is in use.
    let block = unsafe { libc::mmap(ptr::null_mut(), size.next_multiple_of(PAGE), access, kind, TAG, 0) };
    if block == libc::MAP_FAILED { ptr::null_mut() } else { block.cast() }
}

// SAFETY: `map` gives a block of its own to every caller, at least as large as asked for and on a
// page's edge. `large` is the same for a block's layout every time, so each goes back to where it
// is from. Nothing here panics: a size this near the end of the address space isn't a valid layout.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if large(layout) { map(layout.size()) } else { unsafe { System.alloc(layout) } }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if large(layout) { map(layout.size()) } else { unsafe { System.alloc_zeroed(layout) } }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if large(layout) {
            unsafe { libc::munmap(block.cast(), layout.size().next_multiple_of(PAGE)) };
        } else {
            unsafe { System.dealloc(block, layout) }
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // The caller answers for `size` being right with this alignment.
        let wanted = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        match (large(layout), large(wanted)) {
            (false, false) => return unsafe { System.realloc(block, layout, size) },
            (true, true) if layout.size().div_ceil(PAGE) == size.div_ceil(PAGE) => return block,
            _ => {}
        }
        let moved = unsafe { self.alloc(wanted) };
        if !moved.is_null() {
            unsafe {
                ptr::copy_nonoverlapping(block, moved, layout.size().min(size));
                self.dealloc(block, layout);
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory the system counts to this program.
    fn held() -> u64 {
        // SAFETY: all of it are numbers, and the call fills in the kind it is asked for.
        unsafe {
            let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
            assert_eq!(libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut usage).cast()), 0);
            usage.ri_phys_footprint
        }
    }

    #[test]
    fn what_is_freed_is_given_back() {
        const MB: usize = 1024 * 1024;
        let blocks: Vec<Vec<u8>> = (0..128).map(|_| vec![7; MB]).collect();
        let with = held();
        drop(blocks);
        let given = with.saturating_sub(held()) as usize;
        assert!(given > 96 * MB, "of 128 MB {} came back", given / MB);
    }

    #[test]
    fn a_block_keeps_what_is_in_it_while_it_grows_and_shrinks() {
        let byte = |index: usize| (index % 251) as u8;
        let whole = |block: &[u8]| block.iter().enumerate().all(|(index, has)| *has == byte(index));
        let mut block = Vec::new();
        // One page at a time past the level, and then by leaps.
        for size in (LARGE - 2 * PAGE..LARGE + 3 * PAGE).step_by(PAGE / 2).chain([3 * LARGE, 3 * LARGE + 1, 8 * LARGE]) {
            block.reserve_exact(size - block.len());
            block.extend((block.len()..size).map(byte));
            assert!(block.len() == size && whole(&block), "grown to {size}");
        }
        for size in [8 * LARGE - 1, 5 * LARGE, LARGE + 1, LARGE, LARGE - 1, 100] {
            block.truncate(size);
            block.shrink_to_fit();
            assert!(block.capacity() == size && whole(&block), "shrunk to {size}");
        }
    }

    #[test]
    fn a_block_that_is_to_be_empty_is() {
        for _ in 0..3 {
            let mut block = vec![0u8; 2 * LARGE];
            assert!(block.iter().all(|byte| *byte == 0));
            block.fill(255);
        }
    }
}
