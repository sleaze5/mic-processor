//! Audio threads never allocate or free memory, whatever effects the chain holds.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mic_processor::dsp::{EffectKind, EffectState, warm_up_audio_thread};
use mic_processor::engine::create_chain;

const BLOCK_SIZE: usize = 480;

thread_local! {
	static IS_COUNTING: Cell<bool> = const { Cell::new(false) };
	static MEMORY_CALLS: Cell<usize> = const { Cell::new(0) };
}

/// Counts the memory calls of the threads that ask for it.
struct CountingAllocator;

fn count() {
	if IS_COUNTING.get() {
		MEMORY_CALLS.set(MEMORY_CALLS.get() + 1);
	}
}

// SAFETY: Every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
	unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
		count();
		// SAFETY: The caller keeps the contract of the system allocator.
		unsafe { System.alloc(layout) }
	}

	unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
		count();
		// SAFETY: The caller keeps the contract of the system allocator.
		unsafe { System.dealloc(pointer, layout) }
	}
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// The memory calls of one second of audio through `process`.
fn memory_calls_of(mut process: impl FnMut(&mut [f32])) -> usize {
	let mut blocks: Vec<Vec<f32>> = (0..100)
		.map(|block| {
			(0..BLOCK_SIZE)
				.map(|index| {
					(((block * BLOCK_SIZE + index) % 240) as f32 / 120.0 - 1.0) * 0.9
				})
				.collect()
		})
		.collect();
	MEMORY_CALLS.set(0);
	IS_COUNTING.set(true);
	for block in &mut blocks {
		process(block);
	}
	IS_COUNTING.set(false);
	MEMORY_CALLS.get()
}

#[test]
fn effects_never_allocate_while_they_process() {
	warm_up_audio_thread();
	for kind in EffectKind::ALL {
		let state = EffectState::new(kind);
		let mut effect = state.create_effect();
		effect.prepare(BLOCK_SIZE);

		let memory_calls = memory_calls_of(|block| effect.process(block));

		assert_eq!(memory_calls, 0, "{}", kind.name());
		assert_eq!(memory_calls_of(|_| effect.reset()), 0, "reset of {}", kind.name());
	}
}

#[test]
fn chain_changes_never_allocate_on_the_audio_thread() {
	warm_up_audio_thread();
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	for (index, kind) in EffectKind::ALL.into_iter().enumerate() {
		controller.insert(index, EffectState::new(kind).create_effect()).unwrap();
	}
	let first = controller.entries()[0].id;
	controller.set_bypassed(first, true).unwrap();
	controller.move_to(first, 1).unwrap();
	controller
		.replace(first, EffectState::new(EffectKind::Preamp).create_effect())
		.unwrap();
	controller.remove(first).unwrap();

	assert_eq!(memory_calls_of(|block| processor.process(block)), 0);
}
