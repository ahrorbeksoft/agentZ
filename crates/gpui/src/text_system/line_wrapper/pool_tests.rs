//! Tests for how many idle character width caches the text system keeps, and for how long.

use super::super::{FontIdWithSize, MAX_IDLE_WRAPPERS};
use super::*;
use crate::{NoopTextSystem, Result, font};

#[test]
fn wrapper_pool_evicts_the_least_recently_returned_size() {
    let system = Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new())));
    let checkout = |size| system.line_wrapper(font(".ZedMono"), px(size as f32));
    let font_id = system.resolve_font(&font(".ZedMono"));
    for size in 1..=MAX_IDLE_WRAPPERS {
        drop(checkout(size));
    }
    drop(checkout(1));
    drop(checkout(MAX_IDLE_WRAPPERS + 1));
    let pool = system.wrapper_pool.lock();
    for size in 1..=MAX_IDLE_WRAPPERS + 1 {
        assert_eq!(
            pool.contains_key(&FontIdWithSize {
                font_id,
                font_size: px(size as f32),
            }),
            size != 2
        );
    }
}

#[test]
fn wrapper_pool_is_bounded_across_sizes() {
    let system = Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new())));
    let held = system.line_wrapper(font(".ZedMono"), px(12.));
    for step in 1..=512 {
        drop(system.line_wrapper(font(".ZedMono"), px(12. + step as f32 / 64.)));
    }
    drop(held);
    assert!(system.wrapper_pool.lock().len() <= MAX_IDLE_WRAPPERS);
}

#[test]
fn font_installation_evicts_idle_widths_and_rejects_late_returns() -> Result<()> {
    let system = Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new())));
    let checkout = || system.line_wrapper(font(".ZedMono"), px(10.));
    let mut active = checkout();
    let mut idle = checkout();
    for wrapper in [&mut active, &mut idle] {
        wrapper.char_widths.other.insert('界', px(99.));
    }
    drop(idle);
    assert_eq!(checkout().width_for_char('界'), px(99.));
    system.add_fonts(Vec::new())?;
    assert!(system.wrapper_pool.lock().is_empty());
    let mut fresh = checkout();
    assert_ne!(fresh.width_for_char('界'), px(99.));
    drop(active);
    assert!(system.wrapper_pool.lock().is_empty());
    Ok(())
}

#[test]
fn oversized_width_cache_is_discarded_only_on_return() {
    let system = Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new())));
    let mut wrapper = system.line_wrapper(font(".ZedMono"), px(10.));
    for character in ('\u{4e00}'..='\u{9fff}').take(MAX_POOLED_NON_ASCII_WIDTHS + 1) {
        wrapper.width_for_char(character);
    }
    assert_eq!(
        wrapper.char_widths.other.len(),
        MAX_POOLED_NON_ASCII_WIDTHS + 1
    );
    drop(wrapper);
    assert!(system.wrapper_pool.lock().is_empty());
}
