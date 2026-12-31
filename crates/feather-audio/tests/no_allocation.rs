//! The audio thread must not wait for the allocator: mixing neither allocates nor frees.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use feather_audio::*;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        COUNT.with(|c| c.set(c.get() + 1));
        System.dealloc(memory, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn mixing_does_not_allocate() {
    let mut audio = Audio::silent(AudioSettings::default());
    let samples = (0..3 * 44100).map(|i| (i * 37 % 9000) as i16).collect();
    let sound = Sound::from_samples(44100, 1, samples).unwrap();
    let speed = Param::new(0.5);
    let voices: Vec<Voice> = (0..8)
        .map(|_| {
            let options = PlayOptions {
                effects: vec![
                    Box::new(LowPass::new(Param::new(2000.0))),
                    Box::new(TimeStretch::new(speed.clone())),
                ],
                ..Default::default()
            };
            audio.play(&sound, options).unwrap()
        })
        .collect();
    let mut out = [[0.0; 2]; 1000];

    let before = COUNT.with(Cell::get);
    for i in 0..200 {
        match i {
            20 => speed.set(2.0),
            40 => voices[0].seek(0.1),
            50 => voices[1].pause(),
            60 => voices[2].stop(),
            70 => speed.set(0.2),
            90 => speed.set(1.7),
            _ => {}
        }
        audio.render(&mut out);
    }
    assert_eq!(COUNT.with(Cell::get), before);
    // All but the paused one were finished by then, on the mixer's side.
    assert_eq!(audio.stats().voices, 1);
}
